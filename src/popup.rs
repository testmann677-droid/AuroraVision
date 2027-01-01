//! Tells about a new version in the middle of the screen: its number, what changed and a button that opens the settings where it is installed.

use crate::update::{Release, VERSION};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, FontStyleRegular, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateFromHDC, GdipCreateLineBrush, GdipCreatePath,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath, GdipDisposeImage,
    GdipDrawString, GdipFillPath, GdipGetImageGraphicsContext, GdipGraphicsClear, GdipMeasureString, GdipSetSmoothingMode, GdipSetTextRenderingHint,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpGraphics, GpPath, PointF, RectF, SmoothingModeAntiAlias, TextRenderingHintAntiAlias,
    UnitPixel, WrapModeTileFlipXY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

// Sizes are for a 96 DPI screen and scaled when used.
const WIDTH: i32 = 360;
const PAD: i32 = 24;
const ICON: i32 = 36;
const BUTTON: (i32, i32) = (104, 34);

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Later,
    Update,
}

pub unsafe fn rounded(x: f32, y: f32, width: f32, height: f32, radius: f32) -> *mut GpPath {
    let mut path = std::ptr::null_mut();
    unsafe {
        GdipCreatePath(FillModeAlternate, &mut path);
        let (d, r, b) = (radius * 2.0, x + width, y + height);
        for (x, y, start) in [(x, y, 180.0), (r - d, y, 270.0), (r - d, b - d, 0.0), (x, b - d, 90.0)] {
            GdipAddPathArc(path, x, y, d, d, start, 90.0);
        }
        GdipClosePathFigure(path);
    }
    path
}

/// Shows it on this thread until the user picks a button.
pub fn show(release: &Release) {
    if let Err(e) = unsafe { run(release) } {
        crate::log(&format!("New version window: {}", e.message()));
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

unsafe fn run(release: &Release) -> Result<()> {
    unsafe {
        let class = w!("AuroraVisionNewVersion");
        if FindWindowW(class, PCWSTR::null()).is_ok() {
            return Ok(());
        }
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        // It never takes the keyboard away from what the user is doing.
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        let window = CreateWindowExW(style, class, w!("New version of Aurora Vision"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?;
        // Not in clips, like the notifications.
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);

        let mut gdi_plus = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        GdiplusStartup(&mut gdi_plus, &input, std::ptr::null_mut());
        let result = talk(window, release, crate::glass::enable(window));
        GdiplusShutdown(gdi_plus);
        let _ = DestroyWindow(window);
        result
    }
}

unsafe fn talk(window: HWND, release: &Release, glass: bool) -> Result<()> {
    unsafe {
        let dpi = crate::screens::dpi(crate::screens::main());
        let mut hover = None;
        let mut buttons = present(window, dpi, release, hover, glass)?;
        let mut size = RECT::default();
        GetWindowRect(window, &mut size)?;
        // In the middle above the taskbar, like the settings.
        let mut desk = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut desk as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default())?;
        let (x, y) = ((desk.left + desk.right - size.right + size.left) / 2, (desk.top + desk.bottom - size.bottom + size.top) / 2);
        SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)?;
        // Where the mouse holds it while it is dragged.
        let mut held = None;
        let mut alpha = 0u8;
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        SetTimer(Some(window), 1, 3000, None);
        SetTimer(Some(window), 2, 15, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let (x, y) = (message.lParam.0 as i16 as i32, (message.lParam.0 >> 16) as i16 as i32);
            let under = buttons.iter().find(|(_, r)| PtInRect(r, POINT { x, y }).as_bool()).map(|b| b.0);
            let new_hover = match message.message {
                WM_LBUTTONDOWN if under.is_none() => {
                    held = Some((x, y));
                    SetCapture(window);
                    None
                }
                WM_MOUSEMOVE if held.is_some() && message.wParam.0 & 1 != 0 => {
                    let (from_x, from_y) = held.unwrap_or_default();
                    let mut now = RECT::default();
                    GetWindowRect(window, &mut now)?;
                    SetWindowPos(window, None, now.left + x - from_x, now.top + y - from_y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)?;
                    None
                }
                // Dropping it on a place where a button was is not a click.
                WM_LBUTTONUP if held.is_some() => {
                    held = None;
                    let _ = ReleaseCapture();
                    under
                }
                WM_MOUSEMOVE => {
                    held = None;
                    let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut leave);
                    under
                }
                WM_MOUSELEAVE => None,
                // Out of the way of a game. It comes back at the next start.
                WM_TIMER if message.wParam.0 == 1 && crate::game::current().is_some() => return Ok(()),
                // Fades in for a moment, then the timer stops. No timer runs while idle.
                WM_TIMER => {
                    alpha = alpha.saturating_add(34);
                    let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
                    if alpha >= 255 {
                        let _ = KillTimer(Some(window), 2);
                    }
                    continue;
                }
                WM_LBUTTONUP if under.is_some() => {
                    if under == Some(Button::Update) {
                        crate::open_update();
                    }
                    return Ok(());
                }
                WM_PAINT => {
                    let _ = ValidateRect(Some(window), None);
                    present(window, dpi, release, hover, glass)?;
                    continue;
                }
                _ => {
                    DispatchMessageW(&message);
                    continue;
                }
            };
            if new_hover != hover {
                hover = new_hover;
                buttons = present(window, dpi, release, hover, glass)?;
            }
        }
        Ok(())
    }
}

/// Draws it where it is now. Returns where the buttons are.
unsafe fn present(window: HWND, dpi: i32, release: &Release, hover: Option<Button>, glass: bool) -> Result<[(Button, RECT); 2]> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let result = draw(dc, dpi, release, hover, glass).and_then(|(bitmap, size, buttons)| {
            let old = SelectObject(dc, bitmap.into());
            let shown = SetWindowPos(window, None, 0, 0, size.cx, size.cy, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            let screen = GetDC(Some(window));
            let _ = BitBlt(screen, 0, 0, size.cx, size.cy, Some(dc), 0, 0, SRCCOPY);
            ReleaseDC(Some(window), screen);
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            shown.map(|()| buttons)
        });
        let _ = DeleteDC(dc);
        result
    }
}

struct Text {
    graphics: *mut GpGraphics,
    dpi: i32,
}

impl Text {
    /// Draws text, on several lines if needed, and returns its size. A color of 0 only measures it.
    unsafe fn put(&self, text: &str, size: i32, bold: bool, color: u32, x: f32, y: f32, width: f32) -> (f32, f32) {
        unsafe {
            let (mut family, mut font, mut bounds) = (std::ptr::null_mut(), std::ptr::null_mut(), RectF::default());
            GdipCreateFontFamilyFromName(if bold { w!("Segoe UI Semibold") } else { w!("Segoe UI") }, std::ptr::null_mut(), &mut family);
            GdipCreateFont(family, (size * self.dpi / 96) as f32, FontStyleRegular.0, UnitPixel, &mut font);
            GdipDeleteFontFamily(family);
            let (text, room) = (HSTRING::from(text), RectF { X: x, Y: y, Width: width, Height: 4000.0 });
            GdipMeasureString(self.graphics, &text, -1, font, &room, std::ptr::null(), &mut bounds, &mut 0, &mut 0);
            if color != 0 {
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(color, &mut brush);
                GdipDrawString(self.graphics, &text, -1, font, &room, std::ptr::null(), brush as _);
                GdipDeleteBrush(brush as _);
            }
            GdipDeleteFont(font);
            (bounds.Width, bounds.Height)
        }
    }
}

pub unsafe fn fill(graphics: *mut GpGraphics, [x, y, w, h]: [f32; 4], round: f32, (from, to): (u32, u32), across: bool) {
    unsafe {
        let mut brush = std::ptr::null_mut();
        let (a, b) = if across { ((x - 1.0, y), (x + w + 1.0, y)) } else { ((x, y - 1.0), (x, y + h + 1.0)) };
        GdipCreateLineBrush(&PointF { X: a.0, Y: a.1 }, &PointF { X: b.0, Y: b.1 }, from, to, WrapModeTileFlipXY, &mut brush);
        let path = rounded(x, y, w, h, round);
        GdipFillPath(graphics, brush as _, path);
        GdipDeletePath(path);
        GdipDeleteBrush(brush as _);
    }
}

unsafe fn draw(dc: HDC, dpi: i32, release: &Release, hover: Option<Button>, glass: bool) -> Result<(HBITMAP, SIZE, [(Button, RECT); 2])> {
    unsafe {
        let px = |n: i32| (n * dpi / 96) as f32;
        let (left, inner) = (px(PAD), px(WIDTH - 2 * PAD));
        let (list_top, dot) = (px(112), px(16));

        // The list decides the height.
        let mut graphics = std::ptr::null_mut();
        GdipCreateFromHDC(dc, &mut graphics);
        let measure = Text { graphics, dpi };
        let heights: Vec<f32> = release.changes.iter().map(|c| measure.put(c, 14, false, 0, 0.0, 0.0, inner - dot).1 + px(6)).collect();
        GdipDeleteGraphics(graphics);
        let (width, height) = (px(WIDTH), list_top + heights.iter().sum::<f32>() + px(14 + BUTTON.1 + PAD));

        let size = SIZE { cx: width.ceil() as i32, cy: height.ceil() as i32 };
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

        // Windows makes the corners round.
        GdipGraphicsClear(graphics, 0xFF17171A);

        let text = Text { graphics, dpi };
        let beside = left + px(ICON + 14);
        text.put(&format!("Aurora Vision {} is here", release.version), 19, true, 0xFFFFFFFF, beside, px(PAD - 5), inner);
        text.put(&format!("You have {VERSION}"), 14, false, 0xFF9A9AA0, beside, px(PAD + 20), inner);
        let mut y = list_top;
        if !release.changes.is_empty() {
            text.put("What is new", 14, true, 0xFF9A9AA0, left - px(2), px(84), inner);
        }
        for (change, height) in release.changes.iter().zip(&heights) {
            fill(graphics, [left + px(2), y + px(8), px(5), px(5)], px(5) / 2.0, (0xFFD8D8DC, 0xFFD8D8DC), false);
            text.put(change, 15, false, 0xFFF2F2F4, left + dot, y, inner - dot);
            y += height;
        }

        let top = height - px(PAD + BUTTON.1);
        let (w, h) = (px(BUTTON.0), px(BUTTON.1));
        let right = width - px(PAD);
        let areas = [(Button::Later, right - 2.0 * w - px(10)), (Button::Update, right - w)];
        for (button, x) in areas {
            let over = hover == Some(button);
            let (label, colors, front) = match button {
                Button::Later => ("Later", if over { (0xFF34343A, 0xFF34343A) } else { (0xFF25252A, 0xFF25252A) }, 0xFFF2F2F4),
                Button::Update => ("Update now", if over { (0xFFFFFFFF, 0xFFFFFFFF) } else { (0xFFE8E8EA, 0xFFE8E8EA) }, 0xFF0B0B0D),
            };
            fill(graphics, [x, top, w, h], px(9), colors, true);
            let (wide, high) = text.put(label, 14, true, 0, 0.0, 0.0, 1000.0);
            text.put(label, 14, true, front, x + (w - wide) / 2.0, top + (h - high) / 2.0, 1000.0);
        }
        GdipDeleteGraphics(graphics);
        GdipDisposeImage(image as _);

        if let Ok(icon) = crate::load_icon(5, px(ICON) as i32) {
            let old = SelectObject(dc, bitmap.into());
            let _ = DrawIconEx(dc, left as i32, (px(PAD - 2)) as i32, icon, px(ICON) as i32, px(ICON) as i32, 0, None, DI_NORMAL);
            SelectObject(dc, old);
            let _ = DestroyIcon(icon);
        }
        if glass {
            let _ = GdiFlush();
            crate::glass::soften(std::slice::from_raw_parts_mut(pixels as *mut u32, (size.cx * size.cy) as usize), size.cx as usize, &RECT { right: size.cx, bottom: size.cy, ..Default::default() }, |_| |_| false);
        }
        let place = |x: f32| RECT { left: x as i32, top: top as i32, right: (x + w) as i32, bottom: (top + h) as i32 };
        Ok((bitmap, size, areas.map(|(b, x)| (b, place(x)))))
    }
}
