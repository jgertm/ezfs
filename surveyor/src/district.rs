//! Measure mapped high-rise parts in one pass over a district's lidar.
//! The floor count for One Front Street comes from the table at
//! https://en.wikipedia.org/wiki/List_of_tallest_buildings_in_San_Francisco.
mod datum;
mod lidar;

use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{
    osm::Extract,
    plan::{Plan, inside},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    inventory: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

#[derive(Deserialize)]
struct Site {
    name: String,
    way: i64,
    wall: String,
    pitch: f64,
    #[serde(default)]
    parts: Vec<i64>,
    #[serde(default)]
    form: String,
    floors: Option<usize>,
}

// Screen walls, lift overruns and ducts often share a roof. Fit one box
// to the middle 90% of their returns in the axes of the longest wall.
// A few high returns on the adjacent facade cannot enlarge that box.
fn plant(outline: &[[f64; 2]], points: &[glam::DVec3], deck: f64) -> Option<[DVec2; 4]> {
    let u = outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .map(|(&a, &b)| DVec2::from_array(b) - DVec2::from_array(a))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?
        .normalize();
    let v = u.perp();
    let span = |axis: DVec2| {
        let mut distance: Vec<_> = points
            .iter()
            .filter(|p| p.z > deck + 1.)
            .map(|p| axis.dot(p.truncate()))
            .collect();
        if distance.len() < 24 {
            return None;
        }
        distance.sort_unstable_by(f64::total_cmp);
        let trim = distance.len() / 20;
        let a = distance[trim];
        let b = distance[distance.len() - trim - 1];
        (b - a > 1.).then_some([a, b])
    };
    let [a, b] = span(u)?;
    let [c, d] = span(v)?;
    let corners = [u * a + v * c, u * b + v * c, u * b + v * d, u * a + v * d];
    corners
        .iter()
        .all(|&p| inside(outline, p))
        .then_some(corners)
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let read = |p| fs::read_to_string(p).map_err(|e| e.to_string());
    let map = Extract::from_json(&read(args.map)?)?;
    let sites: Vec<Site> =
        serde_json::from_str(&read(args.inventory)?).map_err(|e| e.to_string())?;
    let b = map.bounds;
    let plan = Plan::at(Geodetic::from_degrees(
        (b.south + b.north) / 2.,
        (b.west + b.east) / 2.,
        0.,
    ));
    let polygon = |id| -> Result<Vec<[f64; 2]>, String> {
        let mut p = map
            .way(id)
            .and_then(|w| map.line(w))
            .ok_or_else(|| format!("missing way {id}"))?;
        if p.len() < 4 || p.first() != p.last() {
            return Err(format!("open way {id}"));
        }
        p.pop();
        Ok(p.into_iter()
            .map(|(lat, lon)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
                    .to_array()
            })
            .collect())
    };
    let middle =
        |p: &[[f64; 2]]| p.iter().copied().map(DVec2::from_array).sum::<DVec2>() / p.len() as f64;
    let outlines = sites
        .iter()
        .map(|s| polygon(s.way))
        .collect::<Result<Vec<_>, _>>()?;
    let centres: Vec<_> = outlines.iter().map(|p| middle(p)).collect();
    let mut owned = BTreeSet::new();
    for site in &sites {
        owned.insert(site.way);
        owned.extend(site.parts.iter().copied());
    }
    let low = centres.iter().copied().reduce(DVec2::min).unwrap() - DVec2::splat(65.);
    let high = centres.iter().copied().reduce(DVec2::max).unwrap() + DVec2::splat(65.);
    let cloud = lidar::covering(
        &args.lidar,
        &plan,
        [low.x, low.y, high.x, high.y],
        &args.geoid18,
        &|r| {
            if matches!(
                r.class,
                lidar::class::LOW_NOISE | lidar::class::WATER | lidar::class::HIGH_NOISE
            ) {
                return None;
            }
            let p = plan.of(geodesy::to_ecef(Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            }));
            let i = centres
                .iter()
                .position(|c| c.distance_squared(p.truncate()) < 65. * 65.)?;
            Some((i, p, r.class == lidar::class::GROUND))
        },
    )?;
    if cloud.adjustment != datum::Nad83::Adjustment2011 {
        return Err("expected NAD83(2011)".into());
    }
    laps::lap("read district lidar");
    let mut samples = vec![Vec::new(); sites.len()];
    for (first, p, ground) in cloud.returns {
        for (i, c) in centres.iter().enumerate().skip(first) {
            if c.distance_squared(p.truncate()) < 65. * 65. {
                samples[i].push((p, ground));
            }
        }
    }
    let measure = |i: usize, s: &Site| -> Result<Value, String> {
        let tags = &map.way(s.way).unwrap().tags;
        let mapped_height = |tags: &landmark::osm::Tags| {
            tags.get("height")
                .and_then(|v| v.trim_end_matches('m').trim().parse::<f64>().ok())
        };
        let height = std::iter::once(s.way)
            .chain(s.parts.iter().copied())
            .filter_map(|id| mapped_height(&map.way(id)?.tags))
            .reduce(f64::max)
            .ok_or_else(|| format!("{}: missing height", s.name))?;
        let floors = s
            .floors
            .or_else(|| tags.get("building:levels")?.parse().ok())
            .or_else(|| {
                s.parts
                    .iter()
                    .filter_map(|&id| map.way(id)?.tags.get("building:levels")?.parse().ok())
                    .max()
            })
            .ok_or_else(|| format!("{}: missing storeys", s.name))?;
        let mut ground: Vec<_> = samples[i]
            .iter()
            .filter(|(_, g)| *g)
            .map(|(p, _)| p.z)
            .collect();
        if ground.is_empty() {
            return Err(format!("{}: no ground", s.name));
        }
        ground.sort_unstable_by(f64::total_cmp);
        let base = ground[ground.len() / 2];
        let mut parts = vec![];
        let ids = if s.parts.is_empty() {
            std::slice::from_ref(&s.way)
        } else {
            &s.parts
        };
        for &id in ids {
            let outline = polygon(id)?;
            let mut points: Vec<_> = samples[i]
                .iter()
                .filter(|(p, g)| !g && p.z > base + 5. && inside(&outline, p.truncate()))
                .map(|(p, _)| *p - glam::DVec3::Z * base)
                .collect();
            if points.is_empty() {
                return Err(format!("{}: no roof for {id}", s.name));
            }
            points.sort_unstable_by(|a, b| a.z.total_cmp(&b.z));
            // A podium can contain a much taller shaft. Gate its returns
            // by its mapped storeys before measuring the deck and plant.
            let tag = &map.way(id).unwrap().tags;
            let levels = tag
                .get("building:levels")
                .and_then(|n| n.parse::<usize>().ok());
            let expected =
                mapped_height(tag).or_else(|| levels.map(|n| height * n as f64 / floors as f64));
            let band = expected.map_or(&points[..], |z| {
                let width = (0.15 * z).max(9.);
                let a = points.partition_point(|p| p.z < z - width);
                let b = points.partition_point(|p| p.z < z + width);
                &points[a..b]
            });
            let deck = if band.is_empty() {
                expected.unwrap()
            } else {
                band[band.len() / 2].z
            };
            let top = if band.is_empty() {
                deck
            } else {
                band[band.len() * 99 / 100].z
            };
            let equipment = if top - deck < 7.5 {
                plant(&outline, band, deck)
            } else {
                None
            };
            parts.push(json!({"way":id,"outline":outline,"deck":deck,"top":top,"plant":equipment}));
        }
        Ok(
            json!({"name":s.name,"way":s.way,"base":base,"height":height,"floors":floors,"wall":s.wall,"form":s.form,"pitch":s.pitch,"outline":outlines[i],"parts":parts}),
        )
    };
    let towers = laps::parallel::map(&sites, measure)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    laps::lap("measure tower roofs");
    let result = json!({"name":"San Francisco Financial District","plan":plan,"map_credit":map.attribution,"attribution":args.attribution,"osm_ways":owned,"osm_relations":[],"towers":towers});
    fs::write(args.out, result.to_string()).map_err(|e| e.to_string())
}
