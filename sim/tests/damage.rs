//! Scripted flights of broken aircraft, every aircraft of the fleet: what
//! each loss does, and that the rest flies on by the same physics.

use flightlab::trim::{Problem, trim};
use glam::DVec3;
use sim::damage::PARTS;
use sim::{Aircraft, Controls, DT, Damage, Earth, Part, State, rates, step, telemetry};

const EARTH: Earth = Earth::SMOOTH;
const FLEET: [(&str, f64); 9] = [("b738", 120.0), ("crj7", 120.0), ("c172sp", 55.0), ("pa28", 57.0), ("sr22", 80.0), ("pc21", 110.0), ("f4u", 110.0), ("bf109", 100.0), ("t38a", 200.0)];

fn aircraft(id: &str) -> Aircraft {
    flightlab::load(&format!("assets/aircraft/{id}/flight.json"))
}

/// In steady flight at 1500 m, and the controls that keep it there: level,
/// or in a dive at full power if that is not enough.
fn cruise(ac: &Aircraft, speed: f64) -> (State, Controls) {
    let level = trim(ac, &EARTH, &Problem::level(1500.0, speed));
    let t = if level.converged { level } else { trim(ac, &EARTH, &Problem::at_throttle(1500.0, speed, 1.0)) };
    assert!(t.converged);
    (t.state, t.controls)
}

fn flown(ac: &Aircraft, start: State, c: &Controls, seconds: f64) -> State {
    (0..(seconds / DT) as usize).fold(start, |s, _| step(ac, &EARTH, &s, c, DT))
}

fn broken(ac: &Aircraft, s: State, parts: &[Part]) -> State {
    State { damage: parts.iter().fold(s.damage, |d, &p| d.struck(ac, p, 1.0)), ..s }
}

#[test]
fn an_aircraft_that_lost_any_part_flies_on_to_the_ground() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        std::thread::scope(|scope| {
            for part in Part::ALL {
                let (ac, c) = (&ac, &c);
                scope.spawn(move || {
                    let mut s = broken(ac, start, &[part]);
                    for _ in 0..(60.0 / DT) as usize {
                        s = step(ac, &EARTH, &s, c, DT);
                        assert!(s.pos.is_finite() && s.vel.is_finite() && s.omega.is_finite(), "{id} {part:?}: {s:?}");
                        assert!(s.vel.length() < 700.0 && s.omega.length() < 40.0, "{id} {part:?}: {} {}", s.vel.length(), s.omega);
                    }
                    if matches!(part, Part::LeftWing | Part::RightWing) {
                        assert!(s.crashed, "{id} stays up without {part:?}");
                    }
                });
            }
        });
    }
}

#[test]
fn a_lost_wing_rolls_to_its_side_and_a_lost_elevator_does_not_pitch() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        for (part, side) in [(Part::LeftWing, -1.0), (Part::RightWing, 1.0), (Part::LeftTip, -1.0), (Part::RightTip, 1.0)] {
            let s = flown(&ac, broken(&ac, start, &[part]), &c, 0.3);
            // A long wing is slow to roll.
            assert!(s.omega.x * side > 0.2_f64.min(3.0 / ac.wing_span), "{id} without {part:?} rolls at {}", s.omega.x);
        }
        let pulled = Controls { pitch: 0.5, ..c };
        let pitch = |s: State| (flown(&ac, s, &pulled, 0.5).omega - flown(&ac, s, &c, 0.5).omega).y;
        let (whole, lost) = (pitch(start), pitch(broken(&ac, start, &[Part::Elevator])));
        assert!(whole > 0.05 && lost.abs() < 0.05 * whole, "{id}: {whole} and {lost}");
    }
}

/// The tailplane that turns for trim does so without its elevator.
#[test]
fn a_tailplane_trims_without_its_elevator() {
    for id in ["bf109", "b738", "crj7"] {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, FLEET.iter().find(|(name, _)| *name == id).expect(id).1);
        let trimmed = Controls { trim: c.trim + 0.2, ..c };
        let pitch = |s: State| (rates(&ac, &EARTH, &s, &trimmed).angular_acceleration - rates(&ac, &EARTH, &s, &c).angular_acceleration).y;
        let (whole, lost) = (pitch(start), pitch(broken(&ac, start, &[Part::Elevator])));
        assert!(whole > 0.0 && lost > 0.5 * whole, "{id}: {whole} and {lost}");
    }
}

#[test]
fn a_stopped_engine_holds_its_propeller_and_a_jet_yaws() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        let s = flown(&ac, broken(&ac, start, &[Part::Engine1]), &c, 6.0);
        if ac.engine.is_some() {
            assert!(s.engine_speed < 0.1, "{id}: {}", s.engine_speed);
            // The air's torque on the held blades reaches the airframe,
            // and the shaft takes none of it.
            assert!(rates(&ac, &EARTH, &s, &c).shaft_acceleration.abs() < 0.1);
        } else {
            let full = Controls { throttle: 1.0, ..c };
            let r = rates(&ac, &EARTH, &broken(&ac, flown(&ac, start, &full, 8.0), &[Part::Engine1]), &full);
            assert!(r.angular_acceleration.z < 0.0, "{id}: the left jet stopped yaws left");
        }
        // Before the nose, which falls without the thrust, brings the speed back.
        let speed = |s: State| telemetry(&ac, &EARTH, &flown(&ac, s, &c, 5.0)).tas;
        assert!(speed(broken(&ac, start, &[Part::Engine1])) < speed(start));
    }
}

/// Without a wing the centre of gravity moves off `State::pos`. What the
/// forces do there must be what they do to a rigid body built around the
/// new centre of gravity.
#[test]
fn a_lost_part_leaves_a_rigid_body() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        let s = State { omega: DVec3::new(0.7, -0.3, 0.2), ..broken(&ac, start, &[Part::RightWing]) };
        let body = sim::mass::properties(&ac, &s);
        assert!(body.mass < ac.mass && body.mass > 0.6 * ac.mass, "{id}: {}", body.mass);
        assert!(body.centre.y < -0.01, "{id}: {}", body.centre);
        assert!((body.inertia * body.inertia_inverse - glam::DMat3::IDENTITY).to_cols_array().iter().all(|x| x.abs() < 1e-9));
        let r = rates(&ac, &EARTH, &s, &c);
        // Forces: the acceleration of the centre of gravity.
        let force = r.evaluation.loads.force;
        let at_centre = r.specific_force + r.angular_acceleration.cross(body.centre) + s.omega.cross(s.omega.cross(body.centre));
        assert!((at_centre - force / body.mass).length() < 1e-9 * force.length(), "{id}");
    }
}

#[test]
fn a_fire_takes_its_part_unless_the_fuel_is_cut() {
    let ac = aircraft("c172sp");
    let (start, c) = cruise(&ac, 55.0);
    let lit = |part| State { damage: Damage::default().lit(part, 1.0), ..start };
    let burnt = |s: State, c: &Controls, seconds: f64| (0..(seconds / DT) as usize).fold(s.damage, |d, _| d.after(&ac, c, DT));
    let engine = burnt(lit(Part::Engine1), &c, 60.0);
    assert!(engine.gone(Part::Engine1) && engine.worn(Part::Fuselage) > 0.5 && engine.fire(Part::Engine1) == 1.0);
    let cut = burnt(lit(Part::Engine1), &Controls { cutoff: true, ..c }, 60.0);
    assert!(!cut.gone(Part::Engine1) && cut.fire == [0.0; PARTS], "{cut:?}");
    // The left tank is in the left wing, which goes with all it carries.
    let wing = burnt(lit(Part::Tank1), &c, 90.0);
    for part in [Part::LeftWing, Part::LeftTip, Part::LeftAileron, Part::LeftFlap, Part::Tank1] {
        assert!(wing.gone(part), "{part:?}");
    }
    assert!(!wing.gone(Part::RightWing) && !wing.gone(Part::LeftGear), "a high wing carries no gear");
}

#[test]
fn a_flight_saved_before_there_was_damage_opens_whole() {
    let ac = aircraft("c172sp");
    let (start, _) = cruise(&ac, 55.0);
    let text = serde_json::to_string(&start).unwrap();
    assert!(!text.contains("damage"), "a whole aircraft writes nothing");
    assert_eq!(serde_json::from_str::<State>(&text).unwrap(), start);
    let hit = State { damage: start.damage.struck(&ac, Part::Rudder, 0.25).lit(Part::Tank2, 0.5), ..start };
    let text = serde_json::to_string(&hit).unwrap();
    assert!(text.contains(r#""damage":{"rudder":[0.25,0.0],"tank2":[0.0,0.5]}"#), "{text}");
    assert_eq!(serde_json::from_str::<State>(&text).unwrap(), hit);
}

#[test]
fn a_line_through_the_airframe_meets_the_part_that_is_there() {
    for (id, _) in FLEET {
        let ac = aircraft(id);
        let main = || ac.strips.iter().filter(|s| s.main);
        let tip = main().min_by(|a, b| a.at.y.total_cmp(&b.at.y)).unwrap();
        // Down through the wing tip, ahead of any control.
        let through = |at: DVec3| ac.met(at - DVec3::Z * 3.0, at + DVec3::Z * 3.0);
        let (share, part) = through(tip.at).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(part, Part::LeftTip, "{id}");
        assert!((share - 0.5).abs() < 0.05, "{id}: {share}");
        assert_eq!(ac.part_at(tip.at), Part::LeftTip, "{id}");
        // Beyond the tip, and past the nose: nothing.
        assert_eq!(through(tip.at - DVec3::Y * 2.0), None, "{id}");
        // From ahead along the shaft: the propeller, or the fuselage.
        let body = ac.bodies.iter().find(|b| b.profile.len() > 1).unwrap();
        let [x, y, z, _] = body.profile[0];
        let nose = ac.met(DVec3::new(x + 5.0, y, z), DVec3::new(x - 3.0, y, z)).unwrap_or_else(|| panic!("{id}")).1;
        assert!(nose == if ac.rotor.present() { Part::Propeller } else { Part::Fuselage }, "{id}: {nose:?}");
        // The fin from the left, at the highest strip that is not almost all rudder.
        let fixed = |s: &&sim::aircraft::Strip| s.part == Part::Fin && s.controls.iter().flatten().all(|c| c.chord_fraction < 0.7);
        let fin = ac.strips.iter().filter(fixed).min_by(|a, b| a.at.z.total_cmp(&b.at.z)).unwrap();
        assert_eq!(ac.met(fin.at - DVec3::Y * 4.0, fin.at + DVec3::Y * 4.0).unwrap().1, Part::Fin, "{id}");
        println!("{id}: hull {:?}\n tanks {:?}\n legs {:?}\n masses {:?}", ac.hull_parts, ac.tanks, ac.body_legs,
            Part::ALL.map(|p| (p, ac.part_masses[p as usize].mass.round())).iter().filter(|m| m.1 > 0.0).collect::<Vec<_>>());
    }
}

/// A wire 2 cm thick across the way of each aircraft, at each place along a
/// step of the flight, and of one at Mach 1.5: what it goes over is not struck, and what it
/// goes through always is.
#[test]
fn a_hit_beside_a_tank_finds_that_tank() {
    for (id, _) in FLEET {
        let ac = aircraft(id);
        for (i, at) in ac.tanks.iter().map(|t| t.at).enumerate() {
            assert_eq!(ac.tank_near(at + DVec3::X * 0.1, 0.5), Some(Part::tank(i)), "{id}");
        }
        assert_eq!(ac.tank_near(DVec3::X * 50.0, 0.5), None);
    }
}

#[test]
fn a_wire_is_struck_at_any_speed_and_missed_by_a_hand() {
    let up = |s: &State| sim::geodesy::local(s.pos).frame * DVec3::NEG_Z;
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        let (start, c) = cruise(&ac, speed);
        let fin = ac.strips.iter().filter(|s| s.part == Part::Fin).flat_map(|s| [s.horseshoe.a, s.horseshoe.b]).fold(0.0, |top: f64, p| top.min(p.z));
        for speed in if id == "t38a" { vec![speed, 510.0] } else { vec![speed] } {
            let start = State { vel: start.vel.normalize() * speed, ..start };
            for phase in 0..20 {
                let ahead = 30.0 + speed * DT * phase as f64 / 20.0;
                let wire = |above: f64| {
                    let along = start.att * DVec3::Y;
                    let middle = start.pos + start.vel.normalize() * ahead + up(&start) * above;
                    let corner = |a: f64, h: f64| (along * a + up(&start) * h).as_vec3();
                    let corners = vec![corner(-50.0, -0.01), corner(50.0, -0.01), corner(50.0, 0.01), corner(-50.0, 0.01)];
                    std::sync::Arc::new(sim::solid::Solid::new(middle, sim::solid::Shape::new(corners, &[0, 1, 2, 0, 2, 3]), Vec::new(), sim::solid::HARD).unwrap())
                };
                let pass = |solids: &[std::sync::Arc<sim::solid::Solid>]| {
                    let earth = Earth { solids, ..EARTH };
                    (0..(45.0 / speed / DT) as usize).fold(start, |s, _| step(&ac, &earth, &s, &c, DT))
                };
                let hit = pass(&[wire(0.0)]);
                assert!(!hit.damage.is_whole(), "{id} at {speed} m/s went through a wire {ahead} m ahead");
                let over = pass(&[wire(0.4 - fin)]);
                assert!(over.damage.is_whole() && !over.crashed, "{id} at {speed} m/s struck a wire over its fin: {:?}", over.damage);
            }
        }
    }
}

fn limits(ac: &Aircraft) -> &sim::structure::Structure {
    ac.structure.as_ref().unwrap()
}

const BREAKS: Earth = Earth { loads_break: true, ..EARTH };

/// The stick back or forward to `g`, reached over two seconds or more and
/// held; the most g on the way; and whether the stick came to its stop.
fn pulled(ac: &Aircraft, start: State, c: &Controls, g: f64, seconds: f64) -> (State, f64, bool) {
    let (mut most, mut held, mut stopped): (f64, f64, bool) = (0.0, 0.0, false);
    // A large aircraft follows the stick later.
    let reach = ac.chord.max(2.0);
    let end = (0..((seconds + reach) / DT) as usize).fold(start, |s, n| {
        let wanted = 1.0 + (g - 1.0) * (n as f64 * DT / reach).min(1.0);
        let off = (wanted - s.load_factor) / g.abs();
        held += 1.5 * DT * off;
        let pitch = c.pitch + held + 0.3 * off - 0.4 * s.omega.y;
        stopped |= pitch.abs() > 1.0;
        let next = step(ac, &BREAKS, &s, &Controls { pitch: pitch.clamp(-1.0, 1.0), ..*c }, DT);
        most = if g > 0.0 { most.max(next.load_factor) } else { most.min(next.load_factor) };
        next
    });
    (end, most, stopped)
}

/// The stick and the trim all the way back at once, at a share of the speed
/// never to be exceeded (of 300 m/s for the T-38A, that has 365): after 3 s.
fn snatched(ac: &Aircraft, share: f64, trim: bool) -> State {
    let never = limits(ac).never_exceed.min(300.0);
    let (start, c) = cruise(ac, 0.6 * never.min(250.0));
    let start = State { vel: start.vel.normalize() * share * never, ..start };
    let c = Controls { pitch: 1.0, trim: if trim { 1.0 } else { c.trim }, ..c };
    (0..750).fold(start, |s, _| step(ac, &BREAKS, &s, &c, DT))
}

#[test]
fn hard_flying_within_the_limits_breaks_nothing_and_past_them_a_wing_goes() {
    std::thread::scope(|scope| {
        for (id, _) in FLEET {
            scope.spawn(move || {
                let ac = aircraft(id);
                let (start, c) = cruise(&ac, 0.9 * limits(&ac).never_exceed.min(230.0));
                let heavy = (ac.mass / limits(&ac).mass).max(1.0);
                let [up, down] = limits(&ac).load_factor.map(|g| g / heavy);
                for g in [0.93 * up, 0.87 * down] {
                    let (end, most, stopped) = pulled(&ac, start, &c, g, 2.0);
                    // The PA-28's stabilator goes 2 degrees down, too little for its negative limit.
                    // All of a pilot's strength does not get the Bf 109 there (assets/aircraft/bf109/controls_test.rs).
                    assert!(most / g > 0.8 || (stopped && (id == "bf109" || (id == "pa28" && g < 0.0))), "{id}: {most} g, not {g}");
                    assert!(end.damage.is_whole() && !end.crashed, "{id} at {most} g: {:?}", end.damage);
                }
                // All of the stick bends the wings of a fast aircraft; it
                // takes the trim too, or too much speed, to break one.
                let gone = |s: State| [Part::LeftWing, Part::RightWing].map(|p| s.damage.gone(p));
                assert_eq!(gone(snatched(&ac, 0.8, false)), [false; 2], "{id}");
                // The PA-28's stabilator gives it less, so the wing bends at
                // that speed and goes at one beyond it.
                let share = if id == "pa28" { 1.2 } else { 1.0 };
                assert!(gone(snatched(&ac, share, true)).contains(&true), "{id}");
                // With the loads off nothing breaks at any.
                assert!(flown(&ac, start, &Controls { pitch: 1.0, trim: 1.0, ..c }, 2.0).damage.is_whole(), "{id}");
            });
        }
    });
}

#[test]
fn flaps_gear_and_tail_go_past_their_speeds_and_not_at_them() {
    for (id, _) in FLEET {
        let ac = aircraft(id);
        let l = limits(&ac);
        // Held at a speed, by a flight that starts at it each half second.
        let at = |speed: f64, c: Controls, gear: f64, seconds: f64| {
            let (start, trimmed) = cruise(&ac, speed.max(0.55 * l.never_exceed).min(0.9 * l.never_exceed.min(230.0)));
            let c = Controls { flaps: c.flaps, gear, ..trimmed };
            let equivalent = (sim::atmosphere::SEA_LEVEL_DENSITY / sim::atmosphere::air(1500.0, 0.0).density).sqrt();
            let vel = start.vel.normalize() * speed * equivalent;
            (0..(seconds / 0.1) as usize).fold(State { vel, flap: c.flaps, gear, ..start }, |s, _| {
                let end = (0..25).fold(State { pos: start.pos, vel, att: start.att, omega: start.omega, ..s }, |s, _| step(&ac, &BREAKS, &s, &c, DT));
                State { circulation: start.circulation, ..end }
            }).damage
        };
        let clean = if ac.gear_time.is_some() { 1.0 } else { 0.0 };
        for &[flap, speed] in &l.flaps {
            let c = Controls { flaps: flap, ..Controls::default() };
            assert!(!at(0.98 * speed, c, clean, 1.0).gone(Part::LeftFlap), "{id} {flap}");
            assert!(at(1.27 * speed, c, clean, 1.0).gone(Part::LeftFlap), "{id} {flap}");
        }
        if let Some(speed) = l.gear {
            assert!(!at(0.98 * speed, Controls::default(), 0.0, 1.0).gone(Part::LeftGear), "{id}");
            assert!(at(1.27 * speed, Controls::default(), 0.0, 1.0).gone(Part::LeftGear), "{id}");
            assert!(!at(1.27 * speed, Controls::default(), 1.0, 1.0).gone(Part::LeftGear), "{id}");
        }
        if id != "t38a" {
            let flutters = at(1.2 * l.never_exceed, Controls::default(), clean, 10.0);
            assert!(flutters.gone(Part::LeftAileron), "{id}: {flutters:?}");
        }
        assert!(!at(0.98 * l.never_exceed.min(300.0), Controls::default(), clean, 5.0).gone(Part::LeftAileron), "{id}");
    }
}

/// Let go over the ground from `height` m, sinking at `sink` m/s and going
/// at `speed`, banked and nosed down, rad, for `seconds`.
fn dropped(ac: &Aircraft, earth: &Earth, height: f64, sink: f64, speed: f64, bank: f64, nose_down: f64, seconds: f64) -> Vec<State> {
    let g = flightlab::site();
    let start = State::at(sim::Geodetic { height, ..g }, 0.0, speed);
    let down = sim::geodesy::ned_frame(g.lat, g.lon) * DVec3::Z;
    let att = start.att * glam::DQuat::from_rotation_y(-nose_down) * glam::DQuat::from_rotation_x(bank);
    let start = State { att, vel: start.vel + down * sink, engine_speed: 0.0, ..start };
    let c = Controls { cutoff: true, ..Controls::default() };
    std::iter::successors(Some(start), |s| Some(step(ac, earth, s, &c, DT))).take((seconds / DT) as usize).collect()
}

/// A crash anywhere, at any attitude: the wreck slides and comes to rest on
/// the ground, in one piece of finite numbers.
#[test]
fn a_wreck_slides_on_and_comes_to_rest() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        for (sink, bank, nose_down) in [(12.0, 0.0, 0.0), (20.0, 0.6, 0.2), (15.0, 3.0, 0.0), (0.5 * speed, -0.3, 1.2), (3.0, 1.5, -0.3)] {
            let path = dropped(&ac, &BREAKS, 6.0, sink, speed, bank, nose_down, f64::max(40.0, 2.0 * ac.wing_span));
            let crash = path.iter().position(|s| s.crashed).unwrap_or_else(|| panic!("{id}: no crash"));
            let end = path.last().unwrap();
            let slid = path[crash].pos.distance(end.pos);
            let height = |s: &State| sim::geodesy::from_ecef(s.pos).height;
            let (low, high) = path[crash..].iter().map(height).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
            let still = path.iter().position(|s| s.crashed && s.vel == DVec3::ZERO);
            println!("{id} {sink} {bank} {nose_down}: at {:.1} s slid {slid:.0} m, from {low:.1} to {high:.1} m high, still at {:?} s, lost {:?}", crash as f64 * DT, still.map(|n| n as f64 * DT), Part::ALL.into_iter().filter(|&p| end.damage.gone(p)).collect::<Vec<_>>());
            assert!(end.pos.is_finite() && low > -1.0 && high < 25.0);
            assert!(still.is_some(), "{id}: still moves at {} m/s, {} rad/s", end.vel.length(), end.omega.length());
        }
    }
}

#[test]
fn a_hard_landing_breaks_the_gear_and_a_firm_one_does_not() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        // The wheels just over the ground, and the nose wheel, if the aircraft
        // has one, 0.05 rad higher than on the ground: the mains take it first.
        let fore = |a: &&sim::aircraft::Contact, b: &&sim::aircraft::Contact| a.pos.x.total_cmp(&b.pos.x);
        let (front, rear) = (ac.contacts.iter().max_by(fore).unwrap().pos, ac.contacts.iter().min_by(fore).unwrap().pos);
        let stands = if rear.x < 0.0 && front.y == 0.0 { ((rear.z - front.z) / (front.x - rear.x)).max(0.0) } else { 0.0 };
        let low = ac.contacts.iter().map(|k| k.pos.z).fold(0.0, f64::max);
        let lost = |sink: f64| {
            let end = *dropped(&ac, &BREAKS, low + 0.05, sink, 0.6 * speed, 0.0, stands - 0.05, 2.0).last().unwrap();
            (Part::ALL.into_iter().filter(|&p| end.damage.gone(p)).collect::<Vec<_>>(), end.crashed)
        };
        let breaks = (10..80).map(|n| 0.1 * n as f64).find(|&sink| !lost(sink).0.is_empty());
        println!("{id}: bears {:?} N, breaks at {breaks:?} m/s: {:?}", ac.bears, breaks.map(lost));
        assert!(breaks.is_some_and(|sink| (3.0..6.0).contains(&sink)), "{id}: {breaks:?}");
    }
}

/// Along a shore, with the water under its right half: the ground under the
/// other half holds it.
#[test]
fn a_wreck_across_a_shore_comes_to_rest() {
    let shore = flightlab::site().lon;
    for (id, _) in FLEET {
        let ac = aircraft(id);
        let earth = Earth { water: &move |_, lon| lon > shore, ..BREAKS };
        for (sink, bank) in [(12.0, 0.0), (12.0, -0.3), (15.0, 3.0)] {
            let path = dropped(&ac, &earth, 6.0, sink, 5.0, bank, 0.0, f64::max(60.0, 3.0 * ac.wing_span));
            let still = path.iter().position(|s| s.crashed && s.vel == DVec3::ZERO);
            let end = path.last().unwrap();
            let place = sim::geodesy::from_ecef(end.pos);
            println!("{id} {sink} {bank}: still at {:?} s, {:.1} m high, {:.1} m from the shore", still.map(|n| n as f64 * DT), place.height, (place.lon - shore) * 6.378e6 * place.lat.cos());
            assert!(still.is_some(), "{id}: still moves at {} m/s, {} rad/s", end.vel.length(), end.omega.length());
        }
    }
}

/// Into deep water, at any attitude: the wreck stops at the surface, slows
/// down on it, sinks out of sight and stays there, its fire out. An aircraft
/// whole and on its wheels goes the same way.
#[test]
fn a_wreck_in_water_sinks() {
    for (id, speed) in FLEET {
        let ac = aircraft(id);
        for breaks in [true, false] {
            let earth = Earth { water: &|_, _| true, loads_break: breaks, ..EARTH };
            for (sink, bank, nose_down) in [(1.0, 0.0, -0.05), (12.0, 0.0, 0.0), (15.0, 3.0, 0.0), (0.5 * speed, -0.3, 1.2)] {
                let path = dropped(&ac, &earth, 6.0, sink, speed, bank, nose_down, f64::max(60.0, 3.0 * ac.wing_span));
                let height = |s: &State| sim::geodesy::from_ecef(s.pos).height;
                let crash = path.iter().position(|s| s.crashed).unwrap_or_else(|| panic!("{id}: no crash"));
                let under = path.iter().position(|s| height(s) < -1.0).unwrap_or_else(|| panic!("{id}: it floats at {} m, {} m/s", height(path.last().unwrap()), path.last().unwrap().vel));
                let end = path.last().unwrap();
                let still = path.iter().position(|s| s.crashed && s.vel == DVec3::ZERO);
                println!("{id} {breaks} {sink}: crash at {:.1} s, {:.0} m/s when 1 m under at {:.1} s, still at {:?} s, {:.1} m deep", crash as f64 * DT, path[under].vel.length(), under as f64 * DT, still.map(|n| n as f64 * DT), -height(end));
                assert!(path[under].vel.length() < 12.0, "{id}: it dives");
                assert!(still.is_some() && end.pos.is_finite(), "{id}: still moves at {} m/s", end.vel.length());
                assert!(end.damage.fire == [0.0; sim::damage::PARTS], "{id}: it burns under water");
                assert!((-height(end) - ac.skeleton.reach - 1.0).abs() < 0.1);
                assert!(path[crash..].windows(2).all(|w| height(&w[1]) < 25.0));
            }
        }
    }
}
