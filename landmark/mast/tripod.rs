//! A three-legged broadcast tower. Stations, widths and horizontal trusses
//! are exterior measurements in the local survey frame, in metres.
use super::{Model, member};
use glam::DVec3;
use mast_description::Plan;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Tripod {
    /// Foot, waist, upper platform and antenna tip, in that order.
    pub legs: [[DVec3; 4]; 3],
    pub leg_width: f64,
    pub antenna_width: f64,
    pub platforms: Vec<Platform>,
    /// Start height above ground and material of every mapped paint band.
    pub bands: Vec<(f64, u16)>,
}

#[derive(Deserialize)]
pub struct Platform {
    /// Three horizontal beams, including any overhang beyond their junctions.
    pub beams: [[DVec3; 2]; 3],
    pub width: f64,
    pub depth: f64,
}

fn at(a: DVec3, b: DVec3, z: f64) -> DVec3 {
    a.lerp(b, (z - a.z) / (b.z - a.z))
}

impl Tripod {
    pub fn thickness(&self) -> f64 {
        self.platforms
            .iter()
            .map(|p| p.width.max(p.depth))
            .fold(self.leg_width.max(self.antenna_width), f64::max)
    }

    pub fn add(&self, model: &mut Model, plan: Plan) {
        let ground = self.legs.iter().map(|a| a[0].z).sum::<f64>() / 3.;
        let peak = self
            .legs
            .iter()
            .map(|a| a[3].z)
            .fold(f64::NEG_INFINITY, f64::max);
        // FAA AC 70/7460-1M, table 3-1: an odd number of bands, at
        // least seven and each at most 100 ft wide.
        let count = (((peak - ground) / 30.48).ceil() as u16).max(7) | 1;
        let width = (peak - ground) / f64::from(count);
        let deck = self.legs[0][2].z;
        let mut bands: Vec<_> = self.bands.iter().map(|&(z, m)| (ground + z, m)).collect();
        // The upper antennas have no mapped paint boundaries.
        for n in 0..count {
            let z = ground + width * f64::from(n);
            if z + width > deck {
                bands.push((z.max(deck), n % 2));
            }
        }
        let paint = |z: f64| bands[bands.partition_point(|&(h, _)| h <= z).saturating_sub(1)].1;
        let resolution = landmark_format::index::left_out(model.tolerance as f64);
        let origin = model.origin;
        let mut beam = |a: DVec3, b: DVec3, diameter: f64, color: u16| {
            if diameter >= resolution && a.distance(b) > 0.01 {
                model.sweeps.push(member(
                    origin,
                    plan.position(a),
                    plan.position(b),
                    diameter / 2.,
                    color,
                ));
            }
        };
        // Split the continuous chords on the FAA paint boundaries, including
        // where a leg bends or meets its narrower antenna.
        for leg in &self.legs {
            for (i, w) in leg.windows(2).enumerate() {
                let width = if i == 2 {
                    self.antenna_width
                } else {
                    self.leg_width
                };
                for (n, &(z, material)) in bands.iter().enumerate() {
                    let lo = if n == 0 { w[0].z } else { w[0].z.max(z) };
                    let hi = bands.get(n + 1).map_or(w[1].z, |&(h, _)| w[1].z.min(h));
                    if hi > lo {
                        let a = at(w[0], w[1], lo);
                        let b = at(w[0], w[1], hi);
                        if i == 2 || resolution >= width / 12. {
                            beam(a, b, width, material);
                        } else {
                            // Envelope of the triangular leg, with regular representative
                            // web panels. The airborne scan does not resolve the steel sections.
                            let radius = width / 2.;
                            let offsets = [
                                0.,
                                std::f64::consts::TAU / 3.,
                                2. * std::f64::consts::TAU / 3.,
                            ]
                            .map(|t| DVec3::new(t.cos() * radius, t.sin() * radius, 0.));
                            let panels = ((hi - lo) / width).ceil() as usize;
                            for k in 0..3 {
                                let o = offsets[k];
                                let next = offsets[(k + 1) % 3];
                                beam(a + o, b + o, width / 6., material);
                                for j in 0..panels {
                                    let (u, v) = if j % 2 == 0 { (o, next) } else { (next, o) };
                                    beam(
                                        a.lerp(b, j as f64 / panels as f64) + u,
                                        a.lerp(b, (j + 1) as f64 / panels as f64) + v,
                                        width / 12.,
                                        material,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        for platform in &self.platforms {
            for &[a, b] in &platform.beams {
                let half = DVec3::Z * platform.depth / 2.;
                let color = paint(a.z);
                // At flight distance replace the separate chords and their web
                // with the measured horizontal silhouette.
                if resolution >= platform.depth / 8. {
                    beam(a, b, platform.depth, color);
                    continue;
                }
                let side = (b - a).normalize().cross(DVec3::Z) * platform.width / 2.;
                for offset in [-side, side] {
                    let (start, end) = (a + offset, b + offset);
                    beam(start + half, end + half, platform.depth / 6., color);
                    beam(start - half, end - half, platform.depth / 6., color);
                    let panels = (a.distance(b) / platform.depth).ceil() as usize;
                    for j in 0..panels {
                        let v = if j % 2 == 0 { half } else { -half };
                        beam(
                            start.lerp(end, j as f64 / panels as f64) + v,
                            start.lerp(end, (j + 1) as f64 / panels as f64) - v,
                            platform.depth / 8.,
                            color,
                        );
                    }
                }
                beam(a - side + half, a + side + half, platform.depth / 6., color);
                beam(b - side + half, b + side + half, platform.depth / 6., color);
            }
        }
        // The cross ties between successive platforms are visible in the
        // owner's exterior photograph. Their diameters are unresolved.
        for pair in self.platforms.windows(2) {
            let z0 = pair[0].beams[0][0].z;
            let z1 = pair[1].beams[0][0].z;
            let station = |i: usize, z: f64| {
                let l = self.legs[i];
                if z <= l[1].z {
                    at(l[0], l[1], z)
                } else {
                    at(l[1], l[2], z)
                }
            };
            for i in 0..3 {
                let j = (i + 1) % 3;
                beam(
                    station(i, z0),
                    station(j, z1),
                    self.leg_width / 20.,
                    paint((z0 + z1) / 2.),
                );
                beam(
                    station(j, z0),
                    station(i, z1),
                    self.leg_width / 20.,
                    paint((z0 + z1) / 2.),
                );
            }
        }
    }
}
