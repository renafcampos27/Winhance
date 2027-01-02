use crate::Guid;
use std::ptr::null_mut;
use windows_sys::Win32::System::Power::*;

pub fn read(scheme: Guid, subgroup: Guid, setting: Guid, ac: bool) -> Result<u32, u32> {
    let read = if ac {
        PowerReadACValueIndex
    } else {
        PowerReadDCValueIndex
    };
    let mut value = 0;
    let code = unsafe {
        read(
            null_mut(),
            &scheme.windows(),
            &subgroup.windows(),
            &setting.windows(),
            &mut value,
        )
    };
    if code != 0 {
        return Err(code);
    }
    Ok(value)
}

/// What Windows itself starts with, for plans of this kind: 0 saves power, 1 is for
/// performance and 2 is balanced. It already has the values that the maker of the PC chose.
pub fn default(kind: u32, subgroup: Guid, setting: Guid, ac: bool) -> Option<u32> {
    let kind: Guid = match kind {
        0 => "a1841308-3541-4fab-bc81-f71556f20b4a",
        1 => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
        2 => "381b4222-f694-41f0-9685-ff5bb260df2e",
        _ => return None,
    }
    .parse()
    .ok()?;
    let read = if ac {
        PowerReadACDefaultIndex
    } else {
        PowerReadDCDefaultIndex
    };
    let mut value = 0;
    let code = unsafe {
        read(
            null_mut(),
            &kind.windows(),
            &subgroup.windows(),
            &setting.windows(),
            &mut value,
        )
    };
    (code == 0).then_some(value)
}

#[repr(C)]
pub struct Request {
    subgroup: Guid,
    setting: Guid,
    ac: u32,
    dc: u32,
    valid: u32,
}

/// # Safety
/// rows must point to count writable, initialized requests for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_read_batch(
    scheme: *const Guid,
    rows: *mut Request,
    count: u32,
) -> u32 {
    if scheme.is_null() || rows.is_null() || count == 0 || count > 4096 {
        return 87;
    }
    let scheme = unsafe { *scheme };
    for row in unsafe { std::slice::from_raw_parts_mut(rows, count as usize) } {
        row.valid = 0;
        if let Ok(value) = read(scheme, row.subgroup, row.setting, true) {
            row.ac = value;
            row.valid |= 1;
        }
        if let Ok(value) = read(scheme, row.subgroup, row.setting, false) {
            row.dc = value;
            row.valid |= 2;
        }
    }
    0
}

#[test]
fn rejects_bad_lengths_before_access() {
    assert_eq!(size_of::<Request>(), 44);
    assert_eq!(
        unsafe { winhance_read_batch(&Guid::default(), null_mut(), 1) },
        87
    );
    assert_eq!(
        unsafe { winhance_read_batch(&Guid::default(), std::ptr::dangling_mut(), 4097) },
        87
    );
}

pub fn write(scheme: Guid, subgroup: Guid, setting: Guid, ac: bool, value: u32) -> u32 {
    let set = if ac {
        PowerWriteACValueIndex
    } else {
        PowerWriteDCValueIndex
    };
    unsafe {
        set(
            null_mut(),
            &scheme.windows(),
            &subgroup.windows(),
            &setting.windows(),
            value,
        )
    }
}
pub fn activate(scheme: Guid) -> u32 {
    unsafe { PowerSetActiveScheme(null_mut(), &scheme.windows()) }
}

/// # Safety
/// All GUID pointers must be readable. The value pointer must be writable and initialized for writes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_value(
    scheme: *const Guid,
    subgroup: *const Guid,
    setting: *const Guid,
    ac: u32,
    writing: u32,
    value: *mut u32,
) -> u32 {
    if scheme.is_null()
        || subgroup.is_null()
        || setting.is_null()
        || value.is_null()
        || ac > 1
        || writing > 1
    {
        return 87;
    }
    let (plan, group, key) = unsafe { (*scheme, *subgroup, *setting) };
    if writing == 1 {
        return write(plan, group, key, ac == 1, unsafe { *value });
    }
    match read(plan, group, key, ac == 1) {
        Ok(v) => {
            unsafe { *value = v };
            0
        }
        Err(code) => code,
    }
}

/// # Safety
/// The scheme pointer must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_activate(scheme: *const Guid) -> u32 {
    if scheme.is_null() {
        return 87;
    }
    activate(unsafe { *scheme })
}
