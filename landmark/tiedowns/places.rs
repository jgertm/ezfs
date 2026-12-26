//! Where light aircraft stand at an airfield: at its mapped tie-downs; in rows
//! along the taxilanes on its aprons; and, on an apron far from any, in rows
//! along its longest side. The map gives no aircraft, so the
//! rules here choose them: README.md.

use glam::DVec2;
use landmark_records::{
    osm::{Extract, Kind, Tags, Way},
    stands::{self, inside, line, nearer, segment, tagged},
};
use parked::Size;

const FOOT: f64 = 0.3048;

/// From the wing tip of an aircraft on the centre line to an object: the
/// lateral deviation and the safety buffer of a taxiway and of a taxilane,
/// airplane design group I. With half of the widest type's span they are half
/// of the object free area. FAA AC 150/5300-13B, tables J-9 and J-10.
const TAXIWAY: f64 = (5.0 + 15.0) * FOOT;
const TAXILANE: f64 = (5.0 + 10.0) * FOOT;

/// Between wing tips, between the tail and the pavement's edge, and between
/// the tails of two rows: the same, figures E-2 and E-3.
const WINGTIPS: f64 = 10.0 * FOOT;
const EDGE: f64 = 10.0 * FOOT;
const TAILS: f64 = 6.0 * FOOT;
/// The depth of a tie-down: the same, paragraph E.2.3.3, the shorter
/// aircraft of group I.
const DEPTH: f64 = 30.0 * FOOT;

/// By a runway's length, m: half of its safety area and how far that goes on
/// beyond its ends, and the same of its object free area. The same, tables
/// G-1, G-4 and G-9. The lengths are a choice: the map does not have the
/// aircraft that a runway is for.
const RUNWAYS: [(f64, [f64; 4]); 3] = [
    (1000.0, [60.0 * FOOT, 240.0 * FOOT, 125.0 * FOOT, 240.0 * FOOT]),
    (1600.0, [75.0 * FOOT, 300.0 * FOOT, 250.0 * FOOT, 300.0 * FOOT]),
    (f64::INFINITY, [250.0 * FOOT, 1000.0 * FOOT, 400.0 * FOOT, 1000.0 * FOOT]),
];

/// From a building, from a road or a fence, from a helipad's edge and from a
/// mapped tie-down's neighbour, m: choices.
const BUILDING: f64 = 3.0;
const ROAD: f64 = 2.0;
const HELIPAD: f64 = 15.0;
const NEIGHBOUR: f64 = 0.6;

/// How near an airliner's lead-in line or a jet bridge makes an apron the
/// airliners', m: a choice.
const AIRLINERS: f64 = 60.0;

/// How far from every mapped lane an apron gets rows of its own, m: a choice.
const LANELESS: f64 = 40.0;

/// A runway this long, m, is one for airliners or freight, whose airfield has
/// no more than so many light aircraft, near its buildings: choices.
const LONG: f64 = 2000.0;
const FEW: usize = 40;

/// How many lanes between rows an apron without mapped taxilanes has: a
/// choice. A large one is for freight or for airliners, not for hundreds of
/// light aircraft.
const LANES: usize = 2;

/// Surfaces that are not paved: the wiki's values of `surface`.
const SOFT: [&str; 9] = ["grass", "dirt", "earth", "ground", "gravel", "unpaved", "sand", "fine_gravel", "water"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// A mapped tie-down.
    Mapped,
    /// Beside a mapped taxilane.
    Taxilane,
    /// Along an apron's longest side.
    Side,
}

/// A place for one aircraft, in the plan.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// The middle of the main wheels, or, in a row, the tip of the nose.
    pub at: DVec2,
    pub ahead: DVec2,
    pub rule: Rule,
    /// The apron's way, or the tie-down's node.
    pub of: i64,
}

/// An aircraft at a place.
#[derive(Clone, Copy, Debug)]
pub struct Parked {
    pub place: Place,
    /// Its type and livery, by number.
    pub kind: usize,
    pub livery: usize,
    pub foot: DVec2,
}

impl Parked {
    pub fn on(place: Place, [kind, livery]: [usize; 2], sizes: &[Size]) -> Parked {
        let nose = f64::from(sizes[kind].nose);
        let foot = if place.rule == Rule::Mapped { place.at } else { place.at - place.ahead * nose };
        Parked { place, kind, livery, foot }
    }

    /// What it covers of the ground, as convex outlines.
    pub fn outline(&self, sizes: &[Size]) -> Vec<Vec<DVec2>> {
        let ahead = self.place.ahead;
        sizes[self.kind].outline.iter().map(|part| part.iter().map(|&[x, y]| self.foot + ahead * f64::from(x) + ahead.perp() * f64::from(y)).collect()).collect()
    }
}

struct Lane {
    line: Vec<DVec2>,
    /// To an object, and from the lane to the wing tip on it.
    free: f64,
}

struct Runway {
    length: f64,
    ends: Vec<DVec2>,
    areas: [f64; 4],
}

impl Runway {
    /// Whether it is within `half` of the runway or of `beyond` it.
    fn near(&self, part: &[DVec2], half: f64, beyond: f64) -> bool {
        self.ends.windows(2).enumerate().any(|(n, pair)| {
            let along = (pair[1] - pair[0]).normalize_or_zero();
            let from = if n == 0 { pair[0] - along * beyond } else { pair[0] };
            let to = if n + 2 == self.ends.len() { pair[1] + along * beyond } else { pair[1] };
            let side = along.perp() * half;
            nearer(part, &[from + side, to + side, to - side, from - side], 0.0, [true, true])
        })
    }
}

struct Apron {
    way: i64,
    ring: Vec<DVec2>,
}

/// An airfield's map, in the plan.
pub struct Field {
    aprons: Vec<Apron>,
    tiedowns: Vec<(i64, DVec2)>,
    lanes: Vec<Lane>,
    runways: Vec<Runway>,
    buildings: Vec<Vec<DVec2>>,
    roads: Vec<Vec<DVec2>>,
    helipads: Vec<Vec<DVec2>>,
    airliners: Vec<Vec<DVec2>>,
    /// Half of the widest type's span, and between places in a row.
    half: f64,
    pitch: f64,
}

fn ring_of(mut line: Vec<DVec2>) -> Option<Vec<DVec2>> {
    (line.len() > 3 && line[0].distance(line[line.len() - 1]) < 0.01).then(|| { line.pop(); line })
}

fn is(tags: &Tags, key: &str, value: &str) -> bool {
    tags.get(key).is_some_and(|v| v == value)
}

/// Whether the map says that an area is the armed forces' airfield.
fn military(tags: &Tags) -> bool {
    is(tags, "military", "airfield") || is(tags, "landuse", "military") || is(tags, "aeroway", "aerodrome") && tags.get("aerodrome:type").is_some_and(|t| t.contains("military"))
}

impl Field {
    /// `measured` are the buildings that a survey found: the map does not
    /// have them all.
    pub fn of(map: &Extract, measured: Vec<Vec<DVec2>>, flat: &impl Fn(f64, f64) -> DVec2, sizes: &[Size]) -> Field {
        let flown = |way: &&Way| !way.tags.contains_key("abandoned") && !way.tags.contains_key("disused");
        let ways = |values: &'static [&'static str]| map.ways.iter().filter(move |w| tagged(w, "aeroway", values)).filter(flown).filter_map(|w| Some((w, line(map, w, flat)?))).filter(|(_, l)| l.len() > 1);
        // The areas that a relation of ways bounds, and the ways that are one.
        let areas = |wanted: &dyn Fn(&Tags) -> bool| -> Vec<(i64, Tags, Vec<DVec2>)> {
            let outers = map.relations.iter().filter(|r| wanted(&r.tags)).flat_map(|r| r.members.iter().filter(|m| m.kind == Kind::Way && m.role != "inner").filter_map(|m| Some((map.way(m.id)?, r.tags.clone()))));
            map.ways.iter().filter(|w| wanted(&w.tags)).map(|w| (w, w.tags.clone())).chain(outers).filter_map(|(w, tags)| Some((w.id, tags, ring_of(line(map, w, flat)?)?))).collect()
        };
        let forces: Vec<_> = areas(&military).into_iter().map(|a| a.2).collect();
        let around = stands::Around::of(map, flat);
        let airliners: Vec<Vec<DVec2>> = around.lead_ins(map, flat).into_iter().map(|l| l.line).chain(around.bridges.iter().map(|b| b.1.clone())).collect();
        let theirs = |ring: &[DVec2]| airliners.iter().any(|l| nearer(ring, l, 0.0, [true, false]));
        let paved = |tags: &Tags| tags.get("surface").is_none_or(|s| !SOFT.contains(&s.as_str()));
        let aprons = areas(&|t| is(t, "aeroway", "apron")).into_iter()
            .filter(|(_, tags, ring)| paved(tags) && !military(tags) && !theirs(ring) && !forces.iter().any(|f| inside(ring[0], f)))
            .map(|(way, _, ring)| Apron { way, ring }).collect::<Vec<_>>();
        // A taxiway to the places on an apron is a taxilane, whatever its tag.
        let to_places = |line: &[DVec2]| line.windows(2).filter(|s| aprons.iter().any(|a| inside((s[0] + s[1]) / 2.0, &a.ring))).map(|s| s[0].distance(s[1])).sum::<f64>() > line.windows(2).map(|s| s[0].distance(s[1])).sum::<f64>() / 2.0;
        let span = sizes.iter().map(|s| f64::from(s.span)).fold(0.0, f64::max);
        let nodes = |value: &'static str| map.nodes.iter().filter(move |n| is(&n.tags, "aeroway", value));
        let pad = |p: DVec2| [DVec2::X, DVec2::Y, -DVec2::X, -DVec2::Y].map(|d| p + d * 5.0).to_vec();
        Field {
            tiedowns: nodes("parking_position").map(|n| (n.id, flat(n.lat, n.lon))).filter(|(_, p)| !forces.iter().any(|f| inside(*p, f))).collect(),
            lanes: ways(&["taxiway", "taxilane"]).map(|(w, line)| Lane { free: if is(&w.tags, "aeroway", "taxilane") || to_places(&line) { TAXILANE } else { TAXIWAY } + span / 2.0, line }).collect(),
            runways: ways(&["runway"]).filter(|(_, l)| l[0].distance(l[l.len() - 1]) > 1.0).map(|(_, ends)| {
                let length: f64 = ends.windows(2).map(|p| p[0].distance(p[1])).sum();
                Runway { length, areas: RUNWAYS.iter().find(|r| length < r.0).expect("the last has no end").1, ends }
            }).collect(),
            buildings: around.buildings.into_iter().chain(measured).collect(),
            roads: map.ways.iter().filter(|w| w.tags.contains_key("highway") || w.tags.contains_key("barrier")).filter_map(|w| line(map, w, flat)).filter(|l| l.len() > 1).collect(),
            helipads: ways(&["helipad"]).map(|w| w.1).chain(nodes("helipad").map(|n| pad(flat(n.lat, n.lon)))).collect(),
            airliners,
            half: span / 2.0,
            pitch: span + WINGTIPS,
            aprons,
        }
    }

    /// Where aircraft can stand, those of the map first.
    pub fn places(&self) -> Vec<Place> {
        if self.runways.is_empty() {
            return vec![];
        }
        let mut places: Vec<Place> = self.tiedowns.iter().map(|&(of, at)| Place { at, ahead: self.facing(at), rule: Rule::Mapped, of }).collect();
        places.extend(self.aprons.iter().flat_map(|apron| self.beside(apron)));
        places.extend(self.aprons.iter().flat_map(|apron| self.along(apron)).filter(|p| self.lane(p.at) > LANELESS));
        places
    }

    /// The most aircraft that the rules may add to the map's tie-downs.
    pub fn most(&self) -> usize {
        if self.runways.iter().any(|r| r.length > LONG) { FEW } else { usize::MAX }
    }

    /// How far a place is from the nearest building, m.
    pub fn building(&self, p: DVec2) -> f64 {
        self.buildings.iter().flat_map(|b| (0..b.len()).map(move |n| segment(p, b[n], b[(n + 1) % b.len()]))).fold(f64::INFINITY, f64::min)
    }

    /// Which way the nose points on a mapped tie-down: across the row that
    /// its neighbours are in, to the nearest taxilane.
    fn facing(&self, at: DVec2) -> DVec2 {
        let nearest = self.lanes.iter().flat_map(|l| l.line.windows(2)).map(|s| {
            let d = s[1] - s[0];
            s[0] + d * ((at - s[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0)
        }).min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
        let to = nearest.map_or(DVec2::Y, |p| (p - at).normalize_or(DVec2::Y));
        // Of its neighbours, the one that makes a row most nearly along the lane.
        self.tiedowns.iter().map(|t| t.1 - at).filter(|d| (1.0..1.6 * self.pitch).contains(&d.length())).map(|d| {
            let across = d.normalize().perp();
            if across.dot(to) < 0.0 { -across } else { across }
        }).max_by(|a, b| a.dot(to).total_cmp(&b.dot(to))).filter(|a| a.dot(to) > 0.7).unwrap_or(to)
    }

    /// Rows on both sides of the lanes on an apron, noses to the lane.
    fn beside(&self, apron: &Apron) -> Vec<Place> {
        let mut places = Vec::new();
        for lane in &self.lanes {
            for s in lane.line.windows(2) {
                let (along, length) = ((s[1] - s[0]).normalize_or_zero(), s[0].distance(s[1]));
                let count = (length / self.pitch).floor() as usize;
                let first = (length - count as f64 * self.pitch) / 2.0 + self.pitch / 2.0;
                for n in 0..count {
                    let on = s[0] + along * (first + n as f64 * self.pitch);
                    for side in [along.perp(), -along.perp()] {
                        let place = Place { at: on + side * (lane.free + 0.05), ahead: -side, rule: Rule::Taxilane, of: apron.way };
                        if self.held(&place, &apron.ring) {
                            places.push(place);
                        }
                    }
                }
            }
        }
        places
    }

    /// Whether an apron holds the whole tie-down of a place in a row.
    fn held(&self, place: &Place, ring: &[DVec2]) -> bool {
        let (back, side) = (place.ahead * DEPTH, place.ahead.perp() * (self.pitch - WINGTIPS) / 2.0);
        let corners = [place.at + side, place.at - side, place.at - back - side, place.at - back + side];
        corners.iter().all(|&c| inside(c, ring)) && !(0..ring.len()).any(|n| (0..4).any(|m| stands::crosses(ring[n], ring[(n + 1) % ring.len()], corners[m], corners[(m + 1) % 4])))
    }

    /// Rows along an apron's longest side: the first with its tails to the
    /// edge, then a lane, and two rows with their tails together.
    fn along(&self, apron: &Apron) -> Vec<Place> {
        let ring = &apron.ring;
        let sides = (0..ring.len()).map(|n| (ring[n], ring[(n + 1) % ring.len()]));
        let (a, b) = sides.max_by(|a, b| a.0.distance(a.1).total_cmp(&b.0.distance(b.1))).expect("a ring");
        let along = (b - a).normalize();
        let middle = (a + b) / 2.0;
        let inward = if inside(middle + along.perp() * 0.5, ring) { along.perp() } else { -along.perp() };
        let (low, high) = ring.iter().map(|p| (*p - a).dot(along)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
        let count = ((high - low) / self.pitch).floor() as usize;
        let start = low + (high - low - count as f64 * self.pitch) / 2.0 + self.pitch / 2.0;
        let free = TAXILANE + self.half;
        let mut places = Vec::new();
        for lane in 0..LANES {
            let nose = EDGE + DEPTH + lane as f64 * (2.0 * (free + DEPTH) + TAILS);
            for (deep, ahead) in [(nose, inward), (nose + 2.0 * free, -inward)] {
                for n in 0..count {
                    let at = a + along * (start + n as f64 * self.pitch) + inward * deep;
                    let place = Place { at, ahead, rule: Rule::Side, of: apron.way };
                    // It can go out ahead: the lane is on the apron, and is
                    // not an alley between hangars.
                    let far = at + ahead * 2.0 * free;
                    let side = along * self.half;
                    let lane = [at + side, at - side, far - side, far + side];
                    if self.held(&place, ring) && inside(at + ahead * free, ring) && !self.buildings.iter().any(|b| nearer(&lane, b, 0.0, [true, true])) {
                        places.push(place);
                    }
                }
            }
        }
        places
    }

    /// Whether an aircraft is clear of everything that the map has.
    pub fn clear(&self, parked: &Parked, sizes: &[Size]) -> bool {
        let mapped = parked.place.rule == Rule::Mapped;
        parked.outline(sizes).iter().all(|part| {
            let of = |lines: &[Vec<DVec2>], gap: f64, closed: bool| lines.iter().any(|l| nearer(part, l, gap, [true, closed]));
            !of(&self.buildings, BUILDING, true)
                && !of(&self.roads, ROAD, false)
                && !of(&self.helipads, HELIPAD, true)
                && !of(&self.airliners, AIRLINERS, false)
                && !self.lanes.iter().any(|l| nearer(part, &l.line, if mapped { self.half } else { l.free }, [true, false]))
                && !self.runways.iter().any(|r| if mapped { r.near(part, r.areas[0], r.areas[1]) } else { r.near(part, r.areas[2], r.areas[3]) })
        })
    }

    pub fn apart(a: &Parked, b: &Parked, sizes: &[Size]) -> bool {
        if a.foot.distance(b.foot) > 40.0 {
            return true;
        }
        let gap = if a.place.rule == Rule::Mapped && b.place.rule == Rule::Mapped { NEIGHBOUR } else { TAILS - 0.05 };
        let (one, other) = (a.outline(sizes), b.outline(sizes));
        !one.iter().any(|p| other.iter().any(|q| nearer(p, q, gap, [true, true])))
    }

    /// How far a place is from the nearest lane, m.
    pub fn lane(&self, p: DVec2) -> f64 {
        self.lanes.iter().flat_map(|l| l.line.windows(2)).map(|s| segment(p, s[0], s[1])).fold(f64::INFINITY, f64::min)
    }
}
