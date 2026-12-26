//! The trees of a region, in tiles (`landmark::trees`).
//!
//! 1. The trees that the map has.
//! 2. The trees of the streets (`street.rs`).
//! 3. Measured trees. On their ground they replace all others.
//! 4. The lattice of each tile: a wood where LANDFIRE or the map has one, and
//!    the gardens and parks of the towns (`kinds.rs`).
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use clap::Args;
use glam::{DVec2, DVec3};
use landmark_format::index::{self, Entry, FLAT_ENOUGH, Level};
use landmark_format::trees::{self, Kind, Lattice, Leaves, Place, TILES, Tree};
use landmark_ground::Ground;
use landmark_levels::{Extent, entry};
use osmpbf::Element;
use surveyed_trees::{Mask, Trees};

use crate::clear::Clear;
use crate::kinds::{Growth, REDWOODS, Planted, Woods, hash, of_species, planted_height, unit};
use crate::{corridor, street, unmapped};

/// Plants the trees of a region.
#[derive(Args)]
pub struct Region {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    out: PathBuf,
    /// The served path of that directory.
    #[arg(long)]
    path: String,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, value_delimiter = ',')]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    street_density: PathBuf,
    /// Where no tree stands: `clear.rs`.
    #[arg(long)]
    clear: PathBuf,
    /// LANDFIRE's type, cover and height.
    #[arg(long, value_delimiter = ',')]
    landfire: Vec<PathBuf>,
    /// The kinds of the woods and of the gardens: `kinds.rs`.
    #[arg(long)]
    woods: PathBuf,
    #[arg(long)]
    planted: PathBuf,
    /// Measured trees (`surveyed_trees::Trees`). On their ground they
    /// replace all other trees.
    #[arg(long, value_delimiter = ',')]
    surveyed: Vec<PathBuf>,
    #[command(flatten)]
    corridor: corridor::Args,
    #[command(flatten)]
    unmapped: unmapped::Files,
}

/// Where a tree with a place of its own comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// The map, which names the kind of some.
    Mapped(Option<Kind>),
    Street,
    /// A crown with a height and a radius, m.
    Measured { kind: Kind, height: f64, radius: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Root {
    pub lat: f64,
    pub lon: f64,
    pub source: Source,
}

/// The kind of a tree with leaves like needles that is not named, by where it
/// stands. ESTIMATE.
fn conifer(lat: f64, lon: f64) -> Kind {
    match unit(hash(&[(lat * 1e7) as i32 as u32, (lon * 1e7) as i32 as u32])) {
        n if n < 0.45 => Kind::Pine,
        n if n < 0.75 => Kind::Cedar,
        n if n < 0.90 => Kind::Fir,
        _ => Kind::Cypress,
    }
}

fn surveyed_kind(kind: surveyed_trees::Kind, lat: f64, lon: f64) -> Kind {
    match kind {
        surveyed_trees::Kind::Palm => Kind::Palm,
        surveyed_trees::Kind::Redwood => Kind::Redwood,
        surveyed_trees::Kind::Eucalyptus => Kind::Eucalyptus,
        surveyed_trees::Kind::Conifer => conifer(lat, lon),
        surveyed_trees::Kind::LiveOak => Kind::LiveOak,
        surveyed_trees::Kind::Broadleaf => Kind::Broadleaf,
        surveyed_trees::Kind::Cactus => Kind::Cactus,
        surveyed_trees::Kind::Agave => Kind::Agave,
    }
}

/// The radius that `Placement::scale` takes for a crown with the area of a
/// circle of `radius` m: a crown is narrower one way (`Trees::planted`).
pub fn drawn_radius(kind: Kind, radius: f64) -> f64 {
    radius / if matches!(kind.form().leaves, Leaves::Layers(_)) { 0.95f64 } else { 0.88 }.sqrt()
}

fn tree<'a>(lat: f64, lon: f64, tags: impl Iterator<Item = (&'a str, &'a str)>, out: &mut Vec<Root>) {
    let (mut trunk, mut species, mut genus, mut leaf) = (false, "", "", "");
    for (k, v) in tags {
        match k {
            "natural" => trunk = v == "tree",
            "species" => species = v,
            "genus" => genus = v,
            "leaf_type" => leaf = v,
            _ => (),
        }
    }
    if trunk {
        let kind = of_species(species).or_else(|| of_species(genus)).or(match leaf {
            "needleleaved" => Some(conifer(lat, lon)),
            "broadleaved" => Some(Kind::Broadleaf),
            _ => None,
        });
        out.push(Root { lat, lon, source: Source::Mapped(kind) });
    }
}

pub fn run(args: Region) -> Result<(), String> {
    laps::lap("trees: begin");
    let map = mapfile::Map::open(&args.map)?;
    let (outlines, woods) = std::thread::scope(|scope| {
        let woods = scope.spawn(|| Woods::read(&args.woods, &args.landfire));
        let outlines = map_areas::outlines(&map, |tags| {
            let (exclusion, building) = (street::exclusion(tags.clone()), street::building(tags.clone()));
            let mut wood = false;
            let mut class = 0;
            for (k, v) in tags {
                match (k, v) {
                    ("natural", "wood") | ("landuse", "forest") => wood = true,
                    ("leaf_type", "needleleaved") => class = NEEDLES,
                    _ => (),
                }
            }
            // Apart, for a way of a relation has no area of its own in a group.
            [wood.then_some(class), exclusion, building]
        });
        (outlines, woods.join().expect("the maps of the woods"))
    });
    let (outlines, woods) = (outlines?, woods?);
    let planted = Planted::read(&args.planted)?;
    laps::lap("trees: outlines and the maps of the woods");
    // One pass over the map's nodes, which are most of it: for the mapped
    // trees, for the nodes of the outlines, and for those that the streets
    // and buildings are made of.
    let projection = street::Projection::new();
    let (mut roots, corners, nodes) = map.fold(
        mapfile::NODES,
        || (Vec::new(), Vec::new(), Vec::new()),
        |e, (roots, corners, nodes)| {
            let (id, lat, lon) = match e {
                Element::DenseNode(n) => {
                    tree(n.lat(), n.lon(), n.tags(), roots);
                    (n.id(), n.lat(), n.lon())
                }
                Element::Node(n) => {
                    tree(n.lat(), n.lon(), n.tags(), roots);
                    (n.id(), n.lat(), n.lon())
                }
                _ => return,
            };
            corners.extend(outlines.node(id, lat, lon));
            nodes.extend(projection.node(lat, lon).map(|at| (id, at)));
        },
        |mut all, mut block| {
            all.0.append(&mut block.0);
            all.1.append(&mut block.1);
            all.2.append(&mut block.2);
            all
        },
    )?;
    laps::lap("trees: the map's nodes");
    let [forests, mut areas, buildings] = outlines.areas(corners);
    areas.extend(forests);
    areas.extend(buildings);
    laps::lap("trees: areas");
    let order = |a: &Root, b: &Root| a.lat.total_cmp(&b.lat).then(a.lon.total_cmp(&b.lon));
    laps::parallel::sort_by(&mut roots, order);
    roots.dedup_by(|a, b| a.lat == b.lat && a.lon == b.lon);
    let obstacles = street::infer(&map, &args.street_density, &areas, nodes, &unmapped::rings(&args.unmapped)?, &mut roots)?;
    laps::lap("trees: street trees done");

    let surveys = args.surveyed.iter().map(|path| serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", path.display()))).collect::<Result<Vec<Trees>, _>>()?;
    let measured = corridor::trees(&args.corridor, &roots, &obstacles)?;
    let masks: Vec<&Mask> = surveys.iter().map(|s| &s.mask).chain([&measured.mask]).collect();
    let attribution: BTreeSet<String> = ["© OpenStreetMap contributors (ODbL)".into(), "LANDFIRE 2025, U.S. Geological Survey and USDA Forest Service".into()]
        .into_iter()
        .chain(surveys.iter().flat_map(|s| &s.attribution).chain(&measured.attribution).filter(|a| !a.contains("OpenStreetMap")).cloned())
        .collect();
    let mut replaced = laps::parallel::map(&roots, |_, r| masks.iter().any(|m| m.contains(r.lat, r.lon))).into_iter();
    roots.retain(|_| !replaced.next().unwrap());
    for (n, survey) in surveys.iter().enumerate() {
        for t in &survey.trees {
            if surveys[..n].iter().any(|s| s.mask.contains(t.lat, t.lon)) {
                return Err(format!("{} and an earlier survey both have the ground at {}, {}", survey.name, t.lat, t.lon));
            }
            let kind = surveyed_kind(t.kind, t.lat, t.lon);
            roots.push(Root { lat: t.lat, lon: t.lon, source: Source::Measured { kind, height: t.height, radius: drawn_radius(kind, t.radius) } });
        }
    }
    roots.extend(&measured.roots);
    laps::parallel::sort_by(&mut roots, order);
    laps::lap("trees: measured trees");

    // Each row of tiles has a bounded cache of decoded terrain. The rows run
    // at the same time, and come out in their order.
    let clear = Clear::read(&args.clear)?;
    let [south, _, north, _] = woods.bounds();
    let rows: Vec<i32> = ((south * ROWS).floor() as i32..=(north * ROWS).floor() as i32).collect();
    let world = World { args: &args, clear: &clear, woods: &woods, planted: &planted, obstacles: &obstacles, masks: &masks, attribution: attribution.into_iter().collect() };
    let built = laps::parallel::map(&rows, |_, &row| {
        let from = roots.partition_point(|r| r.lat * ROWS < f64::from(row));
        let to = roots.partition_point(|r| r.lat * ROWS < f64::from(row + 1));
        world.row(row, &roots[from..to])
    });
    laps::lap("trees: tiles");
    let (mut entries, mut counts) = (Vec::new(), BTreeMap::new());
    for result in built {
        let (batch, held) = result?;
        entries.extend(batch);
        held.into_iter().for_each(|(kind, n)| *counts.entry(kind).or_insert(0) += n);
    }
    eprintln!("Trees: {} in {} tiles: {counts:?}", counts.values().sum::<usize>(), entries.len());
    if entries.is_empty() {
        return Err("no trees found".into());
    }
    fs::write(args.entry, serde_json::to_vec(&entries).unwrap()).map_err(|e| e.to_string())
}

/// The class of the map's woods of trees with needles.
const NEEDLES: u8 = 1;

/// Rows of work to a degree of latitude, a whole number of tiles high.
const ROWS: f64 = 32.;

/// The trees of a tile stand as a closed wood where more of the lattice's
/// cells than this have one of a wood. ESTIMATE.
const CLOSED: f64 = 0.35;

/// How many times each level halves the number of trees.
const HALVED: [u8; 2] = [0, 2];

struct World<'a> {
    args: &'a Region,
    clear: &'a Clear,
    woods: &'a Woods,
    planted: &'a Planted,
    obstacles: &'a street::Obstacles,
    masks: &'a [&'a Mask],
    attribution: Vec<String>,
}

/// The way in to the end of a runway: no tree is higher than a slope of 1 in
/// 20 from it (14 CFR 77.19(d), a visual runway's approach surface), for as
/// far as a tree can reach it, and none stands beside the runway.
struct Approach {
    end: DVec2,
    out: DVec2,
    elevation: f64,
    length: f64,
}

impl Approach {
    const LONG: f64 = 1700.;
    const SLOPE: f64 = 1. / 20.;
    /// Half the width of the surface at the runway's end, and how it spreads.
    const HALF: f64 = 60.;
    const SPREAD: f64 = 0.10;

    /// The highest that anything may reach at a place, above the ellipsoid, m.
    fn cap(&self, p: DVec2) -> f64 {
        let way = p - self.end;
        let (along, aside) = (way.dot(self.out), way.perp_dot(self.out).abs());
        if !(-self.length..Self::LONG).contains(&along) || aside > Self::HALF + Self::SPREAD * along.max(0.) {
            f64::INFINITY
        } else {
            self.elevation + Self::SLOPE * (along - Self::HALF).max(0.)
        }
    }
}

impl World<'_> {
    fn row(&self, row: i32, roots: &[Root]) -> Result<(Vec<Entry>, BTreeMap<Kind, usize>), String> {
        let ground = Ground::new(&self.args.terrain, 13)?;
        let mut own: BTreeMap<[i32; 2], Vec<&Root>> = BTreeMap::new();
        for root in roots {
            own.entry(trees::tile(root.lat, root.lon)).or_default().push(root);
        }
        let high = (TILES / ROWS) as i32;
        let [_, west, _, east] = self.woods.bounds();
        let (mut entries, mut counts) = (Vec::new(), BTreeMap::new());
        for y in row * high..(row + 1) * high {
            fs::create_dir_all(self.args.out.join(y.to_string())).map_err(|e| e.to_string())?;
            for x in (west * TILES).floor() as i32..=(east * TILES).floor() as i32 {
                let tile = [y, x];
                let trees = self.tile(&ground, tile, own.get(&tile).map_or(&[], |own| own));
                if !trees.trees.is_empty() {
                    trees.trees.iter().for_each(|t| *counts.entry(t.kind).or_insert(0) += 1);
                    entries.push(self.write(&trees)?);
                }
            }
        }
        Ok((entries, counts))
    }

    fn tile(&self, ground: &Ground, tile: [i32; 2], own: &[&Root]) -> trees::Trees {
        let mut out = trees::Trees { tile, halved: 0, closed: false, trees: Vec::new() };
        let middle = tile.map(|n| (f64::from(n) + 0.5) / TILES);
        if !ground.covers(middle[0], middle[1]) {
            return out;
        }
        let at = self.obstacles.xy(middle[0], middle[1]);
        let approaches: Vec<Approach> = self
            .obstacles
            .runways
            .iter()
            .flat_map(|&(a, b)| [(a, b), (b, a)])
            .filter(|(end, _)| end.distance(at) < Approach::LONG + 5000.)
            .filter_map(|(end, other)| {
                let (lat, lon) = self.obstacles.degrees(end);
                Some(Approach { end, out: (end - other).normalize_or_zero(), elevation: ground.height(lat, lon)?, length: end.distance(other) / 2. })
            })
            .collect();
        // Adds a tree, unless water, a deck or an approach is in its way.
        let mut plant = |lat: f64, lon: f64, p: DVec2, place: Place, kind: Kind, height: f64, radius: f64| {
            let Some((z, _)) = ground.height_and_water(lat, lon).filter(|(_, water)| *water <= 0.5) else { return false };
            let room = approaches.iter().map(|a| a.cap(p)).fold(f64::INFINITY, f64::min) - z;
            let measured = matches!(place, Place::Own { .. }) && room.is_finite() && own.iter().any(|r| r.lat == lat && r.lon == lon && matches!(r.source, Source::Measured { .. }));
            // A tree cut to less than half is not left standing.
            let height = if measured { height } else { height.min(room) };
            if (!measured && room < 0.5 * height.max(4.)) || height < 1. || self.clear.blocks(lat, lon, z, height, radius) {
                return false;
            }
            out.trees.push(Tree { place, kind, height, ground: z });
            true
        };
        for root in own {
            let Root { lat, lon, source } = **root;
            let seed = hash(&[(lat * 1e7).round() as i32 as u32, (lon * 1e7).round() as i32 as u32]);
            let (kind, height, radius) = match source {
                Source::Measured { kind, height, radius } => (kind, height, radius),
                Source::Mapped(kind) => {
                    let (kind, height) = match (kind, self.woods.at(lat, lon)) {
                        (Some(kind), _) => (kind, planted_height(kind, seed)),
                        (None, Growth::Wood { class, height, .. }) => self.woods.tree(lat, lon, class, height, seed),
                        (None, _) => self.planted.tree(lat, lon, false, seed),
                    };
                    (kind, height, kind.radius(height, seed))
                }
                Source::Street => {
                    let (kind, height) = self.planted.tree(lat, lon, true, seed);
                    (kind, height, kind.radius(height, seed))
                }
            };
            plant(lat, lon, self.obstacles.xy(lat, lon), Place::Own { lat, lon, radius }, kind, height, radius);
        }
        let lattice = Lattice::of(tile);
        let mut stand = 0;
        for cell in 0..lattice.cells() {
            let (lat, lon, seed) = lattice.site(cell);
            // The maps' cells are 30 m wide: their edges are blurred by as much.
            let off = |n: u32| (unit(hash(&[seed, n])) - 0.5) * 30. / 111_320.;
            let growth = self.woods.at(lat + off(10), lon + off(11));
            let p = self.obstacles.xy(lat, lon);
            let wood = match growth {
                Growth::Wood { class, cover, height } => Some((class, cover, height)),
                // The map's woods where LANDFIRE has none: a park in a town,
                // and a coarse outline round grass and scrub with some oaks.
                // ESTIMATES.
                Growth::Gardens(_) => self.obstacles.wood(p).map(|class| (if class == NEEDLES { 7030 } else { 7932 }, 0.6, 16.)),
                // In redwood country it is a wood that burnt, as Big Basin did
                // in 2020: LANDFIRE has scrub there, and the redwoods stand.
                Growth::Open if self.woods.redwoods(lat, lon) => self.obstacles.wood(p).map(|_| (REDWOODS, 0.5, 22.)),
                Growth::Open => self.obstacles.wood(p).map(|class| (if class == NEEDLES { 7030 } else { 7113 }, 0.2, 9.)),
                Growth::Orchard => None,
            };
            // How full of trees a wood is for the share of the ground that it
            // covers. ESTIMATE.
            let share = match (wood, growth) {
                (Some((_, cover, _)), _) => (1.4 * cover).min(0.97),
                (None, Growth::Gardens(share)) => share,
                _ => continue,
            };
            if unit(hash(&[seed, 12])) >= share {
                continue;
            }
            let (kind, height) = match wood {
                Some((class, _, height)) => self.woods.tree(lat, lon, class, height, seed),
                None => self.planted.tree(lat, lon, false, seed),
            };
            let radius = kind.radius(height, seed);
            if !self.obstacles.free(p, radius) || self.masks.iter().any(|m| m.contains(lat, lon)) {
                continue;
            }
            stand += usize::from(plant(lat, lon, p, Place::Cell(cell), kind, height, radius) && wood.is_some());
        }
        out.closed = stand as f64 > CLOSED * f64::from(lattice.cells());
        out
    }

    fn write(&self, trees: &trees::Trees) -> Result<Entry, String> {
        let [y, x] = trees.tile;
        // As the page reads it: the coarser levels are of the same places.
        let whole = trees::Trees::decode(&trees.encode()?)?;
        let planted = whole.planted();
        let plan = trees::plan(trees.tile);
        let extent = planted.placements.iter().fold(Extent::EMPTY, |all, p| {
            let (root, reach) = (plan.of(planted.origin + p.translation.as_dvec3()), f64::from(p.scale.x));
            let reach = DVec3::new(reach, reach, 0.) + DVec3::new(0.1, 0.1, 0.02) * f64::from(p.scale.z);
            all.and(Extent { low: root - reach, high: root + reach + DVec3::Z * f64::from(p.scale.z) })
        });
        let widest = 2. * planted.placements.iter().map(|p| f64::from(p.scale.x)).fold(0., f64::max);
        let near = if trees.closed { index::CLOSED_CROWN } else { index::NEAR_CROWN };
        let levels = HALVED
            .iter()
            .enumerate()
            .map(|(n, &halved)| {
                let level = whole.thinned(halved);
                let bytes = level.encode()?;
                let name = format!("{y}/{y}_{x}.{n}.lmk");
                fs::write(self.args.out.join(&name), &bytes).map_err(|e| format!("{name}: {e}"))?;
                let finest: BTreeMap<Kind, usize> = level.trees.iter().fold(BTreeMap::new(), |mut all, t| {
                    *all.entry(t.kind).or_default() += 1;
                    all
                });
                Ok(Level {
                    // Drawn from where the renderer has as few left
                    // (`EASE`, render/src/thin.rs), and a tenth farther. In whole
                    // metres, for the list writes tiles alike once (`index::Grid`).
                    tolerance: if n == 0 { 0.4 } else { (1.1 * FLAT_ENOUGH * widest / (near * (0.5f64.powi(halved.into()) / 1.3).sqrt())).ceil() },
                    path: format!("{}/{name}", self.args.path),
                    bytes: bytes.len() as u64,
                    inflated: u64::from(u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes"))) + 8,
                    digest: index::digest(&bytes),
                    triangles: finest.iter().map(|(kind, count)| (trees::shapes(*kind)[0].mesh.indices.len() / 3 * count) as u64).sum(),
                    pavement: None,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Entry {
            // Drawn until its widest crown is as narrow as this, in pixels: a
            // landmark is drawn to `GONE` of a pixel of its thickness.
            thickness: widest * index::GONE / if trees.closed { index::CLOSED_FAR } else { index::FAR_CROWN },
            ..entry(format!("Bay Area trees {y}_{x}"), self.attribution.clone(), &plan, extent.middle(), extent.half(), levels)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mapped_tree_has_the_kind_that_the_map_names() {
        let at = |tags: &[(&str, &str)]| {
            let mut out = Vec::new();
            tree(37.8312345, -122.1834567, tags.iter().copied(), &mut out);
            out
        };
        assert_eq!(at(&[("natural", "tree"), ("genus", "Quercus")]), [Root { lat: 37.8312345, lon: -122.1834567, source: Source::Mapped(Some(Kind::LiveOak)) }]);
        assert_eq!(at(&[("natural", "tree")])[0].source, Source::Mapped(None));
        assert!(at(&[("species", "Quercus")]).is_empty());
    }

    /// The surface rises from the runway's end, and is a strip beside it.
    #[test]
    fn an_approach_rises_from_the_runway() {
        let approach = Approach { end: DVec2::ZERO, out: DVec2::X, elevation: 10., length: 500. };
        assert_eq!(approach.cap(DVec2::new(-100., 0.)), 10.);
        assert_eq!(approach.cap(DVec2::new(1060., 100.)), 60.);
        assert_eq!(approach.cap(DVec2::new(1060., 200.)), f64::INFINITY);
        assert_eq!(approach.cap(DVec2::new(-600., 0.)), f64::INFINITY);
    }
}
