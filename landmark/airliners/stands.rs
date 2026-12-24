//! Which stands hold an airliner, and which type: from the lead-in lines
//! of the map (`aeroway=parking_position` ways), what stands about them
//! and the makers' sizes. The map gives no type and no stopping mark, so
//! the rules here choose them; a choice is by the noise of the stand's
//! place (`chance`).

use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark_records::{
    osm::{Extract, Kind as Part, Way},
    plan::Plan,
};

use crate::kinds::{B737, B777, B787, E175, KINDS, Kind};

/// The share of the stands where an airliner fits that are left empty: the
/// gates are nearly full. A choice.
const EMPTY: f64 = 0.06;

/// The share of the narrow stands that hold the regional jet: a choice.
const REGIONAL: f64 = 0.2;

/// How far back of the lead-in line's end the nose wheel may stop, for the
/// nose to be clear of the building in front, m: a choice.
const BACK: f64 = 12.0;

/// How far a lead-in line's end is from a building or a jet bridge where
/// the airliner faces it, m: a choice. Farther off, the line's direction
/// in the map says which end is the nose's.
const FACING: f64 = 80.0;

/// From an aircraft stand taxilane's centre line to an object, code
/// letter C: ICAO Annex 14, volume I, table 3-1, column 13.
const TAXILANE: f64 = 22.5;

/// How far the outer end of a jet bridge is from the airliner's nose
/// section that it serves, m, and how many bridges a widebody's gate has:
/// choices.
const SERVED: f64 = 24.0;
const WIDE_BRIDGES: usize = 2;

/// A value from 0 to 1 for a stand: the world's `PARKED_AIRCRAFT` stream
/// at the metre cell of the ellipsoid under it, and what it is for.
pub fn chance(foot: DVec3, purpose: u32) -> f64 {
    let [x, y, z] = noise::surface(foot, 1.0).map(|c| c.floor() as i64 as u32);
    f64::from(noise::xxh32(noise::PARKED_AIRCRAFT.key().0, &[x, y, z, purpose])) / 4_294_967_296.0
}

/// An airliner on a stand, in the plan's coordinates.
#[derive(Clone, Debug)]
pub struct Parked {
    /// The lead-in line's way.
    pub way: i64,
    pub kind: usize,
    /// Where its nose wheel stands, and where its nose points.
    pub wheel: DVec2,
    pub ahead: DVec2,
}

impl Parked {
    pub fn kind(&self) -> &'static Kind {
        &KINDS[self.kind]
    }

    /// A place `back` from the nose and `left` of the middle.
    pub fn at(&self, back: f32, left: f32) -> DVec2 {
        self.wheel + self.ahead * f64::from(self.kind().nose_gear - back) + self.ahead.perp() * f64::from(left)
    }

    /// What it covers of the ground, as convex outlines: the fuselage, the
    /// wings and the stabilizer.
    pub fn outline(&self) -> Vec<Vec<DVec2>> {
        let kind = self.kind();
        let half = kind.width / 2.0;
        let mut out = vec![vec![self.at(0.0, 0.0), self.at(1.2 * kind.width, half), self.at(kind.cabin[1], half), self.at(kind.length, 0.0), self.at(kind.cabin[1], -half), self.at(1.2 * kind.width, -half)]];
        for side in [1.0, -1.0] {
            for sections in [&kind.wing[..], &kind.stabilizer[..]] {
                for pair in sections.windows(2) {
                    let [a, b] = [pair[0], pair[1]];
                    out.push(vec![self.at(a.lead, side * a.out), self.at(a.trail, side * a.out), self.at(b.trail, side * b.out), self.at(b.lead, side * b.out)]);
                }
            }
        }
        out
    }
}

/// What an airport has about its stands, in the plan's coordinates.
struct Around {
    buildings: Vec<Vec<DVec2>>,
    taxiways: Vec<Vec<DVec2>>,
    /// The two ends of each jet bridge.
    bridges: Vec<[DVec2; 2]>,
}

fn segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

fn crosses(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

fn inside(p: DVec2, ring: &[DVec2]) -> bool {
    let mut inside = false;
    for (n, a) in ring.iter().enumerate() {
        let b = ring[(n + 1) % ring.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// Whether two lines, each closed or open, are nearer than `gap`.
fn nearer(a: &[DVec2], b: &[DVec2], gap: f64, closed: [bool; 2]) -> bool {
    let bounds = |line: &[DVec2]| line.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), &p| (low.min(p), high.max(p)));
    let ((al, ah), (bl, bh)) = (bounds(a), bounds(b));
    if (al - gap).cmpgt(bh).any() || (bl - gap).cmpgt(ah).any() {
        return false;
    }
    if (closed[1] && inside(a[0], b)) || (closed[0] && inside(b[0], a)) {
        return true;
    }
    let sides = |line: &[DVec2], closed: bool| (0..line.len() - usize::from(!closed)).map(|n| (line[n], line[(n + 1) % line.len()])).collect::<Vec<_>>();
    let far = sides(b, closed[1]);
    sides(a, closed[0]).iter().any(|&(p, q)| far.iter().any(|&(r, s)| crosses(p, q, r, s) || segment(p, r, s).min(segment(q, r, s)).min(segment(r, p, q)).min(segment(s, p, q)) < gap))
}

impl Around {
    fn of(map: &Extract, plan: &Plan) -> Around {
        let line = |way: &Way| -> Option<Vec<DVec2>> { Some(map.line(way)?.into_iter().map(|(lat, lon)| flat(plan, lat, lon)).collect()) };
        let tagged = |way: &Way, key: &str, values: &[&str]| way.tags.get(key).is_some_and(|v| values.contains(&v.as_str()));
        let is_building = |tags: &landmark_records::osm::Tags| tags.get("building").is_some_and(|b| b != "no") || tags.get("aeroway").is_some_and(|a| a == "terminal" || a == "hangar");
        let outers = map
            .relations
            .iter()
            .filter(|r| is_building(&r.tags))
            .flat_map(|r| &r.members)
            .filter(|m| m.kind == Part::Way && m.role != "inner")
            .filter_map(|m| map.way(m.id));
        Around {
            buildings: map.ways.iter().filter(|w| is_building(&w.tags) && !tagged(w, "aeroway", &["jet_bridge"])).chain(outers).filter_map(line).filter(|l| l.len() > 2).collect(),
            taxiways: map.ways.iter().filter(|w| tagged(w, "aeroway", &["taxiway", "taxilane", "runway"])).filter_map(line).filter(|l| l.len() > 1).collect(),
            bridges: map.ways.iter().filter(|w| tagged(w, "aeroway", &["jet_bridge"])).filter_map(line).map(|l| [l[0], l[l.len() - 1]]).collect(),
        }
    }

    /// How far a place is from the nearest building or jet bridge.
    fn front(&self, p: DVec2) -> f64 {
        let walls = self.buildings.iter().flat_map(|b| (0..b.len()).map(move |n| segment(p, b[n], b[(n + 1) % b.len()])));
        walls.chain(self.bridges.iter().map(|b| segment(p, b[0], b[1]))).fold(f64::INFINITY, f64::min)
    }

    fn clear(&self, parked: &Parked) -> bool {
        let gap = parked.kind().clearance();
        parked.outline().iter().all(|part| {
            !self.buildings.iter().any(|b| nearer(part, b, gap, [true, true])) && !self.taxiways.iter().any(|t| nearer(part, t, TAXILANE, [true, false]))
        })
    }

    /// Whether the airliner has as many jet bridges as a widebody.
    fn wide(&self, parked: &Parked) -> bool {
        let kind = parked.kind();
        let door = parked.at(kind.width * 2.0, kind.width);
        self.bridges.iter().filter(|b| b[0].distance(door).min(b[1].distance(door)) < SERVED).count() >= WIDE_BRIDGES
    }
}

fn flat(plan: &Plan, lat: f64, lon: f64) -> DVec2 {
    plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0))).truncate()
}

fn apart(a: &Parked, b: &Parked) -> bool {
    let gap = a.kind().clearance().max(b.kind().clearance());
    let (one, other) = (a.outline(), b.outline());
    !one.iter().any(|p| other.iter().any(|q| nearer(p, q, gap, [true, true])))
}

/// The airliners of a map's stands.
pub fn choose(map: &Extract, plan: &Plan) -> Vec<Parked> {
    let around = Around::of(map, plan);
    let mut lines = Vec::new();
    for way in map.ways.iter().filter(|w| w.tags.get("aeroway").is_some_and(|a| a == "parking_position")) {
        let Some(line) = map.line(way) else { continue };
        let mut line: Vec<DVec2> = line.into_iter().map(|(lat, lon)| flat(plan, lat, lon)).collect();
        if line.len() < 2 || line[0] == line[line.len() - 1] {
            continue;
        }
        let (first, last) = (around.front(line[0]), around.front(line[line.len() - 1]));
        if first < last && first < FACING {
            line.reverse();
        }
        let end = line[line.len() - 1];
        // The line's last straight part gives the heading.
        let from = line.iter().rev().find(|p| p.distance(end) > 8.0).copied().unwrap_or(line[0]);
        lines.push((way.id, end, (end - from).normalize()));
    }
    // A type on a stand, its nose wheel as near the line's end as it may be.
    let fits = |&(way, end, ahead): &(i64, DVec2, DVec2), kind: usize| {
        (0..=(BACK / 2.0) as usize).map(|n| Parked { way, kind, wheel: end - ahead * (2.0 * n as f64), ahead }).find(|p| around.clear(p))
    };
    let toss = |line: &(i64, DVec2, DVec2), purpose: u32| chance(plan.position(line.1.extend(0.0)), purpose);
    let widest = |line: &(i64, DVec2, DVec2)| if toss(line, 0) < 0.5 { [B777, B787] } else { [B787, B777] };
    // The gates go first, in the order of their noise, then the stands far
    // from any building.
    let mut order: Vec<_> = lines.iter().map(|line| (around.front(line.1).min(FACING), toss(line, 1), line)).collect();
    order.sort_by(|a, b| (a.0 >= FACING, a.1).partial_cmp(&(b.0 >= FACING, b.1)).expect("finite"));
    let order: Vec<_> = order.into_iter().map(|(_, _, line)| line).collect();
    let mut parked: Vec<Parked> = Vec::new();
    let free = |parked: &[Parked], p: &Parked| parked.iter().all(|other| apart(p, other));
    // The widebodies' gates, then what is left for the narrow airliners.
    for line in &order {
        if let Some(p) = widest(line).into_iter().filter_map(|kind| fits(line, kind)).find(|p| around.wide(p) && free(&parked, p)) {
            parked.push(p);
        }
    }
    for line in &order {
        if parked.iter().any(|p| p.way == line.0) {
            continue;
        }
        let kinds = if toss(line, 2) < REGIONAL { [E175, B737] } else { [B737, E175] };
        if let Some(p) = kinds.into_iter().filter_map(|kind| fits(line, kind)).find(|p| free(&parked, p)) {
            parked.push(p);
        }
    }
    parked.retain(|p| toss(&(p.way, p.wheel, p.ahead), 3) >= EMPTY);
    parked.sort_by_key(|p| p.way);
    parked
}
