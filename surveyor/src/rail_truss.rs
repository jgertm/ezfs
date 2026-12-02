//! Register surviving span outlines to their five-metre lidar deck profile.
//! A swing span follows the long side of its mapped, open footprint.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{osm::Extract, plan::Plan};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    drawing: PathBuf,
    #[arg(long)]
    section: PathBuf,
    #[arg(long)]
    approach: Option<PathBuf>,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    block: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long,num_args=1..)]
    lidar: Vec<PathBuf>,
    #[arg(long)]
    lights: Option<PathBuf>,
    #[arg(long)]
    fenders: Option<PathBuf>,
}
#[derive(Deserialize)]
struct Drawing {
    name: String,
    fixed: Vec<i64>,
    swing: i64,
    pivot: i64,
    piers: Vec<i64>,
    approaches: Vec<i64>,
    sources: Vec<String>,
    approach_extension: Option<[i64; 2]>,
    shores: Vec<(i64, bool)>,
    burned: Option<i64>,
    swing_rise_ratio: Option<f64>,
    cabin_width_ratio: f64,
}
#[derive(Deserialize)]
struct Section {
    profile: Vec<[f64; 3]>,
    sections: Vec<(f64, f64, Option<f64>, Option<[f64; 2]>)>,
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn median(mut v: Vec<f64>) -> Result<f64, String> {
    if v.is_empty() {
        return Err("empty section".into());
    }
    let i = v.len() / 2;
    Ok(*v.select_nth_unstable_by(i, f64::total_cmp).1)
}
struct Foot {
    mid: DVec2,
    axis: DVec2,
    length: f64,
    width: f64,
}
fn footprint(map: &Extract, plan: Plan, id: i64) -> Result<Foot, String> {
    let points: Vec<_> = map
        .line(map.way(id).ok_or("missing bridge outline")?)
        .ok_or("missing bridge node")?
        .into_iter()
        .map(|(a, b)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(a, b, 0.)))
                .truncate()
        })
        .collect();
    let edge = points
        .windows(2)
        .map(|v| v[1] - v[0])
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .ok_or("empty outline")?;
    let axis = edge.normalize();
    let side = axis.perp();
    let project = |u: DVec2| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for p in &points {
            let s = p.dot(u);
            lo = lo.min(s);
            hi = hi.max(s);
        }
        ((hi + lo) / 2., hi - lo)
    };
    let (x, length) = project(axis);
    let (y, width) = project(side);
    Ok(Foot {
        mid: axis * x + side * y,
        axis,
        length,
        width,
    })
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map: Extract = read(&a.map)?;
    let d: Drawing = read(&a.drawing)?;
    let s: Section = read(&a.section)?;
    let [lat, lon, _] = s.profile[0];
    let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
    let deck = median(s.profile.iter().map(|p| p[2]).collect())?;
    let crown = median(s.sections.iter().map(|s| s.1).collect())?;
    let approach: Vec<_> = match a.approach {
        Some(path) => read::<Section>(&path)?.profile,
        None => s.profile.clone(),
    };
    let heights: Vec<_> = approach
        .iter()
        .chain(&s.profile)
        .map(|&[a, b, h]| {
            (
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(a, b, h)))
                    .truncate(),
                h,
            )
        })
        .collect();
    let surface = |p: DVec2, h: f64| plan.of(plan.on_ellipsoid(p, h));
    let nearby = |p: DVec2| {
        heights
            .iter()
            .min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p)))
            .unwrap()
            .1
    };
    let mut bays = vec![];
    let mut pieces = vec![];
    let mut measures = vec![];
    let mut ids = vec![];
    for &id in d.fixed.iter().chain([&d.swing]).chain(&d.approaches) {
        let mut f = footprint(&map, plan, id)?;
        ids.push(id);
        if let Some([_, way]) = d.approach_extension.filter(|pair| pair[0] == id) {
            let axis = map
                .line(map.way(way).ok_or("missing approach")?)
                .ok_or("missing end")?;
            let (a, b) = axis[0];
            let end = plan
                .of(geodesy::to_ecef(Geodetic::from_degrees(a, b, 0.)))
                .truncate();
            let sign = (end - f.mid).dot(f.axis).signum();
            let fixed = f.mid - f.axis * sign * f.length / 2.;
            f.length = fixed.distance(end);
            f.mid = (fixed + end) / 2.;
            ids.push(way);
        }
        let along = |t: f64| f.mid + f.axis * f.length * (t - 0.5);
        let truss = id == d.swing || d.fixed.contains(&id);
        let depth = if truss { 0.75 } else { 1.0 }; // deck soffit not resolved in top-down lidar
        let h = |p| if truss { deck } else { nearby(p) };
        let start = along(0.);
        let end = along(1.);
        let timber = map
            .way(id)
            .unwrap()
            .tags
            .get("material")
            .is_some_and(|v| v == "wood");
        pieces.push(json!({"a":surface(start,h(start)-depth/2.),"b":surface(end,h(end)-depth/2.),"width":f.width,"depth":depth,"material":if truss||timber{5}else{1}}));
        if truss {
            let panels = if id == d.swing { 10 } else { 7 }; // simplified panel divisions counted on the elevation
            let mut lower = vec![];
            let mut upper = vec![];
            for i in 0..=panels {
                let t = i as f64 / panels as f64;
                let near = t.min(1. - t);
                // Schneider plate XVII, fig. 2: the top chord rises in two panels.
                let rise = if id == d.swing {
                    let full = d
                        .swing_rise_ratio
                        .map_or(crown - deck, |ratio| ratio * f.length);
                    full * if near < 0.1 {
                        0.04 + near * 7.6
                    } else {
                        (0.8 + (near - 0.1) * 2.).min(1.)
                    }
                } else {
                    (crown - deck) * (near * panels as f64).clamp(0.06, 1.)
                };
                let side = [-0.5, 0.5].map(|v| along(t) + f.axis.perp() * f.width * v);
                lower.push(side.map(|p| surface(p, deck)));
                upper.push(side.map(|p| surface(p, deck + rise)));
            }
            if id == d.swing {
                // Broadside silhouette on Schneider plate XVII and the slough orthophoto.
                let rise = d
                    .swing_rise_ratio
                    .map_or(crown - deck, |ratio| ratio * f.length);
                let length = d.cabin_width_ratio * f.length;
                let depth = if d.swing_rise_ratio.is_some() {
                    0.04 * f.length
                } else {
                    s.sections.iter().map(|v| v.1 - crown).fold(0., f64::max)
                };
                let z = deck + rise + depth / 2.;
                pieces.push(json!({"a":surface(f.mid-f.axis*length/2.,z),"b":surface(f.mid+f.axis*length/2.,z),"width":length,"depth":depth,"material":7}));
            }
            bays.push(json!({"lower":lower,"upper":upper,"through":true,"pratt":true}));
            measures.push(json!({"way":id,"length":f.length,"width":f.width,"bearing":f.axis.x.atan2(f.axis.y).to_degrees().rem_euclid(180.),"deck_hae":deck}));
        } else {
            // Bent pitches counted in the georeferenced aerial image, measured over
            // the long concrete approach (about 1 per 15 m) and surviving timber.
            let n = (f.length / if timber { 4.6 } else { 15. }).round().max(1.) as usize;
            for i in 0..=n {
                let p = along(i as f64 / n as f64);
                for offset in [-0.34, 0.34] {
                    let foot = p + offset * f.width * f.axis.perp();
                    let top = h(p) - depth;
                    pieces.push(pile(
                        surface(foot, top - 10.),
                        surface(foot, top),
                        if timber { 0.4 } else { 0.65 },
                        if timber { 5 } else { 1 },
                    ));
                }
            }
        }
    }
    for id in d.piers.iter().chain([&d.pivot]) {
        let f = footprint(&map, plan, *id)?;
        ids.push(*id);
        pieces.push(pile(
            surface(f.mid, deck - 10.),
            surface(f.mid, deck - 0.8),
            f.width,
            1,
        ));
    }
    let mut lamps = Vec::new();
    let fenders: Vec<Vec<[f64; 2]>> = a
        .fenders
        .as_deref()
        .map(read)
        .transpose()?
        .unwrap_or_default();
    for (i, line) in fenders.iter().enumerate() {
        let points: Vec<_> = line
            .iter()
            .map(|&[lon, lat]| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(
                    lat,
                    lon,
                    deck - 4.5,
                )))
            })
            .collect();
        for pair in points.windows(2) {
            pieces.push(json!({"a":pair[0],"b":pair[1],"width":0.65,"depth":1.0,"material":5}));
        }
        if i == 0 {
            // LNM 24/26 confirms fender and axis lights, with the east side out.
            // Place the west-side reds at the charted ends and the bridge axis
            // (33 CFR 118.70 c,d). Mounting height inferred from the fender.
            for (j, toward) in [(1, 137.), (2, 230.), (3, 317.)] {
                lamps.push(json!({"what":"fender","at":plan.position(points[j]+DVec3::Z*0.7),"fixture":{"kind":"channel","green":false},"ground":false,"mount":0.,"phase":0.,"facing":toward}));
            }
        }
    }
    let ground = landmark_ground::Ground::new(&[a.block], 13)?;
    let mut embankments = 0;
    for &(way, first) in &d.shores {
        let mut outline = map
            .line(map.way(way).ok_or("missing embankment")?)
            .ok_or("missing shore nodes")?;
        if !first {
            outline.reverse();
        }
        let at = |ll: (f64, f64)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(ll.0, ll.1, 0.)))
                .truncate()
        };
        let p = at(outline[0]);
        let u = (at(outline[1]) - p).normalize();
        // One hundred metres inland from each interface; farther on the mapped
        // alignment follows the regional terrain. Measure its crown at 5 m.
        let probes: Vec<_> = (0..=20)
            .map(|i| geodesy::from_ecef(plan.on_ellipsoid(p + u * i as f64 * 5., 0.)))
            .collect();
        let cloud = lidar::near(&a.lidar, &probes, 9., &a.geoid18)?;
        let mut bins = vec![Vec::new(); 21];
        for r in cloud.returns.iter().filter(|r| r.class == 2) {
            let g = Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            };
            let offset = plan.of(geodesy::to_ecef(g)).truncate() - p;
            let station = (offset.dot(u) / 5.).round() as i32;
            if (0..21).contains(&station) && offset.dot(u.perp()).abs() < 2. {
                bins[station as usize].push(r.height);
            }
        }
        let mut run = Vec::new();
        for (i, bin) in bins.into_iter().enumerate() {
            let g = probes[i];
            let z = ground
                .height(g.lat.to_degrees(), g.lon.to_degrees())
                .ok_or("shore outside terrain")?;
            run.push(if bin.len() >= 5 {
                Some((median(bin)?, z))
            } else {
                None
            });
        }
        for (i, w) in run.windows(2).enumerate() {
            if let [Some((top, base)), Some((end, bed))] = w {
                let depth = (top - base).max(end - bed);
                if depth > 0.4 {
                    let loc = |i: usize, h| surface(p + u * (i as f64 * 5.), h);
                    pieces.push(json!({"a":loc(i,top-depth/2.),"b":loc(i+1,end-depth/2.),"width":5.,"depth":depth,"material":9,"fill":true}));
                    embankments += 1;
                }
            }
        }
    }
    let mut remnants = 0;
    if let Some(id) = d.burned {
        let line = map
            .line(map.way(id).ok_or("missing burned alignment")?)
            .ok_or("missing alignment nodes")?;
        let xy = |&(a, b): &(f64, f64)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(a, b, 0.)))
                .truncate()
        };
        let start = xy(line.first().unwrap());
        let end = xy(line.last().unwrap());
        let axis = (end - start).normalize();
        let count = (end.distance(start) / 3.).ceil() as usize;
        let probes: Vec<_> = (0..=count)
            .map(|i| {
                geodesy::from_ecef(plan.on_ellipsoid(start.lerp(end, i as f64 / count as f64), 0.))
            })
            .collect();
        let cloud = lidar::near(&a.lidar, &probes, 14., &a.geoid18)?;
        // The estuary classifier labels many of the isolated objects in
        // this bare intertidal strip as vegetation. The orthophoto shows
        // rows of piles here. Identify their tops by relief and compact
        // footprint, without relying on the non-ground class label.
        let mut returns = vec![];
        let mut flats = vec![Vec::new(); count + 1];
        for r in &cloud.returns {
            let g = Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            };
            let p = plan.of(geodesy::to_ecef(g));
            let offset = p.truncate() - start;
            let s = offset.dot(axis);
            let cross = offset.dot(axis.perp()).abs();
            if matches!(r.class, 1 | 2 | 9)
                && (8.0..12.).contains(&cross)
                && s >= 0.
                && s < end.distance(start)
            {
                flats[(s / 3.) as usize].push(p.z);
            }
            if !matches!(r.class, 2 | 7 | 9 | 18)
                && s > 5.
                && s < end.distance(start) - 3.
                && cross < 6.
                && r.height < deck - 1.0
            {
                returns.push((s, offset.dot(axis.perp()), p));
            }
        }
        let flats: Vec<_> = flats.into_iter().map(|v| median(v).ok()).collect();
        returns.retain(|(s, _, p)| flats[(*s / 3.) as usize].is_some_and(|mud| p.z > mud + 0.8));
        returns.sort_by(|a, b| a.0.total_cmp(&b.0));
        for group in returns.chunk_by(|a, b| b.0 - a.0 < 1.5) {
            if group.last().unwrap().0 - group[0].0 >= 1.8 {
                continue;
            }
            let mut across = group.to_vec();
            across.sort_by(|a, b| a.1.total_cmp(&b.1));
            for head in across.chunk_by(|a, b| b.1 - a.1 < 1.0) {
                if head.len() >= 3 && head.last().unwrap().1 - head[0].1 < 1.5 {
                    let p = head
                        .iter()
                        .max_by(|a, b| a.2.z.total_cmp(&b.2.z))
                        .unwrap()
                        .2;
                    pieces.push(pile(p - DVec3::Z * 4., p, 0.4, 5));
                    remnants += 1;
                }
            }
        }
    }
    eprintln!(
        "{}: {} five-metre fill sections and {} measured pile heads",
        d.name, embankments, remnants
    );
    if let Some(path) = a.lights {
        fs::write(path,json!({"format":1,"name":d.name,"attribution":d.sources,"sources":["USCG District 11 LNM 24/26; 33 CFR 118.70(c,d)"],"lights":lamps}).to_string()).map_err(|e|e.to_string())?;
    }
    let mut sources = d.sources;
    sources.push(map.attribution);
    let out = json!({"name":d.name,"plan":plan,"attribution":sources,"osm_ways":ids,"osm_relations":[],"bays":bays,"member_width":0.42,"material":28,"pieces":pieces,"spans":measures});
    fs::write(a.out, out.to_string()).map_err(|e| e.to_string())
}
fn pile(a: DVec3, b: DVec3, diameter: f64, material: u8) -> Value {
    json!({"a":a,"b":b,"width":diameter,"depth":diameter,"material":material,"pile":true})
}
