//! Soft, quick notes with a little echo. Made when they are played, so no sound file is needed.

use std::f32::consts::TAU;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
use windows::core::PCWSTR;

const RATE: usize = 44_100;
/// Silence first, because Bluetooth earbuds miss the start of a sound while they wake up.
const WAKE: f32 = 0.4;
/// Seconds between two notes, how fast the last one fades, and the time left for the echo.
const GAP: f32 = 0.035;
const FADE: f32 = 0.15;
const TAIL: f32 = 1.3;
/// The lowest note, a D.
const BASE: f32 = 293.665;
const ECHO: f32 = 0.3;
/// Delay in seconds and strength of each reflection.
const REFLECTIONS: [(f32, f32); 4] = [(0.0297, 0.74), (0.0371, 0.71), (0.0411, 0.69), (0.0437, 0.67)];

pub struct Sound {
    /// Semitones above `BASE`.
    notes: &'static [i32],
    /// The loudest moment, where 1 is the most a file can hold.
    volume: f32,
}

pub const SAVED: Sound = Sound { notes: &[0, 4, 7, 11, 14], volume: 0.3 };
pub const ON: Sound = Sound { notes: &[0, 7], volume: 0.2 };
pub const OFF: Sound = Sound { notes: &[7, 0], volume: 0.2 };
pub const PROBLEM: Sound = Sound { notes: &[1, 0, 1, 0], volume: 0.3 };

/// Returns when the sound has faded out. `volume` is in percent.
pub fn play(mut sound: Sound, volume: u32) {
    if volume == 0 {
        return;
    }
    sound.volume *= volume as f32 / 100.0;
    let file = wav(&samples(&sound));
    let _ = unsafe { PlaySoundW(PCWSTR(file.as_ptr() as _), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
}

fn samples(sound: &Sound) -> Vec<i16> {
    let rate = RATE as f32;
    let mut dry = vec![0f32; ((WAKE + GAP * sound.notes.len() as f32 + TAIL) * rate) as usize];
    for (n, note) in sound.notes.iter().enumerate() {
        let hz = BASE * 2f32.powf(*note as f32 / 12.0);
        let last = n + 1 == sound.notes.len();
        let (loud, fade) = if last { (0.3, FADE) } else { (0.24, FADE * 0.4) };
        let start = WAKE + n as f32 * GAP;
        for (i, out) in dry.iter_mut().enumerate().skip((start * rate).ceil() as usize) {
            let t = i as f32 / rate - start;
            let tone = (TAU * hz * t).sin() * (-t / fade).exp();
            let overtone = 0.08 * (TAU * hz * 2.0 * t).sin() * (-t / (fade * 0.6)).exp();
            // The short rise avoids a click.
            *out += (tone + overtone) * loud * (t / 0.003).min(1.0);
        }
    }
    let mut all = dry.clone();
    for (delay, strength) in REFLECTIONS {
        let delay = (delay * rate).round() as usize;
        let mut line = vec![0f32; dry.len()];
        let mut soft = 0.0;
        for i in 0..dry.len() {
            let back = if i >= delay { line[i - delay] } else { 0.0 };
            soft += 0.45 * (back - soft);
            line[i] = dry[i] + strength * soft;
            all[i] += ECHO * 0.5 * strength * soft;
        }
    }
    let count = all.len();
    for (i, v) in all.iter_mut().enumerate() {
        *v *= ((count - i - 1) as f32 / (rate * 0.15)).min(1.0);
    }
    let peak = all.iter().fold(0f32, |p, v| p.max(v.abs()));
    all.iter().map(|v| (v / peak * sound.volume * i16::MAX as f32) as i16).collect()
}
/// A 16-bit mono WAV file in memory.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut file = Vec::with_capacity(44 + size as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + size).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend_from_slice(&(RATE as u32).to_le_bytes());
    file.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    file.extend_from_slice(b"\x02\0\x10\0data");
    file.extend_from_slice(&size.to_le_bytes());
    file.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_not_too_loud_and_start_and_end_without_a_click() {
        for (name, sound) in [("saved", SAVED), ("on", ON), ("off", OFF), ("problem", PROBLEM)] {
            let s = samples(&sound);
            let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!((6_000..10_000).contains(&peak), "{name}: peak {peak}");
            assert!(s[0].abs() < 50 && s.last().unwrap().abs() < 50);
            assert_eq!(wav(&s).len(), 44 + s.len() * 2);
            // To listen to them, set AURORA_TONES to a folder.
            if let Some(folder) = std::env::var_os("AURORA_TONES") {
                std::fs::write(std::path::Path::new(&folder).join(name).with_extension("wav"), wav(&s)).unwrap();
            }
        }
    }
}