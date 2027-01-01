//! The menu of the tray icon and the lists in the settings: dark glass with faint contour lines.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
    GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDisposeImage, GdipDrawLines, GdipDrawPath, GdipFillPath, GdipGetImageGraphicsContext,
    GdipGraphicsClear, GdipSetPenLineJoin, GdipSetSmoothingMode, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpGraphics, LineJoinRound, PointF,
    SmoothingModeAntiAlias, UnitPixel,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// What it does, its text and its hotkey. The first is 0 for a line between others.
pub type Entry = (usize, String, String);

// Sizes are for a 96 DPI screen and scaled when used.
const ROW: i32 = 40;
const LINE: i32 = 10;
/// Around all rows.
const EDGE: i32 = 8;
/// Between the edge of a row and its text.
const INSET: i32 = 14;
/// Between the label and the shortcut keycaps.
const KEY_GAP: i32 = 18;
const KEY_PAD: i32 = 8;
const KEY_HEIGHT: i32 = 24;
const RADIUS: i32 = 14;
const MIN_WIDTH: i32 = 232;
/// Free space to the edges of the screen.
const AWAY: i32 = 8;

// Colours as 0xRRGGBB. Black, greys and white only.
const BACK: u32 = 0x111113;
const CONTOUR: u32 = 0x242428;
const SEP: u32 = 0x2E2E33;
const BORDER: u32 = 0x3A3A42;
const HOVER: u32 = 0x2C2C33;
const HOVER_LINE: u32 = 0x414149;
const TEXT: u32 = 0xF5F5F7;
const WHITE: u32 = 0xFFFFFF;
const DIM: u32 = 0xB4B4BC;
const KEY_BG: u32 = 0x1C1C20;
const KEY_LINE: u32 = 0x38383F;

const WM_MOUSELEAVE: u32 = 0x02A3;
/// The user went to another window.
const WM_LEFT: u32 = WM_APP;
const FADE_TIMER: usize = 9;

/// Shows it at the mouse, or under a box on the screen and at least as wide, until the user picks something, and returns that, or 0.
/// None when it can't be drawn. The normal menu of Windows does the job then.
pub fn show(entries: &[Entry], under: Option<RECT>) -> Option<usize> {
    unsafe { run(entries, under) }.map_err(|e| crate::log(&format!("Menu: {}", e.message()))).ok()
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if message == WM_ACTIVATE && wparam.0 & 0xFFFF == 0 {
            let _ = PostMessageW(Some(window), WM_LEFT, WPARAM(0), LPARAM(0));
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

unsafe fn run(entries: &[Entry], under: Option<RECT>) -> Result<usize> {
    unsafe {
        let class = w!("AuroraVisionMenu");
        // Clicked again: the open one goes away.
        if let Ok(open) = FindWindowW(class, PCWSTR::null()) {
            let _ = PostMessageW(Some(open), WM_LEFT, WPARAM(0), LPARAM(0));
            return Ok(0);
        }
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        // No WS_EX_LAYERED: DWM honours the alpha of the window surface and blurs what is behind it.
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("Aurora Vision menu"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?;
        let glass = crate::glass::enable(window);
        let mut gdi_plus = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        GdiplusStartup(&mut gdi_plus, &input, std::ptr::null_mut());
        let mut at = POINT::default();
        match under {
            Some(b) => at = POINT { x: b.right - 1, y: b.bottom - 1 },
            None => {
                let _ = GetCursorPos(&mut at);
            }
        }
        let dpi = crate::screens::dpi(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST));
        let font = CreateFontW(
            -15 * dpi / 96, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        let key_font = CreateFontW(
            -12 * dpi / 96, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        let result = Menu { window, entries, dpi, font, key_font, width: 0, height: 0, key_widths: Vec::new(), glass }.talk(under);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(key_font.into());
        GdiplusShutdown(gdi_plus);
        let _ = DestroyWindow(window);
        result
    }
}

struct Menu<'a> {
    window: HWND,
    entries: &'a [Entry],
    dpi: i32,
    font: HFONT,
    key_font: HFONT,
    width: i32,
    height: i32,
    /// The width of each shortcut text, in pixels.
    key_widths: Vec<i32>,
    /// Windows can blur behind the window and honour its alpha.
    glass: bool,
}

impl Menu<'_> {
    fn px(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    unsafe fn width_of(dc: HDC, font: HFONT, text: &str) -> i32 {
        unsafe {
            let old = SelectObject(dc, font.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &text.encode_utf16().collect::<Vec<_>>(), &mut size);
            SelectObject(dc, old);
            size.cx
        }
    }

    /// The shortcut pill of a row.
    fn key_area(&self, top: i32, bottom: i32, text_width: i32) -> RECT {
        let height = self.px(KEY_HEIGHT);
        let width = text_width + self.px(2 * KEY_PAD);
        let right = self.width - self.px(EDGE + INSET);
        let centre = (top + bottom) / 2;
        RECT { left: right - width, top: centre - height / 2, right, bottom: centre + height / 2 }
    }

    unsafe fn talk(mut self, under: Option<RECT>) -> Result<usize> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut max_label = 0;
            let mut max_key = 0;
            let mut key_widths = Vec::with_capacity(self.entries.len());
            for entry in self.entries {
                if entry.0 == 0 {
                    key_widths.push(0);
                    continue;
                }
                max_label = max_label.max(Self::width_of(dc, self.font, &entry.1));
                let key = if entry.2.is_empty() { 0 } else { Self::width_of(dc, self.key_font, &entry.2) };
                max_key = max_key.max(key);
                key_widths.push(key);
            }
            let _ = DeleteDC(dc);

            let has_keys = max_key > 0;
            let key_column = if has_keys { self.px(KEY_GAP) + max_key + self.px(2 * KEY_PAD) } else { 0 };
            let mut width = (max_label + key_column + self.px(2 * (EDGE + INSET) + 8)).max(self.px(MIN_WIDTH));

            let mut heights = Vec::with_capacity(self.entries.len());
            let mut full_height = self.px(EDGE);
            for entry in self.entries {
                let height = self.px(if entry.0 == 0 { LINE } else { ROW });
                heights.push(height);
                full_height += height;
            }
            let full_height = full_height + self.px(EDGE);

            let mut mouse = POINT::default();
            match under {
                Some(b) => mouse = POINT { x: b.right - 1, y: b.bottom - 1 },
                None => GetCursorPos(&mut mouse)?,
            }
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST), &mut screen);
            let work = screen.rcWork;
            let away = self.px(AWAY);
            let room = (work.right - work.left - 2 * away).max(self.px(MIN_WIDTH));
            width = width.min(room);
            let tall = (work.bottom - work.top - 2 * away).max(self.px(ROW + 2 * EDGE));
            self.width = width;
            self.height = full_height.min(tall);
            self.key_widths = key_widths;
            let inner = self.height - 2 * self.px(EDGE);
            // Only the rows that fit are shown. A long list scrolls with the mouse wheel and follows the arrow keys.
            let layout = |start: usize| -> (Vec<(usize, i32, i32)>, usize) {
                let mut y = self.px(EDGE);
                let mut shown = Vec::new();
                let mut end = start;
                for n in start..self.entries.len() {
                    let height = heights[n];
                    if y + height > self.px(EDGE) + inner && !shown.is_empty() {
                        break;
                    }
                    shown.push((n, y, y + height));
                    y += height;
                    end = n + 1;
                }
                (shown, end)
            };
            let mut start = 0usize;
            let (mut shown, mut end) = layout(start);

            // At the mouse is under a box without a size. The right edges of a box and its list are in line.
            let near = under.unwrap_or(RECT { left: mouse.x, top: mouse.y, right: mouse.x + self.width, bottom: mouse.y });
            let (x, y) = place(near, (self.width, self.height), work, away);
            SetWindowPos(self.window, None, x, y, self.width, self.height, SWP_NOZORDER | SWP_NOACTIVATE)?;

            let mut chosen = None;
            let mut opacity = if self.glass { 0.0 } else { 1.0 };
            self.present(&shown, chosen, opacity)?;
            let _ = ShowWindow(self.window, SW_SHOW);
            if self.glass {
                SetTimer(Some(self.window), FADE_TIMER, 16, None);
            }
            // Leaving it closes it, and that needs it to be in front first.
            let _ = SetForegroundWindow(self.window);

            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                if message.hwnd != self.window {
                    DispatchMessageW(&message);
                    continue;
                }
                let y = (message.lParam.0 >> 16) as i16 as i32;
                let under = shown.iter().find(|(_, top, bottom)| (*top..*bottom).contains(&y)).map(|(n, ..)| *n).filter(|n| self.entries[*n].0 != 0);
                let new = match message.message {
                    WM_LEFT | WM_CLOSE => return Ok(0),
                    // Fades in for a moment, then the timer stops.
                    WM_TIMER if message.wParam.0 == FADE_TIMER => {
                        opacity = (opacity + 0.18).min(1.0);
                        if opacity >= 1.0 {
                            let _ = KillTimer(Some(self.window), FADE_TIMER);
                        }
                        self.present(&shown, chosen, opacity)?;
                        continue;
                    }
                    WM_MOUSEWHEEL => {
                        let delta = (message.wParam.0 >> 16) as i16 as i32;
                        if delta > 0 && start > 0 {
                            start -= 1;
                        } else if delta < 0 && end < self.entries.len() {
                            start += 1;
                        } else {
                            continue;
                        }
                        let (next_shown, next_end) = layout(start);
                        shown = next_shown;
                        end = next_end;
                        chosen = chosen.filter(|n| shown.iter().any(|(index, ..)| index == n));
                        self.present(&shown, chosen, opacity)?;
                        continue;
                    }
                    WM_MOUSEMOVE => {
                        let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut leave);
                        under
                    }
                    WM_MOUSELEAVE => None,
                    WM_LBUTTONUP | WM_RBUTTONUP if under.is_some() => return Ok(under.filter(|n| self.entries[*n].0 != 0).map_or(0, |n| self.entries[n].0)),
                    WM_KEYDOWN => match VIRTUAL_KEY(message.wParam.0 as u16) {
                        VK_ESCAPE => return Ok(0),
                        VK_RETURN | VK_SPACE if chosen.is_some() => return Ok(chosen.map_or(0, |n: usize| self.entries[n].0)),
                        VK_DOWN => next(self.entries, chosen, true),
                        VK_UP => next(self.entries, chosen, false),
                        _ => chosen,
                    },
                    WM_PAINT => {
                        let _ = ValidateRect(Some(self.window), None);
                        self.present(&shown, chosen, opacity)?;
                        continue;
                    }
                    _ => {
                        DispatchMessageW(&message);
                        continue;
                    }
                };
                if new != chosen {
                    chosen = new;
                    // The arrow keys may go past what fits on the screen.
                    if let Some(n) = chosen
                        && !shown.iter().any(|(index, ..)| *index == n)
                    {
                        if n < start {
                            start = n;
                        } else {
                            while start + 1 < self.entries.len() {
                                start += 1;
                                let (next_shown, next_end) = layout(start);
                                if next_shown.iter().any(|(index, ..)| *index == n) {
                                    shown = next_shown;
                                    end = next_end;
                                    break;
                                }
                            }
                        }
                        let (next_shown, next_end) = layout(start);
                        shown = next_shown;
                        end = next_end;
                    }
                    self.present(&shown, chosen, opacity)?;
                }
            }
            // The app is ending, and its own loop has to know that too.
            PostQuitMessage(message.wParam.0 as i32);
            Ok(0)
        }
    }

    unsafe fn present(&self, shown: &[(usize, i32, i32)], chosen: Option<usize>, opacity: f32) -> Result<()> {
        unsafe {
            let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: self.width, biHeight: -self.height, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let dc = CreateCompatibleDC(None);
            let mut pixels = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            const PREMULTIPLIED: i32 = 0xE200B;
            let (mut image, mut graphics) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateBitmapFromScan0(self.width, self.height, self.width * 4, PREMULTIPLIED, Some(pixels as _), &mut image);
            GdipGetImageGraphicsContext(image as _, &mut graphics);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipGraphicsClear(graphics, 0xFF000000 | BACK);
            contours(graphics, self.width as f32, self.height as f32, self.scale());

            let (left, right) = (self.px(EDGE), self.width - self.px(EDGE));
            for (index, top, bottom) in shown {
                let entry = &self.entries[*index];
                if entry.0 == 0 {
                    let area = [left + self.px(INSET), (top + bottom) / 2, right - left - self.px(2 * INSET), self.px(1).max(1)].map(|n| n as f32);
                    fill_round(graphics, area, (area[3] / 2.0).max(1.0), SEP);
                } else if chosen == Some(*index) {
                    let area = [left as f32, *top as f32, (right - left) as f32, (bottom - top) as f32];
                    let radius = self.px(10) as f32;
                    fill_round(graphics, area, radius, HOVER);
                    stroke_round(graphics, area, radius, HOVER_LINE, 1.0 * self.scale());
                }
                if entry.0 != 0 && !entry.2.is_empty() {
                    let key = self.key_area(*top, *bottom, self.key_widths[*index]);
                    let area = [key.left as f32, key.top as f32, (key.right - key.left) as f32, (key.bottom - key.top) as f32];
                    let radius = self.px(7) as f32;
                    fill_round(graphics, area, radius, KEY_BG);
                    stroke_round(graphics, area, radius, KEY_LINE, 1.0 * self.scale());
                }
            }
            // A fine line around the glass panel.
            let radius = self.px(RADIUS) as f32;
            stroke_round(graphics, [0.5, 0.5, self.width as f32 - 1.0, self.height as f32 - 1.0], radius, BORDER, 1.0 * self.scale());
            GdipDeleteGraphics(graphics);
            GdipDisposeImage(image as _);

            let old = SelectObject(dc, bitmap.into());
            for (index, top, bottom) in shown {
                let entry = &self.entries[*index];
                if entry.0 == 0 {
                    continue;
                }
                let selected = chosen == Some(*index);
                let key = if entry.2.is_empty() { None } else { Some(self.key_area(*top, *bottom, self.key_widths[*index])) };
                let text_right = key.map_or(right - self.px(INSET), |k| k.left - self.px(KEY_GAP));
                let area = RECT { left: left + self.px(INSET), top: *top, right: text_right, bottom: *bottom };
                if area.right > area.left {
                    let rgb = if selected { WHITE } else { TEXT };
                    let mut text: Vec<u16> = entry.1.encode_utf16().collect();
                    crate::glass::text(dc, self.font, &mut text, area, (rgb, rgb), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                }
                if let Some(key) = key
                    && key.right > key.left
                {
                    let rgb = if selected { WHITE } else { DIM };
                    let mut text: Vec<u16> = entry.2.encode_utf16().collect();
                    crate::glass::text(dc, self.key_font, &mut text, key, (rgb, rgb), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                }
            }
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (self.width * self.height) as usize);
            if self.glass {
                crate::glass::soften(pixels, self.width as usize, &RECT { right: self.width, bottom: self.height, ..Default::default() }, |_| |_| false);
                crate::glass::fade(pixels, opacity);
                crate::glass::mask_round(pixels, self.width as usize, self.height as usize, self.px(RADIUS));
            }
            let screen = GetDC(Some(self.window));
            let _ = BitBlt(screen, 0, 0, self.width, self.height, Some(dc), 0, 0, SRCCOPY);
            ReleaseDC(Some(self.window), screen);
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            Ok(())
        }
    }
}

/// A rounded box filled with one colour.
unsafe fn fill_round(graphics: *mut GpGraphics, [x, y, w, h]: [f32; 4], radius: f32, rgb: u32) {
    unsafe {
        let path = rounded_path(x, y, w, h, radius);
        let mut brush = std::ptr::null_mut();
        GdipCreateSolidFill(0xFF000000 | rgb, &mut brush);
        GdipFillPath(graphics, brush as _, path);
        GdipDeleteBrush(brush as _);
        GdipDeletePath(path);
    }
}

/// A rounded outline.
unsafe fn stroke_round(graphics: *mut GpGraphics, [x, y, w, h]: [f32; 4], radius: f32, rgb: u32, width: f32) {
    unsafe {
        let path = rounded_path(x, y, w, h, radius);
        let mut pen = std::ptr::null_mut();
        GdipCreatePen1(0xFF000000 | rgb, width.max(1.0), UnitPixel, &mut pen);
        GdipDrawPath(graphics, pen, path);
        GdipDeletePen(pen);
        GdipDeletePath(path);
    }
}

unsafe fn rounded_path(x: f32, y: f32, width: f32, height: f32, radius: f32) -> *mut windows::Win32::Graphics::GdiPlus::GpPath {
    unsafe {
        let mut path = std::ptr::null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let radius = radius.min(width / 2.0).min(height / 2.0).max(0.0);
        let d = radius * 2.0;
        let (r, b) = (x + width, y + height);
        for (ax, ay, start) in [(x, y, 180.0), (r - d, y, 270.0), (r - d, b - d, 0.0), (x, b - d, 90.0)] {
            GdipAddPathArc(path, ax, ay, d, d, start, 90.0);
        }
        GdipClosePathFigure(path);
        path
    }
}

/// Faint topographic loops, like the rest of Aurora's apps. They stay inside the panel.
unsafe fn contours(graphics: *mut GpGraphics, width: f32, height: f32, scale: f32) {
    unsafe {
        let mut pen = std::ptr::null_mut();
        GdipCreatePen1(0xFF000000 | CONTOUR, (1.0 * scale).max(1.0), UnitPixel, &mut pen);
        GdipSetPenLineJoin(pen, LineJoinRound);
        let margin = 5.0 * scale;
        const LOOPS: [((f32, f32), (f32, f32), u32); 3] = [
            ((0.18, 0.24), (0.16, 0.20), 1),
            ((0.82, 0.72), (0.17, 0.20), 2),
            ((0.48, 0.86), (0.27, 0.10), 3),
        ];
        for ((cx, cy), (rx, ry), phase) in LOOPS {
            for ring in 1..=3 {
                let size = ring as f32 * 0.34;
                let mut points = Vec::with_capacity(30);
                for i in 0..=28 {
                    let angle = i as f32 / 28.0 * std::f32::consts::TAU;
                    let wobble = 1.0 + 0.10 * (3.0 * angle + phase as f32).sin() + 0.05 * (5.0 * angle - phase as f32 * 0.7).cos();
                    let x = (cx + rx * size * angle.cos() * wobble) * width;
                    let y = (cy + ry * size * angle.sin() * wobble) * height;
                    points.push(PointF { X: x.clamp(margin, (width - margin).max(margin)), Y: y.clamp(margin, (height - margin).max(margin)) });
                }
                GdipDrawLines(graphics, pen, points.as_ptr(), points.len() as i32);
            }
        }
        GdipDeletePen(pen);
    }
}

/// Below the box, or above it when there is no room, and never over an edge.
fn place(near: RECT, (width, height): (i32, i32), screen: RECT, away: i32) -> (i32, i32) {
    let y = if near.bottom + height > screen.bottom - away { near.top - height } else { near.bottom };
    let within = |n: i32, least: i32, most: i32| n.min(most - away).max(least + away);
    (within(near.right - width, screen.left, screen.right - width), within(y, screen.top, screen.bottom - height))
}

/// The entry the arrow keys go to.
fn next(entries: &[Entry], from: Option<usize>, down: bool) -> Option<usize> {
    let count = entries.len();
    let start = from.unwrap_or(if down { count - 1 } else { 0 });
    (1..=count).map(|n| if down { start + n } else { start + count - n } % count).find(|n| entries[*n].0 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_the_screen() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let at = |x, y| place(RECT { left: x, top: y, right: x + 250, bottom: y }, (250, 200), screen, 8);
        assert_eq!(at(100, 100), (100, 100));
        assert_eq!(at(1800, 1060), (1662, 832), "at the clock, above the taskbar");
        assert_eq!(at(1800, 900), (1662, 700), "in the box with hidden icons");
        assert_eq!(at(0, 0), (8, 8));
        let under = |top| place(RECT { left: 300, top, right: 600, bottom: top + 28 }, (400, 200), screen, 8);
        assert_eq!((under(100), under(900)), ((200, 128), (200, 700)), "a list wider than its box");
    }

    #[test]
    fn arrow_keys_skip_lines_and_go_around() {
        let entries = [1, 0, 2, 3].map(|n| (n, String::new(), String::new()));
        assert_eq!(next(&entries, None, true), Some(0));
        assert_eq!(next(&entries, None, false), Some(3));
        assert_eq!(next(&entries, Some(0), true), Some(2));
        assert_eq!(next(&entries, Some(2), false), Some(0));
        assert_eq!(next(&entries, Some(3), true), Some(0));
    }
}
