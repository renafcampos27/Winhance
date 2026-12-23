use serde::{Deserialize, Serialize};
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::HSTRING;
use windows_sys::Win32::Foundation::{
    ERROR_CANCELLED, ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER,
};

type VisitPackage = extern "system" fn(*const u16, usize) -> u32;
type VisitBytes = extern "system" fn(*const u8, usize) -> u32;

struct WinRtApartment;

impl Drop for WinRtApartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn visit_current_user_packages(visit: VisitPackage) -> windows::core::Result<u32> {
    let packages = PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())?;
    let iterator = packages.First()?;
    while iterator.HasCurrent()? {
        if let Ok(name) = iterator.Current()?.Id().and_then(|id| id.Name())
            && visit(name.as_ptr(), name.len()) == 0
        {
            return Ok(ERROR_CANCELLED);
        }
        iterator.MoveNext()?;
    }
    Ok(0)
}

/// # Safety
/// Keep the callback valid for the duration of this call. Package names are
/// borrowed only until the callback returns.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_appx_list(visit: Option<VisitPackage>) -> u32 {
    let Some(visit) = visit else {
        return ERROR_INVALID_PARAMETER;
    };
    if let Err(error) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        return error.code().0 as u32;
    }
    let _apartment = WinRtApartment;
    visit_current_user_packages(visit).unwrap_or_else(|error| error.code().0 as u32)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowsApp {
    has_dedicated_script: bool,
    capability: Option<String>,
    feature: Option<String>,
    packages: Option<Vec<String>>,
}

#[derive(Default, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemovalPlan {
    packages: Vec<String>,
    capabilities: Vec<String>,
    optional_features: Vec<String>,
    special_apps: Vec<&'static str>,
}

impl RemovalPlan {
    fn from_apps(apps: Vec<WindowsApp>) -> Self {
        let mut plan = Self::default();
        for app in apps.into_iter().filter(|app| !app.has_dedicated_script) {
            if let Some(name) = app.capability.filter(|value| !value.is_empty()) {
                plan.capabilities.push(name);
            } else if let Some(name) = app.feature.filter(|value| !value.is_empty()) {
                plan.optional_features.push(name);
            } else if let Some(packages) = app.packages
                && packages.first().is_some_and(|name| !name.is_empty())
            {
                if packages
                    .iter()
                    .any(|name| name.to_ascii_lowercase().contains("onenote"))
                {
                    plan.special_apps.push("OneNote");
                }
                plan.packages.extend(packages);
            }
        }
        // Preserve the first spelling and provider ordering, including distinct aliases.
        for group in [
            &mut plan.packages,
            &mut plan.capabilities,
            &mut plan.optional_features,
        ] {
            let mut seen = std::collections::HashSet::new();
            group.retain(|name| !name.trim().is_empty() && seen.insert(name.to_ascii_lowercase()));
        }
        plan.special_apps.dedup();
        plan
    }
}

/// # Safety
/// The input must be readable for len bytes. The callback must remain valid
/// for the call and must copy any output it needs to keep.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_app_removal_plan(
    bytes: *const u8,
    len: usize,
    visit: Option<VisitBytes>,
) -> u32 {
    let Some(visit) = visit else {
        return ERROR_INVALID_PARAMETER;
    };
    if bytes.is_null() || len > isize::MAX as usize {
        return ERROR_INVALID_PARAMETER;
    }
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    let Ok(apps) = serde_json::from_slice(bytes) else {
        return ERROR_INVALID_DATA;
    };
    let Ok(plan) = serde_json::to_vec(&RemovalPlan::from_apps(apps)) else {
        return ERROR_INVALID_DATA;
    };
    visit(plan.as_ptr(), plan.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honors_existing_removal_priority_and_keeps_all_package_aliases() {
        let apps = serde_json::from_str(r#"[
            {"hasDedicatedScript":false,"capability":"Example~~~~0.0.1.0","feature":"Ignored"},
            {"hasDedicatedScript":false,"feature":"ExampleFeature","packages":["Ignored"]},
            {"hasDedicatedScript":false,"packages":["Microsoft.Office.OneNote","Microsoft.CompanyNotes"]},
            {"hasDedicatedScript":true,"packages":["Dedicated"]},
            {"hasDedicatedScript":false,"packages":[]}
        ]"#).unwrap();
        assert_eq!(
            RemovalPlan::from_apps(apps),
            RemovalPlan {
                packages: vec![
                    "Microsoft.Office.OneNote".into(),
                    "Microsoft.CompanyNotes".into()
                ],
                capabilities: vec!["Example~~~~0.0.1.0".into()],
                optional_features: vec!["ExampleFeature".into()],
                special_apps: vec!["OneNote"],
            }
        );
    }
}

#[test]
fn removal_plan_keeps_first_alias_and_separate_providers() {
    let apps=serde_json::from_str(r#"[{"hasDedicatedScript":false,"packages":["OneNote","Alias",""]},{"hasDedicatedScript":false,"packages":["onenote","Other"]},{"hasDedicatedScript":false,"feature":"Alias"}]"#).unwrap();
    let plan = RemovalPlan::from_apps(apps);
    assert_eq!(plan.packages, ["OneNote", "Alias", "Other"]);
    assert_eq!(plan.optional_features, ["Alias"]);
    assert_eq!(plan.special_apps, ["OneNote"]);
}
