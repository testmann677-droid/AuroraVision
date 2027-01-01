//! The encoder in NVIDIA's driver, asked directly. Windows can use the same encoder, but not its B-frames, which look
//! much better in small files, and recording through Windows takes a third more CPU. The layouts and numbers come from NVIDIA's nvEncodeAPI.h.

use crate::buffer::{Packet, SECOND};
use crate::scale::{self, Scaler, Target};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::null_mut;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Error, GUID, Interface, Result, s, w};

const API: u32 = 13 | 1 << 24;

const fn version(n: u32) -> u32 {
    API | n << 16 | 7 << 28
}

/// Some structures also have this in their version.
const EXTENDED: u32 = 1 << 31;

const HEVC: GUID = GUID::from_u128(0x790cdc88_4522_4d7b_9425_bda9975f7603);
const H264: GUID = GUID::from_u128(0x6bc82762_4e63_4ca4_aa85_1e50f321f6bf);
const H264_HIGH: GUID = GUID::from_u128(0xe7cbc309_4f7a_4b89_af2a_d537c92be310);
const HEVC_MAIN: GUID = GUID::from_u128(0xb514c39a_b55b_40fa_878f_f1253b4dfdec);
const PRESET_P5: GUID = GUID::from_u128(0x21c6e6b4_297a_4cba_998f_b6cbde72ade3);
/// A third less work for the chip than P3 and Windows' way. It only looks a little worse at low bit rates.
const PRESET_P1: GUID = GUID::from_u128(0xfc0a8d3e_45f8_4cf8_80c7_298871590ebf);
const HIGH_QUALITY: u32 = 1;
const LOW_LATENCY: u32 = 2;
const VARIABLE_BITRATE: u32 = 1;
const NV12: u32 = 1;
const WHOLE_FRAME: u32 = 1;
const KEYFRAME: u32 = 3;
const END_OF_STREAM: u32 = 8;
const NEED_MORE_INPUT: i32 = 17;
const MAX_B_FRAMES: u32 = 0;

// Places in `RateControl::rest`. The lookahead is the upper half of its number.
const LOOKAHEAD: usize = 12;
const MULTI_PASS: usize = 15;
/// How many older frames the encoder keeps, in `HevcConfig::refresh_to_layers` and `H264Config::planes_to_slices`.
const HEVC_KEPT: usize = 2;
const H264_KEPT: usize = 12;
/// In `RateControl::switches`.
const TEMPORAL_AQ: u32 = 1 << 8;

// Places in the driver's list of functions.
const GET_CAPS: usize = 7;
const INITIALIZE: usize = 11;
const CREATE_BITSTREAM: usize = 14;
const DESTROY_BITSTREAM: usize = 15;
const ENCODE_PICTURE: usize = 16;
const LOCK_BITSTREAM: usize = 17;
const UNLOCK_BITSTREAM: usize = 18;
const GET_SEQUENCE_PARAMS: usize = 22;
const REGISTER_EVENT: usize = 23;
const UNREGISTER_EVENT: usize = 24;
const MAP_INPUT: usize = 25;
const UNMAP_INPUT: usize = 26;
const DESTROY_ENCODER: usize = 27;
const OPEN_SESSION: usize = 29;
const REGISTER_RESOURCE: usize = 30;
const UNREGISTER_RESOURCE: usize = 31;
const GET_PRESET_CONFIG: usize = 39;

type Pointer = *mut c_void;

#[repr(C)]
struct Functions {
    version: u32,
    reserved: u32,
    list: [Pointer; 318],
}

#[repr(C)]
struct Caps {
    version: u32,
    which: u32,
    reserved: [u32; 62],
}

#[repr(C)]
struct OpenSession {
    version: u32,
    device_type: u32,
    device: Pointer,
    reserved: Pointer,
    api: u32,
    reserved1: [u32; 253],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct RateControl {
    version: u32,
    mode: u32,
    constant_qp: [u32; 3],
    average: u32,
    max: u32,
    buffer: u32,
    buffer_start: u32,
    switches: u32,
    rest: [u32; 22],
}

#[repr(C)]
struct Colors {
    overscan: [u32; 2],
    signal_present: u32,
    format: u32,
    full_range: u32,
    description_present: u32,
    primaries: u32,
    transfer: u32,
    matrix: u32,
    rest: [u32; 19],
}

#[repr(C)]
struct HevcConfig {
    level_to_switches: [u32; 5],
    keyframe_period: u32,
    refresh_to_layers: [u32; 10],
    colors: Colors,
    rest: [u32; 218],
    // The driver's structure is a union, and another codec needs the most room.
    reserved: [Pointer; 93],
}

#[repr(C)]
struct H264Config {
    switches_to_level: [u32; 2],
    keyframe_period: u32,
    planes_to_slices: [u32; 15],
    colors: Colors,
    rest: [u32; 216],
    reserved: [Pointer; 93],
}

#[repr(C)]
struct Config {
    version: u32,
    profile: GUID,
    gop: u32,
    /// 1 without B-frames, 2 with one between the others, and so on.
    interval: i32,
    monochrome: u32,
    field_mode: u32,
    motion_precision: u32,
    rate: RateControl,
    hevc: HevcConfig,
    reserved: [u32; 278],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct PresetConfig {
    version: u32,
    reserved: u32,
    config: Config,
    reserved1: [u32; 256],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct Initialize {
    version: u32,
    codec: GUID,
    preset: GUID,
    size: [u32; 2],
    shape: [u32; 2],
    fps: [u32; 2],
    asynchronous: u32,
    /// The driver decides which frames become B-frames.
    decides_types: u32,
    switches: u32,
    private_size: u32,
    reserved: u32,
    private: Pointer,
    config: *mut Config,
    max_size: [u32; 2],
    hints: [u32; 8],
    tuning: u32,
    rest: [u32; 287],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct SequenceParams {
    version: u32,
    room: u32,
    ids: [u32; 2],
    data: Pointer,
    length: *mut u32,
    reserved: [u32; 250],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct CreateBitstream {
    version: u32,
    old: [u32; 3],
    bitstream: Pointer,
    old_pointer: Pointer,
    reserved: [u32; 58],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct Event {
    version: u32,
    reserved: u32,
    event: HANDLE,
    rest: [u32; 254],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct Register {
    version: u32,
    kind: u32,
    size: [u32; 2],
    pitch: u32,
    slice: u32,
    resource: Pointer,
    registered: Pointer,
    format: u32,
    usage: u32,
    fence: Pointer,
    reserved: [u32; 248],
    reserved2: [Pointer; 61],
}

#[repr(C)]
struct Map {
    version: u32,
    slice: u32,
    old: Pointer,
    registered: Pointer,
    mapped: Pointer,
    format: u32,
    reserved: [u32; 251],
    reserved2: [Pointer; 63],
}

#[repr(C)]
struct Picture {
    version: u32,
    size: [u32; 2],
    pitch: u32,
    flags: u32,
    index: u32,
    time: u64,
    duration: u64,
    input: Pointer,
    output: Pointer,
    event: Pointer,
    format: u32,
    structure: u32,
    kind: u32,
    rest: [u64; 409],
}

#[repr(C)]
struct Lock {
    version: u32,
    switches: u32,
    bitstream: Pointer,
    slices: Pointer,
    index_to_slices: [u32; 3],
    length: u32,
    time: u64,
    duration: u64,
    data: *const u8,
    kind: u32,
    rest: [u32; 13],
    stats: Pointer,
    reserved: [u32; 220],
    reserved2: [Pointer; 63],
    reserved3: [u32; 8],
}

// The driver trusts these sizes.
const _: () = {
    assert!(size_of::<Functions>() == 2552);
    assert!(size_of::<Caps>() == 256);
    assert!(size_of::<OpenSession>() == 1552);
    assert!(size_of::<RateControl>() == 128);
    assert!(size_of::<Colors>() == 112);
    assert!(size_of::<HevcConfig>() == 1792);
    assert!(size_of::<H264Config>() == 1792);
    assert!(size_of::<Config>() == 3584);
    assert!(size_of::<PresetConfig>() == 5128);
    assert!(size_of::<Initialize>() == 1800);
    assert!(size_of::<SequenceParams>() == 1544);
    assert!(size_of::<CreateBitstream>() == 776);
    assert!(size_of::<Event>() == 1544);
    assert!(size_of::<Register>() == 1536);
    assert!(size_of::<Map>() == 1544);
    assert!(size_of::<Picture>() == 3352);
    assert!(size_of::<Lock>() == 1544);
};

/// An open encoder. Closes when dropped, so whoever owns it lets go of its own things first.
struct Session {
    functions: Box<Functions>,
    pointer: Pointer,
}

/// One frame on its way through the encoder.
struct Slot {
    /// Keeps the texture alive too.
    target: Target,
    registered: Pointer,
    mapped: Pointer,
    bitstream: Pointer,
}

pub struct Encoder {
    session: Session,
    scaler: Scaler,
    size: [u32; 2],
    frame_time: i64,
    slots: Vec<Slot>,
    /// Slots whose frame has not come out yet, oldest first.
    busy: VecDeque<usize>,
    /// When the next frames have to be decoded. Frames come out in the order they are decoded, so these are the
    /// times the frames went in with, moved back by `ahead` places: a frame is never shown before it is decoded.
    times: VecDeque<i64>,
    ahead: i64,
    count: usize,
    /// What a player needs before the first frame.
    pub header: Vec<u8>,
}

fn check(status: i32, what: usize) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(Error::new(E_FAIL, format!("NVIDIA encoder error {status} in step {what}"))) }
}

impl Session {
    fn open(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let library = LoadLibraryExW(w!("nvEncodeAPI64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let create = GetProcAddress(library, s!("NvEncodeAPICreateInstance")).ok_or_else(Error::from_thread)?;
            let create: unsafe extern "system" fn(*mut Functions) -> i32 = transmute(create);
            let mut functions: Box<Functions> = Box::new(zeroed());
            functions.version = version(2);
            check(create(&mut *functions), 0)?;

            let mut open: OpenSession = zeroed();
            (open.version, open.device, open.api) = (version(1), device.as_raw(), API);
            let start: unsafe extern "system" fn(*mut OpenSession, *mut Pointer) -> i32 = transmute(functions.list[OPEN_SESSION]);
            let mut pointer = null_mut();
            let status = start(&mut open, &mut pointer);
            // From here on, dropping it closes the encoder.
            let session = Session { functions, pointer };
            check(status, OPEN_SESSION)?;
            Ok(session)
        }
    }

    /// For the functions that take the session and one pointer.
    unsafe fn call<T>(&self, function: usize, data: *mut T) -> i32 {
        unsafe {
            let f: unsafe extern "system" fn(Pointer, Pointer) -> i32 = transmute(self.functions.list[function]);
            f(self.pointer, data as Pointer)
        }
    }

    fn caps(&self, codec: GUID, which: u32) -> Result<i32> {
        unsafe {
            let mut caps: Caps = zeroed();
            (caps.version, caps.which) = (version(1), which);
            let mut value = 0;
            let get: unsafe extern "system" fn(Pointer, GUID, *mut Caps, *mut i32) -> i32 = transmute(self.functions.list[GET_CAPS]);
            check(get(self.pointer, codec, &mut caps, &mut value), GET_CAPS)?;
            Ok(value)
        }
    }

    fn preset(&self, codec: GUID, preset: GUID, tuning: u32) -> Result<Box<PresetConfig>> {
        unsafe {
            let mut config: Box<PresetConfig> = Box::new(zeroed());
            (config.version, config.config.version) = (version(5) | EXTENDED, version(9) | EXTENDED);
            let get: unsafe extern "system" fn(Pointer, GUID, GUID, u32, *mut PresetConfig) -> i32 =
                transmute(self.functions.list[GET_PRESET_CONFIG]);
            check(get(self.pointer, codec, preset, tuning, &mut *config), GET_PRESET_CONFIG)?;
            Ok(config)
        }
    }

    fn start(&self, (codec, preset, tuning): (GUID, GUID, u32), size: [u32; 2], fps: u32, config: &mut Config, events: bool) -> Result<()> {
        unsafe {
            let mut first: Box<Initialize> = Box::new(zeroed());
            first.version = version(7) | EXTENDED;
            (first.codec, first.preset, first.tuning) = (codec, preset, tuning);
            (first.size, first.shape, first.max_size) = (size, size, size);
            (first.fps, first.decides_types, first.config) = ([fps, 1], 1, config);
            first.asynchronous = events as u32;
            check(self.call(INITIALIZE, &mut *first), INITIALIZE)
        }
    }

    fn header(&self) -> Result<Vec<u8>> {
        unsafe {
            let (mut header, mut length) = (vec![0u8; 512], 0);
            let mut params: SequenceParams = zeroed();
            (params.version, params.room) = (version(1), header.len() as u32);
            (params.data, params.length) = (header.as_mut_ptr() as _, &mut length);
            check(self.call(GET_SEQUENCE_PARAMS, &mut params), GET_SEQUENCE_PARAMS)?;
            header.truncate(length as usize);
            Ok(header)
        }
    }

    fn register(&self, texture: &ID3D11Texture2D, size: [u32; 2]) -> Result<Pointer> {
        unsafe {
            let mut register: Register = zeroed();
            (register.version, register.size, register.format) = (version(5), size, NV12);
            register.resource = texture.as_raw();
            check(self.call(REGISTER_RESOURCE, &mut register), REGISTER_RESOURCE)?;
            Ok(register.registered)
        }
    }

    /// Makes the encoder wait for what the graphics card still draws on it.
    fn map(&self, registered: Pointer) -> Result<Pointer> {
        unsafe {
            let mut map: Map = zeroed();
            (map.version, map.registered) = (version(4), registered);
            check(self.call(MAP_INPUT, &mut map), MAP_INPUT)?;
            Ok(map.mapped)
        }
    }

    fn event(&self, function: usize, event: HANDLE) -> i32 {
        unsafe {
            let mut about: Event = zeroed();
            (about.version, about.event) = (version(2), event);
            self.call(function, &mut about)
        }
    }

    fn bitstream(&self) -> Result<Pointer> {
        unsafe {
            let mut bitstream: CreateBitstream = zeroed();
            bitstream.version = version(1);
            check(self.call(CREATE_BITSTREAM, &mut bitstream), CREATE_BITSTREAM)?;
            Ok(bitstream.bitstream)
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.pointer.is_null() {
            unsafe { self.call::<c_void>(DESTROY_ENCODER, null_mut()) };
        }
    }
}

impl Colors {
    fn set(&mut self) {
        (self.signal_present, self.format, self.full_range) = (1, 5, 0);
        (self.description_present, self.primaries, self.transfer, self.matrix) = (1, 1, 1, 1); // BT.709
    }
}

impl Encoder {
    /// Fails on other cards, on cards without B-frames and with old drivers.
    pub fn new(device: &ID3D11Device, from: [u32; 2], size: [u32; 2], fps: u32, bitrate: u32, hevc: bool) -> Result<Self> {
        let scaler = Scaler::new(device, from, size)?;
        let session = Session::open(device)?;
        let mut e = Encoder {
            session,
            scaler,
            size,
            frame_time: SECOND / fps as i64,
            slots: Vec::new(),
            busy: VecDeque::new(),
            times: VecDeque::new(),
            ahead: 0,
            count: 0,
            header: Vec::new(),
        };
        let (codec, profile) = if hevc { (HEVC, HEVC_MAIN) } else { (H264, H264_HIGH) };
        if e.session.caps(codec, MAX_B_FRAMES)? == 0 {
            return Err(Error::new(E_FAIL, "This NVIDIA card has no B-frames for this format"));
        }

        let mut preset = e.session.preset(codec, PRESET_P5, HIGH_QUALITY)?;
        let config = &mut preset.config;
        config.profile = profile;
        config.gop = fps * 5;
        let rate = &mut config.rate;
        (rate.mode, rate.average, rate.max, rate.buffer) = (VARIABLE_BITRATE, bitrate, bitrate * 2, bitrate * 3);
        // Looks at every frame twice, at full size. Sharper for the same number of bytes.
        rate.rest[MULTI_PASS] = 2;
        // Gives more bytes to the parts that stay the same over several frames.
        rate.switches |= TEMPORAL_AQ;
        if hevc {
            config.hevc.keyframe_period = config.gop;
            config.hevc.colors.set();
        } else {
            // The same room holds the settings of H.264, in another order.
            let h264 = unsafe { &mut *(&raw mut config.hevc).cast::<H264Config>() };
            h264.keyframe_period = config.gop;
            h264.colors.set();
        }
        e.ahead = (config.interval - 1).max(0) as i64;
        let lookahead = config.rate.rest[LOOKAHEAD] >> 16;

        e.session.start((codec, PRESET_P5, HIGH_QUALITY), e.size, fps, config, false)?;
        e.header = e.session.header()?;

        for _ in 0..e.ahead as u32 + lookahead + 4 {
            e.add_slot(device)?;
        }
        Ok(e)
    }

    fn add_slot(&mut self, device: &ID3D11Device) -> Result<()> {
        let texture = scale::texture(device, self.size, D3D11_BIND_RENDER_TARGET)?;
        let target = self.scaler.target(device, &texture)?;
        let registered = self.session.register(&texture, self.size)?;
        self.slots.push(Slot { target, registered, mapped: null_mut(), bitstream: null_mut() });
        self.slots.last_mut().unwrap().bitstream = self.session.bitstream()?;
        Ok(())
    }

    /// Takes a picture and hands over the frames that are finished, each with the time it has to be decoded.
    pub fn encode(&mut self, texture: &ID3D11Texture2D, slice: u32, pts: i64, out: impl FnMut(Packet, i64) -> Result<()>) -> Result<()> {
        let n = self.count % self.slots.len();
        if self.busy.contains(&n) {
            return Err(Error::new(E_FAIL, "The NVIDIA encoder holds on to too many frames"));
        }
        unsafe {
            self.scaler.draw(texture, slice, &self.slots[n].target);

            let mapped = self.session.map(self.slots[n].registered)?;
            self.slots[n].mapped = mapped;

            let mut picture: Picture = zeroed();
            (picture.version, picture.size, picture.pitch) = (version(7) | EXTENDED, self.size, self.size[0]);
            (picture.index, picture.time, picture.duration) = (self.count as u32, pts as u64, self.frame_time as u64);
            (picture.input, picture.output) = (mapped, self.slots[n].bitstream);
            (picture.format, picture.structure) = (NV12, WHOLE_FRAME);
            if self.count == 0 {
                // Windows throws away frames from before the start, so the first ones share the time of one frame.
                self.times.extend((0..=self.ahead).map(|n| pts + n * self.frame_time / (self.ahead + 1)));
            } else {
                self.times.push_back(pts);
            }
            self.count += 1;
            self.busy.push_back(n);
            match self.session.call(ENCODE_PICTURE, &mut picture) {
                NEED_MORE_INPUT => Ok(()),
                status => {
                    check(status, ENCODE_PICTURE)?;
                    self.collect(out)
                }
            }
        }
    }

    pub fn finish(&mut self, out: impl FnMut(Packet, i64) -> Result<()>) -> Result<()> {
        unsafe {
            let mut end: Picture = zeroed();
            (end.version, end.flags) = (version(7) | EXTENDED, END_OF_STREAM);
            check(self.session.call(ENCODE_PICTURE, &mut end), ENCODE_PICTURE)?;
        }
        self.collect(out)
    }

    /// Every frame that went in is ready once the encoder stops asking for more.
    fn collect(&mut self, mut out: impl FnMut(Packet, i64) -> Result<()>) -> Result<()> {
        while let Some(n) = self.busy.pop_front() {
            unsafe {
                let mut lock: Lock = zeroed();
                (lock.version, lock.bitstream) = (version(2) | EXTENDED, self.slots[n].bitstream);
                check(self.session.call(LOCK_BITSTREAM, &mut lock), LOCK_BITSTREAM)?;
                let data = std::slice::from_raw_parts(lock.data, lock.length as usize).into();
                let packet = Packet { pts: lock.time as i64, key: lock.kind == KEYFRAME, data };
                self.session.call(UNLOCK_BITSTREAM, self.slots[n].bitstream);
                let mapped = std::mem::replace(&mut self.slots[n].mapped, null_mut());
                self.session.call(UNMAP_INPUT, mapped);
                let decode = self.times.pop_front().unwrap_or(packet.pts);
                out(packet, decode)?;
            }
        }
        Ok(())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            for s in &self.slots {
                if !s.mapped.is_null() {
                    self.session.call(UNMAP_INPUT, s.mapped);
                }
                self.session.call(UNREGISTER_RESOURCE, s.registered);
                if !s.bitstream.is_null() {
                    self.session.call(DESTROY_BITSTREAM, s.bitstream);
                }
            }
        }
    }
}

/// A picture for `Live`.
struct Input {
    texture: ID3D11Texture2D,
    registered: Pointer,
    /// Stays until another picture is drawn on it, so a still screen can be encoded again.
    mapped: Pointer,
}

/// Where the driver puts a frame, and what it sets when the frame is there.
#[derive(Clone, Copy)]
struct Output {
    bitstream: Pointer,
    event: HANDLE,
}

/// For recording: every frame comes out as soon as it is ready, and nothing ever waits.
pub struct Live {
    session: Session,
    device: ID3D11Device,
    size: [u32; 2],
    frame_time: i64,
    inputs: Vec<Input>,
    /// The input with the newest picture.
    last: Option<usize>,
    free: Vec<Output>,
    /// The input and the output of frames that have not come out yet, oldest first.
    busy: VecDeque<(usize, Output)>,
    count: u32,
}

/// Frames in the encoder at once. More means that the graphics card can't keep up.
const ROOM: usize = 8;

impl Live {
    /// Fails on other cards and with old drivers.
    pub fn new(device: &ID3D11Device, size: [u32; 2], fps: u32, bitrate: u32, hevc: bool, quality: u32) -> Result<Self> {
        let session = Session::open(device)?;
        let (codec, profile) = if hevc { (HEVC, HEVC_MAIN) } else { (H264, H264_HIGH) };
        let mut preset = session.preset(codec, PRESET_P1, LOW_LATENCY)?;
        let config = &mut preset.config;
        // A keyframe every second.
        (config.profile, config.gop, config.interval) = (profile, fps, 1);
        // With a higher limit, a match uses it all the time after a calm menu.
        (config.rate.mode, config.rate.average, config.rate.max) = (VARIABLE_BITRATE, bitrate, bitrate);
        if quality > 0 {
            // Every picture gets what it needs, up to the same limit, so the replay never takes more memory.
            config.rate.average = 0;
            config.rate.rest[LOOKAHEAD] = config.rate.rest[LOOKAHEAD] & !0xFFFF | quality;
        }
        // One older frame looks the same as the driver's own number, and reserves 70 MB less at 1440p.
        if hevc {
            config.hevc.refresh_to_layers[HEVC_KEPT] = 1;
            config.hevc.keyframe_period = fps;
            config.hevc.colors.set();
        } else {
            // The same room holds the settings of H.264, in another order.
            let h264 = unsafe { &mut *(&raw mut config.hevc).cast::<H264Config>() };
            h264.planes_to_slices[H264_KEPT] = 1;
            h264.keyframe_period = fps;
            h264.colors.set();
        }
        session.start((codec, PRESET_P1, LOW_LATENCY), size, fps, config, true)?;
        let mut live = Live {
            session,
            device: device.clone(),
            size,
            frame_time: SECOND / fps as i64,
            inputs: Vec::new(),
            last: None,
            free: Vec::new(),
            busy: VecDeque::new(),
            count: 0,
        };
        // Whatever this card can't do shows up here, while Windows' way can still be used.
        live.add_output()?;
        live.add_input()?;
        Ok(live)
    }

    /// Each takes 5 MB, so there are only as many as were needed at once.
    fn add_output(&mut self) -> Result<()> {
        let (bitstream, event) = unsafe { (self.session.bitstream()?, CreateEventW(None, false, false, None)?) };
        self.free.push(Output { bitstream, event });
        check(self.session.event(REGISTER_EVENT, event), REGISTER_EVENT)
    }

    fn add_input(&mut self) -> Result<usize> {
        let texture = scale::texture(&self.device, self.size, D3D11_BIND_RENDER_TARGET)?;
        let registered = self.session.register(&texture, self.size)?;
        self.inputs.push(Input { texture, registered, mapped: null_mut() });
        Ok(self.inputs.len() - 1)
    }

    /// Hands over every finished frame, without waiting for more.
    pub fn poll(&mut self, mut out: impl FnMut(Packet)) -> Result<()> {
        while let Some(&(_, output)) = self.busy.front() {
            unsafe {
                if WaitForSingleObject(output.event, 0) != WAIT_OBJECT_0 {
                    return Ok(());
                }
                self.busy.pop_front();
                self.free.push(output);
                let mut lock: Lock = zeroed();
                (lock.version, lock.bitstream) = (version(2) | EXTENDED, output.bitstream);
                check(self.session.call(LOCK_BITSTREAM, &mut lock), LOCK_BITSTREAM)?;
                let data = std::slice::from_raw_parts(lock.data, lock.length as usize).into();
                let packet = Packet { pts: lock.time as i64, key: lock.kind == KEYFRAME, data };
                self.session.call(UNLOCK_BITSTREAM, output.bitstream);
                out(packet);
            }
        }
        Ok(())
    }

    /// False when the encoder was too busy and the frame was dropped. `draw` puts a new picture on a texture.
    /// Without it the last one is used again.
    pub fn encode(&mut self, pts: i64, draw: Option<impl FnOnce(&ID3D11Texture2D) -> Result<()>>) -> Result<bool> {
        if self.free.is_empty() && self.busy.len() < ROOM {
            self.add_output()?;
        }
        let Some(&output) = self.free.last() else { return Ok(false) };
        let n = match (draw, self.last) {
            (None, Some(last)) => last,
            (None, None) => return Ok(false),
            (Some(draw), last) => {
                let unused = |n: &usize| Some(*n) != last && self.busy.iter().all(|b| b.0 != *n);
                let n = match (0..self.inputs.len()).find(unused) {
                    Some(n) => n,
                    None => self.add_input()?,
                };
                let mapped = std::mem::replace(&mut self.inputs[n].mapped, null_mut());
                if !mapped.is_null() {
                    unsafe { self.session.call(UNMAP_INPUT, mapped) };
                }
                draw(&self.inputs[n].texture)?;
                self.inputs[n].mapped = self.session.map(self.inputs[n].registered)?;
                self.last = Some(n);
                n
            }
        };
        unsafe {
            let mut picture: Picture = zeroed();
            (picture.version, picture.size, picture.pitch) = (version(7) | EXTENDED, self.size, self.size[0]);
            (picture.index, picture.time, picture.duration) = (self.count, pts as u64, self.frame_time as u64);
            (picture.input, picture.output) = (self.inputs[n].mapped, output.bitstream);
            picture.event = output.event.0;
            (picture.format, picture.structure) = (NV12, WHOLE_FRAME);
            check(self.session.call(ENCODE_PICTURE, &mut picture), ENCODE_PICTURE)?;
        }
        self.count += 1;
        self.free.pop();
        self.busy.push_back((n, output));
        Ok(true)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        unsafe {
            // The encoder may still work on these. A broken driver may never answer.
            for (_, output) in self.busy.drain(..) {
                WaitForSingleObject(output.event, 500);
                self.free.push(output);
            }
            for i in &self.inputs {
                if !i.mapped.is_null() {
                    self.session.call(UNMAP_INPUT, i.mapped);
                }
                self.session.call(UNREGISTER_RESOURCE, i.registered);
            }
            for output in &self.free {
                self.session.call(DESTROY_BITSTREAM, output.bitstream);
                self.session.event(UNREGISTER_EVENT, output.event);
                let _ = CloseHandle(output.event);
            }
        }
    }
}
