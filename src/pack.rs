//! Keeps the sound of the replay in about half the memory, without losing anything. Each number is stored as how far it
//! is from what the two before it let expect, with only as many bits as its neighbours need.

use crate::buffer::Packet;
use std::sync::Arc;

/// Numbers that share one width.
const GROUP: usize = 32;
/// Enough for the width of a number: the largest needs 20 bits.
const WIDTH: u32 = 5;

/// 16-bit stereo sound.
#[derive(Clone)]
pub struct Packed {
    pub pts: i64,
    /// In bytes, before packing.
    length: usize,
    data: Arc<[u8]>,
}

/// What comes next when the last two numbers were `a` and `b`: 0, the same again, or on along the same line.
fn guess(way: usize, a: i32, b: i32) -> i32 {
    [0, b, 2 * b - a][way]
}

/// Left, and how much it differs from right.
fn sides(data: &[u8]) -> [Vec<i32>; 2] {
    let frames = data.chunks_exact(4).map(|f| (i16::from_le_bytes([f[0], f[1]]) as i32, i16::from_le_bytes([f[2], f[3]]) as i32));
    frames.map(|(left, right)| (left, left - right)).unzip::<_, _, Vec<_>, Vec<_>>().into()
}

impl Packed {
    pub fn new(p: &Packet) -> Self {
        let whole = p.data.len() / 4 * 4;
        let mut bits = Bits::default();
        for side in sides(&p.data[..whole]) {
            let mut sums = [0u64; 3];
            let (mut a, mut b) = (0, 0);
            for &n in &side {
                for (way, sum) in sums.iter_mut().enumerate() {
                    *sum += (n - guess(way, a, b)).unsigned_abs() as u64;
                }
                (a, b) = (b, n);
            }
            let way = (0..3).min_by_key(|w| sums[*w]).unwrap();
            bits.put(way as u32, 2);
            (a, b) = (0, 0);
            for group in side.chunks(GROUP) {
                let mut off = [0u32; GROUP];
                for (off, &n) in off.iter_mut().zip(group) {
                    let d = n - guess(way, a, b);
                    // Small ones stay small below zero too.
                    *off = (d << 1 ^ d >> 31) as u32;
                    (a, b) = (b, n);
                }
                let width = 32 - off.iter().fold(0, |all, o| all | o).leading_zeros();
                bits.put(width, WIDTH);
                off[..group.len()].iter().for_each(|o| bits.put(*o, width));
            }
        }
        bits.end();
        bits.bytes.extend_from_slice(&p.data[whole..]);
        Packed { pts: p.pts, length: p.data.len(), data: bits.bytes.into() }
    }

    pub fn open(&self) -> Packet {
        let (frames, rest) = (self.length / 4, self.length % 4);
        let (packed, rest) = self.data.split_at(self.data.len() - rest);
        let mut bits = Bits { bytes: packed.to_vec(), ..Default::default() };
        let [left, apart] = [0; 2].map(|_| {
            let way = bits.take(2) as usize;
            let (mut side, mut width) = (Vec::with_capacity(frames), 0);
            let (mut a, mut b) = (0, 0);
            for n in 0..frames {
                if n % GROUP == 0 {
                    width = bits.take(WIDTH);
                }
                let off = bits.take(width);
                let number = guess(way, a, b) + ((off >> 1) as i32 ^ -((off & 1) as i32));
                side.push(number);
                (a, b) = (b, number);
            }
            side
        });
        let mut data = Vec::with_capacity(self.length);
        for (left, apart) in left.into_iter().zip(apart) {
            data.extend_from_slice(&(left as i16).to_le_bytes());
            data.extend_from_slice(&((left - apart) as i16).to_le_bytes());
        }
        data.extend_from_slice(rest);
        Packet { pts: self.pts, key: false, data: data.into() }
    }
}

/// A row of bits, either written or read from the start.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    at: usize,
    /// Bits that are not in `bytes` yet, or already out of it.
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, width: u32) {
        self.held |= (value as u64) << self.count;
        self.count += width;
        if self.count >= 32 {
            self.bytes.extend_from_slice(&(self.held as u32).to_le_bytes());
            self.held >>= 32;
            self.count -= 32;
        }
    }

    fn end(&mut self) {
        let left = self.count.div_ceil(8) as usize;
        self.bytes.extend_from_slice(&self.held.to_le_bytes()[..left]);
    }

    fn take(&mut self, width: u32) -> u32 {
        while self.count < width {
            self.held |= (self.bytes.get(self.at).copied().unwrap_or(0) as u64) << self.count;
            self.at += 1;
            self.count += 8;
        }
        let value = self.held & ((1 << width) - 1);
        self.held >>= width;
        self.count -= width;
        value as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(data: Vec<u8>) -> Packet {
        Packet { pts: 5, key: false, data: data.into() }
    }

    #[test]
    fn sound_comes_back_the_same() {
        let mut seed = 1u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as u16 as i16
        };
        let noise: Vec<i16> = (0..960).map(|_| random()).collect();
        // The largest jumps there are, on both sides and against each other.
        let jumps: Vec<i16> = (0..960).map(|n| [i16::MIN, i16::MAX, i16::MAX, i16::MIN][n % 4]).collect();
        let slow: Vec<i16> = (0..960).map(|n| [i16::MIN, i16::MAX][n / 2 / 50 % 2 ^ n % 2]).collect();
        let tone: Vec<i16> = (0..960).map(|n| ((n / 2) as f64 * 0.05).sin().mul_add(9000.0, 0.0) as i16).collect();
        for sound in [noise, jumps, slow, tone, vec![0; 960], vec![-1; 960], vec![]] {
            let all: Vec<u8> = sound.iter().flat_map(|n| n.to_le_bytes()).collect();
            // Also ones that end in the middle of a group or of a frame.
            for length in [all.len(), all.len() / 3, all.len().min(4), all.len().min(1), 0] {
                let p = packet(all[..length].to_vec());
                let back = Packed::new(&p).open();
                assert!(back.pts == 5 && back.data == p.data, "{length} of {}", all.len());
            }
        }
    }

    #[test]
    fn packed_sound_is_smaller() {
        let tone: Vec<u8> = (0..480).flat_map(|n| [((n as f64 * 0.05).sin() * 9000.0) as i16; 2]).flat_map(i16::to_le_bytes).collect();
        assert!(Packed::new(&packet(tone)).data.len() < 1920 / 2);
        assert!(Packed::new(&packet(vec![0; 1920])).data.len() < 30, "silence");
    }

    /// Needs a file with 48 kHz stereo sound in PCM.
    #[test]
    #[ignore]
    fn time_on_real_sound() {
        let all = std::fs::read(std::env::var("PCM").unwrap()).unwrap();
        let parts: Vec<Packet> = all.chunks(1920).map(|c| packet(c.to_vec())).collect();
        let b = std::time::Instant::now();
        let packed: Vec<Packed> = parts.iter().map(Packed::new).collect();
        let pack = b.elapsed();
        let b = std::time::Instant::now();
        let same = packed.iter().zip(&parts).all(|(p, o)| p.open().data == o.data);
        let size: usize = packed.iter().map(|p| p.data.len()).sum();
        println!("{} seconds: {pack:?} to pack, {:?} to open, {:.1} of {:.1} MB", parts.len() / 100, b.elapsed(), size as f64 / 1e6, all.len() as f64 / 1e6);
        assert!(same);
    }
}
