//! Builds the stars file, `assets/sky/stars.bin`, from the Yale Bright
//! Star Catalogue: see `sky::stars` for the format.

use std::path::PathBuf;

use clap::Parser;
use glam::Vec3;
use sky::stars::{self, Star};

#[derive(Parser)]
#[command(about = "Builds the stars file from the Bright Star Catalogue")]
struct Args {
    /// The catalogue, catalog.gz of CDS V/50.
    #[arg(long)]
    catalogue: PathBuf,
    /// The CIE 1931 2° colour-matching functions, CSV.
    #[arg(long)]
    cie: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

/// The contents of a gzip file (RFC 1952).
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 18 || bytes[0..3] != [0x1f, 0x8b, 8] {
        return Err("not a gzip file".into());
    }
    let flags = bytes[3];
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += bytes[at..].iter().position(|&b| b == 0).ok_or("unterminated header")? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    miniz_oxide::inflate::decompress_to_vec(&bytes[at..bytes.len() - 8]).map_err(|e| format!("{e:?}"))
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let catalogue = String::from_utf8_lossy(&gunzip(&read(&args.catalogue)?)?).into_owned();
    let cie = sky::atmosphere::read_cie(&String::from_utf8_lossy(&read(&args.cie)?))?;
    let entries = stars::read_catalogue(&catalogue)?;
    let stars: Vec<Star> = entries
        .iter()
        .map(|entry| {
            let (direction, motion) = stars::direction(entry);
            // A star without a colour is given the sun's.
            let colour = stars::black_body(stars::temperature(entry.b_v.unwrap_or(0.65)), &cie);
            let illuminance = sky::illuminance_of_magnitude(entry.v);
            Star {
                direction: direction.as_vec3(),
                motion: motion.as_vec3(),
                illuminance: Vec3::from_array(colour.map(|c| (c * illuminance) as f32)),
            }
        })
        .collect();
    std::fs::write(&args.out, stars::encode(&stars)).map_err(|e| format!("{}: {e}", args.out.display()))?;
    eprintln!("{} stars", stars.len());
    Ok(())
}
