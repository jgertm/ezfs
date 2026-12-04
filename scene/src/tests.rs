//! The traversal on small trees made for each rule, and on a large one
//! for what it costs.

use std::cell::Cell;
use std::collections::HashMap;

use geodesy::Geodetic;
use glam::{DMat3, DQuat, DVec3};

use crate::*;

/// A tree in memory, its content's status set by hand.
#[derive(Default)]
struct Test {
    nodes: Vec<(Node, Vec<usize>, Vec<f64>)>,
    roots: Vec<usize>,
    status: HashMap<(usize, usize), Status>,
    presumed: HashMap<usize, Volume>,
    /// How many nodes the traversal has looked at.
    looked: Cell<usize>,
}

impl Test {
    fn add(&mut self, node: Node, children: &[usize]) -> usize {
        self.nodes.push((node, children.to_vec(), vec![node.error]));
        self.nodes.len() - 1
    }

    fn set(&mut self, id: usize, level: usize, status: Status) {
        self.status.insert((id, level), status);
    }
}

impl Tree for Test {
    type Id = usize;
    type Draw = (usize, usize, u64);

    fn roots(&self, out: &mut Vec<usize>) {
        out.extend(&self.roots);
    }

    fn node(&self, id: usize) -> Node {
        self.looked.set(self.looked.get() + 1);
        self.nodes[id].0
    }

    fn children(&self, id: usize, out: &mut Vec<usize>) {
        out.extend(&self.nodes[id].1);
    }

    fn status(&self, id: usize, level: usize) -> Status {
        self.status.get(&(id, level)).copied().unwrap_or(Status::Missing)
    }

    fn tolerance(&self, id: usize, level: usize) -> f64 {
        self.nodes[id].2[level]
    }

    fn presumed(&self, id: usize) -> Option<Volume> {
        self.presumed.get(&id).copied()
    }

    fn draw(&self, id: usize, level: usize, parts: u64) -> Option<(usize, usize, u64)> {
        Some((id, level, parts))
    }
}

/// Palo Alto's runway, and points about it: east, north, up, m.
fn origin() -> DVec3 {
    geodesy::to_ecef(Geodetic::from_degrees(37.4611, -122.1150, 0.0))
}

fn place_at(origin: DVec3, east: f64, north: f64, up: f64) -> DVec3 {
    let u = origin.normalize();
    let e = DVec3::Z.cross(u).normalize_or(DVec3::Y);
    let n = u.cross(e);
    origin + e * east + n * north + u * up
}

fn place(east: f64, north: f64, up: f64) -> DVec3 {
    place_at(origin(), east, north, up)
}

/// A camera 100 m up at the origin, looking north and level.
fn camera_at(origin: DVec3) -> Eye {
    let from = place_at(origin, 0.0, 0.0, 100.0);
    let forward = (place_at(origin, 0.0, 1.0, 100.0) - place_at(origin, 0.0, 0.0, 100.0)).normalize();
    let up = from.normalize();
    let right = forward.cross(up).normalize();
    let up = right.cross(forward);
    Eye {
        position: from,
        rotation: DQuat::from_mat3(&DMat3::from_cols(right, up, -forward)),
        fov_y: 55f64.to_radians(),
        aspect: 16.0 / 9.0,
        pixels: 720.0,
    }
}

fn camera() -> Eye {
    camera_at(origin())
}

fn sphere(east: f64, north: f64, radius: f64) -> Option<Volume> {
    Some(Volume::sphere(place(east, north, 0.0), radius))
}

fn node(volume: Option<Volume>, error: f64, refine: Refine) -> Node {
    Node { volume, error, thickness: f64::INFINITY, refine, levels: 1 }
}

/// A tile of the ground 4 km across ahead, its four quarters below it.
fn quartered(refine: Refine) -> (Test, [usize; 4], usize) {
    let mut t = Test::default();
    let quarters = [(-1000.0, 1000.0), (1000.0, 1000.0), (-1000.0, 3000.0), (1000.0, 3000.0)]
        .map(|(e, n)| t.add(node(sphere(e, n, 1500.0), 0.0, refine), &[]));
    let root = t.add(node(sphere(0.0, 2000.0, 3000.0), 10.0, refine), &quarters);
    t.roots = vec![root];
    t.set(root, 0, Status::Ready);
    (t, quarters, root)
}

#[test]
fn children_replace_a_node_each_in_its_own_part() {
    let (mut t, [sw, se, nw, ne], root) = quartered(Refine::ReplaceEach);
    t.set(sw, 0, Status::Ready);
    t.set(se, 0, Status::Preparing);
    t.set(ne, 0, Status::Absent);
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    // The child that is ready is drawn, then the parent in the other
    // three parts: the absent one's, and those still to come.
    assert_eq!(chosen.draws, vec![(sw, 0, u64::MAX), (root, 0, 0b1110)]);
    assert_eq!(chosen.fetch.iter().map(|w| w.id).collect::<Vec<_>>(), vec![nw]);
    assert_eq!(chosen.prepare.iter().map(|w| w.id).collect::<Vec<_>>(), vec![se]);
    assert_eq!(chosen.kept, vec![root, sw]);
    assert!(!chosen.complete);
}

#[test]
fn children_replace_a_node_all_at_once() {
    let (mut t, [sw, se, nw, ne], root) = quartered(Refine::Replace);
    t.set(sw, 0, Status::Ready);
    t.set(se, 0, Status::Ready);
    t.set(nw, 0, Status::Ready);
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    // One child to come: the parent is drawn whole until it has.
    assert_eq!(chosen.draws, vec![(root, 0, u64::MAX)]);
    assert_eq!(chosen.fetch, vec![Want { id: ne, level: 0, depth: 1 }]);
    // A child that cannot be had does not hold the others back.
    t.set(ne, 0, Status::Failed);
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.draws.iter().map(|d| d.0).collect::<Vec<_>>(), vec![sw, se, nw]);
    assert!(chosen.complete);
    // Nor does one out of sight: behind the camera.
    t.set(ne, 0, Status::Missing);
    t.nodes[ne].0.volume = sphere(1000.0, -3000.0, 1500.0);
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.draws.iter().map(|d| d.0).collect::<Vec<_>>(), vec![sw, se, nw]);
    assert!(chosen.fetch.is_empty());
}

#[test]
fn a_node_fine_enough_is_not_refined() {
    let (mut t, quarters, root) = quartered(Refine::Replace);
    // The camera is inside the root's sphere: a metre is 695 pixels.
    t.nodes[root].0.error = 0.0001;
    for q in quarters {
        t.set(q, 0, Status::Ready);
    }
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.draws, vec![(root, 0, u64::MAX)]);
    // A coarser threshold, as a shadow cascade may take, refines less.
    t.nodes[root].0.error = 0.003;
    assert_eq!(traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default()).draws.len(), 4);
    assert_eq!(traverse(&t, &camera().view(), 4.0, Limits::default()).draws.len(), 1);
}

#[test]
fn no_node_is_refined_past_the_most_draws() {
    let (mut t, quarters, _) = quartered(Refine::ReplaceEach);
    // Each quarter quartered again, all ready.
    for q in quarters {
        let below: Vec<usize> = (0..4).map(|_| t.add(node(t.nodes[q].0.volume, 0.0, Refine::ReplaceEach), &[])).collect();
        t.nodes[q].0.error = 10.0;
        t.nodes[q].1 = below.clone();
        t.set(q, 0, Status::Ready);
        for b in below {
            t.set(b, 0, Status::Ready);
        }
    }
    assert_eq!(traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default()).draws.len(), 16);
    // With room for 6: the first quarter's four, then the second's, after
    // which nothing more is refined.
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits { draws: 6, ..Limits::default() });
    assert_eq!(chosen.draws.len(), 4 + 4 + 1 + 1);
}

#[test]
fn what_is_wanted_is_asked_for_coarsest_first_and_ahead_of_need() {
    let (mut t, [sw, se, nw, ne], root) = quartered(Refine::ReplaceEach);
    t.set(root, 0, Status::Missing);
    // The root's whereabouts, and its children's, are known from their
    // addresses; their bounds are not.
    for (&id, east, north, radius) in [(&root, 0.0, 2000.0, 3000.0), (&sw, -1000.0, 1000.0, 1500.0), (&se, 1000.0, 1000.0, 1500.0), (&nw, -1000.0, 3000.0, 1500.0), (&ne, 1000.0, 3000.0, 1500.0)] {
        t.presumed.insert(id, sphere(east, north, radius).unwrap());
        t.nodes[id].0.volume = None;
    }
    t.set(se, 0, Status::Ready);
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    assert!(chosen.draws.is_empty());
    assert_eq!(chosen.fetch.iter().map(|w| (w.id, w.depth)).collect::<Vec<_>>(), vec![(root, 0), (sw, 1), (nw, 1), (ne, 1)]);
    assert_eq!(chosen.kept, vec![se]);
    // Asking ahead stops at the limit; what is wanted is asked for all
    // the same.
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits { ahead: 2, ..Limits::default() });
    assert_eq!(chosen.fetch.iter().map(|w| w.id).collect::<Vec<_>>(), vec![root, sw]);
}

/// A landmark of five levels, 0.1 m to 25.6 m, 1300 m long, `north` m
/// ahead.
fn landmark(t: &mut Test, north: f64) -> usize {
    let n = t.add(Node { volume: sphere(0.0, north, 1300.0), error: 0.0, thickness: 26.0, refine: Refine::Add, levels: 5 }, &[]);
    t.nodes[n].2 = vec![0.1, 0.4, 1.6, 6.4, 25.6];
    n
}

#[test]
fn a_landmarks_level_follows_its_distance_and_the_nearest_held_stands_in() {
    let mut t = Test::default();
    // 6.3 km ahead, 5 km to its nearest point: level 3 wanted.
    let l = landmark(&mut t, 6300.0);
    let cell = t.add(Node { volume: None, error: f64::INFINITY, thickness: 26.0, refine: Refine::Add, levels: 0 }, &[l]);
    t.roots = vec![cell];
    let view = camera().view();
    let chosen = traverse(&t, &view, FLAT_ENOUGH, Limits::default());
    // Nothing held: the level wanted, and the coarsest to draw at once.
    assert!(chosen.draws.is_empty());
    assert_eq!(chosen.fetch.iter().map(|w| w.level).collect::<Vec<_>>(), vec![3, 4]);
    assert!(!chosen.complete);
    // A finer and a coarser held: the coarser stands in.
    t.set(l, 1, Status::Ready);
    t.set(l, 4, Status::Ready);
    let chosen = traverse(&t, &view, FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.draws, vec![(l, 4, u64::MAX)]);
    assert_eq!(chosen.fetch.iter().map(|w| w.level).collect::<Vec<_>>(), vec![3]);
    t.set(l, 4, Status::Missing);
    assert_eq!(traverse(&t, &view, FLAT_ENOUGH, Limits::default()).draws, vec![(l, 1, u64::MAX)]);
    // The level wanted cannot be had: what there is is drawn, and the
    // picture is as complete as it can be.
    t.set(l, 3, Status::Failed);
    let chosen = traverse(&t, &view, FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.draws, vec![(l, 1, u64::MAX)]);
    assert!(chosen.fetch.is_empty() && chosen.complete);
}

#[test]
fn what_is_too_thin_to_see_is_passed_over_with_all_under_it() {
    let mut t = Test::default();
    // A deck 26 m wide is a sixteenth of a pixel 288 km away.
    let near = landmark(&mut t, 280_000.0 + 1300.0);
    let far = landmark(&mut t, 300_000.0);
    let farther = landmark(&mut t, 310_000.0);
    let cell = t.add(Node { volume: sphere(0.0, 305_000.0, 6300.0), error: f64::INFINITY, thickness: 26.0, refine: Refine::Add, levels: 0 }, &[far, farther]);
    let root = t.add(Node { volume: None, error: f64::INFINITY, thickness: 26.0, refine: Refine::Add, levels: 0 }, &[near, cell]);
    t.roots = vec![root];
    // From 100 m up the horizon is in the way: look from 5 km up.
    let mut eye = camera();
    eye.position = place(0.0, 0.0, 5000.0);
    let chosen = traverse(&t, &eye.view(), FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.fetch.iter().map(|w| w.id).collect::<Vec<_>>(), vec![near]);
    // The cell holding the two too far to see was not looked into.
    t.looked.set(0);
    traverse(&t, &eye.view(), FLAT_ENOUGH, Limits::default());
    assert_eq!(t.looked.get(), 3);
}

#[test]
fn a_shadow_cascade_keeps_a_caster_outside_the_picture() {
    let mut t = Test::default();
    // A 300 m tower 2 km east, square to the camera's view north; the sun
    // in the east 10 degrees up.
    let tower = t.add(Node { volume: Some(Volume::sphere(place(2000.0, 0.0, 150.0), 150.0)), error: 0.0, thickness: 10.0, refine: Refine::Add, levels: 1 }, &[]);
    t.nodes[tower].2 = vec![1.0];
    t.roots = vec![tower];
    t.set(tower, 0, Status::Ready);
    let eye = camera();
    assert!(traverse(&t, &eye.view(), FLAT_ENOUGH, Limits::default()).draws.is_empty());
    let up = origin().normalize();
    let east = DVec3::Z.cross(up).normalize();
    let elevation = 10f64.to_radians();
    let sun = east * elevation.cos() + up * elevation.sin();
    let x = DVec3::Z.cross(sun).normalize();
    let y = sun.cross(x);
    let sweep = Sweep { floor: -50.0, per_metre: 1.0 / elevation.sin() };
    let cascade = View { cull: Cull::cascade(eye.position, x, y, sun, 900.0, Some(sweep)), horizon: None, ..eye.view() };
    assert_eq!(traverse(&t, &cascade, FLAT_ENOUGH, Limits::default()).draws, vec![(tower, 0, u64::MAX)]);
    // Without the sweep, the cube alone: lost.
    let Cull::Planes { planes, .. } = cascade.cull.clone() else { unreachable!() };
    let cube = View { cull: Cull::Planes { planes, sweep: None }, ..cascade };
    assert!(traverse(&t, &cube, FLAT_ENOUGH, Limits::default()).draws.is_empty());
}

/// Ten thousand landmarks over a region 200 km square, in a tree of cells
/// four to a parent: what the traversal looks at grows with what is in
/// view, not with what there is.
fn region(at: DVec3) -> Test {
    /// The cell of the landmarks `x0..x1` by `y0..y1` of a grid 2 km apart.
    fn cell(t: &mut Test, at: DVec3, (x0, x1): (usize, usize), (y0, y1): (usize, usize)) -> usize {
        if x1 - x0 == 1 && y1 - y0 == 1 {
            let centre = place_at(at, (x0 as f64 - 50.0) * 2000.0, (y0 as f64 - 50.0) * 2000.0, 0.0);
            let n = t.add(Node { volume: Some(Volume::sphere(centre, 50.0)), error: 0.0, thickness: 20.0, refine: Refine::Add, levels: 3 }, &[]);
            t.nodes[n].2 = vec![0.1, 1.0, 10.0];
            for level in 0..3 {
                t.set(n, level, Status::Ready);
            }
            return n;
        }
        let (xm, ym) = ((x0 + x1).div_ceil(2), (y0 + y1).div_ceil(2));
        let mut children = Vec::new();
        for xs in [(x0, xm), (xm, x1)] {
            for ys in [(y0, ym), (ym, y1)] {
                if xs.0 < xs.1 && ys.0 < ys.1 {
                    children.push(cell(t, at, xs, ys));
                }
            }
        }
        let spheres: Vec<(DVec3, f64)> = children.iter().map(|&c| t.nodes[c].0.volume.map(|v| (v.centre, v.radius)).unwrap()).collect();
        let (c, r) = Volume::union_sphere(spheres.iter().copied());
        t.add(Node { volume: Some(Volume::sphere(c, r)), error: f64::INFINITY, thickness: 20.0, refine: Refine::Add, levels: 0 }, &children)
    }
    let mut t = Test::default();
    let root = cell(&mut t, at, (0, 100), (0, 100));
    t.roots = vec![root];
    t
}

#[test]
fn the_cost_follows_what_is_in_view_not_what_there_is() {
    // Over the Bay Area, across the antimeridian, at the north pole.
    for at in [origin(), geodesy::to_ecef(Geodetic::from_degrees(-16.5, 180.0, 0.0)), geodesy::to_ecef(Geodetic::from_degrees(90.0, 0.0, 0.0))] {
        let t = region(at);
        let leaves = t.nodes.iter().filter(|n| n.0.levels > 0).count();
        assert!(leaves >= 10_000, "{leaves}");
        let eye = camera_at(at);
        let chosen = traverse(&t, &eye.view(), FLAT_ENOUGH, Limits::default());
        let drawn = chosen.draws.len();
        // A 20 m thing is gone 230 km away, so all of the region ahead
        // in the picture's 85 degrees is drawn: about a quarter of it.
        assert!(drawn > 1000 && drawn < 4000, "{drawn}");
        let looked = t.looked.get();
        assert!(looked < 4 * drawn + 400, "{looked} looked at for {drawn} drawn");
        // Out of the region, a view of nothing is rejected at the root.
        let away = camera_at(geodesy::to_ecef(Geodetic::from_degrees(0.0, 0.0, 0.0)));
        if at.distance(away.position) > 1_000_000.0 {
            t.looked.set(0);
            assert!(traverse(&t, &away.view(), FLAT_ENOUGH, Limits::default()).draws.is_empty());
            assert_eq!(t.looked.get(), 1);
        }
    }
}

/// A warm view must not lose its detailed houses as an unloaded sibling
/// crosses a frustum plane. The coarse parent may have no houses at all.
#[test]
fn whole_sibling_readiness_survives_pan_reversal_and_return() {
    let (mut t, [sw, se, nw, ne], root) = quartered(Refine::ReplaceAll);
    for id in [sw, se, nw] { t.set(id, 0, Status::Ready); }
    let behind = sphere(1000.0, -3000.0, 500.0);
    let ahead = t.nodes[ne].0.volume;
    // It starts out of view. Still fetch it before showing its siblings.
    t.nodes[ne].0.volume = behind;
    let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
    assert_eq!(chosen.draws, vec![(root, 0, WHOLE)]);
    assert_eq!(chosen.fetch, vec![Want {id: ne, level: 0, depth: 1}]);
    for id in [root, sw, se, nw] { assert!(chosen.kept.contains(&id)); }
    t.set(ne, 0, Status::Ready);
    for volume in [behind, ahead, behind, ahead] {
        t.nodes[ne].0.volume = volume;
        let chosen = traverse(&t, &camera().view(), FLAT_ENOUGH, Limits::default());
        assert!(!chosen.draws.iter().any(|d| d.0 == root));
        for id in [sw, se, nw] { assert!(chosen.draws.iter().any(|d| d.0 == id)); }
        for id in [root, sw, se, nw, ne] { assert!(chosen.kept.contains(&id)); }
        assert!(chosen.fetch.is_empty());
        assert!(chosen.complete);
    }
}
