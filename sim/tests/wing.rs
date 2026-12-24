//! The strip model against lifting-line theory: plain wings, alone in
//! the air, compared with the classical results.

use std::collections::BTreeMap;

use glam::DVec3;
use sim::aero::{GroundPlane, air_data, evaluate};
use sim::controls::{Channel, ControlSystem, Controller, Drive, Hinge};
use sim::aircraft::{Aero, Body, Description, Hull, Inertia, Input, StripControl, StripDescription};
use sim::dynamics::relaxed;
use sim::propulsion::{BladeStation, Engine, Piston, Propeller};
use sim::section::{Flap, Section, Subsonic};
use sim::{Aircraft, Controls, Geodetic, State};

fn section(lift_slope: f64) -> Section {
    Section::Subsonic(Subsonic {
        lift_slope,
        zero_lift_alpha: 0.0,
        stall_alpha: 0.5,
        negative_stall_alpha: -0.5,
        stall_sharpness: 60.0,
        separation_lag: 3.0,
        drag_min: 0.0,
        drag_min_lift: 0.0,
        drag_rise: 0.0,
        moment: 0.0,
        drag_broadside: 1.98,
        critical_mach: 0.7,
    })
}

/// A wing of `n` strips with the chord a function of the spanwise
/// position y / (b/2), and nothing else that matters: a propeller far
/// away that does not turn.
fn wing(span: f64, chord: impl Fn(f64) -> f64, n: usize) -> Aircraft {
    let edge = |i: usize| -0.5 * span * (std::f64::consts::PI * i as f64 / n as f64).cos();
    let strips = (0..n)
        .map(|i| {
            let (y0, y1) = (edge(i), edge(i + 1));
            StripDescription {
                surface: "wing".into(),
                section: "wing".into(),
                a: DVec3::new(0.0, y0, 0.0),
                b: DVec3::new(0.0, y1, 0.0),
                chord: chord((y0 + y1) / span),
                chord_dir: DVec3::NEG_X,
                // Every aircraft has an elevator; this one's does nothing.
                aspect_factor: 1.0,
                beside_body: false,
                controls: vec![StripControl {
                    input: Input::Elevator,
                    sense: 1.0,
                    sign: 1.0,
                    min: -0.1,
                    max: 0.1,
                    chord_fraction: 1e-9,
                    span_fraction: 1.0,
                }],
            }
        })
        .collect();
    let plain = Flap { effectiveness: 1.0, saturation: 1.0, stall_shift: 0.0, drag: 0.0 };
    Aircraft::new(Description {
        name: "wing".into(),
        mass: 1.0,
        inertia: Inertia { xx: 1.0, yy: 1.0, zz: 1.0, xz: 0.0 },
        wing_area: 1.0,
        wing_span: span,
        chord: 1.0,
        datum: DVec3::ZERO,
        sections: BTreeMap::from([("wing".to_string(), section(std::f64::consts::TAU))]),
        flaps: BTreeMap::from([(Input::Elevator, plain)]),
        strips,
        bodies: Vec::<Body>::new(),
        aero: Aero { circulation_lag: 3.0, parasite_scale: 1.0, profile_scale: 1.0 },
        propeller: Propeller {
            hub: DVec3::new(1000.0, 0.0, 0.0),
            axis: DVec3::X,
            radius: 0.1,
            blades: 2,
            direction: 1.0,
            stations: vec![
                BladeStation { radius: 0.02, chord: 0.01, pitch: 0.3 },
                BladeStation { radius: 0.1, chord: 0.01, pitch: 0.3 },
            ],
            section: "wing".into(),
            pitch_offset: 0.0,
            chord_scale: 1.0,
            inertia: 1.0,
            swirl: 0.0,
            governor: None,
        },
        engine: Engine::Piston(Piston {
            rated_power: 1.0,
            rated_rpm: 1000.0,
            friction: 0.1,
            temperature_exponent: 1.0,
            closed_throttle: 0.05,
            indicated_fuel: 0.0,
            pumping: 0.0,
            ram_recovery: 0.0,
        }),
        controls: {
            let channel = |controller| Channel {
                controller,
                travel: [0.1, 0.1],
                hinge: Hinge { alpha: 0.0, delta: -1.0, tab: 0.0 },
                drive: Drive::Manual,
                strength: None,
            };
            ControlSystem {
                pitch: channel(Controller::Stick),
                roll: channel(Controller::Stick),
                yaw: channel(Controller::Pedals),
            }
        },
        lateral_trim: Default::default(),
        flap_time: 1.0,
        gear_time: None,
        airbrake_time: None,
        contacts: Vec::new(),
        hull: Hull { points: Vec::new() },
        loading: None,
        armaments: Vec::new(),
        fitted: None,
    })
    .unwrap()
}

/// Lift and drag coefficients on the wing's own area at an angle of
/// attack, with the circulations settled. `height` puts the ground that
/// far below.
fn polar(ac: &Aircraft, alpha: f64, height: Option<f64>) -> (f64, f64) {
    let v = 50.0;
    let level = State::at(Geodetic::from_degrees(0.0, 0.0, 1000.0), 0.0, 0.0);
    let s = State {
        vel: level.att * DVec3::new(alpha.cos(), 0.0, alpha.sin()) * v,
        engine_speed: 0.0,
        ..level
    };
    let air = air_data(&s, sim::atmosphere::air(1000.0, 0.0), glam::DVec3::ZERO);
    let c = Controls::default();
    // Level flight: the nose is above the horizon by the angle of attack,
    // so "up" leans forward in body axes.
    let ground = height.map(|h| GroundPlane { up: DVec3::new(alpha.sin(), 0.0, -alpha.cos()), height: h });
    let s = (0..2000).fold(s, |s, _| relaxed(ac, &s, &evaluate(ac, &air, &s, &c, ground), 0.004));
    let f = evaluate(ac, &air, &s, &c, ground).loads.force;
    let area: f64 = ac.strips.iter().map(|strip| strip.area).sum();
    let qs = air.qbar * area;
    (
        (f.x * alpha.sin() - f.z * alpha.cos()) / qs,
        -(f.x * alpha.cos() + f.z * alpha.sin()) / qs,
    )
}

#[test]
fn an_elliptical_wing_has_the_textbook_lift_slope_and_induced_drag() {
    // Prandtl's lifting line gives CL = a alpha / (1 + a / (pi AR)) and
    // CDi = CL^2 / (pi AR) for a section slope a. The simulation sets a
    // so that the lift slope is Helmbold's, 2 pi AR / (2 + sqrt(AR^2 + 4))
    // for a 2 pi section; if its lifting line were wrong, neither that
    // nor the induced drag would come out.
    let span = 10.0;
    let root = 1.5;
    let ac = wing(span, |eta| root * (1.0 - eta * eta).sqrt(), 24);
    let area: f64 = ac.strips.iter().map(|s| s.area).sum();
    let aspect = span * span / area;
    let alpha = 0.08f64;
    let (lift, drag) = polar(&ac, alpha, None);
    // The section's lift is a0 sin(alpha).
    let expected = std::f64::consts::TAU * aspect / (2.0 + (aspect * aspect + 4.0).sqrt()) * alpha.sin();
    assert!((lift / expected - 1.0).abs() < 0.02, "lift {lift} against {expected}");
    let induced = lift * lift / (std::f64::consts::PI * aspect);
    assert!((drag / induced - 1.0).abs() < 0.04, "induced drag {drag} against {induced}");
}

#[test]
fn a_rectangular_wing_matches_glauert() {
    // Glauert, "The Elements of Aerofoil and Airscrew Theory" (1926),
    // chapter 11: for a rectangular wing of aspect ratio 6 with a 2 pi
    // section the lift slope is that of an elliptical wing less a
    // factor (1 + tau), tau = 0.17, and the induced drag is more by
    // (1 + delta), delta = 0.05 (the values tabulated in Anderson,
    // "Fundamentals of Aerodynamics", section 5.3, for AR 6).
    let (span, chord) = (9.0, 1.5);
    let ac = wing(span, |_| chord, 24);
    let aspect = span / chord;
    let alpha = 0.08f64;
    let (lift, drag) = polar(&ac, alpha, None);
    // The section slope the simulation uses for this aspect ratio.
    let helmbold = std::f64::consts::TAU * aspect / (2.0 + (aspect * aspect + 4.0).sqrt());
    let section = helmbold / (1.0 - helmbold / (std::f64::consts::PI * aspect));
    let slope = section / (1.0 + section / (std::f64::consts::PI * aspect) * 1.17);
    assert!((lift / (slope * alpha.sin()) - 1.0).abs() < 0.03, "lift {lift} against {}", slope * alpha.sin());
    let induced = lift * lift / (std::f64::consts::PI * aspect) * 1.05;
    assert!((drag / induced - 1.0).abs() < 0.05, "induced drag {drag} against {induced}");
}

#[test]
fn near_the_ground_induced_drag_falls_as_wieselsberger_found() {
    // Wieselsberger, "Wing resistance near the ground", NACA TM 77
    // (1922): induced drag is multiplied by 1 - sigma, with
    // sigma = (1 - 1.32 h/b) / (1.05 + 7.4 h/b) for 1/15 < h/b < 1/2.
    let span = 10.0;
    let ac = wing(span, |eta| 1.5 * (1.0 - eta * eta).sqrt(), 24);
    let alpha = 0.08;
    let (free_lift, free_drag) = polar(&ac, alpha, None);
    let free = free_drag / (free_lift * free_lift);
    for ratio in [0.1, 0.2, 0.4] {
        let (lift, drag) = polar(&ac, alpha, Some(ratio * span));
        let sigma = (1.0 - 1.32 * ratio) / (1.05 + 7.4 * ratio);
        let factor = drag / (lift * lift) / free;
        eprintln!("h/b {ratio}: lift {lift} drag {drag} factor {factor} against {}", 1.0 - sigma);
        assert!((factor - (1.0 - sigma)).abs() < 0.06, "h/b {ratio}: factor {factor} against {}", 1.0 - sigma);
        assert!(lift > free_lift, "h/b {ratio}: lift {lift} against {free_lift} in free air");
    }
    // Two spans up there is no ground effect left.
    let (lift, drag) = polar(&ac, alpha, Some(2.5 * span));
    assert_eq!((lift, drag), (free_lift, free_drag));
}
