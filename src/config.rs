use std::io::Write;
use std::path::{Path, PathBuf};
use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};

pub const SECONDS: std::ops::RangeInclusive<u32> = 5..=1200;
/// In percent. Quiet microphones need more than 100.
pub const MIC_VOLUMES: std::ops::RangeInclusive<u32> = 0..=300;
/// In percent.
pub const PC_VOLUMES: std::ops::RangeInclusive<u32> = 0..=200;
/// In percent.
pub const OWN_VOLUMES: std::ops::RangeInclusive<u32> = 0..=100;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub replay_seconds: u32,
    pub bitrate_mbps: u32,
    pub fps: u32,
    /// The id of the monitor to record, from `screens`, or what `chosen` reads. Empty is the main one.
    pub monitor: String,
    /// None keeps the screen's own size.
    pub video_size: Option<(u32, u32)>,
    /// Off keeps the game's shape and adds black bars.
    pub stretch: bool,
    /// Takes a third less memory and space, but some players cannot open it.
    pub hevc: bool,
    /// Makes the copies for Discord in HEVC. They look sharper, but don't play for everyone.
    pub discord_hevc: bool,
    /// Off leaves the mouse cursor out of the video.
    pub mouse: bool,
    /// Keeps the replay on the drive of the output folder instead of in memory.
    pub drive: bool,
    /// Off records only the microphone.
    pub pc_sound: bool,
    /// Leaves other apps, such as a voice chat, out while a game is running.
    pub game_only: bool,
    /// How loud the game and other apps are in the video.
    pub pc_volume: u32,
    pub mic: bool,
    /// Left out with the hotkey, until it is pressed again.
    pub mic_muted: bool,
    pub mic_volume: u32,
    /// The id Windows gives the microphone. Empty is the one chosen in Windows.
    pub mic_device: String,
    /// The id of the speakers or headset whose sound is recorded, or empty for the one chosen in Windows.
    pub output_device: String,
    /// Also saves the game and the microphone as sound files of their own, for editing.
    pub apart: Apart,
    /// With `game_only`, also records Discord.
    pub discord_sound: bool,
    pub discord_volume: u32,
    /// Shows the game and Aurora Vision on the user's Discord profile.
    pub discord_status: bool,
    /// Lets Aurora Vision run before other programs while frames get lost.
    pub boost: bool,
    /// How good every picture has to look, where lower is better. The bit rate is only the limit then. 0 is off.
    pub quality: u32,
    /// Of the sounds Aurora Vision itself makes.
    pub own_volume: u32,
    pub save_key: Hotkey,
    pub record_key: Hotkey,
    pub on_off_key: Hotkey,
    pub discord_key: Hotkey,
    /// Only taken while the microphone is recorded.
    pub mic_key: Hotkey,
    /// Takes a screenshot.
    pub shot_key: Hotkey,
    /// Starts without the settings window.
    pub autostart: bool,
    /// Whether it is turned on then.
    pub autostart_on: bool,
    /// Turns on when a game opens and off when it closes.
    pub auto_on_off: bool,
    pub output: PathBuf,
    /// Clips made without a game go in a folder of their own, like those of a game.
    pub desktop_folder: bool,
    /// How big the settings window is. The window itself keeps it inside the screen.
    pub window_size: (u32, u32),
}

impl Config {
    /// Whether Discord is recorded next to the game.
    pub fn discord_heard(&self) -> bool {
        self.pc_sound && self.game_only && self.discord_sound
    }
}

/// Instead of the id of a monitor: the one the game is on, or only the window of the game.
pub const ACTIVE: &str = "active";
pub const GAME: &str = "game";

/// The file and the name of the only game to record, from a monitor like "game:cs2/Counter-Strike 2".
pub fn chosen(monitor: &str) -> Option<(&str, &str)> {
    monitor.strip_prefix("game:")?.split_once('/')
}

/// Whether only the window of a game is recorded, and not its monitor.
pub fn only_window(monitor: &str) -> bool {
    monitor == GAME || chosen(monitor).is_some()
}

/// How the game and the microphone are also kept apart, for editing.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Apart {
    #[default]
    No,
    /// As two sound files next to the clip.
    Files,
    /// As two more tracks in the clip.
    Tracks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hotkey {
    pub text: String,
    pub modifiers: u32,
    pub vk: u32,
}

/// Keys with a symbol, and what is on them on a US keyboard. The file has these, so it can be read with any keyboard.
const SYMBOLS: [(u32, char); 11] =
    [(0xBA, ';'), (0xBB, '='), (0xBC, ','), (0xBD, '-'), (0xBE, '.'), (0xBF, '/'), (0xC0, '`'), (0xDB, '['), (0xDC, '\\'), (0xDD, ']'), (0xDE, '\'')];

/// Other keys, with their names here and in the file.
const KEYS: [(u32, &str); 27] = [
    (0x13, "Pause"), (0x91, "Scroll Lock"), (0x2D, "Insert"), (0x2E, "Delete"), (0x24, "Home"), (0x23, "End"), (0x21, "Page Up"), (0x22, "Page Down"),
    (0x25, "Left"), (0x26, "Up"), (0x27, "Right"), (0x28, "Down"), (0x60, "Num 0"), (0x61, "Num 1"), (0x62, "Num 2"), (0x63, "Num 3"), (0x64, "Num 4"),
    (0x65, "Num 5"), (0x66, "Num 6"), (0x67, "Num 7"), (0x68, "Num 8"), (0x69, "Num 9"), (0x6A, "Num Multiply"), (0x6B, "Num Plus"), (0x6D, "Num Minus"),
    (0x6E, "Num Dot"), (0x6F, "Num Divide"),
];

fn symbol(vk: u32) -> Option<char> {
    SYMBOLS.iter().find(|s| s.0 == vk).map(|s| s.1)
}

impl Hotkey {
    /// The text for the file.
    fn saved(&self) -> String {
        symbol(self.vk).map_or(self.text.clone(), |s| words(self.modifiers) + &s.to_string())
    }

    /// Windows gives the key to Aurora Vision alone, so it stops working everywhere else.
    pub fn takes_a_key(&self) -> bool {
        !(0x70..=0x87).contains(&self.vk) && self.modifiers & 3 == 0
    }
}

/// Where the settings are. In a folder with a config.txt of another program, they get a file of their own.
pub fn file(folder: &Path) -> PathBuf {
    let file = folder.join("config.txt");
    let other = std::fs::read(&file).is_ok_and(|t| !t.is_empty() && !String::from_utf8_lossy(&t).contains("replay_seconds"));
    if other { folder.join("aurora-config.txt") } else { file }
}

/// Takes over the settings of an Aurora Vision in another folder, when there are none at `path` yet. Its clips stay where they are,
/// and are found there.
pub fn bring(folder: &Path, path: &Path) {
    let old = file(folder);
    if path.exists() || !old.exists() {
        return;
    }
    if let Ok(config) = load(&old, false)
        && config.output.exists()
    {
        let _ = save(path, &config);
    }
}

/// Reads the config, creating it on first run. no_chip picks lighter settings for that first run.
pub fn load(path: &Path, no_chip: bool) -> Result<Config, String> {
    if !path.exists() {
        let mut first = defaults(folder_of(path));
        if no_chip {
            (first.bitrate_mbps, first.fps, first.video_size) = (10, 30, Some((1280, 720)));
        }
        save(path, &first)?;
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    parse(&text, folder_of(path)).map_err(|e| format!("{e}\n\nFix it in this file, or delete the file to go back to the defaults:\n{}", path.display()))
}

/// Writes a new file and puts it in the place of the old one. Written over it, the settings would be lost when the power
/// goes out at that moment: an empty file means the defaults.
pub fn save(path: &Path, config: &Config) -> Result<(), String> {
    let new = path.with_extension("new");
    let write = || {
        let mut file = std::fs::File::create(&new)?;
        file.write_all(to_text(config, folder_of(path)).as_bytes())?;
        // On the drive before it gets its real name.
        file.sync_all()?;
        drop(file);
        std::fs::rename(&new, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("Cannot write {}: {e}", path.display())
    })
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new("."))
}

/// Clips next to the exe for a portable copy, and in Videos for the installed app.
fn default_output(base: &Path) -> PathBuf {
    let installed = base.join("installed.txt").exists()
        || std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("installed.txt").exists())).unwrap_or(false);
    if installed
        && let Some(home) = std::env::var_os("USERPROFILE")
    {
        return PathBuf::from(home).join("Videos").join("AuroraVision");
    }
    base.join("Recordings")
}

fn defaults(base: &Path) -> Config {
    Config {
        replay_seconds: 60,
        bitrate_mbps: 20,
        fps: 60,
        monitor: String::new(),
        video_size: Some((1920, 1080)),
        stretch: true,
        hevc: false,
        discord_hevc: false,
        mouse: true,
        drive: false,
        pc_sound: true,
        game_only: false,
        pc_volume: 100,
        // Recording a voice is something to choose.
        mic: false,
        mic_muted: false,
        mic_volume: 100,
        mic_device: String::new(),
        output_device: String::new(),
        apart: Apart::No,
        discord_sound: false,
        discord_volume: 100,
        discord_status: true,
        boost: true,
        quality: 0,
        own_volume: 100,
        save_key: hotkey_from(2, 0x79).unwrap(),
        record_key: hotkey_from(2, 0x78).unwrap(),
        on_off_key: hotkey_from(2, 0x77).unwrap(),
        discord_key: hotkey_from(2, 0x76).unwrap(),
        mic_key: hotkey_from(2, 0x75).unwrap(),
        shot_key: hotkey_from(2, 0x7A).unwrap(),
        autostart: false,
        autostart_on: false,
        auto_on_off: false,
        output: default_output(base),
        desktop_folder: false,
        window_size: (1000, 800),
    }
}

fn to_text(c: &Config, base: &Path) -> String {
    let size = c.video_size.map_or("screen".into(), |(w, h)| format!("{w}x{h}"));
    // Folders next to the app stay relative, so the app can be moved.
    let output = match c.output.strip_prefix(base) {
        Ok(p) if p.as_os_str().is_empty() => Path::new("."),
        Ok(p) => p,
        Err(_) => &c.output,
    };
    format!(
        "# Written by the settings window. Right-click the Aurora Vision icon near the clock, then Settings.\n\
         replay_seconds = {}\nbitrate_mbps = {}\nconstant_quality = {}\nfps = {}\nmonitor = {}\nvideo_size = {size}\nstretch = {}\nhevc = {}\ndiscord_copy = {}\nmouse = {}\nreplay_in = {}\npc_sound = {}\ngame_sound_only = {}\ndiscord_sound = {}\ndiscord_volume = {}\ndiscord_status = {}\noutput_device = {}\npc_volume = {}\nmic = {}\nmic_muted = {}\nmic_volume = {}\nmic_device = {}\nmic_own_file = {}\naurora_volume = {}\n\
         save_replay_key = {}\nrecord_key = {}\non_off_key = {}\ndiscord_copy_key = {}\nmic_key = {}\nscreenshot_key = {}\nstart_with_windows = {}\nstart_turned_on = {}\nauto_on_off = {}\ngo_first_when_busy = {}\noutput_folder = {}\ndesktop_folder = {}\nsettings_window_size = {}x{}\n",
        c.replay_seconds,
        c.bitrate_mbps,
        c.quality,
        c.fps,
        c.monitor,
        if c.stretch { "on" } else { "off" },
        if c.hevc { "on" } else { "off" },
        if c.discord_hevc { "hevc" } else { "h264" },
        if c.mouse { "on" } else { "off" },
        if c.drive { "drive" } else { "ram" },
        if c.pc_sound { "on" } else { "off" },
        if c.game_only { "on" } else { "off" },
        if c.discord_sound { "on" } else { "off" },
        c.discord_volume,
        if c.discord_status { "on" } else { "off" },
        c.output_device,
        c.pc_volume,
        if c.mic { "on" } else { "off" },
        if c.mic_muted { "on" } else { "off" },
        c.mic_volume,
        c.mic_device,
        match c.apart {
            Apart::No => "off",
            Apart::Files => "on",
            Apart::Tracks => "tracks",
        },
        c.own_volume,
        c.save_key.saved(),
        c.record_key.saved(),
        c.on_off_key.saved(),
        c.discord_key.saved(),
        c.mic_key.saved(),
        c.shot_key.saved(),
        if c.autostart { "on" } else { "off" },
        if c.autostart_on { "on" } else { "off" },
        if c.auto_on_off { "on" } else { "off" },
        if c.boost { "on" } else { "off" },
        output.display(),
        if c.desktop_folder { "on" } else { "off" },
        c.window_size.0,
        c.window_size.1
    )
}

fn parse(text: &str, base: &Path) -> Result<Config, String> {
    let mut c = defaults(base);
    // Notepad may save a byte order mark.
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(format!("Bad line in the settings: {line}"))?;
        let (key, value) = (key.trim(), value.trim());
        let number = |min: u32, max: u32| match value.parse::<u32>() {
            Ok(n) if (min..=max).contains(&n) => Ok(n),
            _ => Err(format!("{key} must be a whole number from {min} to {max}")),
        };
        let switch = || match value {
            "on" => Ok(true),
            "off" => Ok(false),
            _ => Err(format!("{key} must be on or off")),
        };
        match key {
            "replay_seconds" => c.replay_seconds = number(*SECONDS.start(), *SECONDS.end())?,
            "bitrate_mbps" => c.bitrate_mbps = number(1, 150)?,
            "fps" => c.fps = number(10, 240)?,
            "monitor" => c.monitor = value.into(),
            "video_size" => c.video_size = parse_size(value)?,
            "stretch" => c.stretch = switch()?,
            "hevc" => c.hevc = switch()?,
            "discord_copy" => {
                c.discord_hevc = match value {
                    "hevc" => true,
                    "h264" => false,
                    _ => return Err("discord_copy must be h264 or hevc".into()),
                }
            }
            "mouse" => c.mouse = switch()?,
            "replay_in" => {
                c.drive = match value {
                    "drive" => true,
                    "ram" => false,
                    _ => return Err("replay_in must be ram or drive".into()),
                }
            }
            "pc_sound" => c.pc_sound = switch()?,
            "game_sound_only" => c.game_only = switch()?,
            "pc_volume" => c.pc_volume = number(*PC_VOLUMES.start(), *PC_VOLUMES.end())?,
            "mic" => c.mic = switch()?,
            "mic_muted" => c.mic_muted = switch()?,
            "mic_volume" => c.mic_volume = number(*MIC_VOLUMES.start(), *MIC_VOLUMES.end())?,
            "mic_device" => c.mic_device = value.into(),
            "output_device" => c.output_device = value.into(),
            "mic_own_file" => {
                c.apart = match value {
                    "off" => Apart::No,
                    "on" => Apart::Files,
                    "tracks" => Apart::Tracks,
                    _ => return Err("mic_own_file must be on, off or tracks".into()),
                }
            }
            "discord_sound" => c.discord_sound = switch()?,
            "discord_volume" => c.discord_volume = number(*PC_VOLUMES.start(), *PC_VOLUMES.end())?,
            "discord_status" => c.discord_status = switch()?,
            "go_first_when_busy" => c.boost = switch()?,
            "constant_quality" => c.quality = number(0, 51)?,
            "aurora_volume" => c.own_volume = number(*OWN_VOLUMES.start(), *OWN_VOLUMES.end())?,
            "save_replay_key" => c.save_key = parse_hotkey(value)?,
            "record_key" => c.record_key = parse_hotkey(value)?,
            "on_off_key" => c.on_off_key = parse_hotkey(value)?,
            "discord_copy_key" => c.discord_key = parse_hotkey(value)?,
            "mic_key" => c.mic_key = parse_hotkey(value)?,
            // From a version that had them.
            "short_clip_key" | "short_clip_seconds" => {}
            "screenshot_key" => c.shot_key = parse_hotkey(value)?,
            "start_with_windows" => c.autostart = switch()?,
            "start_turned_on" => c.autostart_on = switch()?,
            "desktop_folder" => c.desktop_folder = switch()?,
            "auto_on_off" => c.auto_on_off = switch()?,
            "output_folder" if !value.is_empty() => c.output = base.join(value),
            "settings_window_size" => {
                // Not worth stopping the app for, so anything else means the normal size.
                let size = value.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                c.window_size = size.unwrap_or(c.window_size);
            }
            _ => return Err(format!("Unknown setting: {line}")),
        }
    }
    // Settings from before these keys existed may use their normal ones for something else.
    let mut taken = vec![c.save_key.clone(), c.record_key.clone(), c.on_off_key.clone(), c.discord_key.clone()];
    for key in [&mut c.mic_key, &mut c.shot_key] {
        if taken.contains(key) {
            *key = (0x70..=0x7B).filter_map(|vk| hotkey_from(2, vk).ok()).find(|k| !taken.contains(k)).unwrap();
        }
        taken.push(key.clone());
    }
    Ok(c)
}

pub fn parse_size(text: &str) -> Result<Option<(u32, u32)>, String> {
    if text.eq_ignore_ascii_case("screen") {
        return Ok(None);
    }
    // H.264 needs even sizes, and graphics card encoders stop at 4096.
    let side = |s: &str| s.trim().parse::<u32>().ok().filter(|n| n % 2 == 0 && (256..=4096).contains(n));
    let size = text.split_once(['x', 'X']).and_then(|(w, h)| Some((side(w)?, side(h)?)));
    size.map(Some).ok_or(format!("video_size must be like 1920x1080 or screen, not {text}"))
}

fn parse_hotkey(text: &str) -> Result<Hotkey, String> {
    let bad = || format!("Unknown hotkey: {text}. Use something like Ctrl+F10 or Ctrl+Shift+S");
    let (mut modifiers, mut vk) = (0, None);
    for part in text.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "ALT" => modifiers |= 1,
            "CTRL" => modifiers |= 2,
            "SHIFT" => modifiers |= 4,
            _ if vk.is_some() => return Err(bad()),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => vk = Some(p.as_bytes()[0] as u32),
            p if SYMBOLS.iter().any(|s| p == s.1.to_string()) => vk = SYMBOLS.iter().find(|s| p == s.1.to_string()).map(|s| s.0),
            p if KEYS.iter().any(|k| k.1.eq_ignore_ascii_case(p)) => vk = KEYS.iter().find(|k| k.1.eq_ignore_ascii_case(p)).map(|k| k.0),
            p => match p.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
                Some(n @ 1..=24) => vk = Some(0x6F + n),
                _ => return Err(bad()),
            },
        }
    }
    hotkey_from(modifiers, vk.ok_or_else(bad)?)
}

/// `modifiers` uses the RegisterHotKey bits: 1 Alt, 2 Ctrl, 4 Shift.
pub fn hotkey_from(modifiers: u32, vk: u32) -> Result<Hotkey, String> {
    let name = match vk {
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        _ if KEYS.iter().any(|k| k.0 == vk) => KEYS.iter().find(|k| k.0 == vk).unwrap().1.into(),
        _ => {
            let Some(symbol) = symbol(vk) else {
                return Err("That key can't be a hotkey. Try another one.".into());
            };
            // What is on the key of the user's own keyboard. The highest bit marks an accent.
            let own = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR) } & 0xFFFF;
            char::from_u32(own).filter(|c| !c.is_control()).unwrap_or(symbol).to_string()
        }
    };
    Ok(Hotkey { text: words(modifiers) + &name, modifiers, vk })
}

fn words(modifiers: u32) -> String {
    let mut text = String::new();
    for (bit, word) in [(2, "Ctrl+"), (1, "Alt+"), (4, "Shift+")] {
        if modifiers & bit != 0 {
            text += word;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_read_back_the_same() {
        let base = Path::new("X:\\app");
        let mut c = defaults(base);
        assert_eq!(parse(&to_text(&c, base), base), Ok(c.clone()));
        c.video_size = None;
        c.stretch = false;
        c.monitor = "6c1e-5b09-4352".into();
        c.hevc = true;
        c.discord_hevc = true;
        c.drive = true;
        c.mouse = false;
        c.pc_volume = 150;
        c.autostart_on = true;
        c.desktop_folder = true;
        c.mic = true;
        c.mic_muted = true;
        c.mic_volume = 250;
        c.pc_sound = false;
        c.game_only = true;
        c.apart = Apart::Tracks;
        c.discord_sound = true;
        c.discord_volume = 150;
        c.discord_status = false;
        c.boost = false;
        c.quality = 23;
        c.own_volume = 35;
        c.mic_device = "{0.0.1.00000000}.{22e123ab-b54f}".into();
        c.output_device = "{0.0.0.00000000}.{33e123ab-b54f}".into();
        c.autostart = true;
        c.auto_on_off = true;
        c.window_size = (900, 700);
        c.save_key = hotkey_from(6, 0x46).unwrap();
        c.on_off_key = hotkey_from(3, 0x4F).unwrap();
        c.discord_key = hotkey_from(3, 0x44).unwrap();
        c.mic_key = hotkey_from(2, 0xBB).unwrap();
        c.shot_key = hotkey_from(3, 0x4C).unwrap();
        for output in ["X:\\app", "X:\\app\\My Clips", "E:\\Clips"] {
            c.output = output.into();
            // Compared as text, because "X:\app\." and "X:\app" are the same folder.
            let read = parse(&to_text(&c, base), base).unwrap();
            assert_eq!(to_text(&read, base), to_text(&c, base));
        }
    }

    #[test]
    fn leaves_the_file_of_another_program_alone() {
        let folder = std::env::temp_dir().join(format!("aurora-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let normal = folder.join("config.txt");
        assert_eq!(file(&folder), normal);
        load(&normal, false).unwrap();
        assert_eq!(file(&folder), normal, "its own");
        std::fs::write(&normal, "customProcName=false\r\n").unwrap();
        let own = file(&folder);
        assert_eq!(own, folder.join("aurora-config.txt"));
        load(&own, false).unwrap();
        assert_eq!(std::fs::read_to_string(&normal).unwrap(), "customProcName=false\r\n");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_new_copy_finds_the_clips_of_the_old_one() {
        let base = std::env::temp_dir().join(format!("aurora-bring-{}", std::process::id()));
        let (old, new) = (base.join("old"), base.join("new"));
        std::fs::create_dir_all(&new).unwrap();
        bring(&old, &file(&new));
        assert!(!file(&new).exists(), "no Aurora Vision there any more");
        std::fs::create_dir_all(old.join("Recordings")).unwrap();
        save(&file(&old), &Config { fps: 45, ..defaults(&old) }).unwrap();
        bring(&old, &file(&new));
        let c = load(&file(&new), false).unwrap();
        assert_eq!((c.fps, c.output), (45, old.join("Recordings")));
        save(&file(&new), &Config { fps: 30, ..defaults(&new) }).unwrap();
        bring(&old, &file(&new));
        assert_eq!(load(&file(&new), false).unwrap().fps, 30, "its own settings stay");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn settings_are_never_half_written() {
        use std::io::Read;
        let folder = std::env::temp_dir().join(format!("aurora-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("config.txt");
        let mut c = defaults(&folder);
        save(&path, &c).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        let mut old = std::fs::File::open(&path).unwrap();
        c.replay_seconds = 90;
        save(&path, &c).unwrap();
        // The old file was replaced, not emptied and written again.
        let mut text = String::new();
        old.read_to_string(&mut text).unwrap();
        assert_eq!(text, before);
        assert_eq!(load(&path, false), Ok(c.clone()));
        // When the new one can't be written, the old one stays.
        std::fs::create_dir(path.with_extension("new")).unwrap();
        assert!(save(&path, &defaults(&folder)).is_err());
        assert_eq!(load(&path, false), Ok(c));
        drop(old);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn rejects_bad_values() {
        for bad in ["fps = 0", "stretch = maybe", "mic = yes", "replay_in = on", "mic_volume = 301", "pc_volume = 201", "mouse = yes", "fps = abc", "nonsense", "typo_key = 1", "record_key = Ctrl+", "record_key = A+B"] {
            assert!(parse(bad, Path::new(".")).is_err(), "{bad}");
        }
    }

    #[test]
    fn video_sizes() {
        assert_eq!(parse_size("1280x720"), Ok(Some((1280, 720))));
        assert_eq!(parse_size("screen"), Ok(None));
        for bad in ["1920", "1921x1080", "0x0", "9999x9999", "x"] {
            assert!(parse_size(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hotkeys() {
        let k = parse_hotkey("Ctrl + shift+F10").unwrap();
        assert_eq!((k.modifiers, k.vk), (6, 0x79));
        assert_eq!(parse_hotkey("Alt+s").unwrap().vk, b'S' as u32);
        for (vk, symbol) in SYMBOLS {
            let k = parse_hotkey(&format!("Ctrl+{symbol}")).unwrap();
            assert_eq!((k.vk, k.saved()), (vk, format!("Ctrl+{symbol}")));
            assert!(!k.takes_a_key() && hotkey_from(4, vk).unwrap().takes_a_key());
        }
        for (vk, name) in KEYS {
            let k = parse_hotkey(name).unwrap();
            assert_eq!((k.vk, k.saved()), (vk, name.to_string()));
        }
        assert!(parse_hotkey("F").unwrap().takes_a_key() && !parse_hotkey("F9").unwrap().takes_a_key());
        assert_eq!(parse_hotkey("Shift+num 5").unwrap().text, "Shift+Num 5");
        assert!(hotkey_from(0, 0x14).is_err(), "Caps Lock");
    }

    #[test]
    fn a_new_key_does_not_take_one_in_use() {
        let mic = |text| parse(text, Path::new(".")).unwrap().mic_key.text;
        assert_eq!(mic("record_key = Ctrl+F9"), "Ctrl+F6");
        assert_eq!(mic("record_key = Ctrl+F6\nsave_replay_key = Ctrl+F1"), "Ctrl+F2");
        assert_eq!(parse("save_replay_key = Ctrl+F11", Path::new(".")).unwrap().shot_key.text, "Ctrl+F1");
    }

    #[test]
    fn absolute_output_folder_wins() {
        let c = parse("\u{feff}output_folder = E:\\Clips", Path::new("D:\\app")).unwrap();
        assert_eq!(c.output, Path::new("E:\\Clips"));
    }
}
