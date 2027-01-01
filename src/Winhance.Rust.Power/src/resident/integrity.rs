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
/// What a caller hears when the other process kept the plans for all that time.
pub const BUSY: &str = "Outra alteração está em curso.";
/// The icon and the window take turns. One change can take Windows ten seconds, so
/// giving up earlier lost choices. Only threads that may wait call this.
fn lock_edits() -> Result<EditLock, String> {
    lock_within(20_000)
}
fn lock_within(patience: u32) -> Result<EditLock, String> {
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
        unsafe { WaitForSingleObject(handle, patience) },
        WAIT_OBJECT_0 | WAIT_ABANDONED
    ) {
        unsafe {
            CloseHandle(handle);
        }
        return Err(BUSY.into());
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
    let mut different = false;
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
            different = true;
        }
    }
    if !different {
        return Ok(false);
    }
    apply(io, plan, entries, true)?;
    crate::history::corrected(plan);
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
    reconcile(&mut WindowsPower, plan, &entries, verify)
}

#[test]
fn a_change_waits_for_the_other_process_instead_of_giving_up() {
    let hold = |time: u64| {
        let (ready, taken) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let _lock = lock_edits().unwrap();
            ready.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(time));
        });
        taken.recv().unwrap();
        thread
    };
    // Longer than the half second that it used to wait.
    let other = hold(900);
    let start = std::time::Instant::now();
    assert!(lock_edits().is_ok());
    assert!(start.elapsed().as_millis() >= 800);
    other.join().unwrap();
    // Someone who never ends does not block for ever, and says why.
    let other = hold(600);
    assert_eq!(lock_within(100).err().as_deref(), Some(BUSY));
    other.join().unwrap();
}
