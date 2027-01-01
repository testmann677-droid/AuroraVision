//! Tells about a new version in the middle of the screen: its number, what changed and a button that opens the settings where it is installed.

use crate::update::{Release, VERSION};
use std::cell::Cell;
use std::mem::size_of;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

// Sizes are for a 96 DPI screen and scaled when used.
const WIDTH: i32 = 470;
const PAD: i32 = 24;
const LOGO: i32 = 44;
const GAP: i32 = 12;
const BUTTON: (i32, i32) = (112, 38);
const RADIUS: i32 = 18;

// Colours as 0xRRGGBB. Black, greys and white only.
const BACK_TOP: u32 = 0x1D1D21;
const BACK_BOTTOM: u32 = 0x111113;
const CARD: u32 = 0x17171A;
const LINE: u32 = 0x34343A;
const TEXT: u32 = 0xF5F5F7;
const WHITE: u32 = 0xFFFFFF;
const DIM: u32 = 0xB4B4BC;
const HINT: u32 = 0x8E8E96;
const SOFT: u32 = 0xE9E9EC;
const ON_PRIMARY: u32 = 0x111113;
const HOVER: u32 = 0x2C2C33;

const FADE_TIMER: usize = 2;

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Update,
    Later,
}

/// Shows the card. It does not take the keyboard away from the user.
pub fn show(release: &Release) {
    let release = release.clone();
    std::thread::spawn(move || {
        if let Err(e) = unsafe { run(&release) } {
            crate::log(&format!("New version window: {}", e.message()));
        }
    });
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
            let _ = result_bits(screen, dc, size);
            ReleaseDC(Some(window), screen);
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = shown;
            Ok(buttons)
        });
        let _ = DeleteDC(dc);
        result
    }
}

unsafe fn result_bits(screen: HDC, dc: HDC, size: SIZE) {
    let _ = BitBlt(screen, 0, 0, size.cx, size.cy, Some(dc), 0, 0, SRCCOPY);
}

/// Paints the card into a bitmap, without glass, and gives its size and the buttons' places.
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
        let mut brush = std::ptr::null_mut();
        let mut lg = std::ptr::null_mut();
        GdipCreateLineBrush(&PointF { X: 0.0, Y: 0.0 }, &PointF { X: 0.0, Y: height }, color(BACK_TOP), color(BACK_BOTTOM), WrapModeTile, &mut lg);
        GdipFillRectangleI(graphics, lg as _, 0, 0, size.cx, size.cy);
        GdipDeleteBrush(lg as _);
        contours(graphics, width, height, scale);

        let g = Text { graphics, dpi };

        // The camera-lens mark.
        let (cx, cy, r) = (left + px(LOGO) / 2.0, px(PAD) + px(LOGO) / 2.0, px(LOGO) / 2.0);
        let (mut path, mut pen) = (std::ptr::null_mut(), std::ptr::null_mut());
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathEllipse(path, cx - r, cy - r, r * 2.0, r * 2.0);
        GdipCreateSolidFill(color(0x1A1A1E), &mut brush);
        GdipFillPath(graphics, brush as _, path);
        GdipDeleteBrush(brush as _);
        GdipCreatePen1(color(0xFFFFFF), r * 0.11, UnitPixel, &mut pen);
        GdipDrawPath(graphics, pen, path);
        GdipDeletePen(pen);
        GdipDeletePath(path);
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathEllipse(path, cx - r * 0.55, cy - r * 0.55, r * 1.1, r * 1.1);
        GdipCreatePen1(color(0xB4B4BC), r * 0.07, UnitPixel, &mut pen);
        GdipDrawPath(graphics, pen, path);
        GdipDeletePen(pen);
        GdipDeletePath(path);
        GdipCreateSolidFill(color(0xFFFFFF), &mut brush);
        GdipFillEllipse(graphics, brush as _, cx - r * 0.36, cy - r * 0.36, r * 0.22, r * 0.22);
        GdipDeleteBrush(brush as _);

        // Headline and the version the user has.
        let _ = g.put(&headline, 20.5, true, TEXT, beside, title_top, title_width, "left");
        let _ = g.put(&format!("You have {VERSION}"), 13.0, false, DIM, beside, version_top, title_width, "left");

        // What is new.
        if !release.changes.is_empty() {
            let _ = g.put("What is new", 12.0, true, HINT, left, label_y, inner, "left");
            let mut y = card_top;
            // The card behind the list.
            GdipCreatePath(FillModeAlternate, &mut path);
            let radius = px(12);
            let d = radius * 2.0;
            for (ax, ay, start) in [(left, card_top, 180.0), (left + inner - d, card_top, 270.0), (left + inner - d, card_top + card_height - d, 0.0), (left, card_top + card_height - d, 90.0)] {
                GdipAddPathArc(path, ax, ay, d, d, start, 90.0);
            }
            GdipClosePathFigure(path);
            GdipCreateSolidFill(color(CARD), &mut brush);
            GdipFillPath(graphics, brush as _, path);
            GdipDeleteBrush(brush as _);
            GdipCreatePen1(color(LINE), 1.0 * scale, UnitPixel, &mut pen);
            GdipDrawPath(graphics, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);

            for (n, change) in release.changes.iter().enumerate() {
                GdipCreateSolidFill(color(WHITE), &mut brush);
                GdipFillEllipse(graphics, brush as _, left + card_pad, y + px(8), px(5), px(5));
                GdipDeleteBrush(brush as _);
                let (_, h) = g.put(change, 14.0, false, DIM, change_x, y, change_width, "left");
                y += h + if n + 1 == release.changes.len() { 0.0 } else { px(10) };
            }
        }

        // Buttons, right aligned.
        let later = RECT {
            left: (px(WIDTH - PAD) - px(BUTTON.0) - px(GAP)) as i32,
            top: (buttons_top + px(GAP)) as i32,
            right: (px(WIDTH - PAD) - px(GAP)) as i32,
            bottom: (buttons_top + px(GAP) + px(BUTTON.1)) as i32,
        };
        let update = RECT {
            left: (px(WIDTH - PAD) - px(BUTTON.0)) as i32,
            top: (buttons_top + px(GAP)) as i32,
            right: (px(WIDTH - PAD)) as i32,
            bottom: (buttons_top + px(GAP) + px(BUTTON.1)) as i32,
        };
        let place = |b: &RECT| RectF { X: b.left as f32, Y: b.top as f32, Width: (b.right - b.left) as f32, Height: (b.bottom - b.top) as f32 };
        for (button, area, label, primary) in [(Button::Later, later, "Later", false), (Button::Update, update, "Update", true)] {
            let over = hover == Some(button);
            let radius = px(10);
            GdipCreatePath(FillModeAlternate, &mut path);
            let d = radius * 2.0;
            for (ax, ay, start) in [(area.left as f32, area.top as f32, 180.0), (area.right as f32 - d, area.top as f32, 270.0), (area.right as f32 - d, area.bottom as f32 - d, 0.0), (area.left as f32, area.bottom as f32 - d, 90.0)] {
                GdipAddPathArc(path, ax, ay, d, d, start, 90.0);
            }
            GdipClosePathFigure(path);
            if primary {
                GdipCreateSolidFill(color(if over { WHITE } else { SOFT }), &mut brush);
            } else {
                GdipCreateSolidFill(color(if over { HOVER } else { CARD }), &mut brush);
            }
            GdipFillPath(graphics, brush as _, path);
            GdipDeleteBrush(brush as _);
            if !primary {
                GdipCreatePen1(color(if over { 0x555560 } else { LINE }), 1.0 * scale, UnitPixel, &mut pen);
                GdipDrawPath(graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
            let tf = place(&area);
            let mut family = std::ptr::null_mut();
            let mut font = std::ptr::null_mut();
            let mut bounds = RectF::default();
            GdipCreateFontFamilyFromName(w!("Segoe UI Semibold"), std::ptr::null_mut(), &mut family);
            GdipCreateFont(family, 13.5 * scale, FontStyleRegular.0, UnitPixel, &mut font);
            GdipDeleteFontFamily(family);
            let htext = HSTRING::from(label);
            GdipMeasureString(graphics, &htext, -1, font, &tf, std::ptr::null(), &mut bounds, &mut 0, &mut 0);
            let text_area = RectF { X: tf.X, Y: tf.Y + (tf.Height - bounds.Height) / 2.0 - 1.0, Width: tf.Width, Height: bounds.Height + 4.0 };
            GdipCreateSolidFill(color(if primary { ON_PRIMARY } else { TEXT }), &mut brush);
            GdipDrawString(graphics, &htext, -1, font, &text_area, std::ptr::null(), brush as _);
            GdipDeleteBrush(brush as _);
            GdipDeleteFont(font);
        }

        GdipDeleteGraphics(graphics);
        GdipDisposeImage(image as _);

        if glass {
            let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (size.cx * size.cy) as usize);
            crate::glass::soften(pixels, size.cx as usize, size.cy as usize, opacity, (RADIUS * dpi / 96) as i32);
            crate::glass::mask_round(pixels, size.cx as usize, size.cy as usize, (RADIUS * dpi / 96) as i32);
        } else if opacity < 1.0 {
            let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (size.cx * size.cy) as usize);
            for p in pixels.iter_mut() {
                let [blue, green, red, alpha] = p.to_le_bytes();
                let a = (alpha as f32 * opacity) as u32;
                let scale = |c: u8| (c as f32 * opacity) as u32;
                *p = a << 24 | scale(red) << 16 | scale(green) << 8 | scale(blue);
            }
        }

        Ok((bitmap, size, [(Button::Update, update), (Button::Later, later)]))
    }
}

fn color(rgb: u32) -> u32 {
    0xFF000000 | rgb
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let part = |shift: u32| {
        let (x, y) = ((a >> shift) & 0xFF, (b >> shift) & 0xFF);
        ((x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

/// Faint contour lines over the dark background.
unsafe fn contours(graphics: *mut GpGraphics, w: f32, h: f32, scale: f32) {
    unsafe {
        for band in 0..9 {
            let t = band as f32 / 8.0;
            let rgb = mix(0x2A2A30, 0x161619, t);
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(color(rgb), 1.0 * scale, UnitPixel, &mut pen);
            let base = h * (band as f32 + 1.0) / 10.0;
            let points: Vec<PointF> = (0..=48)
                .map(|i| {
                    let u = i as f32 / 48.0;
                    let x = u * w;
                    let y = base + (u * 5.2 + band as f32 * 0.8).sin() * h * 0.035 + (u * 9.6 - band as f32 * 0.5).cos() * h * 0.015;
                    PointF { X: x, Y: y }
                })
                .collect();
            GdipDrawLines(graphics, pen, points.as_ptr(), points.len() as i32);
            GdipDeletePen(pen);
        }
    }
}

/// Text on the card.
struct Text {
    graphics: *mut GpGraphics,
    dpi: i32,
}

impl Text {
    unsafe fn put(&self, text: &str, size: f32, bold: bool, rgb: u32, x: f32, y: f32, width: f32, align: &str) -> (f32, f32) {
        unsafe {
            let scale = self.dpi as f32 / 96.0;
            let (mut family, mut font, mut bounds) = (std::ptr::null_mut(), std::ptr::null_mut(), RectF::default());
            let face = if bold { w!("Segoe UI Semibold") } else { w!("Segoe UI") };
            GdipCreateFontFamilyFromName(face, std::ptr::null_mut(), &mut family);
            GdipCreateFont(family, size * scale, FontStyleRegular.0, UnitPixel, &mut font);
            GdipDeleteFontFamily(family);
            let (htext, room) = (HSTRING::from(text), RectF { X: x, Y: y, Width: width, Height: 4000.0 });
            GdipMeasureString(self.graphics, &htext, -1, font, &room, std::ptr::null(), &mut bounds, &mut 0, &mut 0);
            if rgb != 0 {
                let dx = match align {
                    "center" => (width - bounds.Width) / 2.0,
                    "right" => width - bounds.Width,
                    _ => 0.0,
                };
                let place = RectF { X: x + dx, Y: y, Width: bounds.Width + 4.0, Height: bounds.Height + 4.0 };
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(color(rgb), &mut brush);
                GdipDrawString(self.graphics, &htext, -1, font, &place, std::ptr::null(), brush as _);
                GdipDeleteBrush(brush as _);
            }
            GdipDeleteFont(font);
            (bounds.Width, bounds.Height)
        }
    }
}
