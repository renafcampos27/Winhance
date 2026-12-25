use std::ptr::null;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
#[derive(Clone)]
pub struct Screen {
    pub adapter: [u16; 32],
    pub label: String,
    pub monitor: String,
    pub mode: DEVMODEW,
}
pub fn screens() -> Vec<Screen> {
    fn device() -> DISPLAY_DEVICEW {
        DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        }
    }
    let mut result = Vec::new();
    for index in 0.. {
        let mut adapter = device();
        if unsafe { EnumDisplayDevicesW(null(), index, &mut adapter, 0) } == 0 {
            break;
        }
        let excluded = DISPLAY_DEVICE_MIRRORING_DRIVER | DISPLAY_DEVICE_REMOTE;
        if adapter.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0
            || adapter.StateFlags & excluded != 0
        {
            continue;
        }
        let mut monitors = Vec::new();
        let mut label = String::new();
        for output in 0.. {
            let mut monitor = device();
            if unsafe {
                EnumDisplayDevicesW(
                    adapter.DeviceName.as_ptr(),
                    output,
                    &mut monitor,
                    EDD_GET_DEVICE_INTERFACE_NAME,
                )
            } == 0
            {
                break;
            }
            if monitor.StateFlags & DISPLAY_DEVICE_ACTIVE != 0 && monitor.DeviceID[0] != 0 {
                let end = monitor
                    .DeviceID
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(monitor.DeviceID.len());
                let name = &monitor.DeviceString;
                label = format!(
                    "{} · {}",
                    String::from_utf16_lossy(
                        &name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]
                    ),
                    index + 1
                );
                monitors.push(String::from_utf16_lossy(&monitor.DeviceID[..end]));
            }
        }
        // Clone displays share one adapter source. They must not be changed separately.
        if monitors.len() == 1
            && let Some(mode) = read_mode(&adapter.DeviceName, ENUM_CURRENT_SETTINGS)
        {
            result.push(Screen {
                adapter: adapter.DeviceName,
                monitor: monitors.remove(0),
                label,
                mode,
            });
        }
    }
    result
}

pub fn read_mode(adapter: &[u16; 32], index: u32) -> Option<DEVMODEW> {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let result = unsafe { EnumDisplaySettingsW(adapter.as_ptr(), index, &mut mode) };
    (result != 0).then_some(mode)
}

pub fn same_format(a: &DEVMODEW, b: &DEVMODEW) -> bool {
    a.dmPelsWidth == b.dmPelsWidth
        && a.dmPelsHeight == b.dmPelsHeight
        && a.dmBitsPerPel == b.dmBitsPerPel
        && unsafe {
            a.Anonymous1.Anonymous2.dmDisplayOrientation
                == b.Anonymous1.Anonymous2.dmDisplayOrientation
        }
}
type Visit = unsafe extern "system" fn(
    *const u16,
    *const u16,
    *const u16,
    *const DEVMODEW,
    *const DEVMODEW,
    usize,
) -> u32;

/// # Safety
/// The visitor must copy the supplied strings and mode records before returning.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_displays(full: u32, size: u32, visit: Option<Visit>) -> u32 {
    let Some(visit) = visit else {
        return 87;
    };
    if size as usize != size_of::<DEVMODEW>() {
        return 87;
    }
    for screen in screens() {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut modes = Vec::new();
        if full != 0 {
            for index in 0..4096 {
                let Some(mode) = read_mode(&screen.adapter, index) else {
                    break;
                };
                if same_format(&mode, &screen.mode) && mode.dmDisplayFrequency > 1 {
                    modes.push(mode);
                }
                if index == 4095 {
                    return 13;
                }
            }
        }
        let status = unsafe {
            visit(
                wide(&screen.monitor).as_ptr(),
                screen.adapter.as_ptr(),
                wide(&screen.label).as_ptr(),
                &screen.mode,
                modes.as_ptr(),
                modes.len(),
            )
        };
        if status != 0 {
            return status;
        }
    }
    0
}

/// Windows reports how much of the record it filled in. Current versions stop
/// after the refresh rate and leave out the colour and panning fields.
fn known_size(size: u16) -> bool {
    let shortest = std::mem::offset_of!(DEVMODEW, dmDisplayFrequency) + size_of::<u32>();
    (shortest..=size_of::<DEVMODEW>()).contains(&usize::from(size))
}

pub fn change(adapter: &[u16; 32], mode: &DEVMODEW, flags: CDS_TYPE) -> i32 {
    if adapter[0] == 0
        || !adapter.contains(&0)
        || !known_size(mode.dmSize)
        || mode.dmDriverExtra != 0
        || !matches!(flags, CDS_TEST | CDS_UPDATEREGISTRY)
    {
        return DISP_CHANGE_BADPARAM;
    }
    unsafe { ChangeDisplaySettingsExW(adapter.as_ptr(), mode, std::ptr::null_mut(), flags, null()) }
}

/// # Safety
/// Device must contain length UTF-16 units. Mode must point to a complete DEVMODEW.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_display_change(
    device: *const u16,
    length: u32,
    mode: *const DEVMODEW,
    size: u32,
    test: u32,
) -> i32 {
    if device.is_null()
        || mode.is_null()
        || size as usize != size_of::<DEVMODEW>()
        || !(1..32).contains(&length)
        || test > 1
    {
        return DISP_CHANGE_BADPARAM;
    }
    let mut adapter = [0; 32];
    let name = unsafe { std::slice::from_raw_parts(device, length as usize) };
    if name.contains(&0) {
        return DISP_CHANGE_BADPARAM;
    }
    adapter[..name.len()].copy_from_slice(name);
    change(
        &adapter,
        unsafe { &*mode },
        if test == 1 {
            CDS_TEST
        } else {
            CDS_UPDATEREGISTRY
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_record_sizes_of_windows_are_accepted() {
        assert!(known_size(188) && known_size(220));
        assert!(!known_size(0) && !known_size(187) && !known_size(221));
    }

    /// CDS_TEST asks the driver and never changes the screen.
    #[test]
    fn windows_accepts_the_current_rate_of_every_screen() {
        for screen in screens() {
            let mut mode = screen.mode;
            mode.dmFields = DM_DISPLAYFREQUENCY;
            let code = change(&screen.adapter, &mode, CDS_TEST);
            assert_eq!(code, DISP_CHANGE_SUCCESSFUL, "{}", screen.label);
        }
    }
}
