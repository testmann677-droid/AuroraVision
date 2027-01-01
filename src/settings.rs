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
include!("settings_data.rs");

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
    [(19, 600, "Segoe UI"), (15, 400, "Segoe UI"), (13, 400, "Segoe UI"), (25, 600, "Segoe UI"), (18, 400, "Segoe MDL2 Assets")].map(|(size, weight, face)| {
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

include!("settings_impl.rs");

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
#[path = "settings_tests.rs"]
mod tests;
