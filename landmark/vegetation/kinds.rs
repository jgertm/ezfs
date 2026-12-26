//! Which kind of tree stands where, and how tall it is: the map of the woods
//! (LANDFIRE), and the tables of `assets/vegetation/woods.json` and
//! `planted.json`.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use landmark_format::trees::{Kind, Leaves};
use serde::Deserialize;
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;

/// Shares of kinds, of any sum.
type Mix = BTreeMap<Kind, f64>;

/// The kind that a number from 0 to 1 falls on.
fn drawn(mix: &Mix, at: f64) -> Kind {
    let mut left = at * mix.values().sum::<f64>();
    for (&kind, &share) in mix {
        left -= share;
        if left < 0. {
            return kind;
        }
    }
    *mix.keys().next_back().expect("a mix has kinds")
}

pub fn hash(words: &[u32]) -> u32 {
    noise::xxh32(noise::VEGETATION.key().0 ^ 0x6b69_6e64, words)
}

pub fn unit(seed: u32) -> f64 {
    f64::from(seed) / 4294967296.
}

/// A number from 0 to 1 that the trees of a group share for the most part:
/// trees of a kind stand together, as they are planted and as they seed. The
/// groups are `size` m wide. ESTIMATE: three trees in four are their group's.
fn grouped(lat: f64, lon: f64, size: f64, seed: u32) -> f64 {
    if seed & 255 < 192 {
        let cell = |metres: f64| (metres / size).floor() as i32 as u32;
        unit(hash(&[cell(lat * 111_320.), cell(lon * 111_320. * lat.to_radians().cos()), size as u32]))
    } else {
        unit(hash(&[seed]))
    }
}

/// The kind of a species, a genus or a common name.
pub fn of_species(name: &str) -> Option<Kind> {
    let has = |names: &[&str]| names.iter().any(|n| name.contains(n));
    Some(match () {
        _ if name.is_empty() => return None,
        _ if has(&["Sequoia", "Metasequoia", "Redwood"]) => Kind::Redwood,
        _ if has(&["Pseudotsuga", "Abies", "Picea", "Tsuga"]) => Kind::Fir,
        _ if has(&["Cedrus", "Calocedrus", "Thuja", "Cryptomeria", "Cedar"]) => Kind::Cedar,
        _ if has(&["Pinus", "Araucaria"]) => Kind::Pine,
        _ if has(&["Cupressus", "Hesperocyparis", "Juniperus", "Cypress"]) => Kind::Cypress,
        _ if has(&["Palm", "Phoenix", "Washingtonia", "Trachycarpus", "Syagrus", "Brahea", "Arecaceae"]) => Kind::Palm,
        _ if has(&["Eucalyptus", "Corymbia"]) => Kind::Eucalyptus,
        _ if has(&["lobata", "douglasii", "kelloggii", "garryana", "rubra", "robur", "palustris", "coccinea"]) && name.contains("Quercus") => Kind::Oak,
        _ if has(&["Quercus", "Umbellularia", "Arbutus", "Olea"]) => Kind::LiveOak,
        _ => Kind::Broadleaf,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Climate {
    #[serde(rename = "name")]
    _name: String,
    /// South, west, north and east, degrees; or the latitudes, of either
    /// hemisphere.
    #[serde(default)]
    r#box: Option<[f64; 4]>,
    #[serde(default)]
    latitudes: Option<[f64; 2]>,
    garden: Mix,
    street: Mix,
}

/// What people plant, by climate: the first climate that a place is in.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planted {
    climates: Vec<Climate>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    serde_json::from_reader(BufReader::new(File::open(path).map_err(|e| describe(&e))?)).map_err(|e| describe(&e))
}

impl Planted {
    pub fn read(path: &Path) -> Result<Planted, String> {
        read(path)
    }

    /// The kind and the height of a tree of a garden or a street.
    pub fn tree(&self, lat: f64, lon: f64, street: bool, seed: u32) -> (Kind, f64) {
        let held = |c: &&Climate| {
            c.r#box.is_some_and(|[s, w, n, e]| (s..n).contains(&lat) && (w..e).contains(&lon)) || c.latitudes.is_some_and(|[from, to]| (from..=to).contains(&lat.abs()))
        };
        let climate = self.climates.iter().find(held).unwrap_or(&self.climates[0]);
        // Trees of a kind stand in rows and rings of three to six.
        let kind = drawn(if street { &climate.street } else { &climate.garden }, grouped(lat, lon, if street { 60. } else { 45. }, seed));
        (kind, planted_height(kind, seed))
    }
}

/// How tall a planted tree is, m: from a young one to one a fifth taller than
/// the kind's own height. One conifer in eight is as old as the town, and up
/// to three fifths taller. ESTIMATES.
pub fn planted_height(kind: Kind, seed: u32) -> f64 {
    let old = matches!(kind.form().leaves, Leaves::Layers(_)) && hash(&[seed, 5]) & 7 == 0;
    kind.form().height * if old { 1.2 + 0.4 * unit(hash(&[seed, 1])) } else { 0.62 + 0.58 * unit(hash(&[seed, 1])) }
}

#[derive(Deserialize)]
struct Tall {
    above: f64,
    kinds: Mix,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    classes: BTreeMap<i16, Mix>,
    other: Mix,
    /// The kinds of a stand too tall for its class, m, in redwood country.
    tall: Tall,
    orchards: Vec<i16>,
    /// The share of the lattice's cells with a tree, in towns.
    gardens: BTreeMap<i16, f64>,
}

/// The map of the woods.
pub struct Woods {
    table: Table,
    west: f64,
    north: f64,
    step: f64,
    width: usize,
    height: usize,
    /// The class, the cover and the height of each cell, by rows from the
    /// north.
    cells: [Vec<i16>; 3],
    /// How far each block of `BLOCK` cells is redwood country, from 0 to 1.
    redwoods: Vec<f64>,
}

/// LANDFIRE's class of the coast redwood forest.
pub const REDWOODS: i16 = 7015;

/// Cells to the side of a block, 0.05 degree.
const BLOCK: usize = 180;

/// What grows at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Growth {
    /// A wood of a class: the share of the ground under its crowns, and how
    /// tall it is, m.
    Wood { class: i16, cover: f64, height: f64 },
    /// A town: the share of the lattice's cells with a tree.
    Gardens(f64),
    Orchard,
    Open,
}

fn raster(path: &Path) -> Result<(Vec<i16>, [f64; 3], [usize; 2]), String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let err = |e: tiff::TiffError| describe(&e);
    let mut tiff = Decoder::new(BufReader::new(File::open(path).map_err(|e| describe(&e))?)).map_err(err)?.with_limits(Limits::unlimited());
    let (width, height) = tiff.dimensions().map_err(err)?;
    let scale = tiff.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(err)?;
    let tie = tiff.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(err)?;
    if (scale[0] - scale[1]).abs() > 1e-9 || tie[0] != 0. || tie[1] != 0. {
        return Err(describe(&"unexpected georeferencing"));
    }
    // By whole tiles: the crate fails on this file's LZW when it reads a tile
    // row by row, as it does for a whole image and for a padded tile.
    let (across, down) = tiff.chunk_dimensions();
    if width % across != 0 || height % down != 0 {
        return Err(describe(&"not a whole number of tiles"));
    }
    let [width, height, across, down] = [width, height, across, down].map(|n| n as usize);
    let mut cells = vec![0; width * height];
    for n in 0..width / across * (height / down) {
        let DecodingResult::I16(tile) = tiff.read_chunk(n as u32).map_err(err)? else { return Err(describe(&"not of 16-bit integers")) };
        let first = n / (width / across) * down * width + n % (width / across) * across;
        for (row, values) in tile.chunks_exact(across).enumerate() {
            cells[first + row * width..][..across].copy_from_slice(values);
        }
    }
    Ok((cells, [tie[3], tie[4], scale[0]], [width, height]))
}

impl Woods {
    /// Reads LANDFIRE's rasters of the type, the cover and the height.
    pub fn read(table: &Path, rasters: &[std::path::PathBuf]) -> Result<Woods, String> {
        let table = read(table)?;
        let mut read = laps::parallel::map(rasters, |_, path| raster(path)).into_iter().collect::<Result<Vec<_>, _>>()?;
        if read.len() != 3 || read.iter().any(|r| r.1 != read[0].1 || r.2 != read[0].2) {
            return Err("the maps of the woods are of three kinds and one ground".into());
        }
        let ([west, north, step], [width, height]) = (read[0].1, read[0].2);
        let mut woods = Woods { table, west, north, step, width, height, cells: [0, 1, 2].map(|n| std::mem::take(&mut read[n].0)), redwoods: Vec::new() };
        woods.redwoods = woods.country();
        Ok(woods)
    }

    /// `redwoods`: whole where a sixtieth of a block and its neighbours is of
    /// the redwoods' class. ESTIMATE.
    fn country(&self) -> Vec<f64> {
        let (across, down) = (self.width.div_ceil(BLOCK), self.height.div_ceil(BLOCK));
        let blocks: Vec<usize> = (0..across * down).collect();
        let counts = laps::parallel::map(&blocks, |_, &n| {
            let (x, y) = (n % across * BLOCK, n / across * BLOCK);
            (y..(y + BLOCK).min(self.height)).map(|row| self.cells[0][row * self.width..][x..(x + BLOCK).min(self.width)].iter().filter(|&&c| c == REDWOODS).count()).sum::<usize>()
        });
        blocks
            .iter()
            .map(|n| {
                let (x, y) = (n % across, n / across);
                let near = (y.saturating_sub(1)..=(y + 1).min(down - 1)).flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(across - 1)).map(move |x| y * across + x));
                let (sum, all) = near.fold((0, 0), |(sum, all), n| (sum + counts[n], all + BLOCK * BLOCK));
                (60. * sum as f64 / all as f64).min(1.)
            })
            .collect()
    }

    fn block(&self, cell: usize) -> usize {
        cell / self.width / BLOCK * self.width.div_ceil(BLOCK) + cell % self.width / BLOCK
    }

    /// Whether a place is in redwood country (`country`).
    pub fn redwoods(&self, lat: f64, lon: f64) -> bool {
        self.cell(lat, lon).is_some_and(|n| self.redwoods[self.block(n)] >= 1.)
    }

    /// The number of the cell of a place.
    fn cell(&self, lat: f64, lon: f64) -> Option<usize> {
        let (row, column) = ((self.north - lat) / self.step, (lon - self.west) / self.step);
        (row >= 0. && column >= 0. && row < self.height as f64 && column < self.width as f64).then(|| row as usize * self.width + column as usize)
    }

    /// South, west, north and east, degrees.
    pub fn bounds(&self) -> [f64; 4] {
        [self.north - self.step * self.height as f64, self.west, self.north, self.west + self.step * self.width as f64]
    }

    /// The codes of a cell of the height and the cover are of trees from 100 m
    /// or per cent to 199.
    pub fn at(&self, lat: f64, lon: f64) -> Growth {
        let Some(mut n) = self.cell(lat, lon) else { return Growth::Open };
        // A road through the wild has what grows beside it. A town's road has
        // the town about it, 90 m and 180 m away.
        if self.table.gardens.contains_key(&self.cells[0][n]) {
            let (row, column) = (n / self.width, n % self.width);
            let about = [(-6, 0), (6, 0), (0, -6), (0, 6), (-3, 0), (3, 0), (0, -3), (0, 3)]
                .map(|(y, x)| row.checked_add_signed(y).zip(column.checked_add_signed(x)).filter(|(y, x)| *y < self.height && *x < self.width).map(|(y, x)| y * self.width + x));
            let wild = |n: &usize| !self.table.gardens.contains_key(&self.cells[0][*n]) && !(7900..=7999).contains(&self.cells[0][*n]);
            let beside: Vec<usize> = about.into_iter().flatten().filter(wild).collect();
            if beside.len() >= 5 {
                n = beside[beside.len() - 1 - n % 2];
            }
        }
        let [class, cover, height] = [0, 1, 2].map(|k| self.cells[k][n]);
        if self.table.orchards.contains(&class) {
            Growth::Orchard
        } else if let Some(&share) = self.table.gardens.get(&class) {
            Growth::Gardens(share)
        } else if (101..200).contains(&height) && (100..200).contains(&cover) {
            Growth::Wood { class, cover: f64::from(cover - 100) / 100., height: f64::from(height - 100) }
        } else {
            Growth::Open
        }
    }

    /// The kind and the height of a tree of a wood.
    pub fn tree(&self, lat: f64, lon: f64, class: i16, height: f64, seed: u32) -> (Kind, f64) {
        let country = self.cell(lat, lon).map_or(0., |n| self.redwoods[self.block(n)]);
        let tall = &self.table.tall;
        let mut mix = if height > tall.above && class != REDWOODS && country >= 1. { &tall.kinds } else { self.table.classes.get(&class).unwrap_or(&self.table.other) }.clone();
        // No redwoods seed far from the redwoods, and no wood is as tall there.
        if class != REDWOODS && let Some(share) = mix.get_mut(&Kind::Redwood) {
            *share *= country;
        }
        let height = height.min(28. + 57. * country);
        let kind = drawn(&mix, grouped(lat, lon, 55., seed));
        (kind, wood_height(kind, height, class == REDWOODS, seed))
    }
}

/// How tall a tree is in a wood of some height, m. Most are near it. One
/// conifer in twelve stands well above the others, an old one that the wood
/// grew up round, and a broad tree does not outgrow its kind. ESTIMATES.
fn wood_height(kind: Kind, height: f64, low: bool, seed: u32) -> f64 {
    let (own, old) = (unit(hash(&[seed, 2])), unit(hash(&[seed, 3])));
    let most = kind.form().height * 1.45;
    if matches!(kind.form().leaves, Leaves::Layers(_)) {
        let above = if old < 1. / 12. { 1.25 + 0.75 * unit(hash(&[seed, 4])) } else { 1. };
        height * (0.62 + 0.5 * own) * above
    } else {
        // Tanoak and laurel stay below the redwoods.
        let under = if low { 0.55 } else { 1. };
        (height * (0.6 + 0.5 * own) * under).min(most * (0.8 + 0.2 * own))
    }
    .clamp(3., 85.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mix_is_drawn_by_its_shares() {
        let mix = Mix::from([(Kind::Redwood, 3.), (Kind::Oak, 1.)]);
        let redwoods = (0..4000).filter(|n| drawn(&mix, unit(hash(&[*n]))) == Kind::Redwood).count();
        assert!((2900..3100).contains(&redwoods), "{redwoods}");
    }

    #[test]
    fn a_name_gives_a_kind() {
        for (name, kind) in [("Sequoia sempervirens", Kind::Redwood), ("Cedrus deodara", Kind::Cedar), ("Quercus agrifolia", Kind::LiveOak), ("Quercus lobata", Kind::Oak), ("Platanus x hispanica", Kind::Broadleaf), ("Hesperocyparis macrocarpa", Kind::Cypress)] {
            assert_eq!(of_species(name), Some(kind), "{name}");
        }
        assert_eq!(of_species(""), None);
    }

    /// Trees of a kind stand in groups: next to a tree is one of its kind more
    /// often than the shares alone give.
    #[test]
    fn kinds_stand_in_groups() {
        let mix = Mix::from([(Kind::Redwood, 1.), (Kind::Broadleaf, 4.)]);
        let at = |x: f64, y: f64, n: u32| drawn(&mix, grouped(37.4 + y / 111_320., -122.1 + x / 88_430., 24., hash(&[n])));
        let pairs: Vec<(Kind, Kind)> = (0..4000u32).map(|n| (f64::from(n % 60) * 48. + 5., f64::from(n / 60) * 48. + 5.)).enumerate().map(|(n, (x, y))| (at(x, y, 2 * n as u32), at(x + 10., y, 2 * n as u32 + 1))).collect();
        let of = |both: bool| pairs.iter().filter(|(a, b)| *a == Kind::Redwood && (!both || *b == Kind::Redwood)).count() as f64;
        let share = of(true) / of(false);
        println!("beside a redwood is a redwood in {share:.2} of cases");
        assert!(share > 0.4, "{share}");
    }
}
