//! Spins, and the ways out of them.
//!
//! The pilot's handbook of the F4U-1 (AN 01-45HA-1, 15 March 1945,
//! paragraph 17): "little difficulty was experienced in recovering from
//! spins of four turns in each direction in the clean condition", in 1 1/2
//! turns on average, with the rudder against the spin, the stick against
//! its forward stop and the ailerons against the spin. It does not say
//! whether the engine had power.

use sim::dynamics::DT;
use sim::{Aircraft, Controls, Earth, State, step, telemetry};

const HEIGHT: f64 = 5000.0;

/// The aircraft that go into a spin and are flown on the stick and the
/// rudder, the loads of the turns that they spin from, and how many of the
/// tries must be spins. An SR22 at 5 g is beyond its engine. The nose of
/// the T-38A comes down from a stall as the pull on the stick ends
/// (T.O. 1T-38A-1, section VI). A shard of the test takes one aircraft.
const SPUN: [(&str, &[f64], usize); 5] = [("f4u", &[1.0, 3.0, 5.0], 14), ("bf109", &[3.0, 5.0], 8), ("pc21", &[3.0, 5.0], 8), ("sr22", &[3.0], 4), ("t38a", &[3.0, 5.0], 0)];

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

/// A spin that a pilot flies into: from a turn at `g` just above the stall,
/// with the stick back and the pedal `way`, 1 right, for `turns`.
#[derive(Clone, Copy, Debug)]
struct Entry {
    g: f64,
    way: f64,
    throttle: f64,
    turns: f64,
}

#[derive(Clone, Copy, Debug)]
struct Spin {
    /// Turns before the recovery, positive to the right, and the angle of
    /// attack then, degrees.
    spun: f64,
    alpha: f64,
    /// Turns, seconds and metres until the wing flies and the nose has all
    /// but stopped. None: not in 40 s.
    out: Option<[f64; 3]>,
}

/// The rate of turn about the vertical, rad/s.
fn turning(s: &State) -> f64 {
    s.omega.dot(s.att.conjugate() * (sim::geodesy::local(s.pos).frame * glam::DVec3::Z))
}

fn spin(ac: &Aircraft, stall: f64, ailerons: f64, entry: Entry) -> Spin {
    let earth = &Earth::SMOOTH;
    let t = flightlab::trim::trim(ac, earth, &flightlab::trim::Problem::level(HEIGHT, 1.15 * stall * entry.g.sqrt()));
    assert!(t.converged, "{entry:?}");
    let start = flightlab::measure::forces(ac, &t);
    let mut s = t.state;
    let (mut spun, mut time) = (0.0f64, 0.0);
    let mut banked = entry.g <= 1.0;
    while time < 40.0 && spun.abs() < entry.turns {
        let q = telemetry(ac, earth, &s);
        banked |= q.roll * entry.way >= (1.0 / entry.g).acos();
        let c = if banked {
            Controls { pitch: 1.0, yaw: entry.way, roll: 0.0, throttle: entry.throttle, ..start }
        } else {
            Controls { pitch: 0.3, roll: entry.way, throttle: 1.0, ..start }
        };
        s = step(ac, earth, &s, &c, DT);
        if banked && q.alpha.to_degrees() > 18.0 {
            spun += turning(&s) * DT / std::f64::consts::TAU;
        }
        time += DT;
    }
    let q = telemetry(ac, earth, &s);
    let mut found = Spin { spun, alpha: q.alpha.to_degrees(), out: None };
    let (mut turns, mut calm) = (0.0f64, 0.0);
    for n in 0..(40.0 / DT) as usize {
        // Against the turn that there is, all of it from half a radian a second.
        // Held after the turn has stopped, they would spin it the other way.
        let against = (-2.0 * turning(&s)).clamp(-1.0, 1.0);
        s = step(ac, earth, &s, &Controls { pitch: -1.0, yaw: against, roll: ailerons * against, throttle: 0.0, ..start }, DT);
        turns += turning(&s) * DT / std::f64::consts::TAU;
        let now = telemetry(ac, earth, &s);
        calm = if now.alpha.abs() < 15f64.to_radians() && s.omega.z.abs() < 0.6 { calm + DT } else { 0.0 };
        if calm > 0.3 {
            found.out = Some([turns.abs(), n as f64 * DT, q.altitude - now.altitude]);
            break;
        }
    }
    found
}

/// The spins of one aircraft from turns at 1 g, 3 g and 5 g, or fewer,
/// each way, with the engine idle and at full power.
fn spins(id: &str, loads: &[f64], turns: &[f64]) -> Vec<(Entry, Spin)> {
    let ac = aircraft(id);
    let stall = flightlab::measure::stall_speed_steady(&ac, &Earth::SMOOTH, HEIGHT, 0.0);
    let mut entries = Vec::new();
    for &g in loads {
        for way in [-1.0, 1.0] {
            for throttle in [0.0, 1.0] {
                entries.extend(turns.iter().map(|&turns| Entry { g, way, throttle, turns }));
            }
        }
    }
    // "If full aileron deflection in the direction of the spin is not
    // maintained throughout the recovery, the spin recovery may be prolonged
    // or prevented" (T.O. 1T-38A-1, section VI). The others: against it.
    let ailerons = if id == "t38a" { -1.0 } else { 1.0 };
    let flown = laps::parallel::map(&entries, |_, &entry| spin(&ac, stall, ailerons, entry));
    let told: Vec<_> = entries.into_iter().zip(flown).collect();
    for (entry, spin) in &told {
        println!("{id} {entry:?}: {spin:.1?}");
    }
    told
}

#[test]
fn every_aircraft_leaves_a_spin() {
    for (id, loads, least) in shards::mine(SPUN.len()).map(|n| SPUN[n]) {
        let told = spins(id, loads, &[1.0, 4.0]);
        // It still spins for a pilot who wants it to.
        let spun: Vec<_> = told.iter().filter(|(entry, spin)| spin.spun.abs() >= entry.turns).collect();
        assert!(spun.len() >= least, "{id}: {} of {} spun", spun.len(), told.len());
        for (entry, spin) in &told {
            assert!(spin.out.is_some(), "{id} {entry:?}: {spin:?}");
        }
        if id == "f4u" {
            as_the_handbook_says(&spun);
        } else {
            // For these no measured recovery was found.
            assert!(told.iter().all(|(_, spin)| spin.out.unwrap()[0] < 3.0), "{id}: {told:?}");
        }
    }
}

/// The handbook's spins, and the same with full power, which held the F4U
/// flat for as long as it had height.
fn as_the_handbook_says(spun: &[&(Entry, Spin)]) {
    let idle: Vec<f64> = spun.iter().filter(|(entry, _)| entry.throttle == 0.0 && entry.turns == 4.0).map(|(_, spin)| spin.out.unwrap()[0]).collect();
    let mean = idle.iter().sum::<f64>() / idle.len() as f64;
    println!("{mean:.2} turns on average, 1.5 in the handbook");
    assert!(idle.len() >= 4 && mean < 1.5, "{idle:?}");
    assert!(spun.iter().all(|(_, spin)| spin.alpha < 80.0), "flat");
}
