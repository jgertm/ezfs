//! Locate glazing in a metal roof by contiguous weak or absent building
//! returns. Threshold relative to *this roof*, since the flights differ in
//! intensity. Reject narrow seams and the open area outside the eaves.
use glam::DVec2;
use landmark::plan::inside;
use std::collections::{BTreeMap, BTreeSet};
const SIDE: f64 = 0.6;
#[derive(Default)]
pub struct Raster(BTreeMap<(i32, i32), (u64, u32)>);
impl Raster {
    pub fn add(&mut self, p: DVec2, intensity: u16) {
        let c = self
            .0
            .entry(((p.x / SIDE).floor() as i32, (p.y / SIDE).floor() as i32))
            .or_default();
        c.0 += u64::from(intensity);
        c.1 += 1;
    }
    pub fn windows(&self, bounds: &[[f64; 2]]) -> Vec<Vec<DVec2>> {
        let mut values: Vec<_> = self.0.values().map(|&(s, n)| s / n as u64).collect();
        if values.is_empty() {
            return vec![];
        }
        let mid = values.len() / 2;
        let cut = *values.select_nth_unstable(mid).1 / 2;
        let lo = bounds
            .iter()
            .copied()
            .map(DVec2::from_array)
            .reduce(DVec2::min)
            .unwrap()
            / SIDE;
        let hi = bounds
            .iter()
            .copied()
            .map(DVec2::from_array)
            .reduce(DVec2::max)
            .unwrap()
            / SIDE;
        let xy = |(x, y): (i32, i32)| (DVec2::new(x as f64, y as f64) + 0.5) * SIDE;
        let mut dark = BTreeSet::new();
        for y in lo.y.floor() as i32..=hi.y.ceil() as i32 {
            for x in lo.x.floor() as i32..=hi.x.ceil() as i32 {
                if self
                    .0
                    .get(&(x, y))
                    .is_none_or(|&(s, n)| s / (n as u64) < cut)
                    && inside(bounds, xy((x, y)))
                {
                    dark.insert((x, y));
                }
            }
        }
        let mut windows = vec![];
        while let Some(seed) = dark.pop_first() {
            let mut queue = vec![seed];
            let mut pts = vec![];
            let mut edge = false;
            while let Some((x, y)) = queue.pop() {
                pts.push(xy((x, y)));
                for k in [(x - 1, y), (x + 1, y), (x, y + 1), (x, y - 1)] {
                    if dark.remove(&k) {
                        queue.push(k)
                    } else if !inside(bounds, xy(k)) {
                        edge = true
                    }
                }
            }
            if edge || pts.len() < 6 {
                continue;
            }
            let centroid = pts.iter().sum::<DVec2>() / pts.len() as f64;
            let extreme = |direction: DVec2| {
                *pts.iter()
                    .max_by(|a, b| a.dot(direction).total_cmp(&b.dot(direction)))
                    .unwrap()
            };
            // Three outside corners from the component, and its measured area.
            // The central multi-panel atrium may have four or more corners.
            let mut hull = vec![];
            for i in 0..24 {
                let p = extreme(DVec2::from_angle(i as f64 * std::f64::consts::TAU / 24.));
                if !hull.contains(&p) {
                    hull.push(p);
                }
            }
            if hull.len() < 3 {
                continue;
            }
            let area = building::shape::signed_area2(
                &hull.iter().map(|p| p.to_array()).collect::<Vec<_>>(),
            )
            .abs()
                / 2.;
            let diameter = hull.iter().map(|p| p.distance(centroid)).fold(0., f64::max) * 2.;
            if area <= 0.
                || area / diameter.powi(2) < 0.12
                || (pts.len() as f64) * SIDE * SIDE / area < 0.5
            {
                continue;
            }
            let scale = ((pts.len() as f64) * SIDE * SIDE / area).sqrt();
            windows.push(
                hull.into_iter()
                    .map(|p| centroid + (p - centroid) * scale)
                    .collect(),
            );
        }
        windows
    }
}
