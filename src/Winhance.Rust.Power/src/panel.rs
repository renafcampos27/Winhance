//! Recover a stale built-in panel interface without guessing by model or display number.
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Devices::Display::*;
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};

struct Target {
    path: String,
    technology: i32,
}

fn active_targets() -> Option<Vec<Target>> {
    for _ in 0..2 {
        let (mut count, mut mode_count) = (0, 0);
        let status = unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut count, &mut mode_count)
        };
        if status != ERROR_SUCCESS || count == 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                null_mut(),
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status != ERROR_SUCCESS {
            return None;
        }
        let mut targets = Vec::new();
        for path in paths.into_iter().take(count as usize) {
            let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } != 0 {
                return None;
            }
            let end = name.monitorDevicePath.iter().position(|&unit| unit == 0)?;
            if end == 0 {
                return None;
            }
            targets.push(Target {
                path: String::from_utf16(&name.monitorDevicePath[..end]).ok()?,
                technology: path.targetInfo.outputTechnology,
            });
        }
        return Some(targets);
    }
    None
}

// Example instance: 4&abcd1234&1&UID123. Only the numeric segment just
// before UID may change. The parent, panel model and output UID must agree.
fn identity(path: &str) -> Option<(&str, &str, &str)> {
    let path = path.strip_prefix(r"\\?\display#")?;
    let path = path.strip_suffix("#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}")?;
    let (model, instance) = path.split_once('#')?;
    let (parent, uid) = instance.rsplit_once("&uid")?;
    let (parent, index) = parent.rsplit_once('&')?;
    let (level, hash) = parent.split_once('&')?;
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if model.len() != 7
        || !model.bytes().all(|c| c.is_ascii_alphanumeric())
        || !numeric(level)
        || hash.is_empty()
        || !hash.bytes().all(|c| c.is_ascii_hexdigit())
        || !numeric(index)
        || !numeric(uid)
    {
        return None;
    }
    Some((model, parent, uid))
}

fn match_panel<'a>(saved: &str, targets: &'a [Target]) -> Option<&'a str> {
    let key = identity(saved)?;
    let mut same_model = targets.iter().filter(|target| {
        target
            .path
            .split('#')
            .nth(1)
            .is_some_and(|model| model.eq_ignore_ascii_case(key.0))
    });
    let panel = same_model.next()?;
    if same_model.next().is_some()
        || !matches!(
            panel.technology,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
        )
    {
        return None;
    }
    let current = panel.path.to_ascii_lowercase();
    (current != saved && identity(&current)? == key).then_some(panel.path.as_str())
}

pub fn replacement(saved: &str) -> Option<String> {
    let saved = saved.to_ascii_lowercase();
    identity(&saved)?;
    match_panel(&saved, &active_targets()?).map(str::to_owned)
}

/// # Safety
/// The caller supplies readable UTF-16 input and a writable buffer of capacity UTF-16 units.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_panel_replacement(
    input: *const u16,
    length: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    if input.is_null() || output.is_null() || length == 0 || length >= 128 {
        return 0;
    }
    let Ok(saved) = String::from_utf16(unsafe { std::slice::from_raw_parts(input, length) }) else {
        return 0;
    };
    let Some(current) = replacement(&saved) else {
        return 0;
    };
    let units: Vec<u16> = current.encode_utf16().collect();
    if units.len() > capacity {
        return 0;
    }
    unsafe { std::ptr::copy_nonoverlapping(units.as_ptr(), output, units.len()) };
    units.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str =
        r"\\?\display#abc1234#4&abcd1234&1&uid123#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

    fn panel() -> Target {
        Target {
            path: OLD.replace("&1&", "&2&").to_ascii_uppercase(),
            technology: DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
        }
    }

    #[test]
    fn only_a_unique_internal_panel_with_the_same_parent_and_uid_can_move() {
        let targets = [panel()];
        assert_eq!(match_panel(OLD, &targets), Some(targets[0].path.as_str()));
        for other in [
            OLD.replace("abc1234", "xyz1234"),
            OLD.replace("uid123", "uid321"),
            OLD.replace("abcd1234", "deadbeef"),
            OLD.replace("&1&", "&x&"),
            OLD.replace("&1&", "&2&"),
        ] {
            assert!(match_panel(&other, &targets).is_none());
        }
        let external = Target {
            technology: DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI,
            ..panel()
        };
        assert!(match_panel(OLD, std::slice::from_ref(&external)).is_none());
        assert!(match_panel(OLD, &[external, panel()]).is_none());
        assert!(match_panel(OLD, &[]).is_none());
    }
}
