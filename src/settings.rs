//! The settings window: groups on the left, their names and values on the right, drawn by the app itself. It exists only while open.

use crate::audio::MUTED;
use crate::buffer::SECOND;
use crate::config::{self, ACTIVE, Apart, Config, GAME, Hotkey};
use crate::others::{self, Others};
use crate::screens;
use crate::status;
use crate::trim::{self, End, Trimmer};
use crate::update::{self, Release};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{
    DashCapFlat, CombineModeReplace, FillModeAlternate, GdipSetClipRectI, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromHBITMAP, GdipCreateTexture, GdipDisposeImage, GdipTranslateTextureTransform, GpPath, MatrixOrderPrepend, WrapModeClamp, GdipCreateFromHDC, GdipCreateLineBrush, GdipCreatePath, GdipCreatePen1,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawBezier, GdipDrawEllipse, GdipDrawLine, GdipDrawLines, GdipDrawPolygon,
    GdipDrawPath, GdipFillEllipse, GdipFillPath, GdipFillPolygon, GdipFillRectangleI, GdipSetInterpolationMode, GdipSetPenLineCap197819, GdipSetPenLineJoin, GdipSetSmoothingMode, GdiplusShutdown, GdiplusStartup,
    GdiplusStartupInput, GpGraphics, InterpolationModeHighQualityBicubic, InterpolationModeNearestNeighbor, LineCapRound, LineJoinRound, PointF, SmoothingModeAntiAlias, UnitPixel,
    WrapModeTileFlipXY,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

// The windows crate has it under the common controls, which nothing else here needs.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// The new version is downloaded.
const WM_FETCHED: u32 = WM_APP;
/// A trimmed clip is ready.
pub const WM_TRIMMED: u32 = WM_APP + 1;
/// The next picture of the clip that is played while trimming.
pub const WM_PLAYS: u32 = WM_APP + 8;
/// The timer that looks whether other recorders closed.
const CLOSED: usize = 2;
/// The timer that moves pages, hover and switches for a moment.
const ANIM: usize = 3;

// Colours as 0xRRGGBB. Only black, dark grey, grey and white.
const BACK: u32 = 0x17171A;
const SIDE: u32 = 0x0D0D0F;
/// Behind the rows that belong together: about 59% darker than the window.
const GROUP: u32 = 0x0A0A0B;
const LINE: u32 = 0x26262A;
const SELECTED: u32 = 0x252529;
const TEXT: u32 = 0xF2F2F4;
const WHITE: u32 = 0xFFFFFF;
const DIM: u32 = 0x9A9AA0;
const TRACK: u32 = 0x34343A;
/// There is no accent colour. Highlights, links and the mark of the open page are white.
const ACCENT: u32 = 0xFFFFFF;
/// A filled button, and the same under the mouse.
const SOFT: (u32, u32) = (0xE8E8EA, 0xE8E8EA);
const BRIGHT: (u32, u32) = (0xFFFFFF, 0xFFFFFF);
/// Text on a filled button.
const ON_PRIMARY: u32 = 0x0B0B0D;
/// Problems are shown in white, without another colour.
const ERROR: u32 = 0xFFFFFF;

// Positions are for a 96 DPI screen and scaled when used.
/// The size the controls are placed for. They move when the window is another size.
const WIDTH: i32 = 620;
const HEIGHT: i32 = 684;
/// The smallest size where everything still fits.
const MIN: (i32, i32) = (580, 684);
const HEADER_HEIGHT: i32 = 56;
const SIDE_WIDTH: i32 = 168;
const LEFT: i32 = 192;
/// Free space at the right side.
const MARGIN: i32 = 20;
/// Free space between the edge of a group and its rows.
const INSET: i32 = 14;

/// Rows that belong together: their title, and where the first one starts and each one ends.
type Group = (&'static str, &'static [i32]);
/// Every page: its name and its groups.
const PAGES: [(&str, &[Group]); 7] = [
    ("Recording", &[("Instant replay", &[84, 162, 202]), ("Display", &[236, 276, 316, 356]), ("Quality", &[390, 452, 492, 532, 572, 612])]),
    ("Clips", &[]),
    ("Screenshots", &[]),
    ("Audio", &[("PC", &[84, 124, 164, 226, 288]), ("Microphone", &[322, 362, 424, 464, 504]), ("Aurora Vision", &[538, 600])]),
    ("Hotkeys", &[("Clips", &[84, 124, 164, 204, 244]), ("On and off", &[278, 318, 358])]),
    ("Settings", &[("Start", &[84, 124, 164]), ("Files", &[198, 238, 278]), ("Discord", &[312, 352, 392]), ("Performance", &[426, 466, 506]), ("Update", &[540, 580])]),
    ("Help", &[("Found a problem?", &[84, 124, 164]), ("Support", &[198, 238, 278])]),
];
const RECORDING: usize = 0;
const CLIPS: usize = 1;
const SCREENSHOTS: usize = 2;
const SOUND: usize = 3;
const HOTKEYS: usize = 4;
const APP: usize = 5;
const HELP: usize = 6;
/// Controls with this are on every page.
const ALL: usize = 7;
/// The narrowest a clip's card gets, the space between two and the room under the picture.
const CARD: i32 = 170;
const GAP: i32 = 14;
const CAPTION: i32 = 48;
/// Where the first row of clips starts.
const CLIPS_TOP: i32 = 84;
/// The size clips' pictures are made in.
const PICTURE: (i32, i32) = (288, 162);
/// How close to the edge the mouse resizes the window.
const EDGE: i32 = 6;

// Fonts, in the order they are created.
const TITLE: usize = 0;
const PLAIN: usize = 1;
const SMALL: usize = 2;
const HEADING: usize = 3;
const ICON: usize = 4;

const BITRATES: std::ops::RangeInclusive<u32> = 1..=150;
const QUALITIES: [(u32, &str); 5] =
    [(5, "Very low"), (10, "Low"), (20, "Medium"), (28, "High"), (50, "Very high")];
const STORAGES: [&str; 2] = ["RAM", "Drive"];
/// The first one is H.264, the second HEVC.
const DISCORD_FORMATS: [&str; 2] = ["H.264 (plays everywhere)", "HEVC (sharper)"];
const PC_SOUNDS: [&str; 4] = ["Everything", "Game + Discord", "Game only", "Off"];
/// How good every picture has to look. Lower is better.
const CONSTANT: [(u32, &str); 3] = [(28, "Constant, small"), (23, "Constant"), (19, "Constant, sharp")];
const SEPARATE: [(Apart, &str); 3] = [(Apart::No, "Off"), (Apart::Files, "Sound files"), (Apart::Tracks, "Extra tracks")];
/// In the list of sizes, where the user types one.
const CUSTOM: &str = "Custom...";
const RATES: [u32; 6] = [30, 50, 60, 120, 144, 240];
/// None is the game's own size.
const SIZES: [Option<(u32, u32)>; 6] =
    [None, Some((1280, 720)), Some((1600, 900)), Some((1920, 1080)), Some((2560, 1440)), Some((3840, 2160))];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    /// Opens a group.
    Page(usize),
    Minimize,
    /// Fills the screen, or goes back to the size before.
    Maximize,
    Close,
    Stretch,
    Hevc,
    Mouse,
    Length,
    Quality,
    Monitor,
    Resolution,
    Rate,
    Bitrate,
    PcSound,
    PcDevice,
    PcVolume,
    DiscordVolume,
    Mic,
    MicDevice,
    MicVolume,
    MicFile,
    OwnVolume,
    SaveKey,
    RecordKey,
    OnOffKey,
    DiscordKey,
    MicKey,
    ShotKey,
    Startup,
    Auto,
    Browse,
    DesktopFolder,
    DiscordFormat,
    Status,
    Boost,
    Storage,
    /// Closes other recorders.
    Recorders,
    /// Looks for a new version, then installs it.
    Update,
    /// Opens the page to report a bug.
    Report,
    /// Shows the log in its folder.
    Log,
    /// Opens the page for donations.
    Discord,
    Donate,
    /// Plays a clip of the list.
    Play(usize),
    /// Copies it for Discord.
    ForDiscord(usize),
    /// Asks first, then deletes it for good, not to the Recycle Bin.
    Delete(usize),
    /// Deletes only the Discord copy of a clip.
    DeleteCopy(usize),
    /// Opens it to cut it shorter.
    Trim(usize),
    /// The picture: plays what will be kept.
    TrimPlay,
    /// Where the shorter clip starts and stops, and what to do with it.
    TrimStart,
    TrimStop,
    TrimSave,
    TrimBack,
    /// Starts choosing several clips, and what to do with them. Clicking a clip chooses it then.
    Select,
    SelectAll,
    SelectStop,
    DeleteSelected,
    Folder,
    /// Shows only the clips of one game.
    Games,
    Save,
    Cancel,
}

use Item::*;

/// Every control, its page and its clickable area (left, top, right, bottom), in Tab order.
const ITEMS: [(Item, usize, [i32; 4]); 52] = [
    (Page(RECORDING), ALL, [10, 64, 158, 100]),
    (Page(CLIPS), ALL, [10, 102, 158, 138]),
    (Page(SCREENSHOTS), ALL, [10, 140, 158, 176]),
    (Page(SOUND), ALL, [10, 178, 158, 214]),
    (Page(HOTKEYS), ALL, [10, 216, 158, 252]),
    (Page(APP), ALL, [10, 254, 158, 290]),
    (Page(HELP), ALL, [10, 292, 158, 328]),
    (Length, RECORDING, [206, 136, 586, 160]),
    (Storage, RECORDING, [426, 168, 586, 196]),
    (Monitor, RECORDING, [316, 242, 586, 270]),
    (Stretch, RECORDING, [550, 282, 586, 310]),
    (Mouse, RECORDING, [550, 322, 586, 350]),
    (Bitrate, RECORDING, [206, 424, 586, 448]),
    (Quality, RECORDING, [426, 458, 586, 486]),
    (Resolution, RECORDING, [426, 498, 586, 526]),
    (Rate, RECORDING, [426, 538, 586, 566]),
    (Hevc, RECORDING, [550, 578, 586, 606]),
    (PcSound, SOUND, [426, 90, 586, 118]),
    (PcDevice, SOUND, [316, 130, 586, 158]),
    (PcVolume, SOUND, [206, 198, 586, 222]),
    (DiscordVolume, SOUND, [206, 260, 586, 284]),
    (MicDevice, SOUND, [316, 328, 586, 356]),
    (MicVolume, SOUND, [206, 396, 586, 420]),
    (Mic, SOUND, [550, 430, 586, 458]),
    (MicFile, SOUND, [426, 470, 586, 498]),
    (OwnVolume, SOUND, [206, 572, 586, 596]),
    (SaveKey, HOTKEYS, [446, 90, 586, 118]),
    (RecordKey, HOTKEYS, [446, 130, 586, 158]),
    (ShotKey, HOTKEYS, [446, 170, 586, 198]),
    (DiscordKey, HOTKEYS, [446, 210, 586, 238]),
    (OnOffKey, HOTKEYS, [446, 284, 586, 312]),
    (MicKey, HOTKEYS, [446, 324, 586, 352]),
    (Startup, APP, [550, 90, 586, 118]),
    (Auto, APP, [550, 130, 586, 158]),
    (Browse, APP, [316, 204, 586, 232]),
    (DesktopFolder, APP, [550, 244, 586, 272]),
    (DiscordFormat, APP, [366, 318, 586, 346]),
    (Status, APP, [550, 358, 586, 386]),
    (Recorders, APP, [446, 432, 586, 460]),
    (Boost, APP, [550, 472, 586, 500]),
    (Update, APP, [446, 546, 586, 574]),
    (Report, HELP, [446, 90, 586, 118]),
    (Log, HELP, [446, 130, 586, 158]),
    (Discord, HELP, [446, 204, 586, 232]),
    (Donate, HELP, [446, 244, 586, 272]),
    (Games, CLIPS, [242, 14, 392, 42]),
    (Folder, CLIPS, [398, 14, 488, 42]),
    (Save, ALL, [508, 632, 600, 664]),
    (Cancel, ALL, [420, 632, 500, 664]),
    (Minimize, ALL, [500, 10, 536, 46]),
    (Maximize, ALL, [536, 10, 572, 46]),
    (Close, ALL, [572, 10, 608, 46]),
];

/// Moves a value from 0 to 1 in a way that starts and ends softly.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A colour between two colours, as 0xRRGGBB.
fn blend(from: u32, to: u32, t: f32) -> u32 {
    let part = |shift: u32| {
        let (a, b) = ((from >> shift) & 0xFF, (to >> shift) & 0xFF);
        ((a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

/// What a setting does, shown when the mouse rests on its name.
fn about(item: Item) -> Option<&'static str> {
    Some(match item {
        Length => "How much of your game is saved when you press the save key. Longer takes more room.",
        Bitrate => "Higher looks sharper, but makes bigger files and takes more room.",
        Quality => "Quick choices for the bit rate above. Constant gives every picture the same quality, so calm scenes take less room. It needs an NVIDIA card.",
        Monitor => "Only my game leaves your desktop, chats and pop-ups out of your clips. To always record the same game, open it first and pick it here.",
        Resolution => "The size of the video. In-game keeps the size your game runs at. Custom lets you type one.",
        Rate => "How smooth the video is, in pictures a second. 60 is good for most games. Higher is heavier for your PC.",
        Stretch => "Stretches the picture over the whole video, so there are no black bars.",
        Hevc => "Files are about a third smaller. Some players and editors can't open them.",
        Mouse => "Shows the mouse in your clips. Turn it off if the mouse disappears in an old game.",
        PcVolume => "How loud the game and other apps are in your clips. What you hear stays the same.",
        DesktopFolder => "Puts clips made without a game in a folder named Desktop, instead of loose between your game folders.",
        DiscordFormat => "H.264 plays for almost everyone. HEVC looks sharper, but some of your friends may see no video or a frozen picture.",
        DiscordVolume => "How loud your friends are in your clips, with Game + Discord.",
        Status => "Your Discord profile shows which game you play and that Aurora Vision is on, with a picture of the game if Discord has one. Only while you play.",
        Boost => "When your PC can't keep up, Aurora Vision goes before other apps, so videos skip less. Off leaves more for your game.",
        PcSound => "Game only leaves Discord and music out of your clips while a game is open. Off records just your microphone, if that is on. You still hear everything yourself.",
        Mic => "Adds your voice to your clips.",
        PcDevice => "The speakers or headset whose sound is recorded. With Game only, it doesn't matter while a game is open.",
        MicDevice => "The microphone that is recorded.",
        MicVolume => "How loud your voice is in your clips.",
        MicFile => "Also saves your voice and the game apart, for editing: as two files next to the clip, or as extra tracks inside it. Players still play everything together.",
        OwnVolume => "How loud Aurora Vision's own sounds are, like the one for a saved replay. They play when you let go.",
        RecordKey => "Records everything from the first press until you press it again.",
        SaveKey => "Saves what just happened, as far back as the replay length.",
        ShotKey => "Saves a picture of your screen as a PNG, in the same folder as your clips. Works while Aurora Vision is on.",
        DiscordKey => "Makes a copy under 20 MB of your newest clip. Paste it in Discord with Ctrl+V.",
        MicKey => "Leaves your voice out of your clips until you press it again. Works while Record microphone is on, on the Audio page.",
        OnOffKey => "Turns Aurora Vision itself on or off. It only keeps a replay while it is on.",
        Browse => "The folder for your clips. Click it to pick another one.",
        Storage => "RAM is best for most PCs. Drive needs less RAM, but writes to your drive all the time.",
        Startup => "Opens Aurora Vision with Windows and keeps a replay right away. With the switch below on, it waits for a game first.",
        Report => "Opens a page on GitHub where you can write what happened, and shows the log so you can add it. Needs a free account.",
        Log => "What Aurora Vision did and what went wrong, with the time. Good to add when you report a bug.",
        Discord => "Opens the Aurora Vision GitHub repository in your browser, where the source and every release are.",
        Donate => "Opens the MIT license of Aurora Vision in your browser.",
        Recorders => "Quits Medal, OBS and Overwolf (Outplayed), because two recorders at once cost more FPS. Finish your recordings in them first.",
        Auto => "Turns Aurora Vision on when a game opens, and off when it closes.",
        _ => return None,
    })
}

/// Where everything is in a window of this size.
#[derive(Clone, Copy)]
struct Layout {
    width: i32,
    height: i32,
    /// How far the clips are scrolled down.
    scroll: i32,
    /// Whether there is something to show under the settings: Save and Cancel, or an error.
    footer: bool,
    /// Whether it is the page with screenshots, whose name is longer.
    shots: bool,
    /// Where the ends of the clip that is being trimmed are, from 0 to 1.
    cut: (f32, f32),
}

impl Layout {
    fn right(self) -> i32 {
        self.width - MARGIN
    }

    /// The end of the space for clips.
    fn bottom(self) -> i32 {
        if self.footer { self.height - 60 } else { self.height }
    }

    fn area(self, item: Item) -> [i32; 4] {
        let (dx, dy) = (self.width - WIDTH, self.height - HEIGHT);
        if let TrimPlay | TrimStart | TrimStop | TrimSave | TrimBack = item {
            let (r, t) = (self.right(), self.trim_box()[3]);
            return match item {
                TrimPlay => self.trim_box(),
                TrimStart => [self.cut_at(self.cut.0) - 14, t + 40, self.cut_at(self.cut.0), t + 68],
                TrimStop => [self.cut_at(self.cut.1), t + 40, self.cut_at(self.cut.1) + 14, t + 68],
                TrimSave => [r - 100, t + 82, r, t + 114],
                _ => [r - 184, t + 82, r - 108, t + 114],
            };
        }
        if let Select | SelectAll | SelectStop | DeleteSelected = item {
            let (r, t) = (self.right(), self.height - 52);
            return match item {
                // Next to how many clips there are.
                Select => [r - 46, CLIPS_TOP - 24 - self.scroll, r, CLIPS_TOP - 4 - self.scroll],
                SelectAll => [r - 280, t, r - 200, t + 32],
                SelectStop => [r - 196, t, r - 140, t + 32],
                _ => [r - 132, t, r, t + 32],
            };
        }
        if let Play(n) | ForDiscord(n) | Delete(n) | DeleteCopy(n) | Trim(n) = item {
            let [l, t, r, b] = self.card(n);
            let icons = b - CAPTION + 9;
            return match item {
                Delete(_) => [r - 26, icons, r, icons + 28],
                ForDiscord(_) => [r - 54, icons, r - 28, icons + 28],
                Trim(_) => [r - 82, icons, r - 56, icons + 28],
                DeleteCopy(_) => [r - 110, icons, r - 84, icons + 28],
                _ => [l, t, r, b],
            };
        }
        let [l, t, r, b] = ITEMS.iter().find(|(i, ..)| *i == item).unwrap().2;
        match item {
            Page(_) => [l, t, r, b],
            Games if self.shots => [l + 58, t, r + dx, b],
            Save | Cancel => [l + dx, t + dy, r + dx, b + dy],
            // These get wider.
            Length | Bitrate | Monitor | PcDevice | MicDevice | MicVolume | PcVolume | OwnVolume | Browse | Games | DiscordVolume => [l, t, r + dx, b],
            _ => [l + dx, t, r + dx, b],
        }
    }

    /// Where the name of a setting is. Sliders have it above them.
    fn name_area(self, item: Item) -> [i32; 4] {
        let [l, t, r, b] = self.area(item);
        match item {
            // There is a note in between.
            Length => [l, t - 42, r - 80, t - 22],
            Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume => [l, t - 24, r - 80, t - 4],
            _ => [LEFT + INSET, t, l - 4, b],
        }
    }

    /// The picture of the clip that is being trimmed. What is under it needs the rest.
    fn trim_box(self) -> [i32; 4] {
        let height = ((self.right() - LEFT) * 9 / 16).min(self.bottom() - 68 - 124);
        [LEFT, 68, self.right(), 68 + height]
    }

    /// Where a part of the clip is on the line under its picture.
    fn cut_at(self, part: f32) -> i32 {
        let (l, r) = (LEFT + 8, self.right() - 8);
        l + (part * (r - l) as f32) as i32
    }

    fn columns(self) -> i32 {
        ((self.right() - LEFT + GAP) / (CARD + GAP)).max(1)
    }

    fn card_size(self) -> (i32, i32) {
        let width = (self.right() - LEFT + GAP) / self.columns() - GAP;
        (width, width * 9 / 16 + CAPTION)
    }

    /// A clip with its name under it.
    fn card(self, n: usize) -> [i32; 4] {
        let (width, height) = self.card_size();
        let (column, row) = (n as i32 % self.columns(), n as i32 / self.columns());
        let (l, t) = (LEFT + column * (width + GAP), CLIPS_TOP + row * (height + GAP) - self.scroll);
        [l, t, l + width, t + height]
    }

    fn max_scroll(self, clips: usize) -> i32 {
        let rows = (clips as i32 + self.columns() - 1) / self.columns();
        (CLIPS_TOP + rows * (self.card_size().1 + GAP) - self.bottom()).max(0)
    }

    /// Where the middle of a slider's knob can be: left and right end.
    fn track(self, item: Item) -> (i32, i32) {
        let [l, _, r, _] = self.area(item);
        (l + 7, r - 7)
    }
}

/// The settings being edited.
#[derive(Clone, PartialEq, Debug)]
struct Draft {
    config: Config,
    /// Ids and names, looked up when the page is opened.
    microphones: Vec<(String, String)>,
    outputs: Vec<(String, String)>,
    monitors: Vec<(String, String)>,
    /// The open games, which can be recorded alone.
    open: Vec<(String, String)>,
}

impl Draft {
    fn new(config: &Config) -> Self {
        Draft { config: config.clone(), microphones: Vec::new(), outputs: Vec::new(), monitors: Vec::new(), open: Vec::new() }
    }

    /// What a list has to choose from, as ids and names, and the id it is now. The one chosen in Windows has no id.
    fn choices(&self, item: Item) -> (Vec<(String, String)>, String) {
        let c = &self.config;
        // Their names are their ids.
        let named = |names: Vec<String>| (names.into_iter().map(|n| (n.clone(), n)).collect(), self.label(item));
        let (first, list, current) = match item {
            Quality => return named(QUALITIES.iter().chain(&CONSTANT).map(|q| q.1.into()).collect()),
            Resolution => {
                let all = sizes(screens::size(&c.monitor)).into_iter().map(size_name).chain([CUSTOM.into()]);
                let (all, now) = named(all.collect());
                let known = all.iter().any(|(id, _): &(String, String)| *id == now);
                return (all, if known { now } else { CUSTOM.into() });
            }
            MicFile => return named(SEPARATE.map(|s| s.1.into()).into()),
            Storage => return named(STORAGES.map(String::from).into()),
            DiscordFormat => return named(DISCORD_FORMATS.map(String::from).into()),
            PcSound => return named(PC_SOUNDS.map(String::from).into()),
            Rate => return (RATES.map(|n| (n.to_string(), format!("{n} FPS"))).into(), c.fps.to_string()),
            Monitor => {
                // With one monitor there is nothing to pick between them, unless it was picked before.
                let many = self.monitors.len() > 1;
                let all = [("", self.main_name()), (ACTIVE, PLAYING_ON), (GAME, ONLY_GAME)];
                let all = all.into_iter().filter(|(id, _)| many || *id != ACTIVE || c.monitor == ACTIVE).map(|(id, name)| (id.into(), name.into()));
                let monitors = self.monitors.iter().filter(|m| many || m.0 == c.monitor).cloned();
                // The chosen one stays on the list while it is closed. The title of a game can change, its file doesn't.
                let chosen = config::chosen(&c.monitor);
                let open = self.open.iter().filter(|g| chosen.is_none_or(|(file, _)| file != g.0));
                let one = chosen.map(|(file, name)| (file.to_string(), name.to_string())).into_iter().chain(open.cloned());
                let one = one.map(|(file, name)| (format!("game:{file}/{name}"), name));
                return (all.chain(one).chain(monitors).collect(), c.monitor.clone());
            }
            PcDevice => ("Windows default", &self.outputs, &c.output_device),
            _ => ("Windows default", &self.microphones, &c.mic_device),
        };
        let mut all = vec![(String::new(), first.to_string())];
        all.extend(list.iter().cloned());
        (all, current.clone())
    }

    fn main_name(&self) -> &'static str {
        if self.monitors.len() > 1 { "Main monitor" } else { "Whole screen" }
    }

    fn choose(&mut self, item: Item, id: &str) {
        match item {
            Rate => self.config.fps = id.parse().unwrap_or(self.config.fps),
            Quality => {
                self.config.quality = CONSTANT.iter().find(|q| q.1 == id).map_or(0, |q| q.0);
                self.config.bitrate_mbps = QUALITIES.iter().find(|q| q.1 == id).map_or(self.config.bitrate_mbps, |q| q.0);
            }
            MicFile => self.config.apart = SEPARATE.iter().find(|s| s.1 == id).map_or(self.config.apart, |s| s.0),
            Resolution => {
                let all = sizes(screens::size(&self.config.monitor));
                self.config.video_size = all.into_iter().find(|s| size_name(*s) == id).unwrap_or(self.config.video_size);
            }
            Storage => self.config.drive = id == STORAGES[1],
            DiscordFormat => self.config.discord_hevc = id == DISCORD_FORMATS[1],
            PcSound => set_pc_sound(&mut self.config, PC_SOUNDS.iter().position(|s| *s == id).unwrap_or(0)),
            Monitor => self.config.monitor = id.into(),
            PcDevice => self.config.output_device = id.into(),
            _ => self.config.mic_device = id.into(),
        }
    }

    /// Moves a value one step, for the arrow keys.
    fn step(&mut self, item: Item, up: bool) {
        if item == Monitor {
            let (all, now) = self.choices(item);
            let at = all.iter().position(|c| c.0 == now).unwrap_or(0);
            self.config.monitor = all[if up { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) }].0.clone();
            return;
        }
        let c = &mut self.config;
        let nudge = |value: u32, by: u32| if up { value + by } else { value.saturating_sub(by) };
        match item {
            Length => {
                c.replay_seconds = nudge(c.replay_seconds, 5).clamp(*config::SECONDS.start(), *config::SECONDS.end())
            }
            Bitrate => c.bitrate_mbps = nudge(c.bitrate_mbps, 1).clamp(*BITRATES.start(), *BITRATES.end()),
            Quality => (c.bitrate_mbps, c.quality) = (next(&QUALITIES.map(|q| q.0), c.bitrate_mbps, up), 0),
            Rate => c.fps = next(&RATES, c.fps, up),
            Resolution => c.video_size = next(&sizes(screens::size(&c.monitor)), c.video_size, up),
            // The game's own size has nothing to stretch.
            Stretch if c.video_size.is_some() => c.stretch = !c.stretch,
            Hevc => c.hevc = !c.hevc,
            Mouse => c.mouse = !c.mouse,
            DesktopFolder => c.desktop_folder = !c.desktop_folder,
            Storage => c.drive = up,
            DiscordFormat => c.discord_hevc = up,
            PcSound => {
                let at = next(&[0, 1, 2, 3], pc_sound(c), up);
                set_pc_sound(c, at);
            }
            Mic => c.mic = !c.mic,
            MicFile if c.mic => c.apart = SEPARATE[next(&[0, 1, 2], c.apart as usize, up)].0,
            Status if !status::APP.is_empty() => c.discord_status = !c.discord_status,
            Boost => c.boost = !c.boost,
            DiscordVolume if c.discord_heard() => {
                c.discord_volume = nudge(c.discord_volume, 5).clamp(*config::PC_VOLUMES.start(), *config::PC_VOLUMES.end())
            }
            OwnVolume => {
                c.own_volume = nudge(c.own_volume, 5).clamp(*config::OWN_VOLUMES.start(), *config::OWN_VOLUMES.end())
            }
            Startup => (c.autostart, c.autostart_on) = (!c.autostart, !c.auto_on_off),
            PcVolume if c.pc_sound => {
                c.pc_volume = nudge(c.pc_volume, 5).clamp(*config::PC_VOLUMES.start(), *config::PC_VOLUMES.end())
            }
            // A game turns it on, so it does not have to be on from the start.
            Auto => (c.auto_on_off, c.autostart_on) = (!c.auto_on_off, c.auto_on_off),
            PcDevice if c.pc_sound => c.output_device = next_device(&self.outputs, &c.output_device, up),
            MicDevice if c.mic => c.mic_device = next_device(&self.microphones, &c.mic_device, up),
            MicVolume if c.mic => {
                c.mic_volume = nudge(c.mic_volume, 5).clamp(*config::MIC_VOLUMES.start(), *config::MIC_VOLUMES.end())
            }
            _ => {}
        }
    }

    /// Sets a slider from a mouse position.
    fn slide(&mut self, item: Item, x: i32, (left, right): (i32, i32)) {
        let part = ((x - left) as f32 / (right - left) as f32).clamp(0.0, 1.0);
        let value = |r: std::ops::RangeInclusive<u32>| (*r.start() as f32 + part * (r.end() - r.start()) as f32).round() as u32;
        match item {
            Length => self.config.replay_seconds = value(config::SECONDS).next_multiple_of(5).min(*config::SECONDS.end()),
            Bitrate => self.config.bitrate_mbps = value(BITRATES),
            MicVolume if self.config.mic => self.config.mic_volume = value(config::MIC_VOLUMES) / 5 * 5,
            PcVolume if self.config.pc_sound => self.config.pc_volume = value(config::PC_VOLUMES) / 5 * 5,
            DiscordVolume if self.config.discord_heard() => self.config.discord_volume = value(config::PC_VOLUMES) / 5 * 5,
            OwnVolume => self.config.own_volume = value(config::OWN_VOLUMES) / 5 * 5,
            _ => {}
        }
    }

    /// Where the slider knob is, from 0 to 1.
    fn part(&self, item: Item) -> f32 {
        let (value, range) = match item {
            Length => (self.config.replay_seconds, config::SECONDS),
            MicVolume => (self.config.mic_volume, config::MIC_VOLUMES),
            PcVolume => (self.config.pc_volume, config::PC_VOLUMES),
            DiscordVolume => (self.config.discord_volume, config::PC_VOLUMES),
            OwnVolume => (self.config.own_volume, config::OWN_VOLUMES),
            _ => (self.config.bitrate_mbps, BITRATES),
        };
        (value - range.start()) as f32 / (range.end() - range.start()) as f32
    }

    fn label(&self, item: Item) -> String {
        let c = &self.config;
        match item {
            Length => format!("{}:{:02}", c.replay_seconds / 60, c.replay_seconds % 60),
            Bitrate => format!("{} Mbps", c.bitrate_mbps),
            PcDevice if c.output_device.is_empty() => "Windows default".into(),
            PcDevice => device_name(&self.outputs, &c.output_device),
            MicDevice if c.mic_device.is_empty() => "Windows default".into(),
            MicDevice => device_name(&self.microphones, &c.mic_device),
            Monitor if c.monitor.is_empty() => self.main_name().into(),
            Monitor if c.monitor == ACTIVE => PLAYING_ON.into(),
            Monitor if c.monitor == GAME => ONLY_GAME.into(),
            Monitor => config::chosen(&c.monitor).map_or_else(|| device_name(&self.monitors, &c.monitor), |(_, name)| name.into()),
            MicFile => SEPARATE[c.apart as usize].1.into(),
            DiscordVolume => format!("{}%", c.discord_volume),
            MicVolume => format!("{}%", c.mic_volume),
            PcVolume => format!("{}%", c.pc_volume),
            OwnVolume if c.own_volume == 0 => "Off".into(),
            OwnVolume => format!("{}%", c.own_volume),
            Quality if c.quality > 0 => CONSTANT.iter().find(|q| q.0 == c.quality).map_or(format!("Constant {}", c.quality), |q| q.1.into()),
            Quality => {
                QUALITIES.iter().find(|q| q.0 == c.bitrate_mbps).map_or("Custom", |q| q.1).into()
            }
            Rate => format!("{} FPS", c.fps),
            PcSound => PC_SOUNDS[pc_sound(c)].into(),
            Storage => STORAGES[c.drive as usize].into(),
            DiscordFormat => DISCORD_FORMATS[c.discord_hevc as usize].into(),
            Resolution => size_name(c.video_size),
            SaveKey => c.save_key.text.clone(),
            RecordKey => c.record_key.text.clone(),
            OnOffKey => c.on_off_key.text.clone(),
            DiscordKey => c.discord_key.text.clone(),
            MicKey => c.mic_key.text.clone(),
            ShotKey => c.shot_key.text.clone(),
            _ => String::new(),
        }
    }
}

/// The id of the next device in the list. The first choice, without an id, is the one chosen in Windows.
fn next_device(list: &[(String, String)], current: &str, up: bool) -> String {
    let at = list.iter().position(|d| d.0 == current).map_or(0, |n| n + 1);
    let at = if up { (at + 1).min(list.len()) } else { at.saturating_sub(1) };
    if at == 0 { String::new() } else { list[at - 1].0.clone() }
}

fn device_name(list: &[(String, String)], id: &str) -> String {
    list.iter().find(|d| d.0 == id).map_or("Not plugged in", |d| &d.1).into()
}

const PLAYING_ON: &str = "Monitor I'm playing on";
const ONLY_GAME: &str = "Only my game";

/// Which of the choices for the sound of the PC is set.
fn pc_sound(c: &Config) -> usize {
    match (c.pc_sound, c.game_only, c.discord_sound) {
        (false, ..) => 3,
        (_, false, _) => 0,
        (.., discord) => if discord { 1 } else { 2 },
    }
}

fn set_pc_sound(c: &mut Config, choice: usize) {
    (c.pc_sound, c.game_only, c.discord_sound) = (choice < 3, choice == 1 || choice == 2, choice == 1);
}

/// Splits "VALORANT 2026-12-28 08-36-38" into the game and a friendly time. None for a renamed clip.
fn name_and_time(name: &str, today: (i32, i32, i32)) -> Option<(&str, String)> {
    if let Some((name, _)) = name.split_once(trim::MARK) {
        // Only the day, because there is no room for more.
        return name_and_time(name, today).map(|(game, time)| (game, format!("Trimmed  {}", time.split([',']).next().unwrap().split("  ").next().unwrap())));
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = name.rsplitn(3, ' ');
    let (time, date, game) = (parts.next()?, parts.next()?, parts.next()?);
    let numbers = |s: &str| s.split('-').map(|n| n.parse::<i32>().ok()).collect::<Option<Vec<_>>>();
    let [year, month, day] = numbers(date)?[..] else { return None };
    let [hour, minute, _] = numbers(time)?[..] else { return None };
    let name = MONTHS.get(usize::try_from(month - 1).ok()?)?;
    let day = match days(today) - days((year, month, day)) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if year == today.0 => format!("{name} {day}"),
        _ => format!("{name} {day}, {year}"),
    };
    Some((game, format!("{day}  {hour:02}:{minute:02}")))
}

/// The game of a clip has a folder of its own in the folder for clips.
fn game_of(clip: &Path, folder: &Path) -> Option<String> {
    let game = clip.strip_prefix(folder).ok()?.parent()?.to_string_lossy().into_owned();
    (!game.is_empty()).then_some(game)
}

/// The size of a file, counted like Windows does in its folders.
fn file_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1048576.0;
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{} MB", mb.ceil()) }
}

/// Counts days, so two dates can be compared.
fn days((year, month, day): (i32, i32, i32)) -> i32 {
    // Years start in March here, so a leap day is the last one.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day
}

/// The usual sizes, and for a very wide screen also its own shape at two of them.
fn sizes((width, height): (u32, u32)) -> Vec<Option<(u32, u32)>> {
    let mut all = SIZES.to_vec();
    if width > height * 2 {
        let wide = [1080, 1440].map(|h| (width * h / height & !1, h));
        all.extend(wide.into_iter().filter(|s| s.0 <= 4096).map(Some));
        all.sort();
    }
    all
}

fn size_name(size: Option<(u32, u32)>) -> String {
    match size {
        None => "In-game".into(),
        Some((3840, 2160)) => "4K".into(),
        size @ Some((_, h)) if SIZES.contains(&size) => format!("{h}p"),
        Some((w, h)) if w > h * 2 => format!("{h}p wide"),
        Some((w, h)) => format!("{w} x {h}"),
    }
}

/// The nearest listed value above or below. Stays put at the ends.
fn next<T: PartialOrd + Copy>(list: &[T], current: T, up: bool) -> T {
    let found = if up { list.iter().find(|v| **v > current) } else { list.iter().rev().find(|v| **v < current) };
    found.copied().unwrap_or(current)
}

/// A picture of a clip, freed when it is no longer near the visible ones.
pub struct Picture(pub HBITMAP);

// A bitmap can be used from any thread, one at a time.
unsafe impl Send for Picture {}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// Clips with their pictures. None is one that is still being made.
type Pictures = Arc<Mutex<Vec<(PathBuf, Option<Picture>)>>>;

/// Windows makes the picture, the same one as in its folders.
fn picture(clip: &Path, dpi: i32) -> Result<Picture> {
    let size = SIZE { cx: PICTURE.0 * dpi / 96, cy: PICTURE.1 * dpi / 96 };
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(clip), None)?;
        item.GetImage(size, SIIGBF_THUMBNAILONLY).map(Picture)
    }
}

/// A moment in a clip, like 1:05.2.
fn moment(time: i64) -> String {
    let tenths = time / 1_000_000;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// How far the user is with getting a new version.
#[derive(Clone, PartialEq)]
enum News {
    Unknown,
    Looking,
    Newest,
    Ready(Release),
    Fetching,
}

/// Whether a pixel of a box is not cut off by its round corners.
fn inside(area: &RECT, radius: i32, x: i32, y: i32) -> bool {
    // How far it is from the straight parts of the edges.
    let dx = (area.left + radius - x).max(x + 1 - area.right + radius).max(0);
    let dy = (area.top + radius - y).max(y + 1 - area.bottom + radius).max(0);
    dx * dx + dy * dy <= radius * radius
}

/// The scale, or a smaller one when the window would not fit on the screen.
fn fitting(dpi: i32, desk: &RECT) -> i32 {
    dpi.min((desk.bottom - desk.top) * 96 / HEIGHT).min((desk.right - desk.left) * 96 / WIDTH)
}

fn make_fonts(dpi: i32) -> [HFONT; 5] {
    [(18, 600, "Segoe UI"), (15, 400, "Segoe UI"), (13, 400, "Segoe UI"), (19, 600, "Segoe UI"), (18, 400, "Segoe MDL2 Assets")].map(|(size, weight, face)| {
        let mut f = LOGFONTW { lfHeight: -size * dpi / 96, lfWeight: weight, ..Default::default() };
        // ClearType gives thin icons coloured edges.
        f.lfQuality = if face == "Segoe UI" { CLEARTYPE_QUALITY } else { ANTIALIASED_QUALITY };
        for (to, from) in f.lfFaceName.iter_mut().zip(face.encode_utf16()) {
            *to = from;
        }
        unsafe { CreateFontIndirectW(&f) }
    })
}

/// How far closing other recorders is.
#[derive(Clone, Copy, PartialEq, Default)]
enum Closing {
    #[default]
    No,
    Asked,
    /// Those that only hid were ended.
    Ended,
    /// OBS is still open. It stays open to ask about a recording or stream.
    ObsStays,
    /// OBS was ended too.
    ObsEnded,
}

struct Form {
    window: HWND,
    /// The size of the video while the user types it.
    typed: RefCell<Option<String>>,
    /// The scale of the monitor it is on.
    dpi: Cell<i32>,
    /// The size in pixels.
    size: Cell<(i32, i32)>,
    scroll: Cell<i32>,
    /// What the mouse is on.
    hover: Cell<Option<Item>>,
    /// The setting whose name the mouse is on, and whether it has been there long enough to explain it.
    resting: Cell<(Option<Item>, bool)>,
    gdi_plus: usize,
    /// The blur behind the window shows through its background. Off in Aurora Vision.
    glass: bool,
    /// How far the page has faded in, from 0 to 1.
    fade: Cell<f32>,
    /// How far a hover or switch has moved, from 0 to 1.
    hover_mix: Cell<f32>,
    /// The switch that was clicked last, and its new state.
    toggled: Cell<Option<(Item, bool)>>,
    fonts: Cell<[HFONT; 5]>,
    /// The group that is open.
    page: Cell<usize>,
    file: PathBuf,
    /// What is saved now.
    original: RefCell<Config>,
    draft: RefCell<Draft>,
    /// Shown in red at the bottom.
    error: RefCell<String>,
    focus: Cell<Option<Item>>,
    /// The focus outline shows only for people using the keyboard.
    keyboard: Cell<bool>,
    dragging: Cell<Option<Item>>,
    /// The hotkey box waiting for a key press.
    listening: Cell<Option<Item>>,
    /// The newest clips, looked up when their page is opened.
    clips: RefCell<Vec<PathBuf>>,
    pictures: Pictures,
    /// The clip that is being cut shorter.
    trim: RefCell<Option<Trimmer>>,
    /// How far beside the end of the clip the mouse took it.
    grab: Cell<i32>,
    /// The clip whose delete button was clicked once.
    deleting: Cell<Option<usize>>,
    /// The clips that are chosen, while several are.
    chosen: RefCell<Option<Vec<PathBuf>>>,
    /// Delete was pressed once for them.
    sure: Cell<bool>,
    /// How big every clip is, in bytes.
    clip_sizes: RefCell<Vec<u64>>,
    /// The games that have clips, and the one whose clips are shown. Empty for all of them.
    games: RefCell<Vec<String>>,
    game: RefCell<String>,
    /// Whether the recorded monitor shows HDR.
    hdr: Cell<bool>,
    /// Which clips have a Discord copy.
    copies: RefCell<Vec<bool>>,
    others: RefCell<Others>,
    closing: Cell<Closing>,
    /// Changed by the thread that downloads, with what went wrong.
    news: Arc<Mutex<(News, String)>>,
    on_active: Box<dyn Fn(bool)>,
    on_done: Box<dyn Fn(bool)>,
}

thread_local! {
    // Shared out as Rc, because the folder picker delivers more messages to this window while open.
    static FORM: RefCell<Option<Rc<Form>>> = const { RefCell::new(None) };
}

fn form() -> Option<Rc<Form>> {
    FORM.with_borrow(|f| f.clone())
}

/// Shows the window. `on_active` tells whether the user is in it, and `on_done` is called with
/// true when new settings were saved, and with false when the window closed.
pub fn open(
    file: &Path,
    config: &Config,
    on_active: impl Fn(bool) + 'static,
    on_done: impl Fn(bool) + 'static,
) -> Result<()> {
    if let Some(f) = form() {
        unsafe {
            if IsIconic(f.window).as_bool() {
                let _ = ShowWindow(f.window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(f.window);
        }
        return Ok(());
    }
    unsafe {
        // Shrinks to fit between the taskbar and the top of a small laptop screen.
        let mut desk = RECT::default();
        let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut desk as *mut _ as _), flags)?;
        let dpi = fitting(screens::dpi(screens::main()), &desk);
        // From the file, because the size may have changed since the app read it.
        let size = config::load(file, false).map_or((WIDTH as u32, HEIGHT as u32), |c| c.window_size);
        let width = (size.0.min(9999) as i32 * dpi / 96).clamp(MIN.0 * dpi / 96, desk.right - desk.left);
        let height = (size.1.min(9999) as i32 * dpi / 96).clamp(MIN.1 * dpi / 96, desk.bottom - desk.top);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        // Fails harmlessly when it is already registered.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hIcon: LoadIconW(Some(instance), windows::core::PCWSTR(1 as _))?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("AuroraVisionSettings"),
            ..Default::default()
        });
        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("AuroraVisionSettings"),
            w!("Aurora Vision"),
            // Windows only resizes a window with a thick frame. WM_NCCALCSIZE hides the frame.
            WS_POPUP | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
            (desk.left + desk.right - width) / 2,
            (desk.top + desk.bottom - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?;
        let glass = crate::glass::enable(window);

        let mut gdi_plus = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        GdiplusStartup(&mut gdi_plus, &input, std::ptr::null_mut());

        FORM.set(Some(Rc::new(Form {
            window,
            dpi: Cell::new(dpi),
            size: Cell::new((width, height)),
            scroll: Cell::new(0),
            hover: Cell::new(None),
            resting: Cell::default(),
            gdi_plus,
            glass,
            fade: Cell::new(1.0),
            hover_mix: Cell::new(1.0),
            toggled: Cell::new(None),
            fonts: Cell::new(make_fonts(dpi)),
            page: Cell::new(RECORDING),
            file: file.into(),
            original: RefCell::new(config.clone()),
            draft: RefCell::new(Draft::new(config)),
            error: RefCell::default(),
            focus: Cell::new(None),
            keyboard: Cell::new(false),
            dragging: Cell::new(None),
            typed: RefCell::new(None),
            listening: Cell::new(None),
            clips: RefCell::default(),
            pictures: Pictures::default(),
            trim: RefCell::default(),
            grab: Cell::new(0),
            deleting: Cell::new(None),
            chosen: RefCell::default(),
            sure: Cell::new(false),
            clip_sizes: RefCell::default(),
            games: RefCell::default(),
            game: RefCell::default(),
            hdr: Cell::default(),
            copies: RefCell::new(Vec::new()),
            others: RefCell::default(),
            closing: Cell::default(),
            news: Arc::new(Mutex::new((News::Unknown, String::new()))),
            on_active: Box::new(on_active),
            on_done: Box::new(on_done),
        })));
        if let Some(f) = form() {
            f.look_for_monitors();
        }
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

/// Goes to the update button and looks for the new version, when the window is open.
pub fn show_update() {
    if let Some(f) = form() {
        f.page.set(APP);
        f.look_for_others();
        // A version that was found already waits for the user's click.
        if !matches!(f.news.lock().unwrap().0, News::Ready(_)) {
            f.update();
        }
        f.redraw();
    }
}

/// Whether the user is in the settings.
pub fn is_active() -> bool {
    form().is_some_and(|f| f.window == unsafe { GetForegroundWindow() })
}

fn color(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16)
}

const CENTER: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

/// Draws one frame of the window.
struct Painter<'a> {
    form: &'a Form,
    at: Layout,
    dc: HDC,
    graphics: *mut GpGraphics,
}

impl Painter<'_> {
    fn px(&self, n: i32) -> i32 {
        n * self.form.dpi.get() / 96
    }

    fn fill(&self, [l, t, r, b]: [i32; 4], rgb: u32) {
        let rect = RECT { left: self.px(l), top: self.px(t), right: self.px(r), bottom: self.px(b) };
        unsafe {
            let brush = CreateSolidBrush(color(rgb));
            FillRect(self.dc, &rect, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// The outline of a box with round corners.
    fn round_path(&self, [l, t, r, b]: [i32; 4], radius: i32) -> *mut GpPath {
        let [l, t, r, b] = [l, t, r, b].map(|n| self.px(n) as f32);
        let d = (self.px(radius) * 2) as f32;
        let mut path = std::ptr::null_mut();
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut path);
            for (x, y, start) in [(l, t, 180.0), (r - d, t, 270.0), (r - d, b - d, 0.0), (l, b - d, 90.0)] {
                GdipAddPathArc(path, x, y, d, d, start, 90.0);
            }
            GdipClosePathFigure(path);
        }
        path
    }

    /// A box with round corners, filled or as an outline.
    fn round(&self, area: [i32; 4], radius: i32, rgb: u32, filled: bool) {
        let path = self.round_path(area, radius);
        unsafe {
            if filled {
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(0xFF000000 | rgb, &mut brush);
                GdipFillPath(self.graphics, brush as _, path);
                GdipDeleteBrush(brush as _);
            } else {
                let mut pen = std::ptr::null_mut();
                GdipCreatePen1(0xFF000000 | rgb, 1.6 * self.form.dpi.get() as f32 / 96.0, UnitPixel, &mut pen);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    /// A box with round corners, filled from one color at its left to another at its right.
    fn soft(&self, area @ [l, _, r, _]: [i32; 4], radius: i32, (left, right): (u32, u32)) {
        // A bit wider than the box, or its first column gets the last color.
        let [from, to] = [self.px(l) - 1, self.px(r) + 1].map(|x| PointF { X: x as f32, Y: 0.0 });
        let path = self.round_path(area, radius);
        unsafe {
            let mut brush = std::ptr::null_mut();
            GdipCreateLineBrush(&from, &to, 0xFF000000 | left, 0xFF000000 | right, WrapModeTileFlipXY, &mut brush);
            GdipFillPath(self.graphics, brush as _, path);
            GdipDeleteBrush(brush as _);
            GdipDeletePath(path);
        }
    }

    fn text(&self, text: &str, [l, t, r, b]: [i32; 4], font: usize, rgb: u32, format: DRAW_TEXT_FORMAT) {
        let mut rect = RECT { left: self.px(l), top: self.px(t), right: self.px(r), bottom: self.px(b) };
        let mut text: Vec<u16> = text.encode_utf16().collect();
        // Only a part of the window may be drawn again.
        if text.is_empty() || !unsafe { RectVisible(self.dc, &rect) }.as_bool() {
            return;
        }
        unsafe {
            if self.form.glass && font != ICON {
                return crate::glass::text(self.dc, self.form.fonts.get()[font], &mut text, rect, (rgb, rgb), format | DT_NOPREFIX);
            }
            SelectObject(self.dc, self.form.fonts.get()[font].into());
            SetTextColor(self.dc, color(rgb));
            DrawTextW(self.dc, &mut text, &mut rect, format | DT_NOPREFIX);
        }
    }

    /// Smooth filled circle.
    fn circle(&self, x: i32, y: i32, radius: i32, rgb: u32) {
        let (x, y, r) = (self.px(x) as f32, self.px(y) as f32, self.px(radius) as f32);
        unsafe {
            let mut brush = std::ptr::null_mut();
            GdipCreateSolidFill(0xFF000000 | rgb, &mut brush);
            GdipFillEllipse(self.graphics, brush as _, x - r, y - r, r * 2.0, r * 2.0);
            GdipDeleteBrush(brush as _);
        }
    }

    /// Smooth connected lines.
    fn lines(&self, points: &[(i32, i32)], rgb: u32) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(0xFF000000 | rgb, 1.6 * self.form.dpi.get() as f32 / 96.0, UnitPixel, &mut pen);
            for p in points.windows(2) {
                let [a, b] = [p[0], p[1]].map(|(x, y)| (self.px(x) as f32, self.px(y) as f32));
                GdipDrawLine(self.graphics, pen, a.0, a.1, b.0, b.1);
            }
            GdipDeletePen(pen);
        }
    }

    /// The logo and the name.
    fn title(&self) {
        const LOGO: i32 = 26;
        const START: i32 = 19;
        let left = START + LOGO + 10;
        if let Ok(icon) = crate::load_icon(5, self.px(LOGO)) {
            let (x, y, size) = (self.px(START), self.px((HEADER_HEIGHT - LOGO) / 2), self.px(LOGO));
            let _ = unsafe { DrawIconEx(self.dc, x, y, icon, size, size, 0, None, DI_NORMAL) };
            let _ = unsafe { DestroyIcon(icon) };
        }
        self.text("Aurora Vision", [left, 0, 300, HEADER_HEIGHT], TITLE, WHITE, DT_VCENTER | DT_SINGLELINE);
    }

    fn hover(&self, item: Item) -> bool {
        self.form.hover.get() == Some(item)
    }

    fn name(&self, item: Item, name: &str, rgb: u32) {
        self.text(name, self.at.name_area(item), PLAIN, rgb, DT_VCENTER | DT_SINGLELINE);
    }

    /// A name and value with a slider under them, and maybe a small note with its color in between.
    fn slider(&self, item: Item, name: &str, draft: &Draft, note: Option<(&str, u32)>) {
        let [l, t, r, b] = self.at.area(item);
        let usable = match item {
            MicVolume => draft.config.mic,
            PcVolume => draft.config.pc_sound,
            DiscordVolume => draft.config.discord_heard(),
            _ => true,
        };
        let (rgb, knob_rgb) = if usable { (TEXT, WHITE) } else { (DIM, DIM) };
        let name_area @ [_, top, ..] = self.at.name_area(item);
        self.text(name, name_area, PLAIN, rgb, DT_LEFT);
        self.text(&draft.label(item), [r - 80, top, r, top + 20], PLAIN, rgb, DT_RIGHT);
        if let Some((note, rgb)) = note {
            self.text(note, [l, top + 20, r, top + 38], SMALL, rgb, DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        let _ = knob_rgb;
        let y = (t + b) / 2;
        let (left, right) = self.at.track(item);
        let knob = left + (draft.part(item) * (right - left) as f32) as i32;
        self.round([l, y - 2, r, y + 3], 2, TRACK, true);
        if usable {
            self.round([l, y - 2, knob.max(l + 3), y + 3], 2, SOFT.0, true);
        }
        if usable && self.hover(item) {
            self.circle(knob, y, 9, 0x5A5A60);
        }
        self.circle(knob, y, if usable { 7 } else { 6 }, if usable { WHITE } else { DIM });
    }

    fn group_title(&self, title: &str, top: i32) {
        self.text(title, [LEFT + 2, top - 24, self.at.right(), top - 4], SMALL, DIM, DT_VCENTER | DT_SINGLELINE);
    }

    /// Opens a list of choices.
    fn dropdown(&self, item: Item, name: &str, usable: bool, draft: &Draft) {
        self.name(item, name, if usable { TEXT } else { DIM });
        self.dropdown_value(item, &draft.label(item), usable);
    }

    fn dropdown_value(&self, item: Item, value: &str, usable: bool) {
        let [l, t, r, b] = self.at.area(item);
        if let (Resolution, Some(typed)) = (item, &*self.form.typed.borrow()) {
            self.round([l, t + 1, r, b - 1], 6, ACCENT, false);
            let (text, rgb) = if typed.is_empty() { ("like 1440x1080".into(), DIM) } else { (format!("{typed}|"), WHITE) };
            return self.text(&text, [l, t, r - 8, b], PLAIN, rgb, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
        let rgb = if !usable { DIM } else if self.hover(item) { WHITE } else { TEXT };
        if usable && self.hover(item) {
            self.round([l - 8, t + 2, r + 2, b - 2], 8, SELECTED, true);
        }
        self.text(value, [l, t, r - 20, b], PLAIN, rgb, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let y = (t + b) / 2;
        self.lines(&[(r - 10, y - 1), (r - 6, y + 3), (r - 2, y - 1)], if !usable { TRACK } else if self.hover(item) { WHITE } else { DIM });
    }

    fn switch(&self, item: Item, name: &str, usable: bool, on: bool) {
        let [l, t, r, b] = self.at.area(item);
        self.name(item, name, if usable { TEXT } else { DIM });
        let y = (t + b) / 2;
        // The switch that was clicked last slides over for a moment.
        let part = match self.form.toggled.get() {
            Some((last, target)) if last == item && self.form.hover_mix.get() < 1.0 => {
                let eased = ease(self.form.hover_mix.get());
                if target { eased } else { 1.0 - eased }
            }
            _ => if on { 1.0 } else { 0.0 },
        };
        let lit = blend(TRACK, 0xE8E8EA, part);
        if usable && self.hover(item) {
            self.round([l - 2, y - 11, r + 2, y + 11], 11, 0x3A3A40, true);
        }
        self.round([l, y - 9, r, y + 9], 9, lit, true);
        let knob = (l + 9) as f32 + part * (r - l - 18) as f32;
        let rgb = if !usable { BACK } else if part > 0.5 { ON_PRIMARY } else { DIM };
        self.circle(knob.round() as i32, y, 6, rgb);
    }

    /// A folder, or a button with a hotkey or what it does.
    fn link(&self, item: Item, name: &str, value: &str) {
        self.name(item, name, TEXT);
        let listening = self.form.listening.get() == Some(item);
        let is_key = matches!(item, SaveKey | RecordKey | OnOffKey | DiscordKey | MicKey | ShotKey);
        let _ = is_key;
        let (value, rgb) = if listening { ("Press the new keys", DIM) } else { (value, if self.hover(item) { WHITE } else { TEXT }) };
        if item == Browse {
            self.text(value, self.at.area(item), PLAIN, if self.hover(item) { WHITE } else { TEXT }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS);
        } else {
            let [l, t, r, b] = self.at.area(item);
            let hover = self.hover(item);
            if hover {
                self.round([l, t + 1, r, b - 1], 9, SELECTED, true);
            }
            self.round([l, t + 1, r, b - 1], 9, if listening { WHITE } else if hover { 0x6A6A70 } else { TRACK }, false);
            self.text(value, self.at.area(item), PLAIN, rgb, CENTER);
        }
    }

    /// The button that quits other recorders. The note at its name tells which one runs.
    fn recorders(&self) {
        const NAME: &str = "Maximum performance";
        let button = match self.form.closing.get() {
            Closing::No => "Optimize",
            Closing::ObsStays => "Quit OBS anyway",
            _ => "Closing...",
        };
        if *self.form.others.borrow() != Others::Nobody {
            return self.link(Recorders, NAME, button);
        }
        self.name(Recorders, NAME, TEXT);
        let area @ [l, t, r, b] = self.at.area(Recorders);
        self.round([l, t + 1, r, b - 1], 9, TRACK, false);
        self.text("Optimized", area, PLAIN, DIM, CENTER);
    }

    /// This version, and what can be done to get a newer one.
    fn update(&self) {
        self.name(Update, &format!("Version {}", update::VERSION), TEXT);
        let (news, problem) = self.form.news.lock().unwrap().clone();
        let (text, usable) = match &news {
            News::Unknown => ("Check for updates".into(), true),
            News::Looking => ("Checking...".into(), false),
            News::Newest => ("This is the newest".into(), false),
            News::Ready(r) => (format!("Update to {}", r.version), true),
            News::Fetching => ("Updating...".into(), false),
        };
        let area @ [l, t, r, b] = self.at.area(Update);
        let (hover, button) = (usable && self.hover(Update), [l, t + 1, r, b - 1]);
        if matches!(news, News::Ready(_)) {
            self.soft(button, 9, if hover { BRIGHT } else { SOFT });
            self.text(&text, area, PLAIN, ON_PRIMARY, CENTER);
        } else {
            let hover = usable && self.hover(Update);
            if hover {
                self.round(button, 9, SELECTED, true);
            }
            self.round(button, 9, if hover { 0x6A6A70 } else { TRACK }, false);
            self.text(&text, area, PLAIN, if usable { TEXT } else { DIM }, CENTER);
        }
        if !problem.is_empty() {
            self.text(&problem, [LEFT + 2, t + 40, r, t + 76], SMALL, ERROR, DT_WORDBREAK | DT_END_ELLIPSIS);
        }
    }

    /// The picture of a clip, or an empty box until there is one.
    fn picture(&self, clip: &Path, area: [i32; 4]) {
        self.round(area, 10, GROUP, true);
        let pictures = self.form.pictures.lock().unwrap();
        if let Some((_, Some(picture))) = pictures.iter().find(|p| p.0 == clip) {
            // What does not fit is cut off at both sides, because not every video is 16:9.
            self.image(picture, area);
        }
    }

    /// A whole picture in a box with round corners. In a big window this takes 5 ms and `image` 58, too slow while dragging.
    fn still(&self, picture: &Picture, area: [i32; 4]) {
        let [l, t, r, b] = area.map(|n| self.px(n));
        unsafe {
            let mut size = BITMAP::default();
            GetObjectW(picture.0.into(), size_of::<BITMAP>() as i32, Some(&mut size as *mut _ as _));
            let scale = ((r - l) as f32 / size.bmWidth as f32).min((b - t) as f32 / size.bmHeight as f32);
            let [width, height] = [size.bmWidth, size.bmHeight].map(|n| (n as f32 * scale).round() as i32);
            let round = CreateRoundRectRgn(l, t, r + 1, b + 1, self.px(14), self.px(14));
            let from = CreateCompatibleDC(Some(self.dc));
            let old = SelectObject(from, picture.0.into());
            let before = SaveDC(self.dc);
            ExtSelectClipRgn(self.dc, Some(round), RGN_AND);
            SetStretchBltMode(self.dc, HALFTONE);
            let _ = StretchBlt(self.dc, (l + r - width) / 2, (t + b - height) / 2, width, height, Some(from), 0, 0, size.bmWidth, size.bmHeight, SRCCOPY);
            let _ = RestoreDC(self.dc, before);
            SelectObject(from, old);
            let _ = DeleteDC(from);
            let _ = DeleteObject(round.into());
        }
    }

    /// A picture that fills a box with round corners.
    fn image(&self, picture: &Picture, area: [i32; 4]) {
        unsafe {
            let mut size = BITMAP::default();
            GetObjectW(picture.0.into(), size_of::<BITMAP>() as i32, Some(&mut size as *mut _ as _));
            let [l, t, r, b] = area.map(|n| self.px(n) as f32);
            let (width, height) = (size.bmWidth as f32, size.bmHeight as f32);
            let scale = ((r - l) / width).max((b - t) / height);
            let (x, y) = (l + (r - l - width * scale) / 2.0, t + (b - t - height * scale) / 2.0);
            // Made smaller by GDI first, because GDI+ takes much longer for it.
            let (x, y) = (x.floor(), y.floor());
            let (wide, high) = ((width * scale).ceil() as i32 + 1, (height * scale).ceil() as i32 + 1);
            let (from, to) = (CreateCompatibleDC(Some(self.dc)), CreateCompatibleDC(Some(self.dc)));
            let small = CreateCompatibleBitmap(self.dc, wide, high);
            let old = (SelectObject(from, picture.0.into()), SelectObject(to, small.into()));
            SetStretchBltMode(to, HALFTONE);
            let _ = StretchBlt(to, 0, 0, wide, high, Some(from), 0, 0, size.bmWidth, size.bmHeight, SRCCOPY);
            SelectObject(from, old.0);
            SelectObject(to, old.1);
            let _ = DeleteDC(from);
            let _ = DeleteDC(to);
            let (mut image, mut brush) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateBitmapFromHBITMAP(small, HPALETTE::default(), &mut image);
            GdipCreateTexture(image as _, WrapModeClamp, &mut brush);
            GdipTranslateTextureTransform(brush, x, y, MatrixOrderPrepend);
            let path = self.round_path(area, 7);
            GdipSetInterpolationMode(self.graphics, InterpolationModeNearestNeighbor);
            GdipFillPath(self.graphics, brush as _, path);
            GdipSetInterpolationMode(self.graphics, InterpolationModeHighQualityBicubic);
            let _ = DeleteObject(small.into());
            GdipDeletePath(path);
            GdipDeleteBrush(brush as _);
            GdipDisposeImage(image as _);
        }
    }

    /// The clip that is being cut shorter: the picture at the end that was moved last, and both ends on a line.
    fn trimming(&self, trimmer: &Trimmer) {
        let area @ [l, t, r, b] = self.at.trim_box();
        let view = trimmer.view.lock().unwrap();
        self.round(area, 10, SIDE, true);
        if let Some(picture) = &view.picture {
            self.still(picture, area);
            if !view.playing && view.video.is_none() && !view.held && !view.unplayable {
                self.play_sign((l + r) / 2, (t + b) / 2, self.hover(TrimPlay));
            }
        } else {
            let text = match () {
                _ if view.failed => "This clip can't be opened. It may still be recording.",
                _ if view.blind && !crate::encoder::opens_hevc() => "Windows can't show HEVC videos on this PC, but you can trim it.",
                _ if view.blind => "Windows can't show this video, but you can trim it.",
                _ => "Opening the clip",
            };
            self.text(text, [l + INSET, t, r - INSET, b], PLAIN, DIM, CENTER);
        }
        let usable = view.length > trim::SHORTEST;
        let (from, to) = (self.at.cut_at(self.at.cut.0), self.at.cut_at(self.at.cut.1));
        if usable {
            let line = DT_VCENTER | DT_SINGLELINE;
            self.text(&moment(view.start), [l, b + 12, r, b + 32], PLAIN, TEXT, line);
            self.text(&moment(view.stop), [l, b + 12, r, b + 32], PLAIN, TEXT, line | DT_RIGHT);
            let length = view.stop - view.start;
            let size = file_size((trimmer.bytes as f64 * length as f64 / view.length as f64) as u64);
            self.text(&format!("{} long, about {size}", moment(length)), [l, b + 12, r, b + 32], SMALL, DIM, line | DT_CENTER);
        }
        let y = b + 54;
        self.fill([l + 8, y - 1, r - 8, y + 2], TRACK);
        if usable {
            self.round([from, y - 2, to, y + 3], 2, 0xE8E8EA, true);
            for (item, x) in [(TrimStart, from - 7), (TrimStop, to)] {
                let held = self.hover(item) || self.form.dragging.get() == Some(item);
                let grow = held as i32;
                self.round([x - grow, y - 11 - grow, x + 7 + grow, y + 11 + grow], 4, if held { WHITE } else { 0xD8D8DC }, true);
            }
            if let Some(at) = view.at {
                let x = self.at.cut_at(at as f32 / view.length as f32);
                self.fill([x - 1, y - 7, x + 1, y + 8], WHITE);
            }
            if view.unplayable {
                self.text("Windows can't play this clip.", [l, b + 82, self.at.area(TrimBack)[0] - 4, b + 114], SMALL, DIM, DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
        self.text("Back", self.at.area(TrimBack), PLAIN, if self.hover(TrimBack) { DIM } else { WHITE }, CENTER);
        let save = self.at.area(TrimSave);
        if view.start > 0 || view.stop < view.length {
            self.soft(save, 9, if self.hover(TrimSave) { BRIGHT } else { SOFT });
            self.text("Save clip", save, PLAIN, ON_PRIMARY, CENTER);
        } else {
            self.round(save, 9, GROUP, true);
            self.text("Save clip", save, PLAIN, DIM, CENTER);
        }
    }

    /// A triangle on a dark disc, over the picture.
    fn play_sign(&self, x: i32, y: i32, hover: bool) {
        let scale = self.form.dpi.get() as f32 / 96.0;
        let (x, y) = (self.px(x) as f32, self.px(y) as f32);
        unsafe {
            let (mut disc, mut white) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateSolidFill(if hover { 0xC0000000 } else { 0x90000000 }, &mut disc);
            GdipCreateSolidFill(0xFF000000 | WHITE, &mut white);
            GdipFillEllipse(self.graphics, disc as _, x - 22.0 * scale, y - 22.0 * scale, 44.0 * scale, 44.0 * scale);
            // A bit to the right, or it looks off.
            let points = [(-6.0, -9.0), (10.0, 0.0), (-6.0, 9.0)].map(|(h, v)| PointF { X: x + h * scale, Y: y + v * scale });
            GdipFillPolygon(self.graphics, white as _, points.as_ptr(), 3, FillModeAlternate);
            GdipDeleteBrush(disc as _);
            GdipDeleteBrush(white as _);
        }
    }

    /// The clips or the screenshots.
    fn clips(&self, _draft: &Draft) {
        let shots = self.at.shots;
        let clips = self.form.clips.borrow();
        let chosen = self.form.chosen.borrow();
        let today = unsafe { GetLocalTime() };
        let today = (today.wYear as i32, today.wMonth as i32, today.wDay as i32);
        for (n, path) in clips.iter().enumerate() {
            let [l, t, r, b] = self.at.card(n);
            if b < 0 || t > self.at.bottom() {
                continue;
            }
            let below = b - CAPTION;
            self.picture(path, [l, t, r, below]);
            if let Some(bytes) = self.form.clip_sizes.borrow().get(n) {
                let text = file_size(*bytes);
                let area = [r - 14 - 7 * text.len() as i32, below - 24, r - 6, below - 6];
                self.round(area, 5, SIDE, true);
                self.text(&text, area, SMALL, TEXT, CENTER);
            }
            if let Some(chosen) = &*chosen {
                let (x, y, on) = (l + 17, t + 17, chosen.contains(path));
                self.circle(x, y, 10, if on || self.hover(Play(n)) { WHITE } else { DIM });
                self.circle(x, y, 9, SIDE);
                if on {
                    self.round([l, t, r, below], 10, WHITE, false);
                    self.lines(&[(x - 4, y), (x - 1, y + 3), (x + 4, y - 3)], WHITE);
                }
            } else if !shots && self.hover(Play(n)) {
                let (x, y) = ((l + r) / 2, (t + below) / 2);
                self.circle(x, y, 17, SIDE);
                self.text("\u{E768}", [x - 16, y - 17, x + 18, y + 17], ICON, WHITE, CENTER);
            }
            let file = path.file_stem().unwrap_or_default().to_string_lossy();
            let (name, time) = name_and_time(&file, today).unwrap_or((&file, String::new()));
            // The small line also tells what the icon under the mouse does.
            let asking = self.form.deleting.get() == Some(n);
            let (copy, delete) = (self.hover(ForDiscord(n)), self.hover(Delete(n)));
            let cut = self.hover(Trim(n));
            let (has_copy, delete_copy) = (self.form.copies.borrow().get(n) == Some(&true), self.hover(DeleteCopy(n)));
            let (small, rgb) = match () {
                _ if asking => ("Delete forever?", ERROR),
                _ if cut => ("Trim", ACCENT),
                _ if delete => ("Delete", ERROR),
                _ if delete_copy => ("Delete copy", ERROR),
                _ if copy && has_copy => ("For Discord", ACCENT),
                _ if copy && shots => ("Copy", ACCENT),
                _ if copy => ("Copy for Discord", ACCENT),
                _ => (time.as_str(), DIM),
            };
            let line = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
            let end = if chosen.is_some() { r } else if shots { r - 58 } else if has_copy { r - 114 } else { r - 86 };
            self.text(name, [l, below + 5, end, below + 25], PLAIN, TEXT, line);
            self.text(small, [l, below + 25, end, below + 42], SMALL, rgb, line);
            if chosen.is_some() {
                continue;
            }
            if has_copy {
                // The copy icon with a small cross on its corner.
                let area = self.at.area(DeleteCopy(n));
                let rgb = if delete_copy { ERROR } else { DIM };
                self.clip_icon(DeleteCopy(n), rgb);
                let (x, y) = (area[2] - 7, area[3] - 8);
                self.circle(x, y, 6, BACK);
                self.lines(&[(x - 3, y - 3), (x + 3, y + 3)], rgb);
                self.lines(&[(x + 3, y - 3), (x - 3, y + 3)], rgb);
            }
            if !shots {
                self.clip_icon(Trim(n), if cut { ACCENT } else { DIM });
            }
            self.clip_icon(ForDiscord(n), if copy { ACCENT } else { DIM });
            self.clip_icon(Delete(n), if asking || delete { ERROR } else { DIM });
        }
        match clips.len() {
            0 => {}
            1 => self.group_title(if shots { "1 screenshot" } else { "1 clip" }, CLIPS_TOP - self.at.scroll),
            n => self.group_title(&format!("{n} {}", if shots { "screenshots" } else { "clips" }), CLIPS_TOP - self.at.scroll),
        }
        if chosen.is_none() && !clips.is_empty() {
            self.text("Select", self.at.area(Select), SMALL, if self.hover(Select) { WHITE } else { DIM }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
        // Clips scroll under the header and the buttons.
        self.fill([SIDE_WIDTH, 0, self.at.width + 1, HEADER_HEIGHT], BACK);
        self.fill([SIDE_WIDTH, self.at.bottom(), self.at.width + 1, self.at.height + 1], BACK);
        let max = self.at.max_scroll(clips.len());
        if max > 0 {
            let (top, space) = (HEADER_HEIGHT, self.at.bottom() - HEADER_HEIGHT - 6);
            let length = (space * space / (space + max)).max(24);
            let y = top + (space - length) * self.at.scroll / max;
            self.round([self.at.width - 9, y, self.at.width - 5, y + length], 2, TRACK, true);
        }
        if clips.is_empty() {
            let text = if shots { "No screenshots yet" } else { "No clips yet" };
            self.text(text, [LEFT, HEADER_HEIGHT, self.at.right(), self.at.bottom()], PLAIN, DIM, CENTER);
        }
        let rgb = if self.hover(Folder) { WHITE } else { ACCENT };
        self.text("Open folder", self.at.area(Folder), PLAIN, rgb, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        if self.form.can_filter() && chosen.is_none() {
            let game = self.form.game.borrow();
            self.dropdown_value(Games, if game.is_empty() { "All games" } else { &game }, true);
        }
    }

    /// A short white bar next to the page that is open.
    fn active_mark(&self, left: i32, top: i32) {
        self.round([left, top + 2, left + 3, top + 26], 2, WHITE, true);
    }

    /// The icon of a button under a clip, 18 wide and high. It is drawn on a grid of 24, like the icons of the pages.
    fn clip_icon(&self, item: Item, rgb: u32) {
        let [l, t, r, b] = self.at.area(item);
        let scale = 18.0 / 24.0 * self.form.dpi.get() as f32 / 96.0;
        let (left, top) = (self.px((l + r) / 2 - 9) as f32, self.px((t + b) / 2 - 9) as f32);
        unsafe {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(0xFF000000 | rgb, 1.7 * scale, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipSetPenLineJoin(pen, LineJoinRound);
            let lines = |points: &[(f32, f32)]| {
                let points: Vec<_> = points.iter().map(|(x, y)| PointF { X: left + x * scale, Y: top + y * scale }).collect();
                GdipDrawLines(self.graphics, pen, points.as_ptr(), points.len() as i32);
            };
            match item {
                // Scissors.
                Trim(_) => {
                    for y in [6.8, 17.2] {
                        GdipDrawEllipse(self.graphics, pen, left + 3.6 * scale, top + (y - 2.8) * scale, 5.6 * scale, 5.6 * scale);
                    }
                    lines(&[(8.7, 8.6), (20.0, 17.6)]);
                    lines(&[(8.7, 15.4), (20.0, 6.4)]);
                }
                Delete(_) => {
                    lines(&[(4.5, 7.0), (19.5, 7.0)]);
                    lines(&[(9.5, 7.0), (9.5, 4.0), (14.5, 4.0), (14.5, 7.0)]);
                    lines(&[(6.5, 7.0), (7.3, 20.0), (16.7, 20.0), (17.5, 7.0)]);
                }
                _ => {
                    let path = crate::popup::rounded(left + 9.0 * scale, top + 9.0 * scale, 11.0 * scale, 11.0 * scale, 2.8 * scale);
                    GdipDrawPath(self.graphics, pen, path);
                    GdipDeletePath(path);
                    lines(&[(5.6, 15.0), (4.6, 14.4), (4.0, 13.2), (4.0, 6.8), (4.8, 4.8), (6.8, 4.0), (13.2, 4.0), (14.4, 4.6), (15.0, 5.6)]);
                }
            }
            GdipDeletePen(pen);
        }
    }

    /// The icon of a page, 20 wide and high. It is drawn on a grid of 24.
    fn icon(&self, page: usize, left: i32, top: i32, rgb: u32) {
        let scale = 20.0 / 24.0 * self.form.dpi.get() as f32 / 96.0;
        let (left, top) = (self.px(left) as f32, self.px(top) as f32);
        unsafe {
            let (mut pen, mut brush) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreatePen1(0xFF000000 | rgb, 1.7 * scale, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipCreateSolidFill(0xFF000000 | rgb, &mut brush);
            let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
                GdipDrawLine(self.graphics, pen, left + x1 * scale, top + y1 * scale, left + x2 * scale, top + y2 * scale);
            };
            let circle = |x: f32, y: f32, radius: f32| {
                GdipDrawEllipse(self.graphics, pen, left + (x - radius) * scale, top + (y - radius) * scale, 2.0 * radius * scale, 2.0 * radius * scale);
            };
            let square = |x: f32, y: f32, width: f32, height: f32, radius: f32| {
                let path = crate::popup::rounded(left + x * scale, top + y * scale, width * scale, height * scale, radius * scale);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePath(path);
            };
            match page {
                RECORDING => {
                    circle(12.0, 12.0, 8.0);
                    GdipFillEllipse(self.graphics, brush as _, left + 9.0 * scale, top + 9.0 * scale, 6.0 * scale, 6.0 * scale);
                }
                CLIPS => {
                    square(3.5, 5.5, 17.0, 13.0, 3.2);
                    let points = [(10.5, 9.7), (14.2, 12.0), (10.5, 14.3)].map(|(x, y)| PointF { X: left + x * scale, Y: top + y * scale });
                    GdipFillPolygon(self.graphics, brush as _, points.as_ptr(), 3, FillModeAlternate);
                    GdipDrawPolygon(self.graphics, pen, points.as_ptr(), 3);
                }
                SCREENSHOTS => {
                    square(3.5, 5.5, 17.0, 13.0, 3.2);
                    circle(8.6, 9.9, 1.3);
                    // A mountain.
                    line(6.2, 18.3, 13.8, 10.9);
                    line(13.8, 10.9, 20.3, 16.4);
                }
                SOUND => {
                    for (x, half) in [(4.5, 1.7), (8.25, 4.5), (12.0, 7.2), (15.75, 3.7), (19.5, 1.7)] {
                        line(x, 12.0 - half, x, 12.0 + half);
                    }
                }
                HOTKEYS => {
                    square(4.2, 4.2, 15.6, 15.6, 4.0);
                    line(9.0, 15.3, 15.0, 15.3);
                }
                HELP => {
                    circle(12.0, 12.0, 8.0);
                    // A question mark.
                    for [x1, y1, x2, y2, x3, y3, x4, y4] in [[9.7, 10.0, 9.7, 7.0, 14.3, 7.0, 14.3, 10.0], [14.3, 10.0, 14.3, 11.7, 12.0, 11.6, 12.0, 13.4]] {
                        let (x, y) = (|n: f32| left + n * scale, |n: f32| top + n * scale);
                        GdipDrawBezier(self.graphics, pen, x(x1), y(y1), x(x2), y(y2), x(x3), y(y3), x(x4), y(y4));
                    }
                    GdipFillEllipse(self.graphics, brush as _, left + 11.0 * scale, top + 15.2 * scale, 2.0 * scale, 2.0 * scale);
                }
                _ => {
                    for (x, y) in [(14.5, 8.0), (9.5, 16.0)] {
                        line(4.0, y, x - 2.5, y);
                        circle(x, y, 2.5);
                        line(x + 2.5, y, 20.0, y);
                    }
                }
            }
            GdipDeleteBrush(brush as _);
            GdipDeletePen(pen);
        }
    }

    fn sidebar(&self) {
        self.fill([0, 0, SIDE_WIDTH, self.at.height + 1], SIDE);
        self.fill([SIDE_WIDTH - 1, 0, SIDE_WIDTH, self.at.height + 1], LINE);
        self.title();
        for (n, (name, _)) in PAGES.iter().enumerate() {
            let a @ [l, t, r, b] = self.at.area(Page(n));
            let open = self.form.page.get() == n;
            if open {
                self.round(a, 9, SELECTED, true);
                self.active_mark(l + 3, t + 7);
            } else if self.hover(Page(n)) {
                self.round(a, 9, blend(SIDE, SELECTED, ease(self.form.hover_mix.get())), true);
            }
            let rgb = if open || self.hover(Page(n)) { WHITE } else { DIM };
            self.icon(n, l + 14, t + 8, rgb);
            self.text(name, [l + 45, t, r, b], PLAIN, rgb, DT_VCENTER | DT_SINGLELINE);
        }
    }

    fn paint(&self) {
        let draft = self.form.draft.borrow();
        let page = self.form.page.get();
        self.fill([0, 0, self.at.width + 1, self.at.height + 1], BACK);
        let trimmer = self.form.trim.borrow();
        match &*trimmer {
            Some(t) => self.trimming(t),
            None if self.form.gallery() => self.clips(&draft),
            None => {}
        }
        self.sidebar();
        self.text(if trimmer.is_some() { "Trim clip" } else { PAGES[page].0 }, [LEFT, 0, LEFT + 200, HEADER_HEIGHT], HEADING, TEXT, DT_VCENTER | DT_SINGLELINE);
        for item in [Minimize, Maximize, Close] {
            let [l, t, r, b] = self.at.area(item);
            if self.hover(item) {
                self.round([l + 2, t + 2, r - 2, b - 2], 9, blend(BACK, SELECTED, ease(self.form.hover_mix.get())), true);
            }
            let (x, rgb) = (l + 13, if self.hover(item) { WHITE } else { DIM });
            match item {
                Minimize => self.lines(&[(x, 28), (x + 10, 28)], rgb),
                Maximize if unsafe { IsZoomed(self.form.window) }.as_bool() => {
                    self.round([x, 26, x + 7, 33], 2, rgb, false);
                    self.lines(&[(x + 3, 23), (x + 10, 23), (x + 10, 30)], rgb);
                }
                Maximize => self.round([x, 23, x + 10, 33], 2, rgb, false),
                _ => {
                    self.lines(&[(x, 23), (x + 10, 33)], rgb);
                    self.lines(&[(x + 10, 23), (x, 33)], rgb);
                }
            }
        }
        let right = self.at.right();
        for (name, rows) in PAGES[page].1 {
            let (top, bottom) = (rows[0], rows[rows.len() - 1]);
            self.group_title(name, top);
            self.round([LEFT, top, right, bottom], 12, GROUP, true);
            self.round([LEFT, top, right, bottom], 12, LINE, false);
            for y in &rows[1..rows.len() - 1] {
                self.fill([LEFT + INSET + 2, *y, right - INSET - 2, y + 1], LINE);
            }
        }

        let ram = draft.config.replay_seconds as u64 * draft.config.bitrate_mbps as u64 / 8;
        let ram = if draft.config.hevc { ram * 2 / 3 } else { ram };
        let (note, rgb) = if draft.config.drive {
            (" on the drive", DIM)
        } else if ram > crate::total_memory() / 8 {
            (", a lot for this PC. Lower the length or bit rate.", ERROR)
        } else {
            (" of RAM", DIM)
        };
        let ram = format!("Up to {ram} MB{note}");
        match page {
            RECORDING => {
                self.slider(Length, "Replay length", &draft, Some((&ram, rgb)));
                self.dropdown(Storage, "Keep replay in", true, &draft);
                if self.form.hdr.get() {
                    self.text("HDR is on, so colors may look wrong", [LEFT + 100, 212, right - 2, 232], SMALL, ERROR, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
                }
                self.slider(Bitrate, if draft.config.quality > 0 { "Highest bit rate" } else { "Bit rate" }, &draft, None);
                self.dropdown(Quality, "Quality", true, &draft);
                self.dropdown(Monitor, "What to record", true, &draft);
                self.dropdown(Resolution, "Resolution", true, &draft);
                self.dropdown(Rate, "Frame rate", true, &draft);
                // The game's own size has nothing to stretch.
                let usable = draft.config.video_size.is_some();
                self.switch(Stretch, "Stretch to fill", usable, usable && draft.config.stretch);
                self.switch(Hevc, "Smaller video (HEVC)", true, draft.config.hevc);
                self.switch(Mouse, "Show the mouse", true, draft.config.mouse);
            }
            SOUND => {
                self.dropdown(PcSound, "Sound to record", true, &draft);
                self.dropdown(PcDevice, "Output", draft.config.pc_sound, &draft);
                self.slider(PcVolume, "Game volume", &draft, None);
                self.slider(DiscordVolume, "Discord volume", &draft, None);
                let muted = draft.config.mic && self.form.original.borrow().mic && MUTED.load(Ordering::Relaxed);
                self.dropdown(MicDevice, "Input", draft.config.mic, &draft);
                self.slider(MicVolume, "Microphone volume", &draft, None);
                self.switch(Mic, if muted { "Record microphone (off by hotkey)" } else { "Record microphone" }, true, draft.config.mic);
                self.dropdown(MicFile, "Separate audio", draft.config.mic, &draft);
                self.slider(OwnVolume, "Notification sounds", &draft, None);
            }
            HOTKEYS => {
                self.link(RecordKey, "Start or stop recording", &draft.label(RecordKey));
                self.link(SaveKey, "Save replay", &draft.label(SaveKey));
                self.link(ShotKey, "Take a screenshot", &draft.label(ShotKey));
                self.link(MicKey, "Turn microphone on or off", &draft.label(MicKey));
                self.link(DiscordKey, "Copy last clip for Discord", &draft.label(DiscordKey));
                self.link(OnOffKey, "Turn Aurora Vision on or off", &draft.label(OnOffKey));
            }
            APP => {
                self.recorders();
                self.link(Browse, "Save to", &draft.config.output.display().to_string());
                self.switch(DesktopFolder, "Own folder for desktop clips", true, draft.config.desktop_folder);
                self.dropdown(DiscordFormat, "Discord copies", true, &draft);
                let usable = !status::APP.is_empty();
                self.switch(Status, "Discord status", usable, usable && draft.config.discord_status);
                self.switch(Boost, "High priority when busy", true, draft.config.boost);
                self.switch(Startup, "Start with Windows", true, draft.config.autostart);
                self.switch(Auto, "Turn on and off with games", true, draft.config.auto_on_off);
                self.update();
            }
            HELP => {
                self.link(Report, "Report a bug", "Open GitHub");
                self.link(Log, "Log file", "Show in folder");
                self.link(Discord, "Project page", "Open GitHub");
                self.link(Donate, "License", "View MIT license");
                let thanks = "Aurora Vision by Aurora Technologies. Built on an MIT-licensed recorder core.";
                self.text(thanks, [LEFT + 2, 288, right, 330], SMALL, DIM, DT_WORDBREAK);
            }
            _ => {}
        }
        if self.at.footer {
            self.footer();
        }
        // The page fades in from the background after it opens.
        let faded = 1.0 - ease(self.form.fade.get());
        if faded > 0.01 {
            unsafe {
                let mut brush = std::ptr::null_mut();
                let alpha = (faded * 255.0).round().clamp(0.0, 255.0) as u32;
                GdipCreateSolidFill(alpha << 24 | BACK, &mut brush);
                GdipFillRectangleI(self.graphics, brush as _, self.px(LEFT - 8), self.px(HEADER_HEIGHT - 8), self.px(right - LEFT + MARGIN + 6), self.px(self.at.height - HEADER_HEIGHT));
                GdipDeleteBrush(brush as _);
            }
        }
        if let (true, Some(item)) = (self.form.keyboard.get(), self.form.focus.get()) {
            let [l, t, r, b] = self.at.area(item);
            self.round([l - 3, t - 1, r + 3, b + 1], 6, TEXT, false);
        }
        if let (true, Some(item), true) = (page == HELP && !self.form.gallery(), self.form.resting.get().0, self.form.resting.get().1) {
            self.explain(item);
        }
    }

    /// A small box with what a setting does, under its name, or above it when there is no room.
    fn explain(&self, item: Item) {
        const PAD: i32 = 10;
        let Some(text) = about(item) else { return };
        let running = match &*self.form.others.borrow() {
            Others::Apps(apps) => apps.join(", "),
            Others::Xbox => "Xbox recording".into(),
            Others::Nvidia => "NVIDIA overlay".into(),
            Others::Nobody => "no other recorder".into(),
        };
        let text = &if item == Recorders { format!("{text} Running now: {running}.") } else { text.into() };
        let [l, t, _, b] = self.at.name_area(item);
        let mut size = RECT { right: self.px(270), ..Default::default() };
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            SelectObject(self.dc, self.form.fonts.get()[SMALL].into());
            DrawTextW(self.dc, &mut wide, &mut size, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        }
        // Rounded up, or the last word may not fit.
        let [width, height] = [size.right, size.bottom].map(|n| n * 96 / self.form.dpi.get() + 2);
        let box_height = height + 2 * PAD - 4;
        let top = if b + 4 + box_height > self.at.height - 4 { t - 4 - box_height } else { b + 4 };
        let area = [l, top, l + width + 2 * PAD, top + box_height];
        self.round(area, 7, TRACK, true);
        self.round([area[0] + 1, area[1] + 1, area[2] - 1, area[3] - 1], 6, SELECTED, true);
        self.text(text, [l + PAD, top + PAD - 2, l + PAD + width, top + PAD + height], SMALL, TEXT, DT_WORDBREAK);
    }

    /// What can be done with the chosen clips.
    fn choices(&self, chosen: &[PathBuf]) {
        let line = DT_VCENTER | DT_SINGLELINE;
        let [all, stop, delete] = [SelectAll, SelectStop, DeleteSelected].map(|i| self.at.area(i));
        self.text(&format!("{} selected", chosen.len()), [LEFT, all[1], all[0], all[3]], PLAIN, TEXT, line);
        let light = |item| if self.hover(item) { DIM } else { WHITE };
        self.text(if chosen.len() < self.form.clips.borrow().len() { "Select all" } else { "Select none" }, all, PLAIN, light(SelectAll), CENTER);
        self.text("Cancel", stop, PLAIN, light(SelectStop), CENTER);
        let (text, rgb, back) = match () {
            _ if chosen.is_empty() => ("Delete", DIM, SELECTED),
            _ if self.form.sure.get() => ("Delete forever?", WHITE, 0x3A3A40),
            _ => ("Delete", ERROR, if self.hover(DeleteSelected) { TRACK } else { SELECTED }),
        };
        self.round(delete, 7, back, true);
        self.text(text, delete, PLAIN, rgb, CENTER);
    }

    fn footer(&self) {
        if let Some(chosen) = &*self.form.chosen.borrow() {
            return self.choices(chosen);
        }
        let error = self.form.error.borrow();
        if !error.is_empty() {
            self.text(&error, [LEFT, self.at.height - 60, self.at.area(Cancel)[0] - 4, self.at.height - 10], SMALL, ERROR, DT_WORDBREAK | DT_END_ELLIPSIS);
        }
        if !self.form.changed() {
            return;
        }
        self.text("Cancel", self.at.area(Cancel), PLAIN, if self.hover(Cancel) { DIM } else { WHITE }, CENTER);
        self.soft(self.at.area(Save), 9, if self.hover(Save) { BRIGHT } else { SOFT });
        self.text("Save", self.at.area(Save), PLAIN, ON_PRIMARY, CENTER);
    }
}

impl Form {
    fn layout(&self) -> Layout {
        // Rounded up, because sizes in pixels are rounded down.
        let unscaled = |n: i32| (n * 96 + self.dpi.get() - 1) / self.dpi.get();
        let (width, height) = self.size.get();
        let footer = self.changed() || !self.error.borrow().is_empty() || self.chosen.borrow().is_some();
        let cut = self.trim.borrow().as_ref().map_or((0.0, 1.0), |t| {
            let v = t.view.lock().unwrap();
            if v.length == 0 { (0.0, 1.0) } else { (v.start as f32 / v.length as f32, v.stop as f32 / v.length as f32) }
        });
        Layout { width: unscaled(width), height: unscaled(height), scroll: self.scroll.get(), footer, shots: self.page.get() == SCREENSHOTS, cut }
    }

    /// Whether there is something to save.
    fn changed(&self) -> bool {
        self.draft.borrow().config != *self.original.borrow()
    }

    /// The controls that can be used now.
    fn items(&self) -> Vec<(Item, [i32; 4])> {
        let (at, page) = (self.layout(), self.page.get());
        // Screenshots have the same controls as clips.
        let page = if self.trim.borrow().is_some() { ALL } else if at.shots { CLIPS } else { page };
        let choosing = self.chosen.borrow().is_some();
        let fixed = ITEMS.iter().filter(|(i, p, _)| (*p == page || *p == ALL) && (self.changed() || !matches!(i, Save | Cancel)) && (*i != Games || self.can_filter() && !choosing) && !(choosing && matches!(i, Save | Cancel)));
        let mut items: Vec<_> = fixed.map(|(i, ..)| (*i, at.area(*i))).collect();
        if page == ALL {
            items.extend([TrimPlay, TrimStart, TrimStop, TrimBack, TrimSave].map(|i| (i, at.area(i))));
        }
        if page == CLIPS && choosing {
            items.extend((0..self.clips.borrow().len()).map(Play).chain([SelectAll, SelectStop, DeleteSelected]).map(|i| (i, at.area(i))));
        } else if page == CLIPS {
            if !self.clips.borrow().is_empty() {
                items.push((Select, at.area(Select)));
            }
            for n in 0..self.clips.borrow().len() {
                items.extend([Play(n), Trim(n), ForDiscord(n), Delete(n)].into_iter().filter(|i| !at.shots || *i != Trim(n)).map(|i| (i, at.area(i))));
                if self.copies.borrow().get(n) == Some(&true) {
                    items.push((DeleteCopy(n), at.area(DeleteCopy(n))));
                }
            }
        }
        items
    }

    /// With one game there is nothing to choose.
    /// Whether the page shows clips or screenshots.
    fn gallery(&self) -> bool {
        matches!(self.page.get(), CLIPS | SCREENSHOTS)
    }

    fn can_filter(&self) -> bool {
        self.games.borrow().len() > 1
    }

    fn hit(&self, (x, y): (i32, i32)) -> Option<(Item, [i32; 4])> {
        let clips = HEADER_HEIGHT..self.layout().bottom();
        // The last one, because the icons are on top of their card.
        self.items().into_iter().rfind(|(i, [l, t, r, b])| {
            (*l..*r).contains(&x) && (*t..*b).contains(&y) && (!matches!(i, Select | Play(_) | Trim(_) | ForDiscord(_) | Delete(_) | DeleteCopy(_)) || clips.contains(&y))
        })
    }

    /// The setting whose name is there.
    fn name_at(&self, (x, y): (i32, i32)) -> Option<Item> {
        let (at, page) = (self.layout(), self.page.get());
        // Help is the only page with explanations.
        if page != HELP || self.trim.borrow().is_some() || self.chosen.borrow().is_some() {
            return None;
        }
        ITEMS.iter().filter(|(i, p, _)| *p == page && about(*i).is_some()).map(|i| i.0).find(|i| {
            let [l, t, r, b] = at.name_area(*i);
            (l..r).contains(&x) && (t..b).contains(&y)
        })
    }

    /// Hides the explanation, and shows the one of `item` if the mouse stays there.
    fn rest_on(&self, item: Option<Item>) {
        if self.resting.get().0 == item {
            return;
        }
        if self.resting.replace((item, false)).1 {
            self.redraw();
        }
        unsafe {
            if item.is_some() {
                SetTimer(Some(self.window), 1, 450, None);
            } else {
                let _ = KillTimer(Some(self.window), 1);
            }
        }
    }

    fn look_for_sound_devices(&self) {
        let mut draft = self.draft.borrow_mut();
        (draft.microphones, draft.outputs) = (crate::audio::microphones(), crate::audio::outputs());
    }

    fn look_for_monitors(&self) {
        self.draft.borrow_mut().monitors = crate::screens::all().into_iter().map(|s| (s.id, s.name)).collect();
        self.look_for_hdr();
    }

    fn look_for_hdr(&self) {
        self.hdr.set(screens::is_hdr(&self.draft.borrow().config.monitor));
    }

    /// Lets the user pick from a list under it.
    fn choose(&self, item: Item) {
        match item {
            Monitor => {
                self.look_for_monitors();
                // So the list fits on the screen.
                self.draft.borrow_mut().open = crate::game::open().into_iter().take(10).collect();
            }
            MicDevice | PcDevice => self.look_for_sound_devices(),
            _ => {}
        }
        let (all, current) = self.draft.borrow().choices(item);
        if let Some(n) = self.pick(item, &all, &current) {
            if item == Resolution && all[n].0 == CUSTOM {
                self.typed.replace(Some(String::new()));
                return self.focus.set(Some(item));
            }
            self.draft.borrow_mut().choose(item, &all[n].0);
            if item == Monitor {
                self.look_for_hdr();
            }
        }
    }

    /// Shows a list of ids and names under an item. Returns which one was clicked.
    fn pick(&self, item: Item, all: &[(String, String)], current: &str) -> Option<usize> {
        let [l, t, r, b] = self.layout().area(item).map(|n| n * self.dpi.get() / 96);
        let mut corner = POINT { x: l, y: t };
        let _ = unsafe { ClientToScreen(self.window, &mut corner) };
        let under = RECT { left: corner.x, top: corner.y, right: corner.x + r - l, bottom: corner.y + b - t + 3 * self.dpi.get() / 96 };
        let mark = |id: &str| if id == current { "\u{2713}" } else { "" }.to_string();
        let entries: Vec<_> = all.iter().enumerate().map(|(n, (id, name))| (n + 1, name.clone(), mark(id))).collect();
        // Messages of this window go on meanwhile, so nothing may be borrowed here.
        let picked = crate::menu::show(&entries, Some(under)).unwrap_or_else(|| crate::windows_menu(self.window, &entries));
        picked.checked_sub(1)
    }

    fn choose_game(&self) {
        // The newest ones, so the list fits on the screen.
        let games: Vec<_> = self.games.borrow().iter().take(18).cloned().collect();
        let all: Vec<_> = std::iter::once((String::new(), "All games".to_string())).chain(games.into_iter().map(|g| (g.clone(), g))).collect();
        let current = self.game.borrow().clone();
        if let Some(n) = self.pick(Games, &all, &current) {
            self.game.replace(all[n].0.clone());
            self.scroll.set(0);
            self.look_for_clips();
        }
    }

    fn look_for_others(&self) {
        let found = others::look();
        // An app that was just opened is asked to close first, too.
        let before = self.others.replace(found.clone());
        let nothing_new = matches!((&before, &found), (Others::Apps(old), Others::Apps(now)) if now.iter().all(|a| old.contains(a)));
        if !nothing_new && self.closing.replace(Closing::No) != Closing::No {
            self.error.borrow_mut().clear();
        }
    }

    /// Asks other recorders to close.
    fn close_others(&self) {
        match (&*self.others.borrow(), self.closing.get()) {
            (Others::Apps(apps), Closing::No) => {
                others::close(apps);
                self.closing.set(Closing::Asked);
            }
            (Others::Apps(apps), Closing::ObsStays) => {
                others::end(apps);
                self.closing.set(Closing::ObsEnded);
            }
            (Others::Xbox, _) => return crate::open("ms-settings:gaming-gamedvr".as_ref()),
            (Others::Nvidia, _) => {
                *self.error.borrow_mut() = "Only NVIDIA's own menu can turn off Instant Replay. Press Alt+Z.".into();
                return;
            }
            _ => return,
        }
        self.error.borrow_mut().clear();
        unsafe { SetTimer(Some(self.window), CLOSED, 2500, None) };
    }

    /// Looks whether they closed, and ends those that only hid.
    fn others_closed(&self) {
        self.look_for_others();
        let Others::Apps(apps) = self.others.borrow().clone() else { return };
        let hidden: Vec<_> = apps.iter().copied().filter(|a| *a != "OBS").collect();
        let (next, error) = match self.closing.get() {
            Closing::Asked if !hidden.is_empty() => {
                others::end(&hidden);
                self.closing.set(Closing::Ended);
                unsafe { SetTimer(Some(self.window), CLOSED, 1000, None) };
                return;
            }
            Closing::Asked | Closing::Ended if hidden.is_empty() => (Closing::ObsStays, "OBS is still open. Quitting it can break a recording."),
            Closing::Ended | Closing::ObsEnded => (Closing::No, "Could not close it. Please close it yourself."),
            _ => return,
        };
        self.closing.set(next);
        *self.error.borrow_mut() = error.into();
    }

    fn look_for_copies(&self) {
        self.copies.replace(self.clips.borrow().iter().map(|c| !is_shot(c) && crate::small::copy_name(c).exists()).collect());
    }

    fn look_for_clips(&self) {
        let output = self.original.borrow().output.clone();
        let all = if self.page.get() == SCREENSHOTS { crate::small::screenshots(&output) } else { crate::small::clips(&output) };
        let mut games: Vec<String> = Vec::new();
        for game in all.iter().filter_map(|c| game_of(&c.0, &output)) {
            if !games.contains(&game) {
                games.push(game);
            }
        }
        let mut game = self.game.borrow_mut();
        // Its last clip may be gone.
        if !games.contains(&game) {
            game.clear();
        }
        let shown = all.into_iter().filter(|c| game.is_empty() || game_of(&c.0, &output).as_ref() == Some(&*game));
        let (clips, sizes) = shown.unzip();
        drop(game);
        self.clips.replace(clips);
        self.clip_sizes.replace(sizes);
        self.games.replace(games);
        self.look_for_copies();
        // The list may have moved.
        self.deleting.set(None);
        self.scroll_to(self.scroll.get());
    }

    fn scroll_to(&self, scroll: i32) {
        if !self.gallery() {
            return;
        }
        let at = self.layout();
        let clips = self.clips.borrow();
        self.scroll.set(scroll.clamp(0, at.max_scroll(clips.len())));
        let at = self.layout();
        // One row more at both sides, so scrolling shows them right away.
        let near = -at.card_size().1..at.bottom() + at.card_size().1;
        let near: Vec<_> = clips.iter().enumerate().filter(|(n, _)| near.contains(&at.card(*n)[1])).map(|(_, c)| c.clone()).collect();
        self.make_pictures(&near);
        self.redraw();
    }

    /// Makes the missing pictures on a thread of its own, because a sleeping drive takes seconds to wake up.
    fn make_pictures(&self, clips: &[PathBuf]) {
        let mut pictures = self.pictures.lock().unwrap();
        pictures.retain(|p| clips.contains(&p.0));
        let missing: Vec<_> = clips.iter().filter(|c| !pictures.iter().any(|p| p.0 == **c)).cloned().collect();
        if missing.is_empty() {
            return;
        }
        pictures.extend(missing.iter().map(|c| (c.clone(), None)));
        let (pictures, window, dpi) = (self.pictures.clone(), self.window.0 as usize, self.dpi.get());
        std::thread::spawn(move || unsafe {
            let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            for clip in missing {
                // Only this thread is left when the window has closed.
                if Arc::strong_count(&pictures) == 1 {
                    break;
                }
                let made = picture(&clip, dpi);
                let mut pictures = pictures.lock().unwrap();
                match made {
                    Ok(made) => {
                        if let Some(p) = pictures.iter_mut().find(|p| p.0 == clip) {
                            p.1 = Some(made);
                        }
                    }
                    // Tried again the next time, since a clip may still be being written.
                    Err(_) => pictures.retain(|p| p.0 != clip),
                }
                drop(pictures);
                let _ = InvalidateRect(Some(HWND(window as _)), None, false);
            }
            if ready {
                CoUninitialize();
            }
        });
    }

    /// Looks for a new version, or downloads the one that was found. On a thread, because it takes seconds.
    fn update(&self) {
        let mut news = self.news.lock().unwrap();
        let release = match &news.0 {
            News::Unknown => None,
            // The app starts again after an update.
            News::Ready(_) if self.changed() => {
                news.1 = "Save or cancel your changes first.".into();
                return;
            }
            News::Ready(r) => Some(r.clone()),
            _ => return,
        };
        *news = (if release.is_some() { News::Fetching } else { News::Looking }, String::new());
        let (news, window) = (self.news.clone(), self.window.0 as usize);
        std::thread::spawn(move || {
            let window = Some(HWND(window as _));
            let result = match &release {
                None => update::look().map(|found| found.map_or(News::Newest, News::Ready)),
                Some(r) => update::fetch(r).map(|()| News::Fetching),
            };
            let fetched = release.is_some() && result.is_ok();
            *news.lock().unwrap() = result.map_or_else(
                |e| {
                    crate::log(&format!("Update: {e}"));
                    let what = if release.is_some() { "update. Try again, or get it from the GitHub page." } else { "check. Is the internet working?" };
                    (release.map_or(News::Unknown, News::Ready), format!("Could not {what}"))
                },
                |news| (news, String::new()),
            );
            unsafe {
                if fetched {
                    let _ = PostMessageW(window, WM_FETCHED, WPARAM(0), LPARAM(0));
                }
                let _ = InvalidateRect(window, None, false);
            }
        });
    }

    /// Puts the downloaded version in place and starts it.
    fn install(&self) {
        match update::install() {
            Ok(()) => crate::restart_updated(),
            Err(e) => {
                crate::log(&format!("Update: {e}"));
                *self.news.lock().unwrap() = (News::Unknown, "Could not replace AuroraVision.exe in its folder.".into());
                self.redraw();
            }
        }
    }

    /// Runs the short page and hover motion. Stops when it is done, so nothing runs while idle.
    fn start_anim(&self) {
        unsafe { SetTimer(Some(self.window), ANIM, 16, None) };
    }

    fn anim_tick(&self) {
        self.fade.set((self.fade.get() + 0.16).min(1.0));
        self.hover_mix.set((self.hover_mix.get() + 0.16).min(1.0));
        if self.fade.get() >= 1.0 && self.hover_mix.get() >= 1.0 {
            self.toggled.set(None);
            let _ = unsafe { KillTimer(Some(self.window), ANIM) };
        }
        self.redraw();
    }

    fn redraw(&self) {
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    /// Only how far the clip was played, because the whole window takes too long to do that often.
    fn redraw_played(&self) {
        self.cover();
        let [l, _, r, b] = self.layout().trim_box();
        let [left, top, right, bottom] = [l, b + 40, r, b + 68].map(|n| n * self.dpi.get() / 96);
        let _ = unsafe { InvalidateRect(Some(self.window), Some(&RECT { left, top, right, bottom }), false) };
    }

    /// Puts the clip that is played where its picture is.
    fn cover(&self) {
        let area = self.layout().trim_box().map(|n| n * self.dpi.get() / 96);
        if let Some(t) = &mut *self.trim.borrow_mut() {
            t.cover(self.window, area, 7 * self.dpi.get() / 96);
        }
    }

    fn paint(&self) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.window, &mut paint);
            let area = paint.rcPaint;
            let (wide, high) = (area.right - area.left, area.bottom - area.top);
            // Drawn off screen first, so it does not flicker.
            let (width, height) = self.size.get();
            let dc = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0) else {
                let _ = DeleteDC(dc);
                let _ = EndPaint(self.window, &paint);
                return;
            };
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            let old_font = SelectObject(dc, self.fonts.get()[0].into());
            IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
            let mut graphics = std::ptr::null_mut();
            GdipCreateFromHDC(dc, &mut graphics);
            GdipSetClipRectI(graphics, area.left, area.top, wide, high, CombineModeReplace);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
            Painter { form: self, at: self.layout(), dc, graphics }.paint();
            GdipDeleteGraphics(graphics);
            if self.glass {
                let _ = GdiFlush();
                let (pictures, radius) = (self.picture_areas(), 7 * self.dpi.get() / 96);
                let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (width * height) as usize);
                crate::glass::soften(pixels, width as usize, &area, |y| {
                    let here: Vec<_> = pictures.iter().filter(|(rows, _)| rows.contains(&y)).map(|(_, p)| *p).collect();
                    move |x| here.iter().any(|p| (p.left..p.right).contains(&x) && inside(p, radius, x, y))
                });
            }
            let _ = BitBlt(screen, area.left, area.top, wide, high, Some(dc), area.left, area.top, SRCCOPY);
            SelectObject(dc, old_font);
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(self.window, &paint);
        }
    }

    /// Where pictures of clips are in pixels, with the rows that are visible. Their dark parts must not let the blur through.
    fn picture_areas(&self) -> Vec<(std::ops::Range<i32>, RECT)> {
        if !self.gallery() {
            return Vec::new();
        }
        let at = self.layout();
        let px = |n: i32| n * self.dpi.get() / 96;
        if self.trim.borrow().is_some() {
            let [l, t, r, b] = at.trim_box().map(px);
            return vec![(t..b, RECT { left: l, top: t, right: r, bottom: b })];
        }
        let cards = (0..self.clips.borrow().len()).map(|n| at.card(n));
        let areas = cards.map(|[l, t, r, b]| {
            let bottom = b - CAPTION;
            (px(t.max(HEADER_HEIGHT))..px(bottom.min(at.bottom())), RECT { left: px(l), top: px(t), right: px(r), bottom: px(bottom) })
        });
        areas.filter(|a| !a.0.is_empty()).collect()
    }

    /// Mouse position in unscaled units.
    fn point(&self, lparam: LPARAM) -> (i32, i32) {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        (x * 96 / self.dpi.get(), y * 96 / self.dpi.get())
    }

    fn mouse_down(&self, (x, y): (i32, i32)) {
        self.keyboard.set(false);
        self.rest_on(None);
        self.listening.set(None);
        // What is under the mouse now, because an error or Save may appear.
        let hit = self.hit((x, y));
        if !self.finish_typing() {
            return self.redraw();
        }
        self.focus.set(hit.map(|h| h.0));
        self.redraw();
        if hit.is_none() {
            self.sure.set(false);
            self.deleting.set(None);
        }
        match hit {
            Some((item @ (Length | Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume), _)) => {
                self.dragging.set(Some(item));
                let track = self.layout().track(item);
                self.draft.borrow_mut().slide(item, x, track);
                unsafe { SetCapture(self.window) };
            }
            // It moves only when the mouse does.
            Some((item @ (TrimStart | TrimStop), [l, _, r, _])) => {
                self.grab.set(x - if item == TrimStart { r } else { l });
                self.dragging.set(Some(item));
                unsafe { SetCapture(self.window) };
            }
            Some((item, _)) => self.press(item),
            None => {}
        }
    }

    /// Moves an end of the clip that is being trimmed.
    fn move_end(&self, item: Item, to: impl Fn(&trim::View) -> i64) {
        if let Some(t) = &mut *self.trim.borrow_mut() {
            let time = to(&t.view.lock().unwrap());
            t.go(if item == TrimStart { End::Start } else { End::Stop }, time);
        }
    }

    fn mouse_move(&self, (x, y): (i32, i32)) {
        if let Some(item @ (TrimStart | TrimStop)) = self.dragging.get() {
            let (l, r) = (self.layout().cut_at(0.0), self.layout().cut_at(1.0));
            if let Some(t) = &*self.trim.borrow() {
                t.view.lock().unwrap().held = true;
            }
            self.move_end(item, |v| (x - self.grab.get() - l) as i64 * v.length / (r - l) as i64);
            return self.redraw();
        }
        if let Some(item) = self.dragging.get() {
            let track = self.layout().track(item);
            self.draft.borrow_mut().slide(item, x, track);
            return self.redraw();
        }
        let hover = self.hit((x, y)).map(|h| h.0);
        if self.hover.replace(hover) != hover {
            if self.gallery() {
                // One may have been finished meanwhile.
                self.look_for_copies();
            }
            // Ease the new hover in, unless a switch is still sliding.
            if self.toggled.get().is_none_or(|(item, _)| Some(item) != hover) {
                self.toggled.set(None);
                self.fade.set(1.0);
                self.hover_mix.set(0.0);
                self.start_anim();
            }
            self.redraw();
        }
        self.rest_on(self.name_at((x, y)));
        // Asks for WM_MOUSELEAVE.
        let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
        let _ = unsafe { TrackMouseEvent(&mut track) };
    }

    fn mouse_up(&self) {
        if let Some(item) = self.dragging.take() {
            let _ = unsafe { ReleaseCapture() };
            if let Some(t) = &mut *self.trim.borrow_mut() {
                t.let_go();
            }
            if item == OwnVolume {
                // Lets the user hear how loud it is now.
                let volume = self.draft.borrow().config.own_volume;
                std::thread::spawn(move || crate::sound::play(crate::sound::SAVED, volume));
            }
        }
    }

    fn press(&self, item: Item) {
        // Anything but the same clip's bin is a no.
        let (deleting, sure) = (self.deleting.take(), self.sure.take());
        match item {
            Select => {
                self.error.borrow_mut().clear();
                self.chosen.replace(Some(Vec::new()));
                self.focus.set(None);
                self.hover.set(None);
            }
            SelectAll => {
                let clips = self.clips.borrow();
                if let Some(chosen) = &mut *self.chosen.borrow_mut() {
                    *chosen = if chosen.len() < clips.len() { clips.clone() } else { Vec::new() };
                }
            }
            SelectStop => self.stop_choosing(),
            DeleteSelected if sure => {
                let chosen = self.chosen.take().unwrap_or_default();
                // One that is open doesn't keep the others.
                let kept = chosen.iter().filter(|c| delete(&files_of(c)).is_err()).count();
                if kept > 0 {
                    *self.error.borrow_mut() = format!("Could not delete {kept} of {}. Close them in other apps and try again.", chosen.len());
                }
                self.stop_choosing();
                self.look_for_clips();
            }
            DeleteSelected => self.sure.set(self.chosen.borrow().as_ref().is_some_and(|c| !c.is_empty())),
            Play(n) if self.chosen.borrow().is_some() => {
                let clip = self.clips.borrow()[n].clone();
                if let Some(chosen) = &mut *self.chosen.borrow_mut() {
                    match chosen.iter().position(|c| *c == clip) {
                        Some(at) => drop(chosen.remove(at)),
                        None => chosen.push(clip),
                    }
                }
            }
            Delete(n) if deleting == Some(n) => {
                let clip = self.clips.borrow()[n].clone();
                *self.error.borrow_mut() = delete(&files_of(&clip)).err().unwrap_or_default();
                self.look_for_clips();
                self.focus.set(None);
            }
            Delete(n) => self.deleting.set(Some(n)),
            // No need to ask, because another one can be made.
            DeleteCopy(n) => {
                let copy = crate::small::copy_name(&self.clips.borrow()[n]);
                *self.error.borrow_mut() = delete(&[copy]).err().unwrap_or_default();
                self.look_for_copies();
                self.hover.set(None);
                self.focus.set(None);
            }
            Minimize => {
                let _ = unsafe { ShowWindow(self.window, SW_MINIMIZE) };
            }
            Maximize => {
                let to = if unsafe { IsZoomed(self.window) }.as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                let _ = unsafe { ShowWindow(self.window, to) };
                // The button moved away from the mouse.
                self.hover.set(None);
            }
            Close => self.close(),
            // Back to what is saved. The window stays open, like after saving.
            Cancel => {
                self.draft.borrow_mut().config = self.original.borrow().clone();
                self.error.borrow_mut().clear();
                self.news.lock().unwrap().1.clear();
                // The button is gone now.
                self.focus.set(None);
                self.hover.set(None);
            }
            Save => self.save(),
            Trim(n) => {
                let clip = self.clips.borrow()[n].clone();
                let [l, t, r, b] = self.layout().trim_box().map(|n| n * self.dpi.get() / 96);
                self.trim.replace(Some(Trimmer::new(clip, self.window, [r - l, b - t])));
                self.focus.set(None);
                self.hover.set(None);
            }
            TrimPlay => {
                if let Some(t) = &mut *self.trim.borrow_mut() {
                    t.play();
                }
            }
            TrimBack => self.stop_trimming(),
            TrimSave => {
                let wanted = self.trim.borrow().as_ref().and_then(|t| {
                    let v = t.view.lock().unwrap();
                    (v.start > 0 || v.stop < v.length).then(|| [v.start.to_string(), v.stop.to_string(), t.clip.display().to_string()])
                });
                if let Some([start, stop, clip]) = wanted {
                    *self.error.borrow_mut() = crate::start_again(&["trim", &start, &stop, &clip]).err().unwrap_or_default();
                    self.stop_trimming();
                }
            }
            Page(n) => {
                self.stop_trimming();
                self.stop_choosing();
                if self.page.get() != n {
                    self.fade.set(0.0);
                    self.hover_mix.set(1.0);
                    self.start_anim();
                }
                self.page.set(n);
                if n == RECORDING {
                    self.look_for_monitors();
                }
                if n == SOUND {
                    self.look_for_sound_devices();
                }
                if n == APP {
                    self.look_for_others();
                }
                if self.gallery() {
                    self.scroll.set(0);
                    self.look_for_clips();
                }
            }
            Play(n) => {
                let clip = self.clips.borrow()[n].clone();
                crate::open(&clip);
            }
            ForDiscord(n) => {
                let clip = self.clips.borrow()[n].display().to_string();
                if let Err(e) = crate::start_again(&["small", &clip]) {
                    *self.error.borrow_mut() = e;
                }
            }
            Folder => {
                let folder = self.original.borrow().output.clone();
                let _ = std::fs::create_dir_all(&folder);
                crate::open(&folder);
            }
            Browse => {
                let current = self.draft.borrow().config.output.clone();
                // An error here also means the user pressed Cancel.
                if let Ok(folder) = pick_folder(self.window, &current) {
                    self.draft.borrow_mut().config.output = folder;
                }
            }
            SaveKey | RecordKey | OnOffKey | DiscordKey | MicKey | ShotKey => {
                self.error.borrow_mut().clear();
                self.listening.set(Some(item));
            }
            MicDevice if !self.draft.borrow().config.mic => {}
            PcDevice if !self.draft.borrow().config.pc_sound => {}
            MicFile if !self.draft.borrow().config.mic => {}
            Quality | Resolution | Rate | Monitor | Storage | DiscordFormat | PcSound | MicDevice | PcDevice | MicFile => self.choose(item),
            Games => self.choose_game(),
            Recorders => self.close_others(),
            Update => self.update(),
            Report => crate::report::open_page(),
            Log => crate::report::show_log(),
            Discord => crate::open("https://github.com/testmann677-droid/AuroraVision".as_ref()),
            Donate => crate::open("https://github.com/testmann677-droid/AuroraVision/blob/main/LICENSE".as_ref()),
            Hevc => {
                self.draft.borrow_mut().step(item, true);
                let missing = self.draft.borrow().config.hevc && !crate::encoder::opens_hevc();
                *self.error.borrow_mut() = if missing { "Windows can't open HEVC on this PC. First get HEVC Video Extensions from the Microsoft Store.".into() } else { String::new() };
            }
            _ => {
                let before = self.draft.borrow().config.clone();
                self.draft.borrow_mut().step(item, true);
                let after = self.draft.borrow().config.clone();
                if before != after && matches!(item, Stretch | Hevc | Mouse | Mic | DesktopFolder | Startup | Auto | Status | Boost) {
                    let on = match item {
                        Stretch => after.stretch,
                        Hevc => after.hevc,
                        Mouse => after.mouse,
                        Mic => after.mic,
                        DesktopFolder => after.desktop_folder,
                        Startup => after.autostart,
                        Auto => after.auto_on_off,
                        Status => after.discord_status,
                        _ => after.boost,
                    };
                    self.toggled.set(Some((item, on)));
                    self.fade.set(1.0);
                    self.hover_mix.set(0.0);
                    self.start_anim();
                }
            }
        }
        self.redraw();
    }

    fn stop_choosing(&self) {
        if self.gallery() {
            self.chosen.replace(None);
            self.focus.set(None);
            self.hover.set(None);
            // The bar at the bottom is gone, so the list may end earlier.
            self.scroll_to(self.scroll.get());
        }
    }

    /// Back to the list. The memory for its pictures is given back.
    fn stop_trimming(&self) {
        if self.trim.take().is_some() {
            self.focus.set(None);
            self.hover.set(None);
            self.look_for_clips();
        }
    }

    /// Takes over the size that is being typed. False when it can't be used.
    fn finish_typing(&self) -> bool {
        let Some(text) = self.typed.borrow().clone() else { return true };
        self.error.borrow_mut().clear();
        if !text.is_empty() {
            let Ok(size) = config::parse_size(&text) else {
                *self.error.borrow_mut() = "Type a width and height like 1440x1080: even numbers from 256 to 4096.".into();
                return false;
            };
            self.draft.borrow_mut().config.video_size = size;
        }
        self.typed.replace(None);
        true
    }

    fn type_letter(&self, letter: u32) {
        if let Some(text) = &mut *self.typed.borrow_mut() {
            match char::from_u32(letter) {
                Some('\u{8}') => drop(text.pop()),
                Some(c @ '0'..='9') if text.len() < 9 => text.push(c),
                Some('x' | 'X' | '*' | ' ') if !text.is_empty() && !text.contains('x') => text.push('x'),
                _ => return,
            }
        }
        self.redraw();
    }

    fn key(&self, vk: VIRTUAL_KEY) {
        if self.typed.borrow().is_some() {
            match vk {
                VK_ESCAPE => {
                    self.typed.replace(None);
                    self.error.borrow_mut().clear();
                }
                VK_RETURN | VK_TAB => drop(self.finish_typing()),
                // The rest arrives as letters.
                _ => return,
            }
            return self.redraw();
        }
        if let Some(item) = self.listening.get() {
            return self.new_hotkey(item, vk);
        }
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        match (vk, self.focus.get()) {
            (VK_ESCAPE, _) if self.trim.borrow().is_some() => self.stop_trimming(),
            (VK_ESCAPE, _) if self.chosen.borrow().is_some() => self.stop_choosing(),
            (VK_ESCAPE, _) => return self.close(),
            // shortcut: goes to the next keyframe only when that is within a second, like in Aurora Vision's own clips.
            (VK_LEFT, Some(TrimStart)) => self.move_end(TrimStart, |v| v.start - SECOND / 2),
            (VK_RIGHT, Some(TrimStart)) => self.move_end(TrimStart, |v| v.start + SECOND * 5 / 4),
            (VK_LEFT, Some(TrimStop)) => self.move_end(TrimStop, |v| v.stop - SECOND / 10),
            (VK_RIGHT, Some(TrimStop)) => self.move_end(TrimStop, |v| v.stop + SECOND / 10),
            (VK_SPACE, None | Some(TrimPlay | TrimStart | TrimStop)) if self.trim.borrow().is_some() => return self.press(TrimPlay),
            (VK_RETURN, Some(TrimPlay)) => return self.press(TrimPlay),
            (VK_TAB, focus) => {
                let items: Vec<_> = self.items().into_iter().map(|(i, _)| i).collect();
                let count = items.len();
                let at = focus.and_then(|f| items.iter().position(|i| *i == f));
                let at = match (at, down(VK_SHIFT)) {
                    (None, false) => 0,
                    (None, true) => count - 1,
                    (Some(n), false) => (n + 1) % count,
                    (Some(n), true) => (n + count - 1) % count,
                };
                self.focus.set(Some(items[at]));
                self.keyboard.set(true);
                if let item @ (Play(_) | Trim(_) | ForDiscord(_) | Delete(_) | DeleteCopy(_)) = items[at] {
                    // Scrolls to it.
                    let layout = self.layout();
                    let [_, t, _, b] = layout.area(item);
                    let by = (b + GAP - layout.bottom()).max(0).min(t - CLIPS_TOP) + (t - CLIPS_TOP).min(0);
                    self.scroll_to(layout.scroll + by);
                }
            }
            (VK_LEFT | VK_RIGHT, Some(item @ (Length | Quality | Monitor | Resolution | Rate | Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume | MicDevice | PcDevice | Storage | DiscordFormat | PcSound | MicFile))) => {
                self.draft.borrow_mut().step(item, vk == VK_RIGHT)
            }
            (VK_SPACE | VK_RETURN, Some(item @ (Page(_) | Quality | Resolution | Storage | DiscordFormat | PcSound | Rate | Monitor | MicDevice | PcDevice | Stretch | Hevc | Mouse | Mic | MicFile | DesktopFolder | Startup | Auto | Status | Boost | SaveKey | RecordKey | OnOffKey | DiscordKey | MicKey | ShotKey | Browse | Recorders | Update | Report | Log | Discord | Donate | Play(_) | Trim(_) | TrimSave | TrimBack | ForDiscord(_) | Delete(_) | DeleteCopy(_) | Select | SelectAll | SelectStop | DeleteSelected | Folder | Games | Cancel | Minimize | Maximize | Close | Save))) => {
                return self.press(item);
            }
            (VK_RETURN, _) if self.trim.borrow().is_none() => return self.save(),
            _ => {}
        }
        self.redraw();
    }

    fn new_hotkey(&self, item: Item, vk: VIRTUAL_KEY) {
        // Wait for the main key while Ctrl, Alt, Shift or the Windows key is held.
        if matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN) {
            return;
        }
        let bit = |k: VIRTUAL_KEY, bit: u32| if unsafe { GetKeyState(k.0 as i32) } < 0 { bit } else { 0 };
        if vk != VK_ESCAPE {
            match config::hotkey_from(bit(VK_MENU, 1) | bit(VK_CONTROL, 2) | bit(VK_SHIFT, 4), vk.0 as u32) {
                Ok(key) => {
                    let warning = if key.takes_a_key() { format!("Aurora Vision takes {} for itself now. It won't work in games or for typing.", key.text) } else { String::new() };
                    let mut draft = self.draft.borrow_mut();
                    *match item {
                        SaveKey => &mut draft.config.save_key,
                        RecordKey => &mut draft.config.record_key,
                        DiscordKey => &mut draft.config.discord_key,
                        MicKey => &mut draft.config.mic_key,
                        ShotKey => &mut draft.config.shot_key,
                        _ => &mut draft.config.on_off_key,
                    } = key;
                    *self.error.borrow_mut() = warning;
                }
                // Keep listening, so another key can be tried right away.
                Err(e) => {
                    *self.error.borrow_mut() = e;
                    return self.redraw();
                }
            }
        }
        self.listening.set(None);
        self.redraw();
    }

    fn check(&self, c: &Config) -> std::result::Result<(), String> {
        // An error is shown on the page where it can be fixed.
        let page = self.page.replace(HOTKEYS);
        let keys = [&c.save_key, &c.record_key, &c.on_off_key, &c.discord_key, &c.shot_key, &c.mic_key];
        if (1..keys.len()).any(|i| keys[..i].contains(&keys[i])) {
            return Err("The hotkeys must be different from each other.".into());
        }
        // The last one is not taken without a microphone.
        for Hotkey { text, modifiers, vk } in keys.into_iter().take(if c.mic { 7 } else { 6 }) {
            // The app's own hotkeys are off while this window is open, so a failure means another app.
            unsafe {
                RegisterHotKey(Some(self.window), 1, HOT_KEY_MODIFIERS(*modifiers), *vk)
                    .map_err(|_| format!("{text} is already used by another app. Pick another."))?;
                let _ = UnregisterHotKey(Some(self.window), 1);
            }
        }
        self.page.set(APP);
        std::fs::create_dir_all(&c.output).map_err(|e| format!("Cannot use that folder: {e}"))?;
        self.page.set(page);
        Ok(())
    }

    fn save(&self) {
        let mut config = self.draft.borrow().config.clone();
        // Nothing changed, so there is no reason to clear the replay.
        if !self.changed() {
            return;
        }
        if let Some(size) = self.new_size(&config) {
            config.window_size = size;
        }
        // The hotkey may have changed it meanwhile. One that was just turned on should be heard.
        config.mic_muted = self.original.borrow().mic && MUTED.load(Ordering::Relaxed);
        match self.check(&config).and_then(|()| config::save(&self.file, &config)) {
            // The window stays open, so more can be changed.
            Ok(()) => {
                self.error.borrow_mut().clear();
                self.draft.borrow_mut().config = config.clone();
                self.original.replace(config);
                // The button is gone now.
                self.focus.set(None);
                self.hover.set(None);
                if self.gallery() {
                    self.look_for_clips();
                }
                (self.on_done)(true);
            }
            Err(e) => *self.error.borrow_mut() = e,
        }
        self.redraw();
    }

    /// The size to remember, if it changed. Filling the screen is not remembered, also when it is minimized from there.
    fn new_size(&self, c: &Config) -> Option<(u32, u32)> {
        let at = self.layout();
        let size = (at.width as u32, at.height as u32);
        (size != c.window_size && !unsafe { IsZoomed(self.window).as_bool() || IsIconic(self.window).as_bool() }).then_some(size)
    }

    /// Draws everything in the scale of another monitor, where Windows wants the window in `to`.
    fn rescale(&self, dpi: i32, to: RECT) {
        unsafe {
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(&to, MONITOR_DEFAULTTONEAREST), &mut screen);
            let desk = screen.rcWork;
            self.dpi.set(fitting(dpi, &desk));
            for f in self.fonts.replace(make_fonts(self.dpi.get())) {
                let _ = DeleteObject(f.into());
            }
            // Made again in the new size.
            self.pictures.lock().unwrap().clear();
            let (width, height) = ((to.right - to.left).min(desk.right - desk.left), (to.bottom - to.top).min(desk.bottom - desk.top));
            let _ = SetWindowPos(self.window, None, to.left, to.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.scroll_to(self.scroll.get());
        self.redraw();
    }

    fn close(&self) {
        // Only the size, so everything else in the file stays as it was.
        if let Ok(mut c) = config::load(&self.file, false) {
            if let Some(size) = self.new_size(&c) {
                c.window_size = size;
                let _ = config::save(&self.file, &c);
            }
        }
        FORM.set(None);
        unsafe {
            let _ = DestroyWindow(self.window);
            for f in self.fonts.get() {
                let _ = DeleteObject(f.into());
            }
            GdiplusShutdown(self.gdi_plus);
        }
        (self.on_done)(false);
    }
}

/// A clip and what belongs to it.
fn files_of(clip: &Path) -> Vec<PathBuf> {
    // A clip can have the same name as a screenshot, and keeps what belongs to it.
    if is_shot(clip) {
        return vec![clip.into()];
    }
    let [game, microphone] = crate::mp4::part_names(clip);
    vec![clip.into(), crate::small::copy_name(clip), game, microphone]
}

fn is_shot(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

/// Deletes the files that are there, for good. Stops at the first that can't be deleted, so a clip that is open keeps
/// what belongs to it.
fn delete(files: &[PathBuf]) -> std::result::Result<(), String> {
    for file in files.iter().filter(|f| f.exists()) {
        std::fs::remove_file(file).map_err(|_| "Could not delete it. Close it in other apps and try again.")?;
    }
    Ok(())
}

fn pick_folder(owner: HWND, current: &Path) -> Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(current), None) {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(Some(owner))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as _));
        Ok(text.into())
    }
}

extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let default = || unsafe { DefWindowProcW(window, message, wparam, lparam) };
    match message {
        WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
        // -1 keeps Windows from drawing the hidden frame.
        WM_NCACTIVATE => return unsafe { DefWindowProcW(window, message, wparam, LPARAM(-1)) },
        _ => {}
    }
    let Some(f) = form() else { return default() };
    match message {
        WM_PAINT => {
            f.cover();
            f.paint();
        }
        WM_PLAYS => f.redraw_played(),
        WM_ERASEBKGND => return LRESULT(1),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => f.mouse_down(f.point(lparam)),
        WM_MOUSEMOVE => f.mouse_move(f.point(lparam)),
        WM_MOUSELEAVE => {
            f.hover.set(None);
            f.rest_on(None);
            f.redraw();
        }
        WM_MOUSEWHEEL => {
            f.hover.set(None);
            f.scroll_to(f.scroll.get() - (wparam.0 >> 16) as i16 as i32 * 80 / 120);
        }
        WM_TIMER if wparam.0 == CLOSED => {
            let _ = unsafe { KillTimer(Some(window), CLOSED) };
            f.others_closed();
            f.redraw();
        }
        WM_TIMER if wparam.0 == ANIM => f.anim_tick(),
        WM_TIMER => {
            let _ = unsafe { KillTimer(Some(window), 1) };
            f.resting.set((f.resting.get().0, true));
            f.redraw();
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => f.mouse_up(),
        WM_CHAR => f.type_letter(wparam.0 as u32),
        WM_KEYDOWN => {
            f.rest_on(None);
            f.key(VIRTUAL_KEY(wparam.0 as u16))
        }
        // Alt combinations and F10 arrive here. Alt+F4 still closes the window otherwise.
        WM_SYSKEYDOWN if f.listening.get().is_some() => f.key(VIRTUAL_KEY(wparam.0 as u16)),
        WM_ACTIVATE => {
            let active = wparam.0 & 0xFFFF != 0;
            (f.on_active)(active);
            // Something may have been plugged in meanwhile.
            if active && f.page.get() == RECORDING {
                f.look_for_monitors();
                f.redraw();
            }
            if active && f.page.get() == SOUND {
                f.look_for_sound_devices();
                f.redraw();
            }
            if active && f.page.get() == APP {
                f.look_for_others();
                f.redraw();
            }
            // A clip or screenshot may have been saved or deleted meanwhile.
            if active && f.gallery() {
                f.look_for_clips();
                f.redraw();
            }
            return default();
        }
        WM_KILLFOCUS => {
            f.listening.set(None);
            f.redraw();
        }
        WM_SIZE if wparam.0 as u32 != SIZE_MINIMIZED => {
            f.size.set((lparam.0 as u16 as i32, (lparam.0 >> 16) as u16 as i32));
            f.scroll_to(f.scroll.get());
            f.redraw();
        }
        WM_GETMINMAXINFO => {
            let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            limits.ptMinTrackSize = POINT { x: MIN.0 * f.dpi.get() / 96, y: MIN.1 * f.dpi.get() / 96 };
            // Without this a full window would cover the taskbar.
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if unsafe { GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen) }.as_bool() {
                let (all, work) = (screen.rcMonitor, screen.rcWork);
                limits.ptMaxPosition = POINT { x: work.left - all.left, y: work.top - all.top };
                limits.ptMaxSize = POINT { x: work.right - work.left, y: work.bottom - work.top };
            }
        }
        // The edges resize the window. The header moves it, except for its buttons.
        WM_NCHITTEST => {
            let mut corner = RECT::default();
            let _ = unsafe { GetWindowRect(window, &mut corner) };
            let (x, y) = (lparam.0 as i16 as i32 - corner.left, (lparam.0 >> 16) as i16 as i32 - corner.top);
            let full = unsafe { IsZoomed(window) }.as_bool();
            let edge = if full { 0 } else { EDGE * f.dpi.get() / 96 };
            let (left, right) = (x < edge, x >= corner.right - corner.left - edge);
            let (top, bottom) = (y < edge, y >= corner.bottom - corner.top - edge);
            let side = match (left, right, top, bottom) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, ..) => HTLEFT,
                (_, true, ..) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => 0,
            };
            if side != 0 {
                return LRESULT(side as isize);
            }
            let point = (x * 96 / f.dpi.get(), y * 96 / f.dpi.get());
            let header = point.1 < HEADER_HEIGHT && f.hit(point).is_none();
            return LRESULT(if header { HTCAPTION } else { HTCLIENT } as isize);
        }
        // It is on a monitor with another scale now.
        WM_DPICHANGED => f.rescale(wparam.0 as u16 as i32, unsafe { *(lparam.0 as *const RECT) }),
        WM_FETCHED => f.install(),
        WM_TRIMMED if f.page.get() == CLIPS => f.look_for_clips(),
        WM_CLOSE => f.close(),
        _ => return default(),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_have_a_game_and_a_size() {
        let folder = Path::new("D:\\Clips");
        assert_eq!(game_of(Path::new("D:\\Clips\\VALORANT\\a.mp4"), folder), Some("VALORANT".into()));
        assert_eq!(game_of(Path::new("D:\\Clips\\a.mp4"), folder), None);
        assert_eq!([300_000, 50 << 20, 1500 << 20].map(file_size), ["1 MB", "50 MB", "1.5 GB"]);
    }

    #[test]
    fn round_corners_are_cut_off() {
        let area = RECT { left: 10, top: 10, right: 50, bottom: 40 };
        for (x, y) in [(10, 10), (49, 10), (10, 39), (49, 39)] {
            assert!(!inside(&area, 7, x, y));
        }
        for (x, y) in [(10, 20), (30, 10), (49, 25), (13, 13), (30, 39)] {
            assert!(inside(&area, 7, x, y));
        }
    }

    #[test]
    fn deleting_a_screenshot_keeps_the_clip_with_its_name() {
        let shot = Path::new(r"C:\Clips\PUBG\PUBG 2027-01-01 10-00-00.png");
        assert_eq!(files_of(shot), [shot]);
        assert_eq!(files_of(&shot.with_extension("mp4")).len(), 4);
    }

    #[test]
    fn every_setting_is_explained_at_its_own_name() {
        for (width, height) in [MIN, (WIDTH, HEIGHT), (1400, 900)] {
            let at = Layout { width, height, scroll: 0, footer: false, shots: false, cut: (0.0, 1.0) };
            for page in [RECORDING, SOUND, HOTKEYS, APP, HELP] {
                let items: Vec<_> = ITEMS.iter().filter(|(i, p, _)| *p == page && *i != Update).map(|i| i.0).collect();
                let areas: Vec<_> = items.iter().flat_map(|i| [at.name_area(*i), at.area(*i)]).collect();
                assert!(items.iter().all(|i| about(*i).is_some()));
                for (n, a) in areas.iter().enumerate() {
                    assert!(a[0] < a[2] && a[1] < a[3], "{:?}", items[n / 2]);
                    for b in &areas[..n] {
                        assert!(a[0] >= b[2] || b[0] >= a[2] || a[1] >= b[3] || b[1] >= a[3], "{:?} overlaps", items[n / 2]);
                    }
                }
            }
        }
    }

    const NORMAL: Layout = Layout { width: WIDTH, height: HEIGHT, scroll: 0, footer: true, shots: false, cut: (0.0, 1.0) };

    #[test]
    fn clip_names_split_into_game_and_time() {
        let read = |name| name_and_time(name, (2027, 1, 1));
        assert_eq!(read("My Game 2027-01-01 08-36-38"), Some(("My Game", "Today  08:36".into())));
        assert_eq!(read("My Game 2026-12-31 08-36-38"), Some(("My Game", "Yesterday  08:36".into())));
        assert_eq!(read("My Game 2026-12-28 08-36-38"), Some(("My Game", "Dec 28, 2026  08:36".into())));
        assert_eq!(read("My Game 2026-12-28 08-36-38 trimmed"), Some(("My Game", "Trimmed  Dec 28".into())));
        assert_eq!(read("My Game 2027-01-01 08-36-38 trimmed (2)"), Some(("My Game", "Trimmed  Today".into())));
        for renamed in ["my best ace", "ace", "a 2026-00-10 08-36-38", "a 2026-13-10 08-36-38", "a b-c-d 1-2-3", ""] {
            assert_eq!(read(renamed), None, "{renamed}");
        }
        assert_eq!(days((2028, 3, 1)) - days((2028, 2, 28)), 2);
        assert_eq!(days((2027, 3, 1)) - days((2027, 2, 28)), 1);
    }

    fn draft() -> Draft {
        let key = |vk| config::hotkey_from(2, vk).unwrap();
        Draft::new(&Config {
            replay_seconds: 60,
            bitrate_mbps: 26,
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
            mic: false,
            mic_muted: false,
            mic_volume: 100,
            mic_device: String::new(),
            output_device: String::new(),
            apart: Apart::No,
            discord_sound: false,
            discord_volume: 100,
            discord_status: false,
            boost: true,
            quality: 0,
            own_volume: 100,
            save_key: key(0x46),
            record_key: key(0x78),
            on_off_key: key(0x77),
            discord_key: key(0x76),
            mic_key: key(0x75),
            shot_key: key(0x7A),
            autostart: false,
            autostart_on: false,
            auto_on_off: false,
            output: "X:\\clips".into(),
            desktop_folder: false,
            window_size: (620, 684),
        })
    }

    #[test]
    fn arrows_go_to_the_nearest_choice_and_stop_at_the_ends() {
        let mut d = draft();
        assert_eq!(d.label(Quality), "Custom");
        d.step(Quality, true);
        assert_eq!((d.config.bitrate_mbps, d.label(Quality)), (28, "High".into()));
        d.step(Quality, false);
        assert_eq!(d.config.bitrate_mbps, 20);
        for _ in 0..5 {
            d.step(Rate, true);
        }
        assert_eq!(d.config.fps, 240);
    }

    #[test]
    fn resolutions_run_from_in_game_to_4k() {
        let mut d = draft();
        d.config.video_size = None;
        let mut names = vec![d.label(Resolution)];
        for _ in 0..6 {
            d.step(Resolution, true);
            names.push(d.label(Resolution));
        }
        assert_eq!(names, ["In-game", "720p", "900p", "1080p", "1440p", "4K", "4K"]);
    }

    #[test]
    fn wide_screens_get_their_own_sizes() {
        assert_eq!(sizes((1568, 1080)), SIZES);
        let names: Vec<_> = sizes((3440, 1440)).into_iter().map(size_name).collect();
        assert_eq!(names, ["In-game", "720p", "900p", "1080p", "1440p", "1080p wide", "1440p wide", "4K"]);
        assert_eq!(sizes((5120, 1440)).len(), 7, "too wide for the encoder at 1440p");
    }

    #[test]
    fn stretch_works_with_every_fixed_size() {
        let mut d = draft();
        d.config.video_size = Some((3840, 2160));
        d.step(Stretch, true);
        assert!(!d.config.stretch);
        d.config.video_size = None;
        d.step(Stretch, true);
        assert!(!d.config.stretch, "not used with In-game");
    }

    #[test]
    fn sliders_stay_in_range() {
        let mut d = draft();
        for (item, range) in [(Length, config::SECONDS), (Bitrate, BITRATES)] {
            let (left, right) = NORMAL.track(item);
            for (x, value) in [(-500, range.start()), (left, range.start()), (right, range.end()), (9999, range.end())] {
                d.slide(item, x, (left, right));
                assert_eq!(if item == Length { d.config.replay_seconds } else { d.config.bitrate_mbps }, *value);
            }
        }
        d.slide(Length, 9999, (0, 100));
        d.step(Length, true);
        assert_eq!(d.label(Length), "20:00");
        let (left, right) = NORMAL.track(Length);
        for x in left..right {
            d.slide(Length, x, (left, right));
            assert_eq!(d.config.replay_seconds % 5, 0);
        }
    }

    #[test]
    fn microphones_start_with_the_windows_default() {
        let mut d = draft();
        d.microphones = vec![("1".into(), "One".into()), ("2".into(), "Two".into())];
        d.step(MicDevice, true);
        assert_eq!(d.label(MicDevice), "Windows default", "the microphone is off");
        d.config.mic = true;
        let names = [true, true, true, false, false, false].map(|up| {
            d.step(MicDevice, up);
            d.label(MicDevice)
        });
        assert_eq!(names, ["One", "Two", "Two", "One", "Windows default", "Windows default"]);
        d.config.mic_device = "gone".into();
        assert_eq!(d.label(MicDevice), "Not plugged in");
        d.step(MicDevice, true);
        assert_eq!(d.label(MicDevice), "One");
    }

    #[test]
    fn pc_sound_goes_from_everything_to_off() {
        let mut d = draft();
        let seen = [true, true, true, true, false, false, false, false].map(|up| {
            d.step(PcSound, up);
            (d.label(PcSound), d.config.pc_sound, d.config.game_only)
        });
        let discord = ("Game + Discord".to_string(), true, true);
        let [all, game, off] = [("Everything".into(), true, false), ("Game only".into(), true, true), ("Off".into(), false, false)];
        assert_eq!(seen, [discord.clone(), game.clone(), off.clone(), off, game, discord, all.clone(), all]);
    }

    #[test]
    fn started_with_windows_it_waits_for_a_game_only_when_games_turn_it_on() {
        let mut d = draft();
        let seen = [Startup, Auto, Auto, Startup].map(|item| {
            d.step(item, true);
            (d.config.autostart, d.config.autostart_on)
        });
        assert_eq!((seen[0], seen[1], seen[2], seen[3].0), ((true, true), (true, false), (true, true), false));
    }

    #[test]
    fn pc_volume_needs_the_sound_of_the_pc() {
        let mut d = draft();
        d.config.pc_sound = false;
        d.slide(PcVolume, 0, (0, 100));
        assert_eq!(d.label(PcVolume), "100%", "nothing is recorded");
        d.config.pc_sound = true;
        d.slide(PcVolume, 9999, (0, 100));
        assert_eq!(d.label(PcVolume), "200%");
    }

    #[test]
    fn every_choice_of_a_list_can_be_picked() {
        let mut d = draft();
        for item in [Quality, Resolution, Storage, DiscordFormat, PcSound, Rate, MicFile, Monitor] {
            for (id, name) in d.choices(item).0.into_iter().filter(|c| c.0 != CUSTOM) {
                d.choose(item, &id);
                assert_eq!((d.label(item), d.choices(item).1), (name, id));
            }
        }
        d.choose(Quality, "Constant");
        assert_eq!((d.config.quality, d.config.bitrate_mbps), (23, 50), "the bit rate stays as the limit");
        d.choose(Quality, "High");
        assert_eq!((d.config.quality, d.config.bitrate_mbps), (0, 28));
        d.config.bitrate_mbps = 33;
        assert_eq!(d.choices(Quality).1, "Custom", "nothing is marked");
        d.config.video_size = Some((1440, 1080));
        assert_eq!((d.label(Resolution).as_str(), d.choices(Resolution).1.as_str()), ("1440 x 1080", CUSTOM));
    }

    #[test]
    fn an_open_clip_keeps_its_other_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let files = ["clip", "copy", "missing"].map(|n| std::env::temp_dir().join(format!("aurora-delete-{}-{n}", std::process::id())));
        for file in &files[..2] {
            std::fs::write(file, "x").unwrap();
        }
        let open = std::fs::OpenOptions::new().read(true).share_mode(0).open(&files[0]).unwrap();
        assert!(delete(&files).is_err());
        assert!(files[1].exists());
        drop(open);
        delete(&files).unwrap();
        assert!(files.iter().all(|f| !f.exists()));
    }

    #[test]
    fn lists_start_with_the_one_chosen_in_windows() {
        let mut d = draft();
        d.monitors = vec![("1".into(), "One".into())];
        assert_eq!(d.choices(Monitor).0, [("", "Whole screen"), (GAME, "Only my game")].map(|(id, name)| (id.into(), name.into())));
        d.step(Monitor, true);
        d.step(Monitor, true);
        assert_eq!(d.label(Monitor), "Only my game");
        d.step(Monitor, false);
        d.monitors.push(("2".into(), "Two".into()));
        let (all, current) = d.choices(Monitor);
        assert_eq!(all, [("", "Main monitor"), (ACTIVE, "Monitor I'm playing on"), (GAME, "Only my game"), ("1", "One"), ("2", "Two")].map(|(id, name)| (id.into(), name.into())));
        assert_eq!(current, "");
        d.open = vec![("cs2".into(), "Counter-Strike 2".into()), ("mc".into(), "Minecraft 1.21".into())];
        d.choose(Monitor, "game:mc/Minecraft 1.20");
        assert_eq!(config::chosen(&d.config.monitor), Some(("mc", "Minecraft 1.20")));
        assert_eq!(d.choices(Monitor).0[3..].iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Minecraft 1.20", "Counter-Strike 2", "One", "Two"]);
        assert_eq!(d.label(Monitor), "Minecraft 1.20");
        d.choose(Monitor, "1");
        assert_eq!((d.label(Monitor), d.label(MicDevice)), ("One".into(), "Windows default".into()));
        assert_eq!(d.choices(MicDevice).0.len(), 1);
        d.outputs = vec![("3".into(), "Headset".into())];
        d.choose(PcDevice, "3");
        assert_eq!((d.label(PcDevice), d.config.mic_device.as_str()), ("Headset".into(), ""));
        assert_eq!(d.choices(Rate).1, "60");
        d.choose(Rate, "50");
        assert_eq!((d.config.fps, d.label(Rate)), (50, "50 FPS".into()));
    }

    #[test]
    fn microphone_volume_needs_the_microphone_on() {
        let mut d = draft();
        d.slide(MicVolume, 9999, (0, 100));
        assert_eq!(d.label(MicVolume), "100%");
        d.step(Mic, true);
        d.slide(MicVolume, 9999, (0, 100));
        d.step(MicVolume, true);
        assert_eq!(d.label(MicVolume), "300%");
        d.slide(MicVolume, 0, (0, 100));
        assert_eq!(d.label(MicVolume), "0%");
        d.slide(OwnVolume, 52, (0, 100));
        assert_eq!(d.label(OwnVolume), "50%");
        d.slide(OwnVolume, 0, (0, 100));
        assert_eq!(d.label(OwnVolume), "Off");
    }

    #[test]
    fn controls_do_not_overlap() {
        for (width, height) in [MIN, (WIDTH, HEIGHT), (751, 684), (1100, 900), (2560, 1400)] {
            let at = Layout { width, height, ..NORMAL };
            let mut items: Vec<_> = ITEMS.iter().map(|(i, p, _)| (*i, *p, at.area(*i))).collect();
            // The icons are on top of their own card, so the cards are checked apart.
            items.extend((0..6).flat_map(|n| [Trim(n), ForDiscord(n), Delete(n), DeleteCopy(n)]).map(|i| (i, ALL + 1, at.area(i))));
            items.extend((0..6).map(|n| (Play(n), ALL + 2, at.area(Play(n)))));
            for (n, (a, page, [l, t, r, b])) in items.iter().enumerate() {
                assert!(*l >= 0 && *t >= 0 && l < r && t < b && *r <= width && (*page > ALL || *b <= height), "{a:?}");
                for (c, page2, [l2, t2, r2, b2]) in &items[n + 1..] {
                    let apart = page != page2 && (*page != ALL && *page2 != ALL || *page2 > ALL);
                    assert!(apart || r <= l2 || r2 <= l || b <= t2 || b2 <= t, "{a:?} overlaps {c:?} at {width}x{height}");
                }
            }
            for (i, page, [l, t, r, b]) in items.iter().filter(|i| i.1 < ALL && !matches!(i.0, Folder | Games)) {
                let inside = PAGES[*page].1.iter().any(|(_, rows)| rows.windows(2).any(|w| w[0] < *t && *b < w[1]));
                assert!(inside && *l >= LEFT + INSET && *r <= at.right() - INSET, "{i:?} is not in a row");
            }
            // The ends of a clip stay apart, also when they are at the same place.
            let trimming = Layout { cut: (0.5, 0.5), ..at };
            let areas = [TrimStart, TrimStop, TrimBack, TrimSave].map(|i| trimming.area(i));
            assert!(areas[0][2] <= areas[1][0] && areas[2][2] <= areas[3][0] && areas[1][3] <= areas[2][1]);
            assert!(trimming.trim_box()[3] > 200 && areas[3][3] <= at.bottom());
            // What can be done with chosen clips fits under them, and Select above them.
            let areas = [SelectAll, SelectStop, DeleteSelected].map(|i| at.area(i));
            assert!(areas[0][0] >= LEFT + 80 && areas[0][2] <= areas[1][0] && areas[1][2] <= areas[2][0] && areas[2][3] <= height && areas[0][1] >= at.bottom());
            assert!(at.area(Select)[1] >= HEADER_HEIGHT - 4 && at.area(Select)[3] <= at.card(0)[1]);
            // On the page with screenshots the list of games starts after the longer name.
            let (games, folder) = (Layout { shots: true, ..at }.area(Games), at.area(Folder));
            assert!(games[0] >= LEFT + 105 && games[0] + 40 < games[2] && games[2] <= folder[0]);
            // The last clip can be scrolled into view.
            let end = Layout { scroll: at.max_scroll(50), ..at };
            assert!(end.card(49)[3] <= end.bottom());
        }
    }
}
