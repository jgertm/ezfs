//! Fit hospital building envelopes to the mapped polygons and roof returns.
mod datum;
mod lidar;

use building::shape;
use clap::Parser;
use geodesy::{Geodetic, to_ecef};
use glam::DVec2;
use landmark::plan::Plan;
use landmark_ground::Ground;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    sites: PathBuf,
    #[arg(long)]
    slot: usize,
    #[arg(long)]
    count: usize,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long, num_args=1.., required=true)]
    terrain: Vec<PathBuf>,
    #[arg(long, num_args=1.., required=true)]
    lidar: Vec<PathBuf>,
}

#[derive(Deserialize)]
struct Campus {
    name: String,
    bounds: [f64; 4],
    buildings: Vec<Outline>,
}
#[derive(Deserialize)]
struct Outline {
    source: i64,
    part: bool,
    rings: Vec<Vec<[f64; 2]>>,
}

const CELL: f64 = 4.;
fn cell(x: f64) -> i32 {
    (x / CELL).floor() as i32
}
fn median(samples: &mut [f64]) -> f64 {
    let k = samples.len() / 2;
    *samples.select_nth_unstable_by(k, f64::total_cmp).1
}

struct Envelope {
    source: i64,
    rings: Vec<Vec<[f64; 2]>>,
    base: f64,
    height: f64,
    upper: Vec<Vec<f64>>,
    area: f64,
    sources: BTreeSet<usize>,
    surface: Vec<[i32; 3]>,
    pitch: f64,
}

fn measure(
    outline: &Outline,
    plan: Plan,
    ground: &Ground,
    grid: &BTreeMap<(i32, i32), (f64, usize)>,
) -> Result<Option<Envelope>, String> {
    let mut base = f64::INFINITY;
    let mut highest = f64::NEG_INFINITY;
    let mut rings = vec![];
    for ring in &outline.rings {
        let mut xy = vec![];
        for &[lat, lon] in ring {
            let h = ground.height(lat, lon).ok_or("footprint outside terrain")?;
            let p = plan.of(to_ecef(Geodetic::from_degrees(lat, lon, h)));
            base = base.min(p.z);
            highest = highest.max(p.z);
            xy.push(p.truncate().to_array());
        }
        rings.push(xy);
    }
    let extent = rings[0].iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    );
    let mut samples = vec![];
    let mut sources = BTreeSet::new();
    for x in cell(extent[0])..=cell(extent[2]) {
        for (&(_, y), &(z, file)) in grid.range((x, cell(extent[1]))..=(x, cell(extent[3]))) {
            let centre = [(x as f64 + 0.5) * CELL, (y as f64 + 0.5) * CELL];
            if z > highest + 1. && shape::contains(&rings, centre) {
                sources.insert(file);
                samples.push((DVec2::from(centre), z));
            }
        }
    }
    if samples.len() < 3 {
        return Ok(None);
    }
    let mut elevations: Vec<_> = samples.iter().map(|s| s.1).collect();
    let height = median(&mut elevations);
    // Fit the eave to nearby roof cells. A sparse edge takes the median of the footprint.
    let upper = rings
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| {
                    let p = DVec2::from(*p);
                    let mut near: Vec<_> = samples
                        .iter()
                        .filter(|(q, _)| q.distance_squared(p) < (CELL * 3.).powi(2))
                        .map(|s| s.1)
                        .collect();
                    if near.len() >= 3 {
                        median(&mut near)
                    } else {
                        height
                    }
                })
                .collect()
        })
        .collect();
    // Fit an interior profile to broad, uneven roofs. Group cells before the
    // constrained triangulation so isolated high returns cannot dictate a ridge.
    let area = shape::area(&rings);
    let pitch = ((area / 100.).sqrt() / CELL).ceil().max(2.) * CELL;
    let mut surface = Vec::new();
    if rings.len() == 1 && area > 500. {
        elevations.sort_by(f64::total_cmp);
        if elevations[elevations.len() * 9 / 10] - elevations[elevations.len() / 10] > 3. {
            let mut bins = BTreeMap::<(i32, i32), Vec<f64>>::new();
            for (xy, z) in &samples {
                bins.entry(((xy.x / pitch).floor() as i32, (xy.y / pitch).floor() as i32))
                    .or_default()
                    .push(*z);
            }
            for ((x, y), mut returns) in bins {
                let p = [(x as f64 + 0.5) * pitch, (y as f64 + 0.5) * pitch];
                if returns.len() >= 2 && shape::contains(&rings, p) {
                    surface.push([x, y, (median(&mut returns) * 100.).round() as i32]);
                }
            }
            if surface.len() < 6 {
                surface.clear();
            }
        }
    }
    Ok(Some(Envelope {
        sources,
        source: outline.source,
        area,
        pitch,
        surface,
        rings,
        base: base - 1.,
        height,
        upper,
    }))
}

// Bound the error where a wide tolerance would bridge the arms of a narrow wing.
fn outline_tolerance(ring: &[[f64; 2]]) -> f64 {
    let area = shape::signed_area2(ring).abs();
    for tolerance in [32., 16., 8., 4., 2.] {
        if let Some(simple) = shape::simplify(ring, tolerance) {
            let ratio = shape::signed_area2(&simple).abs() / area;
            if (0.88..1.12).contains(&ratio) {
                return tolerance;
            }
        }
    }
    0.5
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let sites: Vec<Campus> = serde_json::from_slice(&fs::read(args.sites)?)?;
    if sites.len() != args.count {
        return Err(format!(
            "expected {} qualifying campuses, found {}",
            args.count,
            sites.len()
        )
        .into());
    }
    let site = sites.get(args.slot).ok_or("campus absent")?;
    let [south, west, north, east] = site.bounds;
    let plan = Plan::at(Geodetic::from_degrees(
        (south + north) / 2.,
        (west + east) / 2.,
        0.,
    ));
    let bounds = source::Bounds {
        south,
        west,
        north,
        east,
    }
    .grown(0.002);
    let tiles = lidar::selected_tiles(
        &args.lidar,
        &args.geoid18,
        bounds,
        &|b| {
            b.north >= bounds.south
                && b.south <= bounds.north
                && b.east >= bounds.west
                && b.west <= bounds.east
        },
        &|class, _, _| matches!(class, 1 | 6),
        Some(1.),
    )?;
    // LAS 1.4 R15, table 17. Prefer the building class in each cell.
    // Unassigned single returns supply roof samples where a survey only classifies ground.
    let mut cells = BTreeMap::<_, (Vec<(f64, usize)>, Vec<(f64, usize)>)>::new();
    for (file, (_, adjustment, returns, _)) in tiles.into_iter().enumerate() {
        if adjustment != datum::Nad83::Adjustment2011 {
            return Err("unsupported horizontal adjustment".into());
        }
        for r in returns {
            if r.class != 6 && !r.single {
                continue;
            }
            let p = plan.of(to_ecef(Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            }));
            let (roof, other) = cells.entry((cell(p.x), cell(p.y))).or_default();
            if r.class == 6 {
                roof.push((p.z, file));
            } else {
                other.push((p.z, file));
            }
        }
    }
    let grid = cells
        .into_iter()
        .map(|(key, (mut roof, mut other))| {
            let samples = if roof.is_empty() {
                &mut other
            } else {
                &mut roof
            };
            let mid = samples.len() / 2;
            let (_, sample, _) =
                samples.select_nth_unstable_by(mid, |a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            (key, *sample)
        })
        .collect();
    let ground = Ground::new(&args.terrain, 13)?;
    // OSM Simple 3D Buildings: parts replace the parent outline. This is
    // also the ownership convention in surveyor/src/buildings.rs.
    let parts: Vec<_> = site
        .buildings
        .iter()
        .filter(|b| b.part)
        .map(|p| {
            let ring = &p.rings[0];
            // Use a point strictly inside the part even for U-shaped wings.
            let vertices: Vec<_> = p.rings.iter().flatten().collect();
            let triangle = shape::triangulate(&p.rings)
                .ok()
                .and_then(|t| t.get(..3).map(|v| [v[0], v[1], v[2]]));
            triangle
                .map(|t| {
                    let [a, b, c] = t.map(|i| vertices[i as usize]);
                    [(a[0] + b[0] + c[0]) / 3., (a[1] + b[1] + c[1]) / 3.]
                })
                .unwrap_or(ring[0])
        })
        .collect();
    let mut envelopes = laps::parallel::map(&site.buildings, |_, f| {
        if !f.part && parts.iter().any(|&p| shape::contains(&f.rings, p)) {
            return Ok(None);
        }
        measure(f, plan, &ground, &grid)
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if envelopes.is_empty() {
        return Err("no roof measurements".into());
    }
    envelopes.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.source.cmp(&b.source)));
    let mut shells = Vec::<Value>::new();
    let mut roofs = Vec::<Value>::new();
    let mut ways = vec![];
    let mut relations = vec![];
    for (i, e) in envelopes.iter().enumerate() {
        let rings_at = |z: f64| {
            e.rings
                .iter()
                .map(|r| r.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let upper: Vec<Vec<_>> = e
            .rings
            .iter()
            .zip(&e.upper)
            .map(|(r, h)| r.iter().zip(h).map(|(p, z)| [p[0], p[1], *z]).collect())
            .collect();
        let cutoff = if i < 3 {
            32.
        } else if e.area >= 400. {
            8.
        } else {
            2.
        };
        // Finish 61 is the unlit campus facade. Finish 49 is formed concrete.
        // The finish choice is an estimate for multi-storey wings and low service buildings.
        let wall = if e.height - e.base >= 10. { 61 } else { 49 };
        let min_tolerance = if e.surface.is_empty() {
            None
        } else {
            roofs.push(json!({
                "kind":"depot","outline":e.rings[0],"base":e.base,"wall_material":wall,"roof_material":43,
                "surface":e.surface,"cell":e.pitch,"pitch":e.pitch,"max_tolerance":2.,
                "garden":[],"inlet":[],"solar":[],"windows":[],"canopy":[],"collars":[],"seating":[]
            }));
            Some(8.)
        };
        shells.push(json!({"lower":rings_at(e.base),"upper":upper,"wall":wall,"cap":43,"min_tolerance":min_tolerance,"max_tolerance":cutoff,"outline_tolerance_limit":outline_tolerance(&e.rings[0]),"preserve_small_faces":true}));
        match building::Source::from_code(e.source) {
            building::Source::Way(id) => ways.push(id),
            building::Source::Relation(id) => relations.push(id),
            _ => return Err("unexpected footprint source".into()),
        }
    }
    let name_of = |file: usize| {
        let path = &args.lidar[file];
        let name = path.file_name().unwrap().to_string_lossy();
        let repo = path
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.file_name())
            .unwrap()
            .to_string_lossy();
        format!("{repo}/{name}")
    };
    let measurements: Vec<_> = envelopes
        .iter()
        .map(|e| {
            json!({
                "source": e.source, "base": e.base, "median_roof": e.height, "peak_eave": e.upper.iter().flatten().copied().fold(f64::NEG_INFINITY,f64::max),
                "tiles": e.sources.iter().map(|&i|name_of(i)).collect::<Vec<_>>()
            })
        })
        .collect();
    let survey = json!({"name":site.name,"plan":plan,"roofs":roofs,"shells":shells,
        "osm_ways":ways,"osm_relations":relations,"measurements":measurements,
        "attribution":[landmark::osm::ATTRIBUTION,"NOAA Digital Coast and USGS 3DEP lidar"]});
    fs::write(args.out, serde_json::to_vec(&survey)?)?;
    Ok(())
}
