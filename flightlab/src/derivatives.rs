//! An aircraft's stability and control derivatives, stick fixed, about
//! a trimmed level flight at a loading of your choosing, beside the
//! dε/dα its tail strips see; and, to take Cm_alpha apart, the main wing
//! alone (`--bare`), one surface alone (`--alone`), or some surfaces
//! with or without the bodies (`--keep`, `--bodies`). The parts are
//! measured with the trim's controls: for them stick fixed, build the
//! aircraft with the elevator's hinge moment in alpha at zero.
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
    /// Also one surface alone (its name in airframe.toml): its lift
    /// slope on its own area, about the same state.
    #[arg(long)]
    alone: Option<String>,
    /// Also these surfaces together (names, comma separated), with
    /// `--bodies` the bodies' volume kept: Cm_alpha about the same state.
    #[arg(long)]
    keep: Option<String>,
    #[arg(long)]
    bodies: bool,
}

/// The area-weighted angle of attack the pitch surface's strips meet,
/// every strip's induced velocity counted (the slipstream not), rad.
fn tail_alpha(ac: &sim::Aircraft, s: &sim::State) -> f64 {
    let n = ac.strips.len();
    let v_body = s.att.conjugate() * s.vel;
    let (mut sum, mut area) = (0.0, 0.0);
    for (i, strip) in ac.strips.iter().enumerate().filter(|(_, s)| s.pitch_surface) {
        let mut flow = -(v_body + s.omega.cross(strip.at));
        for j in 0..n {
            flow += ac.influence[i * n + j] * s.circulation[j] + ac.influence_delayed[i * n + j] * s.wake[j];
        }
        sum += strip.area * flow.dot(strip.normal).atan2(flow.dot(strip.chord_dir));
        area += strip.area;
    }
    sum / area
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
        let settled = |dalpha: f64| {
            let x = flightlab::trim::Steady { alpha: t.steady.alpha + dalpha, ..t.steady };
            settle(&ac, earth, state(&p, &x, &t.state), &t.controls, 400)
        };
        println!("in place: the tail's local alpha per alpha {:.3}", (tail_alpha(&ac, &settled(0.01)) - tail_alpha(&ac, &settled(-0.01))) / 0.02);
        println!("{d:#?}");
        if let Some(keep) = &args.keep {
            let keep: Vec<&str> = keep.split(',').collect();
            let mut desc = ac.description.clone();
            for s in desc.strips.iter_mut().filter(|s| !keep.contains(&s.surface.as_str())) {
                s.chord *= 1e-6;
            }
            if !args.bodies {
                for b in &mut desc.bodies {
                    b.volume = 0.0;
                }
            }
            let mut some = sim::Aircraft::new(desc).unwrap();
            some.cg = ac.cg;
            let at = |dalpha: f64| {
                let x = flightlab::trim::Steady { alpha: t.steady.alpha + dalpha, ..t.steady };
                measure::coefficients(&some, earth, &state(&p, &x, &t.state), &t.controls).0
            };
            let (a, b) = (at(0.01), at(-0.01));
            println!("{keep:?}{}: CL_alpha {:.3}, Cm_alpha {:.3}", if args.bodies { " with the bodies" } else { "" }, (a.lift - b.lift) / 0.02, (a.pitch - b.pitch) / 0.02);
        }
        let surfaces: Vec<String> = if args.bare {
            vec![ac.strips.iter().zip(&ac.description.strips).find(|(s, _)| s.main).map(|(_, d)| d.surface.clone()).unwrap()]
        } else {
            Vec::new()
        };
        for main in surfaces.into_iter().chain(args.alone.clone()) {
            let mut desc = ac.description.clone();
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
            let settled = |dalpha: f64| {
                let x = flightlab::trim::Steady { alpha: t.steady.alpha + dalpha, ..t.steady };
                settle(&bare, earth, state(&p, &x, &t.state), &t.controls, 400)
            };
            println!("{main} alone: the tail's local alpha per alpha {:.3}", (tail_alpha(&bare, &settled(0.01)) - tail_alpha(&bare, &settled(-0.01))) / 0.02);
            let (a, b) = (at(0.01), at(-0.01));
            let (cla, cma) = ((a.lift - b.lift) / 0.02, (a.pitch - b.pitch) / 0.02);
            let area: f64 = bare.strips.iter().zip(&bare.description.strips).filter(|(_, d)| d.surface == main).map(|(s, _)| s.area).sum();
            println!("{main} alone: lift slope {:.3} per radian on its own {area:.3} m^2", cla * bare.wing_area / area);
            println!("{main} alone: CL_alpha {cla:.3}, Cm_alpha {cma:.3}, aerodynamic centre {:+.3} of the chord behind the centre of gravity", -cma / cla);
        }
    });
}
