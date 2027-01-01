#![windows_subsystem = "windows"]
//! Aurora Vision Setup. Installs the app into Program Files, makes shortcuts and an uninstall entry,
//! and removes everything again with --uninstall. The window is dark glass with faint contour lines,
//! white type and the camera-lens Aurora Vision mark.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::transmute;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::result::Result::{Err, Ok};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, s, w};

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.exe"));
const LICENSE: &str = include_str!(concat!(env!("OUT_DIR"), "/LICENSE"));
const THIRD_PARTY: &str = include_str!(concat!(env!("OUT_DIR"), "/THIRD-PARTY.md"));
const VERSION: &str = include_str!(concat!(env!("OUT_DIR"), "/version.txt"));

const WIDTH: i32 = 640;
const HEIGHT: i32 = 448;

// Black, dark grey, grey and white only.
const BACK: u32 = 0x111113;
const CARD: u32 = 0x1C1C20;
const LINE: u32 = 0x34343A;
const TEXT: u32 = 0xF5F5F7;
const DIM: u32 = 0xA0A0A8;
const TRACK: u32 = 0x2A2A2F;
const WHITE: u32 = 0xFFFFFF;
const ON_PRIMARY: u32 = 0x111113;
const HOVER: u32 = 0x303036;
const HAIRLINE: u32 = 0x26262B;
const WM_MOUSELEAVE: u32 = 0x02A3;
const NO_WINDOW: u32 = 0x08000000;

thread_local! {
    static GLASS: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    Change,
    Desktop,
    StartMenu,
    Install,
    Cancel,
    Finish,
    Remove,
    Close,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Welcome,
    Installing,
    Done,
    RemoveWelcome,
    Removing,
    Removed,
}

struct App {
    page: Page,
    hover: Option<Btn>,
    target: PathBuf,
    desktop: bool,
    start_menu: bool,
    /// 0 to 4 while installing or removing.
    step: usize,
    /// 0 to 1.
    progress: f32,
    error: String,
    uninstall: bool,
    launched: bool,
    fade: f32,
}

thread_local! {
    static APP: RefCell<App> = RefCell::new(App {
        page: Page::Welcome,
        hover: None,
        target: default_folder(),
        desktop: true,
        start_menu: true,
        step: 0,
        progress: 0.0,
        error: String::new(),
        uninstall: false,
        launched: false,
        fade: 0.0,
    });
}

fn default_folder() -> PathBuf {
    let base = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Program Files"));
    base.join("AuroraVision")
}

fn local_folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("AuroraVision")
}

fn desktop_lnk() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Desktop").join("Aurora Vision.lnk")
}

fn start_lnk() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Aurora Vision.lnk")
}

fn uninstall_lnk() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Uninstall Aurora Vision.lnk")
}

fn hidden(command: &mut Command) -> std::process::Output {
    use std::os::windows::process::CommandExt;
    command.creation_flags(NO_WINDOW).output().unwrap_or_else(|e| std::process::Output { status: Default::default(), stdout: Vec::new(), stderr: e.to_string().into_bytes() })
}

fn reg_add(name: &str, kind: &str, value: &str) {
    let key = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision";
    let _ = hidden(Command::new("reg").args(["add", key, "/v", name, "/t", kind, "/d", value, "/f"]));
}

fn shortcut(lnk: &Path, target: &Path, args: &str, icon: &Path) -> std::result::Result<(), String> {
    if let Some(parent) = lnk.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let esc = |s: &str| s.replace('\'', "''");
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath='{}'; $s.Arguments='{}'; $s.WorkingDirectory='{}'; $s.IconLocation='{},0'; $s.Description='Aurora Vision'; $s.Save()",
        esc(&lnk.display().to_string()),
        esc(&target.display().to_string()),
        esc(args),
        esc(&target.parent().unwrap_or(Path::new(".")).display().to_string()),
        esc(&icon.display().to_string()),
    );
    let out = hidden(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps]));
    if out.status.success() { Ok(()) } else { Err(format!("Could not make the shortcut {}: {}", lnk.display(), String::from_utf8_lossy(&out.stderr))) }
}

/// One of the four things installing does. Returns false when there is nothing (more) to do.
fn install_step(app: &App, step: usize) -> std::result::Result<bool, String> {
    let target = &app.target;
    match step {
        0 => {
            std::fs::create_dir_all(target).map_err(|e| format!("Cannot create {}: {e}", target.display()))?;
            std::fs::create_dir_all(local_folder()).map_err(|e| format!("Cannot create {}: {e}", local_folder().display()))?;
        }
        1 => {
            if PAYLOAD.is_empty() {
                return Err("This installer has no AuroraVision.exe inside.".into());
            }
            std::fs::write(target.join("AuroraVision.exe"), PAYLOAD).map_err(|e| format!("Cannot write AuroraVision.exe: {e}"))?;
            let _ = std::fs::write(target.join("LICENSE"), LICENSE);
            let _ = std::fs::write(target.join("THIRD-PARTY.md"), THIRD_PARTY);
            std::fs::write(target.join("installed.txt"), "Aurora Vision is installed in this folder. Settings are kept in %LOCALAPPDATA%\\AuroraVision.\r\n")
                .map_err(|e| format!("Cannot write installed.txt: {e}"))?;
        }
        2 => {
            let exe = target.join("AuroraVision.exe");
            if app.desktop {
                shortcut(&desktop_lnk(), &exe, "", &exe)?;
            }
            if app.start_menu {
                shortcut(&start_lnk(), &exe, "", &exe)?;
                let uninst = target.join("Uninstall.exe");
                let _ = shortcut(&uninstall_lnk(), &uninst, "--uninstall", &exe);
            }
        }
        3 => {
            let exe = match std::env::current_exe() {
                Ok(e) => e,
                Err(e) => return Err(format!("Cannot find this installer: {e}")),
            };
            let _ = std::fs::copy(&exe, target.join("Uninstall.exe"));
            let _ = std::fs::write(local_folder().join("installed.txt"), "Aurora Vision is installed.\r\n");
            let exe_text = target.join("AuroraVision.exe").display().to_string();
            let uninst_text = format!("\"{}\" --uninstall", target.join("Uninstall.exe").display());
            reg_add("DisplayName", "REG_SZ", "Aurora Vision");
            reg_add("DisplayVersion", "REG_SZ", VERSION.trim());
            reg_add("Publisher", "REG_SZ", "Aurora Technologies");
            reg_add("DisplayIcon", "REG_SZ", &exe_text);
            reg_add("InstallLocation", "REG_SZ", &target.display().to_string());
            reg_add("UninstallString", "REG_SZ", &uninst_text);
            reg_add("QuietUninstallString", "REG_SZ", &format!("{uninst_text} --silent"));
            reg_add("EstimatedSize", "REG_DWORD", &((PAYLOAD.len() / 1024).max(1024)).to_string());
            reg_add("NoModify", "REG_DWORD", "1");
            reg_add("NoRepair", "REG_DWORD", "1");
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn uninstall_step(app: &App, step: usize) -> std::result::Result<bool, String> {
    let target = &app.target;
    let target = if target.join("AuroraVision.exe").exists() || target.join("installed.txt").exists() { target.clone() } else { default_folder() };
    match step {
        0 => {
            let _ = hidden(Command::new("taskkill").args(["/IM", "AuroraVision.exe", "/F"]));
            let _ = std::fs::remove_file(desktop_lnk());
            let _ = std::fs::remove_file(start_lnk());
            let _ = std::fs::remove_file(uninstall_lnk());
        }
        1 => {
            let _ = hidden(Command::new("reg").args(["delete", r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision", "/f"]));
            let _ = hidden(Command::new("reg").args(["delete", r"HKCU\Software\AuroraVision", "/f"]));
            let _ = hidden(Command::new("reg").args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "Aurora Vision", "/f"]));
        }
        2 => {
            for name in ["AuroraVision.exe", "AuroraVision.old.exe", "AuroraVision.new.exe", "Uninstall.exe", "installed.txt", "LICENSE", "THIRD-PARTY.md", "config.txt", "log.txt", "update.txt"] {
                let _ = std::fs::remove_file(target.join(name));
            }
            let _ = std::fs::remove_dir(&target);
        }
        3 => {
            // Settings and the log are removed. Clips in Videos\AuroraVision stay, because they are the user's.
            let _ = std::fs::remove_dir_all(local_folder());
            if let Ok(exe) = std::env::current_exe() {
                let path = exe.display().to_string();
                let folder = exe.parent().map(|p| p.display().to_string()).unwrap_or_default();
                let cmd = format!("ping 127.0.0.1 -n 2 > nul & del /f /q \"{path}\" & rmdir /s /q \"{folder}\"");
                let _ = Command::new("cmd").args(["/c", &cmd]).spawn();
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn install_now(target: &Path, desktop: bool, start_menu: bool) -> std::result::Result<(), String> {
    let app = App { page: Page::Installing, hover: None, target: target.into(), desktop, start_menu, step: 0, progress: 0.0, error: String::new(), uninstall: false, launched: false, fade: 1.0 };
    for step in 0..4 {
        install_step(&app, step)?;
    }
    Ok(())
}

fn uninstall_now(target: &Path) -> std::result::Result<(), String> {
    let app = App { page: Page::Removing, hover: None, target: target.into(), desktop: false, start_menu: false, step: 0, progress: 0.0, error: String::new(), uninstall: true, launched: false, fade: 1.0 };
    for step in 0..4 {
        uninstall_step(&app, step)?;
    }
    Ok(())
}

// ---------- glass ----------

/// Turns on per-pixel alpha with an empty blur region and asks DWM for acrylic blur behind the window.
/// Returns false when the system does not do it, and the window is drawn solid then.
unsafe fn enable_glass(window: HWND) -> bool {
    unsafe {
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4);
        let region = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: BOOL(1),
            hRgnBlur: region,
            fTransitionOnMaximized: BOOL(0),
        };
        let alpha = DwmEnableBlurBehindWindow(window, &blur).is_ok();
        let _ = DeleteObject(region.into());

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
        const WCA_ACCENT_POLICY: u32 = 19;
        let Ok(user) = GetModuleHandleW(w!("user32.dll")) else { return alpha };
        let Some(proc) = GetProcAddress(user, s!("SetWindowCompositionAttribute")) else { return alpha };
        let set: Set = transmute(proc);
        let mut accent = false;
        for (state, color) in [(4u32, 0xCC101012u32), (3u32, 0x01131315u32)] {
            let mut policy = Accent { state, flags: 0, color, animation: 0 };
            let mut attribute = Attribute { what: WCA_ACCENT_POLICY, data: &mut policy as *mut _ as _, size: size_of::<Accent>() };
            if set(window, &mut attribute).as_bool() {
                accent = true;
                break;
            }
        }
        alpha || accent
    }
}

const GLASS_BACK: f32 = 17.0;
const GLASS_TINT: f32 = 0.74;

/// For a brightness: how solid the glass gets, and what to add to and multiply its parts with.
fn layer(brightness: u8) -> (u32, i32, i32) {
    let above = (brightness as f32 - GLASS_BACK) / (255.0 - GLASS_BACK);
    let fixed = |n: f32| (n * 65536.0) as i32;
    if above <= 0.0 {
        let solid = GLASS_TINT - above * 2.0;
        return ((solid * 255.0) as u32, 0, fixed(solid));
    }
    let light = above + 0.035 * (above / 0.03).min(1.0) * (1.0 - above);
    let times = light / above;
    let add = GLASS_BACK * (GLASS_TINT * (1.0 - light) + light - times);
    (((GLASS_TINT * (1.0 - light) + light) * 255.0).round() as u32, fixed(add), fixed(times))
}

/// Whether a pixel is inside the rounded corners of the window.
fn inside_round(width: i32, height: i32, radius: i32, x: i32, y: i32) -> bool {
    let dx = (radius - x).max(x + 1 - (width - radius)).max(0);
    let dy = (radius - y).max(y + 1 - (height - radius)).max(0);
    dx * dx + dy * dy <= radius * radius
}

/// Turns the opaque picture into premultiplied glass, fades it in, and clears the pixels outside the round corners.
unsafe fn soften(pixels: &mut [u32], width: usize, height: usize, fade: f32, radius: i32) {
    let layers: [_; 256] = std::array::from_fn(|n| layer(n as u8));
    let fade = fade.clamp(0.0, 1.0);
    for y in 0..height {
        for x in 0..width {
            let pixel = &mut pixels[y * width + x];
            let [blue, green, red, _] = pixel.to_le_bytes();
            let (solid, add, times) = layers[red.max(green).max(blue) as usize];
            let part = |color: u8| ((add + color as i32 * times) >> 16).clamp(0, solid as i32) as u32;
            let mut alpha = solid as f32 * fade;
            if !inside_round(width as i32, height as i32, radius, x as i32, y as i32) {
                alpha = 0.0;
            }
            let a = alpha.round().clamp(0.0, 255.0) as u32;
            let p = |color: u32| (color as f32 * fade).round().clamp(0.0, 255.0) as u32;
            *pixel = a << 24 | p(part(red)) << 16 | p(part(green)) << 8 | p(part(blue));
        }
    }
}

// ---------- drawing ----------

fn color(rgb: u32) -> u32 {
    0xFF000000 | rgb
}

fn px(dpi: i32, n: i32) -> f32 {
    (n * dpi / 96) as f32
}

fn mix(from: u32, to: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let part = |shift: u32| {
        let (a, b) = ((from >> shift) & 0xFF, (to >> shift) & 0xFF);
        ((a as f32 + (b as f32 - a as f32) * t).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

struct Paint {
    graphics: *mut GpGraphics,
    dc: HDC,
    dpi: i32,
}

impl Paint {
    fn p(&self, n: i32) -> f32 {
        px(self.dpi, n)
    }

    unsafe fn fill(&self, x: f32, y: f32, w: f32, h: f32, rgb: u32) {
        unsafe {
            let mut brush = std::ptr::null_mut();
            GdipCreateSolidFill(color(rgb), &mut brush);
            GdipFillRectangleI(self.graphics, brush as _, x as i32, y as i32, w as i32, h as i32);
            GdipDeleteBrush(brush as _);
        }
    }

    unsafe fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: u32) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(color(rgb), 1.2 * self.dpi as f32 / 96.0, UnitPixel, &mut pen);
            GdipDrawLine(self.graphics, pen, x1, y1, x2, y2);
            GdipDeletePen(pen);
        }
    }

    unsafe fn round(&self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: u32, filled: bool) {
        unsafe {
            let mut path = std::ptr::null_mut();
            GdipCreatePath(FillModeAlternate, &mut path);
            let d = (r * 2.0).min(w).min(h);
            for (ax, ay, start) in [(x, y, 180.0), (x + w - d, y, 270.0), (x + w - d, y + h - d, 0.0), (x, y + h - d, 90.0)] {
                GdipAddPathArc(path, ax, ay, d, d, start, 90.0);
            }
            GdipClosePathFigure(path);
            if filled {
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(color(rgb), &mut brush);
                GdipFillPath(self.graphics, brush as _, path);
                GdipDeleteBrush(brush as _);
            } else {
                let mut pen = std::ptr::null_mut();
                GdipCreatePen1(color(rgb), 1.2 * self.dpi as f32 / 96.0, UnitPixel, &mut pen);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    /// Draws text and returns its width and height. A color of 0 only measures it.
    unsafe fn text(&self, text: &str, size: f32, bold: bool, rgb: u32, x: f32, y: f32, width: f32, align: &str) -> (f32, f32) {
        unsafe {
            let (mut family, mut font, mut bounds) = (std::ptr::null_mut(), std::ptr::null_mut(), RectF::default());
            let face = if bold { w!("Segoe UI Semibold") } else { w!("Segoe UI") };
            GdipCreateFontFamilyFromName(face, std::ptr::null_mut(), &mut family);
            GdipCreateFont(family, size * self.dpi as f32 / 96.0, FontStyleRegular.0, UnitPixel, &mut font);
            GdipDeleteFontFamily(family);
            let (htext, room) = (HSTRING::from(text), RectF { X: x, Y: y, Width: width, Height: 2000.0 });
            GdipMeasureString(self.graphics, &htext, -1, font, &room, std::ptr::null(), &mut bounds, &mut 0, &mut 0);
            if rgb != 0 {
                let dx = match align {
                    "center" => (width - bounds.Width) / 2.0,
                    "right" => width - bounds.Width,
                    _ => 0.0,
                };
                let place = RectF { X: x + dx, Y: y, Width: width, Height: bounds.Height + 4.0 };
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(color(rgb), &mut brush);
                GdipDrawString(self.graphics, &htext, -1, font, &place, std::ptr::null(), brush as _);
                GdipDeleteBrush(brush as _);
            }
            GdipDeleteFont(font);
            (bounds.Width, bounds.Height)
        }
    }

    unsafe fn switch(&self, x: f32, center: f32, on: bool) {
        unsafe {
            let (w, h) = (self.p(40), self.p(22));
            let top = center - h / 2.0;
            self.round(x, top, w, h, h / 2.0, if on { 0xE8E8EA } else { TRACK }, true);
            let r = self.p(7);
            let kx = if on { x + w - self.p(11) } else { x + self.p(11) };
            let mut brush = std::ptr::null_mut();
            GdipCreateSolidFill(color(if on { ON_PRIMARY } else { DIM }), &mut brush);
            GdipFillEllipse(self.graphics, brush as _, kx - r, center - r, r * 2.0, r * 2.0);
            GdipDeleteBrush(brush as _);
        }
    }
}

/// Faint contour lines over the dark background, lighter at the top-left and fading towards the bottom.
unsafe fn contours(g: &Paint, w: f32, h: f32) {
    unsafe {
        let bands = 11;
        for band in 0..bands {
            let t = band as f32 / (bands - 1) as f32;
            let rgb = mix(0x2D2D33, 0x18181B, t);
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(color(rgb), 1.0 * g.dpi as f32 / 96.0, UnitPixel, &mut pen);
            let base = h * (band as f32 + 1.0) / (bands as f32 + 1.0);
            let points: Vec<PointF> = (0..=56)
                .map(|i| {
                    let u = i as f32 / 56.0;
                    let x = u * w;
                    let y = base
                        + (u * 5.6 + band as f32 * 0.82).sin() * h * 0.032
                        + (u * 11.0 - band as f32 * 0.55).cos() * h * 0.014
                        + (u * 2.2 + band as f32 * 1.7).sin() * h * 0.05;
                    PointF { X: x, Y: y }
                })
                .collect();
            GdipDrawLines(g.graphics, pen, points.as_ptr(), points.len() as i32);
            GdipDeletePen(pen);
        }
    }
}

fn board(dpi: i32, page: Page) -> Vec<(Btn, [f32; 4])> {
    let p = |n: i32| px(dpi, n);
    let y = p(HEIGHT - 64);
    let h = p(40);
    let mut areas = match page {
        Page::Welcome => vec![
            (Btn::Change, [p(WIDTH - 32 - 106), p(173), p(90), p(34)]),
            (Btn::Desktop, [p(40), p(238), p(WIDTH - 80), p(42)]),
            (Btn::StartMenu, [p(40), p(282), p(WIDTH - 80), p(42)]),
            (Btn::Cancel, [p(WIDTH - 32 - 126 - 12 - 96), y, p(96), h]),
            (Btn::Install, [p(WIDTH - 32 - 126), y, p(126), h]),
        ],
        Page::Done => vec![(Btn::Finish, [p(WIDTH - 32 - 126), y, p(126), h])],
        Page::RemoveWelcome => vec![
            (Btn::Cancel, [p(WIDTH - 32 - 126 - 12 - 96), y, p(96), h]),
            (Btn::Remove, [p(WIDTH - 32 - 126), y, p(126), h]),
        ],
        Page::Removed => vec![(Btn::Close, [p(WIDTH - 32 - 126), y, p(126), h])],
        _ => vec![],
    };
    if !matches!(page, Page::Installing | Page::Removing) {
        areas.push((Btn::Close, [p(WIDTH - 56), p(18), p(32), p(32)]));
    }
    areas
}

fn area(dpi: i32, page: Page, btn: Btn) -> [f32; 4] {
    board(dpi, page).into_iter().find(|(b, _)| *b == btn).map(|(_, a)| a).unwrap_or([0.0; 4])
}

fn hit(dpi: i32, page: Page, x: f32, y: f32) -> Option<Btn> {
    board(dpi, page).into_iter().find(|(_, [bx, by, bw, bh])| x >= *bx && x <= bx + bw && y >= *by && y <= by + bh).map(|(b, _)| b)
}

unsafe fn paint(window: HWND, dpi: i32) {
    unsafe {
        let app = APP.with(|a| {
            let a = a.borrow();
            (a.page, a.hover, a.target.display().to_string(), a.desktop, a.start_menu, a.progress, a.error.clone(), a.fade)
        });
        let (page, hover, target, desktop, start_menu, progress, error, fade) = app;
        let w = (px(dpi, WIDTH).round() as i32).max(1);
        let h = (px(dpi, HEIGHT).round() as i32).max(1);
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0) else {
            let _ = DeleteDC(dc);
            return;
        };
        let old = SelectObject(dc, bitmap.into());
        let (mut image, mut graphics) = (std::ptr::null_mut(), std::ptr::null_mut());
        const PREMULTIPLIED: i32 = 0xE200B;
        GdipCreateBitmapFromScan0(w, h, w * 4, PREMULTIPLIED, Some(pixels as _), &mut image);
        GdipGetImageGraphicsContext(image as _, &mut graphics);
        GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAlias);
        GdipGraphicsClear(graphics, color(BACK));
        let g = Paint { graphics, dc, dpi };
        let p = |n: i32| px(dpi, n);
        let (wf, hf) = (p(WIDTH), p(HEIGHT));

        contours(&g, wf, hf);
        // Subtle glass edge and top bar hairline.
        g.round(p(0), p(0), wf, hf, p(16), 0x303036, false);
        g.fill(p(24), p(66), p(WIDTH - 48), p(1), HAIRLINE);

        // Top bar: name and Setup subtitle. The lens icon is drawn after GDI+.
        g.text("Aurora Vision", 17.0, true, TEXT, p(68), p(16), p(300), "left");
        g.text("Setup", 12.5, false, DIM, p(69), p(40), p(300), "left");
        if !matches!(page, Page::Installing | Page::Removing) {
            let [cx, cy, cw, ch] = area(dpi, page, Btn::Close);
            let close_area = [p(WIDTH - 56), p(18), p(32), p(32)];
            let _ = (cx, cy, cw, ch);
            if hover == Some(Btn::Close) {
                g.round(close_area[0], close_area[1], close_area[2], close_area[3], p(8), HOVER, true);
            }
            let mx = close_area[0] + close_area[2] / 2.0;
            let my = close_area[1] + close_area[3] / 2.0;
            let rgb = if hover == Some(Btn::Close) { WHITE } else { DIM };
            g.line(mx - p(5), my - p(5), mx + p(5), my + p(5), rgb);
            g.line(mx + p(5), my - p(5), mx - p(5), my + p(5), rgb);
        }

        let draw_button = |btn: Btn, page: Page, rgb_hover: bool, label: &str, primary: bool| {
            let [x, y, bw, bh] = area(dpi, page, btn);
            if x == 0.0 && bw == 0.0 {
                return;
            }
            let over = hover == Some(btn) && rgb_hover;
            if primary {
                g.round(x, y, bw, bh, p(11), if over { WHITE } else { 0xECECEF }, true);
                let (_, th) = g.text(label, 14.0, true, 0, 0.0, 0.0, 1000.0, "left");
                g.text(label, 14.0, true, ON_PRIMARY, x, y + (bh - th) / 2.0 - 1.0, bw, "center");
            } else {
                g.round(x, y, bw, bh, p(11), if over { HOVER } else { 0x222226 }, true);
                g.round(x, y, bw, bh, p(11), if over { 0x555560 } else { LINE }, false);
                let (_, th) = g.text(label, 14.0, true, 0, 0.0, 0.0, 1000.0, "left");
                g.text(label, 14.0, true, if over { WHITE } else { TEXT }, x, y + (bh - th) / 2.0 - 1.0, bw, "center");
            }
        };

        let steps = |labels: [&str; 3], active: usize| {
            let mut x = p(32);
            let y = p(HEIGHT - 44);
            let mut brush = std::ptr::null_mut();
            for (i, label) in labels.iter().enumerate() {
                let on = i == active;
                let rgb = if on { WHITE } else { DIM };
                GdipCreateSolidFill(color(rgb), &mut brush);
                let r = p(3);
                GdipFillEllipse(graphics, brush as _, x, y + p(5) - r, r * 2.0, r * 2.0);
                GdipDeleteBrush(brush as _);
                let (tw, _) = g.text(label, 12.5, on, rgb, x + p(14), y, p(160), "left");
                x += p(14) + tw + p(22);
            }
        };

        match page {
            Page::Welcome => {
                g.text("Install Aurora Vision", 25.0, true, TEXT, p(32), p(84), p(WIDTH - 64), "left");
                g.text("The light instant replay and gameplay recorder for Windows.", 14.0, false, DIM, p(32), p(122), p(WIDTH - 64), "left");

                // Install folder in a glass card.
                g.round(p(32), p(158), p(WIDTH - 64), p(64), p(14), CARD, true);
                g.round(p(32), p(158), p(WIDTH - 64), p(64), p(14), LINE, false);
                g.text("Install folder", 11.5, true, DIM, p(48), p(167), p(320), "left");
                let shown = if target.chars().count() > 50 {
                    format!("...{}", target.chars().rev().take(47).collect::<String>().chars().rev().collect::<String>())
                } else {
                    target.clone()
                };
                g.text(&shown, 13.5, false, TEXT, p(48), p(186), p(WIDTH - 32 - 106 - 48 - 16), "left");
                let change = area(dpi, page, Btn::Change);
                let over_change = hover == Some(Btn::Change);
                g.round(change[0], change[1], change[2], change[3], p(9), if over_change { HOVER } else { 0x26262B }, true);
                g.round(change[0], change[1], change[2], change[3], p(9), if over_change { 0x555560 } else { LINE }, false);
                let (_, ch) = g.text("Change...", 13.0, true, 0, 0.0, 0.0, 1000.0, "left");
                g.text("Change...", 13.0, true, if over_change { WHITE } else { TEXT }, change[0], change[1] + (change[3] - ch) / 2.0 - 1.0, change[2], "center");

                // Shortcut toggles in a second glass card.
                g.round(p(32), p(232), p(WIDTH - 64), p(96), p(14), CARD, true);
                g.round(p(32), p(232), p(WIDTH - 64), p(96), p(14), LINE, false);
                for (btn, row, label, on) in [(Btn::Desktop, 238, "Desktop shortcut", desktop), (Btn::StartMenu, 282, "Start Menu shortcut", start_menu)] {
                    let over = hover == Some(btn);
                    if over {
                        g.round(p(40), p(row), p(WIDTH - 80), p(42), p(10), HOVER, true);
                    }
                    g.switch(p(48), p(row) + p(21), on);
                    g.text(label, 14.5, false, if over { WHITE } else { TEXT }, p(104), p(row) + p(9), p(400), "left");
                }
                if !error.is_empty() {
                    g.text(&error, 13.0, false, TEXT, p(32), p(340), p(WIDTH - 64), "left");
                }
                steps(["Install", "Copying", "Done"], 0);
                draw_button(Btn::Cancel, page, true, "Cancel", false);
                draw_button(Btn::Install, page, true, "Install", true);
            }
            Page::Installing | Page::Removing => {
                let installing = page == Page::Installing;
                let labels = if installing {
                    ["Creating folders", "Copying Aurora Vision", "Adding shortcuts", "Registering Aurora Vision", "Finishing"]
                } else {
                    ["Closing Aurora Vision", "Removing shortcuts and registry entries", "Deleting app files", "Removing settings", "Finishing"]
                };
                g.text(if installing { "Installing Aurora Vision" } else { "Removing Aurora Vision" }, 25.0, true, TEXT, p(32), p(92), p(WIDTH - 64), "left");
                let at = ((progress * 4.0).floor() as usize).min(4);
                g.text(labels[at], 14.0, false, DIM, p(32), p(130), p(WIDTH - 64), "left");

                g.round(p(32), p(176), p(WIDTH - 64), p(124), p(14), CARD, true);
                g.round(p(32), p(176), p(WIDTH - 64), p(124), p(14), LINE, false);
                g.text("Progress", 11.5, true, DIM, p(48), p(188), p(300), "left");
                g.text(&format!("{}%", (progress * 100.0).round() as u32), 28.0, true, WHITE, p(48), p(206), p(300), "left");
                let (l, t, r) = (p(48), p(266), p(WIDTH - 48));
                g.round(l, t, r - l, p(8), p(4), TRACK, true);
                if progress > 0.0 {
                    let fill = ((r - l) * progress).max(p(8)).min(r - l);
                    g.round(l, t, fill, p(8), p(4), 0xE8E8EA, true);
                }
                steps(if installing { ["Install", "Copying", "Done"] } else { ["Remove", "Removing", "Done"] }, 1);
            }
            Page::Done => {
                g.text("Aurora Vision is installed", 25.0, true, TEXT, p(32), p(92), p(WIDTH - 64), "left");
                if error.is_empty() {
                    g.text("Settings open on first start. Clips are saved in Videos\\AuroraVision.", 14.0, false, DIM, p(32), p(130), p(WIDTH - 64), "left");
                    g.round(p(32), p(174), p(WIDTH - 64), p(96), p(14), CARD, true);
                    g.round(p(32), p(174), p(WIDTH - 64), p(96), p(14), LINE, false);
                    g.text("Version", 11.5, true, DIM, p(48), p(188), p(300), "left");
                    g.text(VERSION.trim(), 14.0, false, TEXT, p(48), p(206), p(WIDTH - 64), "left");
                    g.text("Installed in", 11.5, true, DIM, p(48), p(232), p(300), "left");
                    let shown = if target.chars().count() > 50 {
                        format!("...{}", target.chars().rev().take(47).collect::<String>().chars().rev().collect::<String>())
                    } else {
                        target.clone()
                    };
                    g.text(&shown, 13.0, false, DIM, p(48), p(248), p(WIDTH - 64), "left");
                } else {
                    g.text(&error, 14.0, false, WHITE, p(32), p(132), p(WIDTH - 64), "left");
                }
                steps(["Install", "Copying", "Done"], 2);
                draw_button(Btn::Finish, page, true, "Finish", true);
            }
            Page::RemoveWelcome => {
                g.text("Remove Aurora Vision", 25.0, true, TEXT, p(32), p(92), p(WIDTH - 64), "left");
                g.text("This removes the app, its shortcuts and its settings.", 14.0, false, DIM, p(32), p(132), p(WIDTH - 64), "left");
                g.text("Your clips in Videos\\AuroraVision stay.", 14.0, false, DIM, p(32), p(156), p(WIDTH - 64), "left");
                steps(["Remove", "Removing", "Done"], 0);
                draw_button(Btn::Cancel, page, true, "Cancel", false);
                draw_button(Btn::Remove, page, true, "Remove", true);
            }
            Page::Removed => {
                g.text("Aurora Vision was removed", 25.0, true, TEXT, p(32), p(92), p(WIDTH - 64), "left");
                g.text("Thank you for using Aurora Vision.", 14.0, false, DIM, p(32), p(132), p(WIDTH - 64), "left");
                if !error.is_empty() {
                    g.text(&error, 14.0, false, WHITE, p(32), p(162), p(WIDTH - 64), "left");
                }
                steps(["Remove", "Removing", "Done"], 2);
                draw_button(Btn::Close, page, true, "Close", true);
            }
        }

        GdipDeleteGraphics(graphics);
        GdipDisposeImage(image as _);
        if let Ok(icon) = load_icon(1, p(30).round() as i32) {
            let _ = DrawIconEx(dc, p(26).round() as i32, p(22).round() as i32, icon, p(30).round() as i32, p(30).round() as i32, 0, None, DI_NORMAL);
            let _ = DestroyIcon(icon);
        }
        let _ = GdiFlush();
        if GLASS.with(|g| g.get()) {
            let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (w * h) as usize);
            soften(pixels, w as usize, h as usize, fade, (16.0 * dpi as f32 / 96.0).round() as i32);
        }
        let screen = GetDC(Some(window));
        let _ = BitBlt(screen, 0, 0, w, h, Some(dc), 0, 0, SRCCOPY);
        ReleaseDC(Some(window), screen);
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

fn load_icon(id: usize, size: i32) -> Result<HICON> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadImageW(Some(instance), PCWSTR(id as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)?;
        Ok(HICON(icon.0))
    }
}

unsafe fn start_work(window: HWND) {
    unsafe {
        APP.with(|a| {
            let mut a = a.borrow_mut();
            a.progress = 0.0;
            a.step = 0;
            a.error.clear();
            a.fade = 0.0;
        });
        let _ = SetTimer(Some(window), 1, 16, None);
    }
}

/// Runs one step of installing or removing and moves the progress bar to it.
fn advance(app: &mut App) -> bool {
    if app.step >= 4 {
        return false;
    }
    let result = if app.uninstall { uninstall_step(app, app.step) } else { install_step(app, app.step) };
    if let Err(e) = result {
        app.error = e;
        app.page = if app.uninstall { Page::Removed } else { Page::Done };
        return false;
    }
    app.step += 1;
    app.step >= 4
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let dpi = GetDpiForWindow(window).max(96) as i32;
        match message {
            WM_NCHITTEST => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut rect = RECT::default();
                let _ = GetWindowRect(window, &mut rect);
                let page = APP.with(|a| a.borrow().page);
                let hit_btn = hit(dpi, page, (x - rect.left) as f32, (y - rect.top) as f32).is_some();
                return LRESULT(if hit_btn { HTCLIENT } else { HTCAPTION } as isize);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let _ = BeginPaint(window, &mut paint);
                paint_present(window, dpi);
                let _ = EndPaint(window, &paint);
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 as f32;
                let hover = APP.with(|a| {
                    let mut a = a.borrow_mut();
                    let h = hit(dpi, a.page, x, y);
                    let changed = h != a.hover;
                    a.hover = h;
                    changed
                });
                if hover {
                    let _ = InvalidateRect(Some(window), None, false);
                }
                let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut leave);
            }
            WM_MOUSELEAVE => {
                APP.with(|a| a.borrow_mut().hover = None);
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 as f32;
                let (btn, page) = APP.with(|a| {
                    let a = a.borrow();
                    (hit(dpi, a.page, x, y), a.page)
                });
                match (btn, page) {
                    (Some(Btn::Change), Page::Welcome) => {
                        if let Ok(folder) = pick_folder(window) {
                            APP.with(|a| a.borrow_mut().target = folder);
                            let _ = InvalidateRect(Some(window), None, false);
                        }
                    }
                    (Some(Btn::Desktop), Page::Welcome) => {
                        APP.with(|a| {
                            let mut a = a.borrow_mut();
                            a.desktop = !a.desktop;
                        });
                        let _ = InvalidateRect(Some(window), None, false);
                    }
                    (Some(Btn::StartMenu), Page::Welcome) => {
                        APP.with(|a| {
                            let mut a = a.borrow_mut();
                            a.start_menu = !a.start_menu;
                        });
                        let _ = InvalidateRect(Some(window), None, false);
                    }
                    (Some(Btn::Install), Page::Welcome) => {
                        APP.with(|a| {
                            let mut a = a.borrow_mut();
                            a.page = Page::Installing;
                            a.step = 0;
                            a.progress = 0.0;
                            a.error.clear();
                        });
                        start_work(window);
                        let _ = InvalidateRect(Some(window), None, false);
                    }
                    (Some(Btn::Remove), Page::RemoveWelcome) => {
                        APP.with(|a| {
                            let mut a = a.borrow_mut();
                            a.page = Page::Removing;
                            a.uninstall = true;
                            a.step = 0;
                            a.progress = 0.0;
                            a.error.clear();
                        });
                        start_work(window);
                        let _ = InvalidateRect(Some(window), None, false);
                    }
                    (Some(Btn::Finish), Page::Done) => {
                        let (target, ok) = APP.with(|a| {
                            let a = a.borrow();
                            (a.target.clone(), a.error.is_empty())
                        });
                        if ok {
                            let _ = Command::new(target.join("AuroraVision.exe")).spawn();
                        }
                        let _ = DestroyWindow(window);
                    }
                    (Some(Btn::Close), _) | (Some(Btn::Cancel), _) => {
                        let _ = DestroyWindow(window);
                    }
                    _ => {}
                }
            }
            WM_TIMER if wparam.0 == 1 => {
                let stop = APP.with(|a| {
                    let mut a = a.borrow_mut();
                    a.fade = (a.fade + 0.14).min(1.0);
                    let busy = matches!(a.page, Page::Installing | Page::Removing);
                    if busy {
                        a.progress = (a.progress + 0.022).min(1.0);
                        let threshold = (a.step as f32 + 0.35) / 4.0;
                        if a.progress >= threshold && a.step < 4 {
                            let finished = advance(&mut a);
                            if finished {
                                a.progress = 1.0;
                                a.page = if a.uninstall { Page::Removed } else { Page::Done };
                                a.fade = 0.25;
                            }
                        }
                    }
                    !matches!(a.page, Page::Installing | Page::Removing) && a.fade >= 1.0
                });
                let _ = InvalidateRect(Some(window), None, false);
                if stop {
                    let _ = KillTimer(Some(window), 1);
                }
            }
            WM_CLOSE => {
                let _ = DestroyWindow(window);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

unsafe fn paint_present(window: HWND, dpi: i32) {
    unsafe {
        paint(window, dpi);
    }
}

unsafe fn pick_folder(owner: HWND) -> Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.Show(Some(owner))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as _));
        Ok(PathBuf::from(text))
    }
}

fn run_gui() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let gdi_input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        let mut gdi_token = 0;
        let _ = GdiplusStartup(&mut gdi_token, &gdi_input, std::ptr::null_mut());
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("AuroraVisionSetup"),
            ..Default::default()
        });
        let mut desk = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut desk as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default());
        let dpi = GetDpiForSystem() as i32;
        let dpi = dpi.max(96).min(((desk.bottom - desk.top) * 96 / HEIGHT).max(96)).min(((desk.right - desk.left) * 96 / WIDTH).max(96));
        let (w, h) = ((WIDTH * dpi / 96), (HEIGHT * dpi / 96));
        let window = CreateWindowExW(WS_EX_APPWINDOW, w!("AuroraVisionSetup"), w!("Aurora Vision Setup"), WS_POPUP | WS_SYSMENU, (desk.left + desk.right - w) / 2, (desk.top + desk.bottom - h) / 2, w, h, None, None, Some(instance), None)?;
        GLASS.with(|g| g.set(enable_glass(window)));
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
        let _ = SetTimer(Some(window), 1, 16, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        Ok(())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let silent = has("--silent") || has("/S");
    let uninstall = has("--uninstall");
    let target = value("--dir").map(PathBuf::from).unwrap_or_else(default_folder);
    if silent {
        let result = if uninstall { uninstall_now(&target) } else { install_now(&target, !has("--no-desktop"), !has("--no-startmenu")) };
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    APP.with(|a| {
        let mut a = a.borrow_mut();
        a.target = target;
        a.uninstall = uninstall;
        if uninstall {
            a.page = Page::RemoveWelcome;
        }
    });
    if let Err(e) = run_gui() {
        eprintln!("{}", e.message());
        std::process::exit(1);
    }
}
