//! Measure the transit sheds and rail-mounted cargo cranes in a mapped terminal.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{airport::inside, osm::Extract, pavement, plan::Plan};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    terminal: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    pavement: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
#[derive(Deserialize)]
struct Terminal {
    name: String,
    attribution: String,
    apron: i64,
    apron_boundary: Vec<i64>,
    sheds: Vec<i64>,
    cranes: Vec<CraneSeed>,
}
#[derive(Deserialize)]
struct CraneSeed {
    lat: f64,
    lon: f64,
    inland_sign: f64,
    outreach_ft: f64,
    clear_lift_ft: f64,
    pale: bool,
}

fn quantile(mut values: Vec<f64>, q: f64) -> Result<f64, String> {
    if values.is_empty() {
        return Err("missing survey returns in measurement band".into());
    }
    let i = ((values.len() - 1) as f64 * q).round() as usize;
    values.select_nth_unstable_by(i, f64::total_cmp);
    Ok(values[i])
}
fn median(v: Vec<f64>) -> Result<f64, String> {
    quantile(v, 0.5)
}
fn limits(v: Vec<f64>) -> Result<[f64; 2], String> {
    Ok([quantile(v.clone(), 0.01)?, quantile(v, 0.99)?])
}
fn polygon(map: &Extract, plan: Plan, id: i64) -> Result<Vec<[f64; 2]>, String> {
    let mut line = map
        .line(map.way(id).ok_or_else(|| format!("missing way {id}"))?)
        .ok_or("incomplete way")?;
    if line.len() < 4 || line.first() != line.last() {
        return Err("expected a closed footprint".into());
    }
    line.pop();
    let mut pts: Vec<_> = line
        .iter()
        .map(|&(x, y)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(x, y, 0.)))
                .truncate()
                .to_array()
        })
        .collect();
    if pavement::twice_area(&pts) < 0. {
        pts.reverse();
    }
    Ok(pts)
}
fn long_axis(ring: &[[f64; 2]]) -> DVec2 {
    let mut edges = (0..ring.len())
        .map(|i| DVec2::from_array(ring[(i + 1) % ring.len()]) - DVec2::from_array(ring[i]));
    let mut axis = edges.next().unwrap();
    for e in edges {
        if e.length_squared() > axis.length_squared() {
            axis = e;
        }
    }
    if axis.x < 0. {
        axis = -axis;
    }
    axis.normalize()
}
fn shed(points: &[DVec3], ring: &[[f64; 2]], base: f64) -> Result<Value, String> {
    let axis = long_axis(ring);
    let side = DVec2::new(axis.y, -axis.x);
    let ends = |direction: DVec2| {
        ring.iter()
            .map(|p| DVec2::from_array(*p).dot(direction))
            .fold([f64::INFINITY, f64::NEG_INFINITY], |a, x| {
                [a[0].min(x), a[1].max(x)]
            })
    };
    let [lo, hi] = ends(side);
    let [start, end] = ends(axis);
    let roof: Vec<_> = points
        .iter()
        .filter(|p| inside(ring, p.truncate()) && p.z > base)
        .collect();
    let n = ((hi - lo) / 2.).ceil() as usize;
    let mut columns = vec![Vec::new(); n];
    for p in roof {
        let x = p.truncate().dot(side);
        let col = ((x - lo) / (hi - lo) * n as f64) as usize;
        columns[col.min(n - 1)].push(p.z);
    }
    let mut section = Vec::new();
    for (i, col) in columns.into_iter().enumerate() {
        section.push([
            (i as f64 + 0.5) * (hi - lo) / n as f64 - (hi - lo) / 2.,
            median(col)? - base,
        ]);
    }
    section.insert(0, [-(hi - lo) / 2., section[0][1]]);
    section.push([(hi - lo) / 2., section.last().unwrap()[1]]);
    let end_positions=[start,end].map(|t|(axis*t+side*(lo+hi)/2.).to_array());
    Ok(
        json!({"base":base,"ends":end_positions,"roof_surface":"roofing","section":section}),
    )
}

fn crane(
    points: &[DVec3],
    centre: DVec2,
    across: DVec2,
    inland: DVec2,
    base: f64,
    seed: &CraneSeed,
    neighbors: &[DVec2],
) -> Result<Value, String> {
    let outreach = seed.outreach_ft * 0.3048;
    let clear = seed.clear_lift_ft * 0.3048;
    let mut samples = Vec::new();
    for p in points {
        let delta = p.truncate() - centre;
        let x = delta.dot(across);
        let y = delta.dot(inland);
        if x.abs() > outreach / 2. || y.abs() > outreach || p.z - base < clear / 4. {
            continue;
        }
        if neighbors
            .iter()
            .any(|q| p.truncate().distance_squared(*q) < delta.length_squared())
        {
            continue;
        }
        samples.push(DVec3::new(x, y, p.z - base));
    }
    let band = |lo: f64, hi: f64| {
        samples
            .iter()
            .copied()
            .filter(|p| (lo..hi).contains(&p.z))
            .collect::<Vec<_>>()
    };
    let top = quantile(samples.iter().map(|p| p.z).collect(), 0.999)?;
    let overhead = band(top - 2., top + 1.);
    let tip = [
        median(overhead.iter().map(|p| p.x).collect())?,
        median(overhead.iter().map(|p| p.y).collect())?,
        top,
    ];
    let x = limits(overhead.iter().map(|p| p.x).collect())?;
    let boom_width = x[1] - x[0];
    let torso = band(clear / 2., clear * 0.8);
    let extent = |points: &[DVec3], ax: usize| limits(points.iter().map(|p| p[ax]).collect());
    let columns = |ax: usize| -> Result<[f64; 2], String> {
        let range = extent(&torso, ax)?;
        let mid = (range[0] + range[1]) / 2.;
        Ok([
            median(
                torso
                    .iter()
                    .filter(|p| p[ax] < mid)
                    .map(|p| p[ax])
                    .collect(),
            )?,
            median(
                torso
                    .iter()
                    .filter(|p| p[ax] >= mid)
                    .map(|p| p[ax])
                    .collect(),
            )?,
        ])
    };
    let legs = columns(0)?;
    let rails = columns(1)?;
    let mut levels = std::collections::BTreeMap::<i32, usize>::new();
    for p in band(clear, clear * 1.6) {
        *levels.entry(p.z.floor() as i32).or_default() += 1;
    }
    let peak = levels
        .iter()
        .max_by_key(|(_, count)| *count)
        .ok_or("no machinery deck")?
        .0;
    let machinery = band(*peak as f64 - 0.5, *peak as f64 + 1.5);
    let deck_points = band(clear * 0.9, *peak as f64);
    let deck = extent(&deck_points, 1)?;
    let deck_z = median(deck_points.iter().map(|p| p.z).collect())?;
    let house_z = median(machinery.iter().map(|p| p.z).collect())?;
    let house_x = extent(&machinery, 0)?;
    let house_y = extent(&machinery, 1)?;
    let low = band(clear * 0.4, clear * 0.55);
    let leg_width = median(
        [0, 1]
            .iter()
            .filter_map(|&i| {
                let half: Vec<_> = low
                    .iter()
                    .filter(|p| (p.x - legs[i]).abs() < (legs[1] - legs[0]) / 4.)
                    .map(|p| p.x)
                    .collect();
                limits(half).ok().map(|v| v[1] - v[0])
            })
            .collect(),
    )?;
    let mast_z = quantile(
        samples
            .iter()
            .filter(|p| p.y > rails[0] + boom_width && p.y < rails[1])
            .map(|p| p.z)
            .collect(),
        0.99,
    )?;
    Ok(
        json!({"centre":centre.to_array(),"across":across.to_array(),"inland":inland.to_array(),"ground":base,"rails":rails,"legs":legs,"leg_width":leg_width,"deck_z":deck_z,"deck":deck,"deck_depth":house_z-deck_z,"boom_tip":tip,"boom_width":boom_width,"mast_z":mast_z,"house":[[house_x[0],house_y[0],deck_z],[house_x[1],house_y[1],house_z]],"outreach":outreach,"pale":seed.pale}),
    )
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let read = |p: &PathBuf| fs::read_to_string(p).map_err(|e| e.to_string());
    let data: Terminal = serde_json::from_str(&read(&args.terminal)?).map_err(|e| e.to_string())?;
    let map = Extract::from_json(&read(&args.map)?)?;
    let corners = map
        .line(map.way(data.apron).ok_or("missing apron")?)
        .ok_or("incomplete apron")?;
    let origin = corners
        .iter()
        .map(|&(lat, lon)| DVec2::new(lat, lon))
        .sum::<DVec2>()
        / corners.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(origin.x, origin.y, 0.));
    let apron = polygon(&map, plan, data.apron)?;
    // Follow the surveyed port's quay outline on the water side and
    // the mapped staging yard and shed limits on the land side.
    let mut boundary: Vec<[f64; 2]> = data
        .apron_boundary
        .iter()
        .map(|&id| {
            let n = map
                .node(id)
                .ok_or_else(|| format!("missing apron boundary node {id}"))?;
            Ok::<_, String>(
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(n.lat, n.lon, 0.)))
                    .truncate()
                    .to_array(),
            )
        })
        .collect::<Result<_, _>>()?;
    if boundary.len() < 3 {
        return Err("apron requires a closed boundary".into());
    }
    if pavement::twice_area(&boundary) < 0. {
        boundary.reverse();
    }
    let sheds = data
        .sheds
        .iter()
        .map(|&id| polygon(&map, plan, id))
        .collect::<Result<Vec<_>, _>>()?;
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = -lo;
    for p in sheds.iter().flatten().chain(&apron) {
        lo = lo.min((*p).into());
        hi = hi.max((*p).into());
    }
    let margin = data
        .cranes
        .iter()
        .map(|c| c.outreach_ft * 0.3048)
        .fold(0., f64::max);
    let survey = lidar::within(
        &args.lidar,
        &plan,
        [lo.x - margin, lo.y - margin, hi.x + margin, hi.y + margin],
        &args.geoid18,
    )?;
    if survey.adjustment != datum::Nad83::Adjustment2011 {
        return Err("terminal lidar must be NAD83(2011)".into());
    }
    let mut ground = Vec::new();
    let mut structures = Vec::new();
    for r in survey.returns {
        let p = plan.of(geodesy::to_ecef(Geodetic {
            lat: r.lat,
            lon: r.lon,
            height: r.height,
        }));
        if r.class == 2 && inside(&apron, p.truncate()) {
            ground.push(p.z);
        } else if !matches!(r.class, 2 | 7 | 9 | 18) {
            structures.push(p);
        }
    }
    let base = median(ground)?;
    laps::lap("read terminal ground and structure returns");
    let parts = laps::parallel::map(&sheds, |_, s| shed(&structures, s, base))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let across = long_axis(&sheds[0]);
    let normal = DVec2::new(-across.y, across.x);
    let centres: Vec<_> = data
        .cranes
        .iter()
        .map(|c| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(c.lat, c.lon, 0.)))
                .truncate()
        })
        .collect();
    let cranes = laps::parallel::map(&data.cranes, |i, c| {
        crane(
            &structures,
            centres[i],
            across,
            normal * c.inland_sign,
            base,
            c,
            &centres,
        )
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("measure transit sheds and gantries");
    let write = |p: &PathBuf, v: Value| {
        fs::write(p, serde_json::to_vec(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    };
    write(
        &args.out,
        json!({"name":data.name,"osm_ways":data.sheds,"osm_relations":[],"plan":plan,"attribution":data.attribution,"map_credit":map.attribution,"parts":parts,"cranes":cranes}),
    )?;
    write(
        &args.pavement,
        json!({"plan":plan,"height":landmark::plan::height_of(plan.position(DVec3::Z*base)),"areas":[{"kind":pavement::kind::ASPHALT,"outline":boundary,"holes":[]}],"marks":[]}),
    )
}
