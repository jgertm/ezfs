//! Cross-sections through separate grandstands. Each pick identifies an
//! interval of one planar tier in the lidar, in metres from the mapped field.
mod datum;
mod field_grade;
mod lidar;
mod local_cloud;
mod nadcon;
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{osm::Extract, plan::Plan};
use serde_json::json;
use std::{collections::BTreeSet, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    name: String,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    field: i64,
    /// Later hall footprint and its independently measured facade height (metres).
    #[arg(long, requires = "hall_height")]
    hall: Option<i64>,
    #[arg(long, requires = "hall")]
    hall_height: Option<f64>,
    /// Mapped line along the face of an elevated screen.
    #[arg(long)]
    screen: Option<i64>,
    /// way:field-edge:first-metre:last-metre:finish, from the survey profiles.
    #[arg(long, required = true)]
    tier: Vec<String>,
    /// Published seating rake where the canopy hides the back rows.
    #[arg(long)]
    rake: Option<f64>,
    #[arg(long, num_args = 2)]
    track: Vec<i64>,
    #[arg(long, num_args = 2)]
    soccer: Vec<f64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long,num_args=1..,required=true)]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    leaf_level: u8,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
fn quantile(v: &mut [f64], q: f64) -> Option<f64> {
    let k = (v.len().checked_sub(1)? as f64 * q).round() as usize;
    Some(*v.select_nth_unstable_by(k, f64::total_cmp).1)
}
fn clip(poly: &[DVec2], normal: DVec2, cut: f64) -> Vec<DVec2> {
    let mut result = Vec::new();
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let (x, y) = (a.dot(normal) - cut, b.dot(normal) - cut);
        if x >= 0. {
            result.push(a)
        }
        if (x > 0. && y < 0.) || (x < 0. && y > 0.) {
            result.push(a.lerp(b, x / (x - y)))
        }
    }
    result
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&a.map).map_err(|e| e.to_string())?)?;
    let line = |id| -> Result<Vec<_>, String> {
        let mut r = map
            .way(id)
            .and_then(|w| map.line(w))
            .ok_or(format!("missing way {id}"))?;
        if r.len() < 4 || r.pop() != r.first().copied() {
            return Err(format!("open way {id}"));
        }
        Ok(r)
    };
    let f = line(a.field)?;
    let c = f.iter().map(|&(y, x)| DVec2::new(y, x)).sum::<DVec2>() / f.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(c.x, c.y, 0.));
    let polygon = |id| -> Result<Vec<_>, String> {
        Ok(line(id)?
            .into_iter()
            .map(|(y, x)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(y, x, 0.)))
                    .truncate()
            })
            .collect())
    };
    let pitch = polygon(a.field)?;
    if pitch.len() != 4 {
        return Err("the mapped field needs four corners".into());
    }
    let sides = pitch
        .iter()
        .zip(pitch.iter().cycle().skip(1))
        .map(|(&p, &q)| {
            let mut n = (q - p).normalize().perp();
            if p.dot(n) < 0. {
                n = -n
            }
            (n, p.dot(n))
        })
        .collect::<Vec<_>>();
    let track = a
        .track
        .iter()
        .map(|&id| polygon(id))
        .collect::<Result<Vec<_>, _>>()?;
    let mut specs = Vec::new();
    let mut owned = BTreeSet::new();
    for t in &a.tier {
        let parts = t.split(':').collect::<Vec<_>>();
        let [way, side, first, last, finish] = parts.as_slice() else {
            return Err(format!("invalid tier {t}"));
        };
        let id = way.parse::<i64>().map_err(|e| e.to_string())?;
        let ix = side.parse::<usize>().map_err(|e| e.to_string())?;
        let lo = first.parse::<i32>().map_err(|e| e.to_string())?;
        let hi = last.parse::<i32>().map_err(|e| e.to_string())?;
        if ix >= 4 || hi <= lo + 2 {
            return Err(format!("invalid tier span {t}"));
        }
        owned.insert(id);
        specs.push((polygon(id)?, ix, lo, hi, *finish));
    }
    let hall = a.hall.map(polygon).transpose()?;
    let radius = specs
        .iter()
        .flat_map(|s| s.0.iter())
        .chain(track.iter().flatten())
        .chain(hall.iter().flatten())
        .map(|p| p.length())
        .fold(0., f64::max)
        + if hall.is_some() { 10. } else { 1. };
    let points = local_cloud::measured(
        &a.lidar,
        &plan,
        [-radius, -radius, radius, radius],
        &a.geoid18,
        &a.nadcon,
    )?;
    laps::lap("read terrace returns in the local plane");
    let ring = pitch.iter().map(|p| p.to_array()).collect::<Vec<_>>();
    let turf = points
        .iter()
        .filter(|(class, p)| {
            !matches!(class, 7 | 18) && landmark::plan::inside(&ring, p.truncate())
        })
        .map(|x| x.1)
        .collect::<Vec<_>>();
    let floor = quantile(&mut turf.iter().map(|p| p.z).collect::<Vec<_>>(), 0.5)
        .ok_or("no turf returns")?;
    let ground = landmark_ground::Ground::new(&landmark_ground::blocks(&a.terrain), a.leaf_level)?;
    let field_plane =
        field_grade::field_plane(&ground, &plan, track.first().unwrap_or(&pitch), floor)?;
    let mut panels = Vec::new();
    for (outline, ix, lo, hi, finish) in specs {
        let (n, edge) = sides[ix];
        let mut ring = outline;
        for &(m, e) in &sides {
            ring = clip(&ring, n - m, edge - e);
        }
        // Each metre of the straight middle half of the stand votes once.
        // This leaves the turns and the ends of aisles out of the fit.
        let along = n.perp();
        let middle = (pitch[ix] + pitch[(ix + 1) % 4]) * 0.5;
        let reach = pitch[ix].distance(pitch[(ix + 1) % 4]) * 0.25;
        let mut bins = vec![Vec::new(); (hi - lo) as usize];
        for &(class, p) in &points {
            if matches!(class, 7 | 18) || (p.truncate() - middle).dot(along).abs() > reach {
                continue;
            }
            let d = (p.truncate().dot(n) - edge).floor() as i32;
            if (lo..hi).contains(&d) {
                bins[(d - lo) as usize].push(p.z)
            }
        }
        let samples = bins
            .iter_mut()
            .enumerate()
            .filter_map(|(i, b)| Some((edge + (lo as f64) + i as f64 + 0.5, quantile(b, 0.5)?)))
            .collect::<Vec<_>>();
        if samples.len() < 3 {
            return Err(format!("too few samples on edge {ix}"));
        }
        let mut slopes = Vec::new();
        for (i, &(x, z)) in samples.iter().enumerate() {
            for &(y, h) in &samples[i + 1..] {
                slopes.push((h - z) / (y - x))
            }
        }
        let slope = if finish == "covered" {
            a.rake
                .ok_or("covered seats require a published rake")?
                .to_radians()
                .tan()
        } else {
            quantile(&mut slopes, 0.5).unwrap()
        };
        let offset = quantile(
            &mut samples
                .iter()
                .map(|(x, z)| z - x * slope)
                .collect::<Vec<_>>(),
            0.5,
        )
        .unwrap();
        // Covered rows continue underneath the canopy to the mapped rear.
        // Their elevation is fitted only to the exposed rows.
        ring = clip(&ring, n, edge + lo as f64);
        if finish != "covered" {
            ring = clip(&ring, -n, -edge - hi as f64)
        }
        if ring.len() < 3 {
            return Err(format!("empty terrace on {ix}, {lo}..{hi}"));
        }
        panels.push(json!({"ring":ring,"gradient":n*slope,"offset":offset,"floor":(finish!="roof").then_some(floor),"finish":if finish=="covered" {"blue"} else {finish}}));
    }
    laps::lap("fit the surveyed grandstands");
    let mut hall_grade = None;
    if let (Some(ring), Some(height), Some(id)) = (hall, a.hall_height, a.hall) {
        // The lidar predates the hall. Sample the exterior access road beyond
        // the back wall, clear of the old east stand underneath the footprint.
        let centre = ring.iter().sum::<DVec2>() / ring.len() as f64;
        let outward = centre.normalize();
        let rear = *ring
            .iter()
            .max_by(|p, q| p.dot(outward).total_cmp(&q.dot(outward)))
            .unwrap();
        let mut ground = points
            .iter()
            .filter_map(|(class, p)| {
                let delta = p.truncate() - rear;
                (*class == 2
                    && (2.0..8.0).contains(&delta.dot(outward))
                    && delta.dot(outward.perp()).abs() <= 10.)
                    .then_some(p.z)
            })
            .collect::<Vec<_>>();
        let base = quantile(&mut ground, 0.5)
            .ok_or("no ground returns on the exterior approach to the hall")?;
        hall_grade = Some(
            json!({"osm_way":id, "road_grade":base, "facade_height":height,
            "ground_returns":ground.len(), "height_source":"photographic estimate above the exterior plaza"}),
        );
        panels.push(
            json!({"ring":ring,"gradient":DVec2::ZERO,"offset":base+height,
            "floor":floor.min(base),"finish":"roof"}),
        );
        owned.insert(id);
    }
    let soccer = if let [length, width] = a.soccer.as_slice() {
        let along = (0..4)
            .map(|i| pitch[(i + 1) % 4] - pitch[i])
            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .unwrap()
            .normalize();
        Some(json!({"goals":[along*(-0.5*length),along*(0.5*length)],"width":width}))
    } else {
        None
    };
    let screen = if let Some(id) = a.screen {
        let way = map
            .way(id)
            .and_then(|w| map.line(w))
            .ok_or("missing screen line")?;
        let endpoints = way
            .iter()
            .map(|&(lat, lon)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
            })
            .collect::<Vec<_>>();
        let [p, q] = endpoints.as_slice() else {
            return Err("screen face requires two mapped endpoints".into());
        };
        let dir = (*q - *p).normalize();
        // The goal-end display rises from the bar roof. The low and high
        // return bands in a 4 m swath measure the roof and display cap.
        let mut heights = points
            .iter()
            .filter_map(|(_, v)| {
                let delta = v.truncate() - *p;
                ((0.0..=p.distance(*q)).contains(&delta.dot(dir))
                    && delta.dot(dir.perp()).abs() < 2.)
                    .then_some(v.z)
            })
            .collect::<Vec<_>>();
        Some(json!([
            p,
            q,
            quantile(&mut heights, 0.10).ok_or("no screen returns")?,
            quantile(&mut heights, 0.95).unwrap()
        ]))
    } else {
        None
    };
    let report = json!({"name":a.name,"plan":plan,"attribution":[a.attribution,map.attribution],"osm_ways":owned,"osm_relations":[],
        "hall_measurement":hall_grade,"floor":floor,"terrain_minus_turf":field_grade::terrain_error(&ground,&plan,&turf)?,"terraces":{"screen":screen,"panels":panels,"pitch":pitch,"field_plane":field_plane,"soccer":soccer,"track":(!track.is_empty()).then_some(track)}});
    fs::write(
        a.out,
        serde_json::to_vec(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
