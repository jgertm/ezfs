//! Fit the exterior of a three-legged broadcast tower from horizontal lidar slices.
//! The bends, platform levels, overhangs and separate tips come from the cloud.
mod datum;
mod lidar;
mod local_cloud;
mod nadcon;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{
    osm::{Extract, Kind},
    plan::Plan,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    site: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    positions: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
#[derive(Deserialize)]
struct Site {
    name: String,
    platforms: usize,
    paint: [String; 2],
    obstacle: String,
    leg_lights_ft: Vec<f64>,
    outrigger_lights_ft: f64,
}
fn q(v: impl Iterator<Item = f64>, f: f64) -> Result<f64, String> {
    let mut a: Vec<_> = v.collect();
    if a.is_empty() {
        return Err("no returns in tower measurement".into());
    }
    let i = ((a.len() - 1) as f64 * f).round() as usize;
    Ok(*a.select_nth_unstable_by(i, f64::total_cmp).1)
}
fn centre(p: &[DVec3]) -> Result<DVec2, String> {
    Ok(DVec2::new(
        q(p.iter().map(|p| p.x), 0.5)?,
        q(p.iter().map(|p| p.y), 0.5)?,
    ))
}
// Three separated clusters of returns at the crown, including unequal tips.
fn tips(points: &[DVec3]) -> Result<[DVec3; 3], String> {
    let top = q(points.iter().map(|p| p.z), 1.)?;
    let mut heads: Vec<Vec<DVec3>> = Vec::new();
    for &p in points.iter().filter(|p| p.z >= top - 5.) {
        if let Some(group) = heads
            .iter_mut()
            .find(|g| g[0].truncate().distance(p.truncate()) < 5.)
        {
            group.push(p)
        } else {
            heads.push(vec![p]);
        }
    }
    let mut result = Vec::new();
    for group in heads {
        result.push(centre(&group)?.extend(q(group.iter().map(|p| p.z), 1.)?));
    }
    result
        .try_into()
        .map_err(|v: Vec<_>| format!("expected three distinct antenna tips, found {}", v.len()))
}
// Theil–Sen fits a straight leg through partially occluded horizontal sections.
fn line(samples: &[(f64, f64)]) -> Result<(f64, f64), String> {
    let slope = q(
        samples.iter().enumerate().flat_map(|(i, &(h, r))| {
            samples[i + 1..]
                .iter()
                .map(move |&(k, s)| (s - r) / (k - h))
        }),
        0.5,
    )?;
    Ok((slope, q(samples.iter().map(|&(z, r)| r - z * slope), 0.5)?))
}
struct Leg {
    stations: [DVec3; 4],
    widths: Vec<f64>,
    antenna_width: f64,
}
fn fit_leg(
    points: &[DVec3],
    ground: &[DVec3],
    c: DVec2,
    tip: DVec3,
    z0: f64,
    levels: &[f64],
) -> Result<Leg, String> {
    let delta = tip.truncate() - c;
    let axis = delta.normalize();
    let radius = delta.length();
    let side = axis.perp();
    let mut rows = BTreeMap::<i32, Vec<DVec2>>::new();
    let mut head = Vec::new();
    let deck = *levels.last().unwrap();
    for p in points {
        let v = p.truncate() - c;
        let r = v.dot(axis);
        if v.dot(side).abs() > 2.5 || !(0.37 * radius..1.65 * radius).contains(&r) {
            continue;
        }
        if p.z > deck + 8. && p.z < tip.z - 2. {
            head.push(v.dot(side));
        }
        if p.z < z0 + (levels[0] - z0) * 0.6
            || p.z > deck
            || levels.iter().any(|&z| (p.z - z).abs() < 5.)
        {
            continue;
        }
        rows.entry(((p.z - z0) / 4.).floor() as i32)
            .or_default()
            .push(DVec2::new(r, v.dot(side)));
    }
    let mut samples = Vec::new();
    let mut widths = Vec::new();
    for (k, ps) in rows.into_iter().filter(|(_, p)| p.len() >= 4) {
        samples.push((z0 + (k as f64 + 0.5) * 4., q(ps.iter().map(|p| p.x), 0.5)?));
        widths.push(q(ps.iter().map(|p| p.x), 0.95)? - q(ps.iter().map(|p| p.x), 0.05)?);
    }
    let mut best = None;
    for &z in &levels[1..levels.len() - 1] {
        let i = samples.partition_point(|&(h, _)| h < z);
        if i < 3 || samples.len() - i < 3 {
            continue;
        }
        let (a, b) = line(&samples[..i])?;
        let (d, e) = line(&samples[i..])?;
        if a >= 0. || d <= 0. {
            continue;
        }
        let bend = (e - b) / (a - d);
        if (bend - z).abs() > 12. {
            continue;
        }
        let err = q(
            samples
                .iter()
                .map(|&(h, r)| (r - if h < bend { a * h + b } else { d * h + e }).abs()),
            0.5,
        )?;
        if best.is_none_or(|(old, _, _, _)| err < old) {
            best = Some((err, a, b, bend));
        }
    }
    let (_, slope, intercept, knee) = best.ok_or("no converging then diverging leg fit")?;
    let xy = |z| c + axis * (slope * z + intercept);
    let foot = q(
        ground
            .iter()
            .filter(|p| p.truncate().distance(xy(z0)) < 5.)
            .map(|p| p.z),
        0.5,
    )?;
    let stations = [
        xy(foot).extend(foot),
        xy(knee).extend(knee),
        tip.truncate().extend(deck),
        tip,
    ];
    let antenna_width = q(head.iter().copied(), 0.95)? - q(head.iter().copied(), 0.05)?;
    Ok(Leg {
        stations,
        widths,
        antenna_width,
    })
}
fn station(l: &[DVec3; 4], z: f64) -> DVec3 {
    let i = if z <= l[1].z {
        0
    } else if z <= l[2].z {
        1
    } else {
        2
    };
    l[i].lerp(l[i + 1], (z - l[i].z) / (l[i + 1].z - l[i].z))
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let s: Site = serde_json::from_slice(&fs::read(a.site).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    // An OSM building relation links the outline and the exterior parts.
    // Only these members belong to the landmark. Nearby buildings stay regional.
    let building = map
        .relations
        .iter()
        .find(|r| {
            r.tags.get("name") == Some(&s.name)
                && r.tags.get("type").is_some_and(|t| t == "building")
        })
        .ok_or("missing mapped tower building relation")?;
    let mut ways = BTreeSet::new();
    let mut relations = BTreeSet::from([building.id]);
    let mut outline = None;
    let mut bands = BTreeMap::new();
    for member in &building.members {
        match member.kind {
            Kind::Relation => {
                let ring = map
                    .relations
                    .iter()
                    .find(|r| r.id == member.id)
                    .ok_or("missing mapped tower part")?;
                relations.insert(ring.id);
                for edge in &ring.members {
                    if edge.kind != Kind::Way {
                        return Err("expected a tower ring way".into());
                    }
                    ways.insert(edge.id);
                    if member.role == "outline" && edge.role == "outer" {
                        outline = map.way(edge.id);
                    }
                }
            }
            Kind::Way => {
                ways.insert(member.id);
                let way = map.way(member.id).ok_or("missing tower part way")?;
                if let Some(paint) = way.tags.get("building:colour") {
                    let z: u32 = way
                        .tags
                        .get("min_height")
                        .ok_or("missing band elevation")?
                        .parse()
                        .map_err(|_| "invalid tower band elevation")?;
                    let material = s
                        .paint
                        .iter()
                        .position(|p| p == paint)
                        .ok_or("unknown tower paint")?;
                    if bands.insert(z, material).is_some_and(|m| m != material) {
                        return Err("inconsistent paint between legs".into());
                    }
                }
            }
            Kind::Node => {}
        }
    }
    let mut xy = map
        .line(outline.ok_or("missing tower outline")?)
        .ok_or("incomplete tower outline")?;
    if xy.len() < 4 || xy.pop() != xy.first().copied() {
        return Err("expected a closed tower outline".into());
    }
    let ll = xy
        .iter()
        .map(|&(lat, lon)| DVec2::new(lat, lon))
        .sum::<DVec2>()
        / xy.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(ll.x, ll.y, 0.));
    let reach = xy
        .iter()
        .map(|&(a, b)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(a, b, 0.)))
                .truncate()
                .length()
        })
        .fold(0., f64::max)
        + 15.;
    let cloud = local_cloud::measured(
        &a.lidar,
        &plan,
        [-reach, -reach, reach, reach],
        &a.geoid18,
        &a.nadcon,
    )?;
    let ground: Vec<_> = cloud.iter().filter(|(c, _)| *c == 2).map(|p| p.1).collect();
    let points: Vec<_> = cloud
        .iter()
        .filter(|(c, _)| !matches!(c, 2 | 7 | 9 | 18))
        .map(|p| p.1)
        .collect();
    let heads = tips(&points)?;
    let mid = heads.iter().map(|p| p.truncate()).sum::<DVec2>() / 3.;
    let z0 = q(
        ground
            .iter()
            .filter(|p| p.truncate().distance(mid) < 25.)
            .map(|p| p.z),
        0.5,
    )?;
    let height = heads.iter().map(|p| p.z - z0).fold(0., f64::max);
    let mut hist = BTreeMap::<i32, usize>::new();
    for p in points
        .iter()
        .filter(|p| p.z > z0 + 0.13 * height && p.z < z0 + 0.90 * height)
    {
        *hist.entry((p.z - z0).floor() as i32).or_default() += 1;
    }
    // The floors intercept many more pulses than the open legs. Suppress
    // adjacent peaks within the same platform before selecting the next.
    let mut levels = Vec::new();
    for _ in 0..s.platforms {
        let (&k, _) = hist
            .iter()
            .max_by_key(|x| x.1)
            .ok_or("too few platform peaks")?;
        levels.push(z0 + k as f64 + 0.5);
        hist.retain(|&j, _| (j - k).abs() > 10);
    }
    levels.sort_by(f64::total_cmp);
    if levels.len() < 3 {
        return Err("at least three levels needed for a tripod".into());
    }
    let legs = laps::parallel::map(&heads, |_, &tip| {
        fit_leg(&points, &ground, mid, tip, z0, &levels)
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    let leg_width = q(legs.iter().flat_map(|leg| leg.widths.iter().copied()), 0.5)?;
    let antenna_width = q(legs.iter().map(|leg| leg.antenna_width), 0.5)?;
    let foot = legs.iter().map(|l| l.stations[0].z).sum::<f64>() / 3.;
    let mut fixtures = Vec::new();
    let mut plats = Vec::new();
    for (i, &z) in levels.iter().enumerate() {
        let slice: Vec<_> = points.iter().filter(|p| (p.z - z).abs() <= 3.).collect();
        let mut beams = Vec::new();
        let mut widths = Vec::new();
        let mut depths = Vec::new();
        for j in 0..3 {
            let a = station(&legs[j].stations, z).truncate();
            let b = station(&legs[(j + 1) % 3].stations, z).truncate();
            let axis = (b - a).normalize();
            let side = axis.perp();
            let span = a.distance(b);
            let edge: Vec<_> = slice
                .iter()
                .map(|p| {
                    let d = p.truncate() - a;
                    DVec3::new(d.dot(axis), d.dot(side), p.z)
                })
                .filter(|v| v.y.abs() < 3.5)
                .collect();
            let middle: Vec<_> = edge
                .iter()
                .filter(|v| (0.25 * span..0.75 * span).contains(&v.x))
                .collect();
            let width = q(middle.iter().map(|v| v.y), 0.98)? - q(middle.iter().map(|v| v.y), 0.02)?;
            let depth = q(middle.iter().map(|v| v.z), 0.99)? - q(middle.iter().map(|v| v.z), 0.01)?;
            widths.push(width);
            depths.push(depth);
            let ends = [
                q(edge.iter().map(|v| v.x), 0.005)?,
                q(edge.iter().map(|v| v.x), 0.995)?,
            ]
            .map(|t| (a + axis * t).extend(z));
            if i + 1 == levels.len() {
                for end in ends {
                    fixtures.push((
                        lights::Fixture::L810,
                        plan.position(end.truncate().extend(foot + s.outrigger_lights_ft * 0.3048)),
                    ));
                }
            }
            beams.push(ends);
        }
        let depth = q(depths.into_iter(), 0.5)?;
        let width = q(widths.into_iter(), 0.5)?;
        if depth <= 0. || width <= 0. {
            return Err("no resolved platform envelope".into());
        }
        plats.push(json!({ "beams": beams, "depth": depth, "width": width }));
    }
    for leg in &legs {
        fixtures.push((lights::Fixture::L864L865, plan.position(leg.stations[3])));
        for ft in &s.leg_lights_ft {
            let pos = station(&leg.stations, foot + ft * 0.3048);
            // Surface of the leg facing away from the tower's centre.
            let out = (pos.truncate() - mid).normalize() * leg_width / 2.;
            fixtures.push((
                lights::Fixture::L856L864,
                plan.position(pos + out.extend(0.)),
            ));
        }
    }
    let attribution = format!("2010 Golden Gate lidar, USGS and San Francisco State University via NOAA Digital Coast. {}", map.attribution);
    let data = json!({
        "name": s.name,
        "plan": plan,
        "attribution": attribution,
        "osm_ways": ways,
        "osm_relations": relations,
        "masts": [],
        "tripod": {
            "legs": legs.iter().map(|l| l.stations).collect::<Vec<_>>(),
            "leg_width": leg_width,
            "antenna_width": antenna_width,
            "bands": bands.into_iter().collect::<Vec<_>>(),
            "platforms": plats,
        }
    });
    let lights = json!({ s.obstacle: { "lighting": "H", "fixtures": fixtures } });
    fs::write(a.out, data.to_string()).map_err(|e| e.to_string())?;
    fs::write(a.positions, lights.to_string()).map_err(|e| e.to_string())?;
    eprintln!(
        "Platform heights above the foot: {:?}; highest tip {:.2} m; outer leg width {:.2} m",
        levels
            .iter()
            .map(|h| (h - foot) * 10.)
            .map(|h| h.round() / 10.)
            .collect::<Vec<_>>(),
        heads.iter().map(|p| p.z - foot).fold(0., f64::max),
        leg_width
    );
    laps::lap("fit legs, stations, platforms and lights");
    Ok(())
}
