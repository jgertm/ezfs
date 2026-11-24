use clap::Parser;
use flightlab::measure::*;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, KNOT, FOOT};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    flight: String,
    #[arg(long)]
    quick: bool,
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    Day::STANDARD.earth(|earth| {
        let p = Problem::level(1500.0, 110.0 * KNOT);
        let t = trim(&ac, earth, &p);
        println!("{:?}", t.steady);
        let d = derivatives(&ac, earth, &p, &t);
        if args.quick { println!("CLa {:.3} Cma {:.3} Cmq {:.2} Cnb {:.3} Clb {:.3} Clp {:.3} CD {:.4} NP {:.3}", d.lift_alpha, d.pitch_alpha, d.pitch_q, d.yaw_beta, d.roll_beta, d.roll_p, d.drag, 0.308 - d.pitch_alpha / d.lift_alpha); return; }
        println!("{:#?}", d);
        println!("static rpm {} idle {}", static_rpm(&ac, earth, 1.0), static_rpm(&ac, earth, 0.0));
        for flap in [0.0, 1.0/3.0, 1.0] {
            println!("stall steady flap {flap}: {} kt", stall_speed_steady(&ac, earth, 1000.0, flap) / KNOT);
            let (v, tr) = stall_flown(&ac, earth, 1000.0, flap, 65.0*KNOT);
            println!("stall flown {} kt, alt lost {}", v / KNOT, 1000.0 - tr.last().unwrap().telemetry.altitude);
        }
        let (v, r) = best_glide(&ac, earth, 1000.0, (55.0*KNOT, 90.0*KNOT));
        println!("best glide {} kt ratio {}", v / KNOT, r);
        for (alt, rpm) in [(2000.0, 2500.0), (8000.0, 2500.0), (8000.0,2700.0)] {
            let t = cruise(&ac, earth, alt * FOOT, rpm, 55.0);
            let (ff, pf) = fuel_and_power(&ac, earth, &t);
            println!("cruise {alt} {rpm}: tas {} kt thr {} power {} ff {} gph conv {}", t.steady.speed / KNOT, t.steady.throttle, pf, ff * 3600.0 / flightlab::GALLON_AVGAS, t.converged);
        }
        for alt in [200.0, 4000.0, 8000.0, 12000.0] {
            let t = climb(&ac, earth, alt * FOOT, 73.0 * KNOT, 1.0, 0.0);
            println!("climb {alt}: {} fpm rpm {} rud {}", rate_of_climb(&t) / flightlab::FEET_PER_MINUTE, t.steady.engine_speed * 9.549, t.steady.rudder);
        }
        if let Some((to, _)) = takeoff(&ac, earth, 1.0/3.0, 53.0 * KNOT, 58.0 * KNOT) {
            println!("takeoff roll {} ft, 50ft {} ft, vlof {} v50 {}", to.ground_roll / FOOT, to.over_obstacle / FOOT, to.liftoff_speed / KNOT, to.obstacle_speed / KNOT);
        } else { println!("takeoff failed"); }
        if let Some((l, _)) = landing(&ac, earth, 1.0, 62.0 * KNOT) {
            println!("landing roll {} ft, 50ft {} ft, vtd {} sink {}", l.ground_roll / FOOT, l.over_obstacle / FOOT, l.touchdown_speed / KNOT, l.touchdown_sink);
        } else { println!("landing failed"); }
    });
}
