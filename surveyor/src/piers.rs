//! Measure the deck and wider head of a fishing pier along its mapped axis.
//! The first node is the seaward end. Heights in this local tangent plane are
//! converted from the survey's stated CRS by the common lidar reader.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{mesh::material, osm::Extract, plan::Plan};
use serde_json::json;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    /// Signed ways in order from the water to the shore. A minus sign reverses a way.
    #[arg(long, required = true)]
    pier: Vec<String>,
    #[arg(long)]
    name: String,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
fn quantile(values: impl Iterator<Item = f64>, fraction: f64) -> Result<f64, String> {
    let mut values: Vec<_> = values.collect();
    if values.len() < 8 {
        return Err("fewer than eight samples across pier section".into());
    }
    let k = (fraction * (values.len() - 1) as f64).round() as usize;
    Ok(*values.select_nth_unstable_by(k, f64::total_cmp).1)
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let mut lines = Vec::new();
    let mut owned = Vec::new();
    for chain in a.pier {
        let mut outline = Vec::new();
        for way in chain.split(',') {
            let id: i64 = way.parse().map_err(|_| format!("bad way {way}"))?;
            let mut line = map
                .way(id.abs())
                .and_then(|w| map.line(w))
                .ok_or("missing pier")?;
            if id < 0 {
                line.reverse();
            }
            if !outline.is_empty() && outline.pop() != line.first().copied() {
                return Err("disconnected pier axes".into());
            }
            outline.extend(line);
            owned.push(id.abs());
        }
        lines.push(outline);
    }
    let (lat, lon) = lines[0][0];
    let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
    let mut courses = Vec::new();
    let mut frames = Vec::new();
    let mut measurements = Vec::new();
    let mut thickness = 0f64;
    for line in lines {
        let xy = |(lat, lon)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                .truncate()
        };
        let origin = xy(line[0]);
        let end = xy(*line.last().unwrap());
        let length = end.distance(origin);
        let axis = (end - origin) / length;
        let left = axis.perp();
        let lo = origin.min(end) - 12.;
        let hi = origin.max(end) + 12.;
        let cloud = lidar::within(&a.lidar, &plan, [lo.x, lo.y, hi.x, hi.y], &a.geoid18)?;
        let pts: Vec<_> = cloud
            .returns
            .iter()
            .filter(|r| !matches!(r.class, 2..=5 | 7 | 9 | 18 | 20))
            .map(|r| {
                let p = plan.of(geodesy::to_ecef(Geodetic {
                    lat: r.lat,
                    lon: r.lon,
                    height: r.height,
                }));
                let offset = p.truncate() - origin;
                DVec3::new(offset.dot(axis), offset.dot(left), p.z)
            })
            .filter(|p| p.y.abs() < 10.)
            .collect();
        // A decimetre histogram separates the continuous walking surface from
        // the rail and the sparse unclassified returns off the water.
        let middle = |p: &&DVec3| p.x > length * 0.2 && p.x < length * 0.8 && p.y.abs() < 5.;
        let mut heights = std::collections::BTreeMap::<i64, usize>::new();
        for p in pts.iter().filter(middle) {
            *heights.entry((p.z * 10.).round() as i64).or_default() += 1;
        }
        let mode = *heights
            .iter()
            .max_by_key(|x| x.1)
            .ok_or("no deck returns")?
            .0 as f64
            / 10.;
        let z = quantile(
            pts.iter()
                .filter(middle)
                .filter(|p| (p.z - mode).abs() < 0.15)
                .map(|p| p.z),
            0.5,
        )?;
        let deck: Vec<_> = pts.iter().filter(|p| (p.z - z).abs() < 0.16).collect();
        let edges = |start: f64, stop: f64| -> Result<_, String> {
            let across = || {
                deck.iter()
                    .filter(|p| p.x >= start && p.x < stop)
                    .map(|p| p.y)
            };
            Ok((quantile(across(), 0.01)?, quantile(across(), 0.99)?))
        };
        let (l, r) = edges(length * 0.25, length * 0.75)?;
        let tip = quantile(
            deck.iter()
                .filter(|p| p.x < length * 0.2 && p.y > (l - 8.) && p.y < (r + 8.))
                .map(|p| p.x),
            0.005,
        )?;
        // Delimit the terminal fishing platform where the section returns
        // to the walkway width, within one 1 m sample strip.
        let mut shoulder = tip;
        for step in 1..(length * 0.3) as usize {
            let x = tip + step as f64;
            if let Ok((a, b)) = edges(x, x + 1.) {
                if b - a < (r - l) * 1.3 {
                    break;
                }
                shoulder = x + 1.;
            }
        }
        let at = |s: f64, t: f64, h: f64| (origin + axis * s + left * t).extend(h);
        let rail = quantile(
            pts.iter()
                .filter(middle)
                .filter(|p| p.z > z + 0.5 && p.z < z + 1.6)
                .map(|p| p.z),
            0.75,
        )?;
        let water = quantile(
            cloud.returns.iter().filter(|r| r.class == 9).map(|r| {
                plan.of(geodesy::to_ecef(Geodetic {
                    lat: r.lat,
                    lon: r.lon,
                    height: r.height,
                }))
                .z
            }),
            0.5,
        )?;
        let soffit = quantile(
            pts.iter()
                .filter(middle)
                .filter(|p| p.z < z - 0.16 && p.z > z - 0.6)
                .map(|p| p.z),
            0.3,
        )?;
        let mut frame = Vec::new();
        // Use returns on the rail head for its apparent section. Both edges
        // are measured together to reduce sensitivity to scan direction.
        let rail_width = quantile(
            pts.iter()
                .filter(middle)
                .filter(|p| (p.z - rail).abs() < 0.12)
                .map(|p| (p.y - l).abs().min((p.y - r).abs())),
            0.5,
        )?;
        let mut supports: Vec<_> = pts
            .iter()
            .filter(|p| {
                p.z > water + 0.4
                    && p.z < soffit - 0.35
                    && p.x > tip
                    && p.x < 0.93 * length
                    && p.y > l - 0.6
                    && p.y < r + 0.6
            })
            .collect();
        supports.sort_unstable_by(|a, b| a.x.total_cmp(&b.x));
        let mut piles = 0;
        for cluster in supports.chunk_by(|a, b| b.x - a.x < 0.65) {
            if cluster.len() < 3 {
                continue;
            }
            let span = cluster.last().unwrap().x - cluster[0].x;
            if !(0.1..1.2).contains(&span) {
                continue;
            }
            let x = cluster.iter().map(|p| p.x).sum::<f64>() / cluster.len() as f64;
            for y in [l, r] {
                let side: Vec<_> = cluster.iter().filter(|p| (p.y - y).abs() < 0.7).collect();
                if side.is_empty() {
                    continue;
                }
                let y = side.iter().map(|p| p.y).sum::<f64>() / side.len() as f64;
                frame.push((at(x, y, water), at(x, y, soffit), span, z - water));
                piles += 1;
            }
        }
        let mut rectangle = |x: f64, y: f64, start: f64, stop: f64| {
            let outline = [[x, start], [y, start], [y, stop], [x, stop]]
                .map(|[s, t]| origin + axis * s + left * t);
            courses.push(
                json!({"outline":outline,"bottom":soffit,"top":z,"material":material::FORMED_CONCRETE}),
            );
        };
        let mut width = r - l;
        if shoulder - tip >= 2. {
            let (a, b) = edges(tip + 0.5, shoulder - 0.5)?;
            rectangle(tip, shoulder, a, b);
            for (x, y, xx, yy) in [
                (tip, a, tip, b),
                (tip, a, shoulder, a),
                (tip, b, shoulder, b),
                (shoulder, a, shoulder, l),
                (shoulder, b, shoulder, r),
            ] {
                frame.push((at(x, y, rail), at(xx, yy, rail), rail_width, rail - z));
            }
            width = b - a;
        }
        rectangle(shoulder, length, l, r);
        for y in [l, r] {
            frame.push((
                at(shoulder, y, rail),
                at(length, y, rail),
                rail_width,
                rail - z,
            ));
        }
        frames.push(json!({"base":[0,0,0],"height":rail-water,"surfaces":[],"struts":frame}));
        thickness = thickness.max(width);
        measurements.push(json!({"length":length-tip,"walkway_width":r-l,"head_width":width,"head_length":shoulder-tip,"deck":z,"rail":rail,"soffit":soffit,"piles":piles}));
    }
    let out = json!({"name":a.name,"attribution":"2025 San Francisco Bay-Delta Estuary lidar, SFEI via NOAA Digital Coast","map_credit":map.attribution,"plan":plan,"courses":courses,"towers":frames,"thickness":thickness,"piers":measurements,"osm_ways":owned,"osm_relations":[]});
    fs::write(a.out, out.to_string()).map_err(|e| e.to_string())
}
