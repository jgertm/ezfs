//! The published figures of the T-38A as flights: T.O. 1T-38A-1 and NASA
//! CR-96008. See reference/performance.toml for the conditions. The manual's
//! indicated airspeeds are taken as calibrated: below Mach 0.9 they differ by less than
//! three knots (T.O. 1T-38A-1, p. A1-3).
use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::trim::{Problem, Steady, Trimmed, trim};
use flightlab::{Day, FOOT, KNOT, POUND};
use sim::atmosphere::G0;
use sim::{Aircraft, Earth, powerplant};

/// The lever at military thrust: the afterburner starts above it.
fn military(ac: &Aircraft) -> f64 {
    ac.jets[0].engine.reheat().expect("an afterburner").from
}

fn lever(ac: &Aircraft, afterburner: bool) -> f64 {
    if afterburner { 1.0 } else { military(ac) }
}

/// A standard day with the ground out of the way.
fn aloft() -> Day {
    Day { elevation: -1000.0, ..Day::STANDARD }
}

fn sound(earth: &Earth, h: f64) -> f64 {
    earth.weather.air(h).speed_of_sound
}

/// The true airspeed that shows as `calibrated`, m/s both.
fn from_calibrated(calibrated: f64, h: f64, earth: &Earth) -> f64 {
    let air = earth.weather.air(h);
    let shows = |tas: f64| {
        let s = sim::State::at(sim::Geodetic { height: h, ..flightlab::site() }, 0.0, tas);
        sim::aero::calibrated_airspeed(&sim::aero::air_data(&s, air, Default::default()))
    };
    let (mut low, mut high) = (0.5 * calibrated, 4.0 * calibrated);
    for _ in 0..40 {
        let tas = 0.5 * (low + high);
        if shows(tas) < calibrated { low = tas } else { high = tas }
    }
    0.5 * (low + high)
}

/// The trim at the greatest of the speeds where `excess` falls through
/// zero, by bisection between two Mach numbers.
fn fastest(between: [f64; 2], fly: impl Fn(f64) -> Trimmed) -> Option<f64> {
    let [mut low, mut high] = between;
    for _ in 0..9 {
        let mach = 0.5 * (low + high);
        let t = fly(mach);
        if !t.converged {
            return None;
        }
        if t.steady.gamma > 0.0 { low = mach } else { high = mach }
    }
    Some(0.5 * (low + high))
}

/// The rate of climb, m/s, on a schedule of Mach numbers that changes by
/// `slope` for each metre: the excess power of a steady climb there, less
/// what the change of speed takes.
fn climbing(ac: &Aircraft, earth: &Earth, h: f64, mach: f64, slope: f64, throttle: f64) -> Option<f64> {
    let speed = |h: f64, mach: f64| mach * sound(earth, h);
    let v = speed(h, mach);
    let mut start = Problem::at_throttle(h, v, throttle);
    start.start.gamma = 0.2;
    let t = trim(ac, earth, &start);
    let gradient = (speed(h + 100.0, mach + 100.0 * slope) - speed(h - 100.0, mach - 100.0 * slope)) / 200.0;
    t.converged.then(|| measure::rate_of_climb(&t) / (1.0 + v * gradient / G0))
}

/// Both engines' thrust in a trim, N.
fn thrust(ac: &Aircraft, earth: &Earth, t: &Trimmed) -> f64 {
    sim::telemetry::powerplant(ac, earth, &t.state, &t.controls).thrust
}

/// The stall speed at one g, m/s: the speed at the greatest lift
/// coefficient, over the root of the load factor there (14 CFR 25.103).
/// The T-38A's nose does not fall in a stall: it sinks (T.O. 1T-38A-1, p.
/// 6-1), so the lowest speed that it reaches is a fall and not a stall.
fn one_g_stall(trace: &[flightlab::Sample]) -> f64 {
    let speed = |x: &flightlab::Sample| x.telemetry.ias / (x.state.load_factor.max(0.1) * x.telemetry.alpha.cos()).sqrt();
    trace.iter().map(speed).fold(f64::MAX, f64::min)
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();

    let stalls = r.table("stall");
    let height = stalls.condition("altitude_ft") * FOOT;
    for row in stalls.rows() {
        let [flap, weight, kias] = ["flap_percent", "weight_lb", "kias"].map(|c| row.get(c));
        checks.push(Check::new(
            format!("idle stall, {flap}% flap, {weight} lb"),
            "KCAS",
            kias,
            0.05 * kias,
            weight == 10000.0,
            move |ac, _| {
                let ac = ac.loaded(weight * POUND, 0.0);
                let day = Day { elevation: height - 1000.0, ..Day::STANDARD };
                day.earth(|earth| {
                    let (_, trace) = measure::stall_flown(&ac, earth, height, flap / 100.0, 1.35 * kias * KNOT);
                    Some(one_g_stall(&trace) / KNOT)
                })
            },
        ));
    }

    // One engine gives the thrust: the drag is that of straight flight with
    // both, which the chart also shows for all altitudes.
    for row in r.table("thrust_required").rows() {
        let [weight, kias, pounds] = ["weight_lb", "kias", "thrust_lb"].map(|c| row.get(c));
        checks.push(Check::new(
            format!("thrust, gear down, {weight} lb, {kias} KIAS"),
            "lbf",
            pounds,
            0.13 * pounds,
            weight == 9000.0 || weight == 12000.0,
            move |ac, _| {
                let ac = ac.loaded(weight * POUND, 0.0);
                aloft().earth(|earth| {
                    let level = Problem::level(600.0, from_calibrated(kias * KNOT, 600.0, earth));
                    let start = Steady { alpha: 0.12, ..level.start };
                    let t = trim(&ac, earth, &Problem { flap: 0.6, start, ..level });
                    t.converged.then(|| thrust(&ac, earth, &t) / (POUND * G0))
                })
            },
        ));
    }

    let envelope = r.table("envelope");
    let weight = envelope.condition("weight_lb");
    for row in envelope.rows() {
        let [burning, h, mach] = ["afterburner", "altitude_ft", "mach"].map(|c| row.get(c));
        let name = if burning > 0.0 { "maximum" } else { "military" };
        // Thrust and drag change almost alike with the Mach number above
        // Mach 1, so a small error of either moves the greatest Mach number
        // far. Their ratio at the published one is what the fit takes.
        checks.push(Check::new(format!("{name} level, {h} ft, Mach {mach}"), "drag/thrust", 1.0, 0.08, true, move |ac, _| {
            let ac = ac.loaded(weight * POUND, 0.0);
            aloft().earth(|earth| {
                let h = h * FOOT;
                let t = trim(&ac, earth, &Problem::at_throttle(h, mach * sound(earth, h), lever(&ac, burning > 0.0)));
                t.converged.then(|| 1.0 - ac.mass * G0 * t.steady.gamma.sin() / thrust(&ac, earth, &t))
            })
        }));
        let tolerance = if mach > 1.1 { 0.08 } else { 0.03 };
        checks.push(Check::new(format!("{name} level, {h} ft"), "Mach", mach, tolerance, false, move |ac, _| {
            let ac = ac.loaded(weight * POUND, 0.0);
            aloft().earth(|earth| {
                let h = h * FOOT;
                fastest([mach - 0.2, mach + 0.2], |m| {
                    trim(&ac, earth, &Problem::at_throttle(h, m * sound(earth, h), lever(&ac, burning > 0.0)))
                })
            })
        }));
    }

    for (id, burning) in [("climb_max", true), ("climb_mil", false)] {
        let table = r.table(id);
        let start = table.condition("weight_lb");
        let rows: Vec<[f64; 3]> = table.rows().map(|row| ["altitude_ft", "mach", "minutes"].map(|c| row.get(c))).collect();
        for pair in rows.windows(2) {
            let ([h0, m0, t0], [h1, m1, t1]) = (pair[0], pair[1]);
            // The fuel that the climb has used by then: the chart's 830 lb in
            // the 6 minutes to 50,000 ft, and 420 lb in the 6.5 to 35,000.
            let used = if burning { 138.0 } else { 65.0 } * 0.5 * (t0 + t1);
            let minutes = t1 - t0;
            let book = (h1 - h0) / minutes;
            checks.push(Check::new(
                format!("{} climb, {h0} to {h1} ft", if burning { "maximum" } else { "military" }),
                "ft/min",
                book,
                // Four per cent of the thrust and of the drag is up to 18% of
                // the rate. The two times are read to about this many minutes.
                book * 0.18f64.hypot(if burning { 0.04 } else { 0.1 } / minutes),
                true,
                move |ac, _| {
                    let ac = ac.loaded((start - used) * POUND, 0.0);
                    aloft().earth(|earth| {
                        let slope = (m1 - m0) / ((h1 - h0) * FOOT);
                        let (h, mach) = (0.5 * (h0 + h1) * FOOT, 0.5 * (m0 + m1));
                        Some(climbing(&ac, earth, h, mach, slope, lever(&ac, burning))? / FOOT * 60.0)
                    })
                },
            ));
        }
    }

    let [weight, h, mach, celsius, flow] =
        ["weight_lb", "altitude_ft", "mach", "celsius", "fuel_lb_h"].map(|k| r.value("cruise", k));
    checks.push(Check::new("cruise, Mach 0.8 at 20,000 ft", "lb/h", flow, 0.08 * flow, true, move |ac, _| {
        let ac = ac.loaded(weight * POUND, 0.0);
        let day = Day { elevation: 0.0, ..Day::at_temperature(h, celsius) };
        day.earth(|earth| {
            let h = h * FOOT;
            let t = trim(&ac, earth, &Problem::level(h, mach * sound(earth, h)));
            t.converged.then(|| powerplant(&ac, earth, &t.state, &t.controls).fuel_flow / POUND * 3600.0)
        })
    }));

    // Both engines windmill, and the tanks are empty.
    let (kias, far) = (r.value("glide", "kias"), r.value("glide", "nmi_per_1000_ft") * 6076.12 / 1000.0);
    checks.push(Check::new("glide ratio at the manual's speed", "", far, 0.13 * far, false, move |ac, _| {
        let h = 10000.0 * FOOT;
        let mut used = [0.0; sim::fuel::MAX_TANKS];
        ac.tanks.iter().zip(&mut used).for_each(|(tank, used)| *used = tank.holds);
        aloft().earth(|earth| {
            let p = Problem::at_throttle(h, from_calibrated(kias * KNOT, h, earth), 0.0);
            let start = Steady { gamma: -0.1, ..p.start };
            let t = trim(ac, earth, &Problem { cutoff: true, used, start, ..p });
            t.converged.then(|| -1.0 / t.steady.gamma.tan())
        })
    }));

    // At the service ceiling an aircraft still climbs at 100 ft/min.
    for row in r.table("single_engine_ceiling").rows() {
        let [burning, weight, ceiling, kcas] = ["afterburner", "weight_lb", "altitude_ft", "kcas"].map(|c| row.get(c));
        checks.push(Check::new(
            format!("one engine, {} ceiling, {weight} lb", if burning > 0.0 { "maximum" } else { "military" }),
            "ft",
            ceiling,
            3000.0,
            false,
            move |ac, _| {
                let ac = ac.loaded(weight * POUND, 0.0);
                aloft().earth(|earth| {
                    let rate = |h: f64| {
                        let p = Problem::at_throttle(h, from_calibrated(kcas * KNOT, h, earth), lever(&ac, burning > 0.0));
                        let t = trim(&ac, earth, &Problem { shut: [false, true, false, false], ..p });
                        t.converged.then(|| measure::rate_of_climb(&t) / FOOT * 60.0)
                    };
                    let (mut low, mut high) = ((ceiling - 12000.0) * FOOT, (ceiling + 8000.0) * FOOT);
                    for _ in 0..8 {
                        let h = 0.5 * (low + high);
                        if rate(h)? > 100.0 { low = h } else { high = h }
                    }
                    Some(low / FOOT)
                })
            },
        ));
    }
    checks
}
