//! What an aircraft weighs at an instant, and how the weight is spread:
//! as loaded, less the fuel that is gone and the parts that broke off.

use glam::{DMat3, DVec3};

use crate::aircraft::{Aircraft, Strip};
use crate::damage::{PARTS, Part};
use crate::loading::{PointMass, point_inertia};
use crate::state::State;

/// The mass and its spread. `State::pos` and every position in `Aircraft`
/// are from the centre of gravity as loaded, a point fixed in the
/// airframe: `centre` is where the centre of gravity is from there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Properties {
    /// kg.
    pub mass: f64,
    /// Body axes, m.
    pub centre: DVec3,
    /// About `centre`, kg m^2.
    pub inertia: DMat3,
    pub inertia_inverse: DMat3,
}

/// The least that is left of each moment of inertia. The masses of the
/// parts are estimates, and an aircraft's own inertia is not made of them.
const LEAST_INERTIA: f64 = 0.25;

pub fn properties(ac: &Aircraft, s: &State) -> Properties {
    let left = crate::fuel::left(ac, s);
    let used = |i: usize, tank: &crate::fuel::Tank| PointMass { mass: tank.holds - left[i], at: tank.at };
    let whole = Properties { mass: ac.mass, centre: DVec3::ZERO, inertia: ac.inertia, inertia_inverse: ac.inertia_inverse };
    let parts = if s.damage.is_whole() { &[] } else { &Part::ALL[..] };
    let lost = || {
        let parts = parts.iter().map(|&p| {
            let part = ac.part_masses[p as usize];
            PointMass { mass: part.mass * (1.0 - s.damage.there(p)), ..part }
        });
        parts.chain(ac.tanks.iter().enumerate().map(|(i, tank)| used(i, tank))).filter(|m| m.mass > 0.0)
    };
    let (gone, moment) = lost().fold((0.0, DVec3::ZERO), |(m, at), p| (m + p.mass, at + p.at * p.mass));
    if gone == 0.0 {
        return whole;
    }
    let mass = ac.mass - gone;
    let centre = -moment / mass;
    let less = point_inertia(lost(), DVec3::ZERO) + point_inertia(std::iter::once(PointMass { mass, at: centre }), DVec3::ZERO);
    let most = (0..3).map(|i| (1.0 - LEAST_INERTIA) * ac.inertia.col(i)[i] / less.col(i)[i].max(1e-9)).fold(1.0, f64::min);
    let inertia = ac.inertia - less * most;
    Properties { mass, centre, inertia, inertia_inverse: inertia.inverse() }
}

/// The mass of each part that can leave the aircraft, by `Part as usize`,
/// and where it is.
///
/// Raymer, "Aircraft Design: A Conceptual Approach", 2nd edition, table
/// 15.2, by exposed area and take-off weight: 2.5, 2 and 2 lb/ft^2 for the
/// wing, the horizontal and the vertical tail of a general aviation
/// aircraft, and 9, 4 and 5.3 lb/ft^2 for a fighter's; the gear 5.7 % and
/// 3.3 % of the weight, 85 % of it in the main legs. An aircraft counts as
/// the second kind above a wing loading of 150 kg/m^2. Control surfaces
/// are in the mass of what they hang on, and leave without any.
pub(crate) fn part_masses(mass: f64, wing_area: f64, strips: &[Strip], contacts: &[crate::aircraft::Contact], rotor: &crate::propulsion::Rotor, helicopter: Option<&crate::helicopter::Helicopter>) -> [PointMass; PARTS] {
    const POUND_PER_SQUARE_FOOT: f64 = 4.882_43;
    let heavy = mass / wing_area > 150.0;
    let [wing, tail, fin, gear] = if heavy { [9.0, 4.0, 5.3, 0.033] } else { [2.5, 2.0, 2.0, 0.057] };
    let mut masses = [PointMass { mass: 0.0, at: DVec3::ZERO }; PARTS];
    let mut add = |part: Part, m: f64, at: DVec3| {
        let p = &mut masses[part as usize];
        let sum = p.mass + m;
        if sum > 0.0 {
            *p = PointMass { mass: sum, at: (p.at * p.mass + at * m) / sum };
        }
    };
    for s in strips {
        let per_area = match s.part {
            Part::Fin => fin,
            Part::LeftTail | Part::RightTail => tail,
            _ => wing,
        };
        // The middle of the chord is a quarter of it behind `at`.
        add(s.part, per_area * POUND_PER_SQUARE_FOOT * s.area, s.at + s.chord_dir * (0.25 * s.chord));
    }
    for (k, part) in contacts.iter().map(|k| (k, k.part())).filter(|(_, part)| part.is_gear()) {
        add(part, mass * gear * if part == Part::CentreGear { 0.15 } else { 0.425 }, k.pos);
    }
    if rotor.present() {
        // A radius of gyration of 0.45 of the radius, for the propeller.
        add(Part::Propeller, rotor.inertia / (0.45 * rotor.radius).powi(2), rotor.hub);
    }
    for (part, disc) in helicopter.into_iter().flat_map(|h| [(Part::MainRotor, &h.main), (Part::TailRotor, &h.tail)]) {
        // The blades, each an even rod from the hub.
        add(part, disc.blades * 3.0 * disc.inertia / disc.radius.powi(2), disc.hub);
    }
    masses
}
