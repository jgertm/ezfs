use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::{
    index::{self, Entry},
    mesh::{Model, PlacedLevel, Placement, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use landmark_ground::Ground;
use landmark_levels::{Extent, entry, write};

use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    inventory: PathBuf,
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    canopy: PathBuf,
    #[arg(long)]
    band: usize,
    #[arg(long)]
    name: String,
    #[arg(long, value_delimiter = ',')]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long)]
    report: PathBuf,
    /// The directory of the tiles' meshes
    #[arg(long)]
    out: PathBuf,
    /// The served path of that directory
    #[arg(long)]
    path: String,
    /// Where no tree stands: `clear.rs`.
    #[arg(long)]
    clear: Option<PathBuf>,
}

/// Tiles per degree of latitude and of longitude: 128, so that a tile
/// is about 870 m north to south and less than that east to west.
/// A tile's level is chosen at the nearest point of its box
/// (`landmark::index`, "Which level is drawn"). In a larger tile, the
/// trees far from the camera are drawn at the level of the nearest
/// ones: at 1/32 degree, most of the triangles of a view over a city.
/// A finer grid gives more entries and files for each tile it saves.
/// The grid is in degrees, so a tile is narrower towards a pole, never wider.
const TILES: f64 = 128.;

/// The tile of the grid (`TILES`) that holds a latitude or a longitude.
fn tile(degrees: f64) -> i32 {
    (degrees * TILES).floor() as i32
}
/// The crown shapes of the desert plants: a clump of columns, and a rosette
/// of blades. They have no trunk.
const CACTUS: usize = 15;
const AGAVE: usize = 16;

/// The height of the foot of the crown of a crown shape, as a part of the
/// height of the tree: the estimate of `form`.
fn base(group: usize) -> f64 {
    if group >= CACTUS {
        return 0.;
    }
    let species = ["Palm", "Sequoia", "Eucalyptus", "Pinus", "Quercus"];
    form(group.checked_sub(10).map_or("", |n| species[n]), 0).3
}
/// Estimated mature height, crown radius/height and crown base/height.
fn form(species: &str, band: usize) -> (usize, f64, f64, f64) {
    if species.contains("Palm") {
        (10, 15., 0.22, 0.77)
    } else if species.contains("Sequoia") {
        (11, 28., 0.16, 0.14)
    } else if species.contains("Eucalyptus") || species.contains("Corymbia") {
        (12, 19., 0.29, 0.47)
    } else if species.contains("Cypress") || species.contains("Pinus") {
        (13, 19., 0.36, 0.36)
    } else if species.contains("Quercus") {
        (14, 13., 0.52, 0.24)
    } else if species.contains("Platanus") {
        (band, 16., 0.44, 0.33)
    } else if species.contains("Podocarpus") {
        (band, 13., 0.22, 0.33)
    } else if species.contains("Pyrus") {
        (band, 9., 0.30, 0.33)
    } else {
        (band, 10., 0.37, 0.33)
    }
}

fn polygon(sides: u16, material: u8) -> Template {
    let vertices = (0..sides)
        .map(|k| {
            let angle = std::f32::consts::TAU * f32::from(k) / f32::from(sides);
            let (v, u) = angle.sin_cos();
            TemplateVertex {
                u,
                v,
                normal: [u, v, -0.4],
                material,
                light: 1.,
                across: 0.,
            }
        })
        .collect();
    Template {
        vertices,
        edges: (0..sides).map(|k| [k, (k + 1) % sides]).collect(),
    }
}

/// The fronds of a palm, the columns of a cactus or the blades of an agave,
/// as a cross-section: `count` points, and the ground between them at
/// `inner` of their reach, in the shade of both.
fn star(count: u16, inner: f32, material: u8) -> Template {
    let mut template = polygon(2 * count, material);
    for vertex in template.vertices.iter_mut().skip(1).step_by(2) {
        (vertex.u, vertex.v, vertex.light) = (vertex.u * inner, vertex.v * inner, 0.5);
    }
    template
}

#[derive(Clone, Copy)]
struct Crown {
    root: DVec3,
    height: f64,
    radius: f64,
    base: f64,
    seed: u32,
    inferred: bool,
    /// On a grid of centimetres, to compress well.
    grid: bool,
}

/// Aggregate dense inferred stands on a 24 m parent grid. Measured street
/// trees and sparse stands retain their individual silhouettes. The equivalent
/// crown area caps the patch radius; the highest crown sets the skyline.
fn distant_canopy(trees: &[Crown], plan: Plan, origin: DVec3) -> Vec<Crown> {
    let mut cells = std::collections::BTreeMap::<(i32, i32), Vec<Crown>>::new();
    let mut patches = Vec::new();
    for &tree in trees {
        if tree.inferred {
            let p = (plan.of(origin + tree.root).truncate() / 24.)
                .floor()
                .as_ivec2();
            cells.entry((p.x, p.y)).or_default().push(tree);
        } else {
            patches.push(tree);
        }
    }
    for stand in cells.into_values() {
        let area: f64 = stand
            .iter()
            .map(|t| std::f64::consts::PI * t.radius * t.radius * 0.88)
            .sum();
        if stand.len() < 3 || area < 0.45 * 24. * 24. {
            patches.extend(stand);
            continue;
        }
        let root = stand.iter().map(|t| t.root).sum::<DVec3>() / stand.len() as f64;
        let height = stand
            .iter()
            .map(|t| (t.root - root).dot(plan.up()) + t.height)
            .fold(0., f64::max);
        patches.push(Crown {
            root,
            height,
            radius: (area / (std::f64::consts::PI * 0.88)).sqrt().min(16.),
            ..stand[0]
        });
    }
    patches
}

fn corridor(args: Args) -> Result<(), String> {
    let ground = Ground::new(&args.terrain, 13)?;
    let clear = args.clear.as_deref().map_or(Ok(clear::Clear::none()), clear::Clear::read)?;
    let mut cleared = 0;
    let plan = Plan::at(geodesy::Geodetic::from_degrees(37.78, -122.4715, 0.));
    let origin = plan.on_ellipsoid(DVec2::ZERO, 0.);
    let mut occupied = std::collections::BTreeSet::new();
    let mut trees = Vec::new();
    // The tile of each tree, in the same order.
    let mut tiles_of = Vec::new();
    let mut reader = csv::Reader::from_path(args.inventory).map_err(|e| e.to_string())?;
    let map = landmark_records::osm::Extract::from_json(
        &fs::read_to_string(args.map).map_err(|e| e.to_string())?,
    )?;
    let mut records = Vec::new();
    for record in reader.records() {
        let row = record.map_err(|e| e.to_string())?;
        let lat = row[2].parse::<f64>().map_err(|e| e.to_string())?;
        let lon = row[3].parse::<f64>().map_err(|e| e.to_string())?;
        if !row[1].contains("Stump") && !row[1].to_lowercase().contains("site") {
            records.push((
                lat,
                lon,
                row[1].to_owned(),
                row[4].parse::<f64>().unwrap_or(0.),
                false,
            ));
        }
    }
    for n in &map.nodes {
        if n.tags.get("natural").is_some_and(|v| v == "tree") && map.bounds.contains(n.lat, n.lon) {
            records.push((
                n.lat,
                n.lon,
                n.tags.get("species").cloned().unwrap_or_default(),
                0.,
                true,
            ));
        }
    }
    // One candidate in each 3x3 group of sampled canopy pixels. Trunks
    // precede inferred crowns so observations win every spatial conflict.
    let canopy = fs::read(args.canopy).map_err(|e| e.to_string())?;
    if canopy.len() != 275 * 1250 {
        return Err("wrong canopy grid dimensions".into());
    }
    for y in (0..1250u32).step_by(3) {
        for x in (0..275u32).step_by(3) {
            let seed = noise::xxh32(noise::VEGETATION.key().0, &[x, y]);
            let (i, j) = (x + seed % 3, y + (seed / 3) % 3);
            if i >= 275 || j >= 1250 || canopy[(j * 275 + i) as usize] == 0 {
                continue;
            }
            let lat = 37.755 + (j as f64 + 0.5) * 0.00004;
            let lon = -122.477 + (i as f64 + 0.5) * 0.00004;
            let community = match canopy[(j * 275 + i) as usize] {
                2 => "Sequoia",
                3 => "Eucalyptus",
                4 => "Cypress",
                5 => "Quercus",
                _ => "",
            };
            records.push((
                lat,
                lon,
                community.to_owned(),
                18. + (seed % 17) as f64,
                true,
            ));
        }
    }
    let xy = |lat, lon| {
        plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
            lat, lon, 0.,
        )))
        .truncate()
    };
    let mut masks = Vec::new();
    for way in &map.ways {
        let tags = &way.tags;
        let area = tags.contains_key("building")
            || tags.contains_key("building:part")
            || tags.get("landuse").is_some_and(|v| v == "cemetery")
            || tags
                .get("natural")
                .is_some_and(|v| matches!(v.as_str(), "beach" | "water"))
            || tags
                .get("leisure")
                .is_some_and(|v| matches!(v.as_str(), "pitch" | "swimming_pool"))
            || tags
                .get("aeroway")
                .is_some_and(|v| matches!(v.as_str(), "runway" | "taxiway"));
        let lane = tags.get("highway").is_some_and(|v| {
            matches!(
                v.as_str(),
                "residential" | "primary" | "secondary" | "tertiary" | "service" | "unclassified"
            )
        });
        if !(area || lane) {
            continue;
        }
        if let Some(line) = map.line(way) {
            let margin = if lane {
                tags.get("width")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|w| w / 2.)
                    .or_else(|| {
                        tags.get("lanes")
                            .and_then(|v| v.parse::<u8>().ok())
                            .map(|n| 1.5 * f64::from(n))
                    })
                    .unwrap_or(if tags.get("highway").is_some_and(|v| v == "service") {
                        2.
                    } else {
                        3.
                    })
                    .clamp(1., 20.)
            } else {
                2.
            };
            let points: Vec<_> = line.into_iter().map(|(lat, lon)| xy(lat, lon)).collect();
            let lo = points
                .iter()
                .copied()
                .fold(DVec2::splat(f64::INFINITY), DVec2::min)
                - DVec2::splat(margin);
            let hi = points
                .iter()
                .copied()
                .fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max)
                + DVec2::splat(margin);
            masks.push((
                lo,
                hi,
                points.iter().map(|p| p.to_array()).collect::<Vec<_>>(),
                margin,
                area && way.nodes.first() == way.nodes.last(),
            ));
        }
    }
    let mut placed = std::collections::HashMap::<(i32, i32), Vec<DVec2>>::new();
    let mut inferred = 0;
    let mut masked = 0;
    for (lat, lon, species, dbh, mapped) in records {
        let p = xy(lat, lon);
        let band = ((lat - 37.755) / 0.005).floor().min(9.) as usize;
        if !occupied.insert((lat.to_bits(), lon.to_bits())) {
            continue;
        }
        let cell = (p / 10.).floor().as_ivec2();
        let inferred_crown = mapped && dbh > 0.;
        let separation = if inferred_crown { 8. } else { 3. };
        if mapped
            && (-1..=1).any(|dx| {
                (-1..=1).any(|dy| {
                    placed
                        .get(&(cell.x + dx, cell.y + dy))
                        .is_some_and(|points| {
                            points
                                .iter()
                                .any(|q| q.distance_squared(p) < separation * separation)
                        })
                })
            })
        {
            continue;
        }
        if masks.iter().any(|(lo, hi, line, margin, closed)| {
            if !p.cmpge(*lo).all() || !p.cmple(*hi).all() {
                return false;
            }
            if *closed {
                return landmark_format::plan::inside(line, p);
            }
            line.windows(2).any(|edge| {
                let a = DVec2::from_array(edge[0]);
                let d = DVec2::from_array(edge[1]) - a;
                (a + d * ((p - a).dot(d) / d.length_squared().max(0.001)).clamp(0., 1.))
                    .distance_squared(p)
                    < margin * margin
            })
        }) {
            masked += 1;
            continue;
        }
        placed.entry((cell.x, cell.y)).or_default().push(p);
        let (group, mature, width, base) = form(&species, band);
        if group != args.band {
            continue;
        }
        inferred += usize::from(inferred_crown);
        let at = (tile(lat), tile(lon));
        let elevation = ground
            .height(lat, lon)
            .ok_or_else(|| format!("missing ground at {lat},{lon}"))?;
        let root = geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, elevation)) - origin;

        let dbh = if dbh > 0. { dbh } else { 10. };
        let height = mature * (dbh / 20.).sqrt().clamp(0.32, 1.3);
        let seed = noise::xxh32(
            noise::VEGETATION.key().0,
            &[
                (lat * 1e7).round() as i32 as u32,
                (lon * 1e7).round() as i32 as u32,
            ],
        );
        // Vary spread independently of height, retaining the surveyed trunk.
        let spread = 0.82 + 0.36 * f64::from(seed & 255) / 255.;
        if clear.blocks(lat, lon, elevation, height, height * width * spread) {
            cleared += 1;
            continue;
        }
        trees.push(Crown {
            root,
            height,
            radius: height * width * spread,
            base,
            seed,
            inferred: inferred_crown,
            grid: false,
        });
        tiles_of.push(at);
    }
    if trees.is_empty() {
        return Err(format!("empty inventory band {}", args.band));
    }
    let attribution = vec![
        "San Francisco Public Works Street Tree Inventory (DataSF)".into(),
        "San Francisco Planning, Urban Tree Canopy; GOGA Fine Scale Vegetation (2018), NPS and partners".into(),
        map.attribution,
    ];
    // One landmark for each tile of the grid, all about the same origin.
    let mut tiles = std::collections::BTreeMap::<(i32, i32), Vec<Crown>>::new();
    for (at, tree) in tiles_of.into_iter().zip(&trees) {
        tiles.entry(at).or_default().push(*tree);
    }
    fs::create_dir_all(&args.out).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut far = 0;
    for ((y, x), trees) in &tiles {
        let key = format!("{y}_{x}");
        let files: Vec<_> = (0..3).map(|i| format!("{key}.{i}.lmk")).collect();
        let out: Vec<_> = files.iter().map(|f| args.out.join(f)).collect();
        let paths: Vec<_> = files.iter().map(|f| format!("{}/{f}", args.path)).collect();
        let entry = write_levels(trees, plan, origin, args.band, format!("{} {key}", args.name), attribution.clone(), &out, &paths)?;
        far += entry.levels[2].triangles / 6;
        entries.push(entry);
    }
    fs::write(args.entry, serde_json::to_vec_pretty(&entries).unwrap()).map_err(|e| e.to_string())?;
    fs::write(args.report, serde_json::json!({"trees":trees.len(),"mask_rejections_scanned":masked,"inferred":inferred,"far_patches":far,"cleared_from_roads":cleared}).to_string()).map_err(|e| e.to_string())
}

/// The side of a cell of `compact`'s order, m.
const COMPACT_CELL: f64 = 4.0;

/// Puts placements in the order of their cells along a Hilbert curve on
/// the ground plan. The renderer culls shadow casters in runs of 32
/// consecutive placements (`PLACED_RUN` in render/src/gpu.rs). Along the
/// curve, consecutive cells touch, so the trees of a run stand close
/// together and the bounds of a run are small. The sort is stable:
/// placements in one cell keep their order.
fn compact(mut placements: Vec<Placement>, plan: Plan, origin: DVec3) -> Vec<Placement> {
    placements.sort_by_cached_key(|p| {
        let at = plan.of(origin + p.translation.as_dvec3());
        let cell = |v: f64| ((v / COMPACT_CELL).floor() as i64 + (1 << 30)).clamp(0, (1 << 31) - 1) as u64;
        hilbert(cell(at.x), cell(at.y))
    });
    placements
}

/// The distance of cell (x, y) along a Hilbert curve over 2^31 by 2^31
/// cells (Hilbert, "Ueber die stetige Abbildung einer Line auf ein
/// Flaechenstueck", Mathematische Annalen 38, 1891), quadrant by
/// quadrant from the largest.
fn hilbert(mut x: u64, mut y: u64) -> u64 {
    let n = 1u64 << 31;
    let mut d = 0;
    let mut s = n / 2;
    while s > 0 {
        let rx = u64::from(x & s > 0);
        let ry = u64::from(y & s > 0);
        d += s * s * ((3 * rx) ^ ry);
        // Rotate the quadrant so that the curve inside it starts and ends
        // where its neighbours' do.
        if ry == 0 {
            if rx == 1 {
                x = n - 1 - x;
                y = n - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    d
}

fn write_levels(trees: &[Crown], plan: Plan, origin: DVec3, band: usize, name: String,
    attribution: Vec<String>, out: &[PathBuf], paths: &[String]) -> Result<Entry, String> {
    let far = distant_canopy(&trees, plan, origin);
    let results = laps::parallel::map(&[0.4, 1.5, 5.], |level, &tolerance| -> Result<_, String> {
        let population = if level == 2 { far.as_slice() } else { trees };
        let foliage = match band {
            10 | 14 => 85,         // palm and live oak: olive
            11 | 13 => 86,         // conifers: deep green
            // Eucalyptus, cacti and agaves: silvery blue-green.
            12 | CACTUS | AGAVE => 87,
            _ => 84,       // broadleaf street trees
        };
        let mut model = Model {
            origin,
            tolerance: tolerance as f32,
            lines: vec![],
            templates: vec![
                match (level, band) {
                    (0, 10) => star(9, 0.5, foliage),
                    (0, CACTUS) => star(6, 0.4, foliage),
                    (0, AGAVE) => star(9, 0.3, foliage),
                    _ => polygon([8, 5, 3][level], foliage),
                },
                polygon(4, material::BALLAST),
            ],
            sweeps: vec![],
        };
        let base = trees[0].base;
        let ring = |z: f64, r: f64| Ring {
            anchor: glam::Vec3::Z * z as f32,
            right: glam::Vec3::X,
            up: glam::Vec3::Y,
            half: [r as f32; 2],
            along: 0.,
            light: 1.,
            shape: vec![],
            sky: vec![],
        };
        let widest = match band {
            11 => 0.12,
            10 => 0.38, // the outer fronds hang
            13 => 0.55,
            CACTUS => 0.1,
            AGAVE => 0.6, // the blades rise to their points
            _ => 0.35,
        };
        let mut crown = vec![ring(base, 0.), ring(base + (1. - base) * widest, 1.)];
        if level < 2 {
            // Redwoods taper high into a spire while cypress and oak spread
            // at the shoulders. Offset the shoulder to break radial symmetry.
            let shoulder = match band {
                11 => 0.38,
                13 | 14 => 0.94,
                10 | AGAVE => 0.60,
                CACTUS => 0.95,
                _ => 0.78,
            };
            let mut upper = ring(base + (1. - base) * 0.76, shoulder);
            upper.anchor.x = match band {
                11 => 0.02,
                12 | 13 => 0.30,
                _ => 0.13,
            };
            crown.push(upper);
        }
        crown.push(ring(1., 0.));
        model.sweeps.push(Sweep {
            template: 0,
            reach: 0.5,
            rings: crown,
        });
        if level == 0 && band < CACTUS {
            // The trunk of a date palm is thick for its height.
            let trunk = if band == 10 { [0.10, 0.08] } else { [0.05, 0.035] };
            model.sweeps.push(Sweep {
                template: 1,
                reach: 0.05,
                rings: vec![ring(-0.02, trunk[0]), ring(base + 0.1, trunk[1])],
            });
        }
        let basis = glam::Mat3::from_cols(
            plan.east().as_vec3(),
            plan.north().as_vec3(),
            plan.up().as_vec3(),
        );
        let orientation = glam::Quat::from_mat3(&basis);
        let placements = population
            .iter()
            .map(|tree| {
                let mut translation = tree.root.as_vec3();
                let mut turn = tree.seed as f32 / u32::MAX as f32;
                let mut scale = glam::Vec3::new(
                    tree.radius as f32,
                    (0.76 + 0.24 * ((tree.seed >> 8) & 255) as f32 / 255.) * tree.radius as f32,
                    tree.height as f32,
                );
                if tree.grid {
                    // Inventory trunks stay exact. The other trees need only
                    // centimetre-scale offsets and a small set of headings
                    // and crown sizes, which compress together.
                    translation = (translation * 16.).round() / 16.;
                    turn = (turn * 32.).floor() / 32.;
                    scale = (scale * 8.).round() / 8.;
                }
                Placement {
                    translation,
                    rotation: orientation * glam::Quat::from_rotation_z(turn * std::f32::consts::TAU),
                    scale,
                }
            })
            .collect();
        let placements = compact(placements, plan, origin);
        let placed = PlacedLevel { model, faces: Default::default(), placements };
        write(&placed, &plan, tolerance, &out[level], paths[level].clone())
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    let extent = results.iter().fold(Extent::EMPTY, |all, r| all.and(r.1));
    let levels = results.into_iter().map(|r| r.0).collect();
    Ok(Entry {
        // Drawn until its widest crown spans `FAR_CROWN` pixels: a
        // landmark is drawn to `GONE` of a pixel of its thickness.
        thickness: trees.iter().chain(&far).map(|tree| 2. * tree.radius).fold(0., f64::max) * index::GONE / index::FAR_CROWN,
        ..entry(name, attribution, &plan, extent.middle(), extent.half(), levels)
    })
}

mod clear;
mod regional;
mod street;
fn main() -> Result<(), String> {
    if std::env::args().nth(1).as_deref() == Some("regional") { regional::run() } else { corridor(Args::parse()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trees on a 200 m square at 5 m spacing, in a scattered order: after
    /// `compact`, at least seven runs of 32 in eight lie within 60 m, where the
    /// scattered order spreads runs over the whole square. The same trees
    /// remain.
    #[test]
    fn runs_of_32_stand_close_together() {
        let plan = Plan::at(geodesy::Geodetic::from_degrees(37.78, -122.47, 0.));
        let origin = plan.position(DVec3::ZERO);
        let mut placements: Vec<Placement> = (0..1600u32)
            .map(|i| {
                let k = i.wrapping_mul(2_654_435_761) % 1600;
                let at = DVec3::new((k % 40) as f64 * 5.0, (k / 40) as f64 * 5.0, 0.0);
                Placement {
                    translation: (plan.position(at) - origin).as_vec3(),
                    rotation: glam::Quat::IDENTITY,
                    scale: glam::Vec3::ONE,
                }
            })
            .collect();
        let extent = |run: &[Placement]| {
            let points: Vec<DVec3> = run.iter().map(|p| plan.of(origin + p.translation.as_dvec3())).collect();
            let lo = points.iter().fold(DVec3::splat(f64::INFINITY), |a, b| a.min(*b));
            let hi = points.iter().fold(DVec3::splat(f64::NEG_INFINITY), |a, b| a.max(*b));
            (hi - lo).truncate().length()
        };
        assert!(placements.chunks(32).any(|run| extent(run) > 150.0));
        let before: Vec<[u32; 3]> = { let mut v: Vec<_> = placements.iter().map(|p| p.translation.to_array().map(f32::to_bits)).collect(); v.sort(); v };
        placements = compact(placements, plan, origin);
        // Where the curve leaves the square and comes back, a run can
        // hold trees from both sides. All other runs are compact.
        let runs: Vec<f64> = placements.chunks(32).map(extent).collect();
        let loose = runs.iter().filter(|&&e| e >= 60.0).count();
        assert!(loose * 8 <= runs.len(), "{runs:?}");
        // Consecutive cells along the curve touch.
        let mut cells: Vec<(u64, u64)> = (0..16).flat_map(|x| (0..16).map(move |y| (x, y))).collect();
        cells.sort_by_key(|&(x, y)| hilbert(x, y));
        for pair in cells.windows(2) {
            assert_eq!(pair[0].0.abs_diff(pair[1].0) + pair[0].1.abs_diff(pair[1].1), 1, "{pair:?}");
        }
        let mut after: Vec<[u32; 3]> = placements.iter().map(|p| p.translation.to_array().map(f32::to_bits)).collect();
        after.sort();
        assert_eq!(before, after);
    }
}
