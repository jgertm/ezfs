//! Builds the tiles of the land's colour from the Blue Marble Next
//! Generation: README, "The land's colour". Run by //assets/land, not by
//! hand.
//!
//! `crop` decodes a month's image, or each of twelve, and keeps the
//! window a set needs; `tiles` turns the window into the set's tiles and
//! their index pages; `index` writes the root of the index over the sets.
//!
//! A tile's point is the mean, in linear sRGB reflectance, of the
//! source's pixels whose centres lie within half a point's spacing of it
//! each way and which the terrain says are land: water is the water
//! shader's, and the Blue Marble's shore pixels are part water, darker
//! and bluer than the land. A point with no such pixel takes the mean of
//! a box twice as wide, and so on. Every value is a function of the
//! point's place and level alone, so a point on an edge has the same
//! value in both its tiles.

mod beaches;
mod habitats;
mod woods;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use indexing::pages::{self, Paging};
use land::{LandTile, MONTH_BYTES, MONTHS, SIDE, bmng, colour};
use terrain::TileId;

#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Keep a window of the source's images, every month's
    Crop {
        /// West, south, east and north edges of what the source covers, degrees
        #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
        extent: Vec<f64>,
        /// West, south, east and north of the window to keep, degrees
        #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
        window: Vec<f64>,
        /// The window, as `crop` writes it
        #[arg(long)]
        out: PathBuf,
        /// The twelve months' images, January first
        images: Vec<PathBuf>,
    },
    /// Make a set's tiles and their pages
    Tiles {
        /// The window to make them from, as `crop` wrote it
        #[arg(long)]
        window: PathBuf,
        /// The CIE 1931 2-degree colour-matching functions, CSV
        #[arg(long)]
        cmf: PathBuf,
        /// The CIE standard illuminant D65, CSV
        #[arg(long)]
        d65: PathBuf,
        /// The root tiles' level
        #[arg(long)]
        root_level: u8,
        /// The finest level
        #[arg(long)]
        leaf_level: u8,
        /// Finest background colour level; zero uses leaf level
        #[arg(long, default_value = "0")]
        background_level: u8,
        /// The levels index pages are rooted at
        #[arg(long, value_delimiter = ',')]
        page_levels: Vec<u8>,
        /// The levels whose terrain tiles say where the land is, finest first
        #[arg(long, value_delimiter = ',')]
        mask_levels: Vec<u8>,
        /// Directories of terrain tiles, as the terrain's sets are built
        #[arg(long = "terrain")]
        terrain: Vec<PathBuf>,
        /// Mapped sandy beach outlines; only their neighbourhood is refined
        #[arg(long)]
        beaches: Option<PathBuf>,
        /// Baked polygon coverage for scrub, grass and wetland reflectance
        #[arg(long)]
        habitat: Option<PathBuf>,
        /// How much of the ground is the floor of a wood
        #[arg(long)]
        woods: Option<PathBuf>,
        /// What was made, JSON
        #[arg(long)]
        report: PathBuf,
        /// One directory for each root tile, named `<set>_<level>_<x>_<y>`
        dirs: Vec<PathBuf>,
    },
    /// Write the root of the index
    Index {
        /// The sets, as `tiler index` reads them
        #[arg(long)]
        layout: PathBuf,
        #[arg(long)]
        out: PathBuf,
        dirs: Vec<PathBuf>,
    },
}

/// A window of the source, every month: rows from the north, pixels of
/// `step` degrees, the first one's north-west corner at (`west`, `north`).
struct Window {
    west: f64,
    north: f64,
    step: f64,
    width: usize,
    height: usize,
    /// Whether it goes all the way round, so that its columns wrap.
    global: bool,
    /// r, g, b bytes as the images have them, each month.
    months: Vec<Vec<u8>>,
}

const WINDOW_MAGIC: &[u8; 8] = b"FSLWIN01";

impl Window {
    fn write(&self, path: &Path) -> Result<(), String> {
        let mut out = Vec::with_capacity(48 + self.months.len() * self.months[0].len());
        out.extend_from_slice(WINDOW_MAGIC);
        for v in [self.west, self.north, self.step] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [self.width as u64, self.height as u64, self.global as u64] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for month in &self.months {
            out.extend_from_slice(month);
        }
        fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn read(path: &Path) -> Result<Window, String> {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if bytes.len() < 56 || &bytes[..8] != WINDOW_MAGIC {
            return Err(format!("{}: not a window", path.display()));
        }
        let f = |n: usize| f64::from_le_bytes(bytes[8 + 8 * n..16 + 8 * n].try_into().unwrap());
        let u = |n: usize| u64::from_le_bytes(bytes[8 + 8 * n..16 + 8 * n].try_into().unwrap()) as usize;
        let (width, height) = (u(3), u(4));
        let plane = width * height * 3;
        if bytes.len() != 56 + MONTHS * plane {
            return Err(format!("{}: wrong length", path.display()));
        }
        Ok(Window {
            west: f(0),
            north: f(1),
            step: f(2),
            width,
            height,
            global: u(5) != 0,
            months: (0..MONTHS).map(|m| bytes[56 + m * plane..56 + (m + 1) * plane].to_vec()).collect(),
        })
    }
}

fn decode_jpeg(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let options = DecoderOptions::default().set_max_width(1 << 16).set_max_height(1 << 16).jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&data), options);
    let pixels = decoder.decode().map_err(|e| format!("{}: {e:?}", path.display()))?;
    let (width, height) = decoder.dimensions().ok_or(format!("{}: no dimensions", path.display()))?;
    Ok((width, height, pixels))
}

fn crop(extent: &[f64], window: &[f64], out: &Path, images: &[PathBuf]) -> Result<(), String> {
    if extent.len() != 4 || window.len() != 4 || images.len() != MONTHS {
        return Err("an extent, a window and twelve images".into());
    }
    let [ew, es, ee, en] = [extent[0], extent[1], extent[2], extent[3]];
    // Each image is 1.4 GB decoded at 500 m: four at a time.
    let mut months = Vec::new();
    let mut found = None;
    for chunk in images.chunks(4) {
        let decoded = laps::parallel::map(chunk, |_, path| -> Result<_, String> {
            let (width, height, pixels) = decode_jpeg(path)?;
            let step = (ee - ew) / width as f64;
            if ((en - es) / height as f64 - step).abs() > 1e-12 {
                return Err(format!("{}: pixels are not square in degrees", path.display()));
            }
            let col = |lon: f64| (((lon - ew) / step).floor().max(0.0) as usize).min(width);
            let row = |lat: f64| (((en - lat) / step).floor().max(0.0) as usize).min(height);
            let (c0, c1) = (col(window[0]), col(window[2]).max(col(window[0]) + 1).min(width));
            let (r0, r1) = (row(window[3]), row(window[1]).max(row(window[3]) + 1).min(height));
            let mut kept = Vec::with_capacity((c1 - c0) * (r1 - r0) * 3);
            for r in r0..r1 {
                kept.extend_from_slice(&pixels[(r * width + c0) * 3..(r * width + c1) * 3]);
            }
            Ok(((c0, r0, c1 - c0, r1 - r0, step, width), kept))
        });
        for result in decoded {
            let (shape, kept) = result?;
            if *found.get_or_insert(shape) != shape {
                return Err("the months' images differ in size".into());
            }
            months.push(kept);
        }
        laps::lap("decode");
    }
    let (c0, r0, width, height, step, full) = found.unwrap();
    Window { west: ew + c0 as f64 * step, north: en - r0 as f64 * step, step, width, height, global: c0 == 0 && width == full && (ee - ew - 360.0).abs() < 1e-9, months }.write(out)
}

/// What the terrain says of each pixel of the window, from the tile of
/// the finest of `levels` (finest first) that holds its centre: the
/// share of it that is land, from 4 x 4 places in it, 1 where there is
/// no tile; and the ground's mean slope over it, east and north, from
/// the heights at the middles of its edges, level where there is none.
fn land_of_pixels(window: &Window, levels: &[u8], dirs: &[PathBuf]) -> Result<(Vec<f32>, Vec<[f32; 2]>), String> {
    let blocks: HashMap<TileId, &PathBuf> = dirs
        .iter()
        .map(|dir| pages::block_of(dir).map(|b| (b, dir)).ok_or(format!("{}: not named for a tile", dir.display())))
        .collect::<Result<_, _>>()?;
    let (w, h) = (window.width, window.height);
    let mut land = vec![1.0f32; w * h];
    let mut slope = vec![[0.0f32; 2]; w * h];
    let east = window.west + w as f64 * window.step;
    let south = window.north - h as f64 * window.step;
    // Coarsest first, so that finer tiles write over it.
    for &level in levels.iter().rev() {
        let (sw, ne) = (TileId::containing(level, south.max(-90.0), window.west.max(-180.0)), TileId::containing(level, window.north.min(90.0) - 1e-9, east.min(180.0) - 1e-9));
        let ids: Vec<TileId> = (sw.y..=ne.y).flat_map(|y| (sw.x..=ne.x).map(move |x| TileId { level, x, y })).collect();
        let found = laps::parallel::map(&ids, |_, &id| -> Result<Vec<(usize, f32, [f32; 2])>, String> {
            let Some(dir) = (0..=level).rev().find_map(|l| blocks.get(&id.ancestor(l))) else { return Ok(Vec::new()) };
            let Ok(bytes) = fs::read(dir.join(id.file("ter"))) else { return Ok(Vec::new()) };
            let tile = terrain::decode(&bytes).map_err(|e| format!("terrain tile {}/{}/{}: {e}", id.level, id.x, id.y))?;
            let last = (terrain::GRID - 1) as f64;
            let between = |lat: f64, lon: f64, s: &dyn Fn(usize, usize) -> f64| {
                let u = ((lon - id.west()) / id.size() * last).clamp(0.0, last);
                let v = ((lat - id.south()) / id.size() * last).clamp(0.0, last);
                let (i, j) = ((u as usize).min(terrain::GRID - 2), (v as usize).min(terrain::GRID - 2));
                let (fu, fv) = (u - i as f64, v - j as f64);
                (s(i, j) * (1.0 - fu) + s(i + 1, j) * fu) * (1.0 - fv) + (s(i, j + 1) * (1.0 - fu) + s(i + 1, j + 1) * fu) * fv
            };
            let water = |lat: f64, lon: f64| between(lat, lon, &|a, b| tile.water_at(a, b));
            let height = |lat: f64, lon: f64| between(lat, lon, &|a, b| tile.at(a, b));
            // The pixels whose centres are in the tile.
            let first = |x: f64| ((x - 0.5).ceil().max(0.0)) as usize;
            let (c0, c1) = (first((id.west() - window.west) / window.step), first((id.west() + id.size() - window.west) / window.step).min(w));
            let (r0, r1) = (first((window.north - id.south() - id.size()) / window.step), first((window.north - id.south()) / window.step).min(h));
            let mut out = Vec::new();
            for r in r0..r1 {
                for c in c0..c1 {
                    let mut sum = 0.0;
                    for a in 0..4 {
                        for b in 0..4 {
                            let lon = window.west + (c as f64 + (a as f64 + 0.5) / 4.0) * window.step;
                            let lat = window.north - (r as f64 + (b as f64 + 0.5) / 4.0) * window.step;
                            sum += 1.0 - water(lat, lon);
                        }
                    }
                    // The slope across the pixel, on a sphere of the
                    // WGS 84 ellipsoid's mean radius, R1 (Moritz,
                    // "Geodetic Reference System 1980"): near enough for
                    // a slope over 500 m.
                    let (west, north) = (window.west + c as f64 * window.step, window.north - r as f64 * window.step);
                    let (lat, lon) = (north - 0.5 * window.step, west + 0.5 * window.step);
                    let metres = window.step.to_radians() * 6_371_008.8;
                    let east = (height(lat, west + window.step) - height(lat, west)) / (metres * lat.to_radians().cos().max(1e-6));
                    let northward = (height(north, lon) - height(north - window.step, lon)) / metres;
                    out.push((r * w + c, (sum / 16.0) as f32, [east as f32, northward as f32]));
                }
            }
            Ok(out)
        });
        for pixels in found {
            for (n, v, g) in pixels? {
                land[n] = v;
                slope[n] = g;
            }
        }
    }
    Ok((land, slope))
}

/// The sun at Terra's pass over a place in the middle of a month of
/// 2004, as east, north and up: Terra crosses the equator going south at
/// 10:30 in the morning, mean local time (Kaufman, Herring, Ranson and
/// Collatz, "Earth Observing System AM1 mission to Earth", IEEE TGRS
/// 36(4), 1998), and its sun-synchronous orbit keeps about that hour at
/// every latitude it images by day. The sun's
/// declination from Spencer's series (J. W. Spencer, "Fourier series
/// representation of the position of the sun", Search 2(5), 1971),
/// good to 0.0006 rad.
fn sun_at_pass(month: usize, lat: f64) -> [f64; 3] {
    const DAYS: [f64; 12] = [31.0, 29.0, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0];
    let day = DAYS[..month].iter().sum::<f64>() + DAYS[month] / 2.0;
    let g = 2.0 * std::f64::consts::PI * day / 366.0;
    let declination = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos() + 0.000907 * (2.0 * g).sin() - 0.002697 * (3.0 * g).cos() + 0.00148 * (3.0 * g).sin();
    let hour = (-1.5f64 * 15.0).to_radians();
    let (phi, d) = (lat.to_radians(), declination);
    [-d.cos() * hour.sin(), phi.cos() * d.sin() - phi.sin() * d.cos() * hour.cos(), phi.sin() * d.sin() + phi.cos() * d.cos() * hour.cos()]
}

/// How a month's images are taken back to level ground: Teillet, Guindon
/// and Goodenough's C-correction ("On the slope-aspect correction of
/// multispectral scanner data", Canadian Journal of Remote Sensing 8(2),
/// 1982). Over the window's land, each band's reflectance is fitted as
/// a + b cos i, i the sun's angle to the ground at Terra's pass; then
/// c = a / b, and a pixel's reflectance times (cos z + c) / (cos i + c),
/// z the sun's angle to the vertical, is what it would be on the level.
/// A band whose fit does not rise with cos i is left as it is.
struct Shading {
    /// Each band's c, red, green, blue; infinite where left.
    c: [f64; 3],
}

fn cos_incidence(slope: [f32; 2], sun: [f64; 3]) -> (f64, f64) {
    let n = [-slope[0] as f64, -slope[1] as f64, 1.0];
    let length = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
    ((n[0] * sun[0] + n[1] * sun[1] + n[2] * sun[2]) / length, sun[2])
}

impl Shading {
    fn fit(window: &Window, land: &[bool], slope: &[[f32; 2]], month: usize, table: &[f32; 256]) -> Shading {
        let bytes = &window.months[month];
        // Sums for least squares, per band: n, x, x², y, xy.
        let rows: Vec<[[f64; 5]; 3]> = laps::parallel::map_range(window.height, |r| {
            let lat = window.north - (r as f64 + 0.5) * window.step;
            let sun = sun_at_pass(month, lat);
            let mut acc = [[0.0; 5]; 3];
            for c in 0..window.width {
                let n = r * window.width + c;
                if !land[n] || sun[2] < 0.2 {
                    continue;
                }
                let (x, _) = cos_incidence(slope[n], sun);
                for k in 0..3 {
                    let y = table[bytes[n * 3 + k] as usize] as f64;
                    let a = &mut acc[k];
                    a[0] += 1.0;
                    a[1] += x;
                    a[2] += x * x;
                    a[3] += y;
                    a[4] += x * y;
                }
            }
            acc
        });
        let c = std::array::from_fn(|k| {
            let s: [f64; 5] = std::array::from_fn(|q| rows.iter().map(|row| row[k][q]).sum());
            let det = s[0] * s[2] - s[1] * s[1];
            if s[0] < 100.0 || det <= 0.0 {
                return f64::INFINITY;
            }
            let b = (s[0] * s[4] - s[1] * s[3]) / det;
            let a = (s[3] - b * s[1]) / s[0];
            if b > 0.0 && a > 0.0 { a / b } else { f64::INFINITY }
        });
        Shading { c }
    }

    /// The factor a band's reflectance is multiplied by on a slope.
    fn factor(&self, band: usize, slope: [f32; 2], sun: [f64; 3]) -> f64 {
        let c = self.c[band];
        if !c.is_finite() {
            return 1.0;
        }
        let (cos_i, cos_z) = cos_incidence(slope, sun);
        ((cos_z + c) / (cos_i.max(0.0) + c)).clamp(0.5, 2.0)
    }
}

/// Whether the source is where it says it is: how much brighter, in a
/// month's green byte, the pixels the terrain says are land are than
/// those it says are water, near the shore (within four pixels of one
/// that is both), with the source moved by up to three pixels each way.
/// Land and water differ most where both are in place, so the largest is
/// at no move when the source and the terrain agree. The move that
/// gives it: the source's pixel `c + dx` shows what the terrain has at
/// `c`.
fn alignment(window: &Window, share: &[f32], month: usize) -> ((i64, i64), serde_json::Value) {
    let (w, h) = (window.width as i64, window.height as i64);
    let bytes = &window.months[month];
    let mixed: Vec<bool> = share.iter().map(|&s| s > 0.01 && s < 0.99).collect();
    let near: Vec<bool> = laps::parallel::map_range((w * h) as usize, |n| {
        let (r, c) = (n as i64 / w, n as i64 % w);
        (-4..=4).any(|dy| (-4..=4).any(|dx| {
            let (y, x) = (r + dy, c + dx);
            y >= 0 && y < h && x >= 0 && x < w && mixed[(y * w + x) as usize]
        }))
    });
    const REACH: i64 = 3;
    let moves: Vec<(i64, i64)> = (-REACH..=REACH).flat_map(|dy| (-REACH..=REACH).map(move |dx| (dx, dy))).collect();
    let contrasts = laps::parallel::map(&moves, |_, &(dx, dy)| {
        let (mut land, mut nl, mut water, mut nw) = (0.0, 0.0, 0.0, 0.0);
        for r in REACH..h - REACH {
            for c in REACH..w - REACH {
                let n = (r * w + c) as usize;
                if !near[n] {
                    continue;
                }
                let g = bytes[(((r + dy) * w + c + dx) * 3 + 1) as usize] as f64;
                if share[n] >= 0.99 {
                    land += g;
                    nl += 1.0;
                } else if share[n] <= 0.01 {
                    water += g;
                    nw += 1.0;
                }
            }
        }
        if nl > 0.0 && nw > 0.0 { land / nl - water / nw } else { 0.0 }
    });
    let best = moves.iter().zip(&contrasts).max_by(|a, b| a.1.total_cmp(b.1)).map(|(m, _)| *m).unwrap();
    let table: Vec<_> = moves.iter().zip(&contrasts).map(|(&(dx, dy), c)| serde_json::json!([dx, dy, c])).collect();
    (best, serde_json::json!({"month": month + 1, "best": [best.0, best.1], "contrast": table}))
}

/// A pixel counts as land when the terrain has this much of it as land.
const LAND: f64 = 0.75;

/// Sums over boxes of the window's pixels, of a month's land pixels'
/// linear sRGB and of their count, `width + 1` by `height + 1`.
struct Sums {
    width: usize,
    sums: Vec<[f64; 4]>,
}

impl Sums {
    fn new(window: &Window, land: &[bool], m: usize, shading: Option<(&Shading, &[[f32; 2]])>, matrix: &[[f64; 3]; 3], table: &[f32; 256]) -> Sums {
        let (w, h) = (window.width, window.height);
        let month = &window.months[m];
        // Rows on every core, then summed down the columns.
        let rows: Vec<Vec<[f64; 4]>> = laps::parallel::map_range(h, |r| {
            let mut acc = [0.0; 4];
            let mut row = vec![[0.0; 4]; w + 1];
            let sun = sun_at_pass(m, window.north - (r as f64 + 0.5) * window.step);
            for c in 0..w {
                let n = r * w + c;
                if land[n] {
                    let bands = [0, 1, 2].map(|k| {
                        let level = shading.map_or(1.0, |(s, slope)| s.factor(k, slope[n], sun));
                        table[month[n * 3 + k] as usize] as f64 * level
                    });
                    for k in 0..3 {
                        acc[k] += (matrix[k][0] * bands[0] + matrix[k][1] * bands[1] + matrix[k][2] * bands[2]).max(0.0);
                    }
                    acc[3] += 1.0;
                }
                row[c + 1] = acc;
            }
            row
        });
        let mut sums = vec![[0.0; 4]; (w + 1) * (h + 1)];
        for r in 0..h {
            for c in 0..=w {
                for k in 0..4 {
                    sums[(r + 1) * (w + 1) + c][k] = sums[r * (w + 1) + c][k] + rows[r][c][k];
                }
            }
        }
        Sums { width: w + 1, sums }
    }

    /// Columns c0..c1 and rows r0..r1.
    fn rect(&self, c0: usize, c1: usize, r0: usize, r1: usize) -> [f64; 4] {
        let s = |c: usize, r: usize| self.sums[r * self.width + c];
        let (a, b, c, d) = (s(c1, r1), s(c0, r1), s(c1, r0), s(c0, r0));
        std::array::from_fn(|k| a[k] - b[k] - c[k] + d[k])
    }
}

/// The sum over the pixels whose centres lie in a box of the window,
/// wrapping round the world where the window does.
fn box_sum(window: &Window, sums: &Sums, west: f64, south: f64, east: f64, north: f64) -> [f64; 4] {
    let first = |x: f64| (x - 0.5).ceil();
    let rows = |lat: f64| first((window.north - lat) / window.step);
    let (r0, r1) = (rows(north).clamp(0.0, window.height as f64) as usize, rows(south).clamp(0.0, window.height as f64) as usize);
    if r1 <= r0 {
        return [0.0; 4];
    }
    let (c0, c1) = (first((west - window.west) / window.step), first((east - window.west) / window.step));
    let w = window.width as f64;
    if !window.global {
        let (c0, c1) = (c0.clamp(0.0, w) as usize, c1.clamp(0.0, w) as usize);
        return if c1 > c0 { sums.rect(c0, c1, r0, r1) } else { [0.0; 4] };
    }
    if c1 - c0 >= w {
        return sums.rect(0, window.width, r0, r1);
    }
    let (a, b) = (c0.rem_euclid(w) as usize, c1.rem_euclid(w) as usize);
    if a < b || c1 == c0 {
        if a < b { sums.rect(a, b, r0, r1) } else { [0.0; 4] }
    } else {
        let (x, y) = (sums.rect(a, window.width, r0, r1), sums.rect(0, b, r0, r1));
        std::array::from_fn(|k| x[k] + y[k])
    }
}

/// The value of a point: the mean of the land pixels within half the
/// spacing each way, or in a box twice as wide where there are none.
/// Where there is no land for a hundred and twenty-eight spacings, a
/// dull grey: nothing there is drawn as land.
fn point(window: &Window, sums: &Sums, lat: f64, lon: f64, spacing: f64) -> [f64; 3] {
    let mut half = spacing / 2.0;
    for _ in 0..8 {
        let s = box_sum(window, sums, lon - half, lat - half, lon + half, lat + half);
        if s[3] > 0.0 {
            return [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
        }
        half *= 2.0;
    }
    [0.1; 3]
}

/// Resample the existing coarse colour field, rather than revealing new
/// satellite pixels merely because a nearby sand outline needs detail.
/// The shader interpolates square-root reflectance, after byte encoding.
fn background(plane: &[[f64; 3]], id: TileId, lat: f64, lon: f64) -> [f64; 3] {
    let u = ((lon - id.west()) / id.size() * (SIDE - 1) as f64).clamp(0.0, (SIDE - 1) as f64);
    let v = ((lat - id.south()) / id.size() * (SIDE - 1) as f64).clamp(0.0, (SIDE - 1) as f64);
    let (i, j) = ((u as usize).min(SIDE - 2), (v as usize).min(SIDE - 2));
    let (x, y) = (u - i as f64, v - j as f64);
    let at = |i: usize, j: usize, c: usize| (colour::from_srgb_byte(colour::to_srgb_byte(plane[j * SIDE + i][c] as f32)) as f64).sqrt();
    [0, 1, 2].map(|c| {
        let root = (at(i, j, c) * (1.0 - x) + at(i + 1, j, c) * x) * (1.0 - y) + (at(i, j + 1, c) * (1.0 - x) + at(i + 1, j + 1, c) * x) * y;
        root * root
    })
}

#[allow(clippy::too_many_arguments)]
fn tiles(window: &Path, cmf: &Path, d65: &Path, root_level: u8, leaf_level: u8, page_levels: &[u8], mask_levels: Vec<u8>, terrain_dirs: &[PathBuf], report: &Path, dirs: &[PathBuf], beaches_path: Option<&Path>, habitat_path: Option<&Path>, woods_path: Option<&Path>, background_level: u8) -> Result<(), String> {
    let woods = woods_path.map(woods::read).transpose()?.unwrap_or_default();
    let beaches = beaches_path.map(beaches::read).transpose()?.unwrap_or_default();
    let habitat = habitat_path.map(habitat::Cover::read).transpose()?.unwrap_or_default();
    laps::lap("mapped cover");
    let window = Window::read(window)?;
    let read = |p: &Path| fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display())).and_then(|t| colour::read_csv(&t));
    let matrix = colour::band_matrix(&read(cmf)?, &read(d65)?);
    let table = bmng::table();
    laps::lap("read");

    // The source registered to the terrain: measured in July, the move
    // applied to where the window says it is, by whole pixels, and the
    // terrain's land found again under it; then measured again in
    // January, which should find nothing more to move.
    let mut window = window;
    let (share, slope) = land_of_pixels(&window, &mask_levels, terrain_dirs)?;
    let ((dx, dy), found) = alignment(&window, &share, 6);
    window.west -= dx as f64 * window.step;
    window.north += dy as f64 * window.step;
    // A window that did not move has the same land under it.
    let (share, slope) = if (dx, dy) == (0, 0) { (share, slope) } else { land_of_pixels(&window, &mask_levels, terrain_dirs)? };
    let (_, after) = alignment(&window, &share, 0);
    laps::lap("registration");
    let land: Vec<bool> = share.into_iter().map(|v| v as f64 >= LAND).collect();
    laps::lap("land");

    let roots: Vec<(TileId, &PathBuf)> = dirs
        .iter()
        .map(|dir| pages::block_of(dir).filter(|b| b.level == root_level).map(|b| (b, dir)).ok_or(format!("{}: not named for a root tile", dir.display())))
        .collect::<Result<_, _>>()?;
    // Every tile of the set that has land, coarse first: a tile exists
    // only where its parent does, and a tile with land has a parent with
    // land.
    let all_land = Sums::new(&window, &land, 0, None, &matrix, &table);
    let background_level = if background_level == 0 { leaf_level } else { background_level };
    let ids: Vec<TileId> = (root_level..=leaf_level)
        .flat_map(|level| roots.iter().flat_map(move |(root, _)| root.descendants(level)))
        .filter(|id| id.level <= background_level || beaches.reaches(*id) || habitats::reaches(&habitat, *id))
        .filter(|id| box_sum(&window, &all_land, id.west(), id.south(), id.west() + id.size(), id.south() + id.size())[3] > 0.0)
        .collect();
    drop(all_land);
    laps::lap("which tiles");

    let covers = laps::parallel::map(&ids, |_, id| beaches.tile_cover(*id));
    let habitats = laps::parallel::map(&ids, |_, id| habitats::tile_cover(&habitat, *id));
    let floors = laps::parallel::map(&ids, |_, id| woods.tile_cover(*id));
    laps::lap("cover samples");
    let mut bytes = vec![vec![0u8; MONTHS * MONTH_BYTES]; ids.len()];
    let mut shadings = Vec::new();
    for m in 0..MONTHS {
        let habitat_palette = habitats::reflectance(m);
        let shading = Shading::fit(&window, &land, &slope, m, &table);
        let sums = Sums::new(&window, &land, m, Some((&shading, &slope)), &matrix, &table);
        shadings.push(shading.c.map(|c| if c.is_finite() { serde_json::json!(c) } else { serde_json::Value::Null }));
        let coarse_ids: Vec<_> = ids.iter().copied().filter(|id| id.level <= background_level).collect();
        let coarse = laps::parallel::map(&coarse_ids, |_, id| {
            let spacing = id.size() / (SIDE - 1) as f64;
            (0..SIDE * SIDE).map(|n| point(&window, &sums, id.south() + (n / SIDE) as f64 * spacing, id.west() + (n % SIDE) as f64 * spacing, spacing)).collect::<Vec<_>>()
        });
        let coarse: HashMap<_, _> = coarse_ids.into_iter().zip(coarse).collect();
        let planes = laps::parallel::map(&ids, |n, id| {
            let spacing = id.size() / (SIDE - 1) as f64;
            let mut plane = Vec::with_capacity(MONTH_BYTES);
            for j in 0..SIDE {
                for i in 0..SIDE {
                    let (lat, lon) = (id.south() + j as f64 * spacing, id.west() + i as f64 * spacing);
                    let base = if id.level <= background_level {
                        coarse[id][j * SIDE + i]
                    } else {
                        let parent = id.ancestor(background_level);
                        background(&coarse[&parent], parent, lat, lon)
                    };
                    let floor = floors[n][j * SIDE + i];
                    let base = std::array::from_fn(|c| base[c] * (1.0 - floor) + woods::FLOOR[c] * floor);
                    let base = habitats[n].get(j * SIDE + i)
                        .map_or(base, |mix| habitats::blend(base, mix, &habitat_palette));
                    let sand = covers[n][j * SIDE + i];
                    // Dry quartz-rich coastal sand: a material reflectance,
                    // not an sRGB display colour. Water keeps its own draw.
                    let reflectance = [0.46, 0.39, 0.27];
                    plane.extend([0, 1, 2].map(|c| colour::to_srgb_byte((base[c] * (1.0 - sand) + reflectance[c] * sand) as f32)));
                }
            }
            plane
        });
        for (tile, plane) in bytes.iter_mut().zip(planes) {
            tile[m * MONTH_BYTES..(m + 1) * MONTH_BYTES].copy_from_slice(&plane);
        }
    }
    laps::lap("points");

    // Each tile compressed and written by itself: on every core.
    let tiles: Vec<(TileId, Vec<u8>)> = ids.iter().copied().zip(bytes).collect();
    let written = laps::parallel::map(&tiles, |_, (id, bytes)| -> Result<usize, String> {
        let (_, dir) = roots.iter().find(|(root, _)| id.ancestor(root_level) == *root).expect("under a root");
        let path = dir.join(id.file("land"));
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = LandTile { id: *id, bytes: bytes.clone() }.encode();
        fs::write(&path, &file).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(file.len())
    });
    let mut sizes = 0usize;
    for size in written {
        sizes += size?;
    }
    let paging = Paging { page_levels, leaf_level, extension: "land" };
    for (root, dir) in &roots {
        pages::write(dir, *root, leaf_level, &paging, &HashMap::new())?;
    }
    laps::lap("write");
    let summary = serde_json::json!({
        "tiles": ids.len(),
        "beaches": beaches.count(),
        "habitat_tiles": habitats.iter().filter(|tile| tile.iter().any(|mix| mix.iter().any(|&weight| weight > 0.))).count(),
        "bytes": sizes,
        "matrix": matrix,
        "shading_c": shadings,
        "registration": {"moved": [dx, dy], "found": found, "after": after},
        "window": {"width": window.width, "height": window.height, "step": window.step},
    });
    fs::write(report, serde_json::to_string_pretty(&summary).unwrap() + "\n").map_err(|e| format!("{}: {e}", report.display()))
}

fn main() {
    let args = Args::parse();
    let result = match args.command {
        Command::Crop { extent, window, out, images } => crop(&extent, &window, &out, &images),
        Command::Tiles { window, cmf, d65, root_level, leaf_level, background_level, page_levels, mask_levels, terrain, beaches, habitat, woods, report, dirs } => {
            tiles(&window, &cmf, &d65, root_level, leaf_level, &page_levels, mask_levels, &terrain, &report, &dirs, beaches.as_deref(), habitat.as_deref(), woods.as_deref(), background_level)
        }
        Command::Index { layout, out, dirs } => fs::read_to_string(&layout)
            .map_err(|e| format!("{}: {e}", layout.display()))
            .and_then(|text| indexing::index::build(&text, &dirs))
            .and_then(|json| fs::write(&out, json).map_err(|e| format!("{}: {e}", out.display()))),
    };
    if let Err(e) = result {
        eprintln!("land: {e}");
        std::process::exit(1);
    }
}
