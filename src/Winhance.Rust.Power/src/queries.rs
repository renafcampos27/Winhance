use std::ptr::null;
use windows::Win32::System::{
    Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    TaskScheduler::{ITaskService, TaskScheduler},
    Variant::VARIANT,
};
use windows::core::BSTR;
use windows_sys::Win32::{Foundation::GetLastError, System::Services::*};

#[repr(C)]
pub struct Row {
    status: i32,
    state: u32,
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn tasks(input: &[u16], rows: &mut [Row]) -> windows::core::Result<()> {
    // The managed caller uses a worker thread. Balance even S_FALSE.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _guard = Apartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)? };
    let empty = VARIANT::default();
    unsafe { service.Connect(&empty, &empty, &empty, &empty)? };
    for (name, row) in input.split(|&v| v == 0).zip(rows) {
        let path = String::from_utf16_lossy(name);
        let (parent, leaf) = path.rsplit_once('\\').unwrap_or(("", path.as_str()));
        let folder = if parent.is_empty() { r"\" } else { parent };
        let result = unsafe {
            service
                .GetFolder(&BSTR::from(folder))
                .and_then(|f| f.GetTask(&BSTR::from(leaf)))
                .and_then(|t| t.State())
        };
        *row = match result {
            Ok(state) => Row {
                status: 0,
                state: state.0 as u32,
            },
            Err(e) => Row {
                status: e.code().0,
                state: 0,
            },
        };
    }
    Ok(())
}

/// # Safety
/// Names contains length UTF-16 units. Rows has count writable entries.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_tasks(
    names: *const u16,
    length: u32,
    rows: *mut Row,
    count: u32,
) -> i32 {
    if names.is_null()
        || rows.is_null()
        || !(1..=4096).contains(&count)
        || length < count
        || length > 1048576
    {
        return 87;
    }
    let input = unsafe { std::slice::from_raw_parts(names, length as usize) };
    if input.last() != Some(&0) || input.iter().filter(|&&c| c == 0).count() != count as usize {
        return 87;
    }
    tasks(input, unsafe {
        std::slice::from_raw_parts_mut(rows, count as usize)
    })
    .map_or_else(|e| e.code().0, |_| 0)
}

/// # Safety
/// Name contains length UTF-16 units including the terminator. State is writable.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_service(
    name: *const u16,
    length: u32,
    state: *mut u32,
) -> u32 {
    if name.is_null() || state.is_null() || !(2..=257).contains(&length) {
        return 87;
    }
    let units = unsafe { std::slice::from_raw_parts(name, length as usize) };
    if units.last() != Some(&0) || units[..units.len() - 1].contains(&0) {
        return 87;
    }
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return GetLastError();
        }
        let service = OpenServiceW(scm, name, SERVICE_QUERY_STATUS);
        let mut info = SERVICE_STATUS::default();
        let code = if service.is_null() || QueryServiceStatus(service, &mut info) == 0 {
            GetLastError()
        } else {
            *state = info.dwCurrentState;
            0
        };
        if !service.is_null() {
            CloseServiceHandle(service);
        }
        CloseServiceHandle(scm);
        code
    }
}
