//! The standing walls of a roofless building, along its mapped perimeter.
use crate::{Args, lidar, local_cloud, quantile};
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{airport::inside, osm::Extract, plan::Plan};
use serde_json::{Value, json};

pub fn walls(args: &Args, map: &Extract, id: i64, plan: &Plan) -> Result<Vec<Value>, String> {
    let way = map.way(id).ok_or("ruin missing from map")?;
    let ring: Vec<_> = map
        .line(way)
        .ok_or("incomplete ruin")?
        .into_iter()
        .map(|(lat, lon)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                .truncate()
        })
        .collect();
    if ring.len() < 4 || ring.first() != ring.last() {
        return Err("open ruin footprint".into());
    }
    let (low, high) = ring.iter().fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(a, b), &p| (a.min(p), b.max(p)),
    );
    let cloud = local_cloud::measured(
        &args.lidar,
        plan,
        [low.x - 2., low.y - 2., high.x + 2., high.y + 2.],
        &args.geoid18,
        &args.nadcon,
    )?;
    let outline: Vec<_> = ring.iter().map(|p| p.to_array()).collect();
    let mut ground: Vec<_> = cloud
        .iter()
        .filter(|(c, p)| *c == lidar::class::GROUND && inside(&outline, p.truncate()))
        .map(|(_, p)| p.z)
        .collect();
    if ground.is_empty() {
        return Err("ruin has no surveyed floor".into());
    }
    let base = quantile(&mut ground, 0.5);
    let mut parts = Vec::new();
    for pair in ring.windows(2) {
        let delta = pair[1] - pair[0];
        let length = delta.length();
        let along = delta / length;
        let normal = DVec2::new(-along.y, along.x);
        let middle = (pair[0] + pair[1]) / 2.;
        let bins = (length / 2.).ceil() as usize;
        let mut heights = vec![Vec::new(); bins];
        for (c, p) in &cloud {
            if matches!(c, 2 | 7 | 9 | 18) || p.z <= base + 1. {
                continue;
            }
            let d = p.truncate() - pair[0];
            let station = d.dot(along);
            // Two survey posts either side of the mapped centre line.
            if (0. ..length).contains(&station) && d.dot(normal).abs() <= 2. {
                heights[(station / length * bins as f64) as usize].push(p.z - base);
            }
        }
        // Only spans with a measured crest at consecutive stations stand.
        let samples: Vec<_> = heights
            .iter_mut()
            .enumerate()
            .map(|(i, z)| {
                (!z.is_empty()).then(|| {
                    [
                        (i as f64 + 0.5) * length / bins as f64 - length / 2.,
                        quantile(z, 0.9),
                    ]
                })
            })
            .collect();
        for run in samples.split(Option::is_none) {
            if run.is_empty() {
                continue;
            }
            let mut section: Vec<_> = run.iter().flatten().copied().collect();
            let half_bin = length / bins as f64 / 2.;
            let mut start = section[0];
            start[0] -= half_bin;
            let mut end = *section.last().unwrap();
            end[0] += half_bin;
            section.insert(0, start);
            section.push(end);
            // The survey resolves the wall crest but not its two faces.
            // Represent the masonry as a 45 cm wall centred on the map edge.
            let ends = [middle - normal * 0.225, middle + normal * 0.225];
            parts.push(json!({"base":base,"ends":ends,"section":section,"roof_surface":"roofing"}));
        }
    }
    if parts.is_empty() {
        return Err("ruin has no measured standing walls".into());
    }
    Ok(parts)
}
