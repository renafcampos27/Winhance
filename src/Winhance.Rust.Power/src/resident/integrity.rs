use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};
struct EditLock(HANDLE);
impl Drop for EditLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
fn lock_edits() -> Result<EditLock, String> {
    let handle = unsafe {
        CreateMutexW(
            std::ptr::null(),
            0,
            windows_sys::core::w!("Local\\WinhanceEnergyEditV1"),
        )
    };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if !matches!(
        unsafe { WaitForSingleObject(handle, 500) },
        WAIT_OBJECT_0 | WAIT_ABANDONED
    ) {
        unsafe {
            CloseHandle(handle);
        }
        return Err("Outra alteração está em curso.".into());
    }
    Ok(EditLock(handle))
}
fn cpu_entries(prefs: &Preferences, plan: Guid, battery: bool) -> Result<Vec<Entry>, String> {
    let Some(raw) = prefs.by_plan("SavedPowerValueProfilesV1", plan) else {
        return Ok(vec![]);
    };
    let profile = Snapshot::deserialize(raw).map_err(|e| e.to_string())?;
    let mut entries = validate(profile, plan)?;
    let processor: Guid = "54533251-82be-4824-96c1-47b60b740d00".parse()?;
    entries.retain(|e| e.key.subgroup == processor && (e.key.ac || battery));
    Ok(entries)
}
fn reconcile(
    io: &mut impl PowerIo,
    plan: Guid,
    entries: &[Entry],
    verify_only: bool,
) -> Result<bool, String> {
    require_active(io, plan)?;
    let mut differences = Vec::new();
    for e in entries {
        let v = read_back(io, plan, e)?;
        if v != e.value {
            if verify_only {
                return Err(format!(
                    "{} · {} voltou a {} (guardado {}). Consulte a comparação dos planos.",
                    e.name,
                    if e.key.ac { "AC" } else { "DC" },
                    v,
                    e.value
                ));
            }
            differences.push(format!(
                "{} ({}) · Windows {v}, guardado {}",
                e.name,
                if e.key.ac { "AC" } else { "DC" },
                e.value
            ));
        }
    }
    if differences.is_empty() {
        return Ok(false);
    }
    crate::history::record(&format!(
        "Diferença de CPU em {plan} · {}",
        differences.join(" · ")
    ));
    apply(io, plan, entries, true)?;
    Ok(true)
}
pub fn watched_minima(path: &Path, id: &str) -> Result<Vec<Guid>, String> {
    let prefs = Preferences::read(path).map_err(|e| e.to_string())?;
    if prefs.using_backup() || !prefs.enabled("ReapplySavedPowerValues") {
        return Ok(Vec::new());
    }
    let mut keys = Vec::new();
    for e in cpu_entries(&prefs, id.parse()?, has_battery())? {
        if e.retry_cpu_zero && !keys.contains(&e.key.setting) {
            keys.push(e.key.setting);
        }
    }
    Ok(keys)
}

#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
pub fn audit(path: &Path, id: &str, verify: bool) -> Result<bool, String> {
    audit_scoped(path, id, verify, false)
}

pub fn audit_scoped(
    path: &Path,
    id: &str,
    verify: bool,
    minima_only: bool,
) -> Result<bool, String> {
    let _guard = lock_edits()?;
    let plan: Guid = id.parse()?;
    if active_scheme() != Ok(plan) {
        return Ok(false);
    }
    let prefs = Preferences::read(path).map_err(|e| e.to_string())?;
    if !prefs.enabled("ReapplySavedPowerValues") || prefs.using_backup() {
        return Ok(false);
    }
    let mut entries = cpu_entries(&prefs, plan, has_battery())?;
    if minima_only {
        entries.retain(|e| e.retry_cpu_zero);
    }
    let result = reconcile(&mut WindowsPower, plan, &entries, verify);
    if minima_only && !matches!(result, Ok(false)) {
        let status = match &result {
            Ok(_) => "corrigido",
            Err(_) => "não confirmado",
        };
        crate::history::record(&format!("Mínimos da CPU · {plan} · {status}"));
    }
    result
}
