//! The strip model against lifting-line theory: plain wings, alone in
//! the air, compared with the classical results.

use std::collections::BTreeMap;

use glam::DVec3;
use sim::aero::{GroundPlane, air_data, evaluate};
use sim::controls::{Channel, ControlSystem, Controller, Drive, Hinge};
use sim::aircraft::{Aero, Body, Description, FreeSlats, Hull, Inertia, Input, StripControl, StripDescription};
use sim::dynamics::relaxed;
use sim::section::{Flap, Planform, Section, Subsonic, Transonic};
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
/// position y / (b/2), and nothing else that matters.
fn wing(span: f64, chord: impl Fn(f64) -> f64, n: usize) -> Aircraft {
    wing_of(section(std::f64::consts::TAU), span, chord, n)
}

fn wing_of(section: Section, span: f64, chord: impl Fn(f64) -> f64, n: usize) -> Aircraft {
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
    let plain = Flap { effectiveness: 1.0, saturation: 1.0, stall_shift: 0.0, drag: 0.0, stall_delay: 0.0, area: None, reversal: None };
    Aircraft::new(Description {
        name: "wing".into(),
        helicopter: None,
        mass: 1.0,
        inertia: Inertia { xx: 1.0, yy: 1.0, zz: 1.0, ..Inertia::default() },
        wing_area: 1.0,
        wing_span: span,
        chord: 1.0,
        datum: DVec3::ZERO,
        sections: BTreeMap::from([("wing".to_string(), section)]),
        flaps: BTreeMap::from([(Input::Elevator, plain)]),
        strips,
        bodies: Vec::<Body>::new(),
        aero: Aero { circulation_lag: 3.0, parasite_scale: 1.0, profile_scale: 1.0, sidewash: None },
        propeller: None,
        engine: None,
        jets: Vec::new(),
        controls: {
            let channel = |controller| Channel {
                controller,
                travel: [0.1, 0.1],
                hinge: Hinge { alpha: 0.0, delta: -1.0, tab: 0.0 },
                drive: Drive::Manual,
                strength: None,
                gear_up_stop: None,
                trim_slows_above: None,
                one_gearing: false,
            };
            ControlSystem {
                pitch: channel(Controller::Stick),
                roll: channel(Controller::Stick),
                yaw: channel(Controller::Pedals),
            }
        },
        lateral_trim: Default::default(),
        takeoff_trim: sim::aircraft::TakeoffTrim { flaps: "0%".into(), pitch: 0.0, roll: None, yaw: None },
        structure: None,
        pilot: Default::default(),
        flap_time: 1.0,
        gear_time: None,
        airbrake_time: None,
        airbrake_flight: 1.0,
        slats: vec![],
        free_slats: None,
        aileron_droop: [0.0; 2],
        flap_positions: vec![],
        autobrake: vec![],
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
    polar_at(ac, 50.0, alpha, height)
}

fn polar_at(ac: &Aircraft, v: f64, alpha: f64, height: Option<f64>) -> (f64, f64) {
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
    let alpha = 0.08f64;
    let errors = [12, 24].map(|n| {
        let ac = wing(span, |eta| root * (1.0 - eta * eta).sqrt(), n);
        let area: f64 = ac.strips.iter().map(|s| s.area).sum();
        let aspect = span * span / area;
        let (lift, drag) = polar(&ac, alpha, None);
        // The section's lift is a0 sin(alpha).
        let expected = std::f64::consts::TAU * aspect / (2.0 + (aspect * aspect + 4.0).sqrt()) * alpha.sin();
        assert!((lift / expected - 1.0).abs() < 0.48 / n as f64, "lift {lift} against {expected}");
        drag / (lift * lift / (std::f64::consts::PI * aspect)) - 1.0
    });
    // Flat strips lose some of the drag, in proportion to their width: it
    // goes to the textbook's as they narrow.
    assert!(errors[1].abs() < 0.055, "induced drag off by {errors:?}");
    assert!((2.0 * errors[1] - errors[0]).abs() < 0.01, "induced drag off by {errors:?}");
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

/// The same wing through the speed of sound: at each Mach number the
/// circulations settle, and lift and drag are those of the theory for the
/// whole wing.
#[test]
fn a_transonic_wing_has_the_theorys_lift_and_drag_at_each_mach_number() {
    let Section::Subsonic(low_speed) = section(std::f64::consts::TAU) else { unreachable!() };
    let transonic = Section::Transonic(Transonic {
        low_speed: Subsonic { critical_mach: 0.8, ..low_speed },
        stall_mach: [[0.0, 1.0], [1.0, 1.0], [2.0, 1.0], [3.0, 1.0]],
        planform: Planform::default(),
    });
    let (span, chord, alpha) = (8.0, 2.0, 0.04f64);
    let ac = wing_of(transonic, span, |_| chord, 16);
    let sound = sim::atmosphere::air(1000.0, 0.0).speed_of_sound;
    let aspect = span / chord;
    // DATCOM below Mach 1; linear theory with the tips' loss above.
    let below = |m: f64| std::f64::consts::TAU * aspect / (2.0 + (aspect * aspect * (1.0 - m * m) + 4.0).sqrt());
    let above = |m: f64| {
        let beta = (m * m - 1.0).sqrt();
        4.0 / beta * (1.0 - 1.0 / (2.0 * aspect * beta))
    };
    for (mach, slope) in [(0.3, below(0.3)), (0.7, below(0.7)), (0.95, below(0.95)), (1.4, above(1.4)), (1.8, above(1.8))] {
        let (lift, drag) = polar_at(&ac, mach * sound, alpha, None);
        assert!((lift / (slope * alpha) - 1.0).abs() < 0.05, "Mach {mach}: lift slope {} against {slope}", lift / alpha);
        if mach > 1.0 {
            // No suction: the force is square to the chord.
            assert!((drag / (lift * alpha) - 1.0).abs() < 0.05, "Mach {mach}: drag {drag} against {}", lift * alpha);
        }
    }
}

/// A short swept surface has the lift of the theory, whatever the number of
/// its strips.
#[test]
fn a_few_strips_lift_as_much_as_many() {
    let Section::Subsonic(low_speed) = section(std::f64::consts::TAU) else { unreachable!() };
    let transonic = Section::Transonic(Transonic {
        low_speed: Subsonic { critical_mach: 0.8, ..low_speed },
        stall_mach: [[0.0, 1.0], [1.0, 1.0], [2.0, 1.0], [3.0, 1.0]],
        planform: Planform::default(),
    });
    let (half_span, root, tip, sweep) = (2.0, 2.4, 0.8, 0.6f64);
    let alpha = 0.04f64;
    for n in [2, 4, 12] {
        let mut d = wing_of(transonic, 2.0 * half_span, |eta| root + (tip - root) * eta.abs(), n).description;
        for s in &mut d.strips {
            s.a.x = -s.a.y.abs() * sweep.tan();
            s.b.x = -s.b.y.abs() * sweep.tan();
        }
        let ac = Aircraft::new(d).unwrap();
        let (lift, _) = polar(&ac, alpha, None);
        // DATCOM, section 4.1.3.2, at low speed.
        let aspect = 2.0 * half_span / (0.5 * (root + tip));
        let middle = (sweep.tan() - 0.25 * (root - tip) / half_span).powi(2);
        let mach2 = (50.0 / sim::atmosphere::air(1000.0, 0.0).speed_of_sound).powi(2);
        let slope = std::f64::consts::TAU * aspect / (2.0 + (aspect * aspect * (1.0 - mach2 + middle) + 4.0).sqrt());
        assert!((lift / (slope * alpha) - 1.0).abs() < 0.04, "{n} strips: lift slope {} against {slope}", lift / alpha);
    }
}

/// The calibrated airspeeds and Mach numbers of the T-38A's climb, T.O.
/// 1T-38A-1 (1967), figure A3-2, and one above Mach 1 at sea level, where
/// the airspeed is the true one. The chart reads
/// to 0.01 of Mach number, 1 % of the speed.
#[test]
fn the_airspeed_indicator_reads_calibrated_airspeed() {
    for (feet, mach, knots) in [(0.0, 0.90, 596.0), (10_000.0, 0.91, 511.0), (30_000.0, 0.93, 357.0), (50_000.0, 0.93, 228.0), (0.0, 1.2, 1.2 * 661.47)] {
        let air = sim::atmosphere::air(feet * 0.3048, 0.0);
        let s = State::at(Geodetic::from_degrees(0.0, 0.0, 0.0), 0.0, mach * air.speed_of_sound);
        let cas = sim::aero::calibrated_airspeed(&air_data(&s, air, DVec3::ZERO)) / 0.514444;
        assert!((cas / knots - 1.0).abs() < 0.01, "Mach {mach} at {feet} ft: {cas} kt against {knots}");
    }
}

/// Slats on the outer half of each wing, that the air moves.
fn slatted() -> Aircraft {
    let description = wing_of(stalling(), 10.0, |_| 1.6, 16).description;
    let slat = StripControl { input: Input::Slat, sense: 1.0, sign: 1.0, min: 0.0, max: 1.0, chord_fraction: 0.12, span_fraction: 1.0 };
    let strips = description
        .strips
        .iter()
        .map(|s| {
            let outside = 0.5 * (s.a.y + s.b.y).abs() > 2.5;
            StripDescription { controls: s.controls.iter().copied().chain(outside.then_some(slat)).collect(), ..s.clone() }
        })
        .collect();
    let out = Flap { effectiveness: 0.0, saturation: 1.0, stall_shift: 0.0, drag: 0.0, stall_delay: 0.15, area: None, reversal: None };
    let flaps = description.flaps.iter().map(|(k, v)| (*k, *v)).chain([(Input::Slat, out)]).collect();
    let free_slats = Some(FreeSlats { leaves: 0.13, out: 0.17, time: 0.2, least_pressure: 100.0 });
    Aircraft::new(Description { strips, flaps, free_slats, ..description }).unwrap()
}

fn stalling() -> Section {
    let Section::Subsonic(plain) = section(std::f64::consts::TAU) else { unreachable!() };
    Section::Subsonic(Subsonic { stall_alpha: 0.25, ..plain })
}

/// The state of a wing after `seconds` in a flow at `alpha`, with a rate of
/// roll, and its lift coefficient.
fn settled(ac: &Aircraft, start: Option<State>, v: f64, alpha: f64, roll: f64, seconds: f64) -> (State, f64) {
    let level = State::at(Geodetic::from_degrees(0.0, 0.0, 1000.0), 0.0, 0.0);
    let s = State {
        vel: level.att * DVec3::new(alpha.cos(), 0.0, alpha.sin()) * v,
        omega: DVec3::new(roll, 0.0, 0.0),
        engine_speed: 0.0,
        ..start.unwrap_or(level)
    };
    let air = air_data(&s, sim::atmosphere::air(1000.0, 0.0), glam::DVec3::ZERO);
    let c = Controls::default();
    let s = (0..(seconds / 0.004) as usize).fold(s, |s, _| relaxed(ac, &s, &evaluate(ac, &air, &s, &c, None), 0.004));
    let force = evaluate(ac, &air, &s, &c, None).loads.force;
    let lift = force.x * alpha.sin() - force.z * alpha.cos();
    (s, lift / (air.qbar * 16.0))
}

#[test]
fn the_air_opens_the_slats_and_shuts_them() {
    let ac = slatted();
    let at = |start, degrees: f64| settled(&ac, start, 50.0, degrees.to_radians(), 0.0, 4.0);
    let (slow, _) = at(None, 4.0);
    assert_eq!(slow.slats, [0.0; 2]);
    let (high, _) = at(None, 17.0);
    assert_eq!(high.slats, [1.0; 2]);
    let (back, _) = at(Some(high), 4.0);
    assert_eq!(back.slats, [0.0; 2]);
    // Part of the way out, they rest where the air holds them.
    let ways: Vec<f64> = (4..=15).map(|d| at(None, f64::from(d)).0.slats[1]).collect();
    println!("the slats at 4 to 15 degrees: {ways:.2?}");
    assert!(ways.windows(2).all(|w| w[1] >= w[0]));
    // With no wind they stay as they are.
    let (still, _) = settled(&ac, Some(high), 5.0, 0.0, 0.0, 4.0);
    assert_eq!(still.slats, [1.0; 2]);
}

#[test]
fn slats_hold_the_lift_past_the_plain_wings_stall() {
    let slats = slatted();
    let most = |ac: &Aircraft| (4..=30).map(|d| settled(ac, None, 50.0, f64::from(d).to_radians(), 0.0, 4.0).1).max_by(f64::total_cmp).unwrap();
    let shut = Aircraft::new(Description { free_slats: None, ..slats.description.clone() }).unwrap();
    let (with, without) = (most(&slats), most(&shut));
    println!("most lift {with:.2} with slats, {without:.2} with them shut");
    assert!(with > without + 0.08);
}

#[test]
fn the_wing_that_goes_down_opens_its_slat_first() {
    // A roll to the right, the right wing going down, near the slats' angle.
    let (s, _) = settled(&slatted(), None, 50.0, 11.5f64.to_radians(), 0.6, 4.0);
    println!("left {:.2}, right {:.2}", s.slats[0], s.slats[1]);
    assert!(s.slats[1] > 0.5 && s.slats[0] < 0.1);
}
