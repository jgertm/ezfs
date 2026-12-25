//! Measurements: the manoeuvres and conditions that published figures
//! come from, each returning the figure.
//!
//! Two kinds. Steady figures (a rate of climb, a cruising speed, a glide
//! ratio) are read off a trim (`trim`). The tests then fly on from that
//! trim and check the aircraft really stays there. Figures that are a
//! manoeuvre (a stall, a take-off, a landing, the period of an
//! oscillation) are flown.

use glam::DVec3;
use sim::{Aircraft, Controls, DT, Earth, State, Telemetry, powerplant, rates, telemetry};

use crate::trim::{Problem, Steady, Trimmed, Variable, settle, state, trim};
use crate::{FOOT, Loop, Sample, Straight, fly, ground_track};

/// True airspeed, m/s, for an equivalent airspeed at a height and day.
pub fn true_airspeed(equivalent: f64, altitude: f64, earth: &Earth) -> f64 {
    let density = earth.weather.air(altitude).density;
    equivalent * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt()
}

// ---------------------------------------------------------------------
// Steady figures.

/// A steady climb or descent at an equivalent airspeed and throttle.
pub fn climb(ac: &Aircraft, earth: &Earth, altitude: f64, equivalent: f64, throttle: f64, flap: f64) -> Trimmed {
    let speed = true_airspeed(equivalent, altitude, earth);
    trim(ac, earth, &Problem { flap, ..Problem::at_throttle(altitude, speed, throttle) })
}

/// A steady flight flown on from its trim.
#[derive(Clone, Copy, Debug)]
pub struct Flown {
    /// Mean rate of climb, m/s, and true airspeed, m/s.
    pub rate_of_climb: f64,
    pub true_airspeed: f64,
    /// Distance covered over the ground, m.
    pub distance: f64,
    /// Engine speed at the end, rev/min.
    pub rpm: f64,
    /// Fuel flow, kg/s, and power over rated power, at the end.
    pub fuel_flow: f64,
    pub power_fraction: f64,
}

/// Flies on from a trim for some seconds, stick free with the trim's
/// controls, a pilot keeping the wings level and the ball centred. If
/// the trim is a true steady flight the figures are the trim's own.
pub fn fly_on(ac: &Aircraft, earth: &Earth, t: &Trimmed, seconds: f64) -> Flown {
    let mut straight = Straight::new(&t.controls, 0.0);
    let (end, trace) = fly(ac, earth, t.state, seconds, 250, |s: &State, tel: &Telemetry| {
        let (roll, yaw) = straight.fly(s, tel);
        Controls { roll, yaw, ..t.controls }
    });
    let (first, last) = (telemetry(ac, earth, &t.state), telemetry(ac, earth, &end));
    let p = powerplant(ac, earth, &end, &t.controls);
    Flown {
        rate_of_climb: (last.altitude - first.altitude) / seconds,
        true_airspeed: trace.iter().map(|x| x.telemetry.tas).sum::<f64>() / trace.len() as f64,
        distance: ground_track(&t.state, &end, 0.0).0,
        rpm: last.rpm,
        fuel_flow: p.fuel_flow,
        power_fraction: p.power_fraction,
    }
}

/// Level flight at full throttle: the trim gives the speed. The drag
/// changes too fast near Mach 1 for that trim. If it does not converge,
/// climbs at given speeds find the least speed above the guess at which
/// the aircraft no longer climbs.
pub fn full_throttle_level(ac: &Aircraft, earth: &Earth, altitude: f64, guess: f64) -> Trimmed {
    let level = Problem::level(altitude, guess);
    let found = trim(
        ac,
        earth,
        &Problem {
            given: [Variable::Throttle, Variable::Gamma],
            start: Steady { throttle: 1.0, engine_speed: 270.0, ..level.start },
            ..level
        },
    );
    if found.converged {
        return found;
    }
    let at = |speed: f64| Some(trim(ac, earth, &Problem::at_throttle(altitude, speed, 1.0))).filter(|t| t.converged);
    let between = || {
        let (mut low, mut high) = (guess, guess);
        while at(high)?.steady.gamma > 0.0 {
            (low, high) = (high, 1.05 * high);
        }
        for _ in 0..12 {
            let speed = 0.5 * (low + high);
            if at(speed)?.steady.gamma > 0.0 { low = speed } else { high = speed }
        }
        at(low)
    };
    // From a guess that is itself too fast the search has no lower end.
    between().filter(|t| t.steady.gamma.abs() < 1e-3).unwrap_or(found)
}

/// Rate of climb of a trim, m/s.
pub fn rate_of_climb(t: &Trimmed) -> f64 {
    t.steady.speed * t.steady.gamma.sin()
}

/// The threads `best_climb` trims on.
pub const BEST_CLIMB_THREADS: usize = 8;

/// The speed of best rate of climb, Vy: the equivalent airspeed, m/s,
/// among those from `slowest` to `fastest` a knot apart, at which the
/// aircraft climbs fastest at full throttle, flaps up, at `altitude`;
/// and that rate, m/s. None if no climb among them trims. If `fastest`
/// climbs best, as with a jet, the search goes on half as fast again.
///
/// On the `day`'s earth, and on `BEST_CLIMB_THREADS` threads, each
/// with an earth of its own: the speeds are a hundred and more, each a
/// trim, and one after another they took a minute.
pub fn best_climb(ac: &Aircraft, day: crate::Day, altitude: f64, slowest: f64, fastest: f64) -> Option<(f64, f64)> {
    let knot = crate::KNOT;
    let (from, to) = ((slowest / knot).ceil() as i32, (fastest / knot).floor() as i32);
    let speeds: Vec<i32> = (from..=to).collect();
    // Every thread takes every `BEST_CLIMB_THREADS`th speed: the slow
    // trims are of neighbouring speeds, near the stall.
    let mut climbs: Vec<(usize, Option<(f64, f64)>)> = std::thread::scope(|scope| {
        let speeds = &speeds;
        let trimming: Vec<_> = (0..BEST_CLIMB_THREADS)
            .map(|thread| {
                scope.spawn(move || {
                    day.earth(|earth| {
                        (thread..speeds.len())
                            .step_by(BEST_CLIMB_THREADS)
                            .map(|n| {
                                let t = climb(ac, earth, altitude, speeds[n] as f64 * knot, 1.0, 0.0);
                                (n, t.converged.then(|| (speeds[n] as f64 * knot, rate_of_climb(&t))))
                            })
                            .collect::<Vec<_>>()
                    })
                })
            })
            .collect();
        trimming.into_iter().flat_map(|thread| thread.join().expect("a thread of climbs")).collect()
    });
    climbs.sort_by_key(|(n, _)| *n);
    let climbs = climbs.into_iter().map(|(_, climb)| climb);
    // In the speeds' order, so that of equal climbs the slowest is it.
    let better = |best: Option<(f64, f64)>, c: (f64, f64)| match best {
        Some(b) if b.1 >= c.1 => Some(b),
        _ => Some(c),
    };
    let best = climbs.flatten().fold(None, better);
    let top = to as f64 * knot;
    match best {
        Some((speed, _)) if speed >= top => best_climb(ac, day, altitude, top + knot, 1.5 * top).into_iter().fold(best, better),
        _ => best,
    }
}

/// Level cruise at an engine speed (rev/min). `guess` is a true
/// airspeed to start from, m/s. If the engine cannot turn that fast in
/// level flight, the cruise at full throttle, if that is within
/// `short` rev/min of what was asked.
pub fn cruise(ac: &Aircraft, earth: &Earth, altitude: f64, rpm: f64, guess: f64, short: f64) -> Trimmed {
    let asked = trim(ac, earth, &Problem::level_at_engine_speed(altitude, sim::propulsion::rad_per_s(rpm), guess));
    if asked.converged {
        return asked;
    }
    let flat_out = full_throttle_level(ac, earth, altitude, guess);
    let reached = flat_out.steady.engine_speed >= sim::propulsion::rad_per_s(rpm - short);
    Trimmed { converged: flat_out.converged && reached, ..flat_out }
}

/// The glide ratio with the engine dead and the propeller windmilling,
/// at an equivalent airspeed. The throttle still matters: closed, the
/// dead engine pumps against a vacuum and is harder to turn. Flown, not trimmed: a
/// windmilling propeller on a dead engine settles where it will (it may
/// stop), and the glide is measured once it has.
pub fn dead_glide(ac: &Aircraft, earth: &Earth, altitude: f64, equivalent: f64, throttle: f64) -> Option<f64> {
    // From the idling glide, which is close to it.
    let idling = climb(ac, earth, altitude, equivalent, 0.0, 0.0);
    if !idling.converged {
        return None;
    }
    // Stick free on the idling glide's trim, which holds the speed; the
    // pilot keeps the wings level.
    let mut straight = Straight::new(&idling.controls, 0.0);
    let (end, trace) = fly(ac, earth, idling.state, 60.0, 250, |s: &State, t: &Telemetry| {
        let (roll, yaw) = straight.fly(s, t);
        Controls { roll, yaw, cutoff: true, throttle, ..idling.controls }
    });
    // The last half minute, by when the propeller has slowed.
    let from = &trace[30];
    let lost = from.telemetry.altitude - telemetry(ac, earth, &end).altitude;
    let steady = trace[30..].iter().all(|x| (x.telemetry.ias - equivalent).abs() < 0.05 * equivalent);
    (steady && lost > 0.0).then(|| ground_track(&from.state, &end, 0.0).0 / lost)
}

/// The equivalent airspeed of the flattest glide with the engine dead,
/// m/s, and its glide ratio, searched between two speeds.
pub fn best_glide(ac: &Aircraft, earth: &Earth, altitude: f64, between: (f64, f64), throttle: f64) -> (f64, f64) {
    let ratio = |v: f64| dead_glide(ac, earth, altitude, v, throttle).unwrap_or(0.0);
    // Golden section: the ratio has one maximum.
    let phi = 0.5 * (5f64.sqrt() - 1.0);
    let (mut lo, mut hi) = between;
    let (mut a, mut b) = (hi - phi * (hi - lo), lo + phi * (hi - lo));
    let (mut fa, mut fb) = (ratio(a), ratio(b));
    while hi - lo > 0.3 {
        if fa > fb {
            (hi, b, fb) = (b, a, fa);
            a = hi - phi * (hi - lo);
            fa = ratio(a);
        } else {
            (lo, a, fa) = (a, b, fb);
            b = lo + phi * (hi - lo);
            fb = ratio(b);
        }
    }
    let v = 0.5 * (lo + hi);
    (v, ratio(v))
}

/// The lowest equivalent airspeed, m/s, at which the aircraft can be
/// held in a steady power-off glide: the speed a slow approach to the
/// stall ends at. Found by trimming at one angle of attack after
/// another, with the stick, and taking the slowest that the elevator
/// can hold.
pub fn stall_speed_steady(ac: &Aircraft, earth: &Earth, altitude: f64, flap: f64) -> f64 {
    let density = earth.weather.air(altitude).density;
    let mut start = Problem::at_throttle(altitude, 35.0, 0.0).start;
    let mut slowest = f64::MAX;
    for step in 0..40 {
        let alpha = (2.0 + step as f64 * 0.5).to_radians();
        let problem = Problem {
            flap,
            stick_free: false,
            tab: 0.5,
            given: [Variable::Alpha, Variable::Throttle],
            start: Steady { alpha, throttle: 0.0, ..start },
            ..Problem::at_throttle(altitude, 35.0, 0.0)
        };
        let t = trim(ac, earth, &problem);
        if !t.converged {
            // Past the top of the lift curve, or out of elevator.
            if slowest < f64::MAX {
                break;
            }
            continue;
        }
        start = t.steady;
        slowest = slowest.min(t.steady.speed * (density / sim::atmosphere::SEA_LEVEL_DENSITY).sqrt());
    }
    slowest
}

// ---------------------------------------------------------------------
// Coefficients and stability derivatives, for comparing with textbooks.

/// Aerodynamic coefficients of the whole aircraft without the
/// propeller's own forces or the jets', on the reference area, span and chord: lift
/// and drag in the plane of symmetry relative to the flight path, side
/// force and the three moments in body axes about the centre of gravity.
#[derive(Clone, Copy, Debug, Default)]
pub struct Coefficients {
    pub lift: f64,
    pub drag: f64,
    pub side: f64,
    pub roll: f64,
    pub pitch: f64,
    pub yaw: f64,
}

/// Coefficients of a state once its aerodynamic states have settled.
pub fn coefficients(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> (Coefficients, f64) {
    let s = settle(ac, earth, *s, c, 300);
    let e = rates(ac, earth, &s, c).evaluation;
    let force = e.loads.force - e.rotor.force - e.jet_loads.force;
    let moment = e.loads.moment - ac.rotor.hub.cross(e.rotor.force) - e.rotor.moment - e.jet_loads.moment;
    let t = telemetry(ac, earth, &s);
    let density = earth.weather.air(t.altitude).density;
    let qs = 0.5 * density * t.tas * t.tas * ac.wing_area;
    let (sin, cos) = t.alpha.sin_cos();
    (
        Coefficients {
            lift: (force.x * sin - force.z * cos) / qs,
            drag: -(force.x * cos + force.z * sin) / qs,
            side: force.y / qs,
            roll: moment.x / (qs * ac.wing_span),
            pitch: moment.y / (qs * ac.chord),
            yaw: moment.z / (qs * ac.wing_span),
        },
        e.elevator,
    )
}

/// The classical stability and control derivatives, per radian, rates
/// per unit of p b / 2V (roll, yaw) or q c / 2V (pitch).
#[derive(Clone, Copy, Debug, Default)]
pub struct Derivatives {
    /// Lift and drag coefficients in the trimmed flight.
    pub lift: f64,
    pub drag: f64,
    pub lift_alpha: f64,
    pub pitch_alpha: f64,
    pub lift_q: f64,
    pub pitch_q: f64,
    pub lift_elevator: f64,
    pub pitch_elevator: f64,
    pub side_beta: f64,
    pub roll_beta: f64,
    pub yaw_beta: f64,
    pub roll_p: f64,
    pub yaw_p: f64,
    pub roll_r: f64,
    pub yaw_r: f64,
    pub roll_aileron: f64,
    pub yaw_aileron: f64,
    pub side_rudder: f64,
    pub roll_rudder: f64,
    pub yaw_rudder: f64,
}

/// Derivatives about a trimmed flight, by central differences. `p` is
/// the problem the trim solved. Elevator, aileron and rudder are per
/// radian of surface: the mean of the two ailerons, and the rudder
/// measured as the simulation's travel says.
///
/// Stick fixed, as published derivatives are: the surfaces are held
/// where the trim has them, not let float with the flow at them. The
/// aircraft is flown with its hinge moments' part in the surfaces' angle
/// of attack taken out, and the stick held where that puts the elevator
/// at the trim's deflection.
pub fn derivatives(ac: &Aircraft, earth: &Earth, p: &Problem, t: &Trimmed) -> Derivatives {
    let trimmed = rates(ac, earth, &t.state, &t.controls).evaluation.elevator;
    let mut fixed = ac.clone();
    for channel in [&mut fixed.controls.pitch, &mut fixed.controls.roll, &mut fixed.controls.yaw] {
        channel.hinge.alpha = 0.0;
    }
    // The airframe's own: without what a stability augmenter adds.
    if let Some(trimmer) = &mut fixed.lateral_trim.rudder {
        trimmer.damper = None;
    }
    let ac = &fixed;
    let free = rates(ac, earth, &t.state, &Controls { pitch: 0.0, ..t.controls }).evaluation.elevator;
    let (up, down) = ac.pitch_travel;
    let held = if trimmed < free { (trimmed - free) / (up - free) } else { -(trimmed - free) / (down - free) };
    let base_controls = Controls { pitch: held, ..t.controls };
    let at = |x: &Steady, omega: DVec3, c: &Controls| {
        let s = State { omega, ..state(p, x, &t.state) };
        coefficients(ac, earth, &s, c)
    };
    let x = t.steady;
    let (base, _) = at(&x, DVec3::ZERO, &base_controls);
    let v = x.speed;
    let h = 0.01;

    let slope = |plus: Coefficients, minus: Coefficients, by: f64| Coefficients {
        lift: (plus.lift - minus.lift) / by,
        drag: (plus.drag - minus.drag) / by,
        side: (plus.side - minus.side) / by,
        roll: (plus.roll - minus.roll) / by,
        pitch: (plus.pitch - minus.pitch) / by,
        yaw: (plus.yaw - minus.yaw) / by,
    };
    let in_state = |f: &dyn Fn(f64) -> Steady| {
        slope(at(&f(h), DVec3::ZERO, &base_controls).0, at(&f(-h), DVec3::ZERO, &base_controls).0, 2.0 * h)
    };
    let in_rate = |axis: DVec3, length: f64| {
        // h is the non-dimensional rate.
        let omega = axis * (h * 2.0 * v / length);
        slope(at(&x, omega, &base_controls).0, at(&x, -omega, &base_controls).0, 2.0 * h)
    };
    let alpha = in_state(&|d| Steady { alpha: x.alpha + d, ..x });
    let beta = in_state(&|d| Steady { beta: x.beta + d, ..x });
    let (roll, pitch, yaw) =
        (in_rate(DVec3::X, ac.wing_span), in_rate(DVec3::Y, ac.chord), in_rate(DVec3::Z, ac.wing_span));

    // Controls: move the stick a little and divide by how far the surface went.
    let stick = 0.1;
    let (up, e_up) = at(&x, DVec3::ZERO, &Controls { pitch: stick, ..base_controls });
    let (down, e_down) = at(&x, DVec3::ZERO, &Controls { pitch: -stick, ..base_controls });
    let elevator = slope(up, down, e_up - e_down);
    // The ailerons and rudder per radian of how far they really went:
    // a position held is measured from where each floats.
    let travel = |input: sim::aircraft::Input| {
        let (count, sum) = ac
            .strips
            .iter()
            .flat_map(|s| s.controls.iter().flatten())
            .filter(|k| k.input == input)
            .fold((0.0, 0.0), |(n, sum), k| (n + 1.0, sum + 0.5 * (k.max - k.min)));
        sum / count
    };
    let moved = |c: &Controls, input: sim::aircraft::Input| {
        let s = settle(ac, earth, state(p, &x, &t.state), c, 300);
        rates(ac, earth, &s, c).evaluation.inputs[input as usize]
    };
    let (roll_plus, roll_minus) = (
        Controls { roll: base_controls.roll + stick, ..base_controls },
        Controls { roll: base_controls.roll - stick, ..base_controls },
    );
    let aileron_input = sim::aircraft::Input::Aileron;
    let aileron = slope(
        at(&x, DVec3::ZERO, &roll_plus).0,
        at(&x, DVec3::ZERO, &roll_minus).0,
        (moved(&roll_plus, aileron_input) - moved(&roll_minus, aileron_input)) * travel(aileron_input),
    );
    // Positive rudder is trailing edge left, which is left pedal.
    let (left, right) = (
        Controls { yaw: base_controls.yaw - stick, ..base_controls },
        Controls { yaw: base_controls.yaw + stick, ..base_controls },
    );
    let rudder_input = sim::aircraft::Input::Rudder;
    let rudder = slope(
        at(&x, DVec3::ZERO, &left).0,
        at(&x, DVec3::ZERO, &right).0,
        (moved(&left, rudder_input) - moved(&right, rudder_input)) * travel(rudder_input),
    );
    Derivatives {
        lift: base.lift,
        drag: base.drag,
        lift_alpha: alpha.lift,
        pitch_alpha: alpha.pitch,
        lift_q: pitch.lift,
        pitch_q: pitch.pitch,
        lift_elevator: elevator.lift,
        pitch_elevator: elevator.pitch,
        side_beta: beta.side,
        roll_beta: beta.roll,
        yaw_beta: beta.yaw,
        roll_p: roll.roll,
        yaw_p: roll.yaw,
        roll_r: yaw.roll,
        yaw_r: yaw.yaw,
        roll_aileron: aileron.roll,
        yaw_aileron: aileron.yaw,
        side_rudder: rudder.side,
        roll_rudder: rudder.roll,
        yaw_rudder: rudder.yaw,
    }
}

// ---------------------------------------------------------------------
// Flown figures.

/// The engine's speed, rev/min, standing on the brakes at a throttle
/// setting, once it has settled.
pub fn static_rpm(ac: &Aircraft, earth: &Earth, throttle: f64) -> f64 {
    let site = crate::site();
    let start = State::parked(ac, earth, site.lat, site.lon, 0.0);
    let held = Controls { throttle, brake: 1.0, ..Controls::default() };
    let (end, _) = fly(ac, earth, start, 20.0, 250, |_, _| held);
    telemetry(ac, earth, &end).rpm
}

/// A stall flown the way a handbook's is measured: from a trimmed
/// power-off glide, slowing by one knot a second with the stick until
/// the nose falls or the stick is fully back. Returns the lowest
/// equivalent airspeed reached up to then, m/s, and the record of the
/// whole flight, which carries on with the stick held back.
pub fn stall_flown(ac: &Aircraft, earth: &Earth, altitude: f64, flap: f64, from: f64) -> (f64, Vec<Sample>) {
    let speed = true_airspeed(from, altitude, earth);
    let first = Problem { flap, ..Problem::at_throttle(altitude, speed, 0.0) };
    // Newton's method finds the glide from a start not too far off it:
    // from the usual angle of attack, then from higher ones, nearer the
    // stall.
    let glide_from = |alpha: f64| {
        let glide = Problem { start: Steady { alpha, ..first.start }, ..first };
        let entry = trim(ac, earth, &glide);
        if entry.converged {
            return entry;
        }
        // The trim cannot take it all: the tab on its stop the way it
        // was going, and the pilot holds the rest with the stick.
        let tab = entry.steady.pitch.signum();
        trim(ac, earth, &Problem { stick_free: false, tab, start: Steady { pitch: 0.0, ..glide.start }, ..glide })
    };
    let mut entry = glide_from(first.start.alpha);
    for alpha in [0.1, 0.15, 0.2] {
        if entry.converged {
            break;
        }
        entry = glide_from(alpha);
    }
    assert!(entry.converged, "no trimmed glide to enter the stall from: residual {}", entry.residual);
    let mut straight = Straight::new(&entry.controls, 0.0);
    let mut stick = Loop::new(0.0, 0.05, 0.0, (0.0, 1.0));
    let mut previous = from;
    let knot_per_second = crate::KNOT;
    let (_, trace) = fly(ac, earth, entry.state, 60.0, 25, |s: &State, t: &Telemetry| {
        // Pull to hold the deceleration; once fully back, hold it there.
        let slowing = (previous - t.ias) / DT;
        previous = t.ias;
        let pitch = stick.output(knot_per_second - slowing, 0.0);
        let (roll, yaw) = straight.fly(s, t);
        Controls { pitch, roll, yaw, ..entry.controls }
    });
    // The stall is where the nose falls although the stick is still
    // coming back, or two seconds after the stick reaches its stop. A nose
    // that falls with the flow attached all along the wing is the pilot's
    // correction of the speed.
    let separated = |s: &State| ac.strips.iter().zip(&s.attached).any(|(strip, attached)| strip.main && *attached < 0.7);
    let broke = trace.iter().position(|x| x.state.omega.y < -0.05 && x.telemetry.ias < 0.95 * from && separated(&x.state));
    let stopped = trace.iter().position(|x| x.controls.pitch >= 0.999).map(|i| i + 20);
    // An aircraft that reaches the ground before that has flown no slower.
    let crashed = trace.iter().position(|x| x.state.crashed).map(|i| i.saturating_sub(1));
    let end = [broke, stopped, crashed].into_iter().flatten().min().unwrap_or(trace.len() - 1).min(trace.len() - 1);
    let lowest = trace[..=end].iter().map(|x| x.telemetry.ias).fold(f64::MAX, f64::min);
    (lowest, trace)
}

/// Distances of a take-off, m.
#[derive(Clone, Copy, Debug)]
pub struct Takeoff {
    /// From brake release to the wheels leaving the ground.
    pub ground_roll: f64,
    /// From brake release to 50 ft above the runway.
    pub over_obstacle: f64,
    /// Equivalent airspeeds at those two points, m/s.
    pub liftoff_speed: f64,
    pub obstacle_speed: f64,
}

/// A short-field take-off as handbooks describe it: flaps set, full
/// throttle against the brakes (or as much as they hold), brakes off, the nose raised so that the
/// aircraft leaves the ground at `liftoff` and climbs at `climb`
/// (equivalent airspeeds, m/s) through 50 ft.
pub fn takeoff(ac: &Aircraft, earth: &Earth, flap: f64, liftoff: f64, climb: f64) -> Option<(Takeoff, Vec<Sample>)> {
    // The nose comes up a little before lift-off speed: this takes a
    // second, in which the aircraft gains a few knots.
    let rotation = Rotation {
        speed: liftoff - 4.0 * crate::KNOT,
        attitude: 7.5f64.to_radians(),
        stick: Loop::new(6.0, 4.0, -1.5, (-1.0, 1.0)),
    };
    takeoff_rotated(ac, earth, flap, rotation, climb)
}

/// How a pilot rotates: the airspeed, m/s, at which the stick comes back,
/// the attitude, rad, that it holds to lift-off, and the hand that holds it.
#[derive(Clone, Copy, Debug)]
pub struct Rotation {
    pub speed: f64,
    pub attitude: f64,
    pub stick: Loop,
}

/// A take-off with the rotation as given.
pub fn takeoff_rotated(ac: &Aircraft, earth: &Earth, flap: f64, rotation: Rotation, climb: f64) -> Option<(Takeoff, Vec<Sample>)> {
    let site = crate::site();
    let parked = State { flap, ..State::parked(ac, earth, site.lat, site.lon, 0.0) };
    // Run up against the brakes at the most power they hold: full
    // throttle if they can, less if the aircraft would creep.
    let ready = [1.0, 0.7, 0.5, 0.3, 0.0]
        .into_iter()
        .map(|throttle| {
            let held = Controls { throttle, brake: 1.0, flaps: flap, ..Controls::default() };
            fly(ac, earth, parked, 8.0, 250, |_, _| held).0
        })
        .find(|s| ground_track(&parked, s, 0.0).0.abs() < 0.5)?;

    let Rotation { speed: rotate, attitude, stick: mut pitch } = rotation;
    let mut straight = Straight::new(&Controls::default(), 0.0);
    let mut airborne = false;
    let (_, trace) = fly(ac, earth, ready, 90.0, 5, |s: &State, t: &Telemetry| {
        airborne |= !t.on_ground && t.height > 1.5;
        // On the ground: the nose comes up to an attitude the aircraft will
        // fly off at, short of scraping the tail. In the air: hold the
        // climb speed with pitch.
        let target = if airborne {
            (9f64.to_radians() + 0.04 * (t.ias - climb)).clamp(2f64.to_radians(), 15f64.to_radians())
        } else if t.ias > rotate {
            attitude
        } else {
            0.0
        };
        let stick = if t.ias > rotate { pitch.output(target - t.pitch, s.omega.y) } else { 0.0 };
        // On the ground the feet steer and the wings are held level; in
        // the air the wings stay level and the feet centre the ball.
        straight.heading = t.heading;
        let (roll, yaw) = straight.fly(s, t);
        let yaw = if t.on_ground {
            let off = (-t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            (3.0 * off - 1.5 * s.omega.z).clamp(-1.0, 1.0)
        } else {
            yaw
        };
        Controls { throttle: 1.0, pitch: stick, roll, yaw, flaps: flap, ..Controls::held() }
    });
    let ground = trace[0].telemetry.height;
    let off = trace.iter().rposition(|x| x.telemetry.on_ground)? + 1;
    let over = trace.iter().position(|x| x.telemetry.height - ground >= 50.0 * FOOT)?;
    let along = |i: usize| ground_track(&ready, &trace[i].state, 0.0).0;
    Some((
        Takeoff {
            ground_roll: along(off.min(trace.len() - 1)),
            over_obstacle: along(over),
            liftoff_speed: trace[off.min(trace.len() - 1)].telemetry.ias,
            obstacle_speed: trace[over].telemetry.ias,
        },
        trace,
    ))
}

/// Height of the wheels at which a landing's flare begins, m.
const FLARE_HEIGHT: f64 = 8.0;

/// Distances of a landing, m.
#[derive(Clone, Copy, Debug)]
pub struct Landing {
    /// From touchdown to a stop.
    pub ground_roll: f64,
    /// From 50 ft above the runway to a stop.
    pub over_obstacle: f64,
    /// Equivalent airspeed, m/s, and rate of descent, m/s, at touchdown.
    pub touchdown_speed: f64,
    pub touchdown_sink: f64,
}

/// A short-field landing as handbooks describe it: a steady power-off
/// approach at `approach` (equivalent airspeed, m/s) through 50 ft, a
/// flare to touch down on the main wheels, then the brakes held on with
/// the stick back.
pub fn landing(ac: &Aircraft, earth: &Earth, flap: f64, approach: f64) -> Option<(Landing, Vec<Sample>)> {
    let ground = (earth.ground)(crate::site().lat, crate::site().lon);
    let glide = climb(ac, earth, ground + LANDING_START, approach, 0.0, flap);
    landing_from(ac, earth, glide, Flare { height: FLARE_HEIGHT, settle: HELD_OFF, stick: LIGHT_HAND })
}

/// A landing from a stabilised approach on a glide slope (rad, positive
/// down) at `approach` (equivalent airspeed, m/s), with the power that
/// takes, closed in the flare: how turboprops and jets are landed. The
/// rest is as `landing`.
pub fn landing_on_slope(ac: &Aircraft, earth: &Earth, flap: f64, approach: f64, slope: f64) -> Option<(Landing, Vec<Sample>)> {
    landing_flared(ac, earth, flap, approach, slope, Flare { height: FLARE_HEIGHT, settle: FLOWN_ON, stick: LIGHT_HAND })
}

/// How a pilot flares: from which height of the wheels, m, to what
/// rate of descent, m/s, and with what hand on the stick.
#[derive(Clone, Copy, Debug)]
pub struct Flare {
    pub height: f64,
    pub settle: f64,
    pub stick: Loop,
}

/// Damped enough that the nose rises once and the aircraft settles. A flare
/// that swings puts the wheels down early, fast, and skips.
const LIGHT_HAND: Loop = Loop { p: 0.4, i: 0.25, d: -1.8, sum: 0.0, limit: (0.0, 1.0) };

/// As `landing_on_slope`, with the flare as given.
pub fn landing_flared(ac: &Aircraft, earth: &Earth, flap: f64, approach: f64, slope: f64, flare: Flare) -> Option<(Landing, Vec<Sample>)> {
    let ground = (earth.ground)(crate::site().lat, crate::site().lon);
    let altitude = ground + LANDING_START;
    let level = Problem::level(altitude, true_airspeed(approach, altitude, earth));
    let glide = trim(ac, earth, &Problem { flap, start: Steady { gamma: -slope, throttle: 0.2, ..level.start }, ..level });
    landing_from(ac, earth, glide, flare)
}

/// The rate of descent at which an aircraft that is held off settles, m/s.
const HELD_OFF: f64 = 0.25;

/// The rate of descent of an aircraft that comes down a slope with power
/// and is flown onto the runway, m/s; an estimate, 200 ft/min. Held off
/// instead, the PC-21 floats to 90 kt. Its touchdown speed is 100 KIAS
/// (assets/aircraft/pc21/reference/performance.toml).
const FLOWN_ON: f64 = 1.0;

/// Height above the runway a landing starts from, m.
const LANDING_START: f64 = 40.0;

fn landing_from(ac: &Aircraft, earth: &Earth, glide: Trimmed, how: Flare) -> Option<(Landing, Vec<Sample>)> {
    if !glide.converged {
        return None;
    }
    // Spoilers that come up by themselves are armed, as transports land.
    let held = Controls { spoilers_armed: ac.description.airbrake_flight < 1.0, ..glide.controls };
    let mut straight = Straight::new(&held, 0.0);
    let sink = -rate_of_climb(&glide);
    let on_the_nose_wheel = nose_wheel_attitude(ac, earth) + 2f64.to_radians();
    let mut touched = false;
    let mut flare = how.stick;
    let mut nose_down = false;
    let mut stick = 0.0;
    let (_, trace) = fly(ac, earth, glide.state, 80.0, 5, |s: &State, t: &Telemetry| {
        touched |= t.on_ground;
        let wheels = t.height - trace_height(ac);
        let (roll, yaw) = straight.fly(s, t);
        if touched {
            // Let the nose wheel down, then stick back for weight on the
            // main wheels and the brakes hard on.
            nose_down |= t.pitch < on_the_nose_wheel;
            let off = (-t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let yaw = (2.0 * off - 1.0 * s.omega.z).clamp(-1.0, 1.0);
            if !nose_down {
                stick += (0.0 - stick) * 2.0 * DT;
                return Controls { pitch: stick, roll, yaw, throttle: 0.0, ..held };
            }
            // The stick comes back as the speed goes, so that the tail
            // does not come down on the runway.
            let back = ((45.0 * crate::KNOT - t.ias) / (15.0 * crate::KNOT)).clamp(0.0, 1.0);
            stick += (back - stick) * 2.0 * DT;
            return Controls { pitch: stick, roll, yaw, brake: 1.0, throttle: 0.0, ..held };
        }
        // The flare: below a few metres, ask for a sink rate that falls
        // with height, and hold the aircraft off with the stick until it
        // settles.
        if wheels < how.height {
            let wanted = (sink * wheels / how.height).max(how.settle);
            stick = flare.output(-t.vertical_speed - wanted, s.omega.y).clamp(0.0, 1.0);
            return Controls { pitch: stick, roll, yaw, throttle: 0.0, ..held };
        }
        Controls { pitch: stick, roll, yaw, ..held }
    });
    let over = trace.iter().position(|x| x.telemetry.height - trace_height(ac) <= 50.0 * FOOT)?;
    let down = trace.iter().position(|x| x.telemetry.on_ground)?;
    let stopped = trace.iter().position(|x| x.telemetry.on_ground && x.telemetry.tas < 0.5)?;
    let along = |i: usize| ground_track(&glide.state, &trace[i].state, 0.0).0;
    Some((
        Landing {
            ground_roll: along(stopped) - along(down),
            over_obstacle: along(stopped) - along(over),
            touchdown_speed: trace[down].telemetry.ias,
            touchdown_sink: -trace[down.saturating_sub(1)].telemetry.vertical_speed,
        },
        trace,
    ))
}

/// The pitch attitude, rad, with the weight on all three wheels of an
/// aircraft with a nose wheel. One with a tail wheel runs level on its
/// main wheels after it touches down: zero.
fn nose_wheel_attitude(ac: &Aircraft, earth: &Earth) -> f64 {
    if !ac.contacts.iter().any(|c| c.pos.x > 0.0 && c.mu_brake == 0.0) {
        return 0.0;
    }
    let site = crate::site();
    telemetry(ac, earth, &State::parked(ac, earth, site.lat, site.lon, 0.0)).pitch
}

/// Height of the centre of gravity above the ground with the wheels
/// just touching, m.
fn trace_height(ac: &Aircraft) -> f64 {
    ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max)
}

/// Period, s, and damping ratio of a decaying oscillation, from the
/// times and values of a record of something that oscillates about
/// `about`. Uses the first few peaks either side; `None` if it does not
/// swing through at least three.
pub fn oscillation(times: &[f64], values: &[f64], about: f64) -> Option<(f64, f64)> {
    let x: Vec<f64> = values.iter().map(|v| v - about).collect();
    // Extremes: where the slope changes sign.
    let peaks: Vec<(f64, f64)> = (1..x.len() - 1)
        .filter(|&i| (x[i] - x[i - 1]) * (x[i + 1] - x[i]) < 0.0)
        .map(|i| (times[i], x[i]))
        .collect();
    if peaks.len() < 3 {
        return None;
    }
    let used = &peaks[..peaks.len().min(7)];
    let half_periods: Vec<f64> = used.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let period = 2.0 * half_periods.iter().sum::<f64>() / half_periods.len() as f64;
    // Successive extremes shrink by exp(-zeta pi / sqrt(1 - zeta^2)).
    let ratios: Vec<f64> = used.windows(2).filter(|w| w[0].1.abs() > 1e-9).map(|w| (w[1].1 / w[0].1).abs()).collect();
    let decrement = -(ratios.iter().map(|r| r.ln()).sum::<f64>() / ratios.len() as f64);
    let zeta = decrement / (std::f64::consts::PI.powi(2) + decrement * decrement).sqrt();
    // The period above is the damped one, which is what is observed.
    Some((period, zeta))
}

// ---------------------------------------------------------------------
// Control forces (`sim::controls`).

/// The trim's controls as forces: what its pilot applies to hold it,
/// the fraction of the pilot's strength (`Controls::by_position` off).
pub fn forces(ac: &Aircraft, t: &Trimmed) -> Controls {
    use sim::controls::Axis;
    let k = |axis| ac.controls.strength(axis);
    Controls {
        pitch: t.state.stick.x / k(Axis::Pitch),
        roll: t.state.stick.y / k(Axis::Roll),
        yaw: t.state.stick.z / k(Axis::Yaw),
        by_position: false,
        ..t.controls
    }
}

/// The load factor a pull held from the trim `t` reaches: `fraction` of
/// the pilot's strength, positive pulling, everything else as trimmed.
/// The most in `seconds`, and the first time 90 % of that rise is
/// reached, s.
pub fn pull(ac: &Aircraft, earth: &Earth, t: &Trimmed, fraction: f64, seconds: f64) -> (f64, f64) {
    let c = Controls { pitch: fraction, ..forces(ac, t) };
    let (_, trace) = fly(ac, earth, t.state, seconds, 1, |_, _| c);
    let n: Vec<(f64, f64)> = trace.iter().map(|x| (x.state.time, rates(ac, earth, &x.state, &c).load_factor())).collect();
    let most = n.iter().map(|x| x.1).fold(f64::MIN, f64::max);
    let start = n.first().map_or(1.0, |x| x.1);
    let soon = n.iter().find(|x| x.1 - start >= 0.9 * (most - start)).map_or(f64::NAN, |x| x.0);
    (most, soon)
}

/// Stick force per g about the trim `t`, N per g: a pull of `fraction`
/// of the pilot's strength held, over the rise in load factor it holds
/// once the short period has settled (its mean over the second half
/// second after a second), before the speed has fallen much: the
/// steady pull-up of a flight test.
pub fn force_per_g(ac: &Aircraft, earth: &Earth, t: &Trimmed, fraction: f64) -> f64 {
    let base = forces(ac, t);
    let c = Controls { pitch: base.pitch + fraction, ..base };
    let (_, trace) = fly(ac, earth, t.state, 1.5, 1, |_, _| c);
    let held: Vec<f64> = trace.iter().filter(|x| x.state.time >= 1.0).map(|x| rates(ac, earth, &x.state, &c).load_factor()).collect();
    let n = held.iter().sum::<f64>() / held.len() as f64;
    let start = rates(ac, earth, &t.state, &base).load_factor();
    fraction * ac.controls.strength(sim::controls::Axis::Pitch) / (n - start)
}

/// Stick force per g in a coordinated turn, N per g: the pull that holds
/// the load factor `g` (negative `side`: to the left) from the trim `t`,
/// the throttle and the trims left, over the rise in load factor. The
/// bank is `acos(1 / g)`, and steeper as the speed falls: the aircraft
/// descends to hold the trim's speed, as a test pilot does. A loss of
/// speed would add the pull that flies slower to the pull for the turn. The gradient of a flight test's steady
/// turns: the pitch rate in one is (g + 1) / g times a pull-up's.
pub fn force_per_g_in_turn(ac: &Aircraft, earth: &Earth, t: &Trimmed, g: f64, side: f64) -> f64 {
    const ROLL_IN: f64 = 2.0;
    const SECONDS: f64 = 10.0;
    /// Rad of bank for each m/s of airspeed lost.
    const DESCEND: f64 = 0.05;
    let base = forces(ac, t);
    let bank = (1.0 / g).acos();
    let speed = telemetry(ac, earth, &t.state).ias;
    let mut roll = Loop { sum: base.roll, ..Loop::new(2.0, 0.5, -0.6, (-1.0, 1.0)) };
    let mut pitch = Loop { sum: base.pitch, ..Loop::new(0.15, 0.4, 0.0, (-1.0, 1.0)) };
    let mut feet = Loop { sum: base.yaw, ..Loop::new(2.0, 1.0, 0.0, (-1.0, 1.0)) };
    let start = t.state.time;
    let mut n = 1.0;
    let (_, trace) = fly(ac, earth, t.state, SECONDS, 1, |s: &State, tel: &Telemetry| {
        let ramp = ((s.time - start) / ROLL_IN).min(1.0);
        let c = Controls {
            roll: roll.output(side.signum() * ramp * (bank + (DESCEND * (speed - tel.ias)).clamp(-0.3, 0.5)) - tel.roll, s.omega.x),
            pitch: pitch.output(1.0 + (g - 1.0) * ramp - n, 0.0),
            yaw: feet.output(tel.beta, 0.0),
            ..base
        };
        n = rates(ac, earth, s, &c).load_factor();
        c
    });
    let held: Vec<&Sample> = trace.iter().filter(|x| x.state.time - start >= SECONDS - 1.0).collect();
    let mean = |f: &dyn Fn(&Sample) -> f64| held.iter().map(|x| f(x)).sum::<f64>() / held.len() as f64;
    let factor = mean(&|x| rates(ac, earth, &x.state, &x.controls).load_factor());
    (mean(&|x| x.controls.pitch) - base.pitch) * ac.controls.strength(sim::controls::Axis::Pitch) / (factor - 1.0)
}

/// The pull, N, that holds a steady flight at `equivalent` airspeed
/// with the trim tab and throttle of `t` (a trim at `altitude`, solved
/// by `p`): the stick force against speed about a trim.
pub fn force_off_trim(ac: &Aircraft, earth: &Earth, p: &Problem, t: &Trimmed, equivalent: f64) -> Option<f64> {
    let speed = true_airspeed(equivalent, p.altitude, earth);
    let off = Problem {
        stick_free: false,
        tab: t.steady.pitch,
        given: [Variable::Speed, Variable::Throttle],
        start: Steady { speed, pitch: 0.0, throttle: t.steady.throttle, ..t.steady },
        ..*p
    };
    let held = trim(ac, earth, &off);
    held.converged.then_some(held.state.stick.x)
}

/// The steady roll rate a full lateral force from wings level gives,
/// deg/s: the most in the first three seconds, by when the roll has
/// built up.
pub fn roll_rate(ac: &Aircraft, earth: &Earth, t: &Trimmed, fraction: f64) -> f64 {
    let c = Controls { roll: fraction, ..forces(ac, t) };
    let (_, trace) = fly(ac, earth, t.state, 3.0, 5, |_, _| c);
    trace.iter().map(|x| x.state.omega.x * fraction.signum()).fold(0.0, f64::max).to_degrees()
}

/// The sideslip a pedal force holds, deg: `fraction` of the pilot's
/// strength on the right pedal from the trim `t`, the wings held level
/// with the stick, sideslip's mean over the last of `seconds`.
pub fn pedal_sideslip(ac: &Aircraft, earth: &Earth, t: &Trimmed, fraction: f64, seconds: f64) -> f64 {
    let base = forces(ac, t);
    let mut wings = Loop { sum: 0.0, ..Loop::new(1.5, 0.5, -0.4, (-1.0, 1.0)) };
    let (_, trace) = fly(ac, earth, t.state, seconds, 5, |s: &State, tel: &Telemetry| {
        // A lateral force from a loop that holds the wings level.
        let roll = wings.output(-tel.roll, s.omega.x);
        Controls { yaw: base.yaw + fraction, roll, by_position: false, ..base }
    });
    let last: Vec<f64> = trace.iter().filter(|x| x.state.time > seconds - 1.0).map(|x| x.telemetry.beta).collect();
    (last.iter().sum::<f64>() / last.len() as f64).to_degrees()
}

/// Trimming a held force out, as a pilot does: from the trim `t`, a
/// pilot pulls or pushes to hold the attitude that holds `equivalent`
/// airspeed (wings level, throttle as trimmed), and while a force is held moves the trim tab
/// the way that takes it off, at `trim_rate` of the tab's travel a
/// second, as the trim keys do. After `seconds` the stick is let go.
/// Returns the force held when let go, N, the airspeed then, and the
/// airspeed `after` seconds later, m/s EAS.
pub fn trim_out(ac: &Aircraft, earth: &Earth, t: &Trimmed, equivalent: f64, trim_rate: f64, seconds: f64, after: f64) -> (f64, f64, f64) {
    use sim::controls::Axis;
    let strength = ac.controls.strength(Axis::Pitch);
    let base = forces(ac, t);
    // The pilot flies the attitude, and the attitude for the speed.
    let start = telemetry(ac, earth, &t.state).pitch;
    let mut speed = Loop::new(0.01, 0.002, 0.0, (-0.3, 0.3));
    let mut wings = Loop::new(1.5, 0.5, -0.4, (-1.0, 1.0));
    let mut trim = base.trim;
    let (held, trace) = fly(ac, earth, t.state, seconds, 25, |s: &State, tel: &Telemetry| {
        let attitude = start + speed.output(tel.ias - equivalent, 0.0);
        let pitch = (2.0 * (attitude - tel.pitch) - 0.8 * s.omega.y).clamp(-1.0, 1.0);
        let roll = wings.output(-tel.roll, s.omega.x);
        // Trim the force away: a pull wants nose-up trim. Held still
        // within a pound of force, as a pilot's thumb is.
        if (pitch * strength).abs() > sim::controls::POUND_FORCE {
            trim = (trim + trim_rate * DT * pitch.signum()).clamp(-1.0, 1.0);
        }
        Controls { pitch, roll, trim, ..base }
    });
    let force = trace.last().map_or(0.0, |x| x.state.stick.x);
    let released = Controls { pitch: 0.0, roll: 0.0, trim, ..base };
    let mut wings = Loop::new(1.5, 0.5, -0.4, (-1.0, 1.0));
    let (end, _) = fly(ac, earth, held, after, 250, |s: &State, tel: &Telemetry| {
        Controls { roll: wings.output(-tel.roll, s.omega.x), ..released }
    });
    let ias = |s: &State| telemetry(ac, earth, s).ias;
    (force, ias(&held), ias(&end))
}

/// How far one `step` of the pitch trim moves a steady flight, the
/// throttle held: the steady vertical speed, m/s, and true airspeed,
/// m/s, a step of the tab up (nose up) from `t`, a trim of `p` with the
/// stick free, less a step down, halved.
pub fn per_trim_step(ac: &Aircraft, earth: &Earth, p: &Problem, t: &Trimmed, step: f64) -> (f64, f64) {
    let at = |tab: f64| {
        let held = Problem { given: [Variable::Throttle, Variable::Pitch], start: Steady { pitch: tab, ..t.steady }, ..*p };
        let s = trim(ac, earth, &held);
        assert!(s.converged, "no steady flight at tab {tab}");
        s.steady
    };
    let (up, down) = (at(t.steady.pitch + step), at(t.steady.pitch - step));
    let climb = |s: Steady| s.speed * s.gamma.sin();
    ((climb(up) - climb(down)) / 2.0, (up.speed - down.speed) / 2.0)
}
