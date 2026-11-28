//! Where an aircraft's climb comes from, speed by speed: at full
//! throttle, flaps up, at a pressure altitude on a standard day, the
//! rate of climb at each equivalent airspeed, and the two powers it is
//! the difference of.
//!
//!     bazelisk run //flightlab:climb_sweep -- --altitude 0 --altitude 8000
//!
//! For each speed: the rate of climb, the engine's speed and shaft
//! power, the propeller's thrust and efficiency (thrust times true
//! airspeed over shaft power), and the airframe's lift and drag
//! coefficients without the propeller's own force (`measure::
//! coefficients`, the slipstream's effect on the airframe included).
//! At the end, the airframe's drag polar fitted to those points as
//! CD = CD0 + CL^2 / (pi A e), and the speeds of least power required
//! that polar gives, beside the speed of best climb.
//!
//! The speeds are trimmed on every core, each thread with its own earth.

use clap::Parser;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT, measure};
use sim::{Aircraft, powerplant};

#[derive(Parser)]
#[command(about = "Rate of climb against speed, and the power available and required behind it")]
struct Args {
    /// The built flight model, a .json file.
    #[arg(long, default_value = "assets/aircraft/c172sp/flight.json")]
    flight: String,
    /// Pressure altitudes to sweep at, ft, standard day.
    #[arg(long, default_values_t = [0.0])]
    altitude: Vec<f64>,
    /// Slowest and fastest equivalent airspeed, kt.
    #[arg(long, default_value_t = 55.0)]
    from: f64,
    #[arg(long, default_value_t = 110.0)]
    to: f64,
    /// Step between speeds, kt.
    #[arg(long, default_value_t = 1.0)]
    step: f64,
    /// Throttle, 0 to 1: 0 sweeps a glide with the throttle closed.
    #[arg(long, default_value_t = 1.0)]
    throttle: f64,
}

/// One speed of the sweep.
#[derive(Clone, Copy)]
struct Point {
    keas: f64,
    tas: f64,
    fpm: f64,
    rpm: f64,
    shaft: f64,
    thrust: f64,
    lift: f64,
    drag: f64,
}

fn sweep(ac: &Aircraft, altitude_ft: f64, throttle: f64, speeds: &[f64]) -> Vec<Option<Point>> {
    let height = altitude_ft * FOOT;
    let day = Day { elevation: height - 1000.0, ..Day::STANDARD };
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let mut out: Vec<(usize, Option<Point>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|k| {
                scope.spawn(move || {
                    day.earth(|earth| {
                        (k..speeds.len())
                            .step_by(threads)
                            .map(|n| {
                                let keas = speeds[n];
                                let t = measure::climb(ac, earth, height, keas * KNOT, throttle, 0.0);
                                if !t.converged {
                                    return (n, None);
                                }
                                let p = powerplant(ac, earth, &t.state, &t.controls);
                                let (c, _) = measure::coefficients(ac, earth, &t.state, &t.controls);
                                (
                                    n,
                                    Some(Point {
                                        keas,
                                        tas: t.steady.speed,
                                        fpm: measure::rate_of_climb(&t) / FEET_PER_MINUTE,
                                        rpm: t.state.engine_speed * 60.0 / std::f64::consts::TAU,
                                        shaft: p.power,
                                        thrust: p.thrust,
                                        lift: c.lift,
                                        drag: c.drag,
                                    }),
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("a thread of climbs")).collect()
    });
    out.sort_by_key(|(n, _)| *n);
    out.into_iter().map(|(_, p)| p).collect()
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    let aspect = ac.wing_span * ac.wing_span / ac.wing_area;
    let n = ((args.to - args.from) / args.step).floor() as usize;
    let speeds: Vec<f64> = (0..=n).map(|i| args.from + i as f64 * args.step).collect();
    for &altitude in &args.altitude {
        println!("\n{} at {altitude:.0} ft, standard day, throttle {:.2}, flaps up, {:.0} kg", args.flight, args.throttle, ac.mass);
        println!(" KEAS  KTAS  ft/min   RPM  shaft hp  thrust N   eta  thrust hp   CL      CD    drag hp");
        let points: Vec<Point> = sweep(&ac, altitude, args.throttle, &speeds).into_iter().flatten().collect();
        let air = sim::atmosphere::air(altitude * FOOT, 0.0);
        for p in &points {
            let q = 0.5 * air.density * p.tas * p.tas;
            let hp = 745.7;
            println!(
                "{:5.0} {:5.1} {:7.0} {:5.0} {:9.1} {:9.0} {:5.3} {:9.1} {:6.3} {:7.4} {:8.1}",
                p.keas,
                p.tas / KNOT,
                p.fpm,
                p.rpm,
                p.shaft / hp,
                p.thrust,
                p.thrust * p.tas / p.shaft,
                p.thrust * p.tas / hp,
                p.lift,
                p.drag,
                q * ac.wing_area * p.drag * p.tas / hp,
            );
        }
        if let Some(best) = points.iter().max_by(|a, b| a.fpm.total_cmp(&b.fpm)) {
            println!("best climb {:.0} KEAS, {:.0} ft/min", best.keas, best.fpm);
        }
        // CD = CD0 + K CL^2, least squares.
        let m = points.len() as f64;
        let (sx, sy) = points.iter().fold((0.0, 0.0), |(x, y), p| (x + p.lift * p.lift, y + p.drag));
        let (sxx, sxy) = points.iter().fold((0.0, 0.0), |(xx, xy), p| {
            let x = p.lift * p.lift;
            (xx + x * x, xy + x * p.drag)
        });
        let k = (m * sxy - sx * sy) / (m * sxx - sx * sx);
        let cd0 = (sy - k * sx) / m;
        let e = 1.0 / (std::f64::consts::PI * aspect * k);
        // Least power required: CL = sqrt(3 CD0 / K); least drag: sqrt(CD0 / K).
        let weight = ac.mass * 9.80665;
        let speed_at = |cl: f64| (2.0 * weight / (sim::atmosphere::SEA_LEVEL_DENSITY * ac.wing_area * cl)).sqrt() / KNOT;
        println!(
            "polar: CD0 {cd0:.4}, e {e:.3} (A {aspect:.2}); least power at {:.0} KEAS, least drag at {:.0} KEAS",
            speed_at((3.0 * cd0 / k).sqrt()),
            speed_at((cd0 / k).sqrt())
        );
    }
}
