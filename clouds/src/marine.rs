//! Where the marine layer goes over the land.
//!
//! The marine layer is cool air from the sea, capped by a warm
//! inversion; its top is a deck of stratus, and where the deck's base
//! is at the ground it is fog. Iacobellis and Cayan (2013, paragraph 51)
//! put what decides its reach plainly: "clouds extend inland only until
//! they meet land with an elevation as high as the cloud top height.
//! Thus, the inversion base height controls the vertical extent of
//! marine stratus, and this, together with coastal topography, controls
//! the inland penetration of these clouds." Here that is taken as it
//! stands, with two more things that follow from it:
//!
//! - **Spilling.** The cool air is heavier than the air above the
//!   inversion, and goes where water would go if the sea rose to the
//!   inversion: through every gap whose floor is below it, and over
//!   every ridge lower than it. `spill` is, for each point, the lowest
//!   height the sea would have to rise to to reach it, the greatest
//!   height along the lowest path there: a priority flood from the sea
//!   (Barnes, Lehman and Mulla, "Priority-flood: An optimal
//!   depression-filling and watershed-labeling algorithm for digital
//!   elevation models", Computers & Geosciences 62, 117, 2014). Beyond a
//!   sill the air runs down the far side as a current as deep as it was
//!   over the sill, its top following the ground: the top there is the
//!   ground plus the inversion less the sill (`field::marine_deck`).
//!   Air that comes down warms and its cloud evaporates, but its
//!   condensation level is a property of the air and does not move: the
//!   cloud stays where the current's top is above the deck's base, and
//!   so pours over a ridge and vanishes part way down the slope.
//! - **Burning off.** Over land in the sun the air is heated from below
//!   and its condensation level rises: the deck thins and lifts inland,
//!   and by day it retreats towards the sea (`base_rise`). Over water,
//!   cool in summer, much less.
//!
//! The map is worked out on the coarse level of the heightfield around
//! the camera (render's `Heightfield`), from the tiles' water and the
//! fetch: the sea it fills from is water the wind has crossed `SEA_FETCH`
//! of open water to reach, so that the open Pacific is a source and the
//! bay is reached through the Golden Gate.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use glam::DVec3;

use crate::Marine;

/// How much water the wind must have crossed to a point for it to be
/// the open sea the marine air comes from, m.
pub const SEA_FETCH: f64 = 40_000.0;

/// How much a kilometre over water counts towards burning off, as a
/// share of one over land: the bay in summer is a few degrees warmer
/// than the ocean, and heats the air over it a little; a choice.
pub const WATER_HEATING: f64 = 0.2;

/// The sensible heat the ground gives the air at noon with the sun
/// overhead, W/m²: of the order of a summer's day over dry land,
/// Stull's "few hundred" (An Introduction to Boundary Layer
/// Meteorology, 1988, section 1.6) taken low for a coast under a deck,
/// a choice. It goes with the sine of the sun's elevation, and is
/// nothing at night.
pub const NOON_HEATING: f64 = 150.0;

/// How far the condensation level rises for each kelvin the air warms
/// at the same moisture, m: Lawrence, "The Relationship between
/// Relative Humidity and the Dewpoint Temperature in Moist Air", BAMS
/// 86, 225 (2005), equation 24, about 125 m per kelvin of dewpoint
/// depression.
pub const LCL_PER_KELVIN: f64 = 125.0;

/// ρ c_p of air near the ground, J/(m³ K).
pub const AIR_HEAT_CAPACITY: f64 = 1.2 * 1005.0;

/// The slowest the marine air is taken to move inland, m/s: a calm day
/// still has a sea breeze.
pub const SLOWEST_BREEZE: f64 = 2.0;

/// How much the deck's top is lumped by its shapes, m.
pub const LUMPS: f64 = 40.0;

/// How soft the deck's top is, m.
pub const SOFT_TOP: f64 = 30.0;

/// How far the deck's base rises for each kilometre the air has come
/// over land, m: the air, `marine.inversion` deep, moving at `wind` m/s,
/// warms by the heat the ground gives it over the time it takes, and its
/// condensation level rises with it.
pub fn base_rise(marine: &Marine, wind: f64, sun_elevation: f64) -> f64 {
    let heating = NOON_HEATING * sun_elevation.sin().max(0.0);
    let speed = wind.max(SLOWEST_BREEZE);
    let kelvin_per_metre = heating / (AIR_HEAT_CAPACITY * marine.inversion.max(50.0) * speed);
    LCL_PER_KELVIN * kelvin_per_metre * 1000.0
}

/// What the map holds at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarineSample {
    /// The height the sea would have to rise to to reach it, m above
    /// mean sea level.
    pub spill: f64,
    /// The ground, m above mean sea level.
    pub ground: f64,
    /// How far the air has come from the sea, m: over land, and over
    /// water at `WATER_HEATING` the rate.
    pub distance: f64,
    /// 1 within the map, falling to 0 at its edge.
    pub reach: f64,
}

/// No sea reaches it.
pub const UNREACHED: f32 = 1.0e4;

/// The marine layer's map: `size` by `size` points `spacing` m apart on
/// the plane tangent at `origin`, along `east` and `north`, row by row
/// from the south, as the heightfield's coarse level lies.
#[derive(Clone, Debug, PartialEq)]
pub struct MarineMap {
    /// Where the map's centre is: ECEF, m.
    pub origin: DVec3,
    pub east: DVec3,
    pub north: DVec3,
    pub size: usize,
    pub spacing: f64,
    /// Spill, ground and distance at each point.
    pub points: Vec<[f32; 3]>,
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl MarineMap {
    /// The map at `at` (ECEF), between its points as a GPU filters them,
    /// and how far within it that is.
    pub fn sample(&self, at: DVec3) -> Option<MarineSample> {
        let rel = at - self.origin;
        let n = self.size as f64;
        let u = rel.dot(self.east) / (self.spacing * n) + 0.5;
        let v = rel.dot(self.north) / (self.spacing * n) + 0.5;
        let inside = (u - 0.5).abs().max((v - 0.5).abs());
        let reach = 1.0 - smoothstep(0.44, 0.49, inside);
        if reach <= 0.0 {
            return None;
        }
        // Texel centres at (i + 0.5) / n, clamped to the edge.
        let x = (u * n - 0.5).clamp(0.0, n - 1.0);
        let y = (v * n - 0.5).clamp(0.0, n - 1.0);
        let (i, j) = (x.floor() as usize, y.floor() as usize);
        let (i1, j1) = ((i + 1).min(self.size - 1), (j + 1).min(self.size - 1));
        let (fx, fy) = (x - i as f64, y - j as f64);
        let at = |a: usize, b: usize, c: usize| self.points[b * self.size + a][c] as f64;
        let lerp = |c: usize| (at(i, j, c) * (1.0 - fx) + at(i1, j, c) * fx) * (1.0 - fy) + (at(i, j1, c) * (1.0 - fx) + at(i1, j1, c) * fx) * fy;
        Some(MarineSample { spill: lerp(0), ground: lerp(1), distance: lerp(2), reach })
    }
}

/// The spill height and distance from the sea of each point of a grid
/// `size` points square, `spacing` m apart: `ground` its heights above
/// mean sea level, `water` whether each is water, `sea` whether each is
/// the open sea. Points no path reaches below `inversion` are
/// `UNREACHED` and their distance is 0.
///
/// The spill is a priority flood from the sea: points are taken lowest
/// spill first, and a neighbour's spill is the greater of its own height
/// and the spill of the point it was reached from. The distance is the
/// shortest way there, over land at full weight and over water at
/// `WATER_HEATING`, through points the air under `inversion` reaches: a
/// Dijkstra search from the sea over the same grid, eight neighbours to
/// a point.
pub fn build(size: usize, spacing: f64, ground: &[f32], water: &[bool], sea: &[bool], inversion: f64) -> Vec<[f32; 3]> {
    let n = size;
    let neighbours = |k: usize| {
        let (i, j) = ((k % n) as i64, (k / n) as i64);
        [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]
            .into_iter()
            .filter_map(move |(di, dj)| {
                let (a, b) = (i + di, j + dj);
                (a >= 0 && b >= 0 && a < n as i64 && b < n as i64).then(|| ((b as usize) * n + a as usize, ((di * di + dj * dj) as f64).sqrt()))
            })
    };
    // Heights as whole centimetres, for a heap of whole numbers.
    let key = |h: f64| (h * 100.0).round() as i64;
    let mut spill = vec![f64::INFINITY; n * n];
    let mut heap = BinaryHeap::new();
    for k in 0..n * n {
        if sea[k] {
            spill[k] = (ground[k] as f64).max(0.0);
            heap.push(Reverse((key(spill[k]), k)));
        }
    }
    while let Some(Reverse((_, k))) = heap.pop() {
        for (m, _) in neighbours(k) {
            let s = spill[k].max(ground[m] as f64);
            if s < spill[m] {
                spill[m] = s;
                heap.push(Reverse((key(s), m)));
            }
        }
    }
    let mut distance = vec![f64::INFINITY; n * n];
    let mut heap = BinaryHeap::new();
    for k in 0..n * n {
        if sea[k] && spill[k] < inversion {
            distance[k] = 0.0;
            heap.push(Reverse((0i64, k)));
        }
    }
    while let Some(Reverse((d, k))) = heap.pop() {
        if d > (distance[k] * 10.0).round() as i64 {
            continue;
        }
        for (m, length) in neighbours(k) {
            if spill[m] >= inversion {
                continue;
            }
            // Half of each point's way is over it.
            let weight = |p: usize| if water[p] { WATER_HEATING } else { 1.0 };
            let step = 0.5 * length * spacing * (weight(k) + weight(m));
            let to = distance[k] + step;
            if to < distance[m] {
                distance[m] = to;
                heap.push(Reverse(((to * 10.0).round() as i64, m)));
            }
        }
    }
    (0..n * n)
        .map(|k| {
            if spill[k] < inversion && distance[k].is_finite() {
                [spill[k] as f32, ground[k], distance[k] as f32]
            } else {
                [UNREACHED, ground[k], 0.0]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{MarineSetup, marine_deck, scales};
    use crate::Kind;

    /// A coast: sea on the west, then a ridge 600 m high running north
    /// and south with a gap 200 m deep in it, and a valley at 50 m
    /// beyond.
    fn coast() -> (usize, Vec<f32>, Vec<bool>) {
        let n = 64;
        let mut ground = vec![0.0f32; n * n];
        let mut water = vec![false; n * n];
        for j in 0..n {
            for i in 0..n {
                let k = j * n + i;
                ground[k] = match i {
                    0..=9 => {
                        water[k] = true;
                        0.0
                    }
                    10..=19 => 20.0 * (i - 9) as f32,
                    20..=23 if (28..36).contains(&j) => 200.0,
                    20..=23 => 600.0,
                    _ => 50.0,
                };
            }
        }
        (n, ground, water)
    }

    #[test]
    fn the_sea_spills_through_the_gap_and_not_over_the_ridge() {
        let (n, ground, water) = coast();
        let spacing = 480.0;
        let map = build(n, spacing, &ground, &water, &water, 427.0);
        let at = |i: usize, j: usize| map[j * n + i];
        // The slope facing the sea fills up to its own height.
        assert_eq!(at(15, 5)[0], ground[5 * n + 15]);
        // The ridge stands above it.
        assert_eq!(at(21, 5)[0], UNREACHED);
        // The valley beyond is reached over the gap's floor, and its air
        // came round through the gap, further than straight over the
        // ridge would be.
        let valley = at(40, 5);
        assert_eq!(valley[0], 200.0);
        assert!(valley[2] as f64 > (40.0 - 9.0) * spacing, "{valley:?}");
        // A higher inversion would take it over the ridge too.
        let high = build(n, spacing, &ground, &water, &water, 700.0);
        assert_eq!(high[5 * n + 21][0], 600.0);

        // The deck pours through the gap and down into the valley: its
        // top there is 227 m above the valley floor, 277 m, below the
        // inversion, and with the summer deck's base at 127 m, cloud
        // still fills the current's top 150 m. On the slope beyond the
        // ridge, where it meets the ground at the floor of the gap, all
        // of the deck is there.
        let setup = MarineSetup { marine: Marine::SUMMER, rise: 0.0, scales: scales(Kind::Stratocumulus), shape: [crate::field::ShapeEpoch { weight: 0.5, column: [0.0; 3], billow: [0.0; 3], detail: [0.0; 3], carry: crate::field::Carry { carry: glam::DVec3::ZERO, up: glam::DVec3::Z, radius: 6.4e6, spin: glam::DVec3::ZERO } }; 2] };
        let sample = |p: [f32; 3]| MarineSample { spill: p[0] as f64, ground: p[1] as f64, distance: p[2] as f64, reach: 1.0 };
        let (base, top) = marine_deck(&setup, sample(valley), 0.0).unwrap();
        assert!((base - 127.0).abs() < 1e-9 && (top - 277.0).abs() < 1e-9, "{base} {top}");
        let (_, top) = marine_deck(&setup, sample(at(21, 30)), 0.0).unwrap();
        assert!((top - 427.0).abs() < 1e-9, "{top}");
        // A valley under a sill 330 m high: the current is 97 m deep and
        // its top, 147 m above the sea, is above the base by 20 m.
        // Deeper down, none.
        let low = sample([330.0, 50.0, 0.0]);
        let (_, top) = marine_deck(&setup, low, 0.0).unwrap();
        assert!((top - 147.0).abs() < 1e-9);
        assert!(marine_deck(&setup, sample([400.0, 50.0, 0.0]), 0.0).is_none());
    }

    #[test]
    fn the_deck_burns_off_inland_by_day_and_not_by_night() {
        let noon = base_rise(&Marine::SUMMER, 5.0, 70f64.to_radians());
        // About 7 m a kilometre: a 300 m deck lifts off the ground and
        // thins away some 40 km inland.
        assert!((5.0..10.0).contains(&noon), "{noon}");
        assert_eq!(base_rise(&Marine::SUMMER, 5.0, -0.1), 0.0);
        assert!(base_rise(&Marine::SUMMER, 0.0, 1.0) > base_rise(&Marine::SUMMER, 10.0, 1.0));
    }
}
