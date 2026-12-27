//! The session record: what the native program writes while it flies,
//! so that a flight can be found by its time and replayed. The format
//! is in README.md beside this reader. Plain data and pure functions:
//! the simulator encodes into a buffer (`Tape`), the native program
//! writes the buffers to chunk files (`chunk_header`, `zlib`), and the
//! tools read them back (`read_chunk`, `summary`).

use serde::{Deserialize, Serialize};

pub mod files;
pub mod summary;

/// The version of the format. A reader refuses another version.
pub const FORMAT: u32 = 1;

/// The first line of each chunk file.
pub const MAGIC: &[u8] = b"ezfs-record\n";

/// The time between two key items, page clock ms (`Key`).
pub const KEY_EVERY: f64 = 5000.0;

/// The time between two `Second` items, page clock ms.
pub const SECOND_EVERY: f64 = 1000.0;

/// The time between two chunk files, page clock ms.
pub const CHUNK_EVERY: f64 = 300_000.0;

/// What each chunk file says of itself, in plain text after `MAGIC`:
/// one line of JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub format: u32,
    /// The session: `<start UTC as 20261213T101500Z>-<process id, hex>`.
    pub session: String,
    /// The chunk's number in the session, from 0.
    pub chunk: u32,
    /// When the session started, POSIX ms, UTC.
    pub started: f64,
    /// When the chunk starts, POSIX ms, UTC: its first frame's.
    pub from: f64,
    /// The program's build record (`perf::Build` as JSON) and its
    /// release: the installed version's directory name, or empty.
    pub build: String,
    pub release: String,
    /// The world seed (`noise::WORLD_SEED`).
    pub seed: u32,
    /// The address the session started with, `?` and all.
    pub query: String,
    /// The window's size when the session started, pixels, and how its
    /// frames are shown (`fifo`, `mailbox`, `immediate`).
    pub size: [u32; 2],
    pub present: String,
    /// The GPU and its driver, as wgpu names them.
    pub gpu: String,
    /// The session that this one took its flight over from
    /// (native/swap/README.md), or empty.
    #[serde(default)]
    pub follows: String,
}

/// Bits of `Frame::flags`.
pub mod flags {
    /// The call gave the GPU a frame.
    pub const GAVE: u8 = 1;
    /// The flight was held: ground not yet there, a place being found,
    /// or clouds without their noise.
    pub const WAITING: u8 = 2;
    /// The flight was paused.
    pub const PAUSED: u8 = 4;
    /// The pause menu was open.
    pub const MENU: u8 = 8;
    /// The scene's picture had been complete.
    pub const COMPLETE: u8 = 16;
    /// The aircraft had crashed.
    pub const CRASHED: u8 = 32;
}

/// One call for a frame (`app::native::Sim::fly`), after it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The page's clock, ms: what the frame was flown at.
    pub now: f64,
    /// The wall clock, POSIX ms, UTC.
    pub utc: f64,
    pub flags: u8,
    /// The page's own time for the last frame drawn, ms, and the GPU's
    /// time of the latest frame timed, ms (NaN where not measured).
    pub cpu_ms: f32,
    pub gpu_ms: f32,
    /// The aircraft's centre of gravity, ECEF, m, and its attitude, a
    /// quaternion (x, y, z, w) from body to ECEF.
    pub pos: [f64; 3],
    pub att: [f32; 4],
    /// The exposure the next frame is drawn at, EV at ISO 100: the meter
    /// reads the GPU's frames as they come back, at times no replay
    /// repeats, so a replay holds the recorded exposure.
    pub ev100: f32,
}

/// A gamepad as the program gave it (`input::Pad`, without its tuning).
#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub index: u32,
    pub id: String,
    pub mapping: String,
    pub timestamp: f64,
    pub axes: Vec<f64>,
    pub buttons: Vec<f64>,
}

/// The fidelity's level (`render::scale::Level`), and the display rate
/// and the reason the controller gave.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub scale: f32,
    pub rung: u8,
    pub rate: f64,
    pub reach: u8,
    pub display: f64,
    pub why: String,
}

/// What a replay starts from: the flight, and what the program held
/// that is not in it. The current pads, level, size and display follow
/// as their own items.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// The wall clock, POSIX ms, UTC.
    pub utc: f64,
    /// The page's address now: the start's, with the menu's changes.
    pub address: String,
    /// `session::flight::Flight` as JSON (`session::snapshot`'s form).
    pub flight: String,
    /// The keys held, by `KeyboardEvent.code`.
    pub keys: Vec<String>,
    /// The mouse flies the aircraft.
    pub mouse: bool,
    /// The page clock of the frame before, ms: the next frame's time
    /// step is from it.
    pub last_frame: f64,
    /// The exposure the next frame is drawn at (`Frame::ev100`).
    pub ev100: f32,
}

/// Once a second: what is loaded, and the GPU's time of each pass.
#[derive(Clone, Debug, PartialEq)]
pub struct Second {
    /// The terrain tiles held, and a hash of their keys that does not
    /// depend on their order.
    pub tiles: u32,
    pub tiles_hash: u64,
    /// `name:ms` pairs, by semicolons.
    pub passes: String,
}

/// What a finger did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    /// The system took it for itself.
    Lost,
}

/// One item of a record, in the order it happened.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Frame(Frame),
    KeyDown { code: String, key: String, repeat: bool },
    KeyUp { code: String },
    KeysLost,
    Pointer { x: f32, y: f32 },
    /// The pointer moved with a menu open, and its button was let go.
    PointerMoved { x: f32, y: f32 },
    PointerUp,
    Finger { id: u32, phase: Phase, x: f32, y: f32 },
    /// A trackpad's pinch: how much larger, as a share.
    Pinch { larger: f64 },
    MouseCaptured,
    MouseLost,
    MouseMoved { dx: f64, dy: f64 },
    MouseButton { button: i16, down: bool },
    MouseWheel { delta: f64, mode: u32 },
    Pads(Vec<Pad>),
    Resize { width: u32, height: u32 },
    Display { hz: f64 },
    Modes(Vec<f64>),
    Scene { query: String },
    Layout { id: String, layout: String },
    Level(Level),
    Key(Key),
    Second(Second),
    Note { text: String },
    /// The slow part of the air about the aircraft in the next frame, as
    /// it was renewed (`sim::wind::Slow::numbers`).
    Air(Vec<f64>),
}

mod tag {
    pub const FRAME: u8 = 1;
    pub const KEY_DOWN: u8 = 2;
    pub const KEY_UP: u8 = 3;
    pub const KEYS_LOST: u8 = 4;
    pub const POINTER: u8 = 5;
    pub const MOUSE_CAPTURED: u8 = 6;
    pub const MOUSE_LOST: u8 = 7;
    pub const MOUSE_MOVED: u8 = 8;
    pub const MOUSE_BUTTON: u8 = 9;
    pub const MOUSE_WHEEL: u8 = 10;
    pub const PADS: u8 = 11;
    pub const PADS_CHANGED: u8 = 17;
    pub const RESIZE: u8 = 12;
    pub const DISPLAY: u8 = 13;
    pub const MODES: u8 = 14;
    pub const SCENE: u8 = 15;
    pub const LAYOUT: u8 = 16;
    pub const POINTER_MOVED: u8 = 18;
    pub const POINTER_UP: u8 = 19;
    pub const FINGER: u8 = 20;
    pub const PINCH: u8 = 21;
    pub const LEVEL: u8 = 30;
    pub const KEY: u8 = 31;
    pub const SECOND: u8 = 32;
    pub const NOTE: u8 = 33;
    pub const AIR: u8 = 34;
}

/// Writes items into a byte buffer that the caller owns: no allocation
/// while the buffer has room. All numbers are little-endian; a string
/// is its length (u16) and its UTF-8 bytes, cut at 65535 bytes.
pub struct Encoder<'a>(pub &'a mut Vec<u8>);

impl Encoder<'_> {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        let mut end = s.len().min(u16::MAX as usize);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.u16(end as u16);
        self.0.extend_from_slice(&s.as_bytes()[..end]);
    }
    /// Values as f32 where each is exactly one (a gamepad's are), else
    /// as f64: a byte says which.
    fn values(&mut self, values: &[f64]) {
        let narrow = values.iter().all(|&v| f64::from(v as f32) == v || v.is_nan());
        self.u8(values.len().min(255) as u8);
        self.u8(u8::from(!narrow));
        for &v in values.iter().take(255) {
            if narrow { self.f32(v as f32) } else { self.f64(v) }
        }
    }

    pub fn frame(&mut self, f: &Frame) {
        self.u8(tag::FRAME);
        self.f64(f.now);
        self.f64(f.utc);
        self.u8(f.flags);
        self.f32(f.cpu_ms);
        self.f32(f.gpu_ms);
        for v in f.pos {
            self.f64(v);
        }
        for v in f.att {
            self.f32(v);
        }
        self.f32(f.ev100);
    }
    pub fn key_down(&mut self, code: &str, key: &str, repeat: bool) {
        self.u8(tag::KEY_DOWN);
        self.str(code);
        self.str(key);
        self.u8(u8::from(repeat));
    }
    pub fn key_up(&mut self, code: &str) {
        self.u8(tag::KEY_UP);
        self.str(code);
    }
    pub fn keys_lost(&mut self) {
        self.u8(tag::KEYS_LOST);
    }
    pub fn pointer(&mut self, x: f32, y: f32) {
        self.u8(tag::POINTER);
        self.f32(x);
        self.f32(y);
    }
    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        self.u8(tag::POINTER_MOVED);
        self.f32(x);
        self.f32(y);
    }
    pub fn pointer_up(&mut self) {
        self.u8(tag::POINTER_UP);
    }
    pub fn finger(&mut self, id: u32, phase: Phase, x: f32, y: f32) {
        self.u8(tag::FINGER);
        self.u32(id);
        self.u8(phase as u8);
        self.f32(x);
        self.f32(y);
    }
    pub fn pinch(&mut self, larger: f64) {
        self.u8(tag::PINCH);
        self.f64(larger);
    }
    pub fn mouse_captured(&mut self) {
        self.u8(tag::MOUSE_CAPTURED);
    }
    pub fn mouse_lost(&mut self) {
        self.u8(tag::MOUSE_LOST);
    }
    pub fn mouse_moved(&mut self, dx: f64, dy: f64) {
        self.u8(tag::MOUSE_MOVED);
        self.f64(dx);
        self.f64(dy);
    }
    pub fn mouse_button(&mut self, button: i16, down: bool) {
        self.u8(tag::MOUSE_BUTTON);
        self.u16(button as u16);
        self.u8(u8::from(down));
    }
    pub fn mouse_wheel(&mut self, delta: f64, mode: u32) {
        self.u8(tag::MOUSE_WHEEL);
        self.f64(delta);
        self.u32(mode);
    }
    /// The pads, each as `Pad` has it: (index, id, mapping, timestamp,
    /// axes, buttons).
    pub fn pads<'p>(&mut self, pads: impl ExactSizeIterator<Item = (u32, &'p str, &'p str, f64, &'p [f64], &'p [f64])>) {
        self.u8(tag::PADS);
        self.u8(pads.len().min(255) as u8);
        for (index, id, mapping, timestamp, axes, buttons) in pads.take(255) {
            self.u32(index);
            self.str(id);
            self.str(mapping);
            self.f64(timestamp);
            self.values(axes);
            self.values(buttons);
        }
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        self.u8(tag::RESIZE);
        self.u32(width);
        self.u32(height);
    }
    pub fn display(&mut self, hz: f64) {
        self.u8(tag::DISPLAY);
        self.f64(hz);
    }
    pub fn modes(&mut self, modes: &[f64]) {
        self.u8(tag::MODES);
        self.values(modes);
    }
    pub fn scene(&mut self, query: &str) {
        self.u8(tag::SCENE);
        self.str(query);
    }
    pub fn layout(&mut self, id: &str, layout: &str) {
        self.u8(tag::LAYOUT);
        self.str(id);
        self.str(layout);
    }
    pub fn level(&mut self, level: &Level) {
        self.u8(tag::LEVEL);
        self.f32(level.scale);
        self.u8(level.rung);
        self.f64(level.rate);
        self.u8(level.reach);
        self.f64(level.display);
        self.str(&level.why);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn key<'k>(&mut self, utc: f64, address: &str, flight: &str, keys: impl ExactSizeIterator<Item = &'k str>, mouse: bool, last_frame: f64, ev100: f32) {
        self.u8(tag::KEY);
        self.f64(utc);
        self.str(address);
        // A flight's JSON is a few kB: its length as u32.
        self.u32(flight.len() as u32);
        self.0.extend_from_slice(flight.as_bytes());
        self.u8(keys.len().min(255) as u8);
        for code in keys.take(255) {
            self.str(code);
        }
        self.u8(u8::from(mouse));
        self.f64(last_frame);
        self.f32(ev100);
    }
    pub fn second(&mut self, second: &Second) {
        self.u8(tag::SECOND);
        self.u32(second.tiles);
        self.u64(second.tiles_hash);
        self.str(&second.passes);
    }
    pub fn air(&mut self, numbers: &[f64]) {
        self.u8(tag::AIR);
        self.values(numbers);
    }
    pub fn note(&mut self, text: &str) {
        self.u8(tag::NOTE);
        self.str(text);
    }
    /// Any item: for tests and tools; the simulator writes each item
    /// with the functions above, from what it holds.
    pub fn item(&mut self, item: &Item) {
        match item {
            Item::Frame(f) => self.frame(f),
            Item::KeyDown { code, key, repeat } => self.key_down(code, key, *repeat),
            Item::KeyUp { code } => self.key_up(code),
            Item::KeysLost => self.keys_lost(),
            Item::Pointer { x, y } => self.pointer(*x, *y),
            Item::PointerMoved { x, y } => self.pointer_moved(*x, *y),
            Item::PointerUp => self.pointer_up(),
            Item::Finger { id, phase, x, y } => self.finger(*id, *phase, *x, *y),
            Item::Pinch { larger } => self.pinch(*larger),
            Item::MouseCaptured => self.mouse_captured(),
            Item::MouseLost => self.mouse_lost(),
            Item::MouseMoved { dx, dy } => self.mouse_moved(*dx, *dy),
            Item::MouseButton { button, down } => self.mouse_button(*button, *down),
            Item::MouseWheel { delta, mode } => self.mouse_wheel(*delta, *mode),
            Item::Pads(pads) => self.pads(pads.iter().map(|p| (p.index, p.id.as_str(), p.mapping.as_str(), p.timestamp, p.axes.as_slice(), p.buttons.as_slice()))),
            Item::Resize { width, height } => self.resize(*width, *height),
            Item::Display { hz } => self.display(*hz),
            Item::Modes(modes) => self.modes(modes),
            Item::Scene { query } => self.scene(query),
            Item::Layout { id, layout } => self.layout(id, layout),
            Item::Level(level) => self.level(level),
            Item::Key(k) => self.key(k.utc, &k.address, &k.flight, k.keys.iter().map(String::as_str), k.mouse, k.last_frame, k.ev100),
            Item::Second(s) => self.second(s),
            Item::Note { text } => self.note(text),
            Item::Air(numbers) => self.air(numbers),
        }
    }
}

/// Reads items from decoded bytes.
struct Decoder<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The pads as last read: a `PADS_CHANGED` item changes them.
    pads: Vec<Pad>,
}

impl Decoder<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn string(&mut self, n: usize) -> Option<String> {
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        self.string(n)
    }
    fn values(&mut self) -> Option<Vec<f64>> {
        let n = self.u8()? as usize;
        let wide = self.u8()? != 0;
        (0..n).map(|_| if wide { self.f64() } else { self.f32().map(f64::from) }).collect()
    }

    fn item(&mut self) -> Option<Item> {
        Some(match self.u8()? {
            tag::FRAME => Item::Frame(Frame {
                now: self.f64()?,
                utc: self.f64()?,
                flags: self.u8()?,
                cpu_ms: self.f32()?,
                gpu_ms: self.f32()?,
                pos: [self.f64()?, self.f64()?, self.f64()?],
                att: [self.f32()?, self.f32()?, self.f32()?, self.f32()?],
                ev100: self.f32()?,
            }),
            tag::KEY_DOWN => Item::KeyDown { code: self.str()?, key: self.str()?, repeat: self.u8()? != 0 },
            tag::KEY_UP => Item::KeyUp { code: self.str()? },
            tag::KEYS_LOST => Item::KeysLost,
            tag::POINTER => Item::Pointer { x: self.f32()?, y: self.f32()? },
            tag::POINTER_MOVED => Item::PointerMoved { x: self.f32()?, y: self.f32()? },
            tag::POINTER_UP => Item::PointerUp,
            tag::FINGER => Item::Finger {
                id: self.u32()?,
                phase: match self.u8()? {
                    0 => Phase::Down,
                    1 => Phase::Move,
                    2 => Phase::Up,
                    _ => Phase::Lost,
                },
                x: self.f32()?,
                y: self.f32()?,
            },
            tag::PINCH => Item::Pinch { larger: self.f64()? },
            tag::MOUSE_CAPTURED => Item::MouseCaptured,
            tag::MOUSE_LOST => Item::MouseLost,
            tag::MOUSE_MOVED => Item::MouseMoved { dx: self.f64()?, dy: self.f64()? },
            tag::MOUSE_BUTTON => Item::MouseButton { button: self.u16()? as i16, down: self.u8()? != 0 },
            tag::MOUSE_WHEEL => Item::MouseWheel { delta: self.f64()?, mode: self.u32()? },
            tag::PADS => {
                let n = self.u8()?;
                let pads: Vec<Pad> = (0..n)
                    .map(|_| Some(Pad { index: self.u32()?, id: self.str()?, mapping: self.str()?, timestamp: self.f64()?, axes: self.values()?, buttons: self.values()? }))
                    .collect::<Option<_>>()?;
                self.pads = pads.clone();
                Item::Pads(pads)
            }
            tag::PADS_CHANGED => {
                let mut pads = self.pads.clone();
                for pad in &mut pads {
                    pad.timestamp = self.f64()?;
                }
                let wide = self.u8()? != 0;
                let n = self.u8()?;
                for _ in 0..n {
                    let at = self.u8()? as usize;
                    let value = if wide { self.f64()? } else { f64::from(self.f32()?) };
                    let slot = pads.iter_mut().flat_map(|p| p.axes.iter_mut().chain(p.buttons.iter_mut())).nth(at)?;
                    *slot = value;
                }
                self.pads = pads.clone();
                Item::Pads(pads)
            }
            tag::RESIZE => Item::Resize { width: self.u32()?, height: self.u32()? },
            tag::DISPLAY => Item::Display { hz: self.f64()? },
            tag::MODES => Item::Modes(self.values()?),
            tag::SCENE => Item::Scene { query: self.str()? },
            tag::LAYOUT => Item::Layout { id: self.str()?, layout: self.str()? },
            tag::LEVEL => Item::Level(Level { scale: self.f32()?, rung: self.u8()?, rate: self.f64()?, reach: self.u8()?, display: self.f64()?, why: self.str()? }),
            tag::KEY => {
                let utc = self.f64()?;
                let address = self.str()?;
                let n = self.u32()? as usize;
                let flight = self.string(n)?;
                let count = self.u8()?;
                let keys = (0..count).map(|_| self.str()).collect::<Option<_>>()?;
                Item::Key(Key { utc, address, flight, keys, mouse: self.u8()? != 0, last_frame: self.f64()?, ev100: self.f32()? })
            }
            tag::SECOND => Item::Second(Second { tiles: self.u32()?, tiles_hash: self.u64()?, passes: self.str()? }),
            tag::NOTE => Item::Note { text: self.str()? },
            tag::AIR => Item::Air(self.values()?),
            _ => return None,
        })
    }
}

/// The items in `bytes`, decoded; and whether they ended cleanly. A
/// record cut short (a program that stopped while it wrote) gives the
/// items before the cut.
pub fn decode(bytes: &[u8]) -> (Vec<Item>, bool) {
    let mut decoder = Decoder { bytes, at: 0, pads: Vec::new() };
    let mut items = Vec::new();
    while decoder.at < bytes.len() {
        let at = decoder.at;
        match decoder.item() {
            Some(item) => items.push(item),
            None => {
                decoder.at = at;
                return (items, false);
            }
        }
    }
    (items, true)
}

/// The first item of `bytes`, if it is whole.
pub fn first(bytes: &[u8]) -> Option<Item> {
    Decoder { bytes, at: 0, pads: Vec::new() }.item()
}

/// What the simulator writes into, frame by frame: the items since the
/// buffer was last taken. The buffer is made once, at its full size;
/// the program swaps a full one for an empty one (`swap`).
pub struct Tape {
    pub buffer: Vec<u8>,
    /// The pads as last written, encoded: pads that read the same are
    /// not written again.
    pads: Vec<u8>,
    scratch: Vec<u8>,
    /// The pads' names and sizes as last written, and their values in
    /// order (each pad's axes, then its buttons): a pad whose values
    /// alone changed is written as the values that changed.
    shape: Vec<u8>,
    values: Vec<f64>,
    shape_now: Vec<u8>,
    values_now: Vec<f64>,
    /// When a key item and a second item were last written, and the
    /// chunk started, page clock ms.
    pub keyed: Option<f64>,
    pub seconds: Option<f64>,
    pub chunked: Option<f64>,
    /// Where in the buffer a chunk starts: the program closes the file
    /// before that item (`swap`).
    pub chunk_at: Option<usize>,
}

/// The bytes a tape holds before the program takes them: several
/// seconds of frames, a key item and its pads.
pub const TAPE_BYTES: usize = 256 * 1024;

/// The bytes after which the program takes the buffer (`Tape::full`).
pub const TAPE_FULL: usize = 192 * 1024;

impl Default for Tape {
    fn default() -> Tape {
        Tape::new()
    }
}

impl Tape {
    pub fn new() -> Tape {
        Tape { buffer: Vec::with_capacity(TAPE_BYTES), pads: Vec::with_capacity(4096), scratch: Vec::with_capacity(4096), shape: Vec::with_capacity(1024), values: Vec::with_capacity(256), shape_now: Vec::with_capacity(1024), values_now: Vec::with_capacity(256), keyed: None, seconds: None, chunked: None, chunk_at: None }
    }

    pub fn encoder(&mut self) -> Encoder<'_> {
        Encoder(&mut self.buffer)
    }

    /// Writes the pads where they differ from those last written: as
    /// the values that changed where only values did, at most 255 of
    /// them; else whole.
    pub fn pads<'p>(&mut self, pads: impl ExactSizeIterator<Item = (u32, &'p str, &'p str, f64, &'p [f64], &'p [f64])> + Clone) {
        self.scratch.clear();
        Encoder(&mut self.scratch).pads(pads.clone());
        if self.scratch == self.pads {
            return;
        }
        self.shape_now.clear();
        self.values_now.clear();
        for (index, id, mapping, _, axes, buttons) in pads.clone() {
            let mut shape = Encoder(&mut self.shape_now);
            shape.u32(index);
            shape.str(id);
            shape.str(mapping);
            shape.u8(axes.len().min(255) as u8);
            shape.u8(buttons.len().min(255) as u8);
            self.values_now.extend(axes.iter().take(255).chain(buttons.iter().take(255)));
        }
        let changed = self.values_now.iter().zip(&self.values).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
        let narrow = self.values_now.iter().all(|&v| f64::from(v as f32) == v || v.is_nan());
        if self.shape_now == self.shape && !self.pads.is_empty() && changed <= 255 && self.values_now.len() <= 256 {
            let mut e = Encoder(&mut self.buffer);
            e.u8(tag::PADS_CHANGED);
            for (_, _, _, timestamp, _, _) in pads {
                e.f64(timestamp);
            }
            e.u8(u8::from(!narrow));
            e.u8(changed as u8);
            for (at, (&now, &was)) in self.values_now.iter().zip(&self.values).enumerate() {
                if now.to_bits() != was.to_bits() {
                    e.u8(at as u8);
                    if narrow { e.f32(now as f32) } else { e.f64(now) }
                }
            }
        } else {
            self.buffer.extend_from_slice(&self.scratch);
        }
        std::mem::swap(&mut self.scratch, &mut self.pads);
        std::mem::swap(&mut self.shape_now, &mut self.shape);
        std::mem::swap(&mut self.values_now, &mut self.values);
    }

    /// Writes the pads last written again: after a key item.
    pub fn pads_again(&mut self) {
        self.buffer.extend_from_slice(&self.pads);
    }

    /// Whether the program should take the buffer now.
    pub fn full(&self) -> bool {
        self.buffer.len() >= TAPE_FULL || self.chunk_at.is_some()
    }

    /// Gives the buffer's items for an empty buffer of the same size,
    /// and where in them a new chunk starts, if one does.
    pub fn swap(&mut self, empty: Vec<u8>) -> (Vec<u8>, Option<usize>) {
        let mut empty = empty;
        empty.clear();
        let full = std::mem::replace(&mut self.buffer, empty);
        (full, self.chunk_at.take())
    }

}

/// A hash of a set of 64-bit keys that does not depend on their order:
/// the sum of each key's mix (SplitMix64's finaliser, Steele, Lea and
/// Flood 2014, "Fast splittable pseudorandom number generators").
pub fn set_hash(keys: impl Iterator<Item = u64>) -> u64 {
    keys.map(|k| {
        let mut z = k.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    })
    .fold(0u64, u64::wrapping_add)
}

/// POSIX ms as ISO 8601 UTC with ms, `2026-12-13T10:15:00.250Z`.
pub fn iso(ms: f64) -> String {
    let (date, rest) = date(ms);
    let ms_of_day = rest;
    format!("{date}T{:02}:{:02}:{:02}.{:03}Z", ms_of_day / 3_600_000, ms_of_day / 60_000 % 60, ms_of_day / 1000 % 60, ms_of_day % 1000)
}

/// POSIX ms as a compact UTC stamp, `20261213T101500Z`.
pub fn stamp(ms: f64) -> String {
    let (date, rest) = date(ms);
    format!("{}T{:02}{:02}{:02}Z", date.replace('-', ""), rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60)
}

fn date(ms: f64) -> (String, i64) {
    let ms = ms.floor() as i64;
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil::civil_from_days(days);
    (format!("{year:04}-{month:02}-{day:02}"), rest)
}

/// ISO 8601 date and time as POSIX ms, UTC, or POSIX ms as a number: `2026-12-13T10:15:00Z`,
/// with seconds' fractions, or with an offset (`+01:00`); without a
/// zone, the time is `local`'s offset from UTC, minutes, applied.
pub fn parse_time(text: &str, local: i64) -> Option<f64> {
    let text = text.trim();
    // POSIX ms, as a replay's stills are named.
    if let Ok(ms) = text.parse::<f64>() {
        return Some(ms);
    }
    let (date, time) = text.split_once(['T', ' '])?;
    let mut d = date.split('-');
    let (year, month, day): (i64, u32, u32) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let (clock, offset) = if let Some(clock) = time.strip_suffix('Z') {
        (clock, 0)
    } else if let Some(at) = time.rfind(['+', '-']) {
        let (clock, zone) = time.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let (h, m) = zone[1..].split_once(':').unwrap_or((&zone[1..], "0"));
        (clock, sign * (h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?))
    } else {
        (time, local)
    };
    let mut c = clock.split(':');
    let hours: i64 = c.next()?.parse().ok()?;
    let minutes: i64 = c.next().unwrap_or("0").parse().ok()?;
    let seconds: f64 = c.next().unwrap_or("0").parse().ok()?;
    let days = civil::days_from_civil(year, month, day);
    let minutes_utc = days * 1440 + hours * 60 + minutes - offset;
    Some(minutes_utc as f64 * 60_000.0 + seconds * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_items() -> Vec<Item> {
        vec![
            Item::Frame(Frame { now: 1234.5, utc: 1_796_206_272_345.0, flags: flags::GAVE | flags::MENU, cpu_ms: 3.25, gpu_ms: f32::NAN, pos: [-2.7e6, -4.3e6, 3.8e6], att: [0.1, 0.2, 0.3, 0.9], ev100: 12.5 }),
            Item::KeyDown { code: "KeyW".into(), key: "w".into(), repeat: false },
            Item::KeyUp { code: "KeyW".into() },
            Item::KeysLost,
            Item::Pointer { x: 10.5, y: 20.0 },
            Item::PointerMoved { x: 640.0, y: 401.5 },
            Item::PointerUp,
            Item::Finger { id: 3, phase: Phase::Move, x: 12.0, y: 7.5 },
            Item::Pinch { larger: 0.25 },
            Item::MouseCaptured,
            Item::MouseLost,
            Item::MouseMoved { dx: 1.5, dy: -2.0 },
            Item::MouseButton { button: 2, down: true },
            Item::MouseWheel { delta: -3.0, mode: 1 },
            Item::Pads(vec![Pad { index: 0, id: "Steam Deck (STANDARD GAMEPAD Vendor: 28de Product: 1205)".into(), mapping: "standard".into(), timestamp: 99.25, axes: vec![0.5, -0.25, 0.0, 0.0], buttons: vec![0.0, 1.0] }]),
            Item::Pads(vec![Pad { index: 1, id: "x".into(), mapping: String::new(), timestamp: 1.0, axes: vec![0.1, 0.2], buttons: vec![] }]),
            Item::Resize { width: 1280, height: 800 },
            Item::Display { hz: 90.0 },
            Item::Modes(vec![60.0, 90.0]),
            Item::Scene { query: "?lat=1&lon=2".into() },
            Item::Layout { id: "pad".into(), layout: "{}".into() },
            Item::Level(Level { scale: 0.75, rung: 2, rate: 45.0, reach: 1, display: 90.0, why: "Slow".into() }),
            Item::Key(Key { utc: 5.0, address: "?aircraft=pc21".into(), flight: "{\"paused\":false}".into(), keys: vec!["KeyW".into()], mouse: true, last_frame: 1200.0, ev100: 11.0 }),
            Item::Second(Second { tiles: 412, tiles_hash: 0xdead_beef, passes: "scene:3.100;sky:0.200".into() }),
            Item::Note { text: "surface: lost".into() },
            Item::Air(vec![1.0, 0.125, -3.7]),
        ]
    }

    /// Every item reads back as it was written, NaN as NaN.
    #[test]
    fn items_read_back() {
        let items = all_items();
        let mut bytes = Vec::new();
        for item in &items {
            Encoder(&mut bytes).item(item);
        }
        let (read, clean) = decode(&bytes);
        assert!(clean);
        assert_eq!(read.len(), items.len());
        for (a, b) in read.iter().zip(&items) {
            match (a, b) {
                (Item::Frame(a), Item::Frame(b)) => assert!(a.gpu_ms.is_nan() && Frame { gpu_ms: 0.0, ..*a } == Frame { gpu_ms: 0.0, ..*b }),
                _ => assert_eq!(a, b),
            }
        }
    }

    /// A record cut anywhere gives the items before the cut.
    #[test]
    fn a_cut_record_gives_what_it_has() {
        let items = all_items();
        let mut bytes = Vec::new();
        let mut ends = Vec::new();
        for item in &items {
            Encoder(&mut bytes).item(item);
            ends.push(bytes.len());
        }
        for cut in 0..bytes.len() {
            let (read, clean) = decode(&bytes[..cut]);
            assert_eq!(read.len(), ends.iter().filter(|&&e| e <= cut).count(), "cut at {cut}");
            assert_eq!(clean, ends.contains(&cut) || cut == 0);
        }
    }

    /// Pads that read the same are written once.
    #[test]
    fn the_tape_writes_pads_once() {
        let mut tape = Tape::new();
        let (axes, buttons) = ([0.5, 0.0], [1.0]);
        for _ in 0..3 {
            tape.pads([(0u32, "pad", "standard", 5.0, &axes[..], &buttons[..])].into_iter());
        }
        let once = tape.buffer.len();
        // Only the time changed: the time, and no value.
        tape.pads([(0u32, "pad", "standard", 6.0, &axes[..], &buttons[..])].into_iter());
        assert_eq!(tape.buffer.len(), once + 1 + 8 + 2);
        // One axis changed: that axis.
        let moved = [0.25, 0.0];
        tape.pads([(0u32, "pad", "standard", 7.0, &moved[..], &buttons[..])].into_iter());
        assert_eq!(tape.buffer.len(), once + 11 + 11 + 5);
        // Another pad: whole.
        tape.pads([(1u32, "other", "standard", 8.0, &moved[..], &buttons[..])].into_iter());
        let (items, clean) = decode(&tape.buffer);
        assert!(clean);
        let pad = |index: u32, id: &str, timestamp: f64, axes: [f64; 2]| Item::Pads(vec![Pad { index, id: id.into(), mapping: "standard".into(), timestamp, axes: axes.to_vec(), buttons: vec![1.0] }]);
        assert_eq!(items, [pad(0, "pad", 5.0, axes), pad(0, "pad", 6.0, axes), pad(0, "pad", 7.0, moved), pad(1, "other", 8.0, moved)]);
        // The pads again after a key item are whole: a chunk starts with them.
        let before = tape.buffer.len();
        tape.pads_again();
        assert_eq!(decode(&tape.buffer[before..]).0, [pad(1, "other", 8.0, moved)]);
        // The buffer swapped keeps its size, and no allocation follows.
        let capacity = tape.buffer.capacity();
        let (full, _) = tape.swap(Vec::with_capacity(TAPE_BYTES));
        assert_eq!(full.capacity(), capacity);
        assert!(tape.buffer.is_empty() && tape.buffer.capacity() >= TAPE_BYTES);
    }

    #[test]
    fn set_hashes_ignore_order() {
        assert_eq!(set_hash([1, 2, 3].into_iter()), set_hash([3, 1, 2].into_iter()));
        assert_ne!(set_hash([1, 2, 3].into_iter()), set_hash([1, 2, 4].into_iter()));
        assert_eq!(set_hash(std::iter::empty()), 0);
    }

    #[test]
    fn times_read_and_write() {
        // `date -u -d @1796206272.345`: 2026-12-02T10:11:12.345Z.
        assert_eq!(iso(1_796_206_272_345.0), "2026-12-02T10:11:12.345Z");
        assert_eq!(stamp(1_796_206_272_345.0), "20261202T101112Z");
        assert_eq!(parse_time("2026-12-02T10:11:12.345Z", 0), Some(1_796_206_272_345.0));
        assert_eq!(parse_time("2026-12-02T11:11:12.345+01:00", 0), Some(1_796_206_272_345.0));
        assert_eq!(parse_time("2026-12-02 02:11:12.345", -480), Some(1_796_206_272_345.0));
        assert_eq!(parse_time("2000-02-29T00:00Z", 0), Some(951_782_400_000.0));
        assert_eq!(parse_time("tomorrow", 0), None);
        assert_eq!(parse_time("1796206272345", 0), Some(1_796_206_272_345.0));
    }
}
