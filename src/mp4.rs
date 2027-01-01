use crate::audio::{BLOCK, RATE, mix};
use crate::buffer::{Event, Packet, SECOND, Snapshot, Sound, VideoFormat};
use crate::config::Apart;
use crate::pack::Packed;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{HSTRING, Result};

pub struct Mp4Writer {
    writer: IMFSinkWriter,
    video: u32,
    audio: u32,
    /// If the microphone is kept apart: tracks with only the sound of the PC and only the microphone.
    tracks: Vec<u32>,
    /// The same as files, because CapCut may show only the first track.
    parts: Vec<(IMFSinkWriter, u32)>,
    frame: i64,
    /// Time of the first keyframe, which becomes 0 in the file.
    base: Option<i64>,
    /// Sound that arrived before the first keyframe did.
    early_audio: Vec<Sound>,
}

pub fn pack(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

/// Shared by the encoder output and the MP4 track, so both agree on size, speed and colour.
pub fn set_video_attributes(t: &IMFMediaType, width: u32, height: u32, fps: u32) -> Result<()> {
    unsafe {
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)
    }
}

pub fn sample(time: i64, duration: i64, key: bool, data: &[u8]) -> Result<IMFSample> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut to = std::ptr::null_mut();
        buffer.Lock(&mut to, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(data.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        if key {
            sample.SetUINT32(&MFSampleExtension_CleanPoint, 1)?;
        }
        Ok(sample)
    }
}

/// What the sound takes, in bytes a second.
const SOUND: u32 = 24_000;
/// Of several tracks Windows plays the one that takes the most, and others the first. So these take less than the one with everything.
const EXTRA: u32 = 20_000;

/// Adds a sound track, compressed on the way in.
unsafe fn add_sound(writer: &IMFSinkWriter, rate: u32) -> Result<u32> {
    let audio_type = |subtype, bytes_per_second| -> Result<IMFMediaType> {
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
            Ok(t)
        }
    };
    unsafe {
        let track = writer.AddStream(&audio_type(&MFAudioFormat_AAC, rate)?)?;
        let pcm = audio_type(&MFAudioFormat_PCM, (RATE * BLOCK) as u32)?;
        pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, BLOCK as u32)?;
        writer.SetInputMediaType(track, &pcm, None)?;
        Ok(track)
    }
}

/// The files with only the sound of the PC and only the microphone, next to a clip.
pub fn part_names(clip: &Path) -> [PathBuf; 2] {
    let name = clip.file_stem().unwrap_or_default().to_string_lossy();
    ["Game", "Microphone"].map(|part| clip.with_file_name(format!("{name} {part}.m4a")))
}

impl Mp4Writer {
    pub fn new(path: &Path, f: &VideoFormat, apart: Apart) -> Result<Self> {
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.unwrap();
            attributes.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &attributes)?;

            // Same type in and out: the video is copied into the file, not encoded again.
            let kind = MFCreateMediaType()?;
            set_video_attributes(&kind, f.width, f.height, f.fps)?;
            kind.SetGUID(&MF_MT_SUBTYPE, if f.hevc { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 })?;
            kind.SetUINT32(&MF_MT_AVG_BITRATE, f.bitrate)?;
            kind.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &f.header)?;
            let video = writer.AddStream(&kind)?;
            writer.SetInputMediaType(video, &kind, None)?;

            let audio = add_sound(&writer, SOUND)?;
            let more = if apart == Apart::Tracks { 2 } else { 0 };
            let tracks = (0..more).map(|_| add_sound(&writer, EXTRA)).collect::<Result<_>>()?;
            let mut parts = Vec::new();
            for part in part_names(path).into_iter().filter(|_| apart == Apart::Files) {
                let writer = MFCreateSinkWriterFromURL(&HSTRING::from(part.as_path()), None, &attributes)?;
                let track = add_sound(&writer, SOUND)?;
                writer.BeginWriting()?;
                parts.push((writer, track));
            }

            writer.BeginWriting()?;
            Ok(Mp4Writer { writer, video, audio, tracks, parts, frame: SECOND / f.fps as i64, base: None, early_audio: Vec::new() })
        }
    }

    fn write(&self, stream: u32, time: i64, duration: i64, key: bool, data: &[u8]) -> Result<()> {
        unsafe { self.writer.WriteSample(stream, &sample(time, duration, key, data)?) }
    }

    pub fn write_video(&mut self, p: &Packet) -> Result<()> {
        if self.base.is_none() && !p.key {
            return Ok(());
        }
        let base = *self.base.get_or_insert(p.pts);
        for a in std::mem::take(&mut self.early_audio) {
            self.write_audio(&a)?;
        }
        self.write(self.video, p.pts - base, self.frame, p.key, &p.data)
    }

    pub fn write_audio(&mut self, s: &Sound) -> Result<()> {
        let Some(base) = self.base else {
            self.early_audio.push(s.clone());
            return Ok(());
        };
        let (pc, Some(mic)) = s else { return write_sound(&self.writer, self.audio, base, &s.0) };
        write_sound(&self.writer, self.audio, base, &mix(pc.clone(), &mut [mic.clone()].into(), 100))?;
        for (track, p) in self.tracks.iter().zip([pc, mic]) {
            write_sound(&self.writer, *track, base, p)?;
        }
        for ((writer, track), p) in self.parts.iter().zip([pc, mic]) {
            write_sound(writer, *track, base, p)?;
        }
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        for (writer, _) in &self.parts {
            // The clip itself matters more.
            if let Err(e) = unsafe { writer.Finalize() } {
                crate::log(&format!("Sound file: {}", e.message()));
            }
        }
        unsafe { self.writer.Finalize() }
    }
}

fn write_sound(writer: &IMFSinkWriter, track: u32, base: i64, p: &Packet) -> Result<()> {
    // Cut off sound from before the first frame.
    let early = ((base - p.pts).max(0) * RATE / SECOND * BLOCK) as usize;
    if early >= p.data.len() {
        return Ok(());
    }
    let data = &p.data[early..];
    let duration = data.len() as i64 / BLOCK * SECOND / RATE;
    unsafe { writer.WriteSample(track, &sample((p.pts - base).max(0), duration, false, data)?) }
}

/// `<folder>\<kind> 2026-12-27 18-30-05.<extension>`, with a number added if that name is taken.
pub fn new_path(folder: &Path, kind: &str, extension: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let t = unsafe { GetLocalTime() };
    let name = format!(
        "{kind} {}-{:02}-{:02} {:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name} ({n}).{extension}"));
        n += 1;
    }
    Ok(path)
}

pub fn save_replay(folder: &Path, kind: &str, s: Snapshot) -> std::result::Result<PathBuf, String> {
    let path = new_path(folder, kind, "mp4").map_err(|e| e.to_string())?;
    let write = || -> Result<()> {
        let mut w = Mp4Writer::new(&path, &s.format, s.apart)?;
        let mut audio = s.audio.iter().peekable();
        for v in &s.video {
            w.write_video(&v.load()?)?;
            while let Some(a) = audio.next_if(|a| a.0.pts <= v.pts) {
                w.write_audio(&(a.0.open(), a.1.as_ref().map(Packed::open)))?;
            }
        }
        w.finish()
    };
    write().map_err(|e| e.message().to_string())?;
    Ok(path)
}

/// Writes events until the sender is dropped. A display change starts a new file.
pub fn record(folder: &Path, kind: &str, events: Receiver<Event>) -> std::result::Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut writer: Option<Mp4Writer> = None;
    let text = |e: windows::core::Error| e.message().to_string();
    for event in events {
        match event {
            Event::Format(f, apart) => {
                if let Some(w) = writer.take() {
                    w.finish().map_err(text)?;
                }
                let path = new_path(folder, kind, "mp4").map_err(|e| e.to_string())?;
                writer = Some(Mp4Writer::new(&path, &f, apart).map_err(text)?);
                files.push(path);
            }
            Event::Video(p) => {
                if let Some(w) = &mut writer {
                    w.write_video(&p).map_err(text)?;
                }
            }
            Event::Audio(p) => {
                if let Some(w) = &mut writer {
                    w.write_audio(&p).map_err(text)?;
                }
            }
        }
    }
    if let Some(w) = writer {
        w.finish().map_err(text)?;
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::core::{BOOL, GUID, Interface};

    /// How loud every sound track is and whether Windows plays it, in the order of the file.
    unsafe fn tracks(clip: &Path) -> Vec<(i32, bool)> {
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(clip), None).unwrap();
            let mut source = std::ptr::null_mut();
            reader.GetServiceForStream(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &GUID::zeroed(), &IMFMediaSource::IID, &mut source).unwrap();
            let about = IMFMediaSource::from_raw(source).CreatePresentationDescriptor().unwrap();
            let pcm = MFCreateMediaType().unwrap();
            pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
            pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
            let sounds = (0..about.GetStreamDescriptorCount().unwrap()).rev().filter(|s| {
                reader.GetNativeMediaType(*s, 0).unwrap().GetGUID(&MF_MT_MAJOR_TYPE).unwrap() == MFMediaType_Audio
            });
            let of = |stream: u32| {
                let (mut played, mut descriptor) = (BOOL(0), None);
                about.GetStreamDescriptorByIndex(stream, &mut played, &mut descriptor).unwrap();
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).unwrap();
                reader.SetStreamSelection(stream, true).unwrap();
                reader.SetCurrentMediaType(stream, None, &pcm).unwrap();
                reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64)).unwrap();
                let (mut sum, mut count) = (0, 0);
                loop {
                    let (mut flags, mut sample) = (0, None);
                    reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).unwrap();
                    let Some(sample) = sample else { break (sum / count, played.as_bool()) };
                    let buffer = sample.ConvertToContiguousBuffer().unwrap();
                    let (mut data, mut bytes) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut data, None, Some(&mut bytes)).unwrap();
                    for v in std::slice::from_raw_parts(data as *const i16, bytes as usize / 2) {
                        (sum, count) = (sum + (*v as i32).abs(), count + 1);
                    }
                    buffer.Unlock().unwrap();
                }
            };
            sounds.map(of).collect()
        }
    }

    #[test]
    fn players_choose_the_sound_with_everything() {
        let folder = std::env::temp_dir().join(format!("aurora-tracks-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (clip, video) = (folder.join("clip.mp4"), VideoFormat {
            width: 64,
            height: 64,
            fps: 10,
            bitrate: 100_000,
            hevc: false,
            // The SPS and PPS of a small H.264 video.
            header: vec![0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x0A, 0xDA, 0x11, 0xA1, 0, 0, 3, 0, 1, 0, 0, 3, 0, 0x14, 0x8F, 0x12, 0x26, 0xA0, 0, 0, 0, 1, 0x68, 0xCE, 0x0F, 0xC8],
        });
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let mut writer = Mp4Writer::new(&clip, &video, Apart::Tracks).unwrap();
            for i in 0..20 {
                let pts = i * SECOND / 10;
                writer.write_video(&Packet { pts, key: i % 10 == 0, data: vec![0, 0, 0, 1, 0x65, 0x88, 0x84].into() }).unwrap();
                // A tone of 480 Hz.
                let sound = |loud: i16| {
                    let data = (0..RATE / 10 * 2).flat_map(|n| if n / 2 % 100 < 50 { loud } else { -loud }.to_le_bytes());
                    Packet { pts, key: false, data: data.collect() }
                };
                // Together they nearly cancel out, so the one with everything is the quietest.
                writer.write_audio(&(sound(8000), Some(sound(-6000)))).unwrap();
            }
            writer.finish().unwrap();
            // A shorter clip keeps all of that, also when it is cut again.
            let [shorter, again] = ["shorter.mp4", "again.mp4"].map(|n| folder.join(n));
            crate::trim::cut_file(&clip, &shorter, 0, SECOND * 3 / 2, None).unwrap();
            crate::trim::cut_file(&shorter, &again, 0, SECOND, None).unwrap();
            for clip in [clip, shorter, again] {
                let all @ [(together, first), (pc, second), (mic, third)] = tracks(&clip)[..].try_into().unwrap();
                assert!(together < 3000 && mic > 4000 && pc > mic + 500, "{all:?}");
                assert_eq!([first, second, third], [true, false, false], "{all:?}");
            }
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
