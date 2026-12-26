//! A film for a person's ear: a recording and the simulator by turns, with a
//! label that says which of them is heard.

use page::{Case, Clip};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// How long a turn is, s, and how long it takes to come and to go.
pub const TURN: usize = 2;
const FADE: f64 = 0.012;

/// The picture, and the size of the font's pixels in it.
const SIZE: [usize; 2] = [1280, 720];
const LARGE: usize = 20;
const SMALL: usize = 6;
const REAL: [u8; 3] = [0x18, 0x58, 0xb0];
const GAME: [u8; 3] = [0xc0, 0x5a, 0x10];

/// A turn: whose it is, its case, and what is heard.
pub struct Turn {
    pub real: bool,
    pub case: String,
    pub samples: Vec<f32>,
}

/// `TURN` seconds of a clip from a sample on.
fn part(clip: &Clip, from: usize) -> Vec<f32> {
    let n = TURN * clip.rate as usize;
    let fade = FADE * clip.rate as f64;
    let bytes = clip.bytes();
    let x = bytes.chunks_exact(2).skip(from).take(n).map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32_768.0);
    x.enumerate().map(|(i, x)| (x * (i.min(n - 1 - i) as f64 / fade).min(1.0)) as f32).collect()
}

/// The turns of all the cases with a recording. Each case comes twice, the
/// second time with the turns exchanged: each moment is heard from both.
pub fn turns(cases: &[Case]) -> Vec<Turn> {
    let of = |c: &Case| {
        let Some(r) = &c.recorded else { return vec![] };
        let clips = [&r.synthesizer, &r.recording];
        let n = TURN * r.recording.rate as usize;
        let long = clips.map(|c| c.bytes().len() / 2).into_iter().min().unwrap_or(0);
        assert!(long >= n, "a recording must have {TURN} s or more: {} {}", c.power, c.place);
        // From the first moment to the last evenly, if they are no whole number of turns.
        let moments = long.div_ceil(n);
        let from = |i: usize| (long - n) * i / (moments - 1).max(1);
        let place = if c.place == "cockpit" { "cockpit" } else { "outside" };
        let flight = if c.power == "full" { "full power" } else { &c.power };
        let turn = |i: usize| {
            let real = (i + i / moments * (moments + 1)) % 2 == 0;
            Turn { real, case: format!("{place}, {flight}"), samples: part(clips[real as usize], from(i % moments)) }
        };
        (0..2 * moments).map(turn).collect()
    };
    cases.iter().flat_map(of).collect()
}

/// Writes `text` in the middle of a picture, its top at `top`, in the HUD's
/// font: records of a character's code and 15 rows of 16 pixels, a bit each
/// (render/font/rasterize.py).
fn write(picture: &mut [u8], glyphs: &[u8], text: &str, top: usize, pixel: usize) {
    const ADVANCE: usize = 7;
    let left = (SIZE[0] - text.chars().count() * ADVANCE * pixel) / 2;
    for (n, c) in text.chars().enumerate() {
        let glyph = glyphs.chunks_exact(34).find(|r| r[..4] == (c as u32).to_le_bytes()).unwrap_or_else(|| panic!("the font has no {c:?}"));
        for (y, row) in glyph[4..].chunks_exact(2).enumerate() {
            let row = u16::from_le_bytes([row[0], row[1]]);
            for x in (0..16).filter(|x| row >> x & 1 == 1) {
                let across = left + (n * ADVANCE + x) * pixel;
                for down in 0..pixel {
                    let at = 3 * ((top + y * pixel + down) * SIZE[0] + across);
                    picture[at..at + 3 * pixel].fill(255);
                }
            }
        }
    }
}

/// The turns as a film. Their sound goes into a WAV file beside it.
pub fn film(ffmpeg: &Path, glyphs: &[u8], name: &str, rate: u32, turns: &[Turn], out: &Path) {
    let sound = out.with_extension("wav");
    let samples: Vec<f32> = turns.iter().flat_map(|t| t.samples.iter().copied()).collect();
    crate::flights::wav(&sound, rate, &Clip::new(rate, &samples).bytes()).expect("the WAV");
    let mut made = Command::new(ffmpeg)
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{}", SIZE[0], SIZE[1])])
        .args(["-framerate", &format!("1/{TURN}"), "-i", "-", "-i"])
        .arg(&sound)
        .args(["-r", "25", "-c:v", "libopenh264", "-b:v", "400k", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-movflags", "+faststart"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    let mut pictures = made.stdin.take().expect("its input");
    for t in turns {
        let mut picture = (if t.real { REAL } else { GAME }).repeat(SIZE[0] * SIZE[1]);
        write(&mut picture, glyphs, if t.real { "REAL" } else { "GAME" }, 130, LARGE);
        write(&mut picture, glyphs, &format!("{name}: {}", t.case), 520, SMALL);
        pictures.write_all(&picture).expect("a picture");
    }
    drop(pictures);
    assert!(made.wait().expect("ffmpeg").success(), "the film");
}
