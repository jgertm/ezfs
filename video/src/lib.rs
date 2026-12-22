//! Writes a video of the simulator: H.264 in MP4 (README.md).
//!
//! The same frames give the same bytes, however the threads run: each
//! group of `GROUP` frames has an encoder of its own, which starts with a
//! picture that needs no other.

mod mp4;
mod read;

use std::collections::VecDeque;
use std::io::{Seek, Write};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;

use openh264::OpenH264API;
use openh264::encoder::{Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, RateControlMode, VuiConfig};
use openh264::formats::YUVSource;
use sha2::Digest;

pub use read::{Reel, read};

/// Frames in a group. A player that seeks decodes at most this many.
const GROUP: usize = 30;

/// Groups encoded at a time, at most. Each holds its frames, 46 MB at
/// 1280x800.
const ENCODERS: usize = 6;

/// A frame as the encoder takes it: 4:2:0, BT.709, the levels of video.
struct Planes {
    width: usize,
    height: usize,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl YUVSource for Planes {
    fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    fn strides(&self) -> (usize, usize, usize) {
        (self.width, self.width / 2, self.width / 2)
    }
    fn y(&self) -> &[u8] {
        &self.y
    }
    fn u(&self) -> &[u8] {
        &self.u
    }
    fn v(&self) -> &[u8] {
        &self.v
    }
}

/// Rows of BGRA bytes as planes. The numbers are those of Recommendation
/// ITU-R BT.709-6, item 3 (Kr 0.2126, Kb 0.0722) and the 8-bit levels of
/// its item 4 (black 16, white 235, colour 16 to 240), in 16 bits of
/// fraction.
fn planes(width: usize, height: usize, bgra: &[u8]) -> Planes {
    let fixed = |x: f64| (x * 65536.0).round() as i32;
    let (kr, kb) = (0.2126, 0.0722);
    let (luma, chroma) = (219.0 / 255.0, 224.0 / 255.0);
    let y_of = [kb, 1.0 - kr - kb, kr].map(|k| fixed(k * luma));
    let u_of = [0.5, -(1.0 - kr - kb) / (2.0 * (1.0 - kb)), -kr / (2.0 * (1.0 - kb))].map(|k| fixed(k * chroma));
    let v_of = [-kb / (2.0 * (1.0 - kr)), -(1.0 - kr - kb) / (2.0 * (1.0 - kr)), 0.5].map(|k| fixed(k * chroma));
    let y = bgra.chunks_exact(4).map(|p| (((0..3).map(|c| y_of[c] * p[c] as i32).sum::<i32>() + (16 << 16) + (1 << 15)) >> 16) as u8).collect();
    let colour = |of: [i32; 3]| {
        bgra.chunks_exact(width * 8)
            .flat_map(|rows| {
                let (above, below) = rows.split_at(width * 4);
                above.chunks_exact(8).zip(below.chunks_exact(8)).map(move |(a, b)| {
                    let sum: i32 = (0..3).map(|c| of[c] * (a[c] as i32 + a[c + 4] as i32 + b[c] as i32 + b[c + 4] as i32)).sum();
                    ((sum + (128 << 18) + (1 << 17)) >> 18) as u8
                })
            })
            .collect()
    };
    Planes { width, height, y, u: colour(u_of), v: colour(v_of) }
}

/// A frame, encoded.
struct Sample {
    /// The access unit, its units with their length before each and
    /// without the parameter sets.
    data: Vec<u8>,
    /// Whether it needs no other frame.
    key: bool,
    /// Of the pixels that it was made from (`Reel::fingerprints`).
    fingerprint: u64,
}

struct Group {
    samples: Vec<Sample>,
    /// The sequence and the picture parameter set.
    parameters: [Vec<u8>; 2],
}

/// The units of an Annex B stream without their start codes.
fn units(stream: &[u8]) -> Vec<&[u8]> {
    let starts: Vec<usize> = (0..stream.len().saturating_sub(2)).filter(|&i| stream[i..i + 3] == [0, 0, 1]).collect();
    starts
        .iter()
        .enumerate()
        .map(|(n, &at)| {
            let end = starts.get(n + 1).copied().unwrap_or(stream.len());
            let unit = &stream[at + 3..end];
            // The zeros before the next start code are not of the unit.
            &unit[..unit.iter().rposition(|b| *b != 0).map_or(0, |last| last + 1)]
        })
        .collect()
}

fn encode(frames: Receiver<Arc<[u8]>>, (width, height): (usize, usize), rate: u32) -> Result<Group, String> {
    let config = EncoderConfig::new()
        .max_frame_rate(FrameRate::from_hz(rate as f32))
        // Each frame at the encoder's constant quantizer, 26: no budget of
        // bits makes one frame worse than the next, and none is left out.
        .rate_control_mode(RateControlMode::Off)
        .skip_frames(false)
        .intra_frame_period(IntraFramePeriod::from_num_frames(GROUP as u32))
        .scene_change_detect(false)
        // It would leave out what changed little.
        .background_detection(false)
        .num_threads(1)
        .vui(VuiConfig::bt709());
    let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config).map_err(|e| format!("the video's encoder: {e}"))?;
    let mut group = Group { samples: Vec::new(), parameters: Default::default() };
    for bgra in frames {
        let fingerprint = u64::from_be_bytes(sha2::Sha256::digest(&bgra)[..8].try_into().expect("eight bytes"));
        let planes = planes(width, height, &bgra);
        drop(bgra);
        let bits = encoder.encode(&planes).map_err(|e| format!("a frame of the video: {e}"))?;
        let key = matches!(bits.frame_type(), FrameType::IDR);
        let stream = bits.to_vec();
        let mut data = Vec::with_capacity(stream.len());
        for unit in units(&stream) {
            match unit[0] & 31 {
                7 => group.parameters[0] = unit.to_vec(),
                8 => group.parameters[1] = unit.to_vec(),
                _ => {
                    data.extend((unit.len() as u32).to_be_bytes());
                    data.extend(unit);
                }
            }
        }
        group.samples.push(Sample { data, key, fingerprint });
    }
    Ok(group)
}

/// A video that is being written.
pub struct Video<W: Write + Seek> {
    size: (usize, usize),
    rate: u32,
    groups: VecDeque<JoinHandle<Result<Group, String>>>,
    /// To the encoder of the last group, and how many frames it has.
    frames: Option<(SyncSender<Arc<[u8]>>, usize)>,
    file: mp4::Writer<W>,
}

impl<W: Write + Seek> Video<W> {
    /// A video of `rate` frames a second. A side of an odd number of
    /// pixels loses the last one: the colours have half the size.
    pub fn new(to: W, (width, height): (u32, u32), rate: u32) -> Result<Video<W>, String> {
        let size = (width as usize & !1, height as usize & !1);
        if size.0 < 16 || size.1 < 16 || size.0.max(size.1) > 3840 || size.0.min(size.1) > 2160 {
            return Err(format!("a video of {width}x{height}: the encoder takes 16x16 to 3840x2160"));
        }
        Ok(Video { size, rate, groups: VecDeque::new(), frames: None, file: mp4::Writer::new(to)? })
    }

    /// The next frame: its rows of BGRA bytes, of `width` pixels. Waits
    /// while every encoder is at work.
    pub fn frame(&mut self, width: u32, bgra: Vec<u8>) -> Result<(), String> {
        let row = width as usize * 4;
        let (w, h) = self.size;
        if row < w * 4 || bgra.len() < row * h {
            return Err(format!("a frame of {width} pixels a row and {} bytes in a video of {w}x{h}", bgra.len()));
        }
        let bgra: Arc<[u8]> = if row == w * 4 && bgra.len() == row * h { bgra.into() } else { bgra.chunks_exact(row).take(h).flat_map(|r| &r[..w * 4]).copied().collect() };
        if self.frames.as_ref().is_none_or(|(_, n)| *n == GROUP) {
            self.frames = None;
            if self.groups.len() == ENCODERS {
                self.write_first()?;
            }
            let (to, from) = sync_channel(GROUP);
            let (size, rate) = (self.size, self.rate);
            self.groups.push_back(std::thread::Builder::new().name("video".into()).spawn(move || encode(from, size, rate)).map_err(|e| e.to_string())?);
            self.frames = Some((to, 0));
        }
        let (to, n) = self.frames.as_mut().expect("set above");
        *n += 1;
        // An encoder that failed takes no more: its error comes with its group.
        let _ = to.send(bgra);
        Ok(())
    }

    fn write_first(&mut self) -> Result<(), String> {
        let Some(group) = self.groups.pop_front() else { return Ok(()) };
        self.file.group(group.join().map_err(|_| "the video's encoder stopped")??)
    }

    /// Writes what is left and the index: without it nothing plays.
    pub fn finish(mut self) -> Result<W, String> {
        self.frames = None;
        while !self.groups.is_empty() {
            self.write_first()?;
        }
        self.file.finish(self.size, self.rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const SIZE: (u32, u32) = (320, 200);

    /// A ramp that moves, with a square of one colour.
    fn frame(n: usize) -> Vec<u8> {
        (0..SIZE.1 as usize)
            .flat_map(|y| (0..SIZE.0 as usize).map(move |x| (x, y)))
            .flat_map(|(x, y)| if (40..120).contains(&x) && (40..120).contains(&y) { [30, 60, 220, 255] } else { [((x + n) / 2) as u8, y as u8, (n * 2) as u8, 255] })
            .collect()
    }

    fn video(frames: usize) -> Vec<u8> {
        let mut video = Video::new(Cursor::new(Vec::new()), SIZE, 60).unwrap();
        (0..frames).for_each(|n| video.frame(SIZE.0, frame(n)).unwrap());
        video.finish().unwrap().into_inner()
    }

    #[test]
    fn the_frames_come_back() {
        let file = video(75);
        let reel = read(&file).unwrap();
        assert_eq!((reel.size, reel.rate, reel.frames.len(), reel.fingerprints.len()), ((320, 200), 60, 75, 75));
        assert_eq!(reel.groups(), [0..30, 30..60, 60..75]);
        for group in reel.groups() {
            for (n, pixels) in group.clone().zip(reel.pixels(group).unwrap()) {
                let off = frame(n).chunks_exact(4).zip(pixels.chunks_exact(3)).map(|(p, q)| p[1].abs_diff(q[1]) as f64).sum::<f64>() / (320.0 * 200.0);
                assert!(off < 4.0, "frame {n} is {off} levels off");
            }
        }
        assert_eq!(read(&file[..file.len() / 2]), None);
        assert_eq!(read(b"no video"), None);
    }

    #[test]
    fn the_same_frames_give_the_same_bytes() {
        let files: Vec<_> = (0..3).map(|_| video(200)).collect();
        assert!(files.windows(2).all(|w| w[0] == w[1]));
    }

    /// A change too small for the encoder is in the fingerprint.
    #[test]
    fn a_frame_has_the_fingerprint_of_its_pixels() {
        let mut other = Video::new(Cursor::new(Vec::new()), SIZE, 60).unwrap();
        for n in 0..40 {
            let mut pixels = frame(n);
            pixels[0] ^= u8::from(n == 33);
            other.frame(SIZE.0, pixels).unwrap();
        }
        let (a, b) = (video(40), other.finish().unwrap().into_inner());
        let [a, b] = [&a, &b].map(|file| read(file).unwrap().fingerprints);
        assert_eq!(a.len(), 40);
        assert_eq!((0..40).filter(|&n| a[n] != b[n]).collect::<Vec<_>>(), [33]);
    }

    /// Black, white and the primaries of BT.709: Recommendation ITU-T
    /// H.273 and BT.709-6 give 16 and 235 for the ends of the greys, and
    /// 240 or 16 for a primary's own colour difference.
    #[test]
    fn the_colours_are_those_of_bt_709() {
        let of = |bgr: [u8; 3]| {
            let p = planes(2, 2, &[bgr[0], bgr[1], bgr[2], 255].repeat(4));
            (p.y[0], p.u[0], p.v[0])
        };
        assert_eq!(of([0, 0, 0]), (16, 128, 128));
        assert_eq!(of([255, 255, 255]), (235, 128, 128));
        assert_eq!(of([255, 0, 0]).1, 240);
        assert_eq!(of([0, 0, 255]).2, 240);
        assert_eq!(of([0, 255, 0]), (173, 42, 26));
    }
}
