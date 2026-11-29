//! Locate the two goals without identifying them by station. IFAB Law 1
//! gives a crossbar 2.44 m above the pitch and two posts 7.32 m apart.
use super::quantile;
use glam::{DVec2, DVec3};
use std::collections::BTreeMap;

pub fn centres(turf: &[DVec3], floor: f64) -> Result<[DVec2; 2], String> {
    let mut cells = BTreeMap::new();
    for p in turf.iter().filter(|p| (p.z - floor - 2.44).abs() < 0.16) {
        cells
            .entry((p.x.floor() as i32, p.y.floor() as i32))
            .or_insert_with(Vec::new)
            .push(p.truncate());
    }
    let mut candidates = Vec::new();
    while let Some((&seed, _)) = cells.first_key_value() {
        let mut group = Vec::new();
        let mut stack = vec![seed];
        while let Some((x, y)) = stack.pop() {
            if let Some(points) = cells.remove(&(x, y)) {
                group.extend(points);
                for u in x - 1..=x + 1 {
                    for v in y - 1..=y + 1 {
                        if cells.contains_key(&(u, v)) {
                            stack.push((u, v))
                        }
                    }
                }
            }
        }
        if group.len() < 12 {
            continue;
        }
        let centre = group.iter().sum::<DVec2>() / group.len() as f64;
        let moment = group
            .iter()
            .map(|p| {
                let d = *p - centre;
                DVec2::new(d.x * d.x - d.y * d.y, 2. * d.x * d.y)
            })
            .sum::<DVec2>();
        let axis = DVec2::from_angle(moment.y.atan2(moment.x) * 0.5);
        let mut xs = group.iter().map(|p| p.dot(axis)).collect::<Vec<_>>();
        let width = quantile(&mut xs, 0.99).unwrap() - quantile(&mut xs, 0.01).unwrap();
        if (width - 7.32).abs() < 1. {
            candidates.push((centre, axis, group))
        }
    }
    // Regulation-length pitches have opposing parallel goals 90–120 m
    // apart. The field-facing edge of each cluster is the goal line; the
    // net and rear supports also return at crossbar height behind the line.
    let mut pairs = Vec::new();
    for (i, (a, across, points)) in candidates.iter().enumerate() {
        for (b, other, opposite) in &candidates[i + 1..] {
            let d = b - a;
            let length = d.length();
            let along = d / length;
            if !(90.0..=120.0).contains(&length)
                || across.dot(along).abs() > 0.14
                || other.dot(along).abs() > 0.14
            {
                continue;
            }
            let centre = |points: &[DVec2], front: DVec2| {
                let cross = front.perp();
                let mut x = points.iter().map(|p| p.dot(cross)).collect::<Vec<_>>();
                let mut y = points.iter().map(|p| p.dot(front)).collect::<Vec<_>>();
                cross * ((quantile(&mut x, 0.01).unwrap() + quantile(&mut x, 0.99).unwrap()) * 0.5)
                    + front * quantile(&mut y, 0.95).unwrap()
            };
            pairs.push([centre(points, along), centre(opposite, -along)]);
        }
    }
    pairs
        .try_into()
        .map(|[pair]: [_; 1]| pair)
        .map_err(|v: Vec<_>| format!("found {} opposing goal pairs, expected one", v.len()))
}
