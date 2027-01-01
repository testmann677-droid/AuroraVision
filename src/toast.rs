//! A small notification that comes out of the right edge of the screen and fades away by itself.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{
    DashCapFlat, FillModeAlternate, FlushIntentionSync, FontStyleRegular, GdipAddPathArc, GdipAddPathEllipse, GdipCreateBitmapFromScan0,
    GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen,
    GdipDisposeImage, GdipDrawPath, GdipDrawString, GdipFillEllipse, GdipFlush, GdipGetImageGraphicsContext,
    GdipMeasureString, GdipSetPenLineCap197819, GdipSetSmoothingMode, GdipSetTextRenderingHint,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBitmap, GpFont, GpGraphics, LineCapRound,
    RectF, SmoothingModeAntiAlias, TextRenderingHintAntiAlias, UnitPixel,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

// Sizes are for a 96 DPI screen and scaled when used.
const HEIGHT: f32 = 56.0;
/// How far the dark reaches to the left of the text.
const FADE: f32 = 116.0;
const GAP: f32 = 12.0;
const LOGO: f32 = 23.0;
/// Between the logo and the edge of the screen.
const EDGE: f32 = 22.0;
/// Between the two parts of the text.
const SPACE: f32 = 4.0;
/// Low enough to stay clear of the buttons of a window.
const TOP: f32 = 96.0;
const SLIDE: f32 = 40.0;

// In seconds.
const IN: f32 = 0.55;
const HOLD: f32 = 1.70;
/// Time enough to click it.
const HOLD_CLICKABLE: f32 = 4.0;
const OUT: f32 = 0.30;

/// What it is about, shown by the colors of the logo.
#[derive(Clone, Copy)]
pub enum Look {
    On,
    Off,
    Problem,
}

/// Shows it on its own thread. What comes after a `|` in the text is dimmed.
/// A click on it shows the file `click` in its folder.
pub fn show(text: impl Into<String>, look: Look, click: Option<PathBuf>) -> JoinHandle<()> {
    let text = text.into();
    std::thread::spawn(move || {
        if let Err(e) = unsafe { run(&text, look, click) } {
            crate::log(&format!("Notification: {}", e.message()));
        }
    })
}

/// How visible it is (0 to 1) at a time.
fn visible(t: f32, hold: f32) -> f32 {
    let gone = ((t - IN - hold) / OUT).clamp(0.0, 1.0);
    (t / 0.2).clamp(0.0, 1.0) * (1.0 - gone * gone)
}

/// The color of the dark behind the text, from nothing (0) to its darkest (1). Slow at both ends, so nobody can see where it starts.
fn shade(near: f32) -> u32 {
    let near = near.clamp(0.0, 1.0);
    let dark = near * near * (3.0 - 2.0 * near) * 0.92;
    let part = |color: f32| (color * dark) as u32;
    part(255.0) << 24 | part(10.0) << 16 | part(10.0) << 8 | part(12.0)
}

/// How far a movement is (0 to 1) that begins at `from`, fast at first and slower at its end.
fn part(t: f32, from: f32, seconds: f32) -> f32 {
    let left = 1.0 - ((t - from) / seconds).clamp(0.0, 1.0);
    1.0 - left * left * left
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

unsafe fn run(text: &str, look: Look, click: Option<PathBuf>) -> Result<()> {
    unsafe {
        let mut gdi_plus = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        GdiplusStartup(&mut gdi_plus, &input, std::ptr::null_mut());
        let dc = CreateCompatibleDC(None);
        let result = Picture::new(dc, text, look).and_then(|picture| {
            let old = SelectObject(dc, picture.bitmap.into());
            let result = animate(dc, &picture, click);
            SelectObject(dc, old);
            result
        });
        let _ = DeleteDC(dc);
        GdiplusShutdown(gdi_plus);
        result
    }
}

/// The notification and everything needed to draw it again while it moves.
struct Picture {
    bitmap: HBITMAP,
    size: SIZE,
    pixels: *mut u32,
    image: *mut GpBitmap,
    graphics: *mut GpGraphics,
    /// Each part of the text with its font, color and size.
    texts: [(HSTRING, *mut GpFont, u32, RectF); 2],
    /// The colors of the curve and the triangle.
    logo: (u32, u32),
    scale: f32,
}

impl Picture {
    unsafe fn new(dc: HDC, text: &str, look: Look) -> Result<Self> {
        unsafe {
            let scale = crate::screens::dpi(crate::screens::main()) as f32 / 96.0;
            let (title, detail) = text.split_once('|').unwrap_or((text, ""));
            let mut graphics = std::ptr::null_mut();
            GdipCreateFromHDC(dc, &mut graphics);
            let texts = [(title, w!("Segoe UI Semibold"), 0xFFFFFF), (detail, w!("Segoe UI"), 0xC9C9CF)].map(|(text, name, color)| {
                let (mut family, mut font, mut bounds) = (std::ptr::null_mut(), std::ptr::null_mut(), RectF::default());
                GdipCreateFontFamilyFromName(name, std::ptr::null_mut(), &mut family);
                GdipCreateFont(family, (14.0 * scale).round(), FontStyleRegular.0, UnitPixel, &mut font);
                GdipDeleteFontFamily(family);
                let (text, room) = (HSTRING::from(text), RectF { X: 0.0, Y: 0.0, Width: 2000.0, Height: 200.0 });
                GdipMeasureString(graphics, &text, -1, font, &room, std::ptr::null(), &mut bounds, &mut 0, &mut 0);
                (text, font, color, bounds)
            });
            GdipDeleteGraphics(graphics);

            let text_width = texts[0].3.Width + if detail.is_empty() { 0.0 } else { SPACE * scale + texts[1].3.Width };
            let size = SIZE { cx: ((FADE + GAP + LOGO + EDGE) * scale + text_width).ceil() as i32, cy: (HEIGHT * scale) as i32 };
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0)?;

            const PREMULTIPLIED: i32 = 0xE200B;
            let mut image = std::ptr::null_mut();
            GdipCreateBitmapFromScan0(size.cx, size.cy, size.cx * 4, PREMULTIPLIED, Some(pixels as _), &mut image);
            GdipGetImageGraphicsContext(image as _, &mut graphics);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAlias);
            let logo = match look {
                Look::On => (0xF2F2F4, 0xFFFFFF),
                Look::Off => (0x8E8E94, 0x8E8E94),
                Look::Problem => (0xD8D8DC, 0xFFFFFF),
            };
            Ok(Self { bitmap, size, pixels: pixels as _, image, graphics, texts, logo, scale })
        }
    }

    /// Draws how it looks a number of seconds after it appeared.
    unsafe fn draw(&self, t: f32) {
        unsafe {
            self.shade((1.0 - part(t, 0.0, 0.45)) * SLIDE * self.scale);
            self.logo(part(t, 0.08, 0.35), part(t, 0.25, 0.30));

            let shown = part(t, 0.22, 0.33);
            let mut left = (FADE + (1.0 - shown) * 12.0) * self.scale;
            for (text, font, color, bounds) in &self.texts {
                let mut front = std::ptr::null_mut();
                GdipCreateSolidFill(((shown * 255.0) as u32) << 24 | color, &mut front);
                let place = RectF { X: left, Y: (self.size.cy as f32 - bounds.Height) / 2.0, Width: bounds.Width + 2.0, Height: bounds.Height + 2.0 };
                GdipDrawString(self.graphics, text, -1, *font, &place, std::ptr::null(), front as _);
                left += bounds.Width + SPACE * self.scale;
                GdipDeleteBrush(front as _);
            }
            GdipFlush(self.graphics, FlushIntentionSync);
        }
    }

    /// The dark that comes out of the edge of the screen. It starts `from` pixels to the right of the picture's left side.
    unsafe fn shade(&self, from: f32) {
        let (width, fade) = (self.size.cx as usize, FADE * self.scale);
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.pixels, width * self.size.cy as usize) };
        let (first, others) = pixels.split_at_mut(width);
        for (x, pixel) in first.iter_mut().enumerate() {
            *pixel = shade((x as f32 - from) / fade);
        }
        for row in others.chunks_exact_mut(width) {
            row.copy_from_slice(first);
        }
    }

    /// The camera-lens logo. `outer` and `inner` go from 0 to 1 as the parts come in.
    unsafe fn logo(&self, outer: f32, inner: f32) {
        let radius = LOGO * self.scale / 2.0;
        let (cx, cy) = (self.size.cx as f32 - (EDGE + LOGO / 2.0) * self.scale, self.size.cy as f32 / 2.0);
        unsafe {
            if outer > 0.0 {
                let r = radius * (0.86 + 0.06 * outer.clamp(0.0, 1.0));
                let (mut path, mut pen) = (std::ptr::null_mut(), std::ptr::null_mut());
                GdipCreatePath(FillModeAlternate, &mut path);
                GdipAddPathEllipse(path, cx - r, cy - r, r * 2.0, r * 2.0);
                GdipCreatePen1(0xFF000000 | self.logo.0, radius * 0.17, UnitPixel, &mut pen);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
                GdipDeletePath(path);
            }
            if inner > 0.0 {
                // The aperture ring inside the barrel.
                let show = inner.clamp(0.0, 1.0);
                let r = radius * 0.52 * (0.72 + 0.28 * show);
                let (mut path, mut pen) = (std::ptr::null_mut(), std::ptr::null_mut());
                GdipCreatePath(FillModeAlternate, &mut path);
                GdipAddPathEllipse(path, cx - r, cy - r, r * 2.0, r * 2.0);
                GdipCreatePen1(0xFF000000 | self.logo.0, radius * 0.11, UnitPixel, &mut pen);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
                GdipDeletePath(path);

                // A bright reflection over the upper-left of the glass.
                let ring = radius * 0.76;
                GdipCreatePath(FillModeAlternate, &mut path);
                GdipAddPathArc(path, cx - ring, cy - ring, ring * 2.0, ring * 2.0, 196.0, 62.0);
                GdipCreatePen1(0xFF000000 | self.logo.1, radius * 0.10, UnitPixel, &mut pen);
                GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
                GdipDeletePath(path);

                // A small light in the pupil.
                let dot = radius * 0.10 * show;
                let (px, py) = (cx - radius * 0.22, cy - radius * 0.22);
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(0xFF000000 | self.logo.1, &mut brush);
                GdipFillEllipse(self.graphics, brush as _, px - dot, py - dot, dot * 2.0, dot * 2.0);
                GdipDeleteBrush(brush as _);
            }
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            for (_, font, ..) in &self.texts {
                GdipDeleteFont(*font);
            }
            GdipDeleteGraphics(self.graphics);
            GdipDisposeImage(self.image as _);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

unsafe fn animate(dc: HDC, picture: &Picture, click: Option<PathBuf>) -> Result<()> {
    unsafe {
        let (class, size) = (w!("AuroraVisionNotification"), picture.size);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_HAND)?,
            lpszClassName: class,
            ..Default::default()
        });
        // A new one takes the place of the last one, also one from the process that just turned Aurora Vision on or off.
        let replaced = FindWindowW(class, PCWSTR::null()).ok();
        // It never takes the keyboard away from the game.
        let mut style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // Clicks go through it to a game, so shooting can't open a folder.
        let click = click.filter(|_| crate::game::current().is_none());
        if click.is_none() {
            style |= WS_EX_TRANSPARENT;
        }
        let hold = if click.is_some() { HOLD_CLICKABLE } else { HOLD };
        let window = CreateWindowExW(style, class, w!("Aurora Vision"), WS_POPUP, 0, 0, size.cx, size.cy, None, None, Some(instance), None)?;

        // Seen on the monitor, but not in clips. Windows before 10 version 2004 can't, and then it is in them.
        // Desktop tests turn this off, so the notification can be seen in a screenshot.
        if std::env::var_os("AURORA_VISION_SHOW_IN_CAPTURE").is_none() {
            let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        }

        let to = POINT { x: GetSystemMetrics(SM_CXSCREEN) - size.cx, y: (TOP * picture.scale) as i32 };
        let start = Instant::now();
        // It does not come in again when one is there already.
        let begin = if replaced.is_some() { IN } else { 0.0 };
        let (mut last, mut finished) = (None, false);
        loop {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
                if let (WM_LBUTTONUP, Some(clip)) = (message.message, &click) {
                    let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", clip.display())).spawn();
                    let _ = DestroyWindow(window);
                }
            }
            let t = begin + start.elapsed().as_secs_f32();
            if t >= IN + hold + OUT || !IsWindow(Some(window)).as_bool() {
                break;
            }
            let now = (visible(t, hold) * 255.0) as u8;
            if last != Some(now) || !finished {
                // Leaving only fades what is there.
                if !finished {
                    picture.draw(t);
                    finished = t >= IN;
                }
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: now,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                };
                let from = POINT::default();
                UpdateLayeredWindow(window, None, Some(&to), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA)?;
                if last.is_none() {
                    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                    if let Some(old) = replaced {
                        let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                last = Some(now);
            }
            if finished && t < IN + hold {
                // Asleep while it stands still. A message wakes it when a new one replaces it.
                let left = ((IN + hold - t) * 1000.0) as u32 + 1;
                MsgWaitForMultipleObjects(None, false, left, QS_ALLINPUT);
            } else {
                // In step with the monitor while it moves, but at most about 120 times a second.
                std::thread::sleep(Duration::from_millis(6));
                let _ = DwmFlush();
            }
        }
        let _ = DestroyWindow(window);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_in_waits_and_leaves_without_jumps() {
        let total = IN + HOLD + OUT;
        assert_eq!((visible(0.0, HOLD), visible(IN, HOLD), visible(IN + HOLD, HOLD)), (0.0, 1.0, 1.0));
        assert_eq!(visible(total + 1.0, HOLD), 0.0);
        // Everything is in its place when it stops being drawn again.
        for (from, seconds) in [(0.0, 0.45), (0.08, 0.35), (0.25, 0.30), (0.22, 0.33)] {
            assert_eq!((part(0.0, from, seconds), part(IN + 0.001, from, seconds)), (0.0, 1.0));
        }
        let step = 1.0 / 60.0;
        for i in 0..(total / step) as i32 {
            let (a, b) = (visible(i as f32 * step, HOLD), visible((i + 1) as f32 * step, HOLD));
            assert!((a - b).abs() < 0.2, "jump at {i}");
        }
    }
}
