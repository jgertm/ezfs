//! The former Naval Air Station Alameda, from the lidar of 2025 and the
//! map: the hangars, the control tower, the air terminal and the piers;
//! USS Hornet; and the closed airfield's pavement and what is left of its
//! paint.
mod datum;
mod hornet;
mod lidar;
mod stacked_roofs;
mod worn_paint;

use clap::{Parser, Subcommand};
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{airport::{borders, inside, simplified}, osm::Extract, pavement, plan::Plan};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use stacked_roofs::{Frame, Scale, Terrace};

#[derive(Parser)]
struct Args {
    /// `nas_alameda.json`: what is measured.
    #[arg(long)]
    site: PathBuf,
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[command(subcommand)]
    of: Of,
}
#[derive(Subcommand)]
enum Of {
    /// The buildings and the piers.
    Base { #[arg(required = true)] lidar: Vec<PathBuf> },
    /// USS Hornet.
    Hornet { #[arg(required = true)] lidar: Vec<PathBuf> },
    /// The pavement and its paint (`landmark::pavement`).
    Field { #[arg(required = true)] lidar: Vec<PathBuf> },
}

#[derive(Deserialize)]
struct Site {
    name: String,
    attribution: Vec<String>,
    /// The plan's origin, degrees.
    origin: [f64; 2],
    buildings: Vec<Building>,
    piers: Vec<i64>,
    hornet: Ship,
    field: Field,
}
#[derive(Clone, Deserialize)]
struct Building {
    way: i64,
    roof: u8,
    /// The ways its aircraft doors face, degrees from north.
    #[serde(default)]
    doors: Vec<f64>,
}
#[derive(Deserialize)]
struct Ship {
    name: String,
    way: i64,
    middle: [f64; 2],
    /// Which way her bow points, degrees from north.
    bearing: f64,
    /// Lines on the flight deck, in metres forward of its middle and to
    /// port, read off the brightness of the survey's returns and an aerial
    /// photograph: too worn to trace.
    paint: Vec<hornet::Line>,
}
#[derive(Deserialize)]
struct Field {
    /// The airfield and the quays, latitudes and longitudes.
    boundary: Vec<Vec<[f64; 2]>>,
    /// Aprons and slabs of concrete, almost as bright as grass.
    concrete: Vec<Vec<[f64; 2]>>,
    /// Slabs of a runway almost as bright as grass, laid as the runway is.
    worn: Vec<Vec<[f64; 2]>>,
    /// The mapped middle lines of the closed runways, and their width, ft.
    runways: Vec<(i64, f64)>,
}

/// A return in the plan.
pub struct Sample {
    pub class: u8,
    pub at: DVec3,
    pub intensity: f64,
    /// The pulse had just one return: a roof's, and seldom a tree's.
    pub single: bool,
}

fn flat(plan: &Plan, lat: f64, lon: f64) -> DVec2 {
    plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.))).truncate()
}
fn line(map: &Extract, plan: &Plan, id: i64) -> Result<Vec<DVec2>, String> {
    let way = map.way(id).ok_or_else(|| format!("no way {id}"))?;
    Ok(map.line(way).ok_or_else(|| format!("way {id} is not whole"))?.into_iter().map(|(lat, lon)| flat(plan, lat, lon)).collect())
}
fn footprint(map: &Extract, plan: &Plan, id: i64) -> Result<Vec<[f64; 2]>, String> {
    let mut ring: Vec<_> = line(map, plan, id)?.into_iter().map(|p| p.to_array()).collect();
    if ring.len() < 4 || ring.first() != ring.last() { return Err(format!("way {id} is not closed")); }
    ring.pop();
    if pavement::twice_area(&ring) < 0. { ring.reverse(); }
    Ok(ring)
}
fn bounds(points: impl IntoIterator<Item = DVec2>, margin: f64) -> [f64; 4] {
    let (lo, hi) = points.into_iter().fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(p), hi.max(p)));
    [lo.x - margin, lo.y - margin, hi.x + margin, hi.y + margin]
}
fn survey(files: &[PathBuf], plan: &Plan, bounds: [f64; 4], geoid18: &std::path::Path, keep: impl Fn(&Sample) -> bool + Sync) -> Result<Vec<Sample>, String> {
    let survey = lidar::covering(files, plan, bounds, geoid18, &|r| {
        let at = plan.of(geodesy::to_ecef(Geodetic { lat: r.lat, lon: r.lon, height: r.height }));
        let sample = Sample { class: r.class, at, intensity: r.intensity as f64, single: r.single };
        (!matches!(r.class, 7 | 18) && at.x >= bounds[0] && at.y >= bounds[1] && at.x <= bounds[2] && at.y <= bounds[3] && keep(&sample)).then_some(sample)
    })?;
    if survey.adjustment != datum::Nad83::Adjustment2011 { return Err("the survey must be in NAD 83(2011)".into()); }
    Ok(survey.returns)
}
fn quantile(mut v: Vec<f64>, q: f64) -> Result<f64, String> {
    if v.is_empty() { return Err("no returns to measure".into()); }
    let n = ((v.len() - 1) as f64 * q) as usize;
    Ok(*v.select_nth_unstable_by(n, f64::total_cmp).1)
}
fn median(v: Vec<f64>) -> Result<f64, String> { quantile(v, 0.5) }

/// Courses of glass on the walls of `terraces`, set out a hand's breadth.
/// `courses` gives the lower and upper edge of each on a wall that rises
/// from a height to a terrace and faces `outward`. Where the walls of
/// terraces stand flush, they are one wall: it rises from the lowest of
/// them to the roof of the highest. `least` is the shortest stretch glazed,
/// m, and `spacing` the panes'.
pub fn ribbons(parts: &[Terrace], frame: &Frame, courses: impl Fn(f64, &Terrace, DVec2) -> Vec<[f64; 2]>, least: f64, spacing: [f64; 2]) -> Vec<Value> {
    let within = |t: &Terrace, p: DVec2| t.rings.iter().filter(|r| inside(&r.iter().map(|p| p.to_array()).collect::<Vec<_>>(), p)).count() % 2 == 1;
    let mut out = Vec::new();
    for (k, part) in parts.iter().enumerate() {
        for ring in &part.rings {
            for (n, &a) in ring.iter().enumerate() {
                let b = ring[(n + 1) % ring.len()];
                let length = a.distance(b);
                if length < least { continue; }
                let along = (b - a) / length;
                let outward = -along.perp();
                let facing = frame.at(outward) - frame.at(DVec2::ZERO);
                // The terrace whose roof this wall rises to, if the wall is
                // the lowest of those flush here.
                let roof = |d: f64| {
                    let (inner, outer) = (a + along * d - outward * 1.2, a + along * d + outward * 1.2);
                    if parts[..k].iter().any(|t| within(t, inner) && !within(t, outer)) { return None; }
                    Some((k + 1..parts.len()).rev().find(|&n| within(&parts[n], inner)).unwrap_or(k))
                };
                let steps = (length / 0.5) as usize;
                let mut from: Option<(f64, usize)> = None;
                for i in 0..=steps + 1 {
                    let d = i as f64 * 0.5;
                    let over = if i <= steps { roof(d.clamp(0.3, length - 0.3)) } else { None };
                    if let Some((start, top)) = from && over != Some(top) {
                        from = None;
                        let (start, end) = (start + 0.6, d.min(length) - 0.6);
                        if end - start >= least {
                            // Flush walls are measured some decimetres apart:
                            // the glass stands on the outermost.
                            let buried = |d: f64, off: f64| parts.iter().any(|t| within(t, a + along * d + outward * off));
                            let proud = (0..=((end - start) / 0.5) as usize)
                                .map(|n| (0..12).map(|o| o as f64 * 0.1).find(|&o| !buried(start + n as f64 * 0.5, o + 0.01)).unwrap_or(0.))
                                .fold(0., f64::max) + 0.15;
                            for [low, high] in &courses(part.bottom, &parts[top], facing) {
                                let at = |d: f64, off: f64, z: f64| frame.at(a + along * d + outward * off).extend(z).to_array();
                                let box_ = |z: f64| [at(start, proud, z), at(end, proud, z), at(end, -0.1, z), at(start, -0.1, z)];
                                out.push(json!({"lower": [box_(*low)], "upper": [box_(*high)], "wall": 29, "window_spacing": spacing, "max_tolerance": if high - low > 4. { 100. } else { 1.1 }, "preserve_small_faces": true, "outline_tolerance_limit": 0.}));
                            }
                        }
                    }
                    if from.is_none() { from = over.map(|top| (d, top)); }
                }
            }
        }
    }
    out
}

fn base(site: &Site, map: &Extract, plan: &Plan, geoid18: &std::path::Path, files: &[PathBuf]) -> Result<Value, String> {
    let piers = site.piers.iter().map(|&way| footprint(map, plan, way)).collect::<Result<Vec<_>, _>>()?;
    // The sheds on the piers, which stand on their decks and not on the ground.
    let sheds = map.ways.iter().filter(|w| w.tags.get("building").is_some_and(|v| v != "no" && v != "ship"))
        .filter(|w| footprint(map, plan, w.id).is_ok_and(|r| {
            let middle = r.iter().map(|p| DVec2::from_array(*p)).sum::<DVec2>() / r.len() as f64;
            piers.iter().any(|p| inside(p, middle))
        }))
        .map(|w| Building { way: w.id, roof: 58, doors: vec![] });
    let buildings: Vec<Building> = site.buildings.iter().cloned().chain(sheds).collect();
    let rings = buildings.iter().map(|b| footprint(map, plan, b.way)).collect::<Result<Vec<_>, _>>()?;
    let boxes: Vec<[f64; 4]> = rings.iter().chain(&piers).map(|r| bounds(r.iter().map(|p| DVec2::from_array(*p)), 8.)).collect();
    let holds = |b: &[f64; 4], p: DVec3| p.x >= b[0] && p.y >= b[1] && p.x <= b[2] && p.y <= b[3];
    let samples = survey(files, plan, bounds(rings.iter().chain(&piers).flatten().map(|p| DVec2::from_array(*p)), 8.), geoid18, |s| boxes.iter().any(|b| holds(b, s.at)))?;
    laps::lap("read the returns of the buildings and piers");
    let near = |ring: &[[f64; 2]], p: DVec2, reach: f64| inside(ring, p) || (0..ring.len()).any(|n| {
        let (a, b) = (DVec2::from_array(ring[n]), DVec2::from_array(ring[(n + 1) % ring.len()]));
        let d = b - a;
        p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.)) < reach
    });
    let built = laps::parallel::map(&buildings, |n, building| -> Result<(Vec<Value>, Value), String> {
        let ring = &rings[n];
        let edge = (0..ring.len()).map(|n| DVec2::from_array(ring[(n + 1) % ring.len()]) - DVec2::from_array(ring[n])).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap();
        let frame = Frame { origin: DVec2::from_array(ring[0]), along: edge.normalize() };
        let own: Vec<&Sample> = samples.iter().filter(|s| holds(&boxes[n], s.at)).collect();
        let shed = n >= site.buildings.len();
        // The deck round a shed, and the ground round a building.
        let ground = median(own.iter().filter(|s| if shed { s.class != 9 && !near(ring, s.at.truncate(), 1.5) } else { s.class == 2 }).map(|s| s.at.z).collect())?;
        // A shipping container against a wall is no roof of a building: the
        // tall one of ISO 668 is 2.896 m high.
        let lowest = ground + if shed { 2.4 } else { 3. };
        let roof: Vec<DVec3> = own.iter().filter(|s| !matches!(s.class, 2 | 9) && s.single && s.at.z > lowest && near(ring, s.at.truncate(), 1.5)).map(|s| frame.of(s.at.truncate()).extend(s.at.z)).collect();
        let mut parts = stacked_roofs::measure(&roof, ground, &Scale { cell: 0.5, step: 0.35, least: if shed { 5. } else { 14. }, core: 0., tolerance: 0.8 });
        if parts.is_empty() {
            // The map still has a shed that was gone when the survey flew.
            return if shed { Ok((vec![], json!({"way": building.way, "gone": true}))) } else { Err(format!("way {}: no roof", building.way)) };
        }
        // The aircraft doors, of steel sashes from the ground, and the
        // courses of windows in the other walls, one to a storey.
        let doors: Vec<DVec2> = building.doors.iter().map(|d| DVec2::from_angle((90. - d).to_radians())).collect();
        let hangar = !doors.is_empty();
        let faces = |outward: DVec2| doors.iter().any(|d| d.dot(outward) > 0.94);
        let mut shells = ribbons(&parts, &frame, |bottom, t, outward| if bottom <= ground && faces(outward) { vec![[ground + 0.1, t.height(DVec2::ZERO).min(t.top) - 1.2]] } else { vec![] }, 12., [1.6, 1.5]);
        let doors_drawn = shells.len();
        shells.extend(ribbons(&parts, &frame, |bottom, t, outward| {
            if bottom > ground + 0.5 && hangar || faces(outward) { return vec![]; }
            let height = t.top - bottom;
            let storeys = (height / 4.).round().max(1.) as usize;
            let storey = height / storeys as f64;
            if storey < 2.8 { return vec![]; }
            (0..storeys).map(|k| { let z = bottom + k as f64 * storey; [z + 0.32 * storey, z + 0.80 * storey] }).collect()
        }, 5., [1.5, 1.9]));
        let windows = shells.len() - doors_drawn;
        let covered: f64 = parts.iter().map(|t| t.area).sum();
        let roofs: Vec<Value> = parts.iter().map(|t| json!({"top_m": t.top - ground, "area_m2": t.area, "gable": t.gable.is_some()})).collect();
        for t in &mut parts {
            if t.bottom <= ground { t.bottom = ground - 4.; }
        }
        shells.extend(parts.iter().map(|t| t.shell(&frame, 66, building.roof)));
        // The walls' reach along and across the longest of them.
        let span = |axis: usize| parts.iter().flat_map(|t| t.rings.iter().flatten()).map(|p| p[axis]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        let size = [0, 1].map(|axis| { let (a, b) = span(axis); b - a });
        Ok((shells, json!({"way": building.way, "ground_ellipsoid_m": ground, "size_m": size, "area_m2": covered, "shed": shed, "doors": doors_drawn, "windows": windows, "roofs": roofs})))
    }).into_iter().collect::<Result<Vec<_>, _>>()?;
    laps::lap("measured the buildings");
    let mut shells = Vec::new();
    let mut measured = Vec::new();
    for (s, m) in built { shells.extend(s); measured.push(m); }
    let mut decks = Vec::new();
    for (ring, way) in piers.iter().zip(&site.piers) {
        let height = median(samples.iter().filter(|s| s.class != 9 && inside(ring, s.at.truncate())).map(|s| s.at.z).collect())?;
        let at = |z: f64| ring.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>();
        shells.push(json!({"lower": [at(height - 8.)], "upper": [at(height)], "wall": 1, "cap": 1, "outline_tolerance_limit": 0.5}));
        decks.push(json!({"way": way, "deck_ellipsoid_m": height}));
    }
    let ways: Vec<i64> = buildings.iter().map(|b| b.way).collect();
    Ok(json!({"name": site.name, "attribution": site.attribution, "plan": plan, "roofs": [], "shells": shells, "osm_ways": ways, "osm_relations": [], "buildings": measured, "piers": decks}))
}

fn field(site: &Site, map: &Extract, plan: &Plan, geoid18: &std::path::Path, files: &[PathBuf]) -> Result<Value, String> {
    let placed = |rings: &[Vec<[f64; 2]>]| -> Vec<Vec<[f64; 2]>> { rings.iter().map(|r| r.iter().map(|p| flat(plan, p[0], p[1]).to_array()).collect()).collect() };
    let outlines = placed(&site.field.boundary);
    let b = bounds(outlines.iter().flatten().map(|p| DVec2::from_array(*p)), 0.);
    let (lo, hi) = (DVec2::new(b[0], b[1]), DVec2::new(b[2], b[3]));
    let samples = survey(files, plan, b, geoid18, |s| s.class == 2)?;
    laps::lap("read the ground returns of the field");
    let height = median(samples.iter().map(|s| s.at.z).collect())?;
    let lit: Vec<(DVec2, f64)> = samples.iter().map(|s| (s.at.truncate(), s.intensity)).collect();
    // The piers are laid whole: where the terrain's bank under one is
    // higher than its deck, its concrete lies on the bank.
    let piers = site.piers.iter().map(|&way| footprint(map, plan, way)).collect::<Result<Vec<_>, _>>()?;
    let coarse = worn_paint::Raster::new(lo, hi, 0.5, &lit);
    let (w, h) = (coarse.columns, coarse.rows);
    // Pavement sends back less than grass: the threshold lies between the
    // closed runways' own and the grass's, as an airport's does.
    let mut runways = Vec::new();
    for &(way, feet) in &site.field.runways { runways.push((line(map, plan, way)?, feet * 0.3048)); }
    let mut asphalt = Vec::new();
    for (line, width) in &runways {
        for pair in line.windows(2) {
            let d = pair[1] - pair[0];
            let along = d.normalize();
            let mut s = 0.;
            while s < d.length() {
                for side in [-0.3, -0.15, 0.15, 0.3] {
                    if let Some(v) = coarse.index(pair[0] + along * s + along.perp() * side * width).map(|n| coarse.values[n]).filter(|v| !v.is_nan()) { asphalt.push(v); }
                }
                s += 3.;
            }
        }
    }
    let asphalt = median(asphalt)?;
    let around = coarse.around(1., |_| true);
    let covered = |rings: &[Vec<[f64; 2]>]| -> Vec<bool> { laps::parallel::map(&(0..h).collect::<Vec<_>>(), |_, &r| (0..w).map(|c| rings.iter().any(|s| inside(s, coarse.middle(r * w + c)))).collect::<Vec<_>>()).concat() };
    let on_pier = covered(&piers);
    let inside_field: Vec<bool> = covered(&outlines).into_iter().zip(&on_pier).map(|(a, b)| a && !b).collect();
    let grass = quantile(around.iter().zip(&inside_field).filter(|(v, i)| **i && !v.is_nan()).map(|(v, _)| *v).collect(), 0.93)?;
    let threshold = asphalt + 0.5 * (grass - asphalt);
    laps::lap("measured the brightness of asphalt and grass");
    let concrete = covered(&placed(&site.field.concrete));
    let worn = covered(&placed(&site.field.worn));
    let dark: Vec<bool> = (0..w * h).map(|n| inside_field[n] && (around[n] < threshold || (concrete[n] || worn[n]) && !around[n].is_nan())).collect();
    // Gaps of paint and of parked vehicles closed, then what hangs on by
    // less than eight metres let go, and pieces and holes too small to see
    // from the air.
    let grow = |mask: &[bool], k: usize, to: bool| -> Vec<bool> {
        let pass = |mask: &[bool], step: usize, length: usize, lines: usize, next: usize| {
            let mut out = mask.to_vec();
            for l in 0..lines {
                let mut last = [None, None];
                for i in 0..length {
                    for (e, i) in [i, length - 1 - i].into_iter().enumerate() {
                        let n = l * next + i * step;
                        if mask[n] == to { last[e] = Some(i); }
                        if last[e].is_some_and(|j: usize| j.abs_diff(i) <= k) { out[n] = to; }
                    }
                }
            }
            out
        };
        pass(&pass(mask, 1, w, h, w), w, h, w, 1)
    };
    let mask = grow(&grow(&dark, 4, true), 4, false);
    let mut mask = grow(&grow(&mask, 8, false), 8, true);
    for (value, least) in [(true, 1500.), (false, 900.)] {
        let mut seen = vec![false; mask.len()];
        for start in 0..mask.len() {
            if seen[start] || mask[start] != value { continue; }
            seen[start] = true;
            let mut group = vec![start];
            let mut next = 0;
            while next < group.len() {
                let n = group[next];
                next += 1;
                for m in [(n % w > 0).then(|| n - 1), (n % w + 1 < w).then(|| n + 1), (n >= w).then(|| n - w), (n + w < mask.len()).then(|| n + w)].into_iter().flatten() {
                    if !seen[m] && mask[m] == value { seen[m] = true; group.push(m); }
                }
            }
            if (group.len() as f64) * 0.25 < least { for n in group { mask[n] = !value; } }
        }
    }
    laps::lap("told the pavement from the grass");
    let mut areas: Vec<(u8, Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>)> = Vec::new();
    for (kind, of) in [(pavement::kind::ASPHALT, false), (pavement::kind::CONCRETE, true)] {
        let mut rings: Vec<Vec<[f64; 2]>> = borders(w, h, |c, r| {
            let n = r as usize * w + c as usize;
            c >= 0 && r >= 0 && c < w as i64 && r < h as i64 && mask[n] && concrete[n] == of
        }).into_iter().map(|ring| {
            let corner = |(c, r): (i64, i64)| lo + DVec2::new(c as f64, r as f64) * 0.5;
            let points: Vec<DVec2> = (0..ring.len()).map(|n| (corner(ring[n]) + corner(ring[(n + 1) % ring.len()])) / 2.).collect();
            simplified(&points, 1.0).into_iter().map(|p| p.to_array()).collect()
        }).filter(|r: &Vec<_>| r.len() >= 3 && pavement::twice_area(r).abs() > 60.).collect();
        rings.sort_by(|a, b| pavement::twice_area(b).total_cmp(&pavement::twice_area(a)));
        let first = areas.len();
        for ring in rings {
            if pavement::twice_area(&ring) > 0. { areas.push((kind, ring, vec![])); }
            else if let Some(owner) = areas[first..].iter_mut().rev().find(|a| inside(&a.1, DVec2::from_array(ring[0]))) { owner.2.push(ring); }
        }
    }
    areas.extend(piers.into_iter().map(|p| (pavement::kind::CONCRETE, p, vec![])));
    laps::lap("traced the pavement");
    // The paint: brighter than the pavement within three metres.
    let fine = worn_paint::Raster::new(lo, hi, 0.4, &lit);
    let paved = |p: DVec2| coarse.index(p).is_some_and(|n| mask[n]);
    let on: Vec<bool> = laps::parallel::map(&(0..fine.rows).collect::<Vec<_>>(), |_, &r| (0..fine.columns).map(|c| paved(fine.middle(r * fine.columns + c))).collect::<Vec<_>>()).concat();
    let beside = fine.around(3., |n| on[n]);
    // A block too wide for that is far brighter than grass.
    let bright: Vec<bool> = (0..on.len()).map(|n| on[n] && (fine.values[n] > beside[n] + 0.4 * (grass - asphalt) || fine.values[n] > asphalt + 1.9 * (grass - asphalt))).collect();
    let found = worn_paint::strokes(&fine, &bright, &worn_paint::Limits { least: 1.6, widest: 30. });
    laps::lap("found the paint");
    // The edge of the grass is bright too.
    let middle_of = |p: DVec2| (0..8).all(|n| paved(p + DVec2::from_angle(n as f64 * std::f64::consts::FRAC_PI_4) * 3.));
    let marks: Vec<Value> = found.iter().filter(|s| s.half.x > 1.2 && middle_of(s.middle)).filter_map(|s| {
        // Runway paint is white, and the rest of a field's yellow (UFC
        // 3-260-04, "Airfield and Heliport Marking").
        let runway = runways.iter().any(|(line, width)| line.windows(2).any(|p| {
            let d = p[1] - p[0];
            s.middle.distance(p[0] + d * ((s.middle - p[0]).dot(d) / d.length_squared()).clamp(0., 1.)) < width / 2. + 1.
        }));
        // Off the runways only a line is told from a patch.
        (runway || s.half.x > 5. * s.half.y && s.half.y < 1.).then(|| json!({"kind": if runway { pavement::kind::WHITE } else { pavement::kind::YELLOW }, "corners": s.corners().map(|p| p.to_array())}))
    }).collect();
    eprintln!("asphalt {asphalt:.0}, grass {grass:.0}, {} areas, {} corners, {} marks", areas.len(), areas.iter().map(|a| a.1.len() + a.2.iter().map(Vec::len).sum::<usize>()).sum::<usize>(), marks.len());
    let areas: Vec<Value> = areas.into_iter().map(|(kind, outline, holes)| json!({"kind": kind, "outline": outline, "holes": holes})).collect();
    Ok(json!({"plan": plan, "height": landmark::plan::height_of(plan.position(DVec3::Z * height)), "areas": areas, "marks": marks}))
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let read = |p: &PathBuf| fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let site: Site = serde_json::from_str(&read(&args.site)?).map_err(|e| e.to_string())?;
    let map = Extract::from_json(&read(&args.map)?)?;
    let made = match &args.of {
        Of::Base { lidar } => {
            let plan = Plan::at(Geodetic::from_degrees(site.origin[0], site.origin[1], 0.));
            base(&site, &map, &plan, &args.geoid18, lidar)?
        }
        Of::Hornet { lidar } => {
            let ship = &site.hornet;
            let plan = Plan::at(Geodetic::from_degrees(ship.middle[0], ship.middle[1], 0.));
            let frame = Frame { origin: DVec2::ZERO, along: DVec2::from_angle((90. - ship.bearing).to_radians()) };
            let samples = survey(lidar, &plan, [-175., -75., 175., 75.], &args.geoid18, |_| true)?;
            laps::lap("read the returns of the ship");
            let (shells, measured) = hornet::measure(&samples, frame, &ship.paint)?;
            json!({"name": ship.name, "attribution": site.attribution, "plan": plan, "roofs": [], "shells": shells, "osm_ways": [ship.way], "osm_relations": [], "ship": measured})
        }
        Of::Field { lidar } => {
            let plan = Plan::at(Geodetic::from_degrees(site.origin[0], site.origin[1], 0.));
            field(&site, &map, &plan, &args.geoid18, lidar)?
        }
    };
    fs::write(&args.out, serde_json::to_vec(&made).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", args.out.display()))
}
