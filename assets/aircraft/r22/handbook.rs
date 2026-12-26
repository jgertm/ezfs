//! The R22 against its published figures: every figure in `reference/` that
//! the simulation can be asked for, with how to measure it and how far off it
//! may be. No figure here is fitted to: `flight.toml` says where its numbers
//! come from.

use flightlab::fitting::Check;
use flightlab::hover;
use flightlab::reference::Reference;
use flightlab::{Day, FOOT, KNOT, POUND};
use sim::propulsion::Engine;
use sim::steady::{Hold, steady};
use sim::telemetry::drive;
use sim::{Aircraft, Controls, Earth, Geodetic, State};

const HORSEPOWER: f64 = 745.7;
const INHG: f64 = 3386.39;
/// The hub's place over the skids' soles is in the model: the centre of
/// gravity stands this high on them, m.
const STANDS: f64 = 1.22;

fn aloft(pressure_altitude_ft: f64, day: Day) -> (Day, f64) {
    let height = pressure_altitude_ft * FOOT;
    (Day { elevation: height - 1000.0, ..day }, height)
}

fn standard(altitude_ft: f64) -> f64 {
    15.0 - 1.98 * altitude_ft / 1000.0
}

/// Steady level flight, and the engine's power, hp.
fn level(ac: &Aircraft, earth: &Earth, height: f64, speed: f64) -> Option<(f64, State, Controls)> {
    hover::power(ac, earth, height, speed, 0.0).map(|(p, s, c)| (p / HORSEPOWER, s, c))
}

/// Steady flight without the engine: the state and the climb, m/s.
fn glide(ac: &Aircraft, earth: &Earth, height: f64, speed: f64, collective: f64) -> Option<(State, f64)> {
    let at = State::at(Geodetic { height, ..flightlab::site() }, 0.0, 0.0);
    let (s, _) = steady(ac, earth, &at, &Controls::default(), [speed, 0.0], Hold::Collective(collective))?;
    let up = sim::geodesy::local(s.pos).frame.conjugate() * s.vel;
    Some((s, -up.z))
}

/// The aircraft in the damp air that the charts of a piston helicopter are
/// for, and what is left of a power there: 80 % relative humidity in a
/// standard atmosphere (14 CFR 27.45(d)). The vapour takes the place of air,
/// and the engine's friction stays.
fn damp(ac: &Aircraft, altitude_ft: f64) -> (Aircraft, f64) {
    let air = sim::atmosphere::air(altitude_ft * FOOT, 0.0);
    let celsius = air.temperature - 273.15;
    // Saturation: Magnus's formula, O. A. Alduchov and R. E. Eskridge (1996).
    let vapour = 0.8 * 610.94 * (17.625 * celsius / (celsius + 243.04)).exp();
    let mut ac = ac.clone();
    let Some(Engine::Piston(p)) = &mut ac.engine else { return (ac, 1.0) };
    let left = 1.0 - vapour / air.pressure / (1.0 - p.friction);
    p.rated_power *= left;
    (ac, left)
}

/// The highest pressure altitude, ft, at which it hovers with take-off power.
fn ceiling(hovers: impl Fn(f64) -> bool) -> Option<f64> {
    let (mut low, mut high) = (0.0, 16000.0);
    if !hovers(low) || hovers(high) {
        return None;
    }
    while high - low > 20.0 {
        let middle = 0.5 * (low + high);
        if hovers(middle) { low = middle } else { high = middle }
    }
    Some(low)
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();
    let takeoff = r.value("level", "takeoff_power_hp");
    let continuous = r.value("level", "continuous_power_hp");

    // One per cent of power is some 700 ft of ceiling. The drag of the blades
    // is known no better than that (flight.toml, `sections.main_blade`).
    for row in r.table("hover_ceiling_oge").rows() {
        let (celsius, feet) = (row.get("temperature_c"), row.get("pressure_altitude_ft"));
        checks.push(Check::new(format!("hover ceiling out of ground effect, {celsius:.0} C"), "ft", feet, 1000.0, false, move |ac, _| {
            ceiling(|at| {
                let (day, height) = aloft(at, Day::at_temperature(at, celsius));
                let (ac, left) = damp(ac, at);
                day.earth(|earth| level(&ac, earth, height, 0.0).is_some_and(|(p, ..)| p <= takeoff * left))
            })
        }));
    }
    let (feet, skids) = (r.value("hover", "ceiling_ige_ft"), r.value("hover", "skid_height_ft") * FOOT);
    checks.push(Check::new("hover ceiling in ground effect, standard day", "ft", feet, 1000.0, false, move |ac, _| {
        ceiling(|at| {
            let day = Day { elevation: at * FOOT, temperature_offset: 0.0 };
            let (ac, left) = damp(ac, at);
            day.earth(|earth| level(&ac, earth, at * FOOT + skids + STANDS, 0.0).is_some_and(|(p, ..)| p <= takeoff * left))
        })
    }));

    for row in r.table("level_flight").rows() {
        let knots = row.get("airspeed_kcas");
        let altitude = row.get("pressure_altitude_ft");
        // The air of the density altitude at that pressure altitude: 120 ft a
        // degree.
        let celsius = standard(altitude) + (row.get("density_altitude_ft") - altitude) / 118.8;
        let fly = move |ac: &Aircraft| -> Option<(f64, f64, f64, f64, f64)> {
            // The aircraft of that year: 1300 lb, and an engine of 160 HP. The
            // survey looks for the most teetering, and that is with the centre
            // of gravity at its forward limit, FS 95.8 (poh:6-4).
            let mut ac = ac.loaded(1300.0 * POUND, ac.description.datum.x - 95.8 * 0.0254);
            if let Some(Engine::Piston(p)) = &mut ac.engine {
                p.rated_power *= 160.0 / 180.0;
            }
            let (day, height) = aloft(altitude, Day::at_temperature(altitude, celsius));
            day.earth(|earth| {
                let air = sim::atmosphere::air(height, day.temperature_offset);
                let speed = knots * KNOT * (1.225 / air.density).sqrt();
                let (_, s, c) = level(&ac, earth, height, speed)?;
                let h = ac.helicopter.as_ref()?;
                let d = &h.description.main;
                let blade = d.collective[0] + (d.collective[1] - d.collective[0]) * c.throttle;
                Some((
                    drive(&ac, earth, &s, &c)?.manifold / INHG,
                    blade.to_degrees(),
                    50.0 * (1.0 + s.rotors.cyclic.y),
                    s.rotors.tilt.length().to_degrees(),
                    50.0 * (1.0 + s.rotors.cyclic.x),
                ))
            })
        };
        let mut add = |name: &str, unit, value: f64, tolerance: f64, pick: fn((f64, f64, f64, f64, f64)) -> f64| {
            checks.push(Check::new(format!("{name}, {knots:.0} KCAS"), unit, value, tolerance, false, move |ac, _| fly(ac).map(pick)));
        };
        add("manifold pressure", "inHg", row.get("manifold_pressure_inhg"), 1.5, |f| f.0);
        add("collective", "deg", row.get("collective_deg"), 1.0, |f| f.1);
        add("right stick", "%", row.get("right_stick_percent"), 10.0, |f| f.2);
        // FINDING: it grows with the speed in the survey, and shrinks in the
        // model.
        add("teeter", "deg", row.get("teeter_deg"), 3.0, |f| f.3);
        if let Some(at) = r.table("forward_stick").rows().find(|x| x.get("airspeed_kcas") == knots) {
            add("forward stick", "%", at.get("forward_stick_percent"), 10.0, |f| f.4);
        }
    }

    let vh = r.value("level", "vh_ktas");
    checks.push(Check::new("greatest level speed, continuous power, sea level", "KTAS", vh, 0.04 * vh, false, move |ac, _| {
        let (day, height) = aloft(0.0, Day::STANDARD);
        day.earth(|earth| {
            let (mut low, mut high) = (60.0, 130.0);
            while high - low > 0.1 {
                let middle = 0.5 * (low + high);
                if level(ac, earth, height, middle * KNOT).is_some_and(|(p, ..)| p <= continuous) { low = middle } else { high = middle }
            }
            Some(low)
        })
    }));

    // The limit of continuous power as manifold pressure is the engine alone.
    // FINDING: the model's engine loses more with height than the chart's.
    for row in r.table("limit_manifold_pressure").rows().filter(|x| [0.0, 4000.0, 8000.0].contains(&x.get("pressure_altitude_ft")) && [-20.0, 0.0, 20.0].contains(&x.get("temperature_c"))) {
        let (feet, celsius) = (row.get("pressure_altitude_ft"), row.get("temperature_c"));
        checks.push(Check::new(format!("manifold pressure of 124 hp, {feet:.0} ft, {celsius:.0} C"), "inHg", row.get("manifold_pressure_inhg"), if feet > 4000.0 { 1.5 } else { 1.0 }, false, move |ac, _| {
            let engine = ac.engine?;
            let Engine::Piston(piston) = engine else { return None };
            let day = Day::at_temperature(feet, celsius);
            let air = sim::atmosphere::air(feet * FOOT, day.temperature_offset);
            let speed = ac.helicopter.as_ref()?.description.throttle.speed;
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..30 {
                let middle = 0.5 * (low + high);
                if piston.torque(middle, speed, &air, 0.0, true) * speed < continuous * HORSEPOWER { low = middle } else { high = middle }
            }
            Some(engine.manifold_pressure(low, speed, &air, 0.0) / INHG)
        }));
    }

    // Without power.
    let a = |key| r.value("autorotation", key);
    let (knots, percent, ratio) = (a("glide_kias"), a("glide_rotor_percent"), a("glide_ratio"));
    checks.push(Check::new("glide ratio at 75 KIAS and 90 % rotor speed", "", ratio, 0.5, false, move |ac, _| {
        let (day, height) = aloft(1000.0, Day::STANDARD);
        day.earth(|earth| {
            let speed = knots * KNOT;
            let (mut low, mut high) = (0.0, 0.6);
            let turned = |c: f64| glide(ac, earth, height, speed, c).map(|(s, climb)| (s.rotors.speed / ac.helicopter.as_ref().unwrap().description.main.rated * 100.0, climb));
            let mut last = None;
            while high - low > 0.002 {
                let middle = 0.5 * (low + high);
                match turned(middle) {
                    Some((p, climb)) if p > percent => {
                        low = middle;
                        last = Some(speed / -climb);
                    }
                    _ => high = middle,
                }
            }
            last
        })
    }));
    let a = |key| r.value("autorotation_rotor_speed", key);
    let (feet, celsius, weight, knots) = (a("pressure_altitude_ft"), a("temperature_c"), a("weight_lb"), a("kias"));
    checks.push(Check::new("rotor speed without power, collective down, 1050 lb", "%", a("rotor_percent"), 5.0, false, move |ac, _| {
        let ac = ac.loaded(weight * POUND, 0.0);
        let (day, height) = aloft(feet, Day::at_temperature(feet, celsius));
        day.earth(|earth| glide(&ac, earth, height, knots * KNOT, 0.0).map(|(s, _)| 100.0 * s.rotors.speed / ac.helicopter.as_ref().unwrap().description.main.rated))
    }));

    let flow = r.value("fuel", "flow_lb_per_hour");
    checks.push(Check::new("fuel flow at 83 KIAS, 2000 ft", "lb/h", flow, 0.2 * flow, false, move |ac, _| {
        let (day, height) = aloft(2000.0, Day::STANDARD);
        day.earth(|earth| {
            let (_, s, c) = level(ac, earth, height, 85.0 * KNOT)?;
            Some(sim::rates(ac, earth, &s, &c).evaluation.fuel_flow[0] / POUND * 3600.0)
        })
    }));
    checks
}
