//! Borrow already resolved keys. The caller owns the handle and registry view.
#[cfg(test)]
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

#[repr(C)]
#[derive(Default)]
pub struct Number {
    bits: u64,
    kind: u32,
    status: u32,
}

fn query(key: HKEY, name: &[u16]) -> Number {
    let mut row = Number::default();
    let mut size = 8;
    row.status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut row.kind,
            (&mut row.bits as *mut u64).cast(),
            &mut size,
        )
    };
    if row.status == 0 && !matches!((row.kind, size), (REG_DWORD, 4) | (REG_QWORD, 8)) {
        row.status = 13;
    }
    row
}

/// # Safety
/// Names contains length UTF-16 units with one terminator per value. Rows has count writable entries.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_numbers(
    key: HKEY,
    names: *const u16,
    length: u32,
    rows: *mut Number,
    count: u32,
) -> u32 {
    if key.is_null()
        || names.is_null()
        || rows.is_null()
        || !(1..=4096).contains(&count)
        || length < count
        || length > 1048576
    {
        return 87;
    }
    let mut input = unsafe { std::slice::from_raw_parts(names, length as usize) };
    for row in unsafe { std::slice::from_raw_parts_mut(rows, count as usize) } {
        let Some(end) = input.iter().position(|&c| c == 0) else {
            return 87;
        };
        let (name, rest) = input.split_at(end + 1);
        *row = query(key, name);
        input = rest;
    }
    if input.is_empty() { 0 } else { 87 }
}

/// # Safety
/// Name must contain length UTF-16 units including the terminator.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_set_number(
    key: HKEY,
    name: *const u16,
    length: u32,
    kind: u32,
    bits: u64,
) -> u32 {
    if key.is_null() || name.is_null() || !(1..=16384).contains(&length) {
        return 87;
    }
    let size = match kind {
        REG_DWORD if bits <= u32::MAX as u64 => 4,
        REG_QWORD => 8,
        _ => return 87,
    };
    let name = unsafe { std::slice::from_raw_parts(name, length as usize) };
    if name.last() != Some(&0) || name[..name.len() - 1].contains(&0) {
        return 87;
    }
    let status = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            kind,
            bits.to_le_bytes().as_ptr(),
            size,
        )
    };
    if status != 0 {
        return status;
    }
    let actual = query(key, name);
    if actual.status != 0 {
        actual.status
    } else if actual.kind != kind || actual.bits != bits {
        13
    } else {
        0
    }
}

#[test]
fn rejects_invalid_requests_without_windows_calls() {
    assert_eq!(size_of::<Number>(), 16);
    unsafe {
        assert_eq!(
            winhance_numbers(null_mut(), std::ptr::null(), 0, null_mut(), 0),
            87
        );
        assert_eq!(
            winhance_set_number(null_mut(), std::ptr::null(), 0, REG_DWORD, 0),
            87
        );
    }
}
