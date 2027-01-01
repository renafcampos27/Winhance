//! Scheduled tasks and services of the System page.
use std::collections::HashMap;
use std::ptr::null;
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::{
    Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    TaskScheduler::{IRegisteredTask, ITaskService, TaskScheduler},
    Variant::VARIANT,
};
use windows::core::{BSTR, Result};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA, GetLastError};
use windows_sys::Win32::System::Services::*;

const LIST: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree";

/// Windows lists every task here, also the ones it does not let everybody open.
/// An update can leave the entry of a task behind, so its file counts too.
pub fn exists(path: &str) -> bool {
    crate::tweaks::key_exists(&format!("{LIST}{path}")) && has_file(&folder(), path)
}
fn folder() -> std::path::PathBuf {
    let windows = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    std::path::Path::new(&windows).join(r"System32\Tasks")
}
/// True also when Windows does not let this person look.
fn has_file(folder: &std::path::Path, path: &str) -> bool {
    let file = folder.join(path.trim_start_matches('\\'));
    file.try_exists().unwrap_or(true)
}

#[test]
fn a_task_without_its_file_does_not_exist() {
    let folder = std::env::temp_dir().join(format!("winhance-tasks-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("Microsoft")).unwrap();
    std::fs::write(folder.join(r"Microsoft\Ativa"), "x").unwrap();
    assert!(has_file(&folder, r"\Microsoft\Ativa"));
    assert!(!has_file(&folder, r"\Microsoft\Antiga"));
    std::fs::remove_dir_all(folder).unwrap();
    // With the real folder: no such entry, and one that every Windows has.
    assert!(!exists(r"\Microsoft\Windows\Winhance\Nunca existiu"));
    assert!(exists(r"\Microsoft\Windows\Defrag\ScheduledDefrag"));
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
/// Runs with its own connection. The caller uses a thread of its own.
fn connected<T>(run: impl FnOnce(&ITaskService) -> Result<T>) -> Result<T> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _guard = Apartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)? };
    let empty = VARIANT::default();
    unsafe { service.Connect(&empty, &empty, &empty, &empty)? };
    run(&service)
}
fn open(service: &ITaskService, path: &str) -> Result<IRegisteredTask> {
    let (folder, name) = path.rsplit_once('\\').unwrap_or(("", path));
    let folder = if folder.is_empty() { r"\" } else { folder };
    unsafe {
        let folder = service.GetFolder(&BSTR::from(folder))?;
        folder.GetTask(&BSTR::from(name))
    }
}
/// Which tasks are on. The ones that cannot be opened are left out.
pub fn states(paths: &[&'static str]) -> HashMap<&'static str, bool> {
    if paths.is_empty() {
        return HashMap::new();
    }
    let read = |service: &ITaskService| {
        let on = |path: &str| unsafe { open(service, path)?.Enabled() };
        let known = paths.iter().filter_map(|path| {
            let on: VARIANT_BOOL = on(path).ok()?;
            Some((*path, on.as_bool()))
        });
        Ok(known.collect())
    };
    connected(read).unwrap_or_default()
}
/// Only works with administrator rights. Reads the task again afterwards.
pub fn enable(path: &str, on: bool) -> std::result::Result<(), u32> {
    if !exists(path) {
        return Ok(());
    }
    let path = path.to_owned();
    let change = move || {
        connected(|service| unsafe {
            let task = open(service, &path)?;
            task.SetEnabled(if on { VARIANT_TRUE } else { VARIANT_FALSE })?;
            Ok(open(service, &path)?.Enabled()?.as_bool() == on)
        })
    };
    match std::thread::spawn(change).join() {
        Ok(Ok(true)) => Ok(()),
        // The low half of these results is the plain Windows error.
        Ok(Err(error)) => Err((error.code().0 as u32 & 0xffff).max(1)),
        _ => Err(ERROR_INVALID_DATA),
    }
}

/// Gives a service its start type again, but only if it is turned off now.
pub fn wake_service(name: &str, start: u32) -> std::result::Result<(), u32> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let manager = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            return Err(GetLastError());
        }
        let service = OpenServiceW(manager, name.as_ptr(), SERVICE_QUERY_CONFIG);
        let error = GetLastError();
        let mut buffer = [0u64; 1024];
        let mut size = 0;
        let info = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        let result = if service.is_null() {
            Err(error)
        } else if QueryServiceConfigW(service, info, 8192, &mut size) == 0 {
            Err(GetLastError())
        } else if (*info).dwStartType == SERVICE_DISABLED {
            set_start(manager, &name, start)
        } else {
            Ok(())
        };
        if !service.is_null() {
            CloseServiceHandle(service);
        }
        CloseServiceHandle(manager);
        // A PC without this service has nothing to repair.
        result.or_else(|error| {
            let absent = matches!(error, ERROR_FILE_NOT_FOUND | 1060);
            if absent { Ok(()) } else { Err(error) }
        })
    }
}
unsafe fn set_start(manager: SC_HANDLE, name: &[u16], start: u32) -> std::result::Result<(), u32> {
    unsafe {
        let service = OpenServiceW(manager, name.as_ptr(), SERVICE_CHANGE_CONFIG);
        if service.is_null() {
            return Err(GetLastError());
        }
        let keep = SERVICE_NO_CHANGE;
        let done = ChangeServiceConfigW(
            service,
            keep,
            start,
            keep,
            null(),
            null(),
            std::ptr::null_mut(),
            null(),
            null(),
            null(),
            null(),
        );
        let error = GetLastError();
        CloseServiceHandle(service);
        if done == 0 { Err(error) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_this_pc_does_not_have_is_left_alone() {
        assert!(!exists(r"\WinhanceTest\Missing"));
        assert_eq!(enable(r"\WinhanceTest\Missing", false), Ok(()));
        assert_eq!(wake_service("WinhanceTestMissing", 3), Ok(()));
        let known = r"\Microsoft\Windows\Autochk\Proxy";
        let found = states(&[known, r"\WinhanceTest\Missing"]);
        assert!(found.len() <= 1 && !found.contains_key(r"\WinhanceTest\Missing"));
    }
    /// Needs a task of the same person, made for this check.
    #[test]
    #[ignore = "changes the task named in WINHANCE_TEST_TASK"]
    fn a_task_is_turned_off_and_on() {
        let name = std::env::var("WINHANCE_TEST_TASK").unwrap();
        let path: &'static str = format!("\\{name}").leak();
        assert!(exists(path));
        for on in [false, true] {
            assert_eq!(enable(path, on), Ok(()));
            assert_eq!(states(&[path]).get(path), Some(&on));
        }
    }
}
