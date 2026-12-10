//! Fit hospital building envelopes to the mapped polygons and roof returns.
mod datum;
mod lidar;
mod nadcon;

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
    #[arg(long)]
    nadcon: PathBuf,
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
    kind: u8,
    parking: bool,
    mapped_height: Option<f32>,
    mapped_levels: Option<f32>,
    microsoft_height: Option<f32>,
    wall_family: Option<usize>,
    wall_colour: Option<[u8; 3]>,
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
    mean_ground: f64,
    high_ground: f64,
    height: f64,
    area: f64,
    sources: BTreeSet<usize>,
    steps: Vec<Step>,
    wall: u8,
    parking: bool,
    pitch: Option<Pitch>,
    basis: &'static str,
}

struct Step {
    ring: Vec<[f64; 2]>,
    z: f64,
}

/// A single plane or two planes that meet along a straight ridge.
#[derive(Clone, Copy)]
struct Pitch {
    axis: DVec2,
    station: f64,
    slope: f64,
    intercept: f64,
    gable: bool,
}
impl Pitch {
    fn z(self, p: DVec2) -> f64 {
        let x = p.dot(self.axis) - self.station;
        self.intercept + self.slope * if self.gable { x.abs() } else { x }
    }
}

// Test the measured elevation profile normal to each principal footprint
// edge. Each occupied part of the run must agree, including the middle,
// where a step between two flat decks departs most from a sloping plane.
fn pitched(ring: &[[f64; 2]], samples: &[(DVec2, f64)]) -> Option<Pitch> {
    if samples.len() < 16 {
        return None;
    }
    let (a, b) = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .max_by(|(a, b), (c, d)| {
            DVec2::from(**a)
                .distance_squared(DVec2::from(**b))
                .total_cmp(&DVec2::from(**c).distance_squared(DVec2::from(**d)))
        })?;
    let along = (DVec2::from(*b) - DVec2::from(*a)).try_normalize()?;
    let mut best = None;
    let mut best_error = f64::INFINITY;
    for axis in [along, along.perp()] {
        let (lo, hi) = samples
            .iter()
            .map(|(p, _)| p.dot(axis))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        if hi - lo < 10. {
            continue;
        }
        for (gable, fraction) in [(false, 0.5), (true, 0.4), (true, 0.5), (true, 0.6)] {
            let station = lo + fraction * (hi - lo);
            let mut bins = [0usize; 5];
            let x = |p: DVec2| {
                let t = p.dot(axis) - station;
                if gable { t.abs() } else { t }
            };
            let n = samples.len() as f64;
            let mx = samples.iter().map(|(p, _)| x(*p)).sum::<f64>() / n;
            let mz = samples.iter().map(|(_, z)| z).sum::<f64>() / n;
            let var = samples
                .iter()
                .map(|(p, _)| (x(*p) - mx).powi(2))
                .sum::<f64>();
            if var < n {
                continue;
            }
            let slope = samples
                .iter()
                .map(|(p, z)| (x(*p) - mx) * (z - mz))
                .sum::<f64>()
                / var;
            if !(0.10..=1.).contains(&slope.abs()) || (gable && slope >= 0.) {
                continue;
            }
            let fit = Pitch {
                axis,
                station,
                slope,
                intercept: mz - slope * mx,
                gable,
            };
            let mut err = 0.;
            let mut support = 0usize;
            for &(p, z) in samples {
                let dz = (fit.z(p) - z).abs();
                if dz < 0.65 {
                    support += 1;
                    bins[(((p.dot(axis) - lo) / (hi - lo) * 5.) as usize).min(4)] += 1;
                }
                err += dz.min(2.).powi(2);
            }
            if support * 10 >= samples.len() * 9
                && bins.iter().all(|&n| n >= 2)
                && err / n < 0.38f64.powi(2)
                && err < best_error
            {
                best_error = err;
                best = Some(fit);
            }
        }
    }
    best
}
// Work in axes parallel to the longest mapped edge. A supported 2 by 2
// core is at least 8 m wide. Extend that core only over cells at its level.
fn terraces(rings: &[Vec<[f64; 2]>], samples: &[(DVec2, f64)]) -> (f64, Vec<Step>) {
    let ring = &rings[0];
    let edge = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| DVec2::from(*b) - DVec2::from(*a))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap();
    let along = edge.normalize();
    let across = along.perp();
    let at = |x: i32, y: i32| CELL * (along * x as f64 + across * y as f64);
    let mut bins = BTreeMap::<(i32, i32), Vec<f64>>::new();
    for &(xy, z) in samples {
        bins.entry((cell(xy.dot(along)), cell(xy.dot(across))))
            .or_default()
            .push(z);
    }
    let cells: BTreeMap<_, _> = bins
        .into_iter()
        .map(|(k, mut zs)| (k, median(&mut zs)))
        .collect();
    let mut elevations: Vec<_> = cells.values().copied().collect();
    let fallback = median(&mut elevations);
    let mut supported = Vec::new();
    for (&(x, y), &z) in &cells {
        if [(1, 0), (0, 1), (1, 1)].iter().all(|&(dx, dy)| {
            cells
                .get(&(x + dx, y + dy))
                .is_some_and(|v| (v - z).abs() < 1.5)
        }) {
            supported.push(z);
        }
    }
    if supported.is_empty() {
        return (fallback, vec![]);
    }
    supported.sort_by(f64::total_cmp);
    let low = supported[supported.len() / 5];
    let mut basal: Vec<_> = supported
        .iter()
        .copied()
        .filter(|z| (z - low).abs() < 1.5)
        .collect();
    let base = median(&mut basal);
    let mut raised: BTreeMap<_, _> = cells
        .into_iter()
        .filter(|&((x, y), z)| {
            z > base + 2.
                && [(0, 0), (1, 0), (1, 1), (0, 1)]
                    .iter()
                    .all(|&(dx, dy)| shape::contains(rings, at(x + dx, y + dy).to_array()))
        })
        .collect();
    let mut steps = Vec::new();
    while let Some((&(x, y), &z)) = raised.first_key_value() {
        let same = |i, j| raised.get(&(i, j)).is_some_and(|h| (h - z).abs() < 1.5);
        let mut w = 0;
        while same(x + w, y) && same(x + w, y + 1) {
            w += 1;
        }
        if w < 2 {
            raised.remove(&(x, y));
            continue;
        }
        let mut h = 2;
        while (0..w).all(|dx| same(x + dx, y + h)) {
            h += 1;
        }
        let mut zs = Vec::new();
        for dx in 0..w {
            for dy in 0..h {
                zs.push(raised.remove(&(x + dx, y + dy)).unwrap());
            }
        }
        steps.push(Step {
            ring: [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
                .map(|(i, j)| at(i, j).to_array())
                .to_vec(),
            z: median(&mut zs),
        });
    }
    (base, steps)
}

fn measure(
    outline: &Outline,
    plan: Plan,
    ground: &Ground,
    grid: &BTreeMap<(i32, i32), (f64, usize)>,
) -> Result<Option<Envelope>, String> {
    let mut base = f64::INFINITY;
    let mut highest = f64::NEG_INFINITY;
    let mut perimeter = 0.;
    let mut ground_integral = 0.;
    let mut rings = vec![];
    for ring in &outline.rings {
        let mut ground_points = Vec::new();
        let mut xy = vec![];
        for &[lat, lon] in ring {
            let h = ground.height(lat, lon).ok_or("footprint outside terrain")?;
            let p = plan.of(to_ecef(Geodetic::from_degrees(lat, lon, h)));
            base = base.min(p.z);
            highest = highest.max(p.z);
            ground_points.push(p);
            xy.push(p.truncate().to_array());
        }
        for (a, b) in ground_points
            .iter()
            .zip(ground_points.iter().cycle().skip(1))
        {
            let length = (a.truncate() - b.truncate()).length();
            perimeter += length;
            ground_integral += length * (a.z + b.z) / 2.;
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
    let kind = building::Kind::from_code(outline.kind)?;
    let pitch = if outline.parking || narrow(&rings[0]) {
        None
    } else {
        pitched(&rings[0], &samples)
    };
    let (height, steps, basis) = if samples.len() >= 3 {
        if outline.parking || pitch.is_some() {
            let mut elevations = samples.iter().map(|s| s.1).collect::<Vec<_>>();
            let deck = median(&mut elevations);
            let mut enclosures = Vec::new();
            if outline.parking {
                enclosures = terraces(&rings, &samples).1;
                enclosures.retain(|step| step.z >= deck + 2.5);
            }
            (deck, enclosures, "lidar")
        } else {
            let (z, steps) = terraces(&rings, &samples);
            (z, steps, "lidar")
        }
    } else {
        let fallback = outline
            .mapped_height
            .map(|h| (f64::from(h), "OSM height"))
            .or_else(|| {
                outline.mapped_levels.map(|l| {
                    (
                        building::rules::walls(kind, l as f64, building::Roof::Flat),
                        "OSM levels",
                    )
                })
            })
            .or_else(|| {
                outline
                    .microsoft_height
                    .map(|h| (h as f64, "Microsoft height"))
            });
        let Some((h, basis)) = fallback else {
            return Ok(None);
        };
        sources.clear();
        (highest + h, vec![], basis)
    };
    let area = shape::area(&rings);
    use building::look::{Family, Form, Style, WALLS, WallTag};
    let style = Style {
        wall: outline.wall_family.map(|i| WallTag(Family::ALL[i])),
        wall_colour: outline.wall_colour,
        ..Style::default()
    };
    let (wall_id, _) = building::look::choose(
        building::Kind::from_code(outline.kind)?,
        height - base,
        area,
        &style,
        building::look::foot_of(&outline.rings, 0.),
    );
    let finish = WALLS[wall_id as usize];
    let wall = match (finish.form, finish.family) {
        (Form::Curtain, _) => 29,
        (_, Family::Brick) => 38,
        _ => 39,
    };
    Ok(Some(Envelope {
        sources,
        source: outline.source,
        area,
        wall: if outline.parking { 49 } else { wall },
        parking: outline.parking,
        pitch,
        basis,
        steps,
        rings,
        base: base - 1.,
        mean_ground: ground_integral / perimeter,
        high_ground: highest,
        height,
    }))
}

// A narrow mapped footprint can collect returns from a wall beside it.
fn narrow(ring: &[[f64; 2]]) -> bool {
    ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| {
        let Some(axis) = (DVec2::from(*b) - DVec2::from(*a)).perp().try_normalize() else {
            return false;
        };
        let (lo, hi) = ring
            .iter()
            .map(|p| DVec2::from(*p).dot(axis))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        hi - lo < 6.
    })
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
    let mut nadcon = nadcon::Adjustment::open(&args.nadcon)?;
    let geoid = source::load(&args.geoid18, bounds.grown(0.1))?.ok_or("outside GEOID18")?;
    for (file, (_, adjustment, returns, _)) in tiles.into_iter().enumerate() {
        for r in returns {
            if r.class != 6 && !r.single {
                continue;
            }
            let mut g = Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            };
            if adjustment == datum::Nad83::Nsrs2007 {
                g = nadcon.correct_lidar(g, &geoid)?;
            }
            let p = plan.of(to_ecef(g));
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
    let broad: Vec<_> = envelopes
        .iter()
        .filter(|e| !narrow(&e.rings[0]))
        .map(|e| (e.rings.clone(), e.height))
        .collect();
    for e in &mut envelopes {
        if narrow(&e.rings[0]) {
            let adjacent = broad
                .iter()
                .filter(|(r, _)| shape::distance(&e.rings, r) <= 8.)
                .map(|(_, z)| *z)
                .fold(e.base + 1., f64::max);
            e.height = e.height.min(adjacent + 6.);
        }
    }
    envelopes.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.source.cmp(&b.source)));
    let mut shells = Vec::<Value>::new();
    let roofs = Vec::<Value>::new();
    let mut ways = vec![];
    let mut relations = vec![];
    for (i, e) in envelopes.iter().enumerate() {
        let rings_at = |z: f64| {
            e.rings
                .iter()
                .map(|r| r.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let cutoff = if i < 3 {
            32.
        } else if e.area >= 400. {
            8.
        } else {
            2.
        };
        let mut upper = rings_at(e.height);
        if let Some(fit) = e.pitch {
            for p in upper.iter_mut().flatten() {
                p[2] = fit.z(DVec2::new(p[0], p[1]));
            }
        }
        let fold = e
            .pitch
            .filter(|p| p.gable)
            .map(|p| [p.axis.x, p.axis.y, p.station, p.slope]);
        shells.push(json!({"lower":rings_at(e.base),"upper":upper,"fold":fold,"wall":e.wall,"facade":!e.parking,"cap":if e.parking{1}else if e.pitch.is_some(){7}else{43},"max_tolerance":cutoff,"outline_tolerance_limit":outline_tolerance(&e.rings[0]),"preserve_small_faces":true}));
        for step in &e.steps {
            let contour = |z: f64| {
                vec![
                    step.ring
                        .iter()
                        .map(|p| [p[0], p[1], z])
                        .collect::<Vec<_>>(),
                ]
            };
            shells.push(json!({"lower":contour(e.height),"upper":contour(step.z),"wall":e.wall,"facade":!e.parking,"cap":if e.parking{1}else{43},"max_tolerance":2.,"outline_tolerance_limit":0.5,"preserve_small_faces":true}));
        }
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
        .map(|e| -> Result<Value, String> {
            let mut peak = (e.rings[0][0], e.height);
            if let Some(pitch) = e.pitch {
                peak.1 = pitch.z(peak.0.into());
                for ring in &e.rings {
                    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                        let (a, b) = (DVec2::from(*a), DVec2::from(*b));

                        let d = pitch.axis.dot(b - a);
                        if pitch.gable && d != 0. {
                            let t = (pitch.station - pitch.axis.dot(a)) / d;
                            if (0. ..=1.).contains(&t) && pitch.intercept > peak.1 {
                                peak = (a.lerp(b, t).to_array(), pitch.intercept);
                            }
                        }
                        if pitch.z(a) > peak.1 {
                            peak = (a.to_array(), pitch.z(a));
                        }
                    }
                }
            }
            for step in &e.steps {
                if step.z > peak.1 {
                    peak = (step.ring[0], step.z);
                }
            }
            let position = plan.position(DVec2::from(peak.0).extend(peak.1));
            let g = geodesy::wgs84_to_nad83(geodesy::from_ecef(position));
            let undulation = geoid.at(g.lat.to_degrees(), g.lon.to_degrees()).ok_or("roof outside GEOID18")?;
            Ok(json!({
                "mean_ground": e.mean_ground, "high_ground": e.high_ground,
                "roof_navd88": g.height - undulation,
                "source": e.source, "basis":e.basis, "parking":e.parking,"pitched":e.pitch.is_some(),"base": e.base, "median_roof": e.height, "peak_eave": peak.1,
                "tiles": e.sources.iter().map(|&i|name_of(i)).collect::<Vec<_>>()
            }))
        })
        .collect::<Result<_, _>>()?;
    let survey = json!({"name":site.name,"plan":plan,"roofs":roofs,"shells":shells,
        "osm_ways":ways,"osm_relations":relations,"measurements":measurements,
        "attribution":[landmark::osm::ATTRIBUTION,"NOAA Digital Coast and USGS 3DEP lidar"]});
    fs::write(args.out, serde_json::to_vec(&survey)?)?;
    Ok(())
}
