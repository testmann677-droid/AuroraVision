//! The menu of the tray icon and the lists in the settings, on the same glass as the settings, or just as dark without it.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{
    GdipCreateBitmapFromScan0, GdipDeleteGraphics, GdipDisposeImage, GdipGetImageGraphicsContext, GdipGraphicsClear, GdipSetSmoothingMode, GdiplusShutdown,
    GdiplusStartup, GdiplusStartupInput, SmoothingModeAntiAlias,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// What it does, its text and its hotkey. The first is 0 for a line between others.
pub type Entry = (usize, String, String);

// Sizes are for a 96 DPI screen and scaled when used.
const ROW: i32 = 32;
const LINE: i32 = 9;
/// Around all rows, and between the edge of a row and its text.
const EDGE: i32 = 6;
const INSET: i32 = 12;
/// Free space to the edges of the screen.
const AWAY: i32 = 8;

const WM_MOUSELEAVE: u32 = 0x02A3;
/// The user went to another window.
const WM_LEFT: u32 = WM_APP;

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
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, class, w!("Aurora Vision menu"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?;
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
            -14 * dpi / 96, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        let result = Menu { window, entries, under, dpi, font, width: 0, glass }.talk();
        let _ = DeleteObject(font.into());
        GdiplusShutdown(gdi_plus);
        let _ = DestroyWindow(window);
        result
    }
}

struct Menu<'a> {
    window: HWND,
    entries: &'a [Entry],
    under: Option<RECT>,
    dpi: i32,
    font: HFONT,
    width: i32,
    /// Windows 10 can't, and it can be turned off.
    glass: bool,
}

impl Menu<'_> {
    fn px(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }

    /// Where every row starts and ends, and the height of all.
    fn rows(&self) -> (Vec<(i32, i32)>, i32) {
        let mut y = self.px(EDGE);
        let rows = self.entries.iter().map(|e| {
            let top = y;
            y += self.px(if e.0 == 0 { LINE } else { ROW });
            (top, y)
        });
        let rows = rows.collect();
        (rows, y + self.px(EDGE))
    }

    unsafe fn text_width(&self, dc: HDC, text: &str) -> i32 {
        let mut size = SIZE::default();
        let _ = unsafe { GetTextExtentPoint32W(dc, &text.encode_utf16().collect::<Vec<_>>(), &mut size) };
        size.cx
    }

    unsafe fn talk(mut self) -> Result<usize> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, self.font.into());
            let widest = |part: fn(&Entry) -> &str| self.entries.iter().map(|e| self.text_width(dc, part(e))).max().unwrap_or(0);
            let (text, key) = (widest(|e| &e.1), widest(|e| &e.2));
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            self.width = (text + key + self.px(2 * (EDGE + INSET) + 36)).max(self.under.map_or(0, |b| b.right - b.left));

            let (rows, height) = self.rows();
            let mut mouse = POINT::default();
            match self.under {
                Some(b) => mouse = POINT { x: b.right - 1, y: b.bottom - 1 },
                None => GetCursorPos(&mut mouse)?,
            }
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST), &mut screen);
            // At the mouse is under a box without a size. The right edges of a box and its list are in line.
            let near = self.under.unwrap_or(RECT { left: mouse.x, top: mouse.y, right: mouse.x + self.width, bottom: mouse.y });
            let (x, y) = place(near, (self.width, height), screen.rcWork, self.px(AWAY));
            SetWindowPos(self.window, None, x, y, self.width, height, SWP_NOZORDER | SWP_NOACTIVATE)?;
            let mut alpha = 0u8;
            let _ = SetLayeredWindowAttributes(self.window, COLORREF(0), alpha, LWA_ALPHA);
            let _ = ShowWindow(self.window, SW_SHOW);
            SetTimer(Some(self.window), 9, 15, None);
            // Leaving it closes it, and that needs it to be in front first.
            let _ = SetForegroundWindow(self.window);

            let mut chosen = None;
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                if message.hwnd != self.window {
                    DispatchMessageW(&message);
                    continue;
                }
                let y = (message.lParam.0 >> 16) as i16 as i32;
                let under = rows.iter().position(|(top, bottom)| (*top..*bottom).contains(&y)).filter(|n| self.entries[*n].0 != 0);
                let new = match message.message {
                    WM_LEFT | WM_CLOSE => return Ok(0),
                    // Fades in for a moment, then the timer stops.
                    WM_TIMER => {
                        alpha = alpha.saturating_add(38);
                        let _ = SetLayeredWindowAttributes(self.window, COLORREF(0), alpha, LWA_ALPHA);
                        if alpha >= 255 {
                            let _ = KillTimer(Some(self.window), 9);
                        }
                        self.present(&rows, height, chosen)?;
                        continue;
                    }
                    WM_MOUSEMOVE => {
                        let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut leave);
                        under
                    }
                    WM_MOUSELEAVE => None,
                    WM_LBUTTONUP | WM_RBUTTONUP if under.is_some() => return Ok(under.map_or(0, |n| self.entries[n].0)),
                    WM_KEYDOWN => match VIRTUAL_KEY(message.wParam.0 as u16) {
                        VK_ESCAPE => return Ok(0),
                        VK_RETURN | VK_SPACE if chosen.is_some() => return Ok(chosen.map_or(0, |n: usize| self.entries[n].0)),
                        VK_DOWN => next(self.entries, chosen, true),
                        VK_UP => next(self.entries, chosen, false),
                        _ => chosen,
                    },
                    WM_PAINT => {
                        let _ = ValidateRect(Some(self.window), None);
                        self.present(&rows, height, chosen)?;
                        continue;
                    }
                    _ => {
                        DispatchMessageW(&message);
                        continue;
                    }
                };
                if new != chosen {
                    chosen = new;
                    self.present(&rows, height, chosen)?;
                }
            }
            // The app is ending, and its own loop has to know that too.
            PostQuitMessage(message.wParam.0 as i32);
            Ok(0)
        }
    }

    unsafe fn present(&self, rows: &[(i32, i32)], height: i32, chosen: Option<usize>) -> Result<()> {
        unsafe {
            let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: self.width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() };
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
            GdipCreateBitmapFromScan0(self.width, height, self.width * 4, PREMULTIPLIED, Some(pixels as _), &mut image);
            GdipGetImageGraphicsContext(image as _, &mut graphics);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipGraphicsClear(graphics, 0xFF0A0A0B);
            let (left, right) = (self.px(EDGE), self.width - self.px(EDGE));
            for (n, (entry, (top, bottom))) in self.entries.iter().zip(rows).enumerate() {
                if entry.0 == 0 {
                    let area = [left + self.px(INSET), (top + bottom) / 2, right - left - self.px(2 * INSET), self.px(1)].map(|n| n as f32);
                    crate::popup::fill(graphics, area, 0.4, (0xFF26262A, 0xFF26262A), true);
                } else if chosen == Some(n) {
                    let area = [left, *top, right - left, bottom - top].map(|n| n as f32);
                    crate::popup::fill(graphics, area, self.px(8) as f32, (0xFF252529, 0xFF252529), true);
                }
            }
            if !self.glass {
                // A line around it, or it would not stand out from the settings.
                let (line, wide, high) = (self.px(1).max(1), self.width, height);
                for area in [[0, 0, wide, line], [0, high - line, wide, line], [0, 0, line, high], [wide - line, 0, line, high]] {
                    crate::popup::fill(graphics, area.map(|n| n as f32), 0.4, (0xFF26262A, 0xFF26262A), true);
                }
            }
            GdipDeleteGraphics(graphics);
            GdipDisposeImage(image as _);

            let old = SelectObject(dc, bitmap.into());
            for ((_, text, key), (top, bottom)) in self.entries.iter().zip(rows) {
                let area = RECT { left: left + self.px(INSET), top: *top, right: right - self.px(INSET), bottom: *bottom };
                for (text, color, side) in [(text, 0xF2F2F4, DT_LEFT), (key, 0x9A9AA0, DT_RIGHT)] {
                    if !text.is_empty() {
                        crate::glass::text(dc, self.font, &mut text.encode_utf16().collect::<Vec<_>>(), area, (color, color), side | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    }
                }
            }
            let _ = GdiFlush();
            if self.glass {
                crate::glass::soften(std::slice::from_raw_parts_mut(pixels as *mut u32, (self.width * height) as usize), self.width as usize, &RECT { right: self.width, bottom: height, ..Default::default() }, |_| |_| false);
            }
            let screen = GetDC(Some(self.window));
            let _ = BitBlt(screen, 0, 0, self.width, height, Some(dc), 0, 0, SRCCOPY);
            ReleaseDC(Some(self.window), screen);
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            Ok(())
        }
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
