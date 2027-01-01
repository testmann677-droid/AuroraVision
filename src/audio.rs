use crate::buffer::{Packet, SECOND, Shared};
use crate::config::{Apart, Config};
use crate::game::{self, Game};
use crate::now;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::System::Variant::VT_BLOB;
use windows::Win32::Foundation::{ERROR_TIMEOUT, PROPERTYKEY};
use windows::core::{GUID, HRESULT, HSTRING, Interface, Ref, Result, implement_decl};

/// Sound is kept as 48 kHz stereo 16-bit.
pub const RATE: i64 = 48_000;
pub const BLOCK: i64 = 4;

/// Windows sends nothing while the PC is silent, so gaps are filled to keep sound and video in step.
struct Timeline {
    start: i64,
    frames: i64,
}

/// Set with a hotkey, to leave the microphone out for a while without starting over.
pub static MUTED: AtomicBool = AtomicBool::new(false);

const DRIFT: i64 = SECOND / 25;

/// Some sound devices stamp packets up to 200 ms in the future, which would put sound behind the
/// picture. A packet cannot end after it was read, so any excess is the device's offset.
#[derive(Default)]
struct Offset(i64);

impl Offset {
    fn fix(&mut self, t: i64, frames: i64, now: i64) -> i64 {
        self.0 = self.0.max(t + frames * SECOND / RATE - now);
        t - self.0
    }
}

impl Timeline {
    fn next(&self) -> i64 {
        self.start + self.frames * SECOND / RATE
    }

    fn emit(&mut self, data: &[u8], out: &mut impl FnMut(Packet)) {
        if !data.is_empty() {
            out(Packet { pts: self.next(), key: false, data: data.into() });
            self.frames += data.len() as i64 / BLOCK;
        }
    }

    fn silence_until(&mut self, t: i64, out: &mut impl FnMut(Packet)) {
        let gap = t - self.next();
        if gap > 5 * SECOND {
            // The PC was asleep. Start over instead of inventing hours of silence.
            *self = Timeline { start: t, frames: 0 };
        } else if gap > 0 {
            self.emit(&vec![0; (gap * RATE / SECOND * BLOCK) as usize], out);
        }
    }

    fn push(&mut self, t: i64, data: &[u8], out: &mut impl FnMut(Packet)) {
        let gap = t - self.next();
        if gap > DRIFT {
            self.silence_until(t, out);
        }
        let overlap = if gap < -DRIFT { (-gap * RATE / SECOND * BLOCK) as usize } else { 0 };
        self.emit(&data[overlap.min(data.len())..], out);
    }

    /// Real sound arrives within about 20 ms, so 200 ms without any means silence.
    fn idle(&mut self, now: i64, out: &mut impl FnMut(Packet)) {
        if now - self.next() > SECOND / 5 {
            self.silence_until(now - SECOND / 10, out);
        }
    }
}

/// Waits 100 ms. Windows keeps a second of sound, so collecting it rarely loses nothing and saves CPU,
/// but of a single app it only keeps 30 ms.
fn wait(game: &mut Track, mut discord: Option<&mut Track>) {
    if game.game.is_none() {
        return std::thread::sleep(Duration::from_millis(100));
    }
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(10));
        // `poll` gets the same error and handles it.
        let _ = game.collect();
        if let Some(d) = &mut discord {
            let _ = d.collect();
        }
    }
}

/// Collects what the PC plays and the microphone, mixed or apart.
pub fn run(shared: &Shared, config: &Config, stop: &AtomicBool, report: impl Fn(&str)) {
    let mut game = Track::new(eRender, config.output_device.clone());
    game.off = !config.pc_sound;
    game.game_only = config.game_only;
    let mut voice = config.mic.then(|| Track::new(eCapture, config.mic_device.clone()));
    let mut discord = (config.pc_sound && config.game_only && config.discord_sound).then(|| Track { discord: true, ..Track::new(eRender, String::new()) });
    if config.pc_sound && config.game_only {
        // A busy game must not make this late, see `wait`.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    }
    while !stop.load(Ordering::Relaxed) {
        wait(&mut game, discord.as_mut());
        if let Some(e) = game.poll() {
            crate::log(&format!("Sound: {e}"));
        }
        if let Some(d) = &mut discord {
            // Without a game everything is recorded, and Discord with it.
            d.off = game.game.is_none();
            if d.off {
                d.device = None;
            }
            if let Some(e) = d.poll() {
                crate::log(&format!("Discord sound: {e}"));
            }
        }
        if let Some(e) = voice.as_mut().and_then(Track::poll) {
            report(&format!("Check that it is plugged in and that Windows lets apps use it. {e}"));
        }
        while let Some(p) = game.packets.front() {
            // The others may arrive a little later than the game's sound.
            if [&voice, &discord].into_iter().flatten().any(|t| end(p) > t.timeline.next()) {
                break;
            }
            let mut p = louder(game.packets.pop_front().unwrap(), config.pc_volume);
            if let Some(d) = &mut discord {
                p = mix(p, &mut d.packets, config.discord_volume);
            }
            let volume = if MUTED.load(Ordering::Relaxed) { 0 } else { config.mic_volume };
            let sound = match &mut voice {
                None => (p, None),
                Some(v) if config.apart != Apart::No => {
                    let silence = Packet { data: vec![0; p.data.len()].into(), ..p };
                    let mic = mix(silence, &mut v.packets, volume);
                    (p, Some(mic))
                }
                Some(v) => (mix(p, &mut v.packets, volume), None),
            };
            shared.lock().unwrap().push_audio(sound);
        }
    }
}

fn end(p: &Packet) -> i64 {
    p.pts + p.data.len() as i64 / BLOCK * SECOND / RATE
}

/// `volume` is in percent.
fn louder(p: Packet, volume: u32) -> Packet {
    if volume == 100 {
        return p;
    }
    let mut data = p.data.to_vec();
    for a in data.chunks_exact_mut(2) {
        let sound = i16::from_le_bytes([a[0], a[1]]) as i32 * volume as i32 / 100;
        a.copy_from_slice(&(sound.clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes());
    }
    Packet { data: data.into(), ..p }
}

/// Adds the microphone to a piece of game sound, and drops the microphone packets that are used up.
pub fn mix(game: Packet, mic: &mut VecDeque<Packet>, volume: u32) -> Packet {
    let mut data = game.data.to_vec();
    for m in mic.iter() {
        let late = ((m.pts - game.pts) * RATE + SECOND / 2).div_euclid(SECOND) * BLOCK;
        let (to, from) = (late.max(0) as usize, (-late).max(0) as usize);
        if to >= data.len() || from >= m.data.len() {
            continue;
        }
        for (a, b) in data[to..].chunks_exact_mut(2).zip(m.data[from..].chunks_exact(2)) {
            let voice = i16::from_le_bytes([b[0], b[1]]) as i32 * volume as i32 / 100;
            let sum = (i16::from_le_bytes([a[0], a[1]]) as i32 + voice).clamp(i16::MIN as i32, i16::MAX as i32);
            a.copy_from_slice(&(sum as i16).to_le_bytes());
        }
    }
    let done = end(&game);
    while mic.front().is_some_and(|m| end(m) <= done) {
        mic.pop_front();
    }
    Packet { data: data.into(), ..game }
}

/// The sound of one device, without holes, whatever happens to the device.
struct Track {
    kind: EDataFlow,
    /// The id of a device, or empty for the default one.
    wanted: String,
    /// Stays silent and opens no device. The microphone still needs its clock.
    off: bool,
    /// Records only the game instead of the device, as long as one is running.
    game_only: bool,
    game: Option<Game>,
    /// Records only Discord, while it is running.
    discord: bool,
    timeline: Timeline,
    packets: VecDeque<Packet>,
    devices: Option<IMMDeviceEnumerator>,
    device: Option<Device>,
    polls: u32,
    last_error: String,
}

impl Track {
    fn new(kind: EDataFlow, wanted: String) -> Self {
        Track {
            kind,
            wanted,
            off: false,
            game_only: false,
            game: None,
            discord: false,
            timeline: Timeline { start: now(), frames: 0 },
            packets: VecDeque::new(),
            devices: None,
            device: None,
            polls: 0,
            last_error: String::new(),
        }
    }

    /// Returns an error once, when it is a new one.
    fn poll(&mut self) -> Option<String> {
        let result = if self.off { Ok(()) } else { self.read() };
        self.timeline.idle(now(), &mut |p| self.packets.push_back(p));
        // No device, or it was unplugged. The track goes on in silence, and it is tried again.
        let error = result.err()?;
        // Windows has no text for most sound errors.
        let error = if error.message().is_empty() { format!("Error {:#010x}", error.code().0) } else { error.message() };
        self.device = None;
        if error == self.last_error {
            return None;
        }
        self.last_error.clone_from(&error);
        Some(error)
    }

    fn read(&mut self) -> Result<()> {
        // Once a second, follow the user to another device.
        let check = self.polls % 10 == 0;
        self.polls += 1;
        if self.discord {
            // Looking at every process takes a few milliseconds, so only every 3 seconds.
            if self.polls % 30 == 1 && !self.game.is_some_and(|d| d.is_running()) {
                self.game = game::discord();
                self.device = self.game.map(|d| Device::of_process(d.process, String::new())).transpose()?;
            } else if self.device.is_none() && check {
                self.device = self.game.map(|d| Device::of_process(d.process, String::new())).transpose()?;
            }
            return self.collect();
        }
        if check {
            if self.devices.is_none() {
                self.devices = Some(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? });
            }
            if self.game_only {
                self.game = game::recorded().or(self.game.take().filter(Game::is_running));
            }
            if let Some(game) = self.game {
                let id = format!("game {}", game.process);
                if self.device.as_ref().is_none_or(|d| d.id != id) {
                    let everything = |e: windows::core::Error| {
                        // Windows before 2020 can't do it. All sound is better than none.
                        crate::log(&format!("Game sound only: {}", e.message()));
                        let (device, _) = find_device(self.devices.as_ref().unwrap(), self.kind, &self.wanted)?;
                        Device::open(&device, id.clone(), self.kind)
                    };
                    self.device = Some(Device::of_process(game.process, id.clone()).or_else(everything)?);
                }
                return self.collect();
            }
            let (device, id) = find_device(self.devices.as_ref().unwrap(), self.kind, &self.wanted)?;
            if self.device.as_ref().is_none_or(|d| d.id != id) {
                match Device::open(&device, id, self.kind) {
                    Ok(d) => self.device = Some(d),
                    // Another app has the chosen output for itself. The default one is better than silence until it is free.
                    Err(e) if self.kind == eRender && !self.wanted.is_empty() => {
                        let (device, id) = find_device(self.devices.as_ref().unwrap(), self.kind, "")?;
                        if self.device.as_ref().is_none_or(|d| d.id != id) {
                            crate::log(&format!("The chosen output can't be used now ({:#010x}). Recording the Windows default.", e.code().0));
                            self.device = Some(Device::open(&device, id, self.kind)?);
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        self.collect()
    }

    fn collect(&mut self) -> Result<()> {
        match &mut self.device {
            Some(d) => d.read(&mut self.timeline, &mut |p| self.packets.push_back(p)),
            None => Ok(()),
        }
    }
}

/// The wanted device, or the default one while that is not plugged in.
fn find_device(devices: &IMMDeviceEnumerator, kind: EDataFlow, wanted: &str) -> Result<(IMMDevice, String)> {
    unsafe {
        if !wanted.is_empty()
            && let Ok(device) = devices.GetDevice(&HSTRING::from(wanted))
            && device.GetState()? == DEVICE_STATE_ACTIVE
        {
            return Ok((device, wanted.into()));
        }
        let device = devices.GetDefaultAudioEndpoint(kind, eConsole)?;
        let id = id_of(&device)?;
        Ok((device, id))
    }
}

fn id_of(device: &IMMDevice) -> Result<String> {
    unsafe {
        let id = device.GetId()?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as _));
        Ok(text)
    }
}

pub fn microphones() -> Vec<(String, String)> {
    plugged_in(eCapture).unwrap_or_default()
}

/// Speakers and headsets.
pub fn outputs() -> Vec<(String, String)> {
    plugged_in(eRender).unwrap_or_default()
}

/// The id and name of every device that can be used now.
fn plugged_in(kind: EDataFlow) -> Result<Vec<(String, String)>> {
    // PKEY_Device_FriendlyName
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = devices.EnumAudioEndpoints(kind, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?)
            .map(|n| {
                let device = list.Item(n)?;
                let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&NAME)?.to_string();
                Ok((id_of(&device)?, short_name(&name).into()))
            })
            .collect()
    }
}

/// "Microphone (USB Audio)" is just "USB Audio" in a list of microphones.
fn short_name(name: &str) -> &str {
    name.strip_prefix("Microphone (").and_then(|n| n.strip_suffix(')')).unwrap_or(name)
}

struct Device {
    client: IAudioClient,
    source: IAudioCaptureClient,
    id: String,
    offset: Offset,
}

impl Device {
    fn open(device: &IMMDevice, id: String, kind: EDataFlow) -> Result<Self> {
        Self::start(unsafe { device.Activate(CLSCTX_ALL, None)? }, id, kind == eRender)
    }

    /// Records one app and everything it started. Windows does this itself, so the app is not touched.
    fn of_process(process: u32, id: String) -> Result<Self> {
        let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: process,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        // Never dropped, because that would free `wanted`.
        let mut blob = ManuallyDrop::new(PROPVARIANT::default());
        let (done, answer) = mpsc::channel();
        unsafe {
            let inner = &mut *blob.Anonymous.Anonymous;
            inner.vt = VT_BLOB;
            inner.Anonymous.blob = BLOB { cbSize: size_of_val(&wanted) as u32, pBlobData: &raw mut wanted as _ };
            let handler: IActivateAudioInterfaceCompletionHandler = Activated(done).into();
            let work = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*blob), &handler)?;
            if answer.recv_timeout(Duration::from_secs(2)).is_err() {
                return Err(ERROR_TIMEOUT.into());
            }
            let (mut result, mut client) = (HRESULT(0), None);
            work.GetActivateResult(&mut result, &mut client)?;
            result.ok()?;
            Self::start(client.ok_or(ERROR_TIMEOUT)?.cast()?, id, true)
        }
    }

    fn start(client: IAudioClient, id: String, loopback: bool) -> Result<Self> {
        unsafe {
            let format = WAVEFORMATEX {
                wFormatTag: 1, // PCM
                nChannels: 2,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: (RATE * BLOCK) as u32,
                nBlockAlign: BLOCK as u16,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            // Loopback records what a speaker plays. A microphone is recorded directly.
            let loopback = if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            let flags = loopback | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND, 0, &format, None)?;
            let source = client.GetService()?;
            client.Start()?;
            Ok(Device { client, source, id, offset: Offset::default() })
        }
    }

    fn read(&mut self, timeline: &mut Timeline, out: &mut impl FnMut(Packet)) -> Result<()> {
        unsafe {
            while self.source.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
                self.source.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut time))?;
                let size = frames as usize * BLOCK as usize;
                let t = if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 {
                    timeline.next()
                } else {
                    self.offset.fix(time as i64, frames as i64, now())
                };
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    timeline.push(t, &vec![0; size], out);
                } else {
                    timeline.push(t, std::slice::from_raw_parts(data, size), out);
                }
                self.source.ReleaseBuffer(frames)?;
            }
            Ok(())
        }
    }
}

/// Tells the waiting thread that Windows is done.
struct Activated(mpsc::Sender<()>);

implement_decl! {
    impl Activated as Activated_Impl: [IActivateAudioInterfaceCompletionHandler]
}

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = SECOND / 1000;

    /// 10 ms of sound.
    const CHUNK: [u8; 1920] = [1; 1920];

    #[test]
    fn output_has_no_holes_or_overlaps() {
        let mut t = Timeline { start: 0, frames: 0 };
        let mut packets = Vec::new();
        let mut out = |p| packets.push(p);
        t.push(3 * MS, &CHUNK, &mut out); // small jitter
        t.push(500 * MS, &CHUNK, &mut out); // half a second of silence before this
        t.idle(1000 * MS, &mut out); // filled up to 900 ms
        t.push(850 * MS, &CHUNK, &mut out); // fully covered already
        t.push(900 * MS, &CHUNK, &mut out);
        let mut next = 0;
        for p in &packets {
            assert_eq!(p.pts, next);
            next += p.data.len() as i64 / BLOCK * SECOND / RATE;
        }
        assert_eq!(next, 910 * MS);
    }

    #[test]
    fn microphone_is_added_at_the_right_time() {
        let sound = |ms: i64, frames: usize, value: i16| Packet {
            pts: ms * MS,
            key: false,
            data: value.to_le_bytes().repeat(frames * 2).into(),
        };
        // Two microphone packets: 5 to 15 ms and 15 to 25 ms.
        let mut mic = VecDeque::from([sound(5, 480, 100), sound(15, 480, 30_000)]);
        let left = |p: &Packet, ms: usize| i16::from_le_bytes([p.data[ms * 192], p.data[ms * 192 + 1]]);
        let first = mix(sound(0, 480, 10), &mut mic, 100);
        assert_eq!((left(&first, 4), left(&first, 5), left(&first, 9)), (10, 110, 110));
        assert_eq!(mic.len(), 2, "its second half is still needed");
        let second = mix(sound(10, 480, 10_000), &mut mic, 100);
        assert_eq!((left(&second, 4), left(&second, 5)), (10_100, i16::MAX)); // too loud stays at the limit
        assert_eq!(mic.len(), 1);
        assert_eq!(second.data.len(), 1920);
        let loud = |volume| left(&mix(sound(0, 480, 10), &mut VecDeque::from([sound(0, 480, -100)]), volume), 5);
        assert_eq!([0, 50, 300].map(loud), [10, -40, -290], "0 is also what a muted one gets");
    }

    #[test]
    fn the_game_can_be_quieter_and_louder() {
        let first = |volume| {
            let p = Packet { pts: 7, key: false, data: [(-20_000i16).to_le_bytes(), 300i16.to_le_bytes()].concat().into() };
            let p = louder(p, volume);
            (p.pts, i16::from_le_bytes([p.data[0], p.data[1]]), i16::from_le_bytes([p.data[2], p.data[3]]))
        };
        assert_eq!([0, 50, 100, 200].map(first), [(7, 0, 0), (7, -10_000, 150), (7, -20_000, 300), (7, i16::MIN, 600)]);
    }

    #[test]
    fn microphone_names_are_short() {
        assert_eq!(short_name("Microphone (NVIDIA Broadcast)"), "NVIDIA Broadcast");
        assert_eq!(short_name("Line In (Realtek)"), "Line In (Realtek)");
        assert_eq!(short_name("Microphone"), "Microphone");
    }

    /// Plays two very quiet tones from two other processes and records only one of them.
    #[test]
    #[ignore]
    fn only_the_game_is_heard() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let folder = std::env::temp_dir().join(format!("aurora-tones-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut apps = [500.0f64, 800.0].map(|hz| {
            let tone: Vec<i16> = (0..44_100 * 8).map(|i| ((i as f64 / 44_100.0 * hz * std::f64::consts::TAU).sin() * 200.0) as i16).collect();
            let file = folder.join(format!("{hz}.wav"));
            std::fs::write(&file, crate::sound::wav(&tone)).unwrap();
            let play = format!("(New-Object Media.SoundPlayer '{}').PlaySync()", file.display());
            std::process::Command::new("powershell").args(["-NoProfile", "-Command", &play]).spawn().unwrap()
        });
        std::thread::sleep(Duration::from_secs(3));
        let record = |game: Option<Game>| {
            let mut track = Track::new(eRender, String::new());
            track.game = game;
            for _ in 0..22 {
                wait(&mut track, None);
                assert_eq!(track.poll(), None);
            }
            // The first moment is silence, until the device is open.
            let sound: Vec<u8> = track.packets.iter().flat_map(|p| p.data.iter().copied()).skip(RATE as usize / 5 * 4).collect();
            let left: Vec<f64> = sound.chunks_exact(4).map(|c| i16::from_le_bytes([c[0], c[1]]) as f64).collect();
            // How loud a tone is.
            let loud = |hz: f64| {
                let (mut a, mut b) = (0.0, 0.0);
                for (i, v) in left.iter().enumerate() {
                    let (sin, cos) = (i as f64 / RATE as f64 * hz * std::f64::consts::TAU).sin_cos();
                    (a, b) = (a + v * sin, b + v * cos);
                }
                a.hypot(b) * 2.0 / left.len() as f64
            };
            println!("{} ms, 500 Hz {:.1}, 800 Hz {:.1}", left.len() * 1000 / RATE as usize, loud(500.0), loud(800.0));
            (loud(500.0), loud(800.0))
        };
        let (wanted, other) = record(Some(Game::of(apps[0].id())));
        let (one, two) = record(None);
        for app in &mut apps {
            let _ = app.kill();
            let _ = app.wait();
        }
        let _ = std::fs::remove_dir_all(&folder);
        // Lost pieces would make it quieter than the 200 it is played at.
        assert!(wanted > 180.0 && other < 2.0);
        assert!(one > 100.0 && two > 100.0, "everything is heard without it");
    }

    /// Needs a PC with a microphone. It opens each one for a moment and keeps nothing.
    #[test]
    #[ignore]
    fn the_chosen_device_is_used() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for (kind, list, gone) in [(eCapture, microphones(), "{0.0.1.00000000}"), (eRender, outputs(), "{0.0.0.00000000}")] {
            let opened = |wanted: &str| {
                let mut track = Track::new(kind, wanted.into());
                assert_eq!(track.poll(), None);
                track.device.as_ref().unwrap().id.clone()
            };
            let normal = opened("");
            assert!(list.iter().any(|m| m.0 == normal));
            for (id, name) in list {
                let used = opened(&id);
                println!("{name}{}", if used == id { "" } else { ": in use" });
                assert!(used == id || kind == eRender && used == normal);
            }
            assert_eq!(opened(&format!("{gone}.{{00000000-0000-0000-0000-000000000000}}")), normal, "unplugged");
        }
    }

    #[test]
    fn future_timestamps_are_pulled_back() {
        let mut o = Offset::default();
        assert_eq!(o.fix(80 * MS, 480, 100 * MS), 80 * MS); // normal device, untouched
        assert_eq!(o.fix(300 * MS, 480, 110 * MS), 100 * MS); // 200 ms ahead
        assert_eq!(o.fix(310 * MS, 480, 130 * MS), 110 * MS); // same offset when read late
    }

    #[test]
    fn sound_that_is_off_is_silence_without_a_device() {
        let mut track = Track::new(eRender, String::new());
        track.off = true;
        track.timeline.start -= SECOND;
        assert_eq!(track.poll(), None);
        assert!(track.device.is_none());
        let sound: Vec<u8> = track.packets.iter().flat_map(|p| p.data.iter().copied()).collect();
        let ms = sound.len() as i64 / BLOCK * 1000 / RATE;
        assert!((895..1000).contains(&ms), "{ms} ms");
        assert!(sound.iter().all(|b| *b == 0));
    }

    #[test]
    fn sleep_restarts_the_clock() {
        let mut t = Timeline { start: 0, frames: 0 };
        let mut count = 0;
        t.idle(3600 * SECOND, &mut |_| count += 1);
        assert_eq!(count, 0);
        assert_eq!(t.next(), 3600 * SECOND - SECOND / 10);
    }
}
