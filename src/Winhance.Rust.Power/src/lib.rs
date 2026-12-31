#![cfg(windows)]

mod apps;
pub mod display;
mod inventory;
pub mod overlay;
pub mod panel;
mod queries;
mod registry;
pub mod storage;
pub mod values;

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};

const ACCESS_SCHEME: u32 = 16;
const ERROR_SUCCESS: u32 = 0;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const ERROR_CANCELLED: u32 = 1223;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

impl Guid {
    pub fn windows(&self) -> windows_sys::core::GUID {
        windows_sys::core::GUID {
            data1: self.data1,
            data2: self.data2,
            data3: self.data3,
            data4: self.data4,
        }
    }
}

impl std::str::FromStr for Guid {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let text = text
            .strip_prefix('{')
            .and_then(|value| value.strip_suffix('}'))
            .unwrap_or(text);
        if !text.is_ascii() {
            return Err("Invalid GUID");
        }
        let canonical = text.len() == 36
            && [8, 13, 18, 23]
                .iter()
                .all(|index| text.as_bytes()[*index] == b'-');
        let digits = if canonical {
            text.replace('-', "")
        } else {
            text.to_owned()
        };
        if digits.len() != 32 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("Invalid GUID");
        }
        let read =
            |start, end| u32::from_str_radix(&digits[start..end], 16).map_err(|_| "Invalid GUID");
        let mut data4 = [0; 8];
        for (index, byte) in data4.iter_mut().enumerate() {
            *byte = read(16 + 2 * index, 18 + 2 * index)? as u8;
        }
        Ok(Self {
            data1: read(0, 8)?,
            data2: read(8, 12)? as u16,
            data3: read(12, 16)? as u16,
            data4,
        })
    }
}

impl std::fmt::Display for Guid {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-",
            self.data1, self.data2, self.data3, self.data4[0], self.data4[1]
        )?;
        for byte in &self.data4[2..] {
            write!(out, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[link(name = "PowrProf")]
unsafe extern "system" {
    fn PowerGetActiveScheme(root: *mut c_void, scheme: *mut *mut Guid) -> u32;
    fn PowerEnumerate(
        root: *mut c_void,
        scheme: *const Guid,
        subgroup: *const Guid,
        accessor: u32,
        index: u32,
        buffer: *mut u8,
        size: *mut u32,
    ) -> u32;
    fn PowerReadFriendlyName(
        root: *mut c_void,
        scheme: *const Guid,
        subgroup: *const Guid,
        setting: *const Guid,
        buffer: *mut u8,
        size: *mut u32,
    ) -> u32;
}

#[link(name = "Kernel32")]
unsafe extern "system" {
    fn LocalFree(handle: *mut c_void) -> *mut c_void;
}

/// The plan in use. Windows has no answer for a moment while it stores a change,
/// for example of the brightness, so a failure is asked again a few times.
pub fn active_scheme() -> Result<Guid, u32> {
    let mut answer = read_active_scheme();
    for _ in 0..10 {
        if answer.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        answer = read_active_scheme();
    }
    answer
}
fn read_active_scheme() -> Result<Guid, u32> {
    let mut scheme = null_mut();
    // Windows allocates the result with LocalAlloc.
    let status = unsafe { PowerGetActiveScheme(null_mut(), &mut scheme) };
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    if scheme.is_null() {
        return Err(ERROR_INVALID_DATA);
    }
    let value = unsafe { *scheme };
    unsafe { LocalFree(scheme.cast()) };
    Ok(value)
}

fn read_friendly_name<'a>(scheme: &Guid, buffer: &'a mut Vec<u16>) -> &'a [u16] {
    let mut byte_count = 0;
    let status = unsafe {
        PowerReadFriendlyName(
            null_mut(),
            scheme,
            null(),
            null(),
            null_mut(),
            &mut byte_count,
        )
    };
    if status != ERROR_SUCCESS || !(2..=65536).contains(&byte_count) || byte_count % 2 != 0 {
        return &[];
    }
    buffer.resize(byte_count as usize / size_of::<u16>(), 0);
    let status = unsafe {
        PowerReadFriendlyName(
            null_mut(),
            scheme,
            null(),
            null(),
            buffer.as_mut_ptr().cast(),
            &mut byte_count,
        )
    };
    if status != ERROR_SUCCESS || byte_count % 2 != 0 {
        return &[];
    }
    let len = byte_count as usize / size_of::<u16>();
    let Some(written) = buffer.get(..len) else {
        return &[];
    };
    &written[..written
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(written.len())]
}

pub fn visit_plans(mut visit: impl FnMut(&Guid, &[u16], bool) -> bool) -> u32 {
    let active = active_scheme().ok();
    let mut name = Vec::new();
    for index in 0..=u32::MAX {
        let mut scheme = Guid::default();
        let mut size = size_of::<Guid>() as u32;
        // The aligned GUID is exactly the output size required for ACCESS_SCHEME.
        let status = unsafe {
            PowerEnumerate(
                null_mut(),
                null(),
                null(),
                ACCESS_SCHEME,
                index,
                (&mut scheme as *mut Guid).cast(),
                &mut size,
            )
        };
        match status {
            ERROR_NO_MORE_ITEMS => return ERROR_SUCCESS,
            ERROR_SUCCESS if size != size_of::<Guid>() as u32 => return ERROR_INVALID_DATA,
            ERROR_SUCCESS => {}
            other => return other,
        }
        let friendly_name = read_friendly_name(&scheme, &mut name);
        if !visit(&scheme, friendly_name, active == Some(scheme)) {
            return ERROR_CANCELLED;
        }
    }
    ERROR_INVALID_DATA
}

type VisitPlan = unsafe extern "system" fn(*const Guid, *const u16, usize, u32) -> u32;

/// Enumerate installed Windows power schemes, returning a Win32 status.
///
/// # Safety
/// The callback must obey the Windows ABI and must not unwind. Its GUID and
/// UTF-16 pointers are borrowed and are valid only until the callback returns.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_power_list(callback: Option<VisitPlan>) -> u32 {
    let Some(callback) = callback else {
        return ERROR_INVALID_PARAMETER;
    };
    visit_plans(|scheme, name, active| unsafe {
        callback(scheme, name.as_ptr(), name.len(), u32::from(active)) != 0
    })
}

/// Read the active scheme's GUID, returning a Win32 status.
///
/// # Safety
/// A non-null output pointer must be aligned and writable for one GUID.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_power_active(output: *mut Guid) -> u32 {
    if output.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    match active_scheme() {
        Ok(scheme) => {
            unsafe { output.write(scheme) };
            ERROR_SUCCESS
        }
        Err(status) => status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_inventory_contains_the_active_plan() {
        let active = active_scheme().expect("Windows active scheme");
        let mut found = false;
        assert_eq!(
            visit_plans(|scheme, name, is_active| {
                if *scheme == active {
                    assert!(is_active);
                    assert!(!name.is_empty());
                    assert!(String::from_utf16(name).is_ok());
                    found = true;
                }
                true
            }),
            ERROR_SUCCESS
        );
        assert!(found, "active plan must be present in the installed plans");
    }
}
