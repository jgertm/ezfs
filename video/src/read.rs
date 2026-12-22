//! Reads a video of ours (mp4.rs): for a player that has no reader of MP4
//! files, and for a comparison of two videos.

use std::ops::Range;

use openh264::formats::YUVSource;

use crate::GROUP;
use crate::mp4::{boxes, prints};

/// Where all is in a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Reel<'a> {
    pub size: (usize, usize),
    /// Frames a second.
    pub rate: u32,
    /// The decoder's settings, an `avcC` box without its head.
    pub settings: &'a [u8],
    /// The bytes of each frame. Each `GROUP`th one needs no other.
    pub frames: Vec<&'a [u8]>,
    /// A number for each frame, made from its pixels before they were
    /// encoded: two frames with the same number are the same to the last
    /// bit.
    pub fingerprints: Vec<u64>,
}

fn within<'a>(file: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(file, |file, name| boxes(file).find(|(kind, _)| kind == *name).map(|b| b.1))
}

fn word(of: &[u8], n: usize) -> Option<usize> {
    Some(u32::from_be_bytes(of.get(n * 4..n * 4 + 4)?.try_into().ok()?) as usize)
}

/// The video in `file`, or none if it is not one that this library wrote.
pub fn read(file: &[u8]) -> Option<Reel<'_>> {
    let media = within(file, &[b"moov", b"trak", b"mdia"])?;
    let table = within(media, &[b"minf", b"stbl"])?;
    let entry = within(table, &[b"stsd"])?.get(16..)?;
    let side = |at: usize| Some(u16::from_be_bytes(entry.get(at..at + 2)?.try_into().ok()?) as usize);
    let sizes = within(table, &[b"stsz"])?;
    let mut at = word(within(table, &[b"stco"])?, 2)?;
    let frames = (0..word(sizes, 2)?)
        .map(|n| {
            let from = at;
            at += word(sizes, 3 + n)?;
            file.get(from..at)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Reel { size: (side(24)?, side(26)?), rate: word(within(media, &[b"mdhd"])?, 3)? as u32, settings: within(entry.get(78..)?, &[b"avcC"])?, frames, fingerprints: prints(file)? })
}

/// The way back of `planes`: the constants are those of Recommendation
/// ITU-R BT.709-6 too. The library's own conversion is that of BT.601.
fn rgb(picture: &impl YUVSource) -> Vec<u8> {
    let (kr, kb) = (0.2126_f32, 0.0722);
    let (width, height) = picture.dimensions();
    let (luma, blue, red) = picture.strides();
    let mut out = Vec::with_capacity(width * height * 3);
    for (row, col) in (0..height).flat_map(|row| (0..width).map(move |col| (row, col))) {
        let y = (picture.y()[row * luma + col] as f32 - 16.0) / 219.0;
        let u = (picture.u()[row / 2 * blue + col / 2] as f32 - 128.0) / 224.0;
        let v = (picture.v()[row / 2 * red + col / 2] as f32 - 128.0) / 224.0;
        let (r, b) = (y + 2.0 * (1.0 - kr) * v, y + 2.0 * (1.0 - kb) * u);
        let g = (y - kr * r - kb * b) / (1.0 - kr - kb);
        out.extend([r, g, b].map(|c| (c * 255.0).round() as u8));
    }
    out
}

impl Reel<'_> {
    /// How many frames need no frame before them but the first of them.
    pub const GROUP: usize = GROUP;

    /// The groups that can be decoded alone, each as its frames.
    pub fn groups(&self) -> Vec<Range<usize>> {
        (0..self.frames.len()).step_by(GROUP).map(|n| n..(n + GROUP).min(self.frames.len())).collect()
    }

    /// The pixels of a group's frames, rows of RGB bytes.
    pub fn pixels(&self, group: Range<usize>) -> Result<Vec<Vec<u8>>, String> {
        let error = |e: openh264::Error| format!("the video's decoder: {e}");
        let annex_b = |unit: &[u8]| [&[0, 0, 0, 1], unit].concat();
        // avcC: six bytes, the sequence parameter set after its length,
        // one byte, and the picture parameter set after its length.
        let length = u16::from_be_bytes([self.settings[6], self.settings[7]]) as usize;
        let mut decoder = openh264::decoder::Decoder::new().map_err(error)?;
        for parameters in [&self.settings[8..8 + length], &self.settings[8 + length + 3..]] {
            decoder.decode(&annex_b(parameters)).map_err(error)?;
        }
        group
            .map(|n| {
                let (mut rest, mut stream) = (self.frames[n], Vec::new());
                while let Some(length) = word(rest, 0) {
                    stream.extend(annex_b(&rest[4..4 + length]));
                    rest = &rest[4 + length..];
                }
                let picture = decoder.decode(&stream).map_err(error)?.ok_or_else(|| format!("frame {n} of the video is not one"))?;
                Ok(rgb(&picture))
            })
            .collect()
    }
}
