//! The small message that answers a key at once.
//!
//! Windows shows its own notifications seconds after the request and one after
//! the other: three presses of the plan key took about ten seconds to report.
//! This window is drawn here, appears with the press, and never takes the focus
//! or the mouse.
use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

#[path = "emoji.rs"]
pub(crate) mod emoji;

const CLASS: *const u16 = w!("WinhanceFlyoutV1");
const HIDE: usize = 1;
const FADE: usize = 2;
/// How long a settled message stays, and the most a waiting one stays.
const STAY: u32 = 2000;
const WAIT: u32 = 10_000;

// Sizes for a screen at 100%.
const HEIGHT: i32 = 84;
const PAD: i32 = 14;
const ICON: i32 = 56;
const GAP: i32 = 14;
/// The side without a symbol needs more air to look even.
const TAIL: i32 = 24;
const NARROWEST: i32 = 296;
const WIDEST: i32 = 520;
/// Clear of the volume and brightness message of Windows, which sits lower.
const ABOVE: i32 = 84;
const EDGE: i32 = 12;

/// The picture beside the words. Windows draws it, with its own colour emoji.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    Performance,
    #[default]
    Balanced,
    Saver,
    Locked,
    Unlocked,
}

impl Symbol {
    /// From the kind Windows gives the plan. Unknown kinds count as balanced.
    pub fn of_plan(personality: Option<u32>) -> Self {
        match personality {
            Some(0) => Self::Saver,
            Some(1) => Self::Performance,
            _ => Self::Balanced,
        }
    }

    pub fn emoji(self) -> &'static str {
        match self {
            Self::Performance => "\u{26A1}",
            Self::Balanced => "\u{2696}\u{FE0F}",
            Self::Saver => "\u{1F50B}",
            Self::Locked => "\u{1F512}",
            Self::Unlocked => "\u{1F513}",
        }
    }

    /// A quiet tint behind the symbol, for light and for dark.
    pub fn tint(self, light: bool) -> u32 {
        match (self, light) {
            (Self::Performance, true) => 0xfff1cc,
            (Self::Performance, false) => 0x463a1c,
            (Self::Balanced, true) => 0xe0ecfa,
            (Self::Balanced, false) => 0x23384d,
            (Self::Saver, true) => 0xdff3dc,
            (Self::Saver, false) => 0x263f2a,
            (_, true) => 0xeaeaea,
            (_, false) => 0x3d3d3d,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Colours {
    back: u32,
    line: u32,
    ink: u32,
    faint: u32,
    light: bool,
    /// High contrast shows the symbol without a tint.
    plain: bool,
}

#[derive(Default)]
struct Words {
    symbol: Symbol,
    main: Vec<u16>,
    sub: Vec<u16>,
    colours: Colours,
    dpi: u32,
    alpha: u8,
}

thread_local! { static WORDS: RefCell<Words> = RefCell::new(Words::default()); }

fn scale(units: i32, dpi: u32) -> i32 {
    (units * dpi as i32 + 48) / 96
}

fn colorref(rgb: u32) -> u32 {
    (rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The rectangle for a message whose longest line is `text` pixels wide:
/// centred near the bottom of the work area and never outside it.
fn place(work: RECT, text: i32, dpi: u32) -> RECT {
    let room = (work.right - work.left - 2 * scale(EDGE, dpi)).max(1);
    let wanted = scale(PAD + ICON + GAP + TAIL, dpi) + text;
    let width = wanted
        .clamp(scale(NARROWEST, dpi), scale(WIDEST, dpi))
        .min(room);
    let height = scale(HEIGHT, dpi).min((work.bottom - work.top).max(1));
    let left = work.left + (work.right - work.left - width) / 2;
    let top = (work.bottom - scale(ABOVE, dpi) - height).max(work.top);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn colours() -> Colours {
    let mut high = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut light = 1u32;
    let mut size = size_of::<u32>() as u32;
    unsafe {
        let asked =
            SystemParametersInfoW(SPI_GETHIGHCONTRAST, high.cbSize, (&raw mut high).cast(), 0);
        if asked != 0 && high.dwFlags & HCF_HIGHCONTRASTON != 0 {
            let system = |index| colorref(GetSysColor(index));
            return Colours {
                back: system(COLOR_WINDOW),
                line: system(COLOR_WINDOWTEXT),
                ink: system(COLOR_WINDOWTEXT),
                faint: system(COLOR_WINDOWTEXT),
                light: true,
                plain: true,
            };
        }
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut size,
        );
    }
    theme(light != 0)
}

fn theme(light: bool) -> Colours {
    if !light {
        Colours {
            back: 0x2c2c2c,
            line: 0x4a4a4a,
            ink: 0xffffff,
            faint: 0xc0c0c0,
            light,
            plain: false,
        }
    } else {
        Colours {
            back: 0xf9f9f9,
            line: 0xc8c8c8,
            ink: 0x1b1b1b,
            faint: 0x5c5c5c,
            light,
            plain: false,
        }
    }
}

fn font(px: i32, dpi: u32, weight: i32, face: *const u16) -> HFONT {
    unsafe {
        CreateFontW(
            -scale(px, dpi),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            face,
        )
    }
}

fn main_font(dpi: u32) -> HFONT {
    font(18, dpi, 600, w!("Segoe UI Semibold"))
}

fn sub_font(dpi: u32) -> HFONT {
    font(13, dpi, 400, w!("Segoe UI"))
}

fn width_of(dc: HDC, font: HFONT, text: &[u16]) -> i32 {
    let mut size = SIZE::default();
    unsafe {
        let old = SelectObject(dc, font);
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
        SelectObject(dc, old);
        DeleteObject(font);
    }
    size.cx
}

fn draw(dc: HDC, area: RECT, words: &Words) {
    let dpi = words.dpi;
    let c = words.colours;
    let line = |font: HFONT, colour: u32, text: &[u16], mut rect: RECT, flags: u32| unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, colorref(colour));
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut rect, flags);
        SelectObject(dc, old);
        DeleteObject(font);
    };
    unsafe {
        let brush = CreateSolidBrush(colorref(c.back));
        FillRect(dc, &area, brush);
        DeleteObject(brush);
        SetBkMode(dc, TRANSPARENT as i32);
    }
    let side = scale(ICON, dpi);
    let left = scale(PAD, dpi);
    let top = (area.bottom - side) / 2;
    let tile = RECT {
        left,
        top,
        right: left + side,
        bottom: top + side,
    };
    let tint = (!c.plain).then(|| words.symbol.tint(c.light));
    // Without the picture the words still say everything.
    let _ = emoji::draw(dc, tile, words.symbol.emoji(), tint, c.back);
    let text_left = tile.right + scale(GAP, dpi);
    let text_right = area.right - scale(PAD, dpi);
    let row = |top: i32, bottom: i32| RECT {
        left: text_left,
        top: scale(top, dpi),
        right: text_right,
        bottom: scale(bottom, dpi),
    };
    let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    line(main_font(dpi), c.ink, &words.main, row(17, 43), flags);
    line(sub_font(dpi), c.faint, &words.sub, row(43, 65), flags);
}

fn paint(window: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut ps);
        let mut area = RECT::default();
        GetClientRect(window, &mut area);
        // Drawn in one go, so a change of words never flickers.
        let memory = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, area.right.max(1), area.bottom.max(1));
        let old = SelectObject(memory, bitmap);
        WORDS.with_borrow(|words| draw(memory, area, words));
        BitBlt(dc, 0, 0, area.right, area.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(window, &ps);
    }
}

fn animated() -> bool {
    let mut on = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                paint(window);
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_TIMER if wparam == HIDE => {
                KillTimer(window, HIDE);
                if animated() {
                    SetTimer(window, FADE, 16, None);
                } else {
                    ShowWindow(window, SW_HIDE);
                    emoji::release();
                }
                0
            }
            WM_TIMER if wparam == FADE => {
                let alpha = WORDS.with_borrow_mut(|words| {
                    words.alpha = words.alpha.saturating_sub(40);
                    words.alpha
                });
                if alpha == 0 {
                    KillTimer(window, FADE);
                    ShowWindow(window, SW_HIDE);
                    emoji::release();
                } else {
                    SetLayeredWindowAttributes(window, 0, alpha, LWA_ALPHA);
                }
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

fn create() -> HWND {
    unsafe {
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: CLASS,
            ..Default::default()
        };
        // Fails harmlessly when this process registered the class before.
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            CLASS,
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if !window.is_null() {
            let round = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const round).cast(),
                size_of::<i32>() as u32,
            );
        }
        window
    }
}

pub struct Flyout {
    window: HWND,
}

impl Flyout {
    pub const fn new() -> Self {
        Self { window: null_mut() }
    }

    /// Shows the two lines now, in place of any message still on screen.
    /// A waiting message stays until its result replaces it.
    pub fn say(&mut self, symbol: Symbol, main: &str, sub: &str, waiting: bool) {
        if self.window.is_null() {
            self.window = create();
        }
        let window = self.window;
        if window.is_null() {
            return;
        }
        unsafe {
            // The screen the user is looking at.
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return;
            }
            let (mut dpi, mut vertical) = (96u32, 96u32);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical);
            // The words are also the window's name, for screen readers.
            let name: Vec<u16> = format!("{main}. {sub}").encode_utf16().chain([0]).collect();
            SetWindowTextW(window, name.as_ptr());
            let (main, sub) = (wide(main), wide(sub));
            let dc = GetDC(null_mut());
            let text = width_of(dc, main_font(dpi), &main).max(width_of(dc, sub_font(dpi), &sub));
            ReleaseDC(null_mut(), dc);
            let spot = place(info.rcWork, text, dpi);
            let colours = colours();
            WORDS.with_borrow_mut(|words| {
                *words = Words {
                    symbol,
                    main,
                    sub,
                    colours,
                    dpi,
                    alpha: 255,
                }
            });
            let line = colorref(colours.line);
            DwmSetWindowAttribute(
                window,
                DWMWA_BORDER_COLOR as u32,
                (&raw const line).cast(),
                size_of::<u32>() as u32,
            );
            KillTimer(window, FADE);
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
            SetWindowPos(
                window,
                HWND_TOPMOST,
                spot.left,
                spot.top,
                spot.right - spot.left,
                spot.bottom - spot.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(window, null(), 0);
            UpdateWindow(window);
            SetTimer(window, HIDE, if waiting { WAIT } else { STAY }, None);
        }
    }

    pub fn hide(&mut self) {
        if !self.window.is_null() {
            unsafe {
                KillTimer(self.window, HIDE);
                KillTimer(self.window, FADE);
                ShowWindow(self.window, SW_HIDE);
                emoji::release();
            }
        }
    }
}

impl Drop for Flyout {
    fn drop(&mut self) {
        emoji::release();
        if !self.window.is_null() {
            unsafe { DestroyWindow(self.window) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn the_message_stays_inside_the_work_area_at_every_size_and_scale() {
        let screens = [
            area(0, 0, 1920, 1032),
            area(0, 0, 1366, 720),
            area(-1280, 200, 0, 1184),
            area(0, 0, 300, 200),
            area(1920, -400, 4480, 1000),
        ];
        for work in screens {
            for dpi in [96, 120, 144, 168, 192] {
                for text in [0, 40, 180, 600, 5000] {
                    let spot = place(work, text, dpi);
                    let sides = |r: RECT| (r.left, r.top, r.right, r.bottom);
                    let name = format!("{:?} {dpi} {text}: {:?}", sides(work), sides(spot));
                    assert!(spot.left >= work.left && spot.right <= work.right, "{name}");
                    assert!(spot.top >= work.top && spot.bottom <= work.bottom, "{name}");
                    assert!(spot.right > spot.left && spot.bottom > spot.top, "{name}");
                    // Centred, to the pixel that an odd width allows.
                    let (before, after) = (spot.left - work.left, work.right - spot.right);
                    assert!((before - after).abs() <= 1, "{name}");
                }
            }
        }
    }

    #[test]
    fn the_message_grows_with_its_words_between_two_limits() {
        let work = area(0, 0, 1920, 1032);
        let width = |text| {
            let spot = place(work, text, 96);
            spot.right - spot.left
        };
        assert_eq!(width(0), NARROWEST);
        assert_eq!(width(200), PAD + ICON + GAP + TAIL + 200);
        assert_eq!(width(5000), WIDEST);
        // The same message at 150% is one and a half times as large.
        let spot = place(work, 330, 144);
        assert_eq!(
            spot.right - spot.left,
            (PAD + ICON + GAP + TAIL) * 3 / 2 + 330
        );
        assert_eq!(spot.bottom - spot.top, HEIGHT * 3 / 2);
        assert_eq!(work.bottom - spot.bottom, ABOVE * 3 / 2);
    }

    /// Every message, light and dark, at five scales: the words fit whole and
    /// are drawn. `WINHANCE_FLYOUT_OUT` keeps the pictures.
    #[test]
    fn every_message_fits_and_is_drawn_at_every_scale_in_both_themes() {
        let messages = [
            (
                Symbol::Performance,
                "Elevado desempenho",
                "A mudar o plano de energia…",
            ),
            (
                Symbol::Balanced,
                "Equilibrado",
                "Não foi possível mudar de plano",
            ),
            (
                Symbol::Saver,
                "Poupança de energia",
                "Plano de energia ativo",
            ),
            (
                Symbol::Unlocked,
                "Tecla Windows desbloqueada",
                "Volta a funcionar como sempre.",
            ),
            (
                Symbol::Locked,
                "Tecla Windows bloqueada",
                "Prima a mesma tecla para a desbloquear.",
            ),
        ];
        let out = std::env::var_os("WINHANCE_FLYOUT_OUT").map(std::path::PathBuf::from);
        unsafe {
            let screen = GetDC(null_mut());
            for dpi in [96, 120, 144, 168, 192] {
                for light in [false, true] {
                    for (index, (symbol, main, sub)) in messages.iter().enumerate() {
                        let (main, sub) = (wide(main), wide(sub));
                        let text = width_of(screen, main_font(dpi), &main).max(width_of(
                            screen,
                            sub_font(dpi),
                            &sub,
                        ));
                        let spot = place(area(0, 0, 3840, 2000), text, dpi);
                        let (w, h) = (spot.right - spot.left, spot.bottom - spot.top);
                        let room = w - scale(PAD, dpi) * 2 - scale(ICON, dpi) - scale(GAP, dpi);
                        assert!(room >= text, "{index} at {dpi}: {text} in {room}");
                        let words = Words {
                            symbol: *symbol,
                            main,
                            sub,
                            colours: theme(light),
                            dpi,
                            alpha: 255,
                        };
                        let info = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: w,
                                biHeight: -h,
                                biPlanes: 1,
                                biBitCount: 32,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        let mut bits = null_mut();
                        let dc = CreateCompatibleDC(screen);
                        let bitmap =
                            CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                        let old = SelectObject(dc, bitmap);
                        draw(dc, area(0, 0, w, h), &words);
                        GdiFlush();
                        let pixels =
                            std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
                        let back = words.colours.back;
                        let marks = |top: i32, bottom: i32, left: i32| {
                            (scale(top, dpi)..scale(bottom, dpi))
                                .flat_map(|y| (left..w).map(move |x| (y * w + x) as usize))
                                .filter(|&at| pixels[at] & 0xff_ffff != back)
                                .count()
                        };
                        let words_left = scale(PAD + ICON + GAP, dpi);
                        assert!(marks(17, 43, words_left) > 100, "{index} at {dpi}");
                        assert!(marks(43, 65, words_left) > 100, "{index} at {dpi}");
                        // Nothing touches the right edge or the rows above and below.
                        assert_eq!(
                            marks(0, HEIGHT, w - scale(PAD, dpi) + 2),
                            0,
                            "{index} at {dpi}"
                        );
                        assert_eq!(
                            marks(0, 13, 0) + marks(71, HEIGHT, 0),
                            0,
                            "{index} at {dpi}"
                        );
                        // The symbol has colour: some pixels are far from grey and tint.
                        let tint = symbol.tint(light);
                        let far = |a: u32, b: u32| {
                            (0..3)
                                .map(|i| (a >> (8 * i) & 255).abs_diff(b >> (8 * i) & 255))
                                .sum::<u32>()
                        };
                        let coloured = (0..h)
                            .flat_map(|y| {
                                (0..scale(PAD + ICON, dpi)).map(move |x| (y * w + x) as usize)
                            })
                            .filter(|&at| far(pixels[at], tint) > 90 && far(pixels[at], back) > 90)
                            .count() as i32;
                        assert!(
                            coloured > scale(ICON, dpi).pow(2) / 20,
                            "{symbol:?} {dpi}: {coloured}"
                        );
                        if let Some(out) = &out {
                            let raw = pixels.iter().flat_map(|p| p.to_le_bytes());
                            let name = format!("{dpi}-{light}-{index}-{w}x{h}.bgra");
                            std::fs::write(out.join(name), raw.collect::<Vec<u8>>()).unwrap();
                        }
                        SelectObject(dc, old);
                        DeleteObject(bitmap);
                        DeleteDC(dc);
                    }
                }
            }
            ReleaseDC(null_mut(), screen);
        }
    }

    #[test]
    fn each_kind_of_plan_has_its_symbol() {
        let of = |kind| Symbol::of_plan(kind).emoji();
        assert_eq!(of(Some(1)), "⚡");
        assert_eq!(of(Some(2)), "⚖️");
        assert_eq!(of(Some(0)), "🔋");
        assert_eq!(of(None), "⚖️");
    }
}
