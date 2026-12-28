//! Wait on the same thread that owns the tray. No sampling loop or worker at idle.
use std::io;
use std::path::Path;
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Registry::*,
        Threading::{CreateEventW, INFINITE},
    },
    UI::WindowsAndMessaging::{MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT},
};

struct Subscription {
    key: HKEY,
    event: HANDLE,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.key);
            CloseHandle(self.event);
        }
    }
}

impl Subscription {
    fn open(root: HKEY, path: &str) -> io::Result<Self> {
        let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut key = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                root,
                path.as_ptr(),
                0,
                KEY_NOTIFY | KEY_WOW64_64KEY,
                &mut key,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            let error = io::Error::last_os_error();
            unsafe { RegCloseKey(key) };
            return Err(error);
        }
        let sub = Self { key, event };
        sub.arm()?;
        Ok(sub)
    }

    fn arm(&self) -> io::Result<()> {
        let status = unsafe {
            RegNotifyChangeKeyValue(self.key, 0, REG_NOTIFY_CHANGE_LAST_SET, self.event, 1)
        };
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(status as i32))
        }
    }
}

#[derive(Default)]
pub(super) struct Guard {
    plan: Option<String>,
    subscriptions: Vec<Subscription>,
    // At most two successful automatic repairs in a rolling minute.
    repairs: std::collections::VecDeque<Instant>,
    paused: bool,
    pub(super) dirty: bool,
    // Applies to the resident's current audit epoch, including its confirmation.
    pub(super) minima_only: bool,
}

impl Guard {
    pub(super) fn plan(&self) -> Option<&str> {
        if self.paused || self.subscriptions.is_empty() {
            None
        } else {
            self.plan.as_deref()
        }
    }

    pub(super) fn sync(&mut self, settings: &Path, plan: Option<String>, reset: bool) {
        if self.plan == plan && !reset {
            return;
        }
        self.subscriptions.clear();
        self.plan = plan;
        self.paused = false;
        self.dirty = false;
        self.repairs.clear();
        let Some(id) = self.plan.clone() else { return };
        let targets = match crate::power::watched_minima(settings, &id) {
            Ok(x) => x,
            Err(e) => {
                crate::history::record(&format!("Proteção da CPU indisponível · {e}"));
                return;
            }
        };
        for key in targets {
            let path = format!(
                r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes\{id}\54533251-82be-4824-96c1-47b60b740d00\{key}"
            );
            if let Err(e) = self.subscribe(HKEY_LOCAL_MACHINE, &path) {
                crate::history::record(&format!("Sem notificações para {id} · {key} · {e}"));
            }
        }
    }

    fn subscribe(&mut self, root: HKEY, path: &str) -> io::Result<()> {
        if self.subscriptions.len() >= 2 {
            return Err(io::Error::other("Limite de notificações da CPU"));
        }
        self.subscriptions.push(Subscription::open(root, path)?);
        Ok(())
    }

    pub(super) fn pause(&mut self) {
        self.paused = true;
        self.dirty = false;
        self.subscriptions.clear();
    }

    pub(super) fn corrected(&mut self, now: Instant) {
        self.repairs.push_back(now);
        while self.repairs.len() > 2 {
            self.repairs.pop_front();
        }
    }

    pub(super) fn at_limit(&self, now: Instant) -> bool {
        self.repairs.len() >= 2 && now.duration_since(self.repairs[0]) < Duration::from_secs(60)
    }

    // Only the owning thread opens, re-arms, waits on and closes these handles.
    // Always drain messages after a signalled key so a noisy writer cannot starve the tray.
    pub(super) fn wait(&mut self) -> io::Result<bool> {
        self.wait_for_input(INFINITE)
    }

    fn wait_for_input(&mut self, timeout: u32) -> io::Result<bool> {
        let mut handles = [std::ptr::null_mut(); 2];
        for (h, sub) in handles.iter_mut().zip(&self.subscriptions) {
            *h = sub.event;
        }
        let count = self.subscriptions.len() as u32;
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(
                count,
                handles.as_ptr(),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if result == WAIT_FAILED {
            return Err(io::Error::last_os_error());
        }
        if result == WAIT_TIMEOUT || result == WAIT_OBJECT_0 + count {
            return Ok(false);
        }
        let index = result.wrapping_sub(WAIT_OBJECT_0) as usize;
        let Some(sub) = self.subscriptions.get(index) else {
            return Err(io::Error::other("Resposta inválida do Windows"));
        };
        // A notification is one-shot. Re-arm before processing a change.
        if let Err(e) = sub.arm() {
            self.subscriptions.swap_remove(index);
            crate::history::record(&format!("Notificação de CPU interrompida · {e}"));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Registry::{
        KEY_SET_VALUE, REG_DWORD, RegCreateKeyExW, RegDeleteKeyW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW};

    struct TemporaryKey {
        key: HKEY,
        path: Vec<u16>,
    }
    impl TemporaryKey {
        fn new(name: &str) -> Self {
            let path: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let mut key = null_mut();
            let mut disposition = 0;
            assert_eq!(
                unsafe {
                    RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        path.as_ptr(),
                        0,
                        null(),
                        0,
                        KEY_SET_VALUE,
                        null(),
                        &mut key,
                        &mut disposition,
                    )
                },
                0
            );
            assert_eq!(disposition, REG_CREATED_NEW_KEY);
            Self { key, path }
        }
        fn write(&self, x: u32) {
            assert_eq!(
                unsafe {
                    RegSetValueExW(
                        self.key,
                        windows_sys::core::w!("ACSettingIndex"),
                        0,
                        REG_DWORD,
                        x.to_le_bytes().as_ptr(),
                        4,
                    )
                },
                0
            );
        }
    }
    impl Drop for TemporaryKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.key);
                RegDeleteKeyW(HKEY_CURRENT_USER, self.path.as_ptr());
            }
        }
    }
    #[test]
    fn registry_changes_rearm_and_release_without_polling() {
        let path = format!(
            r"Software\WinhanceCheckMin-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let key = TemporaryKey::new(&path);
        let mut guard = Guard {
            plan: Some("test".into()),
            ..Default::default()
        };
        guard.subscribe(HKEY_CURRENT_USER, &path).unwrap();
        for i in 1..=12 {
            key.write(i);
            let stop = Instant::now() + Duration::from_secs(2);
            while !guard.wait_for_input(250).unwrap() {
                assert!(Instant::now() < stop);
                unsafe {
                    PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_REMOVE);
                }
            }
        }
        assert!(!guard.wait_for_input(20).unwrap());
        guard.pause();
        key.write(15);
        assert!(guard.plan().is_none());
        assert!(!guard.wait_for_input(20).unwrap());
    }
    #[test]
    fn two_corrections_in_a_minute_allow_readback_only() {
        let t = Instant::now();
        let mut g = Guard::default();
        g.corrected(t);
        assert!(!g.at_limit(t));
        g.corrected(t + Duration::from_secs(4));
        assert!(g.at_limit(t + Duration::from_secs(59)));
        assert!(!g.at_limit(t + Duration::from_secs(60)));
        g.sync(Path::new(""), None, true);
        assert!(!g.at_limit(t + Duration::from_secs(5)));
    }
}
