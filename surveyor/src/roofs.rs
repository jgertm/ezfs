//! Survey a roof in two-metre cells of the local tangent plane. Separate
//! vegetation from the solid roof so a garden does not become a raised slab.
mod campus;
mod datum;
mod lidar;
mod meta;
mod skylights;

use clap::{Parser, ValueEnum};
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{
    osm::Extract,
    plan::{Plan, inside},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Clone, Copy, ValueEnum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Facets,
    Googleplex,
    Dragonscale,
    Terraces,
    Park,
    Classic,
    Tower,
    Garage,
    Membrane,
    Intake,
    MetalShell,
}

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    name: String,
    #[arg(long)]
    attribution: String,
    #[arg(long, value_delimiter = ',', required = true)]
    way: Vec<i64>,
    #[arg(long, value_delimiter = ',')]
    garden: Vec<i64>,
    /// One surface kind for all ways, or one for each way in order.
    #[arg(long, value_enum, value_delimiter = ',', required = true)]
    kind: Vec<Kind>,
    /// Clear exterior width and height in metres, and number of vertical vanes.
    #[arg(long, num_args = 3)]
    inlet: Vec<f64>,
    /// Architectural grid pitch or maximum roof sampling interval, metres.
    #[arg(long)]
    pitch: f64,
    #[arg(long, value_delimiter = ',')]
    seats: Vec<i64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    meta_lights: Option<PathBuf>,
    #[arg(long)]
    path_lights: Option<PathBuf>,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
fn ring(map: &Extract, id: i64) -> Result<Vec<(f64, f64)>, String> {
    let mut p = map
        .way(id)
        .and_then(|w| map.line(w))
        .ok_or_else(|| format!("missing way {id}"))?;
    if p.len() < 4 || p.pop() != p.first().copied() {
        return Err(format!("open way {id}"));
    }
    Ok(p)
}
fn quantile(v: &mut [f64], q: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let k = ((v.len() - 1) as f64 * q).round() as usize;
    Some(*v.select_nth_unstable_by(k, f64::total_cmp).1)
}
const CELL: f64 = 2.;
#[derive(Default)]
struct Samples {
    roof: Vec<f64>,
    leaves: Vec<f64>,
    steel: Vec<f64>,
}
fn measure(a: &Args, plan: Plan, map: &Extract, index: usize) -> Result<Value, String> {
    let id = a.way[index];
    let kind = a.kind[if a.kind.len() == 1 { 0 } else { index }];
    let outline = |id| -> Result<Vec<[f64; 2]>, String> {
        Ok(ring(map, id)?
            .into_iter()
            .map(|(lat, lon)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
                    .to_array()
            })
            .collect())
    };
    let boundary = outline(id)?;
    let garden = a
        .garden
        .get(index)
        .copied()
        .map(outline)
        .transpose()?
        .unwrap_or_default();
    let lo = boundary
        .iter()
        .copied()
        .map(DVec2::from_array)
        .reduce(DVec2::min)
        .unwrap();
    let seats = a
        .seats
        .iter()
        .map(|&id| outline(id))
        .collect::<Result<Vec<_>, _>>()?;
    let lo = seats
        .iter()
        .flatten()
        .fold(lo, |b, p| b.min(DVec2::from_array(*p)));
    let hi = boundary
        .iter()
        .copied()
        .map(DVec2::from_array)
        .reduce(DVec2::max)
        .unwrap();
    let hi = seats
        .iter()
        .flatten()
        .fold(hi, |b, p| b.max(DVec2::from_array(*p)));
    let cloud = lidar::within(
        &a.lidar,
        &plan,
        [lo.x - 8., lo.y - 8., hi.x + 8., hi.y + 8.],
        &a.geoid18,
    )?;
    if cloud.adjustment != datum::Nad83::Adjustment2011 {
        return Err(format!("unsupported survey datum {}", cloud.crs));
    }
    let mut reflectance = skylights::Raster::default();
    let mut seat_returns = vec![Vec::new(); seats.len()];
    let mut collar_returns = Vec::new();
    let mut ground = vec![];
    let mut cells = BTreeMap::<(i32, i32), Samples>::new();
    for r in cloud.returns {
        let p = plan.of(geodesy::to_ecef(Geodetic {
            lat: r.lat,
            lon: r.lon,
            height: r.height,
        }));
        if r.class == 2 {
            for (i, ring) in seats.iter().enumerate() {
                if inside(ring, p.truncate()) {
                    seat_returns[i].push(p);
                }
            }
            ground.push(p.z);
            continue;
        }
        if matches!(kind, Kind::Membrane) && matches!(r.class, 1 | 6 | 15) {
            collar_returns.push(p);
        }
        let key = ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32);
        if matches!(kind, Kind::Facets) && r.class == 6 {
            reflectance.add(p.truncate(), r.intensity);
        }
        let cell = cells.entry(key).or_default();
        match r.class {
            6 => cell.roof.push(p.z),
            15 if matches!(kind, Kind::Intake | Kind::MetalShell) => cell.roof.push(p.z),
            15 if matches!(kind, Kind::Membrane) => cell.steel.push(p.z),
            5 if matches!(kind, Kind::Park | Kind::Terraces) => cell.leaves.push(p.z),
            _ => (),
        }
    }
    let base = quantile(&mut ground, 0.5).ok_or("no measured grade")?;
    let mut surface = vec![];
    let mut canopy = vec![];
    let mut steel = vec![];
    for ((x, y), mut c) in cells {
        let xy = (DVec2::new(x as f64, y as f64) + 0.5) * CELL;
        if !inside(&boundary, xy) {
            continue;
        }
        if let Some(h) = quantile(&mut c.roof, 0.75) {
            surface.push(json!([x, y, (h * 100.).round() as i32]));
        }
        if (matches!(kind, Kind::Terraces) || inside(&garden, xy)) && c.leaves.len() >= 3 {
            canopy.push((xy, quantile(&mut c.leaves, 0.9).unwrap()));
        }
        if let Some(h) = quantile(&mut c.steel, 0.95) {
            steel.push((xy, h));
        }
    }
    if surface.len() < 12 {
        return Err(format!("insufficient roof data on {id}"));
    }
    // Local maxima in the pole class sit above the two suspension points.
    // The survey resolves each mast's crown independently of the fabric.
    steel.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut poles: Vec<(DVec2, f64)> = vec![];
    for (p, z) in steel {
        if poles.iter().all(|(q, _)| p.distance(*q) > 10.) {
            poles.push((p, z));
        }
    }
    let windows = if matches!(kind, Kind::Facets) {
        reflectance.windows(&boundary)
    } else {
        vec![]
    };
    // A radial section through each upper mast gives the visible collar
    // and thin finial above the fabric. Two-metre horizontal slices match
    // the roof survey grid, and each section uses the 80th percentile radius.
    let collars = poles
        .iter()
        .map(|&(p, _)| {
            let near: Vec<_> = collar_returns
                .iter()
                .filter(|v| v.truncate().distance(p) < 6.)
                .collect();
            let mut highest: Vec<_> = near.iter().map(|v| v.z).collect();
            let top = quantile(&mut highest, 0.999).ok_or("missing measured mast tip")?;
            let crest: Vec<_> = near.iter().filter(|v| v.z > top - 2.).collect();
            let centre = crest.iter().map(|v| v.truncate()).sum::<DVec2>() / crest.len() as f64;
            let mut profile = vec![];
            for slice in (0..8).rev() {
                let z = top - slice as f64 * CELL;
                let mut radii = near
                    .iter()
                    .filter(|v| (v.z - z).abs() <= 1.)
                    .map(|v| v.truncate().distance(centre))
                    .collect::<Vec<_>>();
                if let Some(radius) = quantile(&mut radii, 0.8) {
                    profile.push([z, radius]);
                }
            }
            Ok::<_, String>((centre, profile))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let seating = seats
        .iter()
        .zip(seat_returns)
        .map(|(ring, cloud)| {
            if cloud.len() < 3 {
                return Err("insufficient ground returns on bleachers".to_string());
            }
            let c = cloud.iter().copied().sum::<glam::DVec3>() / cloud.len() as f64;
            let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0., 0., 0., 0., 0.);
            for v in cloud {
                let q = v - c;
                xx += q.x * q.x;
                xy += q.x * q.y;
                yy += q.y * q.y;
                xz += q.x * q.z;
                yz += q.y * q.z;
            }
            let det = xx * yy - xy * xy;
            if det <= 0. {
                return Err("degenerate seating plane".into());
            }
            let grad = DVec2::new(yy * xz - xy * yz, xx * yz - xy * xz) / det;
            Ok((ring, grad, c.z - grad.dot(c.truncate())))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut solar = vec![];
    let mut solar_ways = vec![];
    if matches!(kind, Kind::Park | Kind::Googleplex) {
        for w in &map.ways {
            if w.tags.get("generator:source").is_some_and(|t| t == "solar")
                && w.nodes.first() == w.nodes.last()
            {
                let panel = outline(w.id)?;
                if panel
                    .iter()
                    .all(|p| inside(&boundary, DVec2::from_array(*p)))
                {
                    solar_ways.push(w.id);
                    solar.push(panel);
                }
            }
        }
    }
    let park_area = building::shape::signed_area2(&garden).abs() * 0.5;
    let area = building::shape::signed_area2(&boundary).abs() * 0.5;
    Ok(
        json!({"way":id,"storeys":map.way(id).and_then(|w|w.tags.get("building:levels")).and_then(|n|n.parse::<u8>().ok()),"outline":boundary,"garden":garden,"area":area,"park_area":park_area,
        "base":base,"pitch":a.pitch,"kind":kind,"cell":CELL,"surface":surface,
        "solar":solar,"solar_ways":solar_ways,"inlet":a.inlet,"windows":windows,"canopy":canopy,"collars":collars,"seating":seating}),
    )
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    if !a.pitch.is_finite()
        || a.pitch <= 0.
        || (a.kind.len() != 1 && a.kind.len() != a.way.len())
        || a.garden.len() > a.way.len()
        || (a.meta_lights.is_none() && !a.garden.is_empty() && a.garden.len() != a.way.len())
    {
        return Err("invalid pitch or unmatched roof gardens".into());
    }
    if a.meta_lights.is_some()
        && (!a
            .way
            .starts_with(&[385196106, 601936948, 744433471, 744433472, 149388080])
            || a.garden.len() != 2)
    {
        return Err("the Meta site needs MPK 20, 21, 22, the garage and MPK 10 in order".into());
    }
    if a.kind.iter().any(|kind| matches!(kind, Kind::Intake))
        && (a.inlet.len() != 3
            || a.inlet.iter().any(|v| !v.is_finite() || *v <= 0.)
            || a.inlet[2].fract() != 0.)
    {
        return Err("inlet needs a positive width, height and integer vane count".into());
    }
    let m = Extract::from_json(&fs::read_to_string(&a.map).map_err(|e| e.to_string())?)?;
    let points = ring(&m, a.way[0])?;
    let c = points
        .iter()
        .map(|&(lat, lon)| DVec2::new(lat, lon))
        .sum::<DVec2>()
        / points.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(c.x, c.y, 0.));
    let roofs = laps::parallel::map(&a.way, |i, _| measure(&a, plan, &m, i))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    laps::lap("measure roof and vegetation cells");
    let mut owned = a.way.clone();
    if let Some(file) = &a.path_lights {
        campus::lamps(&a, &m, plan, &roofs, file)?;
    }
    let courtyard = if matches!(a.kind[0], Kind::Googleplex) {
        owned.extend([24443262, 189864547]);
        Some(campus::courtyard(&m, plan)?)
    } else {
        None
    };
    // OSM 1205387202 fills the gap between the three Bay View roofs.
    // Only 13% of its cells have class 6 returns on 10539788. Keep the
    // open plaza instead of a fourth building across the full area.
    if a.way.contains(&821621412) {
        owned.push(1205387202);
    }
    owned.extend(&a.seats);
    owned.extend(&a.garden);
    for roof in &roofs {
        owned.extend(
            roof["solar_ways"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64),
        );
    }
    let campus = if let Some(path) = &a.meta_lights {
        Some(meta::site(&a, plan, &m, &roofs, &mut owned, path)?)
    } else {
        None
    };
    fs::write(
        a.out,
        json!({"name":a.name,"plan":plan,"attribution":[m.attribution,a.attribution],
        "shadow_level":campus.as_ref().map(|_|2),"campus":campus,"courtyard":courtyard,"osm_ways":owned,"osm_relations":[],"roofs":roofs})
        .to_string(),
    )
    .map_err(|e| e.to_string())
}
