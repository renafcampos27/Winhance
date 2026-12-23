//! Read-only inventory of one already resolved Windows uninstall root.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
use windows_sys::Win32::System::Registry::*;
use windows_sys::core::w;

type Visit = extern "system" fn(*const u16, u32, *const u16, u32, u32) -> u32;
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn visit_entry(key: &Key, name: &[u16], text: &mut Vec<u16>, visit: Visit) -> u32 {
    let mut hidden = 0u32;
    let mut kind = 0;
    let mut size = 4;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            w!("SystemComponent"),
            null(),
            &mut kind,
            (&mut hidden as *mut u32).cast(),
            &mut size,
        )
    };
    if status == 0 && kind == REG_DWORD && size == 4 && hidden == 1 {
        return visit(name.as_ptr(), name.len() as u32, null(), 0, 1);
    }
    if !matches!(status, 0 | ERROR_FILE_NOT_FOUND | ERROR_MORE_DATA) {
        return status;
    }
    loop {
        size = (text.len() * 2) as u32;
        let code = unsafe {
            RegQueryValueExW(
                key.0,
                w!("DisplayName"),
                null(),
                &mut kind,
                text.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if code == ERROR_MORE_DATA && size <= 131072 && size as usize > text.len() * 2 {
            text.resize((size as usize).div_ceil(2), 0);
            continue;
        }
        if code == ERROR_FILE_NOT_FOUND || (code == 0 && !matches!(kind, REG_SZ | REG_EXPAND_SZ)) {
            return visit(name.as_ptr(), name.len() as u32, null(), 0, 0);
        }
        if code != 0 {
            return code;
        }
        if size % 2 != 0 || size as usize > text.len() * 2 {
            return 13;
        }
        let value = &text[..size as usize / 2];
        let value = value.strip_suffix(&[0]).unwrap_or(value);
        let flag = if kind == REG_EXPAND_SZ { 2 } else { 0 };
        return visit(
            name.as_ptr(),
            name.len() as u32,
            value.as_ptr(),
            value.len() as u32,
            flag,
        );
    }
}

/// # Safety
/// Caller keeps the parent key open. Callback copies all borrowed strings before returning.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_desktop_apps(parent: HKEY, visit: Option<Visit>) -> u32 {
    let Some(visit) = visit else {
        return 87;
    };
    if parent.is_null() {
        return 87;
    }
    let mut name = [0u16; 257];
    let mut text = vec![0u16; 256];
    for index in 0..u32::MAX {
        let mut len = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                parent,
                index,
                name.as_mut_ptr(),
                &mut len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            return 0;
        }
        if status != 0 {
            return status;
        }
        if len as usize >= name.len() {
            return 13;
        }
        name[len as usize] = 0;
        let mut handle = null_mut();
        let code = unsafe { RegOpenKeyExW(parent, name.as_ptr(), 0, KEY_READ, &mut handle) };
        if code != 0 {
            return code;
        }
        let code = visit_entry(&Key(handle), &name[..len as usize], &mut text, visit);
        if code != 0 {
            return code;
        }
    }
    13
}
