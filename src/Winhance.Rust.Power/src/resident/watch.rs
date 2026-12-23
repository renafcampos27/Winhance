//! Follows the configured apps with Windows notifications. There is no polling:
//! a foreground change reveals an app and a wait on its process reports the exit.
use crate::automation::{Config, file_name};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const FOREGROUND: u32 = WM_APP + 4;
pub const EXITED: u32 = WM_APP + 5;
static TARGET: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU32 = AtomicU32::new(0);

struct Running {
    pid: u32,
    path: String,
    process: HANDLE,
    wait: HANDLE,
}
impl Drop for Running {
    fn drop(&mut self) {
        unsafe {
            // Waits for a callback in progress before the handle goes away.
            UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE);
            CloseHandle(self.process);
        }
    }
}

pub struct Watch {
    hook: HWINEVENTHOOK,
    running: Vec<Running>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe { UnhookWinEvent(self.hook) };
        TARGET.store(0, Ordering::Relaxed);
    }
}

unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid != 0 && LAST.swap(pid, Ordering::Relaxed) != pid {
        notify(FOREGROUND, pid);
    }
}
unsafe extern "system" fn exited(pid: *mut c_void, _: bool) {
    notify(EXITED, pid as usize as u32);
}
fn notify(message: u32, pid: u32) {
    let target = TARGET.load(Ordering::Relaxed);
    if target != 0 {
        unsafe { PostMessageW(target as HWND, message, pid as usize, 0) };
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let path = image(process);
    unsafe { CloseHandle(process) };
    path
}
fn image(process: HANDLE) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size) };
    (ok != 0).then(|| String::from_utf16_lossy(&buffer[..size as usize]))
}

fn processes() -> Vec<(u32, String)> {
    let mut found = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let name = &entry.szExeFile;
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            found.push((entry.th32ProcessID, String::from_utf16_lossy(&name[..end])));
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    found
}

impl Watch {
    /// The hook delivers to the calling thread, which must pump messages.
    pub fn new(hwnd: usize) -> Option<Self> {
        TARGET.store(hwnd, Ordering::Relaxed);
        LAST.store(0, Ordering::Relaxed);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        (!hook.is_null()).then_some(Self {
            hook,
            running: Vec::new(),
        })
    }

    pub fn paths(&self) -> Vec<String> {
        self.running.iter().map(|app| app.path.clone()).collect()
    }

    /// Finds configured apps that were already open.
    pub fn scan(&mut self, config: &Config) -> Result<(), String> {
        self.running
            .retain(|app| config.apps.iter().any(|rule| rule.matches(&app.path)));
        let mut result = Ok(());
        for (pid, name) in processes() {
            if config
                .apps
                .iter()
                .any(|rule| file_name(&rule.path).eq_ignore_ascii_case(&name))
                && let Err(error) = self.inspect(config, pid)
            {
                result = Err(error);
            }
        }
        result
    }

    /// True when a configured app started being followed.
    pub fn inspect(&mut self, config: &Config, pid: u32) -> Result<bool, String> {
        if self.running.iter().any(|app| app.pid == pid) {
            return Ok(false);
        }
        let Some(path) = process_path(pid) else {
            return Ok(false);
        };
        if !config.apps.iter().any(|rule| rule.matches(&path)) {
            return Ok(false);
        }
        // Without an exit notification the previous plan could never come back.
        let refused = || {
            format!(
                "{}: o Windows não permite saber quando fecha. Regra ignorada.",
                file_name(&path)
            )
        };
        let process = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        if process.is_null() {
            return Err(refused());
        }
        // The process ID may have been reused since the first query.
        if image(process).as_ref() != Some(&path) {
            unsafe { CloseHandle(process) };
            return Ok(false);
        }
        let mut wait = null_mut();
        let ok = unsafe {
            RegisterWaitForSingleObject(
                &mut wait,
                process,
                Some(exited),
                pid as usize as *const c_void,
                INFINITE,
                WT_EXECUTEONLYONCE,
            )
        };
        if ok == 0 {
            unsafe { CloseHandle(process) };
            return Err(refused());
        }
        self.running.push(Running {
            pid,
            path,
            process,
            wait,
        });
        Ok(true)
    }

    pub fn remove(&mut self, pid: u32) -> bool {
        // The same process can return to the foreground under a recycled ID.
        LAST.store(0, Ordering::Relaxed);
        let before = self.running.len();
        self.running.retain(|app| app.pid != pid);
        self.running.len() != before
    }
}
