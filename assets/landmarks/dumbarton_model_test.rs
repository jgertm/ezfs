//! Holds the Dumbarton Bridge's plan and its shape at every level of
//! detail to the description they were made from, to each other, to
//! facts the rules did not use, and to the terrain they stand in.

use terrain::Surface;
use std::collections::HashMap;
use std::fs;

use built::index;
use glam::{DVec3, Vec3};
use landmark::bridge::Bridge;
use landmark::girder::{self, Basis, Paint, Plan, Use};
use landmark::index::{Entry, Index, left_out};
use landmark::mesh::{Mesh, Model, material};
use terrain::{Geoid, TileId};

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn bridge() -> Bridge {
    Bridge::from_json(&read("assets/landmarks/dumbarton_bridge.bridge.json")).unwrap()
}

fn plan() -> Plan {
    Plan::from_json(&read("assets/landmarks/dumbarton.plan.json")).unwrap()
}

fn entry() -> Entry {
    let index = Index::from_json(&read("assets/landmarks/landmarks.json")).unwrap();
    index.landmarks.into_iter().find(|l| l.name == "Dumbarton Bridge").expect("the bridge is listed")
}

/// Every level as the page reads it: finest first.
fn levels() -> Vec<(f64, Model, Mesh)> {
    entry()
        .levels
        .iter()
        .map(|level| {
            let bytes = fs::read(&level.path).unwrap_or_else(|e| panic!("{}: {e}", level.path));
            assert_eq!(bytes.len() as u64, level.bytes, "{}", level.path);
            assert_eq!(landmark::index::digest(&bytes), level.digest, "{}", level.path);
            let model = Model::decode(&bytes).unwrap();
            let mesh = model.mesh();
            assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
            assert_eq!(model.tolerance as f64, level.tolerance as f32 as f64);
            (level.tolerance, model, mesh)
        })
        .collect()
}

fn sea_level() -> Geoid {
    Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap()
}

/// One foot, m.
const FOOT: f64 = 0.3048;

/// Mean high water above mean sea level at the bridge, m: NOAA tide
/// station 9414509, as `dumbarton_test.rs` has it.
const MEAN_HIGH_WATER: f64 = 1.010;

#[test]
fn the_plan_has_the_spans_the_inventory_counts() {
    let (bridge, plan) = (bridge(), plan());
    let inventory = bridge.inventory.as_ref().unwrap();
    // 85 spans: 84 piers and two abutments.
    assert_eq!(plan.piers.len() as u32 + 1, inventory.spans());
    let seen = plan.piers.iter().filter(|p| p.basis == Basis::Measured).count();
    assert_eq!((seen, plan.piers.len() - seen), (10, 74));
    assert!(plan.piers.windows(2).all(|w| w[0].station < w[1].station));

    let main = &plan.units[1];
    assert_eq!(plan.units.len(), 3);
    let within: Vec<f64> = plan.piers.iter().map(|p| p.station).filter(|&s| s >= main.stations[0] - 0.01 && s <= main.stations[1] + 0.01).collect();
    let spans: Vec<f64> = within.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(spans.len() as u32, inventory.main_spans);
    let longest = spans.iter().copied().fold(0.0, f64::max);
    assert!((longest - inventory.max_span).abs() < 0.01, "{longest}");
    // What no rule was told: a continuous girder is built the same from
    // both ends. The rule put the longest span over the crest of a deck
    // whose height there is interpolated, made the others of the hole in
    // the survey as long as the spans seen, 60.9 m, and gave the two
    // beside the longest what was left: 70.2 m each, two thirds of the
    // longest, as the side spans of a continuous girder are. The spans
    // then read the same from either end, to within the 0.5 m the
    // footings are placed to, twice over.
    for (a, b) in spans.iter().zip(spans.iter().rev()) {
        assert!((a - b).abs() < 1.0, "the main spans are not the same from both ends: {spans:.1?}");
    }
    assert!((spans[6] - 70.2).abs() < 0.2 && (spans[8] - 70.2).abs() < 0.2, "{spans:.1?}");
    assert_eq!(spans.iter().position(|&s| s == longest), Some(7));

    // The approaches: 70 spans of about 24 m.
    let approach: Vec<f64> = std::iter::once(0.0)
        .chain(plan.piers.iter().map(|p| p.station))
        .chain(std::iter::once(bridge.length))
        .collect::<Vec<f64>>()
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|s| !spans.contains(s))
        .collect();
    assert_eq!(approach.len() as u32, inventory.approach_spans);
    assert!(approach.iter().all(|s| (23.0..25.0).contains(s)), "{approach:.1?}");
}

#[test]
fn the_girder_leaves_the_channel_its_clearance() {
    // The depth of the main girder is a rule: 0.032 of 103.6 m. The
    // inventory's clearance over the channel, 25.9 m above mean high
    // water, is not part of it, and the lidar leaves 4.4 m for a girder
    // (README, Landmarks). A girder by the rule must fit in that, and
    // be at least half of it: a steel box girder of this span is not a
    // plate.
    let (bridge, plan, sea) = (bridge(), plan(), sea_level());
    let inventory = bridge.inventory.as_ref().unwrap();
    let main = &plan.units[1];
    assert_eq!(main.depth.basis, Basis::Rule);
    assert!(main.depth.source.contains("2.5.2.6.3-1"));
    let crest = bridge.deck().map(|s| {
        let g = geodesy::from_ecef(s.position());
        g.height - sea.height(g.lat.to_degrees(), g.lon.to_degrees())
    });
    let crest = crest.fold(f64::NEG_INFINITY, f64::max);
    let room = crest - MEAN_HIGH_WATER - inventory.navigation_vertical_clearance.unwrap();
    assert!(main.depth.value < room && main.depth.value > room / 2.0, "a girder {:.2} m deep in {room:.2} m", main.depth.value);
    // The approaches' girders are shallower, as their spans are shorter.
    assert!(plan.units[0].depth.value < main.depth.value / 2.0);
}

#[test]
fn the_lines_are_a_freeway_s_as_california_paints_them() {
    let (bridge, plan) = (bridge(), plan());
    // Two roadways of three lanes: four lines each.
    let roads: Vec<(usize, i8)> = plan.strips.iter().enumerate().filter(|(_, s)| s.what == Use::Road).map(|(n, s)| (n, s.direction)).collect();
    assert_eq!(roads.iter().map(|r| r.1).collect::<Vec<_>>(), [-1, 1], "westbound on the left of the axis, eastbound on the right");
    assert_eq!(plan.strips.iter().filter(|s| s.what == Use::Path).count(), 1);
    assert_eq!(plan.strips.last().map(|s| s.what), Some(Use::Verge));
    assert_eq!(plan.strips[3].what, Use::Path, "the path is on the south side, the right");
    // FHWA item 108A=1: paint lies on the monolithic concrete riding surface.
    let roadways: Vec<_> = plan.strips.iter().filter(|s| s.what == landmark::girder::Use::Road).collect();
    assert_eq!(roadways.len(), 2);
    assert!(roadways.iter().all(|s| s.concrete_road));
    assert_eq!(plan.markings.len(), 8);
    let lanes = bridge.inventory.as_ref().unwrap().lanes_on;
    assert_eq!(plan.markings.len() as u32, lanes + 2);
    // Seven of them the survey saw; the eighth, the worn yellow line
    // beside the median, is a rule.
    assert_eq!(plan.markings.iter().filter(|m| m.basis == Basis::Measured).count(), 7);
    for half in plan.markings.chunks(4) {
        // Lanes of 11 ft, which is what six lanes on a deck built for
        // four leave (the bridge was restriped in 1989): 3.2 to 3.4 m.
        for pair in half.windows(2) {
            let lane = pair[1].offset - pair[0].offset;
            assert!((3.2..3.45).contains(&lane), "a lane {lane:.2} m wide");
        }
        assert!(half[0].dashes.is_none() && half[3].dashes.is_none() && half[1].dashes.is_some() && half[2].dashes.is_some());
    }
    // Yellow on the driver's left: beside the median for both roadways.
    let paints: Vec<Paint> = plan.markings.iter().map(|m| m.paint).collect();
    use Paint::{White, Yellow};
    assert_eq!(paints, [White, White, White, Yellow, Yellow, White, White, White]);
    // The stripes were measured from the lidar's intensity, by folding.
    // Caltrans's lane line on freeways, Standard Plan A20A detail 12, is
    // a stripe of 12 ft every 48 ft, which no rule here knows: the cycle
    // is that to 4 cm, and the stripes that and what a lidar pulse's
    // width adds, up to 0.6 m.
    for line in plan.markings.iter().filter(|m| m.basis == Basis::Measured) {
        if let Some([cycle, stripe, _]) = line.dashes {
            assert!((cycle - 48.0 * FOOT).abs() < 0.04, "a cycle of {cycle:.3} m");
            assert!((0.0..0.6).contains(&(stripe - 12.0 * FOOT)), "a stripe of {stripe:.2} m");
        }
    }
}

#[test]
fn what_stands_on_the_deck_was_measured() {
    let (bridge, plan) = (bridge(), plan());
    // A barrier at each edge of each roadway, and a railing outside the
    // path: the inventory's median that cannot be mounted (item 33, 3),
    // and its sidewalk on the right (50B).
    assert_eq!(plan.barriers.len(), 4);
    assert!(plan.barriers.iter().all(|b| b.basis == Basis::Measured));
    let offsets: Vec<f64> = plan.barriers.iter().map(|b| b.line[0][1]).collect();
    assert!(offsets.windows(2).all(|w| w[0] < w[1]));
    // Concrete barriers of 32 in (0.81 m), which is what Caltrans built
    // in 1982 (Type 25 and its kin), to 8 cm; the railing higher.
    for barrier in &plan.barriers[..3] {
        assert!((barrier.height - 0.81).abs() < 0.08, "{:.2} m", barrier.height);
        assert_eq!(barrier.material, girder::Material::Concrete);
        assert!(barrier.line[0][0] == 0.0 && barrier.line.last().unwrap()[0] == bridge.length);
    }
    assert!(plan.barriers[3].height > 1.1 && plan.barriers[3].height < 1.5);
    // The inventory's widths, between kerbs: both roadways 21.3 m, the
    // path 2.4 m. Between the middles of barriers 0.55 m wide: a little more.
    let between = |a: usize, b: usize| offsets[b] - offsets[a];
    let inventory = bridge.inventory.as_ref().unwrap();
    let roadways = between(0, 1) + between(1, 2) - 2.0 * 0.55;
    assert!((roadways - inventory.roadway_width).abs() < 0.5, "{roadways:.2}");
    assert!((between(2, 3) - 0.6 - inventory.right_sidewalk).abs() < 0.5, "{:.2}", between(2, 3));

    // Poles on the outer barriers, their arms reaching over the road.
    // The survey's 53, twelve across the 440 m it did not look at and
    // the few it missed: one every 36 m or so all along, and nowhere a
    // gap of two.
    assert_eq!(bridge.poles.len(), 53);
    assert!((68..=76).contains(&plan.poles.len()), "{} poles", plan.poles.len());
    assert!(plan.poles.windows(2).all(|w| w[1].station - w[0].station < 55.0), "a pole missing");
    // The arms of some three in five were seen whole.
    assert!(plan.poles.iter().filter(|p| p.basis == Basis::Measured).count() >= 28);
    for pole in &plan.poles {
        let side = pole.foot.signum();
        let outer = if side < 0.0 { offsets[0] } else { offsets[3] };
        assert!((pole.foot - outer).abs() < 0.6, "the pole at {:.0} m stands at {:.2}", pole.station, pole.foot);
        let arm = (pole.foot - pole.tip) * side;
        assert!((2.5..7.5).contains(&arm), "an arm of {arm:.1} m at {:.0} m", pole.station);
    }
}

/// The deck's sweeps: those of rings wider than 5 m.
fn deck_rings(model: &Model) -> Vec<(f64, f32)> {
    let mut rings: Vec<(f64, f32)> = model
        .sweeps
        .iter()
        .filter(|s| s.rings.len() > 2)
        .flat_map(|s| s.rings.iter().filter(|r| r.half[0] > 5.0).map(|r| (r.along as f64, r.half[0])))
        .collect();
    rings.sort_by(|a, b| a.0.total_cmp(&b.0));
    rings
}

/// Where a ray from `origin` along `direction` first meets a triangle,
/// as a distance along it: Möller and Trumbore's test.
fn hit(origin: Vec3, direction: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = direction.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = origin - a;
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = direction.dot(q) / det;
    let t = e2.dot(q) / det;
    (u >= -1e-5 && v >= -1e-5 && u + v <= 1.0 + 1e-5 && t >= 0.0).then_some(t)
}

/// The distance from a point to a triangle: Ericson, "Real-Time
/// Collision Detection", 5.1.5.
fn distance(p: Vec3, [a, b, c]: [Vec3; 3]) -> f32 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length();
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (ap - ab * (d1 / (d1 - d3))).length();
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (ap - ac * (d2 / (d2 - d6))).length();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (p - (b + (c - b) * w)).length();
    }
    let denominator = 1.0 / (va + vb + vc);
    (p - (a + ab * (vb * denominator) + ac * (vc * denominator))).length()
}

/// A mesh's triangles sorted into cubes, for finding those near a point.
struct Grid {
    cell: f32,
    cubes: HashMap<[i32; 3], Vec<[Vec3; 3]>>,
}

impl Grid {
    fn new(mesh: &Mesh, cell: f32, keep: impl Fn(&[landmark::mesh::Vertex; 3]) -> bool) -> Grid {
        let mut cubes: HashMap<[i32; 3], Vec<[Vec3; 3]>> = HashMap::new();
        for triangle in mesh.indices.chunks(3) {
            let corners = [0, 1, 2].map(|n| mesh.vertices[triangle[n] as usize]);
            if !keep(&corners) {
                continue;
            }
            let points = corners.map(|v| v.position);
            let low = points.iter().copied().fold(Vec3::INFINITY, Vec3::min);
            let high = points.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
            let (low, high) = ((low / cell).floor().as_ivec3(), (high / cell).floor().as_ivec3());
            for x in low.x..=high.x {
                for y in low.y..=high.y {
                    for z in low.z..=high.z {
                        cubes.entry([x, y, z]).or_default().push(points);
                    }
                }
            }
        }
        Grid { cell, cubes }
    }

    /// The distance from a point to the nearest triangle, if one is
    /// within `reach`.
    fn nearest(&self, p: Vec3, reach: f32) -> Option<f32> {
        let (low, high) = (((p - reach) / self.cell).floor().as_ivec3(), ((p + reach) / self.cell).floor().as_ivec3());
        let mut nearest = f32::INFINITY;
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    for triangle in self.cubes.get(&[x, y, z]).into_iter().flatten() {
                        nearest = nearest.min(distance(p, *triangle));
                    }
                }
            }
        }
        (nearest <= reach).then_some(nearest)
    }

    /// Where a ray first meets a triangle within `reach` of its origin.
    fn cast(&self, origin: Vec3, direction: Vec3, reach: f32) -> Option<f32> {
        let steps = (reach / self.cell).ceil() as i32;
        let mut seen = std::collections::HashSet::new();
        let mut nearest: Option<f32> = None;
        for step in 0..=2 * steps {
            let at = ((origin + direction * (step as f32 * self.cell / 2.0)) / self.cell).floor().as_ivec3();
            if !seen.insert(at) {
                continue;
            }
            for triangle in self.cubes.get(&[at.x, at.y, at.z]).into_iter().flatten() {
                if let Some(t) = hit(origin, direction, *triangle).filter(|&t| t <= reach) {
                    nearest = Some(nearest.map_or(t, |n| n.min(t)));
                }
            }
        }
        nearest
    }
}

#[test]
fn every_level_is_sound() {
    for (tolerance, model, mesh) in levels() {
        assert!(!mesh.indices.is_empty() && mesh.indices.len() % 3 == 0);
        for vertex in &mesh.vertices {
            assert!(vertex.position.is_finite() && vertex.position.length() < 1500.0, "{tolerance}: a vertex at {}", vertex.position);
            assert!((vertex.normal.length() - 1.0).abs() < 1e-3, "{tolerance}: a normal {}", vertex.normal);
            assert!((0.0..=1.0).contains(&vertex.light) && vertex.material < material::COUNT);
            assert!(vertex.reach > 0.0 && vertex.reach_right.is_finite() && vertex.reach_up.is_finite());
        }
        // No triangle without area, and each facing the way its corners'
        // normals say.
        for triangle in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|n| mesh.vertices[triangle[n] as usize]);
            let facing = (b.position - a.position).cross(c.position - a.position);
            assert!(facing.length() > 1e-7, "{tolerance}: a triangle without area at {}", a.position);
            let facing = facing.normalize();
            for corner in [a, b, c] {
                assert!(facing.dot(corner.normal) > 0.25, "{tolerance}: a triangle facing {facing} with a corner's normal {}", corner.normal);
            }
        }
        // Each unit of the superstructure is closed: every edge of its
        // triangles is an edge of exactly one other, going the other
        // way. Corners within a millimetre are one. A unit's triangles
        // are those of rings more than 10 m to a side, and have its
        // length.
        let key = |p: Vec3| (p * 1000.0).round().as_ivec3().to_array();
        let mut edges: HashMap<(u32, [i32; 3], [i32; 3]), i32> = HashMap::new();
        let mut triangles = 0;
        for triangle in mesh.indices.chunks(3) {
            let corners = [0, 1, 2].map(|n| mesh.vertices[triangle[n] as usize]);
            if !corners.iter().any(|v| v.reach_right.length() > 10.0) {
                continue;
            }
            triangles += 1;
            for n in 0..3 {
                let (from, to) = (key(corners[n].position), key(corners[(n + 1) % 3].position));
                assert_ne!(from, to);
                *edges.entry((corners[n].reach.to_bits(), from, to)).or_default() += 1;
            }
        }
        assert!(triangles > 30, "{tolerance}: {triangles} triangles of deck");
        for (&(unit, from, to), &count) in &edges {
            assert_eq!(count, 1, "{tolerance}: an edge used {count} times the same way round");
            assert_eq!(edges.get(&(unit, to, from)), Some(&1), "{tolerance}: the deck is open at {from:?}");
        }
        // Lines are those of the plan.
        assert_eq!(model.lines.len(), plan().markings.len());
    }
}

#[test]
fn every_level_is_the_bridge_as_described() {
    // As described, with its ends eased to the road on the ground
    // (`girder::eased`).
    let plan = plan();
    let bridge = girder::eased(&bridge(), &plan);
    for (tolerance, model, mesh) in levels() {
        let origin = mesh.origin;
        // Its length: the deck's rings run from station 0 to the deck's end.
        let rings = deck_rings(&model);
        assert!(rings[0].0.abs() < 1e-3 && (rings[rings.len() - 1].0 - bridge.length).abs() < 1e-3, "{tolerance}: {} to {}", rings[0].0, rings[rings.len() - 1].0);
        // Its width, at every ring: the description's, to a millimetre.
        for &(station, half) in &rings {
            let ([left, right], _) = girder::across(&bridge, station);
            assert!((2.0 * half as f64 - (right - left)).abs() < 2e-3, "{tolerance}: {:.3} m wide at {station:.0} m, not {:.3}", 2.0 * half, right - left);
        }
        // Coarser levels have fewer rings; the finest has about half of
        // the description's 527 sections, the deck between the others
        // being straight to 5 cm.
        let expected = match tolerance {
            t if t < 0.2 => 150..700,
            t if t < 1.0 => 60..300,
            t if t < 3.0 => 15..200,
            t if t < 10.0 => 8..80,
            _ => 6..40,
        };
        assert!(expected.contains(&rings.len()), "{tolerance}: {} rings", rings.len());

        // Its heights: straight down onto the roadway at every section
        // and five offsets across it, the mesh is where the description has the
        // deck, to within the tolerance.
        let road = Grid::new(&mesh, 8.0, |corners| corners.iter().all(|v| v.reach_right.length() > 10.0 && v.normal.dot(v.reach_up.normalize()) > 0.9));
        let mut worst = 0.0f64;
        for section in bridge.deck() {
            // Not on the very edge of the deck's first triangles.
            let station = section.station.max(0.02);
            let frame = bridge.frame(station);
            let ([left, right], crossfall) = girder::across(&bridge, station);
            // A coarse level's deck may lie half its tolerance to one
            // side where the bridge bends: no nearer its edge than that.
            let margin = (0.05 * (right - left)).max(tolerance / 2.0 + 0.1).min((right - left) / 2.0);
            for share in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let offset = left + margin + (right - left - 2.0 * margin) * share;
                let on = frame.position + frame.right * offset + frame.up * girder::rise(crossfall, offset);
                let from = (on + frame.up * 40.0 - origin).as_vec3();
                let down = road.cast(from, -frame.up.as_vec3(), 80.0).unwrap_or_else(|| panic!("{tolerance}: no roadway at {} m, {offset:.1} m", section.station));
                worst = worst.max((down as f64 - 40.0).abs());
            }
        }
        assert!(worst <= tolerance, "{tolerance}: the roadway is {worst:.3} m from the description's");
        if tolerance < 0.2 {
            assert!(worst < 0.06, "{worst}");
        }

        // Its piers: a column or two of each pier of the plan, where the
        // plan has it. Upright sweeps of round templates with rings
        // more than 0.3 m to a side are columns; thinner ones, poles. (A
        // ring of an odd number of sides reaches a little less than its
        // radius to one side: three quarters of it with three sides.)
        let upright = |sweep: &landmark::mesh::Sweep| {
            let ring = &sweep.rings[0];
            let up = geodesy::from_ecef(origin + ring.anchor.as_dvec3());
            let up = landmark::bridge::up(up);
            let template = &model.templates[sweep.template as usize];
            // A circle of n sides has n normals; a box four for its
            // eight corners.
            let mut normals: Vec<[i32; 3]> = template.vertices.iter().map(|v| v.normal.map(|n| (n * 127.0).round() as i32)).collect();
            normals.sort();
            normals.dedup();
            let round = normals.iter().all(|n| n[2] == 0) && normals.len() + 1 >= template.vertices.len();
            (ring.up.cross(ring.right).as_dvec3().dot(up) > 0.999 && round).then(|| {
                let (station, offset, _) = bridge.locate(origin + ring.anchor.as_dvec3(), 60.0).unwrap();
                (station, offset, ring.half[0] as f64)
            })
        };
        let round: Vec<(f64, f64, f64)> = model.sweeps.iter().filter_map(upright).collect();
        let columns: Vec<&(f64, f64, f64)> = round.iter().filter(|r| r.2 >= 0.3).collect();
        let drawn: Vec<&girder::Pier> = plan.piers.iter().filter(|p| p.diameter > left_out(tolerance)).collect();
        assert_eq!(columns.len(), drawn.iter().map(|p| p.columns as usize).sum::<usize>(), "{tolerance}: columns");
        for pier in &drawn {
            // A column 7 m off the axis of a deck that bends is found a
            // few centimetres along from its pier's station, and the
            // middle of a ring of three sides is a quarter of its radius
            // from the column's.
            let here: Vec<&&(f64, f64, f64)> = columns.iter().filter(|c| (c.0 - pier.station).abs() < 0.6).collect();
            assert_eq!(here.len(), pier.columns as usize, "{tolerance}: the pier at {:.1} m", pier.station);
            assert!(here.iter().all(|c| (0.74..=1.001).contains(&(c.2 / (pier.diameter / 2.0))) && c.1.abs() < 13.0));
        }
        // Its poles: every one where the plan has it, on the levels fine
        // enough to have any.
        let poles: Vec<&(f64, f64, f64)> = round.iter().filter(|r| r.2 < 0.3).collect();
        if plan.pole_shape.value.foot > left_out(tolerance) {
            assert_eq!(poles.len(), plan.poles.len(), "{tolerance}: poles");
            for pole in &plan.poles {
                assert!(
                    poles.iter().any(|p| (p.0 - pole.station).abs() < 0.5 && (p.1 - pole.foot).abs() < 0.05),
                    "{tolerance}: no pole at {:.1} m, {:.2} m",
                    pole.station,
                    pole.foot
                );
            }
        } else {
            assert!(poles.is_empty(), "{tolerance}: poles thinner than what is left out");
        }
        // The highest point is a pole's top where there are poles, the
        // lowest the foot of a column that is drawn, or of an abutment:
        // 4 m below what was surveyed beside.
        let heights = mesh.vertices.iter().map(|v| geodesy::from_ecef(origin + v.position.as_dvec3()).height);
        let (low, high) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), h| (lo.min(h), hi.max(h)));
        let lowest = drawn.iter().map(|p| p.bottom).chain(plan.abutments).fold(f64::INFINITY, f64::min);
        assert!((low - lowest).abs() < 0.01, "{tolerance}: down to {low:.2}, the plan to {lowest:.2}");
        let crest = bridge.deck().map(|s| s.height()).fold(f64::NEG_INFINITY, f64::max);
        assert!(high >= crest - tolerance / 2.0 - 0.01 && high < crest + 14.0, "{tolerance}: up to {high:.1}, the crest at {crest:.1}");
    }
}

#[test]
fn every_level_is_within_its_tolerance_of_the_finest() {
    let levels = levels();
    let (finest_tolerance, _, finest) = &levels[0];
    let grid = Grid::new(finest, 4.0, |_| true);
    for (tolerance, _, mesh) in &levels[1..] {
        // The corners, the middles of the edges and the middle of every
        // triangle of the coarser level are within its tolerance of the
        // finest level's surface. (A part is never moved: it is left
        // out, or has fewer sides, or its line fewer points.)
        let reach = (*tolerance + *finest_tolerance) as f32;
        let mut worst = 0.0f32;
        for triangle in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|n| mesh.vertices[triangle[n] as usize].position);
            for point in [a, b, c, (a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0, (a + b + c) / 3.0] {
                let off = grid.nearest(point, reach).unwrap_or_else(|| panic!("{tolerance}: a point more than {reach} m from the finest level, at {point}"));
                worst = worst.max(off);
            }
        }
        assert!(worst as f64 <= *tolerance, "{tolerance}: {worst} m from the finest level");
        // And not much finer than it need be: a level that is the
        // finest again is no level.
        assert!(mesh.indices.len() < finest.indices.len() * 2 / 3, "{tolerance}: {} triangles of the finest's {}", mesh.indices.len() / 3, finest.indices.len() / 3);
    }
    // Each level is smaller than the one before, in triangles and in bytes.
    let entry = entry();
    for pair in entry.levels.windows(2) {
        assert!(pair[1].triangles < pair[0].triangles && pair[1].bytes < pair[0].bytes, "{pair:?}");
        assert_eq!(pair[1].tolerance, 4.0 * pair[0].tolerance);
    }
    // The whole bridge at its finest is smaller than one terrain tile's
    // file on average (20 kB); all five levels together under 200 kB.
    assert!(entry.levels.iter().map(|l| l.bytes).sum::<u64>() < 200_000);
}

#[test]
fn the_box_holds_every_level() {
    let entry = entry();
    let centre = entry.centre();
    for (tolerance, _, mesh) in levels() {
        for vertex in &mesh.vertices {
            let p = mesh.origin + vertex.position.as_dvec3();
            assert!(entry.distance(p) < 1e-6, "{tolerance}: a vertex {:.2} m outside the box", entry.distance(p));
            assert!(p.distance(centre) <= entry.radius);
        }
    }
    // Filed under the tile of level 12 it is in: 3.9 km wide there, the
    // bridge 2.6 km long.
    let g = geodesy::from_ecef(centre);
    let tile = TileId::containing(12, g.lat.to_degrees(), g.lon.to_degrees());
    assert_eq!(entry.tile, [12, tile.x, tile.y]);
    assert!(entry.attribution.iter().any(|a| a.contains("OpenStreetMap")));
    assert!((entry.thickness - 26.3).abs() < 1.0);
}

#[test]
fn the_bridge_stands_in_the_terrain_at_every_level_of_its_detail() {
    // The ground the page draws under the bridge is a tile of whatever
    // level the distance asks for. At each level of the detailed set,
    // 8 to 13, 320 m between samples to 10 m:
    let (bridge, plan) = (bridge(), plan());
    let ground = |level: u8, position: DVec3| {
        let g = geodesy::from_ecef(position);
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let id = TileId::containing(level, lat, lon);
        let path = index().locate(id).unwrap_or_else(|| panic!("no tile of level {level} at the bridge"));
        terrain::decode(&fs::read(&path).unwrap()).unwrap().height(lat, lon)
    };
    for level in 8..=13u8 {
        // Every column and footing goes down below the ground or water
        // drawn there.
        for pier in &plan.piers {
            let drawn = ground(level, bridge.frame(pier.station).position);
            assert!(pier.bottom < drawn - 1.0, "level {level}: the pier at {:.0} m ends {:.2} m above the ground drawn", pier.station, pier.bottom - drawn);
        }
        // So do the abutments, across the whole deck, and the ground
        // drawn does not bury the deck's end: at the finest level it is
        // within 1.5 m of the roadway there (`dumbarton_test`); coarser
        // levels smooth the causeway away and lie lower.
        for (station, bottom) in [(0.0, plan.abutments[0]), (bridge.length, plan.abutments[1])] {
            let frame = bridge.frame(station);
            for offset in [-12.0, 0.0, 12.0] {
                let drawn = ground(level, frame.position + frame.right * offset);
                assert!(bottom < drawn - 0.5, "level {level}: the abutment at {station:.0} m ends {:.2} m above the ground drawn", bottom - drawn);
                let deck = geodesy::from_ecef(frame.position).height;
                assert!(drawn < deck + 1.5, "level {level}: the ground drawn is {:.2} m above the deck's end at {station:.0} m", drawn - deck);
            }
        }
    }
    // The roadway as made meets the road drawn on the finest level at
    // both ends, on the axis: the deck is eased to it.
    let eased = girder::eased(&bridge, &plan);
    for station in [0.0, bridge.length] {
        let position = eased.frame(station).position;
        let (deck, drawn) = (geodesy::from_ecef(position).height, ground(13, position));
        assert!((deck - drawn).abs() < 0.02, "the deck's end at {station:.0} m is {:.3} m off the road on the ground", deck - drawn);
        let moved = deck - bridge.height(station);
        assert!(moved.abs() < 1.0, "eased by {moved:.2} m");
    }
}
