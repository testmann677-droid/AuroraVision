//! Rounded corners for the windows. Aurora Vision does not use glass or blur; the look is solid black and grey.

use std::ffi::c_void;
use std::mem::transmute;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::{BOOL, s, w};

/// The background color of the windows.
const BACK: f32 = 17.0;
/// How much of it is over the blur (0 to 1).
const TINT: f32 = 0.68;

/// Gives the window round corners where Windows can do it. Always false: the window is solid, there is no blur.
pub fn enable(window: HWND) -> bool {
    unsafe {
        // Only Windows 11 has round corners. Windows 10 keeps its square corners.
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4);
    }
    false
}

#[allow(dead_code)]
fn unused_transparency() -> bool {
    transparency()
}

#[allow(dead_code)]
unsafe fn unused_blur(window: HWND) -> Option<bool> {
    unsafe { blur(window) }
}

fn transparency() -> bool {
    let (mut on, mut size) = (1u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as _), Some(&mut size)) };
    on != 0
}

/// Uses a function Microsoft does not document, because the documented blur turns gray when another window is active.
unsafe fn blur(window: HWND) -> Option<bool> {
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct Attribute {
        what: u32,
        data: *mut c_void,
        size: usize,
    }
    type Set = unsafe extern "system" fn(HWND, *mut Attribute) -> BOOL;
    const ACCENT_POLICY: u32 = 19;
    const BLUR: u32 = 4;
    unsafe {
        let set: Set = transmute(GetProcAddress(GetModuleHandleW(w!("user32.dll")).ok()?, s!("SetWindowCompositionAttribute"))?);
        // Almost no color here, because `soften` adds it. Without any there is no blur.
        let mut accent = Accent { state: BLUR, flags: 0, color: 0x01131111, animation: 0 };
        let mut attribute = Attribute { what: ACCENT_POLICY, data: &mut accent as *mut _ as _, size: size_of::<Accent>() };
        Some(set(window, &mut attribute).as_bool())
    }
}

/// Draws text with the smooth shapes of ClearType, but without its colored edges, which look wrong on glass.
/// The color goes from one at the left to another at the right.
pub fn text(dc: HDC, font: HFONT, text: &mut [u16], area: RECT, (left, right): (u32, u32), format: DRAW_TEXT_FORMAT) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 {
        return;
    }
    let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    unsafe {
        let own = CreateCompatibleDC(Some(dc));
        let mut pixels = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(own), &info, DIB_RGB_COLORS, &mut pixels, None, 0) {
            let old = (SelectObject(own, bitmap.into()), SelectObject(own, font.into()));
            // White on black first. How bright a pixel gets is how much of the text it has.
            SetBkMode(own, TRANSPARENT);
            SetTextColor(own, COLORREF(0xFFFFFF));
            DrawTextW(own, text, &mut RECT { right: width, bottom: height, ..Default::default() }, format);
            let _ = GdiFlush();
            for (n, pixel) in std::slice::from_raw_parts_mut(pixels as *mut u32, (width * height) as usize).iter_mut().enumerate() {
                *pixel = covered(*pixel, mix(left, right, n as i32 % width, width));
            }
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            let _ = GdiAlphaBlend(dc, area.left, area.top, width, height, own, 0, 0, width, height, blend);
            SelectObject(own, old.1);
            SelectObject(own, old.0);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(own);
    }
}

/// The color at a column between two colors.
fn mix(left: u32, right: u32, x: i32, width: i32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, n| {
        let [a, b] = [left, right].map(|c| (c >> n & 0xFF) as i32);
        all | ((a + (b - a) * x / width) as u32) << n
    })
}

/// The text color, as solid as a white on black pixel is bright.
fn covered(pixel: u32, rgb: u32) -> u32 {
    let part = |color: u32, n: u32| color >> n & 0xFF;
    let solid = (part(pixel, 0) + part(pixel, 8) + part(pixel, 16)) / 3;
    [16, 8, 0].iter().fold(solid << 24, |all, n| all | part(rgb, *n) * solid / 255 << n)
}

/// For a color with this brightness: how solid it gets, and what to add to and multiply its parts with.
/// What is brighter than the background becomes a layer of light on the glass.
fn layer(brightness: u8) -> (u32, i32, i32) {
    let above = (brightness as f32 - BACK) / (255.0 - BACK);
    let fixed = |n: f32| (n * 65536.0) as i32;
    if above <= 0.0 {
        let solid = TINT - above * 2.0;
        return ((solid * 255.0) as u32, 0, fixed(solid));
    }
    // Cards and lines get a bit more, so they can be seen. Text does not, or its soft edges would look bold.
    let light = above + 0.035 * (above / 0.03).min(1.0) * (1.0 - above);
    let times = light / above;
    let add = BACK * (TINT * (1.0 - light) + light - times);
    (((TINT * (1.0 - light) + light) * 255.0).round() as u32, fixed(add), fixed(times))
}

/// Turns a part of a finished picture into glass, except where it is opaque: `opaque` makes
/// the question for the columns of a row.
pub fn soften<Q: Fn(i32) -> bool>(pixels: &mut [u32], width: usize, area: &RECT, opaque: impl Fn(i32) -> Q) {
    let layers: [_; 256] = std::array::from_fn(|n| layer(n as u8));
    for (y, row) in (area.top..area.bottom).zip(pixels.chunks_mut(width).skip(area.top as usize)) {
        let opaque = opaque(y);
        // Most pixels are like the one before.
        let mut last = None;
        for (x, pixel) in (area.left..area.right).zip(&mut row[area.left as usize..]) {
            if opaque(x) {
                *pixel |= 0xFF000000;
                continue;
            }
            let before = *pixel;
            if let Some((same, done)) = last
                && same == before
            {
                *pixel = done;
                continue;
            }
            let [blue, green, red, _] = pixel.to_le_bytes();
            let (solid, add, times) = layers[red.max(green).max(blue) as usize];
            // No part may be more than how solid it is.
            let part = |color: u8| ((add + color as i32 * times) >> 16).clamp(0, solid as i32) as u32;
            *pixel = solid << 24 | part(red) << 16 | part(green) << 8 | part(blue);
            last = Some((before, *pixel));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_has_no_colored_edges() {
        assert_eq!(covered(0x000000, 0xE8E8EA), 0);
        assert_eq!(covered(0xFFFFFF, 0xF0702C), 0xFFF0702C);
        assert_eq!(covered(0xFF6600, 0xFFFFFF), 0x77777777);
        assert_eq!(mix(0xFFC04D, 0xE8401C, 0, 10), 0xFFC04D);
        assert_eq!(mix(0x000000, 0x6432C8, 5, 10), 0x321964);
    }

    #[test]
    fn equal_pixels_get_the_same_glass() {
        let mut pixels = [0, 0, 0x18181B, 0x18181B];
        soften(&mut pixels, 4, &RECT { right: 4, bottom: 1, ..Default::default() }, |_| |_| false);
        assert!(pixels[0] >> 24 > 0 && pixels[0] == pixels[1] && pixels[2] == pixels[3] && pixels[1] != pixels[2]);
    }

    #[test]
    fn only_dark_parts_let_the_blur_through() {
        let mut pixels = [0x111111, 0x18181B, 0xFFFFFF, 0x111113, 5, 6, 7, 8];
        soften(&mut pixels, 4, &RECT { right: 4, bottom: 1, ..Default::default() }, |_| |x| x == 3);
        let [back, card, white, picture, rest @ ..] = pixels;
        assert_eq!(rest, [5, 6, 7, 8], "outside of the area nothing changes");
        assert_eq!(back >> 24, (255.0 * TINT) as u32);
        assert!(card >> 24 > back >> 24 && card >> 24 < 200, "a card is a bit lighter, but still glass");
        assert!(card & 0xFF > back & 0xFF);
        assert_eq!(white, 0xFFFFFFFF);
        assert_eq!(picture, 0xFF111113);
    }
}
