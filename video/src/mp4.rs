//! The MP4 file: ISO/IEC 14496-12 (the boxes), 14496-14 (the brand) and
//! 14496-15 (`avc1` and `avcC`). One track, its frames in one chunk and
//! as long as each other.

use std::io::{Seek, SeekFrom, Write};

use crate::Group;

/// The box with the fingerprints of the frames, a `uuid` box of our own.
const FINGERPRINTS: [u8; 16] = *b"ezfs-pixels-1\0\0\0";

/// A box: its size, its kind and what is in it.
fn boxed(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    [&(size as u32).to_be_bytes()[..], kind].into_iter().chain(parts.iter().copied()).collect::<Vec<_>>().concat()
}

fn words(of: impl IntoIterator<Item = u32>) -> Vec<u8> {
    of.into_iter().flat_map(u32::to_be_bytes).collect()
}

/// No turn, no change of size: the matrix of a track.
const UPRIGHT: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

/// The boxes of `file`: each one's kind and what is in it.
pub fn boxes(mut file: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(file.get(..4)?.try_into().ok()?) as usize;
        let kind = file.get(4..8)?.try_into().ok()?;
        // A size of 1 has the size, of 64 bits, after the kind.
        let (head, size) = if size == 1 { (16, u64::from_be_bytes(file.get(8..16)?.try_into().ok()?) as usize) } else { (8, size) };
        let inside = file.get(head..size)?;
        file = &file[size..];
        Some((kind, inside))
    })
}

/// The fingerprints of the frames, from their box.
pub fn prints(file: &[u8]) -> Option<Vec<u64>> {
    let data = boxes(file).find_map(|(kind, inside)| if &kind == b"uuid" { inside.strip_prefix(&FINGERPRINTS) } else { None })?;
    Some(data.chunks_exact(8).map(|b| u64::from_be_bytes(b.try_into().expect("eight bytes"))).collect())
}

pub struct Writer<W: Write + Seek> {
    to: W,
    /// Where the frames start: after the head of their box.
    start: u64,
    sizes: Vec<u32>,
    keys: Vec<u32>,
    prints: Vec<u8>,
    parameters: [Vec<u8>; 2],
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(mut to: W) -> Result<Writer<W>, String> {
        let head = boxed(b"ftyp", &[b"isom", &words([0x200]), b"isomiso2avc1mp41"]);
        // The size, of 64 bits, comes once all frames are there.
        let data = [&words([1])[..], b"mdat", &[0; 8]].concat();
        to.write_all(&head).and_then(|()| to.write_all(&data)).map_err(|e| e.to_string())?;
        Ok(Writer { to, start: (head.len() + data.len()) as u64, sizes: Vec::new(), keys: Vec::new(), prints: Vec::new(), parameters: Default::default() })
    }

    pub fn group(&mut self, group: Group) -> Result<(), String> {
        if self.sizes.is_empty() {
            self.parameters = group.parameters;
        } else if self.parameters != group.parameters {
            return Err("the video's encoders do not agree".into());
        }
        for sample in group.samples {
            self.to.write_all(&sample.data).map_err(|e| e.to_string())?;
            self.sizes.push(sample.data.len() as u32);
            if sample.key {
                self.keys.push(self.sizes.len() as u32);
            }
            self.prints.extend(sample.fingerprint.to_be_bytes());
        }
        Ok(())
    }

    pub fn finish(mut self, (width, height): (usize, usize), rate: u32) -> Result<W, String> {
        let count = self.sizes.len() as u32;
        let [sps, pps] = &self.parameters;
        if count == 0 || sps.len() < 4 {
            return Err("a video without a frame".into());
        }
        let size: u64 = self.sizes.iter().map(|s| *s as u64).sum();
        let (w, h) = (width as u32, height as u32);
        let avcc = boxed(b"avcC", &[&[1, sps[1], sps[2], sps[3], 0xff, 0xe1], &(sps.len() as u16).to_be_bytes(), sps, &[1], &(pps.len() as u16).to_be_bytes(), pps]);
        // The colours again, for a player that does not look in the stream:
        // BT.709 three times, the levels of video.
        let colr = boxed(b"colr", &[b"nclx", &[0, 1, 0, 1, 0, 1, 0]]);
        let square = boxed(b"pasp", &[&words([1, 1])]);
        let entry = boxed(
            b"avc1",
            &[&[0, 0, 0, 0, 0, 0, 0, 1], &[0; 16], &words([w << 16 | h, 0x48_0000, 0x48_0000, 0]), &[0, 1], &[0; 32], &[0, 24, 0xff, 0xff], &avcc, &colr, &square],
        );
        let stbl = boxed(
            b"stbl",
            &[
                &boxed(b"stsd", &[&words([0, 1]), &entry]),
                &boxed(b"stts", &[&words([0, 1, count, 1])]),
                &boxed(b"stss", &[&words([0, self.keys.len() as u32]), &words(self.keys.iter().copied())]),
                &boxed(b"stsc", &[&words([0, 1, 1, count, 1])]),
                &boxed(b"stsz", &[&words([0, 0, count]), &words(self.sizes.iter().copied())]),
                &boxed(b"stco", &[&words([0, 1, self.start as u32])]),
            ],
        );
        let here = boxed(b"dref", &[&words([0, 1]), &boxed(b"url ", &[&words([1])])]);
        let minf = boxed(b"minf", &[&boxed(b"vmhd", &[&words([1, 0, 0])]), &boxed(b"dinf", &[&here]), &stbl]);
        // No time of making: the same frames give the same file. `und`, no
        // language.
        let mdhd = boxed(b"mdhd", &[&words([0, 0, 0, rate, count, 0x55c4_0000])]);
        let hdlr = boxed(b"hdlr", &[&words([0, 0]), b"vide", &[0; 12], b"ezfs\0"]);
        let tkhd = boxed(b"tkhd", &[&words([3, 0, 0, 1, 0, count, 0, 0, 0, 0]), &words(UPRIGHT), &words([w << 16, h << 16])]);
        let trak = boxed(b"trak", &[&tkhd, &boxed(b"mdia", &[&mdhd, &hdlr, &minf])]);
        let mvhd = boxed(b"mvhd", &[&words([0, 0, 0, rate, count, 0x10000, 0x100_0000, 0, 0]), &words(UPRIGHT), &[0; 24], &words([2])]);
        let end = [boxed(b"moov", &[&mvhd, &trak]), boxed(b"uuid", &[&FINGERPRINTS, &self.prints])].concat();
        self.to
            .write_all(&end)
            .and_then(|()| self.to.seek(SeekFrom::Start(self.start - 8)))
            .and_then(|_| self.to.write_all(&(size + 16).to_be_bytes()))
            .and_then(|()| self.to.flush())
            .map_err(|e| e.to_string())?;
        Ok(self.to)
    }
}
