//! Tells about a new version in the middle of the screen: its number, what changed and a button that opens the settings where it is installed.
//! The card sits on the same dark glass as the rest of Aurora Vision.

use crate::update::{Release, VERSION};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, FontStyleRegular, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateFromHDC, GdipCreateLineBrush, GdipCreatePath,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDisposeImage,
    GdipDrawLines, GdipDrawPath, GdipDrawString, GdipFillPath, GdipGetImageGraphicsContext, GdipGraphicsClear, GdipMeasureString, GdipSetSmoothingMode, GdipSetTextRenderingHint, GdipCreatePen1,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpGraphics, GpPath, PointF, RectF, SmoothingModeAntiAlias, TextRenderingHintAntiAlias,
    UnitPixel, WrapModeTileFlipXY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

// Sizes are for a 96 DPI screen and scaled when used.
const WIDTH: i32 = 424;
const PAD: i32 = 28;
const LOGO: i32 = 44;
const BUTTON: (i32, i32) = (112, 40);
const RADIUS: i32 = 16;

// Dark glass, black, grey and white only.
const BACK_TOP: u32 = 0xFF17171A;
const BACK_BOTTOM: u32 = 0xFF0D0D0F;
const CONTOUR: u32 = 0xFF25252A;
const CARD: u32 = 0xFF1A1A1D;
const HAIRLINE: u32 = 0xFF34343A;
const TEXT: u32 = 0xFFF5F5F7;
const BODY: u32 = 0xFFE6E6EA;
const DIM: u32 = 0xFFA4A4AC;
const WAIN: u32 = 0xFF25252A;
const WAIN_HOVER: u32 = 0xFF303036;
const WHITE: u32 = 0xFFF2F2F4;
const ON_LIGHT: u32 = 0xFF111113;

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
        // Per-pixel alpha from the glass layer gives the background blur; no WS_EX_LAYERED is needed.
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(style, class, w!("New version of Aurora Vision"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?;
        // Not in clips, like the notifications. Desktop tests turn this off, so the card can be seen in a screenshot.
        if std::env::var_os("AURORA_VISION_SHOW_IN_CAPTURE").is_none() {
            let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        }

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
        // Without glass the card is solid, so it can show at once.
        let mut shown = if glass { 0.0 } else { 1.0 };
        let mut buttons = present(window, dpi, release, hover, glass, shown)?;
        let mut size = RECT::default();
        GetWindowRect(window, &mut size)?;
        // In the middle above the taskbar, like the settings.
        let mut desk = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut desk as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default())?;
        let (x, y) = ((desk.left + desk.right - size.right + size.left) / 2, (desk.top + desk.bottom - size.bottom + size.top) / 2);
        SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)?;
        // Where the mouse holds it while it is dragged.
        let mut held = None;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // Out of the way of a game after three seconds. The fade stops itself.
        SetTimer(Some(window), 1, 3000, None);
        if glass {
            SetTimer(Some(window), 2, 15, None);
        }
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
                WM_TIMER if message.wParam.0 == 2 => {
                    shown = (shown + 0.14).min(1.0);
                    if shown >= 1.0 {
                        let _ = KillTimer(Some(window), 2);
                    }
                    present(window, dpi, release, hover, glass, shown)?;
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
                    present(window, dpi, release, hover, glass, shown)?;
                    continue;
                }
                _ => {
                    DispatchMessageW(&message);
                    continue;
                }
            };
            if new_hover != hover {
                hover = new_hover;
                buttons = present(window, dpi, release, hover, glass, shown)?;
            }
        }
        Ok(())
    }
}

/// Draws it where it is now. Returns where the buttons are.
unsafe fn present(window: HWND, dpi: i32, release: &Release, hover: Option<Button>, glass: bool, opacity: f32) -> Result<[(Button, RECT); 2]> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let result = draw(dc, dpi, release, hover, glass, opacity).and_then(|(bitmap, size, buttons)| {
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
    unsafe fn put(&self, text: &str, size: f32, bold: bool, color: u32, x: f32, y: f32, width: f32, align: &str) -> (f32, f32) {
        unsafe {
            let (mut family, mut font, mut bounds) = (std::ptr::null_mut(), std::ptr::null_mut(), RectF::default());
            GdipCreateFontFamilyFromName(if bold { w!("Segoe UI Semibold") } else { w!("Segoe UI") }, std::ptr::null_mut(), &mut family);
            GdipCreateFont(family, size * self.dpi as f32 / 96.0, FontStyleRegular.0, UnitPixel, &mut font);
            GdipDeleteFontFamily(family);
            let (htext, room) = (HSTRING::from(text), RectF { X: x, Y: y, Width: width, Height: 4000.0 });
            GdipMeasureString(self.graphics, &htext, -1, font, &room, std::ptr::null(), &mut bounds, &mut 0, &mut 0);
            if color != 0 {
                let dx = match align {
                    "center" => (width - bounds.Width) / 2.0,
                    "right" => width - bounds.Width,
                    _ => 0.0,
                };
                let place = RectF { X: x + dx, Y: y, Width: width, Height: bounds.Height + 4.0 };
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(color, &mut brush);
                GdipDrawString(self.graphics, &htext, -1, font, &place, std::ptr::null(), brush as _);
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

/// The thin outline of a box with round corners.
pub unsafe fn outline(graphics: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, round: f32, rgb: u32, width: f32) {
    unsafe {
        let path = rounded(x, y, w, h, round);
        let mut pen = std::ptr::null_mut();
        GdipCreatePen1(rgb, width, UnitPixel, &mut pen);
        GdipDrawPath(graphics, pen, path);
        GdipDeletePen(pen);
        GdipDeletePath(path);
    }
}

/// Faint topographic lines under the glass, like the Aurora Hub background.
unsafe fn contours(graphics: *mut GpGraphics, width: f32, height: f32, scale: f32) {
    unsafe {
        let mut pen = std::ptr::null_mut();
        GdipCreatePen1(CONTOUR, (1.0 * scale).max(1.0), UnitPixel, &mut pen);
        for ring in 0..7 {
            let mut points: Vec<PointF> = Vec::with_capacity(90);
            let center_x = width * (0.18 + 0.13 * ring as f32);
            let center_y = height * (0.14 + 0.09 * (ring % 4) as f32);
            let base = (width * (0.28 + 0.055 * ring as f32)).max(height * 0.34);
            for n in 0..90 {
                let t = n as f32 / 90.0 * std::f32::consts::TAU;
                let wobble = 1.0 + 0.16 * (t * 3.0 + ring as f32 * 0.9).sin() + 0.07 * (t * 5.0 - ring as f32 * 0.4).cos();
                points.push(PointF {
                    X: center_x + base * 1.35 * wobble * t.cos(),
                    Y: center_y + base * 0.72 * wobble * t.sin(),
                });
            }
            GdipDrawLines(graphics, pen, points.as_ptr(), points.len() as i32);
        }
        // One clean line across the bottom fade, open rather than a loop.
        for line in 0..3 {
            let mut points: Vec<PointF> = Vec::with_capacity(48);
            let at = height * (0.68 + 0.12 * line as f32);
            for n in 0..48 {
                let x = width * n as f32 / 47.0;
                let y = at + (x / width * 5.5 + line as f32 * 1.7).sin() * height * 0.035 + (x / width * 2.2).cos() * height * 0.02;
                points.push(PointF { X: x, Y: y });
            }
            GdipDrawLines(graphics, pen, points.as_ptr(), points.len() as i32);
        }
        GdipDeletePen(pen);
    }
}

unsafe fn draw(dc: HDC, dpi: i32, release: &Release, hover: Option<Button>, glass: bool, opacity: f32) -> Result<(HBITMAP, SIZE, [(Button, RECT); 2])> {
    unsafe {
        let px = |n: i32| (n * dpi / 96) as f32;
        let scale = dpi as f32 / 96.0;
        let (left, inner) = (px(PAD), px(WIDTH - 2 * PAD));

        // Measure first, so the box always fits its words and no line is clipped.
        let mut measure_graphics = std::ptr::null_mut();
        GdipCreateFromHDC(dc, &mut measure_graphics);
        let measure = Text { graphics: measure_graphics, dpi };
        let beside = left + px(LOGO) + px(14);
        let title_width = px(WIDTH - PAD) - beside;
        let headline = format!("Aurora Vision {} is here", release.version);
        let (_, title_h) = measure.put(&headline, 20.5, true, 0, 0.0, 0.0, title_width, "left");
        let (_, version_h) = measure.put(&format!("You have {VERSION}"), 13.0, false, 0, 0.0, 0.0, title_width, "left");
        let title_top = px(PAD - 2);
        let version_top = title_top + title_h + px(1);
        let header_bottom = (version_top + version_h).max(px(PAD + LOGO));

        let card_top = header_bottom + px(36);
        let card_pad = px(16);
        let change_x = left + card_pad + px(15);
        let change_width = (px(WIDTH - PAD) - card_pad) - change_x;
        let changes: Vec<(f32, f32)> = release.changes.iter().map(|change| {
            let (_, h) = measure.put(change, 14.0, false, 0, 0.0, 0.0, change_width, "left");
            (h, h)
        }).collect();
        let changes_height = changes.iter().enumerate().fold(0.0_f32, |all, (n, (h, _))| all + h + px(if n + 1 == changes.len() { 0 } else { 10 }));
        let card_height = if release.changes.is_empty() { 0.0 } else { card_pad * 2.0 + changes_height };
        let label_y = card_top - px(22);
        let buttons_top = if release.changes.is_empty() { header_bottom + px(24) } else { card_top + card_height + px(22) };
        let height = buttons_top + px(BUTTON.1) + px(24);
        let width = px(WIDTH);
        GdipDeleteGraphics(measure_graphics);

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
        let mut graphics = std::ptr::null_mut();
        GdipGetImageGraphicsContext(image as _, &mut graphics);
        GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAlias);
        GdipGraphicsClear(graphics, BACK_BOTTOM);

        // Dark glass with a soft vertical fade and quiet contour lines.
        fill(graphics, [0.0, 0.0, width, height], 0.0, (BACK_TOP, BACK_BOTTOM), false);
        contours(graphics, width, height, scale);

        // Header: camera lens tile, title and version line.
        let text = Text { graphics, dpi };
        text.put(&headline, 20.5, true, TEXT, beside, title_top, title_width, "left");
        text.put(&format!("You have {VERSION}"), 13.0, false, DIM, beside, version_top, title_width, "left");

        if !release.changes.is_empty() {
            text.put("What is new", 12.5, true, DIM, left + px(2), label_y, inner, "left");
            fill(graphics, [left, card_top, inner, card_height], px(12), (CARD, CARD), false);
            outline(graphics, left + 0.5, card_top + 0.5, inner - 1.0, card_height - 1.0, px(12), HAIRLINE, px(1));
            let mut y = card_top + card_pad;
            for (change, (h, _)) in release.changes.iter().zip(&changes) {
                fill(graphics, [left + card_pad + px(2), y + h * 0.42 - px(2), px(4), px(4)], px(2), (DIM, DIM), false);
                text.put(change, 14.0, false, BODY, change_x, y, change_width, "left");
                y += h + px(10);
            }
        }

        // Buttons: quiet Later and bright Update now.
        let (w, h) = (px(BUTTON.0), px(BUTTON.1));
        let right = width - px(PAD);
        let areas = [(Button::Later, right - 2.0 * w - px(10)), (Button::Update, right - w)];
        for (button, x) in areas {
            let over = hover == Some(button);
            let (label, fill_colors, border, front) = match button {
                Button::Later => (
                    "Later",
                    if over { (WAIN_HOVER, WAIN_HOVER) } else { (WAIN, WAIN) },
                    if over { 0xFF4A4A52 } else { HAIRLINE },
                    if over { WHITE } else { TEXT },
                ),
                Button::Update => (
                    "Update now",
                    if over { (0xFFFFFFFF, 0xFFFFFFFF) } else { (0xFFE9E9EC, 0xFFE9E9EC) },
                    0xFFFFFFFF,
                    ON_LIGHT,
                ),
            };
            fill(graphics, [x, buttons_top, w, h], px(10), fill_colors, false);
            if button == Button::Later {
                outline(graphics, x + 0.5, buttons_top + 0.5, w - 1.0, h - 1.0, px(10), border, px(1));
            }
            let (_, text_h) = text.put(label, 13.5, true, 0, 0.0, 0.0, 1000.0, "left");
            text.put(label, 13.5, true, front, x, buttons_top + (h - text_h) / 2.0 - px(1), w, "center");
        }

        // A fine bright edge keeps the card readable over dark and light wallpaper.
        outline(graphics, px(1), px(1), width - px(2), height - px(2), px(RADIUS - 1), 0xFF3A3A40, px(1));
        // Highlight along the top edge.
        fill(graphics, [px(RADIUS), px(1), width - px(2 * RADIUS), px(1)], 0.0, (0x33FFFFFF, 0x33FFFFFF), true);
        GdipDeleteGraphics(graphics);
        GdipDisposeImage(image as _);

        if let Ok(icon) = crate::load_icon(5, px(LOGO) as i32) {
            let old = SelectObject(dc, bitmap.into());
            let _ = DrawIconEx(dc, left as i32, px(PAD - 2) as i32, icon, px(LOGO) as i32, px(LOGO) as i32, 0, None, DI_NORMAL);
            SelectObject(dc, old);
            let _ = DestroyIcon(icon);
        }
        if glass {
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (size.cx * size.cy) as usize);
            crate::glass::soften(pixels, size.cx as usize, &RECT { right: size.cx, bottom: size.cy, ..Default::default() }, |_| |_| false);
            crate::glass::mask_round(pixels, size.cx as usize, size.cy as usize, (RADIUS * dpi / 96).max(1));
            crate::glass::fade(pixels, opacity);
        }
        let place = |x: f32| RECT { left: x as i32, top: buttons_top as i32, right: (x + w) as i32, bottom: (buttons_top + h) as i32 };
        Ok((bitmap, size, areas.map(|(b, x)| (b, place(x)))))
    }
}
