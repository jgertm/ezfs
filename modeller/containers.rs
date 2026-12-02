//! Conservative storage grids clipped to mapped terminal parcels and corridors.
//! Nominal 40 ft dry boxes: 12.192 m long, 2.438 m wide, height rounded
//! to 2.59 m. BIC size codes (40 ft / 8 ft / 8 ft 6 in):
//! https://www.bic-code.org/size-type-code/
//! Block pitches, setbacks, fill and tier distribution are scenery choices,
//! not measured terminal operating specifications.
use super::Survey;
use glam::{DVec2, DVec3};
use landmark_format::mesh::Model;
use serde::Deserialize;
#[derive(Deserialize)]
pub struct Yard {
    pub id: i64,
    outline: Vec<[f64; 2]>,
}
#[derive(Deserialize)]
pub struct Exclusion {
    points: Vec<[f64; 2]>,
    building: bool,
}
fn inside(ring: &[[f64; 2]], p: DVec2) -> bool {
    let mut yes = false;
    for w in ring.windows(2) {
        let [a, b] = [DVec2::from_array(w[0]), DVec2::from_array(w[1])];
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            yes = !yes;
        }
    }
    yes
}
fn distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-12)).clamp(0., 1.))
}
fn clear(s: &Survey, yard: &Yard, exclusions: &[&Exclusion], p: DVec2, margin: f64) -> bool {
    inside(&yard.outline, p)
        && yard
            .outline
            .windows(2)
            .all(|w| distance(p, w[0].into(), w[1].into()) > margin + 12.)
        && s.berths.iter().all(|b| {
            let a = DVec2::new(b.at[0], b.at[1]);
            distance(p, a, a + DVec2::from_array(b.along) * b.length) > 85. + margin
        })
        && exclusions.iter().all(|e| {
            (!e.building || !inside(&e.points, p))
                && e.points.windows(2).all(|w| {
                    distance(p, w[0].into(), w[1].into())
                        > margin + if e.building { 8. } else { 10. }
                })
        })
}
pub fn make(model: &mut Model, s: &Survey, tolerance: f64) {
    model.origin = s.plan.origin();
    let mut count = 0;
    let mut slots = 0;
    let height = s
        .berths
        .iter()
        .map(|b| geodesy::from_ecef(s.plan.position(DVec3::from_array(b.at))).height)
        .sum::<f64>()
        / s.berths.len() as f64;
    // Distinctive muted oxide, blue, green and grey sheet steel. No geometry
    // corrugations: the shared material supplies ribs at close distances.
    for yard in &s.storage {
        let axis = yard
            .outline
            .windows(2)
            .map(|w| DVec2::from_array(w[1]) - DVec2::from_array(w[0]))
            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .unwrap()
            .normalize();
        let cross = axis.perp();
        let project = |p: [f64; 2]| {
            let p = DVec2::from_array(p);
            DVec2::new(p.dot(axis), p.dot(cross))
        };
        let lo = yard
            .outline
            .iter()
            .map(|&p| project(p))
            .reduce(DVec2::min)
            .unwrap();
        let hi = yard
            .outline
            .iter()
            .map(|&p| project(p))
            .reduce(DVec2::max)
            .unwrap();
        // Broad-phase once per parcel, keeping the expensive corridor checks local.
        let exclusions: Vec<_> = s
            .exclusions
            .iter()
            .filter(|e| {
                let bounds = e.points.iter().map(|&p| project(p)).fold(
                    (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
                    |(lo, hi), p| (lo.min(p), hi.max(p)),
                );
                bounds.1.x + 20. >= lo.x
                    && bounds.0.x - 20. <= hi.x
                    && bounds.1.y + 20. >= lo.y
                    && bounds.0.y - 20. <= hi.y
            })
            .collect();
        for bay in (lo.x / 64.).floor() as i32..=(hi.x / 64.).ceil() as i32 {
            for row in (lo.y / 31.).floor() as i32..=(hi.y / 31.).ceil() as i32 {
                for col in 0..4 {
                    for lane in 0..6 {
                        let u = f64::from(bay) * 64. + f64::from(col) * 12.6;
                        let v = f64::from(row) * 31. + f64::from(lane) * 2.9;
                        let p = axis * u + cross * v;
                        // Place key is an earth-fixed ECEF lattice, independent of iteration.
                        let mut ground = geodesy::from_ecef(s.plan.position(p.extend(0.)));
                        ground.height = height;
                        let ecef = geodesy::to_ecef(ground);
                        let base = s.plan.of(ecef).z;
                        let cell = noise::Point::new(noise::volume(ecef, 1.)).cell;
                        let hash = |channel| {
                            noise::xxh32(
                                noise::CONTAINER_STORAGE.key().0,
                                &[cell[0] as u32, cell[1] as u32, cell[2] as u32, channel],
                            )
                        };
                        if hash(0) % 100 >= 72 || !clear(s, yard, &exclusions, p, 6.6) {
                            continue;
                        }
                        slots += 1;
                        let tiers = 1 + hash(1) % 4;
                        let x = s.plan.east() * axis.x + s.plan.north() * axis.y;
                        let y = s.plan.east() * cross.x + s.plan.north() * cross.y;
                        let layers = if tolerance >= 5. { 1 } else { tiers };
                        for tier in 0..layers {
                            let h = if layers == 1 {
                                f64::from(tiers) * 2.59
                            } else {
                                2.59
                            };
                            let centre = s.plan.position(DVec3::new(
                                p.x,
                                p.y,
                                base + f64::from(tier) * 2.59 + h / 2.,
                            ));
                            let first_template = model.templates.len();
                            let first_sweep = model.sweeps.len();
                            {
                                let mut beam = gantry::members(
                                    model,
                                    y,
                                    s.plan.up(),
                                    0.,
                                    80 + (hash(2 + tier) % 4) as u8,
                                );
                                beam(centre - x * 6.096, centre + x * 6.096, 2.438, h - 0.06);
                            }
                            // Templates contain only the profile/material; reuse them across
                            // all boxes so the wire format's u16 template space stays bounded.
                            let added = model.templates.split_off(first_template);
                            for (i, template) in added.into_iter().enumerate() {
                                let index = model
                                    .templates
                                    .iter()
                                    .position(|t| *t == template)
                                    .unwrap_or_else(|| {
                                        model.templates.push(template);
                                        model.templates.len() - 1
                                    });
                                for sweep in &mut model.sweeps[first_sweep..] {
                                    if sweep.template as usize == first_template + i {
                                        sweep.template = index as u16;
                                    }
                                }
                            }
                            count += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!("container storage: {slots} occupied slots, {count} boxes, tolerance {tolerance} m");
}
