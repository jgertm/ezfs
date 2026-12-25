//! Scripted flights through the SLAC tunnel (landmark/tunnel/README.md),
//! over the built terrain, against the tunnel's drawn mesh.

use std::cell::RefCell;
use std::collections::HashSet;
use std::f64::consts::TAU;
use std::fs;
use std::sync::Arc;

use flightlab::trim::{Problem, trim};
use flightlab::{Loop, Straight};
use glam::{DQuat, DVec2, DVec3};
use sim::geodesy::{from_ecef, ned_frame};
use sim::solid::Solid;
use sim::{Aircraft, Controls, DT, Earth, Part, State, step, telemetry};
use terrain::{Geoid, TileId, Tiles};
use tunnel::Course;

const KT: f64 = 1852.0 / 3600.0;

struct World {
    geoid: Geoid,
    tiles: RefCell<Tiles>,
    /// The finest cells of the index whose tiles are all loaded: the
    /// index is asked for a point's tiles once for each.
    whole: RefCell<HashSet<TileId>>,
}

impl World {
    fn open() -> World {
        World {
            geoid: Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap(),
            tiles: RefCell::new(Tiles::new(built::index().clone())),
            whole: RefCell::default(),
        }
    }

    fn ground(&self, lat: f64, lon: f64) -> f64 {
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        let mut tiles = self.tiles.borrow_mut();
        if self.whole.borrow_mut().insert(TileId::containing(tiles.index.deepest(), lat, lon)) {
            for id in tiles.chain(lat, lon) {
                if !tiles.is_loaded(id) {
                    let path = tiles.index.locate(id).unwrap();
                    tiles.insert(terrain::decode(&fs::read(&path).unwrap()).unwrap());
                }
            }
        }
        tiles.height(lat, lon).unwrap()
    }

    fn with_earth<R>(&self, solids: &[Arc<Solid>], f: impl FnOnce(&Earth) -> R) -> R {
        let ground = |lat: f64, lon: f64| self.ground(lat, lon);
        let sea_level = |lat: f64, lon: f64| self.geoid.height(lat.to_degrees(), lon.to_degrees());
        f(&Earth { ground: &ground, sea_level: &sea_level, solids, ..Earth::SMOOTH })
    }
}

fn course() -> Course {
    serde_json::from_str(&fs::read_to_string("assets/landmarks/slac_tunnel.course.json").unwrap()).unwrap()
}

/// What is drawn of the tunnel close by.
fn drawn() -> Vec<Arc<Solid>> {
    solids::landmark(&fs::read("assets/landmarks/slac_tunnel.0.lmk").unwrap()).unwrap()
}

/// The tunnel's straight axis and floor, in its plan.
struct Guide {
    course: Course,
    start: DVec2,
    axis: DVec2,
    length: f64,
    /// Distance along the axis and floor height at each piece's ends.
    floor: Vec<[f64; 2]>,
}

impl Guide {
    fn new(course: &Course) -> Guide {
        let first = DVec3::from_array(course.pieces[0][0]);
        let last = DVec3::from_array(course.pieces.last().unwrap()[1]);
        let (start, end) = (first.truncate(), last.truncate());
        let axis = (end - start).normalize();
        let along = |p: [f64; 3]| [(DVec2::new(p[0], p[1]) - start).dot(axis), p[2]];
        let mut floor: Vec<[f64; 2]> = course.pieces.iter().flat_map(|p| p.map(along)).collect();
        floor.sort_by(|a, b| a[0].total_cmp(&b[0]));
        Guide { course: course.clone(), start, axis, length: start.distance(end), floor }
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
        self.course.plan.position(p.extend(self.floor_at(s) + up))
    }

    /// Distance along, to the left of, and above the floor of an ECEF point.
    fn of(&self, p: DVec3) -> DVec3 {
        let q = self.course.plan.of(p);
        let d = q.truncate() - self.start;
        let s = d.dot(self.axis);
        DVec3::new(s, self.axis.perp_dot(d), q.z - self.floor_at(s))
    }
}

/// A pass along the axis at a true airspeed, held `left` of the axis and
/// with the hull's middle `up` above the floor; from `from` metres short
/// of the west portal to 40 m past the east one. It starts `above` the
/// floor and comes down to `up` in a straight line by `LEVEL` short of
/// the portal.
#[derive(Clone, Copy)]
struct Pass {
    aircraft: &'static str,
    knots: f64,
    left: f64,
    up: f64,
    from: f64,
    above: f64,
}

impl Pass {
    fn level(aircraft: &'static str, knots: f64, left: f64, up: f64) -> Pass {
        Pass { aircraft, knots, left, up, from: FROM, above: up }
    }

    /// The hull's middle above the floor that the pilot holds at `s`.
    fn held(&self, s: f64) -> f64 {
        let share = ((-LEVEL - s) / (self.from - LEVEL)).clamp(0.0, 1.0);
        self.up + (self.above - self.up) * share
    }
}

/// Where the hull's middle is below the centre of gravity, m.
fn middle(ac: &Aircraft) -> f64 {
    let (low, high) = ac.hull.points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.z), h.max(p.z)));
    (low + high) / 2.0
}

/// The approach: the ground rises above the floor 400 m short of the
/// west portal.
const FROM: f64 = 300.0;
/// Where a descending approach levels off, m short of the west portal.
const LEVEL: f64 = 150.0;
/// The lateral loop's natural frequency, rad/s, and damping ratio.
const LATERAL: (f64, f64) = (0.6, 0.8);

/// The final state, and the distance along the axis where the flight
/// ended or crashed.
fn fly(world: &World, guide: &Guide, solids: &[Arc<Solid>], pass: &Pass) -> (State, f64, f64) {
    let ac = flightlab::load(&format!("assets/aircraft/{}/flight.json", pass.aircraft));
    let speed = pass.knots * KT;
    let middle = middle(&ac);
    let height = pass.up + middle;
    let trimmed = trim(&ac, &Earth::SMOOTH, &Problem::level(80.0, speed));
    assert!(trimmed.converged, "no trim for {} at {} kt", pass.aircraft, pass.knots);
    world.with_earth(solids, |earth| {
        // The trimmed flight, moved from the test site to the approach.
        let at = guide.ecef(-pass.from, pass.left, pass.above + middle);
        let g = from_ecef(at);
        let site = flightlab::site();
        let east = DVec3::from_array(guide.course.plan.east);
        let north = DVec3::from_array(guide.course.plan.north);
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
        let up = DVec3::from_array(guide.course.plan.up);
        let mut s = start;
        let end = guide.length + 40.0;
        let steps = ((pass.from + end) / speed / DT * 1.2) as usize;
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
            // Hold the height above the floor: the path's slope just
            // ahead, and the error.
            let path = |s: f64| guide.floor_at(s) + pass.held(s);
            let slope = (path(q.x + speed * 0.6) - path(q.x + speed * 0.1)) / (speed * 0.5);
            let climb = (slope * speed + (pass.held(q.x) + middle - q.z) * 1.5).clamp(-6.0, 6.0);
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
    let course = course();
    let guide = Guide::new(&course);
    let pass = Pass::level(aircraft, knots, 0.0, course.clear[1] / 2.0);
    let (end, at, lowest) = fly(&world, &guide, &drawn(), &pass);
    assert!(!end.crashed && end.damage.is_whole(), "{aircraft} at {knots} kt crashed {at:.1} m along the tunnel");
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
fn a_pass_held_into_the_wall_loses_the_wing_tip_at_the_portal_and_misses_without_the_tunnel() {
    let world = World::open();
    let course = course();
    let guide = Guide::new(&course);
    // The C172's wing tip 0.5 m into the north wall's face.
    let pass = Pass::level("c172sp", 120.0, course.clear[0] - 5.0, course.clear[1] / 2.0);
    let (end, at, _) = fly(&world, &guide, &drawn(), &pass);
    assert!(end.damage.gone(Part::LeftTip), "flew {at:.1} m along with its wing in the wall");
    assert!(end.crashed && (0.0..300.0).contains(&at), "flew {at:.1} m along without its wing tip");
    let (free, _, _) = fly(&world, &guide, &[], &pass);
    assert!(!free.crashed && free.damage.is_whole(), "crashed without the tunnel: the ground, not the wall");
}

#[test]
fn a_pass_over_the_roof_is_the_same_as_without_the_tunnel() {
    let world = World::open();
    let course = course();
    let guide = Guide::new(&course);
    let pass = Pass::level("c172sp", 120.0, 0.0, course.top + 6.0);
    let (with, _, _) = fly(&world, &guide, &drawn(), &pass);
    let (without, _, _) = fly(&world, &guide, &[], &pass);
    assert!(!with.crashed && with.damage.is_whole());
    assert_eq!(with.pos, without.pos);
    assert_eq!(with.vel, without.vel);
}

/// The start on final for the tunnel (landmark/tunnel/README.md): 1 km
/// short of the west portal on its axis, 25 m above the ground over the
/// hill there. A C172 at 120 kt comes down to the axis and flies
/// through. Prints the start's address.
#[test]
fn the_start_on_final_leads_through_the_tunnel() {
    let world = World::open();
    let course = course();
    let guide = Guide::new(&course);
    let ac = flightlab::load("assets/aircraft/c172sp/flight.json");
    let floor = guide.ecef(-START, 0.0, 0.0);
    let g = from_ecef(floor);
    let ground = world.ground(g.lat, g.lon);
    let above = ground + START_AGL - g.height - middle(&ac);
    let pass = Pass { from: START, above, ..Pass::level("c172sp", 120.0, 0.0, course.clear[1] / 2.0) };
    let (end, at, _) = fly(&world, &guide, &drawn(), &pass);
    assert!(!end.crashed && at > guide.length, "crashed {at:.1} m along");
    let axis = DVec3::from_array(course.plan.east) * guide.axis.x + DVec3::from_array(course.plan.north) * guide.axis.y;
    let local = ned_frame(g.lat, g.lon).conjugate() * axis;
    eprintln!(
        "start: lat={:.6}&lon={:.6}&agl={START_AGL}&heading={:.1}&speed={:.1}",
        g.lat.to_degrees(),
        g.lon.to_degrees(),
        local.y.atan2(local.x).to_degrees().rem_euclid(360.0),
        120.0 * KT
    );
}

/// The start on final: how far short of the west portal, and how high
/// above the ground, m.
const START: f64 = 1000.0;
const START_AGL: f64 = 25.0;
