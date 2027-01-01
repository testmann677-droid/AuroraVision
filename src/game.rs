//! Finds the game being played: the window in front, when it covers its whole screen.
//! It only asks Windows about windows, never the game itself, so anti-cheat has nothing to see.

use windows::Win32::Foundation::*;
use std::sync::Mutex;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// Apps that can cover the whole screen without being a game, by file name.
const NOT_GAMES: &[&str] = &[
    "acrobat", "adobe premiere pro", "afterfx", "applicationframehost", "arc", "blender", "brave", "capcut", "chatgpt",
    "chrome", "chromium", "claude", "code", "cursor", "devenv", "discord", "excel", "explorer", "figma", "firefox",
    "flameshot", "floorp", "gamebar", "greenshot", "jellyfinmediaplayer", "kodi", "librewolf", "lightshot", "lockapp",
    "logonui", "medal", "microsoft.media.player", "mpc-be64", "mpc-hc", "mpc-hc64", "mpv", "ms-teams", "msedge", "mstsc",
    "notion", "nvidia app", "nvidia overlay", "obs64", "obsidian", "opera", "photos", "photoshop", "playnite.fullscreenapp",
    "plex", "potplayer", "potplayermini64", "powerpnt", "resolve", "screenclippinghost", "searchhost", "sharex",
    "shellexperiencehost", "slack", "snippingtool", "spotify", "startmenuexperiencehost", "steam", "steamwebhelper",
    "stremio", "teams", "telegram", "textinputhost", "thorium", "vivaldi", "vlc", "waterfox", "whatsapp", "winword",
    "wmplayer", "zen", "zoom",
];

#[derive(Clone, Copy)]
pub struct Game {
    window: HWND,
    pub process: u32,
}

/// The file of the only game that is recorded. Empty for any game.
static CHOSEN: Mutex<String> = Mutex::new(String::new());

pub fn choose(file: &str) {
    *CHOSEN.lock().unwrap() = file.into();
}

/// Like `current`, but when one game was chosen only that one, also in a window.
pub fn recorded() -> Option<Game> {
    let chosen = CHOSEN.lock().unwrap().clone();
    if chosen.is_empty() {
        return current();
    }
    unsafe {
        let window = GetForegroundWindow();
        let game = Game { window, process: process_of(window) };
        (!window.is_invalid() && is_big(window) && game.file()? == chosen).then_some(game)
    }
}

/// The open programs that may be games, as files and names. Looks at every window, so only for the settings.
pub fn open() -> Vec<(String, String)> {
    unsafe extern "system" fn add(window: HWND, found: LPARAM) -> BOOL {
        unsafe {
            let found = &mut *(found.0 as *mut Vec<(String, String)>);
            let mut hidden = 0u32;
            let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut hidden as *mut _ as _, 4);
            let small = !IsIconic(window).as_bool() && !is_big(window);
            let tool = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            let game = Game { window, process: process_of(window) };
            if IsWindowVisible(window).as_bool()
                && hidden == 0
                && !small
                && !tool
                && game.process != GetCurrentProcessId()
                && let (Some(name), Some(file)) = (game.name(), game.file())
                && !NOT_GAMES.contains(&file.as_str())
                && !found.iter().any(|f| f.0 == file)
            {
                found.push((file, name));
            }
            true.into()
        }
    }
    let mut found = Vec::new();
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut found as *mut _ as isize)) };
    found
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// The picture that a game shows while it starts is not worth recording.
fn is_big(window: HWND) -> bool {
    let mut r = RECT::default();
    unsafe { GetClientRect(window, &mut r) }.is_ok() && r.right >= 480 && r.bottom >= 360
}

/// The game in front, if there is one.
pub fn current() -> Option<Game> {
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() || !covers_screen(window) {
            return None;
        }
        let process = process_of(window);
        // Without a file name it can't be told apart from an app of Windows itself.
        let name = file_name(process)?;
        (process != GetCurrentProcessId() && !NOT_GAMES.contains(&name.as_str())).then_some(Game { window, process })
    }
}

unsafe fn covers_screen(window: HWND) -> bool {
    unsafe {
        // A maximized app has a title bar. The desktop belongs to explorer, which is on the list.
        if GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let (mut r, mut screen) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        if GetWindowRect(window, &mut r).is_err()
            || !GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool()
        {
            return false;
        }
        let s = screen.rcMonitor;
        r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
}

/// Lowercase, without the folder and `.exe`.
unsafe fn file_name(process: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let (mut text, mut length) = ([0u16; 1024], 1024);
        let found = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        found.ok()?;
        let path = String::from_utf16_lossy(&text[..length as usize]);
        Some(std::path::Path::new(&path).file_stem()?.to_string_lossy().to_lowercase())
    }
}

/// The Discord that started the others. Its sound comes from one of those.
pub fn discord() -> Option<Game> {
    let mut found = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry);
        while more.is_ok() {
            let name = String::from_utf16_lossy(entry.szExeFile.split(|c| *c == 0).next().unwrap_or_default()).to_lowercase();
            if ["discord.exe", "discordptb.exe", "discordcanary.exe"].contains(&name.as_str()) {
                found.push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            more = Process32NextW(list, &mut entry);
        }
        let _ = CloseHandle(list);
    }
    first_one(&found).map(|process| Game { window: HWND::default(), process })
}

/// Of processes with their parents, the one whose parent is not among them.
fn first_one(all: &[(u32, u32)]) -> Option<u32> {
    all.iter().find(|(_, parent)| !all.iter().any(|p| p.0 == *parent)).map(|p| p.0)
}

/// Games with DirectX whose window looks like one for OpenGL.
const DIRECTX: &[&str] = &["cs2", "dota2"];

impl Game {
    #[cfg(test)]
    pub fn of(process: u32) -> Self {
        Game { window: HWND::default(), process }
    }

    /// Whether it may draw with OpenGL, like Minecraft and Counter-Strike 1.6. Windows does not tell, but such a window
    /// keeps its own device context. Some games with DirectX do too, those of Unreal Engine don't.
    pub fn may_be_opengl(&self) -> bool {
        unsafe {
            GetClassLongW(self.window, GCL_STYLE) & CS_OWNDC.0 != 0
                && !file_name(self.process).is_some_and(|n| DIRECTX.contains(&n.as_str()))
        }
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    pub fn monitor(&self) -> HMONITOR {
        unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) }
    }

    pub fn is_running(&self) -> bool {
        unsafe {
            match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.process) {
                Ok(handle) => {
                    let mut code = 0;
                    let known = GetExitCodeProcess(handle, &mut code);
                    let _ = CloseHandle(handle);
                    known.is_err() || code == STILL_ACTIVE.0 as u32
                }
                // Any other error means that it is there, but may not be opened.
                Err(e) => e.code() != ERROR_INVALID_PARAMETER.to_hresult(),
            }
        }
    }

    /// Its file, lowercase and without the folder and `.exe`.
    pub fn file(&self) -> Option<String> {
        unsafe { file_name(self.process) }
    }

    /// Its window title, made safe for a file name.
    pub fn name(&self) -> Option<String> {
        let mut text = [0u16; 256];
        let length = unsafe { GetWindowTextW(self.window, &mut text) };
        clean(&String::from_utf16_lossy(&text[..length.max(0) as usize]))
    }
}

fn clean(title: &str) -> Option<String> {
    // "Minecraft 1.21 - Multiplayer" would make a folder for each part of the game.
    let title = title.split(" - ").next().unwrap_or_default();
    let safe: String = title.chars().filter(|c| c.is_alphanumeric() || " .,'&()!+-_".contains(*c)).take(60).collect();
    // Windows does not allow a dot or space at the end.
    let name = safe.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', ' ']).to_string();
    let first = name.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.ends_with(|c: char| c.is_ascii_digit());
    name.contains(char::is_alphanumeric).then(|| if reserved { format!("{name}_") } else { name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_safe_folder_names() {
        for (title, name) in [
            ("VALORANT  ", Some("VALORANT")),
            ("Counter-Strike 2", Some("Counter-Strike 2")),
            ("Minecraft* 1.21 - Multiplayer", Some("Minecraft 1.21")),
            ("Tom Clancy's: Siege\u{2122}", Some("Tom Clancy's Siege")),
            ("..\\..\\Windows", Some("....Windows")),
            ("What?...", Some("What")),
            ("NUL", Some("NUL_")),
            ("com1.exe", Some("com1.exe_")),
            ("", None),
            ("..", None),
        ] {
            assert_eq!(clean(title).as_deref(), name, "{title}");
        }
    }

    #[test]
    fn a_chosen_game_is_the_only_one() {
        choose("no such game");
        assert!(recorded().is_none());
        choose("");
        assert!(open().iter().all(|(file, name)| !NOT_GAMES.contains(&file.as_str()) && !name.is_empty()));
    }

    #[test]
    fn finds_the_discord_that_started_the_others() {
        assert_eq!(first_one(&[]), None);
        assert_eq!(first_one(&[(200, 100), (100, 42), (400, 200)]), Some(100));
    }

    #[test]
    fn tells_opengl_games_apart() {
        unsafe extern "system" fn plain(w: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(w, m, a, l) }
        }
        for (class, style, opengl) in [(windows::core::w!("Aurora VisionOpenGl"), CS_OWNDC | CS_HREDRAW, true), (windows::core::w!("Aurora VisionOther"), CS_DBLCLKS, false)] {
            unsafe {
                RegisterClassW(&WNDCLASSW { style, lpfnWndProc: Some(plain), lpszClassName: class, ..Default::default() });
                let window = CreateWindowExW(Default::default(), class, None, WS_POPUP, 0, 0, 64, 64, None, None, None, None).unwrap();
                assert_eq!(Game { window, process: 0 }.may_be_opengl(), opengl);
                let _ = DestroyWindow(window);
            }
        }
    }

    #[test]
    fn knows_when_a_process_ended() {
        assert!(Game::of(std::process::id()).is_running());
        let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        child.wait().unwrap();
        assert!(!Game::of(child.id()).is_running());
    }
}
