//! The jet bridges of the map (`aeroway=jet_bridge` ways): which airliner
//! each serves, where its cab goes, and its shape at each level of detail.
//!
//! The kind is the apron drive bridge: a walkway from the building, a
//! rotunda that it swings about, tunnels that telescope, a cab that turns
//! to the aircraft, and a column on wheels that drives it. The lengths, the
//! angles and the inside widths are the maker's: Oshkosh AeroTech, "Jetway
//! Corrugated Boarding Bridge Technical Specifications", sheet 2025.2.
//! <https://oshkoshaerotech.com/hubfs/images/Corrugated_Sell-Sheet_2025.2-1.pdf>
//! The sheet has no outside sizes. Those below are choices about the inside
//! ones, after its photograph.

use glam::{DVec2, DVec3, Vec3};
use landmark_format::mesh::{Model, material};
use landmark_records::{osm::Extract, plan::Plan, stands};

use crate::{
    kinds::Kind,
    shape::{self, LEVELS, TYRE},
    stands::{Parked, crosses, flat, inside, nearer},
};

/// From the rotunda's centre to the end of the cab, m: the least of the
/// maker's models when retracted (A2-41/56) and the most of any when
/// extended (SA2-121/155).
const RETRACTED: f64 = 12.46;
const EXTENDED: f64 = 47.21;
/// How far the rotunda swings from its middle and the cab turns from the
/// tunnel's line, degrees.
const SWING: f64 = 87.5;
const TURN: f64 = 92.5;
/// The steepest that a tunnel is: FAA AC 150/5220-21C, figure 6, a ramp
/// that is walked without help.
const SLOPE: f64 = 1.0 / 12.0;

/// The shortest piece of a mapped line that is a tunnel, m; a shorter one at
/// the end is the cab. A choice.
const TUNNEL: f64 = 8.0;
/// From the cab's own axis to its end, and the rotunda's radius, m: choices
/// about the maker's inside width of a cab, 3.10 m.
const CAB: f64 = 2.6;
const ROTUNDA: f64 = 1.6;
/// Half the width of the widest tunnel with its drive column, m.
const HALF: f64 = 1.9;
/// How far from the mapped end of a bridge the door that it serves may be,
/// m: a choice.
const SERVED: f64 = 24.0;
/// The least room between a bridge and what it does not serve, m: a choice.
const ROOM: f64 = 0.5;
/// The floor of a gate above the apron, m: the ramp's storey as the
/// airports' buildings have it (`RAMP_STOREY`, landmark/src/aerodrome.rs).
const GATE: f64 = 4.5;
/// The floor of a cab that serves no aircraft: at the door of a 737.
const WAITING: f64 = 2.7;

/// A jet bridge, in the plan's coordinates.
#[derive(Clone, Debug)]
pub struct Bridge {
    /// The mapped line's way.
    pub way: i64,
    /// From the building to the rotunda's centre.
    pub walk: Vec<DVec2>,
    /// The cab's axis, and where the cab faces.
    pub cab: DVec2,
    pub face: DVec2,
    /// The lead-in line of the airliner that it serves, and the door.
    pub serves: Option<(i64, usize)>,
    /// The floor at the rotunda and at the cab, above the ellipsoid, m.
    pub floors: [f64; 2],
}

impl Bridge {
    pub fn rotunda(&self) -> DVec2 {
        self.walk[self.walk.len() - 1]
    }

    /// From the rotunda's centre to the cab's end, as the maker measures it.
    pub fn length(&self) -> f64 {
        self.rotunda().distance(self.cab) + CAB
    }

    /// The end of the cab.
    pub fn end(&self) -> DVec2 {
        self.cab + self.face * CAB
    }

    /// The tunnels and the cab on the ground, as convex outlines.
    pub fn outline(&self) -> [Vec<DVec2>; 2] {
        let strip = |a: DVec2, b: DVec2, half: f64| {
            let left = (b - a).normalize().perp() * half;
            vec![a - left, b - left, b + left, a + left]
        };
        [strip(self.rotunda(), self.cab, HALF), strip(self.cab - self.face * ROTUNDA, self.end(), HALF)]
    }
}

/// A door of an airliner in the plan: its place on the fuselage's side, the
/// way out of it, and its sill.
fn door(parked: &Parked, n: usize) -> (DVec2, DVec2, f64) {
    let kind: &Kind = parked.kind();
    let [back, sill] = kind.doors[n];
    (parked.at(back, kind.width / 2.0), parked.ahead.perp(), f64::from(sill))
}

/// The floors for a tunnel from a gate to a sill: the gate's own height, or
/// as near it as the steepest tunnel comes.
fn floors(gate: f64, sill: f64, length: f64) -> [f64; 2] {
    let rise = (length - CAB) * SLOPE;
    [gate.clamp(sill - rise, sill + rise), sill]
}

/// The height of the ground above the ellipsoid at a place of the plan, m.
pub type Ground<'a> = &'a dyn Fn(DVec2) -> f64;

/// A mapped bridge before its cab has a place.
struct Fixed {
    way: i64,
    walk: Vec<DVec2>,
    end: DVec2,
}

impl Fixed {
    /// From the map's line, turned to leave the building. None for one with
    /// no tunnel, or whose tunnel is inside the building.
    fn of(way: i64, mut line: Vec<DVec2>, around: &stands::Around) -> Option<Fixed> {
        if around.wall(line[0]) > around.wall(line[line.len() - 1]) {
            line.reverse();
        }
        let end = line[line.len() - 1];
        let tunnel = line.windows(2).rposition(|s| s[0].distance(s[1]) >= TUNNEL)?;
        let (from, to) = (line[tunnel], line[tunnel + 1]);
        let mut walk = line[..=tunnel].to_vec();
        // The rotunda stands clear of the wall.
        let short = ROTUNDA + 1.0 - around.wall(from);
        if short > 0.0 {
            walk.push(from + (to - from).normalize() * short);
        }
        walk.dedup_by(|a, b| a.distance(*b) < 0.1);
        let middle = (walk[walk.len() - 1] + end) / 2.0;
        (!around.buildings.iter().any(|b| inside(middle, b) || inside(end, b))).then_some(Fixed { way, walk, end })
    }

    fn rotunda(&self) -> DVec2 {
        self.walk[self.walk.len() - 1]
    }

    /// The bridge with its cab at a place and its floor there at a height, if
    /// the maker's machine reaches it.
    fn reach(&self, cab: DVec2, face: DVec2, gate: f64, sill: f64, serves: Option<(i64, usize)>) -> Option<Bridge> {
        let mapped = self.end - self.rotunda();
        let tunnel = cab - self.rotunda();
        let length = tunnel.length() + CAB;
        let within = |a: DVec2, b: DVec2, degrees: f64| a.angle_to(b).abs().to_degrees() <= degrees;
        ((RETRACTED..=EXTENDED).contains(&length) && within(mapped, tunnel, SWING) && within(tunnel, face, TURN))
            .then(|| Bridge { way: self.way, walk: self.walk.clone(), cab, face, serves, floors: floors(gate, sill, length) })
    }
}

/// Whether a bridge is clear of the buildings, the airliners and the other
/// bridges. The one that it serves may be as near as the cab's end.
fn clear(bridge: &Bridge, around: &stands::Around, parked: &[Parked], others: &[Bridge]) -> bool {
    let [tunnel, cab] = bridge.outline();
    let [a, b] = [bridge.rotunda(), bridge.cab];
    let out = a + (b - a).normalize() * (ROTUNDA + 1.0);
    let apart = |one: &[DVec2], other: &[DVec2], gap: f64| !nearer(one, other, gap, [true, true]);
    let walls = |ring: &Vec<DVec2>| (0..ring.len()).all(|n| !crosses(out, bridge.end(), ring[n], ring[(n + 1) % ring.len()])) && apart(&cab, ring, ROOM);
    around.buildings.iter().all(walls)
        && parked.iter().all(|p| {
            let serves = bridge.serves.is_some_and(|(way, _)| way == p.way);
            let gap = if serves { ROOM } else { p.kind().clearance() };
            p.outline().iter().all(|part| apart(&tunnel, part, gap) && (serves || apart(&cab, part, gap)))
        })
        && others.iter().all(|other| other.outline().iter().all(|part| apart(&tunnel, part, ROOM) && apart(&cab, part, ROOM)))
}

/// The bridges of a map about its parked airliners. A bridge goes to the
/// free door nearest to its mapped end. One that reaches none waits on its
/// mapped line, drawn in and swung away as far as an airliner needs.
pub fn choose(map: &Extract, plan: &Plan, parked: &[Parked], ground: Ground) -> Vec<Bridge> {
    let around = stands::Around::of(map, &|lat, lon| flat(plan, lat, lon));
    let fixed: Vec<Fixed> = around.bridges.iter().filter_map(|(way, line)| Fixed::of(*way, line.clone(), &around)).collect();
    let mut pairs = Vec::new();
    for (n, f) in fixed.iter().enumerate() {
        for p in parked {
            for d in 0..p.kind().doors.len() {
                let far = door(p, d).0.distance(f.end);
                if far < SERVED {
                    pairs.push((far, n, p, d));
                }
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bridges: Vec<Bridge> = Vec::new();
    for (_, n, p, d) in pairs {
        let serves = Some((p.way, d));
        if bridges.iter().any(|b| b.way == fixed[n].way || b.serves == serves) {
            continue;
        }
        let (at, out, sill) = door(p, d);
        let gate = ground(fixed[n].rotunda()) + GATE;
        // It is the ground under the airliner that the sill is above.
        let sill = ground(at - out * f64::from(p.kind().width) / 2.0) + sill;
        bridges.extend(fixed[n].reach(at + out * CAB, -out, gate, sill, serves).filter(|b| clear(b, &around, parked, &bridges)));
    }
    for f in &fixed {
        if bridges.iter().any(|b| b.way == f.way) {
            continue;
        }
        let mapped = f.end - f.rotunda();
        let longest = (mapped.length() - CAB).clamp(RETRACTED - CAB, EXTENDED - CAB);
        let steps = ((longest - (RETRACTED - CAB)) / 2.0).ceil() as usize;
        let swings = (0..=17).flat_map(|n| [f64::from(n) * 5.0, f64::from(n) * -5.0]);
        let waiting = swings
            .flat_map(|swing| (0..=steps).map(move |n| (swing, n)))
            .filter_map(|(swing, n)| {
                let face = DVec2::from_angle(swing.to_radians()).rotate(mapped.normalize());
                let cab = f.rotunda() + face * (longest - 2.0 * n as f64).max(RETRACTED - CAB);
                f.reach(cab, face, ground(f.rotunda()) + GATE, ground(cab) + WAITING, None)
            })
            .find(|b| clear(b, &around, parked, &bridges));
        bridges.extend(waiting);
    }
    bridges.sort_by_key(|b| b.way);
    bridges
}

const PAINT: u8 = material::PAINTED_METAL;
const STEEL: u8 = material::GALVANIZED_STEEL;

/// A bridge's parts, about an origin.
struct Build<'a> {
    model: Model,
    plan: &'a Plan,
    ground: Ground<'a>,
    up: Vec3,
    space: &'a dyn Fn(DVec2) -> Vec3,
}

impl Build<'_> {
    /// A point of the plan so far above the ellipsoid.
    fn place(&self, xy: DVec2, height: f64) -> Vec3 {
        (self.plan.on_ellipsoid(xy, height) - self.model.origin).as_vec3()
    }

    /// A box from one place to another: its half width, and how far its
    /// bottom and its top are above them.
    fn block(&mut self, [a, b]: [Vec3; 2], left: DVec2, half: f64, [bottom, top]: [f64; 2], finish: u8) {
        let left = (self.space)(left);
        let rise = self.up * ((bottom + top) / 2.0) as f32;
        let size = [half as f32, ((top - bottom) / 2.0) as f32];
        shape::block(&mut self.model, [a + rise, b + rise], left, self.up, size, finish);
    }

    /// An upright drum from one height to another.
    fn drum(&mut self, xy: DVec2, [bottom, top]: [f64; 2], radius: f64, sides: usize, finish: u8) {
        let places = [self.place(xy, bottom), self.place(xy, top)];
        shape::drum(&mut self.model, places, (self.space)(DVec2::X), (self.space)(DVec2::Y), radius as f32, sides, finish);
    }

    fn bridge(&mut self, bridge: &Bridge, level: usize) {
        let [gate, sill] = bridge.floors;
        let (rotunda, cab, face) = (bridge.rotunda(), bridge.cab, bridge.face);
        let along = (cab - rotunda).normalize();
        let left = along.perp();
        let length = rotunda.distance(cab);
        let floor = |s: f64| gate + (sill - gate) * s / length;
        for pair in bridge.walk.windows(2) {
            let walk = [self.place(pair[0], gate), self.place(pair[1], gate)];
            self.block(walk, (pair[1] - pair[0]).normalize().perp(), 1.2, [-0.3, 2.6], PAINT);
        }
        // The rotunda on its column.
        let sides = [10, 6, 4, 4][level];
        if level < 3 {
            self.drum(rotunda, [gate - 0.4, gate + 2.8], ROTUNDA, sides, PAINT);
            self.drum(rotunda, [(self.ground)(rotunda) - 0.3, gate - 0.4], 0.45, sides.min(6), STEEL);
        }
        // The tunnels: the narrow one goes into the wide one.
        let join = 0.45 * length;
        let place = |build: &Self, s: f64| build.place(rotunda + along * s, floor(s));
        if level < 2 {
            let (narrow, wide) = ([place(self, 0.0), place(self, join + 1.0)], [place(self, join), place(self, length)]);
            self.block(narrow, left, 0.95, [-0.25, 2.45], PAINT);
            self.block(wide, left, 1.15, [-0.35, 2.65], PAINT);
        } else {
            self.block([place(self, 0.0), place(self, length)], left, 1.05, [-0.3, 2.55], PAINT);
        }
        // The cab, and the bellows that meet the aircraft.
        let front = |build: &Self, s: f64| build.place(cab + face * s, sill);
        let back = if level < 2 { 0.0 } else { -ROTUNDA };
        if level < 2 {
            self.drum(cab, [sill - 0.4, sill + 2.75], ROTUNDA + 0.1, sides, PAINT);
        }
        let shell = [front(self, back), front(self, if level < 3 { CAB - 0.7 } else { CAB })];
        self.block(shell, face.perp(), 1.7, [-0.4, 2.7], PAINT);
        if level < 3 {
            self.block([front(self, CAB - 0.7), front(self, CAB)], face.perp(), 1.6, [-0.15, 2.6], TYRE);
        }
        // The drive column: two legs beside the tunnel on a bogie.
        let drive = length - 3.2;
        let foot = rotunda + along * drive;
        let apron = (self.ground)(foot);
        if level < 2 {
            for side in [1.0, -1.0] {
                self.drum(foot + left * side * 1.4, [apron + 0.8, floor(drive) + 2.0], 0.16, 4, STEEL);
            }
            let across = [self.place(foot - left * 1.55, apron + 0.8), self.place(foot + left * 1.55, apron + 0.8)];
            self.block(across, -along, 0.2, [-0.2, 0.2], STEEL);
        }
        match level {
            0 => {
                for side in [1.0, -1.0] {
                    let hub = |s: f64| foot + left * (side * 0.55 + s);
                    let places = [self.place(hub(0.17), apron + 0.5), self.place(hub(-0.17), apron + 0.5)];
                    shape::drum(&mut self.model, places, (self.space)(along), self.up, 0.5, 10, TYRE);
                }
                // The stairs to the apron, on the right of the cab.
                let run = 1.2 * (sill - apron);
                let from = cab - left * 2.35;
                self.block([self.place(from - along * run, apron), self.place(from, sill)], left, 0.45, [-0.3, 0.0], STEEL);
                self.block([self.place(from, sill), self.place(from + along * 0.9, sill)], left, 0.7, [-0.15, 0.0], STEEL);
            }
            1 => {
                let across = [self.place(foot - left * 0.72, apron), self.place(foot + left * 0.72, apron)];
                self.block(across, -along, 0.45, [0.0, 0.9], TYRE);
            }
            2 => {
                let across = [self.place(foot, apron), self.place(foot, floor(drive) - 0.3)];
                shape::drum(&mut self.model, across, (self.space)(DVec2::X), (self.space)(DVec2::Y), 0.6, 4, STEEL);
            }
            _ => {}
        }
    }
}

/// Some bridges as one shape at each level, their axes the earth's.
pub fn models(bridges: &[&Bridge], plan: &Plan, ground: Ground) -> Vec<Model> {
    let origin = bridges.iter().map(|b| plan.on_ellipsoid(b.cab, b.floors[1])).sum::<DVec3>() / bridges.len() as f64;
    let space = |v: DVec2| (plan.east() * v.x + plan.north() * v.y).as_vec3();
    (0..LEVELS.len())
        .map(|level| {
            let model = Model { origin, tolerance: LEVELS[level] as f32, lines: vec![], templates: vec![], sweeps: vec![] };
            let mut build = Build { model, plan, ground, up: plan.up().as_vec3(), space: &space };
            for bridge in bridges {
                build.bridge(bridge, level);
            }
            shape::outward(&build.model);
            build.model
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunnel_is_no_steeper_than_a_ramp() {
        for (sill, length) in [(2.6, 14.0), (2.7, 40.0), (5.0, 13.0)] {
            let [gate, cab] = floors(GATE, sill, length);
            assert_eq!(cab, sill);
            assert!((gate - cab).abs() / (length - CAB) <= SLOPE + 1e-9 && (gate - cab).abs() <= (GATE - cab).abs());
        }
    }

    #[test]
    fn a_bridge_turns_no_farther_than_the_makers() {
        let fixed = Fixed { way: 1, walk: vec![DVec2::ZERO], end: DVec2::new(25.0, 0.0) };
        let reach = |degrees: f64, length: f64| fixed.reach(DVec2::from_angle(degrees.to_radians()) * (length - CAB), DVec2::from_angle(degrees.to_radians()), GATE, 2.7, None).is_some();
        assert!(reach(80.0, 30.0) && !reach(90.0, 30.0) && !reach(0.0, 12.0) && !reach(0.0, 48.0));
    }
}
