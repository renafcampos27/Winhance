//! The power mode of Windows. It lies over the active plan, and its values for
//! the processor count instead of those of the plan.
use crate::editor::Setting;
use crate::power;
use std::collections::BTreeMap;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{ERROR_PROC_NOT_FOUND, HWND};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
use windows_sys::core::{GUID, w};
use winhance_power::Guid;

/// The names are those of the Windows settings.
pub const CHOICES: [(&str, u128); 3] = [
    (
        "Melhor eficiência energética",
        0x961cc777_2547_4f9d_8174_7d86181b8a7a,
    ),
    (PLAN, 0),
    ("Melhor desempenho", 0xded574b5_45a0_4f42_8737_46345c09c238),
];
/// Without a mode of its own, Windows uses the values of the plan.
const PLAN: &str = "Equilibrado";
pub const PLAN_VALUES: usize = 1;

/// Windows reports these values as they are in the plans. Others use another
/// numbering in the report, so they cannot be compared.
const WATCHED: [&str; 6] = [
    "processor-min-state",
    "processor-max-state",
    "processor-energy-performance-preference",
    "processor-performance-boost-mode",
    "processor-core-parking-min-cores",
    "processor-core-parking-max-cores",
];
pub fn watched(id: &str) -> bool {
    WATCHED.contains(&id)
}

/// What Windows said last about each value in use.
static IN_USE: Mutex<BTreeMap<&'static str, u32>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    id: u128,
    /// Windows keeps one mode for the charger and one for the battery.
    pub ac: bool,
    values: BTreeMap<&'static str, u32>,
    in_use: BTreeMap<&'static str, u32>,
}

fn number(id: &GUID) -> u128 {
    (id.data1 as u128) << 96
        | (id.data2 as u128) << 80
        | (id.data3 as u128) << 64
        | u64::from_be_bytes(id.data4) as u128
}
fn function(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    // Older versions of Windows do not have these functions.
    unsafe {
        let library = LoadLibraryW(w!("powrprof.dll"));
        if library.is_null() {
            return None;
        }
        GetProcAddress(library, name.as_ptr())
    }
}
fn current() -> Option<GUID> {
    type Get = unsafe extern "system" fn(*mut GUID) -> u32;
    let get = function(b"PowerGetActualOverlayScheme\0")?;
    let mut id = GUID::from_u128(0);
    let code = unsafe { std::mem::transmute::<_, Get>(get)(&mut id) };
    (code == 0).then_some(id)
}

/// None when this Windows has no power mode or the source is not known.
pub fn read(ac: Option<bool>, battery: bool) -> Option<Mode> {
    let ac = ac?;
    let id = number(&current()?);
    let mut values = BTreeMap::new();
    if id != 0 {
        let plan: Guid = format!("{:?}", Text(id)).parse().ok()?;
        for name in WATCHED {
            let entry = crate::catalog::find(name)?;
            if let Some(value) = power::read_setting(plan, entry, battery).and_then(|s| s.side(ac))
            {
                values.insert(name, value);
            }
        }
    }
    let in_use = IN_USE.lock().map(|known| known.clone()).unwrap_or_default();
    Some(Mode {
        id,
        ac,
        values,
        in_use,
    })
}
struct Text(u128);
impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let n = format!("{:032x}", self.0);
        let parts = [&n[..8], &n[8..12], &n[12..16], &n[16..20], &n[20..]];
        f.write_str(&parts.join("-"))
    }
}

impl Mode {
    pub fn choice(&self) -> Option<usize> {
        CHOICES.iter().position(|(_, id)| *id == self.id)
    }
    pub fn name(&self) -> &'static str {
        self.choice().map_or("Outro", |index| CHOICES[index].0)
    }
    /// Values of the plan that do not count now. Only what Windows itself
    /// reports, and only when it is the value of the mode.
    pub fn replaced(&self, plan: &[Setting]) -> Vec<String> {
        if self.id == 0 {
            return Vec::new();
        }
        plan.iter()
            .filter_map(|setting| {
                let own = setting.side(self.ac)?;
                let now = *self.in_use.get(setting.id)?;
                (now != own && self.values.get(setting.id) == Some(&now)).then(|| {
                    format!(
                        "{}: o plano tem {}, em uso está {}",
                        setting.title,
                        setting.label(Some(own)),
                        setting.label(Some(now))
                    )
                })
            })
            .collect()
    }
    /// Only for off-screen checks. Nothing is written.
    pub fn pretend(&mut self, index: usize) {
        self.id = CHOICES[index].1;
    }
}

/// Windows then sends the value in use now and every later one.
pub fn watch(window: HWND) {
    for id in WATCHED {
        if let Some(setting) = power::setting_id(id) {
            unsafe {
                RegisterPowerSettingNotification(
                    window as _,
                    &setting.windows(),
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                );
            }
        }
    }
}
/// True when one of the watched values is another one now.
///
/// # Safety
/// `data` is the lParam of a PBT_POWERSETTINGCHANGE message.
pub unsafe fn seen(data: isize) -> bool {
    let (id, value) = unsafe {
        let report = data as *const POWERBROADCAST_SETTING;
        if report.is_null() || (*report).DataLength != 4 {
            return false;
        }
        let value = (&raw const (*report).Data).cast::<u32>().read_unaligned();
        (number(&(*report).PowerSetting), value)
    };
    let same = |name: &&&str| {
        power::setting_id(name).is_some_and(|setting| number(&setting.windows()) == id)
    };
    let Some(name) = WATCHED.iter().find(same) else {
        return false;
    };
    IN_USE
        .lock()
        .is_ok_and(|mut known| known.insert(name, value) != Some(value))
}

/// Changes the mode for the present source, charger or battery, and checks it.
pub fn set(index: usize) -> Result<(), String> {
    type Set = unsafe extern "system" fn(GUID) -> u32;
    let wanted = CHOICES[index].1;
    let code = match function(b"PowerSetActiveOverlayScheme\0") {
        Some(set) => unsafe { std::mem::transmute::<_, Set>(set)(GUID::from_u128(wanted)) },
        None => ERROR_PROC_NOT_FOUND,
    };
    if code != 0 {
        return Err(format!(
            "O Windows não mudou o modo de energia · Windows {code}"
        ));
    }
    if current().map(|id| number(&id)) != Some(wanted) {
        return Err("O Windows não manteve o modo de energia.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setting(id: &'static str, ac: u32, dc: u32) -> Setting {
        Setting {
            id,
            title: "Valor",
            ac: Some(ac),
            dc: Some(dc),
            modes: vec![],
        }
    }
    #[test]
    fn only_values_that_windows_took_from_the_mode_are_named() {
        let (min, max) = (WATCHED[0], WATCHED[1]);
        let mut mode = Mode {
            id: CHOICES[2].1,
            ac: true,
            values: [(min, 100), (max, 100)].into(),
            in_use: [(min, 100), (max, 100)].into(),
        };
        let plan = [setting(min, 0, 0), setting(max, 100, 100)];
        assert_eq!(
            mode.replaced(&plan),
            ["Valor: o plano tem 0%, em uso está 100%"]
        );
        // Another value than that of the mode has another reason.
        mode.in_use.insert(min, 5);
        assert!(mode.replaced(&plan).is_empty());
        // Nothing is said about what Windows did not report.
        mode.in_use.clear();
        assert!(mode.replaced(&plan).is_empty());
        // Balanced has no values of its own.
        mode.in_use.insert(min, 100);
        assert_eq!(mode.replaced(&plan).len(), 1);
        mode.pretend(PLAN_VALUES);
        assert!(mode.replaced(&plan).is_empty() && mode.name() == PLAN);
        // The other side of the plan is compared on battery.
        mode.pretend(2);
        mode.ac = false;
        assert_eq!(mode.replaced(&[setting(min, 100, 0)]).len(), 1);
        assert!(mode.replaced(&[setting(min, 0, 100)]).is_empty());
    }
    #[test]
    fn identifiers_keep_their_bytes() {
        for (_, id) in CHOICES {
            assert_eq!(number(&GUID::from_u128(id)), id);
            let text = format!("{:?}", Text(id));
            assert_eq!(number(&text.parse::<Guid>().unwrap().windows()), id);
        }
        assert!(WATCHED.iter().all(|id| power::setting_id(id).is_some()));
    }
}
