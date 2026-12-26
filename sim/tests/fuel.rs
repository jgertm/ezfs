//! Fuel burns off in flight: the mass, its place and its spread follow it,
//! tank by tank, and the engines stop when it is gone.

use flightlab::trim::{Problem, trim};
use glam::DVec3;
use sim::fuel::left;
use sim::mass::properties;
use sim::{Aircraft, Controls, DT, Earth, Part, State, powerplant, rates, step, telemetry};

const EARTH: Earth = Earth::SMOOTH;
const FLEET: [(&str, f64); 9] = [("b738", 120.0), ("crj7", 120.0), ("c172sp", 55.0), ("pa28", 57.0), ("sr22", 80.0), ("pc21", 110.0), ("f4u", 110.0), ("bf109", 100.0), ("t38a", 200.0)];
const POUND: f64 = 0.453_592_37;

fn aircraft(id: &str) -> Aircraft {
    flightlab::load(&format!("assets/aircraft/{id}/flight.json"))
}

fn cruise(ac: &Aircraft, speed: f64) -> (State, Controls) {
    let t = trim(ac, &EARTH, &Problem::level(1500.0, speed));
    assert!(t.converged);
    (t.state, t.controls)
}

/// Its state after each tenth of a second.
fn flown(ac: &Aircraft, start: State, c: &Controls, seconds: f64) -> Vec<State> {
    let tenth = |s: &State| (0..25).fold(*s, |s, _| step(ac, &EARTH, &s, c, DT));
    std::iter::successors(Some(start), |s| Some(tenth(s))).take((seconds * 10.0) as usize + 1).collect()
}

/// The loads of the aircraft as built, with `kg` in its tanks.
fn filled(ac: &Aircraft, kg: &[f64]) -> Aircraft {
    let l = ac.description.loading.as_ref().unwrap();
    let mut loads = sim::loading::loads(&l.reference);
    for (tank, kg) in ac.tanks.iter().zip(kg) {
        loads[tank.station] = *kg;
    }
    ac.load(&loads).unwrap()
}

#[test]
fn what_the_engines_burn_leaves_the_tanks_and_the_mass() {
    std::thread::scope(|scope| {
        for (id, speed) in FLEET {
            scope.spawn(move || {
                let ac = aircraft(id);
                let (start, c) = cruise(&ac, speed);
                let path = flown(&ac, start, &c, 60.0);
                let burnt: f64 = path[1..].iter().map(|s| powerplant(&ac, &EARTH, s, &c).fuel_flow * 0.1).sum();
                let end = path.last().unwrap();
                let used: f64 = end.used.iter().sum();
                assert!(used > 0.1 && (used / burnt - 1.0).abs() < 2e-3, "{id}: {used} kg of {burnt}");
                let now = properties(&ac, end);
                assert!((ac.mass - used - now.mass).abs() < 1e-9, "{id}");
                // From the pair of tanks alike, and the centre stays between.
                if ac.tanks.len() == 2 && ac.jets.is_empty() {
                    assert_eq!(end.used[0], end.used[1]);
                    assert!(now.centre.y.abs() < 1e-12, "{id}: {}", now.centre);
                }
            });
        }
    });
}

/// An aircraft that has burnt fuel is the one loaded with that much less:
/// `loading` takes the same loads out by another road, with every position
/// moved to the new centre of gravity.
#[test]
fn an_aircraft_with_burnt_fuel_is_one_loaded_with_less() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        let used: Vec<f64> = ac.tanks.iter().enumerate().map(|(i, t)| t.holds * [0.9, 0.3, 0.6][i]).collect();
        let less = filled(&ac, &ac.tanks.iter().zip(&used).map(|(t, used)| t.holds - used).collect::<Vec<_>>());
        let mut s = State { omega: DVec3::new(0.3, 0.1, -0.05), ..start };
        s.used[..used.len()].copy_from_slice(&used);
        let now = properties(&ac, &s);
        // To the rounding of the reference loading (`loading::validate`).
        assert!((now.mass - less.mass).abs() < 0.05 && (now.centre - less.cg).length() < 1e-3, "{id}: {now:?}");
        assert!(now.inertia.abs_diff_eq(less.inertia, 1e-3 * less.inertia.x_axis.x), "{id}: {} {}", now.inertia, less.inertia);
        // The same flight of the airframe, seen from the two centres.
        let moved = s.att * less.cg;
        let other = State { pos: s.pos + moved, vel: s.vel + s.att * s.omega.cross(less.cg), used: Default::default(), ..s };
        // The airframe alone: no damper steers the two.
        let c = Controls { roll: 0.2, pitch: 0.1, damper_off: true, ..c };
        let (a, b) = (flown(&ac, s, &c, 3.0), flown(&less, other, &c, 3.0));
        let (a, b) = (a.last().unwrap(), b.last().unwrap());
        let apart = (a.pos + a.att * less.cg - b.pos).length();
        // The more the centre moves, the more the steps of the two differ.
        let wide = (less.cg.length() / 0.1).max(1.0);
        assert!(apart < 0.1 * wide && a.att.angle_between(b.att) < 5e-3 * wide, "{id}: {apart} m, {} rad", a.att.angle_between(b.att));
    }
}

#[test]
fn a_heavy_wing_tank_rolls_the_aircraft_to_its_side() {
    for (id, speed) in [("c172sp", 55.0), ("pc21", 110.0)] {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        let roll = |kg: [f64; 2]| {
            let ac = filled(&ac, &kg);
            rates(&ac, &EARTH, &State { pos: start.pos + start.att * ac.cg, ..start }, &c).angular_acceleration.x
        };
        let full = ac.tanks[0].holds;
        let (left, even, right) = (roll([full, 0.0]), roll([0.5 * full, 0.5 * full]), roll([0.0, full]));
        assert!(left < even - 0.05 && right > even + 0.05, "{id}: {left} {even} {right}");
        // The moment of the fuel's weight, over the inertia.
        let arm = ac.tanks[1].at.y;
        let light = filled(&ac, &[0.0, full]);
        let expected = full * arm * 9.8 / light.inertia.x_axis.x;
        assert!(((right - even) / expected - 1.0).abs() < 0.15, "{id}: {} not {expected}", right - even);
    }
}

#[test]
fn an_engine_without_fuel_stops() {
    for id in ["c172sp", "pc21", "f4u"] {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, FLEET.iter().find(|f| f.0 == id).unwrap().1);
        let dry = filled(&ac, &vec![0.02; ac.tanks.len()]);
        let path = flown(&dry, start, &c, 20.0);
        let out = path.iter().position(|s| telemetry(&dry, &EARTH, s).fuel_out).unwrap_or_else(|| panic!("{id} flies on"));
        let run = powerplant(&dry, &EARTH, path.last().unwrap(), &c);
        assert!(run.fuel_flow < 1e-6 && run.power <= 0.05 * ac.engine.unwrap().rated_power(), "{id}: {run:?}");
        println!("{id}: out after {:.1} s", out as f64 / 10.0);
        // The rest of the tanks stay at nothing.
        assert_eq!(left(&dry, path.last().unwrap()), [0.0; 4]);
    }
}

/// The left engine of the T-38A runs on the forward tanks and the right on
/// the aft ones. One that is dry draws on the other's.
#[test]
fn each_jet_burns_its_own_fuel_first() {
    let ac = aircraft("t38a");
    let (start, c) = cruise(&ac, 200.0);
    let one = Controls { shut: [false, true, false, false], ..c };
    let end = *flown(&ac, start, &one, 30.0).last().unwrap();
    assert!(end.used[0] > 3.0 && end.used[1] < 0.02 * end.used[0], "{:?}", end.used);
    let uneven = filled(&ac, &[1.0, 200.0]);
    let end = *flown(&uneven, start, &c, 30.0).last().unwrap();
    assert!(left(&uneven, &end)[0] == 0.0 && powerplant(&uneven, &EARTH, &end, &c).jets[0].fuel_flow > 0.0);
    assert!(telemetry(&uneven, &EARTH, &end).fuel_low);
}

/// T.O. 1T-38A-1, section V: in solo flight the right (aft) system may not
/// have more than twice the fuel of the left, or the centre of gravity
/// passes the aft limit. The manual does not say where that is: the model's
/// limit is an estimate, and its tanks reach it within 1.5 % of the chord.
#[test]
fn the_t38a_reaches_its_aft_limit_where_the_manual_says() {
    let ac = aircraft("t38a");
    let l = ac.description.loading.as_ref().unwrap();
    for left in [300.0, 600.0, 900.0].map(|lb| lb * POUND) {
        let b = sim::loading::balance(l, ac.description.datum, &sim::loading::loads(&[91.0, 0.0, left, 2.0 * left]));
        let (_, aft) = l.envelopes[0].limits(b.mass);
        assert!((b.arm - aft).abs() < 0.015 * ac.chord, "{left} kg: {} m, not {aft}", b.arm);
    }
}

#[test]
fn a_leak_empties_one_tank_and_a_lost_wing_takes_its_fuel() {
    let ac = aircraft("c172sp");
    let (start, c) = cruise(&ac, 55.0);
    let holed = State { damage: start.damage.struck(&ac, Part::tank(0), 0.5), ..start };
    let end = *flown(&ac, holed, &c, 60.0).last().unwrap();
    assert!((end.used[0] - end.used[1] - 30.0).abs() < 0.1, "{:?}", end.used);
    assert!(properties(&ac, &end).centre.y > 0.03);
    let torn = State { damage: start.damage.struck(&ac, Part::LeftWing, 1.0), ..start };
    assert_eq!(left(&ac, &torn)[0], 0.0);
    assert_eq!(left(&ac, &torn)[1], ac.tanks[1].holds);
}
