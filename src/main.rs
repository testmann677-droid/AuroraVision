#![windows_subsystem = "windows"]

mod audio;
mod buffer;
mod config;
mod drive;
mod duplicate;
mod encoder;
mod game;
mod glass;
mod keys;
mod menu;
mod mp4;
mod nvidia;
mod pack;
mod pointer;
mod others;
mod popup;
mod report;
mod scale;
mod screens;
mod settings;
mod shot;
mod small;
mod sound;
mod status;
mod toast;
mod trim;
mod update;
mod video;

use buffer::{Buffer, Shared};
use config::Config;
use game::Game;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread::JoinHandle;
use toast::Look;
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFShutdown, MFStartup};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

const WM_TRAY: u32 = WM_APP + 1;
const WM_NOTICE: u32 = WM_APP + 2;
/// With 1 when new settings were saved, and 0 when the window closed.
const WM_SETTINGS_DONE: u32 = WM_APP + 3;
const WM_SETTINGS_ACTIVE: u32 = WM_APP + 4;
const WM_UPDATED: u32 = WM_APP + 5;

// Shared by the hotkeys and the tray menu.
const SAVE: usize = 1;
const RECORD: usize = 2;
const FOLDER: usize = 3;
const SETTINGS: usize = 4;
const QUIT: usize = 5;
const ON_OFF: usize = 6;
const SMALL: usize = 7;
const UPDATE: usize = 8;
const MIC: usize = 9;
const SHOT: usize = 10;
/// The timer that gives back start-up memory.
const TRIM: usize = 2;
/// The timer that looks for a new version: right after the start, then every hour, in case it was not possible before.
const NEWS: usize = 3;
const NEWS_FIRST: u32 = 2_000;
const NEWS_AGAIN: u32 = 3_600_000;
/// The timer that looks for a game more often, for a while after another window came to the front.
const SOON: usize = 4;
const SOON_EVERY: u32 = 250;
/// Opened by the user or by Windows, and not looked for a new version yet.
static FRESH: AtomicBool = AtomicBool::new(false);

// In icon/app.res.
const ICON_ON: usize = 3;
const ICON_OFF: usize = 4;

/// Current time in 100 ns units, on the same clock the sound device uses.
pub fn now() -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    unsafe {
        let frequency = *FREQUENCY.get_or_init(|| {
            let mut f = 0;
            let _ = QueryPerformanceFrequency(&mut f);
            f
        });
        let mut ticks = 0;
        let _ = QueryPerformanceCounter(&mut ticks);
        (ticks as i128 * buffer::SECOND as i128 / frequency as i128) as i64
    }
}

/// Where this app is now. It can be moved to another folder while it runs, and Rust only knows where it was started.
pub fn own_path() -> std::io::Result<PathBuf> {
    let started = std::env::current_exe()?;
    // Also after an update: the new app is there then, and this one has another name.
    if started.exists() {
        return Ok(started);
    }
    let (mut name, mut length) = ([0; 1024], 1024);
    unsafe { QueryFullProcessImageNameW(GetCurrentProcess(), PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length)? };
    Ok(String::from_utf16_lossy(&name[..length as usize]).into())
}

fn app_folder() -> PathBuf {
    own_path().ok().and_then(|p| p.parent().map(Into::into)).unwrap_or_default()
}

/// Where settings, the log and the update marker go. A copy next to the exe keeps them next to it.
/// The installed app writes to %LOCALAPPDATA%\\AuroraVision, because Program Files is read-only.
pub fn data_folder() -> PathBuf {
    let app = app_folder();
    if app.join("installed.txt").exists()
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        let folder = PathBuf::from(local).join("AuroraVision");
        let _ = std::fs::create_dir_all(&folder);
        return folder;
    }
    app
}

/// Appends to log.txt next to the app, with the time.
pub fn log(text: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(report::log_file()) {
        let t = unsafe { GetLocalTime() };
        let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02}  {text}\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        // In one go, or lines written at the same moment get mixed.
        let _ = f.write_all(line.as_bytes());
    }
}

/// Keeps the newest lines of a log that got long: enough for about 6 hours of playing.
fn trim_log(file: &Path) {
    const MOST: usize = 128 * 1024;
    let Ok(text) = std::fs::read(file) else { return };
    if text.len() > MOST {
        let rest = &text[text.len() - MOST / 2..];
        let line = rest.iter().position(|b| *b == b'\n').map_or(0, |n| n + 1);
        let _ = std::fs::write(file, &rest[line..]);
    }
}

/// A message for the user, sent from a worker thread to the window.
struct Notice {
    title: &'static str,
    /// The saved files when `ok`, one per line.
    text: String,
    ok: bool,
    recording_ended: bool,
}

#[derive(Clone, Copy)]
struct Window(HWND);
// Only used with PostMessageW, which any thread may call.
unsafe impl Send for Window {}

impl Window {
    fn notify(self, notice: Notice) {
        log(&format!("{}: {}", notice.title, notice.text));
        let raw = Box::into_raw(Box::new(notice));
        unsafe {
            if PostMessageW(Some(self.0), WM_NOTICE, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        }
    }
}

struct App {
    window: Window,
    /// Off only shows the tray icon: nothing is captured, and only the hotkeys for on/off and Discord are taken.
    on: bool,
    config: Config,
    shared: Shared,
    recording: bool,
    /// Files still being written. Quitting waits for them.
    writers: Vec<JoinHandle<()>>,
    /// Recording, on, off.
    icons: [HICON; 3],
    /// The game that was seen while on. When it closes, Aurora Vision turns off.
    game: Option<Game>,
    /// The process of a game the user turned Aurora Vision off in, so it stays off.
    skip: u32,
    /// Only when the user wants it, and only while on.
    status: Option<status::Status>,
    /// Why the screen could not be captured, for when that is also why a replay is missing.
    problem: String,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// The hidden window of the app. Another one takes its place when new settings were saved.
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    /// How many times the timer `SOON` still looks.
    static LOOKS: Cell<u32> = const { Cell::new(0) };
    /// Set when new settings were saved, to start again with them.
    static RESTART: Cell<bool> = const { Cell::new(false) };
    /// Set to start the app again, turned the other way.
    static SWITCH: Cell<bool> = const { Cell::new(false) };
    /// Set to start the app again as the version that took its place.
    static UPDATED: Cell<bool> = const { Cell::new(false) };
    /// Whether the hotkeys also work with more keys held.
    static PLAYING: Cell<bool> = const { Cell::new(false) };
    /// The next `App::skip`.
    static SKIP: Cell<u32> = const { Cell::new(0) };
}

impl App {
    fn write_in_background(&mut self, work: impl FnOnce(Window) + Send + 'static) {
        self.writers.retain(|w| !w.is_finished());
        let window = self.window;
        self.writers.push(std::thread::spawn(move || {
            start_com();
            work(window);
        }));
    }

    /// The game being played, also while the user is briefly in another window.
    fn playing(&self) -> Option<Game> {
        game::recorded().or(self.game.filter(Game::is_running))
    }

    /// The folder and the start of the name for a new file: sorted by game when there is one.
    fn place(&self, kind: &str) -> (PathBuf, String) {
        let folder = &self.config.output;
        match self.playing().and_then(|g| g.name()) {
            Some(name) if kind == "Replay" => (folder.join(&name), name),
            Some(name) => (folder.join(&name), format!("{name} {}", kind.to_lowercase())),
            None if self.config.desktop_folder => (folder.join("Desktop"), kind.into()),
            None => (folder.clone(), kind.into()),
        }
    }

    /// Answers the key at once. The clip is safe from here on, but writing it can take seconds.
    fn saving(&self, text: &'static str) {
        let volume = self.config.own_volume;
        std::thread::spawn(move || sound::play(sound::SAVED, volume));
        toast::show(text, Look::On, None);
    }

    fn nothing_yet(&self, title: &'static str) {
        let text = if self.problem.is_empty() { "Nothing captured yet".into() } else { self.problem.clone() };
        self.window.notify(Notice { title, text, ok: false, recording_ended: false });
    }

    fn take_screenshot(&mut self) {
        if !self.shared.lock().unwrap().has_video() {
            return self.nothing_yet("Screenshot not saved");
        }
        let volume = self.config.own_volume;
        std::thread::spawn(move || sound::play(sound::SAVED, volume));
        // There is no notification before it is saved, or it would be in the picture.
        let (folder, kind) = self.place("Screenshot");
        let shape = self.config.video_size.filter(|_| self.config.stretch);
        let window = self.window;
        *video::SHOT.lock().unwrap() = Some(Box::new(move |shot| {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
            }
            let save = || -> Result<PathBuf> {
                let path = mp4::new_path(&folder, &kind, "png")?;
                shot?.save(&path, shape)?;
                Ok(path)
            };
            window.notify(match save() {
                Ok(p) => Notice { title: "Screenshot saved", text: p.display().to_string(), ok: true, recording_ended: false },
                Err(e) => Notice { title: "Screenshot not saved", text: e.message().to_string(), ok: false, recording_ended: false },
            });
        }));
    }

    fn save_replay(&mut self) {
        let Some(snapshot) = self.shared.lock().unwrap().snapshot() else {
            return self.nothing_yet("Replay not saved");
        };
        self.saving("Saving replay");
        let (folder, kind) = self.place("Replay");
        self.write_in_background(move |window| {
            // The drive serves the game first then, and not only the CPU.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            let saved = mp4::save_replay(&folder, &kind, snapshot);
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
            window.notify(match saved {
                Ok(p) => Notice { title: "Replay saved", text: p.display().to_string(), ok: true, recording_ended: false },
                Err(text) => Notice { title: "Replay not saved", text, ok: false, recording_ended: false },
            });
        });
    }

    fn toggle_recording(&mut self) {
        if self.recording {
            self.recording = false;
            self.shared.lock().unwrap().stop_recording();
            self.saving("Saving recording");
        } else {
            self.recording = true;
            let volume = self.config.own_volume;
            std::thread::spawn(move || sound::play(sound::ON, volume));
            toast::show("Recording started", Look::On, None);
            let (sender, events) = mpsc::channel();
            self.shared.lock().unwrap().start_recording(sender);
            let (folder, kind) = self.place("Recording");
            self.write_in_background(move |window| {
                window.notify(match mp4::record(&folder, &kind, events) {
                    Ok(files) => {
                        let names: Vec<_> = files.iter().map(|p| p.display().to_string()).collect();
                        Notice {
                            title: "Recording saved",
                            text: names.join("\n"),
                            ok: !files.is_empty(),
                            recording_ended: false,
                        }
                    }
                    Err(text) => Notice { title: "Recording stopped", text, ok: false, recording_ended: true },
                });
            });
        }
        self.tray(NIM_MODIFY, None);
    }

    /// Leaves the microphone out, or adds it again. The replay goes on.
    fn toggle_mic(&mut self) {
        let muted = !self.config.mic_muted;
        self.config.mic_muted = muted;
        audio::MUTED.store(muted, Ordering::Relaxed);
        let volume = self.config.own_volume;
        std::thread::spawn(move || sound::play(if muted { sound::OFF } else { sound::ON }, volume));
        if muted { toast::show("Microphone is off", Look::Off, None) } else { toast::show("Microphone is on", Look::On, None) };
        self.tray(NIM_MODIFY, None);
        // Kept, or a voice could be in clips again after a restart without the user knowing.
        let file = config::file(&data_folder());
        let saved = config::load(&file, false).and_then(|c| config::save(&file, &Config { mic_muted: muted, ..c }));
        if let Err(e) = saved {
            log(&format!("Microphone key: {e}"));
        }
    }

    fn finish_files(&mut self) {
        self.recording = false;
        self.shared.lock().unwrap().stop_recording();
        for w in self.writers.drain(..) {
            let _ = w.join();
        }
    }

    fn tray(&self, action: NOTIFY_ICON_MESSAGE, notice: Option<&Notice>) {
        fn copy(text: &str, to: &mut [u16]) {
            let room = to.len() - 1;
            for (slot, c) in to[..room].iter_mut().zip(text.encode_utf16()) {
                *slot = c;
            }
        }
        let muted = self.config.mic && self.config.mic_muted;
        let (icon, tip) = match (self.on, self.recording) {
            (false, _) => (2, "Aurora Vision: off"),
            (true, true) if muted => (0, "Aurora Vision: recording, microphone off"),
            (true, true) => (0, "Aurora Vision: recording"),
            (true, false) if muted => (1, "Aurora Vision: on, microphone off"),
            (true, false) => (1, "Aurora Vision: on"),
        };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window.0,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icons[icon],
            ..Default::default()
        };
        copy(tip, &mut data.szTip);
        if let Some(n) = notice {
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_NOSOUND | if n.ok { NIIF_INFO } else { NIIF_ERROR };
            copy(n.title, &mut data.szInfoTitle);
            copy(&n.text, &mut data.szInfo);
        }
        let _ = unsafe { Shell_NotifyIconW(action, &data) };
    }

    fn show(&mut self, n: Notice) {
        if n.recording_ended {
            self.recording = false;
            self.shared.lock().unwrap().stop_recording();
        }
        // Some games hide everything on top of them, so there is a sound too. `saving` played the one for a clip.
        if !n.ok {
            let volume = self.config.own_volume;
            std::thread::spawn(move || sound::play(sound::PROBLEM, volume));
        }
        if n.title == "Screen capture problem" {
            self.problem = n.text.clone();
        }
        // A short reason is shown right away. Windows' own notification has the long ones.
        let text = if !n.ok && n.text.chars().count() <= 70 { format!("{}|{}", n.title, n.text) } else { n.title.into() };
        let clip = n.ok.then(|| n.text.lines().next().unwrap_or_default().into());
        toast::show(text, if n.ok { Look::On } else { Look::Problem }, clip);
        // Windows keeps its own notification, so a problem can be read after the game.
        self.tray(NIM_MODIFY, (!n.ok).then_some(&n));
    }
}

/// An icon from `icon/app.res`.
pub fn load_icon(id: usize, size: i32) -> Result<HICON> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadImageW(Some(instance), PCWSTR(id as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)?;
        Ok(HICON(icon.0))
    }
}

fn start_com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

fn open(target: &std::path::Path) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL) };
}

fn menu_command(window: HWND) -> usize {
    let (on, recording, save_key, record_key, on_off_key, discord_key) = APP.with_borrow(|a| {
        let a = a.as_ref().unwrap();
        let c = &a.config;
        (a.on, a.recording, c.save_key.text.clone(), c.record_key.text.clone(), c.on_off_key.text.clone(), c.discord_key.text.clone())
    });
    let mic = APP.with_borrow(|a| a.as_ref().map(|a| a.config.clone()).filter(|c| c.mic));
    let entry = |id: usize, text: &str, key: &str| (id, text.to_string(), key.to_string());
    let line = || entry(0, "", "");
    let mut entries = vec![entry(ON_OFF, if on { "Turn off" } else { "Turn on" }, &on_off_key), line()];
    if on {
        entries.extend([entry(SAVE, "Save replay", &save_key), entry(RECORD, if recording { "Stop recording" } else { "Start recording" }, &record_key)]);
        if let Some(c) = mic {
            entries.push(entry(MIC, if c.mic_muted { "Turn microphone on" } else { "Turn microphone off" }, &c.mic_key.text));
        }
        entries.push(line());
    }
    entries.extend([
        entry(SMALL, "Copy last clip for Discord", &discord_key),
        entry(FOLDER, "Open recordings folder", ""),
        entry(SETTINGS, "Settings", ""),
        entry(QUIT, "Quit", ""),
    ]);
    menu::show(&entries, None).unwrap_or_else(|| windows_menu(window, &entries))
}

/// For when the own one can't be drawn.
pub fn windows_menu(window: HWND, entries: &[menu::Entry]) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for (id, text, key) in entries {
            let kind = if *id == 0 { MF_SEPARATOR } else { MF_STRING };
            let _ = AppendMenuW(menu, kind, *id, &HSTRING::from(if key.is_empty() { text.clone() } else { format!("{text}\t{key}") }));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu does not close when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, window, None);
        let _ = DestroyMenu(menu);
        id.0 as usize
    }
}

/// Installed memory in MB.
pub fn total_memory() -> u64 {
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
    memory.ullTotalPhys >> 20
}

/// Encoding 1080p at 60 FPS takes a chip next to no CPU, even in a cheap laptop, but without one it takes a lot.
fn has_no_chip() -> bool {
    encoder::available(true, false).is_ok_and(|e| e.is_empty())
}

/// The number of a hotkey with more keys held: the command in the lowest bits, then what is held.
const HELD: usize = 16;

fn unregister_hotkeys(window: HWND) {
    for id in [SAVE, RECORD, ON_OFF, SMALL, MIC, SHOT] {
        let _ = unsafe { UnregisterHotKey(Some(window), id as i32) };
    }
    hold_hotkeys(window, false, &[]);
}

/// Ctrl, Shift or both, when the hotkey doesn't have them itself.
fn more_held(modifiers: u32) -> impl Iterator<Item = u32> {
    [2, 4, 6].into_iter().filter(move |m| m & modifiers == 0)
}

/// Windows ignores a hotkey while another key like Shift is held, which in a game is often: to run or to crouch. So in a
/// game the hotkeys are also taken with those. Not outside of games, where other apps use them.
fn hold_hotkeys(window: HWND, playing: bool, keys: &[(usize, &config::Hotkey)]) {
    if PLAYING.replace(playing) == playing {
        return;
    }
    keys::listen(window, if playing { keys } else { &[] });
    if !playing {
        for id in [SAVE, RECORD, ON_OFF, SMALL, MIC, SHOT] {
            for held in more_held(0) {
                let _ = unsafe { UnregisterHotKey(Some(window), (id + HELD * held as usize) as i32) };
            }
        }
    }
    for (id, key) in keys {
        for held in more_held(key.modifiers) {
            let modifiers = HOT_KEY_MODIFIERS(key.modifiers | held) | MOD_NOREPEAT;
            // Fails when that is another hotkey already, which then keeps it.
            let _ = unsafe { RegisterHotKey(Some(window), (id + HELD * held as usize) as i32, modifiers, key.vk) };
        }
    }
}

/// The hotkeys that work now.
fn hotkeys(on: bool, config: &Config) -> Vec<(usize, &config::Hotkey)> {
    let mut keys = vec![
        (ON_OFF, &config.on_off_key),
        (SMALL, &config.discord_key),
        (SAVE, &config.save_key),
        (RECORD, &config.record_key),
        (SHOT, &config.shot_key),
        (MIC, &config.mic_key),
    ];
    keys.truncate(if !on { 2 } else if config.mic { 6 } else { 5 });
    keys
}

fn register_hotkeys(window: Window, on: bool, config: &Config) {
    unregister_hotkeys(window.0);
    for (id, key) in hotkeys(on, config) {
        let modifiers = HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT;
        if unsafe { RegisterHotKey(Some(window.0), id as i32, modifiers, key.vk) }.is_err() {
            window.notify(Notice {
                title: "Hotkey not available",
                text: format!("{} is used by another app. Pick another in Settings.", key.text),
                ok: false,
                recording_ended: false,
            });
        }
    }
}

fn open_settings() {
    let config = APP.with_borrow(|a| {
        let a = a.as_ref().unwrap();
        a.config.clone()
    });
    // The settings stay open after saving, when a new window has taken the place of the one that opened them.
    let active = |active: bool| {
        let _ = unsafe { PostMessageW(Some(WINDOW.get()), WM_SETTINGS_ACTIVE, WPARAM(active as usize), LPARAM(0)) };
    };
    let done = |saved: bool| {
        let _ = unsafe { PostMessageW(Some(WINDOW.get()), WM_SETTINGS_DONE, WPARAM(saved as usize), LPARAM(0)) };
    };
    if let Err(e) = settings::open(&config::file(&data_folder()), &config, active, done) {
        log(&format!("Settings window: {}", e.message()));
        done(false);
    }
}

/// Starts another process of this app.
fn start_again(arguments: &[&str]) -> std::result::Result<(), String> {
    let app = own_path().map_err(|e| e.to_string())?;
    std::process::Command::new(app).args(arguments).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Tells about a new version at every start, and once a day while it keeps running. Never during a game.
fn look_for_news() {
    let playing = game::current().is_some() || APP.with_borrow(|a| a.as_ref().is_some_and(|a| a.playing().is_some()));
    let fresh = FRESH.load(Ordering::Relaxed);
    if playing || !(fresh || update::is_due()) {
        return;
    }
    std::thread::spawn(move || {
        // The internet may still be connecting when Windows has just started.
        let tries = if fresh { 8 } else { 1 };
        let Some(found) = (0..tries).find_map(|n| {
            std::thread::sleep(std::time::Duration::from_secs(if n == 0 { 0 } else { 15 }));
            update::look().ok()
        }) else {
            return;
        };
        // One may have started meanwhile. Then it is told later.
        if found.is_some() && game::current().is_some() {
            return;
        }
        FRESH.store(false, Ordering::Relaxed);
        update::looked();
        if let Some(release) = found {
            popup::show(&release);
        }
    });
}

/// Opens the settings at the new version. For any thread.
pub fn open_update() {
    unsafe {
        if let Ok(window) = FindWindowW(w!("Aurora Vision"), None) {
            let _ = PostMessageW(Some(window), WM_COMMAND, WPARAM(UPDATE), LPARAM(0));
        }
    }
}

/// Ends this version, after a newer one took its place.
pub fn restart_updated() {
    let _ = unsafe { PostMessageW(Some(WINDOW.get()), WM_UPDATED, WPARAM(0), LPARAM(0)) };
}

/// Windows calls this when another window comes to the front, so a game is seen right away.
extern "system" fn in_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // A game often covers the screen only a moment later.
    LOOKS.set(10_000 / SOON_EVERY);
    unsafe {
        SetTimer(Some(WINDOW.get()), SOON, SOON_EVERY, None);
        // Not looked for here, because Windows may call this in the middle of something else.
        let _ = PostMessageW(Some(WINDOW.get()), WM_TIMER, WPARAM(SOON), LPARAM(0));
    }
}

/// Turns on when a game is in front, and off after it closed, if that was chosen. Runs every few seconds.
fn watch(window: HWND) {
    let found = game::recorded();
    let switch = APP.with_borrow_mut(|a| {
        let Some(a) = a else { return false };
        let (playing, recording) = (found.or(a.game.filter(Game::is_running)), a.recording);
        if let Some(s) = &mut a.status {
            s.update(playing, recording);
        }
        hold_hotkeys(window, found.is_some(), if found.is_some() { hotkeys(a.on, &a.config) } else { Vec::new() }.as_slice());
        if !a.config.auto_on_off {
            return false;
        }
        match found {
            Some(g) if a.on => {
                a.game = Some(g);
                false
            }
            Some(g) => g.process != a.skip,
            None => a.game.take_if(|g| !g.is_running()).is_some(),
        }
    });
    if switch {
        command(window, ON_OFF);
    }
}

const OWN_KEY: PCWSTR = w!("Software\\Aurora Vision");

/// Where Aurora Vision ran the last time. A new copy in another folder would start without the settings, and the clips seem gone.
fn last_folder() -> Option<PathBuf> {
    let (mut text, mut bytes) = ([0u16; 1024], 2048);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, OWN_KEY, w!("Folder"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut bytes)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&text[..(bytes as usize / 2).saturating_sub(1)]).into())
}

fn remember_folder() {
    let folder = HSTRING::from(app_folder().as_os_str());
    let bytes = (folder.len() + 1) as u32 * 2;
    let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, OWN_KEY, w!("Folder"), REG_SZ.0, Some(folder.as_ptr() as _), bytes) };
}

/// Written on every start, so it is still right after the app was moved.
fn set_autostart(on: bool, turned_on: bool) {
    let (key, name) = (w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), w!("Aurora Vision"));
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name);
        } else if let Ok(app) = own_path() {
            let command = HSTRING::from(format!("\"{}\" {}", app.display(), if turned_on { "on" } else { "off" }));
            let bytes = (command.len() + 1) as u32 * 2;
            if RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(command.as_ptr() as _), bytes).is_err() {
                log("Could not set Start with Windows");
            }
        }
    }
}

fn command(window: HWND, id: usize) {
    // Opening a file can deliver other messages to this window, so APP must not be borrowed then.
    match id {
        SAVE => APP.with_borrow_mut(|a| a.as_mut().unwrap().save_replay()),
        SHOT => APP.with_borrow_mut(|a| a.as_mut().unwrap().take_screenshot()),
        RECORD => APP.with_borrow_mut(|a| a.as_mut().unwrap().toggle_recording()),
        MIC => APP.with_borrow_mut(|a| a.as_mut().unwrap().toggle_mic()),
        FOLDER => {
            let folder = APP.with_borrow(|a| a.as_ref().unwrap().config.output.clone());
            let _ = std::fs::create_dir_all(&folder);
            open(&folder);
        }
        SETTINGS => open_settings(),
        UPDATE => {
            open_settings();
            settings::show_update();
        }
        SMALL => {
            let _ = start_again(&["small"]).map_err(|e| log(&format!("Discord copy: {e}")));
        }
        ON_OFF => {
            // Turned off during a game: stay off until the next one.
            let playing = APP.with_borrow(|a| a.as_ref().filter(|a| a.on).and_then(App::playing));
            SKIP.set(playing.map_or(0, |g| g.process));
            SWITCH.set(true);
            let _ = unsafe { DestroyWindow(window) };
        }
        QUIT => unsafe {
            let _ = DestroyWindow(window);
        },
        _ => {}
    }
}

extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
    let taskbar_created = *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    match message {
        WM_HOTKEY => {
            if keys::is_new(wparam.0 % HELD, false) {
                command(window, wparam.0 % HELD);
            }
        }
        WM_INPUT => {
            if let Some(id) = keys::heard(lparam) {
                command(window, id);
            }
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        WM_COMMAND => command(window, wparam.0 & 0xFFFF),
        WM_TRAY if lparam.0 as u32 == WM_LBUTTONUP => command(window, SETTINGS),
        WM_TRAY if lparam.0 as u32 == WM_RBUTTONUP => command(window, menu_command(window)),
        // Once: about 20 MB is used only while the graphics driver and encoder start, so Windows can have it back.
        // Later it would push the replay itself out of memory.
        WM_TIMER if wparam.0 == TRIM => unsafe {
            let _ = KillTimer(Some(window), TRIM);
            let _ = K32EmptyWorkingSet(GetCurrentProcess());
        },
        WM_TIMER if wparam.0 == NEWS => {
            unsafe { SetTimer(Some(window), NEWS, NEWS_AGAIN, None) };
            look_for_news();
        }
        WM_TIMER => {
            if wparam.0 == SOON {
                LOOKS.set(LOOKS.get().saturating_sub(1));
                if LOOKS.get() == 0 {
                    let _ = unsafe { KillTimer(Some(window), SOON) };
                }
            }
            watch(window);
        }
        WM_NOTICE => {
            let notice = unsafe { Box::from_raw(lparam.0 as *mut Notice) };
            APP.with_borrow_mut(|a| {
                if let Some(a) = a {
                    a.show(*notice);
                }
            });
        }
        // Windows is shutting down: finish the video file first, or it would be unreadable.
        WM_ENDSESSION if wparam.0 != 0 => {
            APP.with_borrow_mut(|a| {
                if let Some(a) = a {
                    a.finish_files();
                }
            });
        }
        WM_SETTINGS_DONE if wparam.0 != 0 => {
            RESTART.set(true);
            let _ = unsafe { DestroyWindow(window) };
        }
        WM_UPDATED => {
            SKIP.set(APP.with_borrow(|a| a.as_ref().map_or(0, |a| a.skip)));
            UPDATED.set(true);
            let _ = unsafe { DestroyWindow(window) };
        }
        // Off while the user is in the settings, so the current keys can be pressed into its hotkey boxes.
        WM_SETTINGS_ACTIVE if wparam.0 != 0 => unregister_hotkeys(window),
        WM_SETTINGS_ACTIVE | WM_SETTINGS_DONE => {
            let (on, config) = APP.with_borrow(|a| a.as_ref().map(|a| (a.on, a.config.clone())).unwrap());
            register_hotkeys(Window(window), on, &config);
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // Explorer restarted, so the tray icon has to be added again.
        m if m == taskbar_created => APP.with_borrow(|a| {
            if let Some(a) = a {
                a.tray(NIM_ADD, None);
            }
        }),
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// Runs until the user quits, turns it on or off, or saves new settings.
fn run(on: bool, show_settings: bool, skip: u32) -> std::result::Result<(), String> {
    let text = |e: windows::core::Error| e.message().to_string();
    unsafe {
        if on {
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(text)?;
        }
        let file = config::file(&data_folder());
        if let Some(before) = last_folder() {
            config::bring(&before, &file);
        }
        let config = config::load(&file, on && has_no_chip())?;
        game::choose(config::chosen(&config.monitor).map_or("", |c| c.0));
        remember_folder();
        set_autostart(config.autostart, config.autostart_on);
        audio::MUTED.store(config.mic_muted, Ordering::Relaxed);
        // On its own, because a sleeping drive takes seconds to wake up.
        let folder = config.output.clone();
        std::thread::spawn(move || small::clean_up(&folder));

        let instance: HINSTANCE = GetModuleHandleW(None).map_err(text)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: w!("Aurora Vision"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // Never shown. It only receives hotkeys and tray clicks.
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("Aurora Vision"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(text)?;
        let window = Window(hwnd);
        WINDOW.set(hwnd);

        let shared: Shared = Arc::new(Mutex::new(Buffer::new(config.replay_seconds, if config.mic { config.apart } else { config::Apart::No })));
        let tray_size = GetSystemMetrics(SM_CXSMICON);
        let app = App {
            window,
            on,
            config: config.clone(),
            shared: shared.clone(),
            recording: false,
            writers: Vec::new(),
            icons: [
                load_icon(2, tray_size).map_err(text)?,
                load_icon(ICON_ON, tray_size).map_err(text)?,
                load_icon(ICON_OFF, tray_size).map_err(text)?,
            ],
            game: game::recorded().filter(|_| on && config.auto_on_off),
            skip,
            status: (on && config.discord_status && !status::APP.is_empty()).then(status::Status::new),
            problem: String::new(),
        };
        app.tray(NIM_ADD, None);
        APP.set(Some(app));

        // Otherwise it happens when the user leaves the settings.
        if !settings::is_active() {
            register_hotkeys(window, on, &config);
        }
        SetTimer(Some(hwnd), 1, 3000, None);
        // Only while it waits for a game, so it costs nothing while recording.
        let hook = (!on && config.auto_on_off)
            .then(|| SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(in_front), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS));
        SetTimer(Some(hwnd), NEWS, NEWS_FIRST, None);
        if on {
            SetTimer(Some(hwnd), TRIM, 4000, None);
        }
        if show_settings {
            open_settings();
        }

        let stop = Arc::new(AtomicBool::new(false));
        let mut workers = Vec::new();
        if on {
            if config.drive {
                let (shared, stop, folder) = (shared.clone(), stop.clone(), config.output.clone());
                workers.push(std::thread::spawn(move || {
                    drive::run(&shared, &folder, &stop, |e| {
                        window.notify(Notice {
                            title: "Cannot keep the replay on the drive",
                            text: e.into(),
                            ok: false,
                            recording_ended: false,
                        })
                    });
                }));
            }
            workers.push(std::thread::spawn({
                let (shared, stop, config) = (shared.clone(), stop.clone(), config.clone());
                move || {
                    start_com();
                    video::run(&shared, &config, &stop, |e| {
                        window.notify(Notice {
                            title: "Screen capture problem",
                            text: e.into(),
                            ok: false,
                            recording_ended: false,
                        })
                    });
                }
            }));
            workers.push(std::thread::spawn({
                let stop = stop.clone();
                move || {
                    start_com();
                    audio::run(&shared, &config, &stop, |e| {
                        window.notify(Notice {
                            title: "Microphone problem",
                            text: e.into(),
                            ok: false,
                            recording_ended: false,
                        })
                    });
                }
            }));
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        if let Some(hook) = hook {
            let _ = UnhookWinEvent(hook);
        }
        if let Some(mut app) = APP.take() {
            app.tray(NIM_DELETE, None);
            app.finish_files();
        }
        stop.store(true, Ordering::Relaxed);
        for w in workers {
            let _ = w.join();
        }
        if on {
            let _ = MFShutdown();
        }
    }
    Ok(())
}

fn start() -> std::result::Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|a| a == "small") {
        let config = config::load(&config::file(&data_folder()), false)?;
        small::run(&config.output, config.own_volume, config.discord_hevc, arguments.get(1).map(Into::into));
        return Ok(());
    }
    if let [what, clip, width] = &arguments[..]
        && what == "look"
    {
        trim::look(clip.as_ref(), width.parse().unwrap_or(0));
        return Ok(());
    }
    if arguments.first().is_some_and(|a| a == "trim") {
        let config = config::load(&config::file(&data_folder()), false)?;
        trim::run(&arguments[1..], config.own_volume);
        return Ok(());
    }
    let on = arguments.first().is_none_or(|a| a != "off");
    let skip = arguments.get(1).and_then(|a| a.parse().ok()).unwrap_or(0);
    let single = unsafe {
        let single = CreateMutexW(None, false, w!("AuroraVisionSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Opened again: the running one shows its settings.
            if let Ok(running) = FindWindowW(w!("Aurora Vision"), None) {
                let mut process = 0;
                GetWindowThreadProcessId(running, Some(&mut process));
                let _ = AllowSetForegroundWindow(process);
                if PostMessageW(Some(running), WM_COMMAND, WPARAM(SETTINGS), LPARAM(0)).is_ok() {
                    return Ok(());
                }
            }
            return Err("Aurora Vision is already running. Right-click its icon near the clock to turn it on or off.".into());
        }
        screens::be_sharp();
        // The folder picker only works on this kind of thread.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        single
    };
    trim_log(&report::log_file());
    log(&format!("Aurora Vision {} is {}", env!("CARGO_PKG_VERSION"), if on { "on" } else { "off" }));
    // Opened by the user, not turned on or off by the process before this one, which tells it by itself.
    let updated = arguments.get(2).is_some_and(|a| a == "updated");
    let mut opened = arguments.is_empty() || updated;
    // Windows starts it with only "on" or "off". Turning it on or off gives two arguments.
    FRESH.store(arguments.len() < 2, Ordering::Relaxed);
    if updated {
        toast::show("Aurora Vision is updated", if on { Look::On } else { Look::Off }, None);
        std::thread::spawn(update::clean_up);
    } else if opened {
        toast::show("Aurora Vision is on", Look::On, None);
    }
    loop {
        run(on, std::mem::take(&mut opened), skip)?;
        let updated = UPDATED.take();
        if SWITCH.take() || updated {
            // A new process, because the video and graphics code stays in memory until this one ends.
            if let Ok(single) = single {
                let _ = unsafe { CloseHandle(single) };
            }
            if updated {
                let arguments = [if on { "on" } else { "off" }, &SKIP.get().to_string(), "updated"];
                return start_again(&arguments).or_else(|e| {
                    log(&format!("Update: {e}"));
                    update::undo();
                    start_again(&arguments[..2])
                });
            }
            start_again(&[if on { "off" } else { "on" }, &SKIP.get().to_string()])?;
            let toast = if on { toast::show("Aurora Vision is off", Look::Off, None) } else { toast::show("Aurora Vision is on", Look::On, None) };
            let volume = config::load(&config::file(&data_folder()), false).map_or(100, |c| c.own_volume);
            sound::play(if on { sound::OFF } else { sound::ON }, volume);
            let _ = toast.join();
            return Ok(());
        }
        if !RESTART.take() {
            return Ok(());
        }
    }
}

fn main() {
    if let Err(e) = start() {
        log(&e);
        let text = HSTRING::from(e);
        unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Aurora Vision"), MB_ICONERROR) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_log_keeps_its_newest_lines() {
        let file = std::env::temp_dir().join(format!("aurora-log-{}.txt", std::process::id()));
        std::fs::write(&file, "short\n").unwrap();
        trim_log(&file);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "short\n");
        std::fs::write(&file, (0..20_000).map(|n| format!("line {n}\n")).collect::<String>()).unwrap();
        trim_log(&file);
        let left = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(left.len() <= 64 * 1024 && left.starts_with("line ") && left.ends_with("line 19999\n"));
    }
}
