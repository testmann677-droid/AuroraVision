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
const BACK: u32 = 0x111113;
const PANEL: u32 = 0x1A1A1E;
const ROW_HOVER: u32 = 0x232329;
const LINE: u32 = 0x34343A;
const SEP: u32 = 0x2A2A30;
const SELECTED: u32 = 0x2A2A31;
const NAV: u32 = 0x1A1A1E;
const NAV_HOVER: u32 = 0x26262C;
const TEXT: u32 = 0xF5F5F7;
const WHITE: u32 = 0xFFFFFF;
const DIM: u32 = 0xB4B4BC;
const HINT: u32 = 0x8E8E96;
const TRACK: u32 = 0x2E2E35;
/// There is no accent colour. Highlights, links and the open page are white.
const ACCENT: u32 = 0xFFFFFF;
/// A filled button, and the same under the mouse.
const SOFT: (u32, u32) = (0xE9E9EC, 0xFFFFFF);
const BRIGHT: (u32, u32) = (0xFFFFFF, 0xFFFFFF);
/// Text on a filled button.
const ON_PRIMARY: u32 = 0x111113;
/// Problems are shown in white, without another colour.
const ERROR: u32 = 0xFFFFFF;
const GROUP: u32 = PANEL;

// Positions are for a 96 DPI screen and scaled when used.
/// The size the controls are placed for. They move when the window is another size.
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 800;
/// The smallest size where everything still fits.
const MIN: (i32, i32) = (940, 800);
const HEADER_HEIGHT: i32 = 76;
const LEFT: i32 = 32;
/// Free space at the right side.
const MARGIN: i32 = 28;
/// Free space between the edge of a card and its rows.
const INSET: i32 = 22;
const WINDOW_RADIUS: i32 = 16;
const CARD_RADIUS: i32 = 14;
const ROW: i32 = 48;
const SLIDER_ROW: i32 = 60;
/// Widths of the page tabs in the top bar.
const PAGE_WIDTHS: [i32; 7] = [86, 52, 108, 58, 78, 84, 56];
const NAV_W: i32 = 532;

/// Rows that belong together: their title, and where the first one starts and each one ends.
type Group = (&'static str, &'static [i32]);
/// Every page: its name and its groups.
const PAGES: [(&str, &[Group]); 7] = [
    ("Recording", &[("Instant replay", &[136, 196, 244]), ("Display", &[280, 328, 376, 424, 472, 520]), ("Quality", &[556, 616, 664, 712])]),
    ("Clips", &[]),
    ("Screenshots", &[]),
    ("Audio", &[("PC", &[136, 184, 232, 292, 352]), ("Microphone", &[388, 436, 496, 544, 592]), ("Aurora Vision", &[628, 688])]),
    ("Hotkeys", &[("Clips", &[136, 184, 232, 280, 328, 376]), ("On and off", &[412, 460])]),
    ("Settings", &[("Start", &[136, 184, 232]), ("Files", &[268, 316, 364]), ("Discord", &[400, 448, 496]), ("Performance", &[532, 580, 628]), ("Update", &[664, 712])]),
    ("Help", &[("Found a problem?", &[136, 184, 232]), ("Support", &[268, 316, 364])]),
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
const CARD: i32 = 190;
const GAP: i32 = 16;
const CAPTION: i32 = 64;
/// Where the first row of clips starts.
const CLIPS_TOP: i32 = 156;
/// The size clips' pictures are made in.
const PICTURE: (i32, i32) = (320, 180);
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

#[path = "settings_paint.rs"]
mod paint;

/// Every control, its page and its clickable area (left, top, right, bottom), in Tab order.
const ITEMS: [(Item, usize, [i32; 4]); 52] = [
    (Page(RECORDING), ALL, [0, 0, 0, 0]),
    (Page(CLIPS), ALL, [0, 0, 0, 0]),
    (Page(SCREENSHOTS), ALL, [0, 0, 0, 0]),
    (Page(SOUND), ALL, [0, 0, 0, 0]),
    (Page(HOTKEYS), ALL, [0, 0, 0, 0]),
    (Page(APP), ALL, [0, 0, 0, 0]),
    (Page(HELP), ALL, [0, 0, 0, 0]),
    (Length, RECORDING, [54, 176, 950, 192]),
    (Storage, RECORDING, [630, 202, 950, 238]),
    (Monitor, RECORDING, [630, 286, 950, 322]),
    (Stretch, RECORDING, [902, 430, 950, 466]),
    (Mouse, RECORDING, [902, 478, 950, 514]),
    (Bitrate, RECORDING, [54, 596, 950, 612]),
    (Quality, RECORDING, [630, 622, 950, 658]),
    (Resolution, RECORDING, [630, 334, 950, 370]),
    (Rate, RECORDING, [630, 382, 950, 418]),
    (Hevc, RECORDING, [902, 670, 950, 706]),
    (PcSound, SOUND, [630, 142, 950, 178]),
    (PcDevice, SOUND, [630, 190, 950, 226]),
    (PcVolume, SOUND, [54, 272, 950, 288]),
    (DiscordVolume, SOUND, [54, 332, 950, 348]),
    (MicDevice, SOUND, [630, 394, 950, 430]),
    (MicVolume, SOUND, [54, 476, 950, 492]),
    (Mic, SOUND, [902, 502, 950, 538]),
    (MicFile, SOUND, [630, 550, 950, 586]),
    (OwnVolume, SOUND, [54, 668, 950, 684]),
    (SaveKey, HOTKEYS, [790, 142, 950, 178]),
    (RecordKey, HOTKEYS, [790, 190, 950, 226]),
    (ShotKey, HOTKEYS, [790, 238, 950, 274]),
    (DiscordKey, HOTKEYS, [790, 334, 950, 370]),
    (OnOffKey, HOTKEYS, [790, 418, 950, 454]),
    (MicKey, HOTKEYS, [790, 286, 950, 322]),
    (Startup, APP, [902, 142, 950, 178]),
    (Auto, APP, [902, 190, 950, 226]),
    (Browse, APP, [332, 274, 950, 310]),
    (DesktopFolder, APP, [902, 322, 950, 358]),
    (DiscordFormat, APP, [630, 406, 950, 442]),
    (Status, APP, [902, 454, 950, 490]),
    (Recorders, APP, [790, 538, 950, 574]),
    (Boost, APP, [902, 586, 950, 622]),
    (Update, APP, [780, 670, 950, 706]),
    (Report, HELP, [790, 142, 950, 178]),
    (Log, HELP, [790, 190, 950, 226]),
    (Discord, HELP, [790, 274, 950, 310]),
    (Donate, HELP, [790, 322, 950, 358]),
    (Games, CLIPS, [632, 78, 830, 114]),
    (Folder, CLIPS, [842, 78, 972, 114]),
    (Save, ALL, [0, 0, 0, 0]),
    (Cancel, ALL, [0, 0, 0, 0]),
    (Minimize, ALL, [0, 0, 0, 0]),
    (Maximize, ALL, [0, 0, 0, 0]),
    (Close, ALL, [0, 0, 0, 0]),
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
        if self.footer { self.height - 68 } else { self.height }
    }

    /// Where the row of page tabs starts in the top bar.
    fn nav_start(self) -> i32 {
        let most = (self.width - 130 - NAV_W - 12).max(200);
        ((self.width - NAV_W) / 2).clamp(200, most)
    }

    fn nav_box(self) -> [i32; 4] {
        let start = self.nav_start();
        [start, 14, start + NAV_W, 62]
    }

    fn item_box(item: Item) -> [i32; 4] {
        ITEMS.iter().find(|(i, ..)| *i == item).unwrap().2
    }

    fn area(self, item: Item) -> [i32; 4] {
        let dx = self.width - WIDTH;
        if let TrimPlay | TrimStart | TrimStop | TrimSave | TrimBack = item {
            let (r, t) = (self.right(), self.trim_box()[3]);
            return match item {
                TrimPlay => self.trim_box(),
                TrimStart => [self.cut_at(self.cut.0) - 14, t + 40, self.cut_at(self.cut.0), t + 68],
                TrimStop => [self.cut_at(self.cut.1), t + 40, self.cut_at(self.cut.1) + 14, t + 68],
                TrimSave => [r - 112, t + 82, r, t + 116],
                _ => [r - 196, t + 82, r - 120, t + 116],
            };
        }
        if let Select | SelectAll | SelectStop | DeleteSelected = item {
            let (r, t) = (self.right(), self.height - 54);
            return match item {
                // Next to how many clips there are.
                Select => [r - 72, CLIPS_TOP - 34 - self.scroll, r, CLIPS_TOP - 8 - self.scroll],
                SelectAll => [r - 330, t, r - 246, t + 36],
                SelectStop => [r - 238, t, r - 174, t + 36],
                _ => [r - 166, t, r, t + 36],
            };
        }
        if let Play(n) | ForDiscord(n) | Delete(n) | DeleteCopy(n) | Trim(n) = item {
            let [l, t, r, b] = self.card(n);
            let icons = b - 34;
            return match item {
                Delete(_) => [r - 30, icons, r - 2, icons + 28],
                ForDiscord(_) => [r - 60, icons, r - 32, icons + 28],
                Trim(_) => [r - 90, icons, r - 62, icons + 28],
                DeleteCopy(_) => [r - 120, icons, r - 92, icons + 28],
                _ => [l, t, r, b],
            };
        }
        match item {
            Page(n) => {
                let x = self.nav_start() + 5 + PAGE_WIDTHS[..n].iter().sum::<i32>();
                [x, 15, x + PAGE_WIDTHS[n], 61]
            }
            Minimize => [self.width - 130, 20, self.width - 94, 56],
            Maximize => [self.width - 92, 20, self.width - 56, 56],
            Close => [self.width - 54, 20, self.width - 18, 56],
            Save => [self.width - 126, self.height - 58, self.width - 28, self.height - 18],
            Cancel => [self.width - 234, self.height - 58, self.width - 138, self.height - 18],
            Length | Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume => {
                let [l, t, r, b] = Self::item_box(item);
                [l, t, r + dx, b]
            }
            _ => {
                let [l, t, r, b] = Self::item_box(item);
                [l + dx, t, r + dx, b]
            }
        }
    }

    /// Where the name of a setting is. Sliders have it above them.
    fn name_area(self, item: Item) -> [i32; 4] {
        let [l, t, r, b] = self.area(item);
        match item {
            Length | Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume => [LEFT + INSET, t - 36, r, t - 16],
            _ => [LEFT + INSET, t, (l - 14).max(LEFT + INSET + 40), b],
        }
    }

    /// The picture of the clip that is being trimmed. What is under it needs the rest.
    fn trim_box(self) -> [i32; 4] {
        let height = ((self.right() - LEFT) * 9 / 16).min(self.bottom() - 132 - 132);
        [LEFT, 132, self.right(), 132 + height]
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
