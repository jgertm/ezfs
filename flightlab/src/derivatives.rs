//! An aircraft's stability and control derivatives, stick fixed, about
//! a trimmed level flight at a loading of your choosing, beside the
//! dε/dα its tail strips see.
//!
//!     bazelisk run //flightlab:derivatives -- --flight assets/aircraft/c172sp/flight.json --kg 950 --forward 0.05 --knots 104
//!
//! For looking at; nothing is built from it.

use clap::Parser;
use flightlab::trim::{Problem, settle, state, trim};
use flightlab::{Day, KNOT, measure};

#[derive(Parser)]
#[command(about = "Stability and control derivatives about a trimmed level flight")]
struct Args {
    /// The built flight model, a .json file.
    #[arg(long)]
    flight: String,
    /// Mass, kg; the reference loading's if left out.
    #[arg(long)]
    kg: Option<f64>,
    /// How far ahead of the reference loading's the centre of gravity is, m.
    #[arg(long, default_value_t = 0.0)]
    forward: f64,
    /// True airspeed, kt.
    #[arg(long, default_value_t = 104.0)]
    knots: f64,
    /// Height, m, standard day.
    #[arg(long, default_value_t = 1000.0)]
    altitude: f64,
    /// Also the main wing alone: its lift slope and aerodynamic centre,
    /// with the other surfaces cut to nothing and the bodies without
    /// volume, about the same state.
    #[arg(long)]
    bare: bool,
}

fn main() {
    let args = Args::parse();
    let base = flightlab::load(&args.flight);
    let ac = base.loaded(args.kg.unwrap_or(base.mass), args.forward);
    Day::STANDARD.earth(|earth| {
        let p = Problem::level(args.altitude, args.knots * KNOT);
        let t = trim(&ac, earth, &p);
        assert!(t.converged, "no trim");
        let d = measure::derivatives(&ac, earth, &p, &t);
        // The wing's downwash at the tail's strips, area-weighted.
        let n = ac.strips.len();
        let eps = |dalpha: f64| {
            let x = flightlab::trim::Steady { alpha: t.steady.alpha + dalpha, ..t.steady };
            let s = settle(&ac, earth, state(&p, &x, &t.state), &t.controls, 400);
            let (mut sum, mut area) = (0.0, 0.0);
            for (i, strip) in ac.strips.iter().enumerate().filter(|(_, s)| s.pitch_surface) {
                let mut w = glam::DVec3::ZERO;
                for j in (0..n).filter(|&j| ac.strips[j].main) {
                    w += ac.influence[i * n + j] * s.circulation[j] + ac.influence_delayed[i * n + j] * s.wake[j];
                }
                sum += strip.area * -w.dot(strip.normal) / t.steady.speed;
                area += strip.area;
            }
            sum / area
        };
        println!("CL {:.3}, alpha {:.2} deg, d eps / d alpha {:.3}", d.lift, t.steady.alpha.to_degrees(), (eps(0.01) - eps(-0.01)) / 0.02);
        println!("{d:#?}");
        if args.bare {
            let mut desc = ac.description.clone();
            let main = ac.strips.iter().zip(&desc.strips).find(|(s, _)| s.main).map(|(_, d)| d.surface.clone()).unwrap();
            for s in desc.strips.iter_mut().filter(|s| s.surface != main) {
                s.chord *= 1e-6;
            }
            for b in &mut desc.bodies {
                b.volume = 0.0;
            }
            let mut bare = sim::Aircraft::new(desc).unwrap();
            bare.cg = ac.cg;
            let at = |dalpha: f64| {
                let x = flightlab::trim::Steady { alpha: t.steady.alpha + dalpha, ..t.steady };
                measure::coefficients(&bare, earth, &state(&p, &x, &t.state), &t.controls).0
            };
            let (a, b) = (at(0.01), at(-0.01));
            let (cla, cma) = ((a.lift - b.lift) / 0.02, (a.pitch - b.pitch) / 0.02);
            println!("the wing alone: CL_alpha {cla:.3}, Cm_alpha {cma:.3}, aerodynamic centre {:+.3} of the chord behind the centre of gravity", -cma / cla);
        }
    });
}
