//! Draws one colour emoji on a soft tile. GDI has no colour glyphs, so this part
//! uses Direct2D, in software: no graphics driver is loaded for one small picture.
use std::cell::RefCell;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;
use windows::core::{Result, w};

struct Tools {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
}

// Kept while a message is on screen. The icon stays open all day and should stay small.
// Only `release` drops them: at the end of the program the libraries are already
// closed, and dropping them then ended it with an error.
thread_local! { static TOOLS: RefCell<Option<ManuallyDrop<Tools>>> = const { RefCell::new(None) }; }

fn start() -> Result<Tools> {
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            // One unit is one pixel.
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        })?;
        let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        Ok(Tools { target, write })
    }
}

fn colour(rgb: u32) -> D2D1_COLOR_F {
    let part = |shift: u32| (rgb >> shift & 255) as f32 / 255.0;
    D2D1_COLOR_F {
        r: part(16),
        g: part(8),
        b: part(0),
        a: 1.0,
    }
}

/// Gives the memory back. The next message starts again.
pub fn release() {
    if let Some(tools) = TOOLS.with_borrow_mut(Option::take) {
        drop(ManuallyDrop::into_inner(tools));
    }
}

/// `tile` is the square of the symbol in `dc`, already filled with `back`.
pub fn draw(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    tile: windows_sys::Win32::Foundation::RECT,
    emoji: &str,
    tint: Option<u32>,
    back: u32,
) -> Result<()> {
    let done = TOOLS.with_borrow_mut(|tools| {
        if tools.is_none() {
            *tools = Some(ManuallyDrop::new(start()?));
        }
        let Tools { target, write } = &**tools.as_ref().unwrap();
        let area = RECT {
            left: tile.left,
            top: tile.top,
            right: tile.right,
            bottom: tile.bottom,
        };
        let side = (tile.right - tile.left) as f32;
        let whole = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: side,
            bottom: side,
        };
        unsafe {
            let format = write.CreateTextFormat(
                w!("Segoe UI Emoji"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                side * 0.76,
                w!("pt-PT"),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            target.BindDC(HDC(dc), &area)?;
            target.BeginDraw();
            target.Clear(Some(&colour(back)));
            if let Some(tint) = tint {
                let brush = target.CreateSolidColorBrush(&colour(tint), None)?;
                let round = D2D1_ROUNDED_RECT {
                    rect: whole,
                    radiusX: side * 0.25,
                    radiusY: side * 0.25,
                };
                target.FillRoundedRectangle(&round, &brush);
            }
            let ink = target.CreateSolidColorBrush(&colour(0x808080), None)?;
            let text: Vec<u16> = emoji.encode_utf16().collect();
            // The glyphs sit a little low in their line.
            let raised = D2D_RECT_F {
                top: side * -0.06,
                bottom: side * 0.94,
                ..whole
            };
            target.DrawText(
                &text,
                &format,
                &raised,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            target.EndDraw(None, None)
        }
    });
    if done.is_err() {
        // A lost target is made again with the next message.
        release();
    }
    done
}

/// The same picture as pixels, `side` by `side`, for a window that draws often.
#[allow(dead_code)]
pub fn pixels(side: i32, emoji: &str, tint: u32, back: u32) -> Option<Vec<u32>> {
    use windows_sys::Win32::Graphics::Gdi::*;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let none = std::ptr::null_mut();
    unsafe {
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(none);
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, none, 0);
        let mut picture = None;
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            let tile = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: side,
                bottom: side,
            };
            if draw(dc, tile, emoji, Some(tint), back).is_ok() {
                GdiFlush();
                let all = std::slice::from_raw_parts(bits as *const u32, (side * side) as usize);
                picture = Some(all.iter().map(|pixel| pixel & 0xff_ffff).collect());
            }
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        picture
    }
}
