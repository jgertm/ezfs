//! Weight and balance: what is loaded where, and the mass, centre of
//! gravity and inertia that come of it.
//!
//! An aircraft's description may carry its loading data (`Loading`): the
//! empty aircraft as a mass at a point, the stations a load can go at,
//! and the limits on them, from its handbook. A loading is one load per
//! station, kg. The description's own mass, centre of gravity and
//! inertia are those of one loading, its `reference`; `Aircraft::load`
//! gives the aircraft with another.
//!
//! The inertia of another loading is the reference's with the reference
//! loads taken out and the new ones put in, each a point mass (a station
//! with two points, two half masses), all about the new centre of
//! gravity by the parallel axis theorem. So the reference loading gives
//! back the description's inertia exactly, and the change is right for
//! loads small against the aircraft, which is what people, baggage and
//! fuel are; what the empty airframe's own inertia is does not enter.

use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

use crate::fuel::Feed;

/// The most stations an aircraft may have: a loading is a fixed size.
pub const MAX_STATIONS: usize = 8;

/// A loading: kg at each station, in the order of `Loading::stations`.
pub type Loads = [f64; MAX_STATIONS];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Loading {
    /// The units the handbook gives loads and arms in, for showing them.
    pub units: Units,
    /// The empty aircraft: its mass, kg, and centre of gravity, in body
    /// axes from the reference centre of gravity.
    pub empty: PointMass,
    pub stations: Vec<Station>,
    /// The reference loading, kg per station: with the empty aircraft,
    /// the description's mass and centre of gravity.
    pub reference: Vec<f64>,
    /// Limits on several stations together, as on a shared floor.
    #[serde(default)]
    pub limits: Vec<Limit>,
    /// The centre of gravity envelopes, one per category.
    pub envelopes: Vec<Envelope>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Units {
    /// The name of the unit of mass, and one of it in kg.
    pub mass: String,
    pub mass_kg: f64,
    /// The name of the unit of arms, and one of it in m.
    pub arm: String,
    pub arm_m: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PointMass {
    pub mass: f64,
    pub at: DVec3,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Station {
    pub name: String,
    /// Where the load is, body axes, m: one point, or two (a pair of
    /// seats, a tank in each wing) that share it equally.
    pub at: Vec<DVec3>,
    /// The most the handbook allows here, kg.
    #[serde(default)]
    pub max: Option<f64>,
    /// A unit the load is counted in instead of mass, and one of it in
    /// kg: fuel in gallons or litres.
    #[serde(default)]
    pub unit: Option<(String, f64)>,
    /// A fuel tank, and what it feeds.
    #[serde(default)]
    pub tank: Option<Feed>,
    /// The second of two tanks that were one station, the one before it, in
    /// the loadings of older flights and addresses: `split`.
    #[serde(default)]
    pub halved: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Limit {
    pub name: String,
    /// Indices of `Loading::stations`.
    pub stations: Vec<usize>,
    /// kg.
    pub max: f64,
}

/// The centre of gravity's limits: arms (m aft of the datum) against
/// mass (kg), straight lines between the points, in rising mass. The
/// last point's mass is the most the category allows; below the first,
/// the first point's arm holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub name: String,
    pub forward: Vec<[f64; 2]>,
    pub aft: Vec<[f64; 2]>,
}

/// How a loading balances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    /// kg.
    pub mass: f64,
    /// The centre of gravity, body axes from the reference one, m.
    pub centre: DVec3,
    /// The same as an arm: m aft of the datum.
    pub arm: f64,
}

/// The loads as a fixed array, the rest zero.
pub fn loads(values: &[f64]) -> Loads {
    let mut loads = [0.0; MAX_STATIONS];
    for (load, value) in loads.iter_mut().zip(values) {
        *load = *value;
    }
    loads
}

/// A list of loads with one for each station: `values` itself, or those of
/// an older loading that had one station for a pair of tanks, halved
/// between the two. None if it is neither.
pub fn split(l: &Loading, values: &[f64]) -> Option<Vec<f64>> {
    let pairs = l.stations.iter().filter(|s| s.halved).count();
    if values.len() == l.stations.len() {
        return Some(values.to_vec());
    }
    if values.len() + pairs != l.stations.len() {
        return None;
    }
    let mut old = values.iter();
    let halved = |i: usize| l.stations.get(i).is_some_and(|s| s.halved);
    let mut out: Vec<f64> = Vec::new();
    for i in 0..l.stations.len() {
        out.push(if halved(i) { out[i - 1] } else { *old.next()? * if halved(i + 1) { 0.5 } else { 1.0 } });
    }
    Some(out)
}

/// The point masses of a loading: the empty aircraft and each load.
fn masses<'a>(l: &'a Loading, loads: &'a Loads) -> impl Iterator<Item = PointMass> + 'a {
    let stations = l.stations.iter().zip(loads).flat_map(|(station, &load)| {
        let share = load / station.at.len() as f64;
        station.at.iter().map(move |&at| PointMass { mass: share, at })
    });
    std::iter::once(l.empty).chain(stations)
}

/// The mass and centre of gravity of a loading. `datum` is where the
/// manufacturer's stations start, body axes.
pub fn balance(l: &Loading, datum: DVec3, loads: &Loads) -> Balance {
    let (mass, moment) = masses(l, loads).fold((0.0, DVec3::ZERO), |(m, s), p| (m + p.mass, s + p.at * p.mass));
    let centre = moment / mass;
    Balance { mass, centre, arm: datum.x - centre.x }
}

/// The inertia of point masses about `centre`, kg m^2.
pub(crate) fn point_inertia(points: impl Iterator<Item = PointMass>, centre: DVec3) -> DMat3 {
    points.fold(DMat3::ZERO, |sum, p| {
        let d = p.at - centre;
        sum + (DMat3::from_diagonal(DVec3::splat(d.length_squared())) - outer(d, d)) * p.mass
    })
}

fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// The inertia of a loading about its centre of gravity, from the
/// reference's `inertia` (about the reference centre of gravity).
pub fn inertia(l: &Loading, reference: DMat3, loads: &Loads) -> DMat3 {
    let before = super::loading::loads(&l.reference);
    let after = balance(l, DVec3::ZERO, loads).centre;
    reference - point_inertia(masses(l, &before), DVec3::ZERO) + point_inertia(masses(l, loads), after)
}

/// Linear interpolation along a polyline of `[mass, arm]`, held at its
/// ends.
fn arm_at(line: &[[f64; 2]], mass: f64) -> f64 {
    let (first, last) = (line[0], line[line.len() - 1]);
    if mass <= first[0] {
        return first[1];
    }
    if mass >= last[0] {
        return last[1];
    }
    let i = line.windows(2).position(|w| mass <= w[1][0]).unwrap_or(0);
    let ([m0, a0], [m1, a1]) = (line[i], line[i + 1]);
    a0 + (a1 - a0) * (mass - m0) / (m1 - m0)
}

impl Envelope {
    /// The most this category allows, kg.
    pub fn max_mass(&self) -> f64 {
        self.forward.iter().chain(&self.aft).map(|p| p[0]).fold(0.0, f64::max)
    }

    /// The forward and aft limits at a mass, m aft of the datum.
    pub fn limits(&self, mass: f64) -> (f64, f64) {
        (arm_at(&self.forward, mass), arm_at(&self.aft, mass))
    }

    pub fn holds(&self, b: &Balance) -> bool {
        let (forward, aft) = self.limits(b.mass);
        b.mass <= self.max_mass() && (forward..=aft).contains(&b.arm)
    }
}

/// What is wrong with a loading, in words, by the handbook's limits:
/// a station or a group of stations loaded beyond its maximum. The
/// envelopes are checked separately (`Envelope::holds`).
pub fn overloads(l: &Loading, loads: &Loads) -> Vec<String> {
    let stations = l.stations.iter().zip(loads).filter_map(|(s, &load)| {
        s.max.filter(|&max| load > max + 1e-9).map(|_| s.name.clone())
    });
    let limits = l.limits.iter().filter_map(|limit| {
        let total: f64 = limit.stations.iter().map(|&i| loads[i]).sum();
        (total > limit.max + 1e-9).then(|| limit.name.clone())
    });
    stations.chain(limits).collect()
}

/// Checks that loading data is whole and that its reference loading is
/// the description's: `mass` (kg), with the centre of gravity at the
/// origin.
pub fn validate(l: &Loading, mass: f64) -> Result<(), String> {
    if l.stations.len() > MAX_STATIONS {
        return Err(format!("{} loading stations; at most {MAX_STATIONS}", l.stations.len()));
    }
    if l.reference.len() != l.stations.len() {
        return Err("the reference loading needs one load per station".into());
    }
    if l.stations.iter().any(|s| s.at.is_empty()) || l.envelopes.iter().any(|e| e.forward.is_empty() || e.aft.is_empty()) {
        return Err("a loading station or envelope is empty".into());
    }
    if l.limits.iter().flat_map(|limit| &limit.stations).any(|&i| i >= l.stations.len()) {
        return Err("a loading limit names a station that is not there".into());
    }
    if l.stations.iter().filter(|s| s.tank.is_some()).count() > crate::fuel::MAX_TANKS || l.stations.iter().any(|s| s.tank.is_some() && s.at.len() != 1) {
        return Err(format!("a tank is at one point, and there are at most {}", crate::fuel::MAX_TANKS));
    }
    let b = balance(l, DVec3::ZERO, &loads(&l.reference));
    // A tenth of a pound, and a millimetre.
    if (b.mass - mass).abs() > 0.05 || b.centre.length() > 1e-3 {
        return Err(format!(
            "the reference loading is {:.2} kg at {:.4} m from the reference centre of gravity, not {mass:.2} kg at it",
            b.mass,
            b.centre
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loading() -> Loading {
        Loading {
            units: Units { mass: "kg".into(), mass_kg: 1.0, arm: "m".into(), arm_m: 1.0 },
            empty: PointMass { mass: 600.0, at: DVec3::new(1.0 / 6.0, 0.0, 0.0) },
            stations: vec![
                Station { name: "seats".into(), at: vec![DVec3::new(0.0, -0.5, 0.0), DVec3::new(0.0, 0.5, 0.0)], max: None, unit: None, tank: None, halved: false },
                Station { name: "hold".into(), at: vec![DVec3::new(-2.0, 0.0, 0.0)], max: Some(50.0), unit: None, tank: None, halved: false },
            ],
            reference: vec![200.0, 50.0],
            limits: vec![Limit { name: "everything".into(), stations: vec![0, 1], max: 255.0 }],
            envelopes: vec![Envelope { name: "normal".into(), forward: vec![[700.0, 0.9], [850.0, 1.0]], aft: vec![[700.0, 1.2], [850.0, 1.2]] }],
        }
    }

    #[test]
    fn the_reference_loading_balances_at_the_reference() {
        let l = loading();
        validate(&l, 850.0).unwrap();
        let b = balance(&l, DVec3::new(1.1, 0.0, 0.0), &loads(&l.reference));
        assert_eq!(b.mass, 850.0);
        assert!(b.centre.length() < 1e-12);
        assert!((b.arm - 1.1).abs() < 1e-12);
        let reference = DMat3::from_diagonal(DVec3::new(1000.0, 1500.0, 2200.0));
        assert!(inertia(&l, reference, &loads(&l.reference)).abs_diff_eq(reference, 1e-9));
    }

    #[test]
    fn taking_a_load_off_moves_the_centre_and_the_inertia_by_parallel_axes() {
        let l = loading();
        let reference = DMat3::from_diagonal(DVec3::new(1000.0, 1500.0, 2200.0));
        // Empty the hold: 50 kg 2 m behind the reference centre.
        let lighter = loads(&[200.0, 0.0]);
        let b = balance(&l, DVec3::ZERO, &lighter);
        assert_eq!(b.mass, 800.0);
        assert!((b.centre.x - 100.0 / 800.0).abs() < 1e-12, "{}", b.centre);
        // Pitch: less 50 kg at 2 m about the old centre, and the whole
        // 800 kg moved 0.125 m from it.
        let pitch = 1500.0 - 50.0 * 4.0 - 800.0 * 0.125 * 0.125;
        let got = inertia(&l, reference, &lighter);
        assert!((got.y_axis.y - pitch).abs() < 1e-9, "{} against {pitch}", got.y_axis.y);
        // Roll is about the x axis, which the hold is on.
        assert!((got.x_axis.x - 1000.0).abs() < 1e-9);
        assert!(got.x_axis.y.abs() < 1e-12 && got.x_axis.z.abs() < 1e-12);
    }

    #[test]
    fn an_older_loading_is_halved_between_a_pair_of_tanks() {
        let mut l = loading();
        l.stations.push(Station { halved: true, ..l.stations[1].clone() });
        assert_eq!(split(&l, &[200.0, 50.0]), Some(vec![200.0, 25.0, 25.0]));
        assert_eq!(split(&l, &[200.0, 50.0, 10.0]), Some(vec![200.0, 50.0, 10.0]));
        assert_eq!(split(&l, &[200.0]), None);
    }

    #[test]
    fn the_envelope_and_the_limits_are_checked() {
        let l = loading();
        let e = &l.envelopes[0];
        let at = |mass, arm| Balance { mass, centre: DVec3::ZERO, arm };
        assert!(e.holds(&at(850.0, 1.05)));
        assert!(!e.holds(&at(850.0, 0.95)), "forward of the limit at full weight");
        assert!(e.holds(&at(775.0, 0.95)), "the forward limit is a straight line");
        assert!(e.holds(&at(500.0, 0.9)), "the lowest limit holds below it");
        assert!(!e.holds(&at(851.0, 1.1)), "too heavy");
        assert!(!e.holds(&at(800.0, 1.21)), "aft of the limit");
        assert!(overloads(&l, &loads(&[200.0, 50.0])).is_empty());
        assert_eq!(overloads(&l, &loads(&[200.0, 60.0])), ["hold", "everything"]);
        assert_eq!(overloads(&l, &loads(&[230.0, 30.0])), ["everything"]);
    }
}
