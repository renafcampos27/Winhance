//! Where the window was when it closed, so that it opens there again.
use super::*;
use windows_sys::Win32::System::Registry::*;

const KEY: *const u16 = w!("Software\\renafcampos27\\WinhanceEnergy");

/// Left, top, width and height on the screen, in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximised: bool,
}
impl Place {
    fn parse(text: &str) -> Option<Self> {
        let numbers: Vec<i32> = text.split(',').map_while(|n| n.trim().parse().ok()).collect();
        let [x, y, width, height, maximised] = numbers[..] else {
            return None;
        };
        // A damaged entry must not make the window useless.
        let sane = |n: i32| (-100_000..=100_000).contains(&n);
        (sane(x) && sane(y) && (1..=100_000).contains(&width) && (1..=100_000).contains(&height))
            .then_some(Self {
                x,
                y,
                width,
                height,
                maximised: maximised == 1,
            })
    }
    fn text(&self) -> String {
        let Self {
            x,
            y,
            width,
            height,
            maximised,
        } = *self;
        format!("{x},{y},{width},{height},{}", i32::from(maximised))
    }
    /// The same window inside a work area. A screen may have got smaller.
    pub fn inside(mut self, work: RECT, least: (i32, i32)) -> Self {
        let room = (work.right - work.left, work.bottom - work.top);
        self.width = self.width.max(least.0).min(room.0);
        self.height = self.height.max(least.1).min(room.1);
        self.x = self.x.clamp(work.left, work.right - self.width);
        self.y = self.y.clamp(work.top, work.bottom - self.height);
        self
    }
}

/// Off-screen checks keep their own entry, and only when they ask for one.
fn name() -> Option<Vec<u16>> {
    if !offscreen() {
        return Some(wide("Window"));
    }
    let test = std::env::var("WINHANCE_TEST_PLACE").ok()?;
    Some(wide(&format!("Window-test-{test}")))
}
fn work_area(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info)
}

/// The least size of the window, cut to the screen that it is on.
pub fn least_size(h: HWND, wanted: (i32, i32)) -> (i32, i32) {
    let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    match work_area(monitor) {
        Some(info) => fit_least(wanted, info.rcWork),
        None => wanted,
    }
}
fn fit_least(wanted: (i32, i32), work: RECT) -> (i32, i32) {
    (
        wanted.0.min(work.right - work.left),
        wanted.1.min(work.bottom - work.top),
    )
}

/// None on the first start, and when the screen of last time is gone.
pub fn read(least: (i32, i32)) -> Option<Place> {
    let name = name()?;
    let mut text = [0u16; 80];
    let mut bytes = size_of_val(&text) as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if found != 0 {
        return None;
    }
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    let place = Place::parse(&String::from_utf16_lossy(&text[..end]))?;
    let area = RECT {
        left: place.x,
        top: place.y,
        right: place.x + place.width,
        bottom: place.y + place.height,
    };
    unsafe {
        // Off-screen checks have no screen under them and only keep the size.
        let monitor = if offscreen() {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromRect(&area, MONITOR_DEFAULTTONULL)
        };
        if monitor.is_null() {
            return None;
        }
        Some(place.inside(work_area(monitor)?.rcWork, least))
    }
}

pub fn save(h: HWND) {
    let Some(name) = name() else {
        return;
    };
    unsafe {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(h, &mut placement) == 0 {
            return;
        }
        let mut area = placement.rcNormalPosition;
        // That rectangle leaves out the taskbar when it is at the top or on the left.
        if let Some(info) = work_area(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) {
            let shift = (
                info.rcWork.left - info.rcMonitor.left,
                info.rcWork.top - info.rcMonitor.top,
            );
            OffsetRect(&mut area, shift.0, shift.1);
        }
        let minimised = placement.showCmd == SW_SHOWMINIMIZED as u32;
        let place = Place {
            x: area.left,
            y: area.top,
            width: area.right - area.left,
            height: area.bottom - area.top,
            maximised: placement.showCmd == SW_SHOWMAXIMIZED as u32
                || (minimised && placement.flags & WPF_RESTORETOMAXIMIZED != 0),
        };
        let text = wide(&place.text());
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            name.as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            (text.len() * 2) as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WORK: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    #[test]
    fn a_saved_place_is_read_back_and_damaged_text_is_refused() {
        let place = Place {
            x: -8,
            y: 120,
            width: 1450,
            height: 1000,
            maximised: true,
        };
        assert_eq!(Place::parse(&place.text()), Some(place));
        for bad in ["", "1,2,3", "1,2,3,4,5,6", "a,b,c,d,e", "0,0,0,500,0", "0,0,900,-5,0"] {
            assert_eq!(Place::parse(bad), None, "{bad}");
        }
        assert_eq!(Place::parse("0,0,99999999,500,0"), None);
    }
    #[test]
    fn the_least_size_never_exceeds_a_small_screen() {
        // 1080 lines at 175 percent: the usual least height of 1120 pixels does not fit.
        assert_eq!(fit_least((1330, 1120), WORK), (1330, 1040));
        // 1366 by 768 at 125 percent.
        let small = RECT {
            left: 0,
            top: 0,
            right: 1366,
            bottom: 728,
        };
        assert_eq!(fit_least((950, 800), small), (950, 728));
        assert_eq!(fit_least((950, 800), WORK), (950, 800));
    }
    #[test]
    fn the_window_always_ends_inside_the_screen_and_keeps_a_usable_size() {
        let least = (950, 800);
        let inside = |x, y, width, height| {
            Place {
                x,
                y,
                width,
                height,
                maximised: false,
            }
            .inside(WORK, least)
        };
        // A place that fits is not touched.
        let same = inside(100, 20, 1450, 1000);
        assert_eq!((same.x, same.y, same.width, same.height), (100, 20, 1450, 1000));
        for (x, y, width, height) in [
            (1800, 900, 1450, 1000),
            (-500, -300, 1450, 1000),
            (0, 0, 4000, 3000),
            (300, 300, 10, 10),
        ] {
            let p = inside(x, y, width, height);
            assert!(p.x >= 0 && p.y >= 0, "{p:?}");
            assert!(p.x + p.width <= 1920 && p.y + p.height <= 1040, "{p:?}");
            assert!(p.width >= least.0 && p.height >= least.1, "{p:?}");
        }
    }
}
