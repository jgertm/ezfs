//! Flat banks of stadium lamps which stand clear of the grandstand roof.
use super::quantile;
use glam::{DVec2, DVec3};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Bank {
    outline: [DVec2; 4],
    pub bottom: f64,
    pub top: f64,
    supports: Vec<(DVec2, f64)>,
}

pub fn measure(points: &[DVec3], count: usize) -> Result<Vec<Bank>, String> {
    if count == 0 {
        return Ok(vec![]);
    }
    let mut heights = points.iter().map(|p| p.z).collect::<Vec<_>>();
    let crest = quantile(&mut heights, 0.9995).ok_or("no high returns")?;
    // The top four metres include the rectangular lamp heads. Three-metre
    // cells connect their separate fixtures. Reject isolated noise and insist
    // that the number of coherent arrays agrees with the operator's inventory.
    let mut cells = BTreeMap::new();
    for &p in points.iter().filter(|p| p.z >= crest - 4.0) {
        let k = ((p.x / 3.).floor() as i32, (p.y / 3.).floor() as i32);
        cells.entry(k).or_insert_with(Vec::new).push(p);
    }
    let mut banks = Vec::new();
    while let Some((&seed, _)) = cells.first_key_value() {
        let mut stack = vec![seed];
        let mut group = Vec::new();
        while let Some((x, y)) = stack.pop() {
            if let Some(v) = cells.remove(&(x, y)) {
                group.extend(v);
                for u in x - 1..=x + 1 {
                    for v in y - 1..=y + 1 {
                        if cells.contains_key(&(u, v)) {
                            stack.push((u, v));
                        }
                    }
                }
            }
        }
        if group.len() < 20 {
            continue;
        }
        let centre = group.iter().copied().sum::<DVec3>().truncate() / group.len() as f64;
        let mut diag = DVec2::ZERO;
        for p in &group {
            let d = p.truncate() - centre;
            diag += DVec2::new(d.x * d.x - d.y * d.y, 2. * d.x * d.y);
        }
        let axis = DVec2::from_angle(0.5 * diag.y.atan2(diag.x));
        let extent = |v: DVec2| {
            let mut x = group
                .iter()
                .map(|p| (p.truncate() - centre).dot(v))
                .collect::<Vec<_>>();
            [
                quantile(&mut x, 0.01).unwrap(),
                quantile(&mut x, 0.99).unwrap(),
            ]
        };
        let [a, b] = extent(axis);
        let [l, r] = extent(axis.perp());
        let outline =
            [[a, l], [b, l], [b, r], [a, r]].map(|[u, v]| centre + u * axis + v * axis.perp());
        let mut z = group.iter().map(|p| p.z).collect::<Vec<_>>();
        let bottom = quantile(&mut z, 0.02).unwrap();
        let top = quantile(&mut z, 0.98).unwrap();
        // Under each third of a bank the upper occupied surface beneath the
        // array gives its support level. Represent the steelwork by two posts.
        let supports = [1. / 3., 2. / 3.]
            .into_iter()
            .filter_map(|f| {
                let xy = centre + axis * (a + (b - a) * f);
                let mut z = points
                    .iter()
                    .filter(|p| p.truncate().distance_squared(xy) < 9. && p.z < bottom - 2.)
                    .map(|p| p.z)
                    .collect::<Vec<_>>();
                Some((xy, quantile(&mut z, 0.5)?))
            })
            .collect();
        banks.push(Bank {
            outline,
            bottom,
            top,
            supports,
        });
    }
    if banks.len() != count {
        return Err(format!(
            "{} lamp banks against the operator's {count} (crest {crest})",
            banks.len()
        ));
    }
    Ok(banks)
}
