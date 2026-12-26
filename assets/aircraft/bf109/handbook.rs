//! The Bf 109 E-3 against its data sheets and the trials of the RAE (reference/performance.toml).
//! Each figure is at the weight, the engine speed and the boost of its source.
use flightlab::fitting::Check;
use flightlab::measure::{self, true_airspeed};
use flightlab::reference::Reference;
use flightlab::trim::{Problem, Steady, Trimmed, trim};
use flightlab::{Day, fly};
use sim::{Aircraft, Controls, Earth, State, Telemetry};

const LB: f64 = 0.45359237;
const MPH: f64 = 0.44704;
const KMH: f64 = 1.0 / 3.6;
const FOOT: f64 = 0.3048;
const PS: f64 = 735.49875;

/// The air at sea level with the ground far below, for a flight at any height.
const SEA: Day = Day { elevation: -1000.0, ..Day::STANDARD };

/// The trim in level flight at full throttle, by bisection about `guess`.
fn level(ac: &Aircraft, earth: &Earth, h: f64, guess: f64) -> Option<Trimmed> {
    let (mut low, mut high) = (0.75 * guess, 1.25 * guess);
    let mut best = None;
    for _ in 0..11 {
        let speed = 0.5 * (low + high);
        let t = trim(ac, earth, &Problem::at_throttle(h, speed, 1.0));
        if t.converged && t.steady.gamma > 0.0 { low = speed } else { high = speed }
        best = Some(t);
    }
    best.filter(|t| t.converged)
}

/// The lever at 2300 rev/min and 1.20 to 1.23 ata, the power for 30 minutes. Above 5 minutes nothing
/// more is permitted, and the climb of the handbook begins to fall at 3.6 km, below the height
/// to which 2400 rev/min hold their boost.
const CLIMB: f64 = 0.937;

/// The rate of climb with the lever at `throttle`, m/s.
fn climb(ac: &Aircraft, earth: &Earth, h: f64, speed: f64, throttle: f64) -> Option<f64> {
    let t = measure::climb(ac, earth, h, speed, throttle, 0.0);
    t.converged.then(|| measure::rate_of_climb(&t))
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();

    // Stalls, with the engine idling: rae.
    let mass = r.value("stall", "weight_lb") * LB;
    for (name, key, flap) in [("clean", "clean_mph", 0.0), ("flaps 42 deg", "landing_mph", 1.0)] {
        let speed = r.value("stall", key) * MPH;
        checks.push(Check::new(format!("stall, {name}"), "km/h", speed / KMH, 0.03 * speed / KMH, true, move |ac, _| {
            let ac = ac.loaded(mass, 0.0);
            Day { elevation: 0.0, ..Day::STANDARD }.earth(|earth| Some(measure::stall_flown(&ac, earth, 1000.0, flap, 1.3 * speed).0 / KMH))
        }));
    }

    // Level flight at full throttle.
    let table = r.table("level");
    let mass = table.condition("weight_kg");
    for row in table.rows() {
        let (h, speed) = (row.get("altitude_m"), row.get("kmh") * KMH);
        checks.push(Check::new(format!("level, {:.0} km", h / 1000.0), "km/h", speed / KMH, 0.03 * speed / KMH, [0.0, 3000.0, 6000.0].contains(&h), move |ac, _| {
            let ac = ac.loaded(mass, 0.0);
            SEA.earth(|earth| Some(level(&ac, earth, h, speed)?.steady.speed / KMH))
        }));
    }
    let speed = r.value("j347", "sea_level_kmh") * KMH;
    checks.push(Check::new("level, sea level, J-347 as flown", "km/h", speed / KMH, 0.03 * speed / KMH, true, move |ac, _| {
        let ac = ac.loaded(mass, 0.0);
        SEA.earth(|earth| Some(measure::fly_on(&ac, earth, &level(&ac, earth, 0.0, speed)?, 20.0).true_airspeed / KMH))
    }));

    // The climb.
    let (best, rate, mass) = (r.value("handbook", "climb_kmh") * KMH, r.value("handbook", "climb_ms"), r.value("handbook", "weight_kg"));
    checks.push(Check::new("climb, sea level", "m/s", rate, 0.10 * rate, false, move |ac, _| {
        let ac = ac.loaded(mass, 0.0);
        SEA.earth(|earth| climb(&ac, earth, 0.0, best, CLIMB))
    }));
    let table = r.table("climb_speed");
    // The best speed at each kilometre, and on along the same line.
    let speeds: Vec<f64> = (0..=11).map(|i| if i <= 7 { table.interpolate(|_| true, "altitude_m", 1000.0 * f64::from(i), "kmh") } else { 200.0 - 7.0 * f64::from(i - 7) } * KMH).collect();
    let to_height = move |ac: &Aircraft, h: f64, speeds: &[f64], throttle: f64| {
        SEA.earth(|earth| {
            let steps = (h / 1000.0) as usize;
            let rates: Option<Vec<f64>> = (0..steps).map(|i| climb(ac, earth, 1000.0 * i as f64 + 500.0, 0.5 * (speeds[i] + speeds[i + 1]), throttle)).collect();
            Some(rates?.iter().map(|rate| 1000.0 / rate.max(0.1)).sum::<f64>() / 60.0)
        })
    };
    let table = r.table("climb_time");
    let mass = table.condition("weight_kg");
    for row in table.rows() {
        let (h, minutes, speeds) = (row.get("altitude_m"), row.get("minutes"), speeds.clone());
        checks.push(Check::new(format!("climb to {:.0} km", h / 1000.0), "min", minutes, 0.25 * minutes, false, move |ac, _| to_height(&ac.loaded(mass, 0.0), h, &speeds, CLIMB)));
    }
    // At 2400 rev/min the maker's promise and the French trial differ by a third: the trial had its
    // radiators open up to 4 km. The model is to be between the two.
    let table = r.table("climb_time_range");
    let mass = table.condition("weight_kg");
    for row in table.rows() {
        let (h, low, high, speeds) = (row.get("altitude_m"), row.get("maker_minutes"), row.get("trial_minutes"), speeds.clone());
        checks.push(Check::new(format!("climb at 1.30 ata to {:.0} km", h / 1000.0), "min", 0.5 * (low + high), 0.5 * (high - low) + 0.08 * low, h == 6000.0, move |ac, _| to_height(&ac.loaded(mass, 0.0), h, &speeds, 1.0)));
    }
    let (ceiling, mass) = (r.value("data_sheet", "ceiling_m"), r.value("data_sheet", "weight_kg"));
    let along = speeds.clone();
    checks.push(Check::new("ceiling, 0.5 m/s", "m", ceiling, 0.08 * ceiling, false, move |ac, _| {
        let ac = ac.loaded(mass, 0.0);
        SEA.earth(|earth| {
            let (mut low, mut high) = (8000.0, 11000.0);
            for _ in 0..7 {
                let h: f64 = 0.5 * (low + high);
                let i = ((h / 1000.0) as usize).min(10);
                let speed = along[i] + (along[i + 1] - along[i]) * (h / 1000.0 - i as f64);
                if climb(&ac, earth, h, speed, CLIMB).is_some_and(|rate| rate > 0.5) { low = h } else { high = h }
            }
            Some(low)
        })
    }));

    // The climb by its angle, the slowest near the stall at one g, and what a turn takes from it: the drag at every lift.
    let angle = |ac: &Aircraft, mass: f64, load: f64, mph: f64| {
        SEA.earth(|earth| {
            let h = 12_000.0 * FOOT;
            // A turn at a load factor is, for the wing and the engine, straight flight with that weight.
            let t = trim(&ac.loaded(mass * load, 0.0), earth, &Problem::at_throttle(h, mph * MPH, 1.0));
            t.converged.then(|| (load * t.steady.gamma.sin()).asin().to_degrees())
        })
    };
    for row in r.table("climb_angle").rows() {
        let (mass, mph, degrees) = (r.table("climb_angle").condition("weight_lb") * LB, row.get("mph"), row.get("degrees"));
        checks.push(Check::new(format!("climb angle at {mph:.0} mph, 12 000 ft"), "deg", degrees, if mph < 130.0 { 2.0 } else { 1.0 }, [125.0, 150.0, 200.0].contains(&mph), move |ac, _| angle(ac, mass, 1.0, mph)));
    }
    for row in r.table("turn_angle").rows() {
        let (mass, mph, load, degrees) = (r.table("turn_angle").condition("weight_lb") * LB, row.get("mph"), row.get("load_factor"), row.get("degrees"));
        checks.push(Check::new(format!("climb angle that {load:.1} g costs at {mph:.0} mph"), "deg", degrees, 0.2 * degrees, false, move |ac, _| Some(angle(ac, mass, 1.0, mph)? - angle(ac, mass, load, mph)?)));
    }

    // Turns without a loss of height, full throttle.
    let turn = |key| r.value("turn", key);
    let (h, mass, seconds, speed) = (turn("altitude_ft") * FOOT, turn("weight_lb") * LB, turn("seconds"), turn("speed_mph") * MPH);
    checks.push(Check::new("tightest level turn, 12 000 ft", "s", seconds, 0.15 * seconds, false, move |ac, _| {
        SEA.earth(|earth| quickest_turn(&ac.loaded(mass, 0.0), earth, h, speed))
    }));
    let (mass, seconds) = (r.value("turn_calculated", "weight_kg"), r.value("turn_calculated", "seconds"));
    checks.push(Check::new("tightest level turn, sea level", "s", seconds, 0.15 * seconds, false, move |ac, _| {
        SEA.earth(|earth| quickest_turn(&ac.loaded(mass, 0.0), earth, 0.0, speed))
    }));

    // Glides with the flaps and the gear down.
    let table = r.table("glide");
    let mass = table.condition("weight_lb") * LB;
    // The slowest glide is at the stall of the same trial, and the next one 6% above it, where the
    // sink depends most on how near the stall is.
    for row in table.rows().filter(|row| row.get("mph") > 81.0) {
        let (mph, sink) = (row.get("mph"), row.get("descent_fps") * FOOT);
        checks.push(Check::new(format!("glide, flaps and gear down, {:.0} km/h", mph * MPH / KMH), "m/s", sink, if mph < 90.0 { 0.40 } else { 0.15 } * sink, mph == 93.0, move |ac, _| {
            let ac = ac.loaded(mass, 0.0);
            SEA.earth(|earth| {
                let p = Problem::at_throttle(1000.0, true_airspeed(mph * MPH, 1000.0, earth), 0.0);
                // Near the stall, a solution is found only from close to it.
                let from = |alpha: f64| Some(trim(&ac, earth, &Problem { flap: 1.0, start: Steady { alpha, gamma: -0.17, ..p.start }, ..p })).filter(|t| t.converged);
                [0.12, 0.16, 0.2, 0.24].into_iter().find_map(from).map(|t| -measure::rate_of_climb(&t))
            })
        }));
    }

    // The take-off with the flaps at 20 degrees.
    let (run, clear, mass) = (r.value("handbook", "takeoff_run_m"), r.value("handbook", "takeoff_20_m"), r.value("handbook", "weight_kg"));
    for (name, book, which) in [("take-off run", run, 0), ("take-off to 20 m", clear, 1)] {
        checks.push(Check::new(name, "m", book, 0.18 * book, false, move |ac, _| {
            let found = takeoff(&ac.loaded(mass, 0.0))?;
            Some([found.0, found.1][which])
        }));
    }

    // The engine alone.
    let ratio = r.value("engine", "gear_ratio");
    let table = r.table("engine_power");
    let speed = sim::propulsion::rad_per_s(table.condition("rpm") / ratio);
    for row in table.rows() {
        let (h, ps) = (row.get("altitude_m"), row.get("ps"));
        checks.push(Check::new(format!("engine, {:.1} km", h / 1000.0), "PS", ps, 0.05 * ps, false, move |ac, _| {
            let Some(sim::propulsion::Engine::Piston(engine)) = ac.engine else { return None };
            Some(engine.torque(1.0, speed, &sim::atmosphere::air(h, 0.0), 0.0, true) * speed / PS)
        }));
    }
    for row in r.table("fuel").rows() {
        let (rpm, ps, grams) = (row.get("rpm"), row.get("ps"), row.get("g_per_ps_h"));
        let speed = sim::propulsion::rad_per_s(rpm / ratio);
        checks.push(Check::new(format!("fuel, {rpm:.0} rev/min"), "g/PSh", grams, 0.07 * grams, false, move |ac, _| {
            let Some(sim::propulsion::Engine::Piston(engine)) = ac.engine else { return None };
            let air = sim::atmosphere::air(0.0, 0.0);
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..30 {
                let t = 0.5 * (low + high);
                if engine.torque(t, speed, &air, 0.0, true) * speed < ps * PS { low = t } else { high = t }
            }
            Some(engine.fuel_flow(high, speed, &air, 0.0) * 3.6e6 / ps)
        }));
    }
    checks
}

/// The least time of a full circle at one height with full throttle, s: the
/// lift that the wing has at each speed, and the thrust that the engine has.
fn quickest_turn(ac: &Aircraft, earth: &Earth, h: f64, guess: f64) -> Option<f64> {
    let gravity = 9.80665;
    let weight = ac.mass;
    // A turn at a load factor is, for the wing and the engine, straight flight with that weight.
    let sustained = |equivalent: f64| {
        let v = true_airspeed(equivalent, h, earth);
        let (mut low, mut high) = (1.0, 5.0);
        for _ in 0..8 {
            let g: f64 = 0.5 * (low + high);
            let t = trim(&ac.loaded(weight * g, 0.0), earth, &Problem::at_throttle(h, v, 1.0));
            if t.converged && t.steady.gamma > 0.0 { low = g } else { high = g }
        }
        (low > 1.05).then(|| std::f64::consts::TAU * v / (gravity * (low * low - 1.0f64).sqrt()))
    };
    [0.95, 1.1, 1.25, 1.4].into_iter().filter_map(|k| sustained(guess * k)).min_by(f64::total_cmp)
}

/// A take-off with the flaps at 20 degrees: the run and the distance to 20 m, m. None if it swings.
fn takeoff(ac: &Aircraft) -> Option<(f64, f64)> {
    let off = 1.15 * 125.0 * KMH;
    Day::STANDARD.earth(|earth| {
        let site = flightlab::site();
        let flap = ac.takeoff_flaps;
        let parked = State { flap, ..State::parked(ac, earth, site.lat, site.lon, 0.0) };
        let held = Controls { throttle: 0.15, brake: 1.0, flaps: flap, pitch: 0.3, ..Controls::default() };
        let (start, _) = fly(ac, earth, parked, 4.0, 250, |_, _| held);
        let swing = |t: &Telemetry| (t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let mut hand = flightlab::Loop::new(12.0, 8.0, -3.0, (-1.0, 1.0));
        let (_, trace) = fly(ac, earth, start, 30.0, 5, |s: &State, t: &Telemetry| {
            let attitude: f64 = if t.ias > off { 12.0 } else { 3.0 };
            // The tail stays down until the rudder holds the swing.
            let pitch = if t.ias < 80.0 * KMH { 0.5 } else { hand.output(attitude.to_radians() - t.pitch, s.omega.y) };
            Controls {
                throttle: (0.5 + 0.25 * (s.time - start.time)).min(1.0),
                brake: 0.0,
                pitch,
                roll: (-15.0 * t.roll - 3.0 * s.omega.x).clamp(-1.0, 1.0),
                yaw: (0.8 * (1.0 - t.ias / (150.0 * KMH)).max(0.0) - 6.0 * swing(t) - 6.0 * s.omega.z).clamp(-1.0, 1.0),
                ..held
            }
        });
        let first = trace.iter().position(|x| !x.telemetry.on_ground)?;
        let clear = trace.iter().position(|x| x.telemetry.height > 20.0)?;
        let straight = trace[..first].iter().all(|x| swing(&x.telemetry).abs() < 8f64.to_radians());
        let along = |i: usize| flightlab::ground_track(&start, &trace[i].state, 0.0).0;
        straight.then(|| (along(first), along(clear)))
    })
}
