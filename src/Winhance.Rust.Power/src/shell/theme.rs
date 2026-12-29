//! Colours, fonts and drawing. Values follow the dark and light WinUI palettes
//! used by the original Winhance window.
use super::*;
use std::cell::Cell;
use std::collections::HashMap;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Accent,
    Good,
    Warn,
    Bad,
    Plain,
}

/// 0xRRGGBB colours.
#[derive(Clone, Copy)]
pub struct Palette {
    pub window: u32,
    pub panel: u32,
    pub card: u32,
    pub card_line: u32,
    pub control: u32,
    pub control_hover: u32,
    pub control_line: u32,
    pub ink: u32,
    pub soft: u32,
    pub faint: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub on_accent: u32,
    pub hover: u32,
    pub good: u32,
    pub good_back: u32,
    pub warn: u32,
    pub warn_back: u32,
    pub bad: u32,
    pub bad_back: u32,
    pub pill: u32,
    pub sections: [u32; 11],
}

const DARK: Palette = Palette {
    window: 0x202020,
    panel: 0x272727,
    card: 0x323232,
    card_line: 0x3a3a3a,
    control: 0x3e3e3e,
    control_hover: 0x484848,
    control_line: 0x525252,
    ink: 0xffffff,
    soft: 0xcfcfcf,
    faint: 0xa3a3a3,
    accent: 0x60cdff,
    accent_hover: 0x54b7e4,
    on_accent: 0x00121c,
    hover: 0x2d2d2d,
    good: 0x7fd66f,
    good_back: 0x2f3b2b,
    warn: 0xffc45c,
    warn_back: 0x433519,
    bad: 0xff99a4,
    bad_back: 0x442726,
    pill: 0x3e3e3e,
    sections: [
        0x60cdff, 0xffc83d, 0xb8a4ff, 0x5fd6b0, 0xff9f7a, 0x6fd3e3, 0x8fd16f, 0xff9a9a, 0xff9fd0,
        0x7fc4ff, 0xbdbdbd,
    ],
};
const LIGHT: Palette = Palette {
    window: 0xf3f3f3,
    panel: 0xfafafa,
    card: 0xffffff,
    card_line: 0xe3e3e3,
    control: 0xfbfbfb,
    control_hover: 0xf2f2f2,
    control_line: 0xc4c4c4,
    ink: 0x1b1b1b,
    soft: 0x505050,
    faint: 0x646464,
    accent: 0x005fb8,
    accent_hover: 0x1a6fc0,
    on_accent: 0xffffff,
    hover: 0xe9e9e9,
    good: 0x0f6b0f,
    good_back: 0xe2f4df,
    warn: 0x855000,
    warn_back: 0xfff4ce,
    bad: 0xb3261e,
    bad_back: 0xfde7e9,
    pill: 0xefefef,
    sections: [
        0x005fb8, 0x8f6200, 0x6246c4, 0x0a7355, 0xb5451b, 0x0b6a7a, 0x3b6e1a, 0xa4262c, 0xa8327a,
        0x00639c, 0x5a5a5a,
    ],
};

type Sizes = HashMap<(String, [i32; 4]), (i32, i32)>;
thread_local! {
    static SIZES: RefCell<Sizes> = RefCell::new(HashMap::new());
    static CURRENT: Cell<Palette> = const { Cell::new(DARK) };
    static FONTS: RefCell<HashMap<(i32, bool, bool), HFONT>> = RefCell::new(HashMap::new());
}
pub fn palette() -> Palette {
    CURRENT.get()
}
impl Palette {
    pub fn tone(&self, tone: Tone) -> (u32, u32) {
        match tone {
            Tone::Accent => (self.accent, self.pill),
            Tone::Good => (self.good, self.good_back),
            Tone::Warn => (self.warn, self.warn_back),
            Tone::Bad => (self.bad, self.bad_back),
            Tone::Plain => (self.soft, self.pill),
        }
    }
}
pub fn colorref(rgb: u32) -> u32 {
    (rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16
}

fn high_contrast() -> Option<Palette> {
    let mut high = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            high.cbSize,
            (&mut high as *mut HIGHCONTRASTW).cast(),
            0,
        ) == 0
            || high.dwFlags & HCF_HIGHCONTRASTON == 0
        {
            return None;
        }
        let [ink, back, mark, on] = [
            COLOR_WINDOWTEXT,
            COLOR_WINDOW,
            COLOR_HIGHLIGHT,
            COLOR_HIGHLIGHTTEXT,
        ]
        .map(|index| colorref(GetSysColor(index)));
        Some(Palette {
            window: back,
            panel: back,
            card: back,
            card_line: ink,
            control: back,
            control_hover: back,
            control_line: ink,
            ink,
            soft: ink,
            faint: ink,
            accent: mark,
            accent_hover: mark,
            on_accent: on,
            hover: back,
            good: ink,
            good_back: back,
            warn: ink,
            warn_back: back,
            bad: ink,
            bad_back: back,
            pill: back,
            sections: [ink; 11],
        })
    }
}

/// Applies the theme to the frame, scroll bars and popup menus too.
pub fn apply(main: HWND, light: bool) {
    CURRENT.set(high_contrast().unwrap_or(if light { LIGHT } else { DARK }));
    let dark = i32::from(!light && high_contrast().is_none());
    let caption = colorref(palette().window);
    unsafe {
        let set = |key: i32, value: *const i32| {
            DwmSetWindowAttribute(main, key as u32, value.cast(), 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, &dark);
        if high_contrast().is_none() {
            set(DWMWA_CAPTION_COLOR, (&caption as *const u32).cast());
        }
        // Popup menus have no documented dark switch. Without it they stay light.
        let library = LoadLibraryW(w!("uxtheme.dll"));
        if !library.is_null() {
            if let Some(mode) = GetProcAddress(library, 135usize as *const u8) {
                let mode: extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
                mode(if dark == 1 { 2 } else { 3 });
            }
            if let Some(flush) = GetProcAddress(library, 136usize as *const u8) {
                let flush: extern "system" fn() = std::mem::transmute(flush);
                flush();
            }
        }
    }
}
pub fn theme_control(hwnd: HWND) {
    let light = CURRENT.get().window == LIGHT.window;
    unsafe {
        windows_sys::Win32::UI::Controls::SetWindowTheme(
            hwnd,
            if light {
                w!("Explorer")
            } else {
                w!("DarkMode_Explorer")
            },
            null(),
        );
    }
}

pub fn font(px: i32, strong: bool, icon: bool) -> HFONT {
    FONTS.with_borrow_mut(|fonts| {
        *fonts.entry((px, strong, icon)).or_insert_with(|| unsafe {
            let face = if icon {
                w!("Segoe Fluent Icons")
            } else if strong {
                w!("Segoe UI Semibold")
            } else {
                w!("Segoe UI")
            };
            CreateFontW(
                -px,
                0,
                0,
                0,
                if strong { 600 } else { 400 },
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
        })
    })
}
pub fn clear_fonts() {
    FONTS.with_borrow_mut(|fonts| {
        for (_, font) in fonts.drain() {
            unsafe { DeleteObject(font) };
        }
    });
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// A 32-bit buffer. All coordinates are in 96 dpi units.
pub struct Canvas {
    pub dc: HDC,
    bits: *mut u32,
    width: i32,
    height: i32,
    left: i32,
    top: i32,
    dpi: i32,
    /// Units that stand for the last pixel column and row. Rounding to units
    /// and back can be one pixel off, which would cut the border of a control.
    whole: Option<(i32, i32)>,
}
impl Canvas {
    fn px(&self, r: Rect) -> RECT {
        let (right, bottom) = (r.x + r.w, r.y + r.h);
        let mut area = RECT {
            left: scale(r.x, self.dpi) - self.left,
            top: scale(r.y, self.dpi) - self.top,
            right: scale(right, self.dpi) - self.left,
            bottom: scale(bottom, self.dpi) - self.top,
        };
        if let Some((width, height)) = self.whole {
            if right == width {
                area.right = self.width;
            }
            if bottom == height {
                area.bottom = self.height;
            }
        }
        area
    }
    /// A shape given in pixels of the window, for what follows the pointer.
    pub fn round_px(&self, r: RECT, color: u32) {
        let area = RECT {
            left: r.left - self.left,
            top: r.top - self.top,
            right: r.right - self.left,
            bottom: r.bottom - self.top,
        };
        self.shape(area, (r.right - r.left) as f32 / 2.0, color);
    }
    /// The pixels that `r` covers, for a picture that is made to measure.
    pub fn place(&self, r: Rect) -> RECT {
        self.px(r)
    }
    /// A square picture with its top left corner at `x`, `y` of `place`.
    pub fn picture(&self, x: i32, y: i32, side: i32, pixels: &[u32]) {
        unsafe { GdiFlush() };
        for (index, pixel) in pixels.iter().enumerate() {
            let (px, py) = (x + index as i32 % side, y + index as i32 / side);
            if (0..self.width).contains(&px) && (0..self.height).contains(&py) {
                unsafe { *self.bits.add((py * self.width + px) as usize) = *pixel };
            }
        }
    }
    pub fn fill(&self, r: Rect, color: u32) {
        self.shape(self.px(r), 0.0, color);
    }
    pub fn round(&self, r: Rect, radius: i32, color: u32, line: Option<u32>) {
        let area = self.px(r);
        let radius = scale(radius, self.dpi) as f32;
        let Some(line) = line else {
            return self.shape(area, radius, color);
        };
        self.shape(area, radius, line);
        let edge = scale(1, self.dpi).max(1);
        self.shape(
            RECT {
                left: area.left + edge,
                top: area.top + edge,
                right: area.right - edge,
                bottom: area.bottom - edge,
            },
            (radius - edge as f32).max(0.0),
            color,
        );
    }
    /// Fills a rectangle with anti-aliased corners, which GDI cannot draw.
    fn shape(&self, r: RECT, radius: f32, color: u32) {
        unsafe { GdiFlush() };
        let half = (
            (r.right - r.left) as f32 / 2.0,
            (r.bottom - r.top) as f32 / 2.0,
        );
        let radius = radius.min(half.0).min(half.1).max(0.0);
        let center = (r.left as f32 + half.0, r.top as f32 + half.1);
        for y in r.top.max(0)..r.bottom.min(self.height) {
            let qy = (y as f32 + 0.5 - center.1).abs() - (half.1 - radius);
            for x in r.left.max(0)..r.right.min(self.width) {
                let pixel = unsafe { &mut *self.bits.add((y * self.width + x) as usize) };
                let qx = (x as f32 + 0.5 - center.0).abs() - (half.0 - radius);
                if qx <= 0.0 || qy <= 0.0 {
                    *pixel = color;
                    continue;
                }
                let cover = (radius + 0.5 - (qx * qx + qy * qy).sqrt()).clamp(0.0, 1.0);
                *pixel = blend(*pixel, color, cover);
            }
        }
    }
    pub fn text(&self, text: &str, r: Rect, size: i32, color: u32, strong: bool, format: u32) {
        self.write(
            text,
            r,
            font(scale(size, self.dpi), strong, false),
            color,
            format,
        );
    }
    pub fn icon(&self, glyph: &str, r: Rect, size: i32, color: u32) {
        self.write(
            glyph,
            r,
            font(scale(size, self.dpi), false, true),
            color,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    fn write(&self, text: &str, r: Rect, font: HFONT, color: u32, format: u32) {
        let mut area = self.px(r);
        unsafe {
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, colorref(color));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut area,
                format | DT_NOPREFIX,
            );
            SelectObject(self.dc, old);
        }
    }
}
fn blend(back: u32, front: u32, cover: f32) -> u32 {
    let mix = |shift: u32| {
        let (a, b) = ((back >> shift & 255) as f32, (front >> shift & 255) as f32);
        ((a + (b - a) * cover).round() as u32) << shift
    };
    mix(16) | mix(8) | mix(0)
}

/// Paints one pixel area through a buffer, so nothing flickers.
pub fn buffered(dc: HDC, area: RECT, dpi: i32, draw: impl FnOnce(&Canvas)) {
    paint_buffer(dc, area, dpi, None, draw);
}
/// For one control. Its size in units reaches the last pixel on every side.
pub fn buffered_whole(dc: HDC, area: RECT, dpi: i32, draw: impl FnOnce(&Canvas)) {
    let whole = (unscale(area.right, dpi), unscale(area.bottom, dpi));
    paint_buffer(dc, area, dpi, Some(whole), draw);
}
fn paint_buffer(
    dc: HDC,
    area: RECT,
    dpi: i32,
    whole: Option<(i32, i32)>,
    draw: impl FnOnce(&Canvas),
) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 {
        return;
    }
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            return;
        }
        let memory = CreateCompatibleDC(dc);
        let old = SelectObject(memory, bitmap);
        draw(&Canvas {
            dc: memory,
            bits: bits.cast(),
            width,
            height,
            left: area.left,
            top: area.top,
            dpi,
            whole,
        });
        BitBlt(
            dc, area.left, area.top, width, height, memory, 0, 0, SRCCOPY,
        );
        SelectObject(memory, old);
        DeleteDC(memory);
        DeleteObject(bitmap);
    }
}

/// Size in 96 dpi units. Long text wraps at the given width.
pub fn measure(text: &str, size: i32, strong: bool, width: i32, dpi: i32) -> (i32, i32) {
    let key = (text.to_owned(), [size, i32::from(strong), width, dpi]);
    if let Some(known) = SIZES.with_borrow(|sizes| sizes.get(&key).copied()) {
        return known;
    }
    let area = measure_now(text, size, strong, width, dpi);
    SIZES.with_borrow_mut(|sizes| {
        // Resizing the window asks for many widths, so start over now and then.
        if sizes.len() > 5000 {
            sizes.clear();
        }
        sizes.insert(key, area);
    });
    area
}
fn measure_now(text: &str, size: i32, strong: bool, width: i32, dpi: i32) -> (i32, i32) {
    let mut area = RECT {
        right: scale(width.max(1), dpi),
        ..Default::default()
    };
    unsafe {
        let dc = GetDC(null_mut());
        let old = SelectObject(dc, font(scale(size, dpi), strong, false));
        DrawTextW(
            dc,
            wide(text).as_ptr(),
            -1,
            &mut area,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        ReleaseDC(null_mut(), dc);
    }
    let units = |px: i32| (px * 96 + dpi - 1) / dpi;
    (units(area.right), units(area.bottom))
}

/// Shared colours for the few remaining dialogs.
pub unsafe fn dialog_color(message: u32, wp: usize) -> Option<isize> {
    let p = palette();
    let back = match message {
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => p.panel,
        WM_CTLCOLOREDIT => p.control,
        _ => return None,
    };
    unsafe {
        let dc = wp as HDC;
        SetTextColor(dc, colorref(p.ink));
        SetBkColor(dc, colorref(back));
        SetDCBrushColor(dc, colorref(back));
        Some(GetStockObject(DC_BRUSH) as isize)
    }
}
pub fn dialog_start(h: HWND, controls: &[i32]) {
    let dark = i32::from(palette().window == DARK.window);
    let caption = colorref(palette().panel);
    unsafe {
        for (key, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const i32),
            (DWMWA_CAPTION_COLOR, (&caption as *const u32).cast()),
        ] {
            DwmSetWindowAttribute(h, key as u32, value.cast(), 4);
        }
        for id in controls {
            theme_control(GetDlgItem(h, *id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_control_is_drawn_up_to_its_last_pixel_at_every_scale() {
        // 237 pixels at 125 percent are 190 units, and 190 units are 238 pixels.
        for dpi in [96, 120, 144, 168, 192] {
            for pixels in 30..400 {
                let (w, h) = (unscale(pixels, dpi), unscale(40, dpi));
                let c = Canvas {
                    dc: null_mut(),
                    bits: null_mut(),
                    width: pixels,
                    height: 40,
                    left: 0,
                    top: 0,
                    dpi,
                    whole: Some((w, h)),
                };
                let all = c.px(Rect::new(0, 0, w, h));
                assert_eq!((all.right, all.bottom), (pixels, 40), "{pixels} at {dpi}");
                let ring = c.px(Rect::new(w - 2, 0, 2, h));
                assert_eq!(ring.right, pixels);
                assert!(c.px(Rect::new(0, 0, w - 27, h)).right < pixels);
            }
        }
    }
    fn luminance(rgb: u32) -> f64 {
        let part = |shift: u32| {
            let c = f64::from(rgb >> shift & 255) / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }
    #[test]
    fn text_contrast_is_at_least_4_5() {
        for (name, p) in [("dark", DARK), ("light", LIGHT)] {
            let mut pairs = vec![
                (p.ink, p.card),
                (p.soft, p.card),
                (p.faint, p.window),
                (p.faint, p.card),
                (p.ink, p.control),
                (p.on_accent, p.accent),
                (p.on_accent, p.accent_hover),
                (p.good, p.good_back),
                (p.warn, p.warn_back),
                (p.warn, p.card),
                (p.bad, p.bad_back),
                (p.soft, p.pill),
                (p.accent, p.pill),
            ];
            pairs.extend(p.sections.map(|c| (c, p.window)));
            for (text, back) in pairs {
                let (a, b) = (luminance(text), luminance(back));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{name} {text:06x} on {back:06x}: {ratio:.2}");
            }
        }
    }
    #[test]
    fn blending_keeps_both_ends() {
        assert_eq!(blend(0x102030, 0xffeedd, 0.0), 0x102030);
        assert_eq!(blend(0x102030, 0xffeedd, 1.0), 0xffeedd);
        assert_eq!(colorref(0x112233), 0x332211);
    }
}
