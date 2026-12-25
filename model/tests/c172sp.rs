//! The loader against the Cessna 172S as the asset build writes it: the
//! parts are there, they move the way the aircraft's do, and the boxes
//! that stand in for its shape fit it.

use glam::{Mat4, Vec3};
use model::{Articulation, Model, pose, rest, triangles};

fn cessna() -> Model {
    // Bazel runs tests among their data files.
    let file = std::fs::read("assets/aircraft/c172sp/c172sp.glb").unwrap();
    model::load(&file).unwrap()
}

/// Every corner of a node's own triangles, in the model frame.
fn corners(model: &Model, placed: &[Mat4], name: &str) -> Vec<Vec3> {
    let node = model.node(name).unwrap_or_else(|| panic!("no node {name}"));
    triangles(model, node)
        .flatten()
        .map(|p| placed[node].transform_point3(p))
        .collect()
}

/// The corner of a node furthest along `direction`.
fn extreme(model: &Model, placed: &[Mat4], name: &str, direction: Vec3) -> Vec3 {
    corners(model, placed, name)
        .into_iter()
        .max_by(|a, b| a.dot(direction).total_cmp(&b.dot(direction)))
        .unwrap()
}

/// The pose with one input set and the rest at zero.
fn with(model: &Model, control: &str, value: f32) -> Vec<Mat4> {
    pose(model, None, |_| true, |_, a: &Articulation| if a.control == control { value } else { 0.0 })
}

const AFT: Vec3 = Vec3::Z;
const UP: Vec3 = Vec3::Y;
const RIGHT: Vec3 = Vec3::X;

#[test]
fn has_the_parts_of_a_172() {
    let model = cessna();
    for name in [
        "fuselage", "wing_left", "wing_right", "aileron_left", "aileron_right", "flap_left",
        "flap_right", "stabilizer", "elevator", "elevator_tab", "fin", "rudder", "propeller",
        "nose_wheel", "main_wheel_left", "main_wheel_right",
    ] {
        assert!(model.node(name).is_some(), "no {name}");
    }
    assert_eq!(model.nodes[0].name, "c172sp");
    for (index, node) in model.nodes.iter().enumerate() {
        assert!(node.parent.is_none_or(|p| p < index), "{} comes before its parent", node.name);
    }
    let tab = &model.nodes[model.node("elevator_tab").unwrap()];
    assert_eq!(tab.parent, model.node("elevator"));

    assert!((10_000..40_000).contains(&model.triangle_count()), "{} triangles", model.triangle_count());
    for mesh in &model.meshes {
        for primitive in &mesh.primitives {
            assert!(primitive.normals.iter().all(|n| (n.length() - 1.0).abs() < 1e-3));
        }
    }
}

#[test]
fn says_where_things_are() {
    let model = cessna();
    let aircraft = &model.aircraft;
    assert_eq!(aircraft.icao_type, "C172");
    // Fuselage station 44 in, on the centreline, at waterline 0.
    assert!((aircraft.reference_cg - Vec3::new(0.0, 0.0, 1.1176)).length() < 1e-5);
    assert!((aircraft.reference_weight_kg - 1156.66).abs() < 0.01);
    // The pilot sits left of the centreline, behind the firewall, under the roof.
    let eye = aircraft.pilot_eye;
    let roof = extreme(&model, &rest(&model), "fuselage", UP);
    assert!(eye.x < -0.1 && eye.z > 0.5 && eye.y < roof.y - 0.1, "eye at {eye}");

    // The wheels stand on the ground as drawn.
    let placed = rest(&model);
    for wheel in ["nose_wheel", "main_wheel_left", "main_wheel_right"] {
        let lowest = corners(&model, &placed, wheel).into_iter().map(|p| aircraft.height_above_ground(p)).fold(f32::MAX, f32::min);
        assert!(lowest.abs() < 0.005, "{wheel} is {lowest} m above the ground");
    }
}

#[test]
fn has_flat_single_sided_materials() {
    let model = cessna();
    let named = |name: &str| model.materials.iter().find(|m| m.name == name).unwrap();
    assert_eq!(named("aluminium").metallic, 1.0);
    assert_eq!(named("paint_white").metallic, 0.0);
    assert!((named("paint_white").roughness - 0.45).abs() < 1e-6);
    assert!((named("paint_accent").base_color[2] - 0.35).abs() < 1e-6);
    assert!(model.materials.iter().all(|m| !m.double_sided));
}

#[test]
fn ailerons_move_opposite_ways_and_further_up_than_down() {
    let model = cessna();
    let (still, rolled) = (rest(&model), with(&model, "aileron", 1.0));
    let rise = |name: &str| {
        extreme(&model, &rolled, name, AFT).y - extreme(&model, &still, name, AFT).y
    };
    // Rolling right: the right aileron goes up 20 degrees, the left down 15.
    let (right, left) = (rise("aileron_right"), rise("aileron_left"));
    assert!(right > 0.03 && left < -0.03, "right {right}, left {left}");
    let ratio = right / -left;
    let expected = 20f32.to_radians().sin() / 15f32.to_radians().sin();
    assert!((ratio - expected).abs() < 0.1, "up/down ratio {ratio}, expected {expected}");
    // A control past its stop goes no further.
    let forced = with(&model, "aileron", 3.0);
    assert_eq!(extreme(&model, &forced, "aileron_right", AFT), extreme(&model, &rolled, "aileron_right", AFT));
}

#[test]
fn tail_surfaces_follow_the_simulations_signs() {
    let model = cessna();
    let still = rest(&model);
    let moved = |control: &str, name: &str| {
        let placed = with(&model, control, 1.0);
        extreme(&model, &placed, name, AFT) - extreme(&model, &still, name, AFT)
    };
    // Positive elevator is trailing edge down, and carries its tab along.
    assert!(moved("elevator", "elevator").y < -0.05);
    assert!(moved("elevator", "elevator_tab").y < -0.05);
    assert!(moved("elevator_trim", "elevator_tab").y < -0.01);
    assert_eq!(moved("elevator_trim", "elevator"), Vec3::ZERO);
    // Positive rudder is trailing edge left.
    assert!(moved("rudder", "rudder").x < -0.05);
    // Flaps only go down.
    assert!(moved("flap", "flap_left").y < -0.1);
    let retracted = with(&model, "flap", -1.0);
    assert_eq!(extreme(&model, &retracted, "flap_left", AFT), extreme(&model, &still, "flap_left", AFT));
}

#[test]
fn propeller_turns_clockwise_seen_from_the_cockpit() {
    let model = cessna();
    let top = extreme(&model, &rest(&model), "propeller", UP);
    let eighth = with(&model, "propeller", std::f32::consts::FRAC_PI_4);
    let node = model.node("propeller").unwrap();
    // The tip that was on top, an eighth of a turn later, is up and to
    // the right.
    let hub = rest(&model)[node].transform_point3(Vec3::ZERO);
    let turned = (eighth[node] * rest(&model)[node].inverse()).transform_point3(top) - hub;
    assert!(turned.dot(RIGHT) > 0.5 && turned.dot(UP) > 0.5, "tip went to {turned}");
    // A spin has no stops.
    let twice = with(&model, "propeller", 2.0 * std::f32::consts::TAU);
    let back = (twice[node] * rest(&model)[node].inverse()).transform_point3(top);
    assert!((back - top).length() < 1e-3);
}

#[test]
fn nose_wheel_steers_and_the_gear_extends() {
    let model = cessna();
    let still = rest(&model);
    let steered = with(&model, "nose_wheel_steering", 1.0);
    let wheel = model.node("nose_wheel").unwrap();
    let front = extreme(&model, &still, "nose_wheel", -AFT);
    let turned = (steered[wheel] * still[wheel].inverse()).transform_point3(front);
    assert!(turned.x > front.x + 0.05, "the front of the wheel went from {front} to {turned}");
    // With no weight on it the gear hangs lower.
    for (control, wheel) in [("nose_strut", "nose_wheel"), ("main_gear_flex", "main_wheel_left")] {
        let extended = with(&model, control, -1.0);
        let drop = extreme(&model, &still, wheel, -UP).y - extreme(&model, &extended, wheel, -UP).y;
        assert!((0.02..0.1).contains(&drop), "{wheel} drops {drop} m");
    }
}

#[test]
fn a_box_holds_the_shape() {
    let model = cessna();
    let placed = rest(&model);
    let (low, high) = model::bounds(&model).unwrap();
    for point in model.nodes.iter().flat_map(|node| corners(&model, &placed, &node.name)) {
        assert!(point.cmpge(low).all() && point.cmple(high).all(), "{point} is outside {low} to {high}");
    }
    // The span and the length are both there; the published length, 8.28
    // m, is that of the aircraft standing nose up, 0.14 m more.
    let size = high - low;
    assert!((size.x - 11.0).abs() < 0.1 && (size.z - 8.14).abs() < 0.1, "{size}");
}

#[test]
fn reaches_from_its_centre_of_gravity_to_its_extremities() {
    // Half the published span with strobes, 433 in, and the whole
    // length, 326 in: the sphere about the centre of gravity holds the
    // wing tips and is smaller than the aircraft is long.
    let model = cessna();
    let reach = model::reach(&model, model.aircraft.reference_cg);
    assert!((0.5 * 433.0 * 0.0254..326.0 * 0.0254).contains(&reach), "reach {reach} m");
}

/// A wing cut in two is the wing: nothing is lost or moved, and each half
/// is closed.
#[test]
fn a_cut_node_is_two_closed_halves() {
    let whole = cessna();
    let mut cut = whole.clone();
    let wing = whole.node("wing_right").unwrap();
    let tip = model::cut(&mut cut, wing, 4.5, 1.0, "tip".into()).unwrap();
    assert_eq!(model::cut(&mut cut, wing, 4.5, 1.0, "tip".into()), None, "nothing is left to cut");
    // An armament, which the model at rest does not carry, is cut as well.
    let mut armed = whole.clone();
    armed.nodes[wing].armament = Some("guns".into());
    assert!(model::cut(&mut armed, wing, 4.5, 1.0, "tip".into()).is_some());
    let placed = rest(&cut);
    let x = |node: usize| triangles(&cut, node).flatten().map(|p| placed[node].transform_point3(p).x).collect::<Vec<_>>();
    assert!(x(wing).iter().all(|&x| x < 4.5 + 1e-4) && x(tip).iter().all(|&x| x > 4.5 - 1e-4));
    // The volume by the divergence theorem, which a hole would spoil: the
    // two halves' lids cancel.
    let volume = |model: &Model, node: usize, about: Vec3| triangles(model, node).map(|[a, b, c]| (a - about).dot((b - about).cross(c - about)) / 6.0).sum::<f32>();
    for about in [Vec3::ZERO, Vec3::new(9.0, -4.0, 5.0)] {
        let (all, inner, outer) = (volume(&whole, wing, about), volume(&cut, wing, about), volume(&cut, tip, about));
        println!("{all} m3 is {inner} and {outer}");
        assert!((all - inner - outer).abs() < 0.002 * all.abs() && outer > 0.0, "{all}: {inner} and {outer}");
    }
}
