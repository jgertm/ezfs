//! Scripted flights through the SLAC tunnel (landmark/tunnel/README.md),
//! over the built terrain, with the tunnel's own collision volume.

use std::cell::RefCell;
use std::f64::consts::TAU;
use std::fs;

use flightlab::trim::{Problem, trim};
use flightlab::{Loop, Straight};
use glam::{DQuat, DVec2, DVec3};
use sim::geodesy::{from_ecef, ned_frame};
use sim::obstacle::Tube;
use sim::{Aircraft, Controls, DT, Earth, State, step, telemetry};
use terrain::{Geoid, Tiles};

const KT: f64 = 1852.0 / 3600.0;

struct World {
    geoid: Geoid,
    tiles: RefCell<Tiles>,
}

impl World {
    fn open() -> World {
        World {
            geoid: Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap(),
            tiles: RefCell::new(Tiles::new(built::index().clone())),
        }
    }

    fn ground(&self, lat: f64, lon: f64) -> f64 {
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        let mut tiles = self.tiles.borrow_mut();
        for id in tiles.chain(lat, lon) {
            if !tiles.is_loaded(id) {
                let path = tiles.index.locate(id).unwrap();
                tiles.insert(terrain::decode(&fs::read(&path).unwrap()).unwrap());
            }
        }
        tiles.height(lat, lon).unwrap()
    }

    fn with_earth<R>(&self, obstacles: &[Tube], f: impl FnOnce(&Earth) -> R) -> R {
        let ground = |lat: f64, lon: f64| self.ground(lat, lon);
        let sea_level = |lat: f64, lon: f64| self.geoid.height(lat.to_degrees(), lon.to_degrees());
        f(&Earth { ground: &ground, sea_level: &sea_level, weather: sim::atmosphere::Weather::STANDARD, obstacles })
    }
}

fn tunnel() -> Tube {
    serde_json::from_str(&fs::read_to_string("assets/landmarks/slac_tunnel.solid.json").unwrap()).unwrap()
}

/// The tunnel's straight axis and floor, in its plan.
struct Guide {
    tube: Tube,
    start: DVec2,
    axis: DVec2,
    length: f64,
    /// Distance along the axis and floor height at each piece's ends.
    floor: Vec<[f64; 2]>,
}

impl Guide {
    fn new(tube: &Tube) -> Guide {
        let first = DVec3::from_array(tube.pieces[0].from);
        let last = DVec3::from_array(tube.pieces.last().unwrap().to);
        let (start, end) = (first.truncate(), last.truncate());
        let axis = (end - start).normalize();
        let along = |p: [f64; 3]| [(DVec2::new(p[0], p[1]) - start).dot(axis), p[2]];
        let mut floor: Vec<[f64; 2]> = tube.pieces.iter().flat_map(|p| [along(p.from), along(p.to)]).collect();
        floor.sort_by(|a, b| a[0].total_cmp(&b[0]));
        Guide { tube: tube.clone(), start, axis, length: start.distance(end), floor }
    }

    fn floor_at(&self, s: f64) -> f64 {
        let i = self.floor.partition_point(|f| f[0] < s);
        if i == 0 {
            return self.floor[0][1];
        }
        if i == self.floor.len() {
            return self.floor[i - 1][1];
        }
        let ([s0, z0], [s1, z1]) = (self.floor[i - 1], self.floor[i]);
        if s1 - s0 < 1e-9 { z1 } else { z0 + (z1 - z0) * (s - s0) / (s1 - s0) }
    }

    /// A point `s` along the axis, `left` of it and `up` above the floor, ECEF.
    fn ecef(&self, s: f64, left: f64, up: f64) -> DVec3 {
        let p = self.start + self.axis * s + self.axis.perp() * left;
        let f = &self.tube.frame;
        let z = self.floor_at(s) + up;
        DVec3::from_array(f.origin) + DVec3::from_array(f.east) * p.x + DVec3::from_array(f.north) * p.y + DVec3::from_array(f.up) * z
    }

    /// Distance along, to the left of, and above the floor of an ECEF point.
    fn of(&self, p: DVec3) -> DVec3 {
        let q = self.tube.frame.of(p);
        let d = q.truncate() - self.start;
        let s = d.dot(self.axis);
        DVec3::new(s, self.axis.perp_dot(d), q.z - self.floor_at(s))
    }
}

/// A pass along the axis at a true airspeed, held `left` of the axis and
/// with the hull's middle `up` above the floor; from `FROM` metres short
/// of the west portal to 40 m past the east one.
#[derive(Clone, Copy)]
struct Pass {
    aircraft: &'static str,
    knots: f64,
    left: f64,
    up: f64,
}

/// Where the hull's middle is below the centre of gravity, m.
fn middle(ac: &Aircraft) -> f64 {
    let (low, high) = ac.hull.points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.z), h.max(p.z)));
    (low + high) / 2.0
}

/// The approach: the ground rises above the floor 400 m short of the
/// west portal.
const FROM: f64 = 300.0;
/// The lateral loop's natural frequency, rad/s, and damping ratio.
const LATERAL: (f64, f64) = (0.6, 0.8);

/// The final state, and the distance along the axis where the flight
/// ended or crashed.
fn fly(world: &World, guide: &Guide, obstacles: &[Tube], pass: &Pass) -> (State, f64, f64) {
    let ac = flightlab::load(&format!("assets/aircraft/{}/flight.json", pass.aircraft));
    let speed = pass.knots * KT;
    let height = pass.up + middle(&ac);
    let trimmed = trim(&ac, &Earth::SMOOTH, &Problem::level(80.0, speed));
    assert!(trimmed.converged, "no trim for {} at {} kt", pass.aircraft, pass.knots);
    world.with_earth(obstacles, |earth| {
        // The trimmed flight, moved from the test site to the approach.
        let at = guide.ecef(-FROM, pass.left, height);
        let g = from_ecef(at);
        let site = flightlab::site();
        let east = DVec3::from_array(guide.tube.frame.east);
        let north = DVec3::from_array(guide.tube.frame.north);
        let ned = ned_frame(g.lat, g.lon);
        let world_axis = east * guide.axis.x + north * guide.axis.y;
        let local = ned.conjugate() * world_axis;
        let bearing = local.y.atan2(local.x);
        let turn = ned * DQuat::from_rotation_z(bearing) * ned_frame(site.lat, site.lon).conjugate();
        let s0 = trimmed.state;
        let start = State { pos: at, vel: turn * s0.vel, att: turn * s0.att, ..s0 };
        let c0 = trimmed.controls;
        let mut straight = Straight::new(&c0, bearing);
        straight.roll.limit = (-1.0, 1.0);
        let mut pitch = Loop::new(5.0, 2.0, -1.5, (-1.0, 1.0));
        let up = DVec3::from_array(guide.tube.frame.up);
        let mut s = start;
        let end = guide.length + 40.0;
        let steps = ((FROM + end) / speed / DT * 1.2) as usize;
        let mut lowest = f64::INFINITY;
        let mut offset = 0.0;
        for _ in 0..steps {
            let q = guide.of(s.pos);
            if q.x > end || s.crashed {
                if s.crashed {
                    eprintln!("crashed: {} at {} kt at {:.1} along, {:.2} left, {:.2} up (held {:.2}), roll {:.1}°, pitch {:.1}°",
                        pass.aircraft, pass.knots, q.x, q.y, q.z, height, telemetry(&ac, earth, &s).roll.to_degrees(), telemetry(&ac, earth, &s).pitch.to_degrees());
                }
                break;
            }
            if (0.0..guide.length).contains(&q.x) {
                lowest = lowest.min(q.z - height);
            }
            let t = telemetry(&ac, earth, &s);
            // Steer to the line as a damped spring: the sideways
            // acceleration that bank gives, g·tan φ, set from the
            // distance to the line and the speed across it.
            let across = (guide.of(s.pos + s.vel) - q).y;
            // An integral term removes the steady offset that the
            // propeller's side loads leave.
            offset += (pass.left - q.y) * DT;
            let toward = LATERAL.0 * LATERAL.0 * (pass.left - q.y + 0.3 * offset) - 2.0 * LATERAL.1 * LATERAL.0 * across;
            // `Straight` banks 1 rad per rad of heading off, right wing down.
            let bank = (-toward / 9.81).atan().clamp(-0.4, 0.4);
            straight.heading = (t.heading + bank).rem_euclid(TAU);
            let (roll, yaw) = straight.fly(&s, &t);
            // Hold the height above the floor.
            // The floor's slope just ahead, and the error.
            let slope = (guide.floor_at(q.x + speed * 0.6) - guide.floor_at(q.x + speed * 0.1)) / (speed * 0.5);
            let climb = (slope * speed + (height - q.z) * 1.5).clamp(-6.0, 6.0);
            let gamma = (s.vel.dot(up) / s.vel.length()).asin();
            let want = trimmed.steady.alpha + climb / speed;
            let elevator = pitch.output(want - t.pitch + (climb / speed - gamma) * 2.0, s.omega.y);
            let throttle = (c0.throttle + 0.1 * (speed - t.tas)).clamp(0.0, 1.0);
            s = step(&ac, earth, &s, &Controls { pitch: elevator, roll, yaw, throttle, ..c0 }, DT);
        }
        let q = guide.of(s.pos);
        (s, q.x, lowest)
    })
}

fn centred(aircraft: &'static str, knots: f64) {
    let world = World::open();
    let tube = tunnel();
    let guide = Guide::new(&tube);
    let pass = Pass { aircraft, knots, left: 0.0, up: tube.clear[1] / 2.0 };
    let (end, at, lowest) = fly(&world, &guide, std::slice::from_ref(&tube), &pass);
    assert!(!end.crashed, "{aircraft} at {knots} kt crashed {at:.1} m along the tunnel");
    assert!(at > guide.length, "{aircraft} only got {at:.1} m along");
    eprintln!("{aircraft} at {knots} kt: through; lowest {lowest:.2} m from the held height");
}

#[test]
fn a_c172_flies_through_the_middle_at_120_kt() {
    centred("c172sp", 120.0);
}

#[test]
fn a_pc21_flies_through_the_middle_at_220_kt() {
    centred("pc21", 220.0);
}

#[test]
fn a_pass_held_into_the_wall_crashes_at_the_portal_and_misses_without_the_tunnel() {
    let world = World::open();
    let tube = tunnel();
    let guide = Guide::new(&tube);
    // The C172's wing tip 0.5 m into the north wall's face.
    let pass = Pass { aircraft: "c172sp", knots: 120.0, left: tube.clear[0] - 5.0, up: tube.clear[1] / 2.0 };
    let (end, at, _) = fly(&world, &guide, std::slice::from_ref(&tube), &pass);
    assert!(end.crashed, "flew {at:.1} m along with its wing in the wall");
    // The nose reaches the portal with the centre of gravity a few metres short of it.
    assert!((-6.0..2.0).contains(&at), "crashed {at:.1} m along, not at the portal");
    let (free, _, _) = fly(&world, &guide, &[], &pass);
    assert!(!free.crashed, "crashed without the tunnel: the ground, not the wall");
}

#[test]
fn a_pass_over_the_roof_is_the_same_as_without_the_tunnel() {
    let world = World::open();
    let tube = tunnel();
    let guide = Guide::new(&tube);
    let pass = Pass { aircraft: "c172sp", knots: 120.0, left: 0.0, up: tube.outer[1] + 6.0 };
    let (with, _, _) = fly(&world, &guide, std::slice::from_ref(&tube), &pass);
    let (without, _, _) = fly(&world, &guide, &[], &pass);
    assert!(!with.crashed);
    assert_eq!(with.pos, without.pos);
    assert_eq!(with.vel, without.vel);
}

