//! Flat banks of stadium lamps which stand clear of the grandstand roof.
use super::lidar::{clusters, quantile};
use glam::{DVec2, DVec3};
use serde::Serialize;

#[derive(Serialize)]
pub struct Bank {
    outline: [DVec2; 4],
    pub bottom: f64,
    pub top: f64,
    supports: Vec<(DVec2, f64)>,
}

impl Bank {
    /// Takes the posts down to the ground, through a deck that they pass.
    pub fn found(&mut self, ground: impl Fn(DVec2) -> f64) {
        for (at, foot) in &mut self.supports {
            *foot = foot.min(ground(*at));
        }
    }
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
    let lamps = points.iter().copied().filter(|p| p.z >= crest - 4.0);
    let mut banks = Vec::new();
    for group in clusters(lamps, 3., |p| p.truncate()) {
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
        // array gives its deck (`Bank::found`). Represent the steelwork by two posts.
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
