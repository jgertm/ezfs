//! What of an aircraft's model goes with each part that breaks off
//! (`sim::damage`). A node of the model is a part or belongs to one, by its
//! name (`assets/aircraft/README.md`). Where a part is only some of a node,
//! the model is cut in two there as it is read (`breakable`): the aircraft
//! is still one draw, broken or not.

use model::Model;
use sim::{Aircraft, Part};

/// What a node cut off another is called: that node's name and this.
const TIP: &str = ":tip";
const LEFT: &str = ":left";
const RIGHT: &str = ":right";

/// The model with a node for each part that can go by itself: the wing tips,
/// and the halves of what is on both sides.
pub fn breakable(mut model: Model, ac: &Aircraft) -> Model {
    let inner = |part: Part| ac.strips.iter().filter(move |s| s.part == part).map(|s| s.horseshoe.a.y.abs().min(s.horseshoe.b.y.abs())).fold(f64::INFINITY, f64::min) as f32;
    for node in 0..model.nodes.len() {
        let name = model.nodes[node].name.clone();
        if name == "stabilizer" || name == "elevator" || model.nodes[node].armament.as_ref().is_some_and(|id| in_wings(ac, id)) {
            model::cut(&mut model, node, 0.0, -1.0, format!("{name}{LEFT}"));
            model::cut(&mut model, node, 0.0, 1.0, format!("{name}{RIGHT}"));
        } else if ["wing", "aileron", "flap", "spoiler", "flight_spoiler", "ground_spoiler", "slat"].iter().any(|n| name.starts_with(n)) {
            let (tip, beyond) = if name.ends_with("_left") { (-inner(Part::LeftTip), -1.0) } else { (inner(Part::RightTip), 1.0) };
            if tip.is_finite() {
                model::cut(&mut model, node, tip, beyond, format!("{name}{TIP}"));
            }
        }
    }
    model
}

/// Whether an armament's guns are out in the wings, not in a pod below the
/// fuselage.
fn in_wings(ac: &Aircraft, armament: &str) -> bool {
    ac.description.armaments.iter().filter(|a| a.id == armament).filter_map(|a| a.guns.as_ref()).any(|g| g.muzzles.iter().any(|m| m.y != 0.0))
}

/// The parts whose loss takes each node of a `breakable` model along, with
/// all below it. None for what stays: the fuselage and what is fixed to it.
pub fn parts(model: &Model) -> Vec<Vec<Part>> {
    let placed = model::rest(model);
    let part = |node: usize| {
        let n = &model.nodes[node];
        let name = n.name.as_str();
        let side = |left: Part, right: Part| {
            let mut named = name.split(['_', ':']);
            let is_left = named.clone().any(|w| w == "left") || (!named.any(|w| w == "right") && placed[node].w_axis.x < 0.0);
            vec![if is_left { left } else { right }]
        };
        let own = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
        match name {
            _ if name.ends_with(TIP) => side(Part::LeftTip, Part::RightTip),
            _ if name.contains(':') && own(&["stabilizer", "elevator"]) => side(Part::LeftTail, Part::RightTail),
            // The guns are in the wings.
            _ if name.contains(':') => side(Part::LeftWing, Part::RightWing),
            _ if own(&["horizontal_tail", "stabilizer_"]) => side(Part::LeftTail, Part::RightTail),
            // Whole, it is on both sides. What is on one side, its tabs
            // too, goes with that side's tailplane.
            "elevator" => vec![Part::Elevator],
            _ if own(&["elevator"]) => [vec![Part::Elevator], side(Part::LeftTail, Part::RightTail)].concat(),
            // The engines, the slats and the radiators hang on the wings.
            _ if own(&["wing", "slat", "radiator", "krueger", "reverser", "fan"]) => side(Part::LeftWing, Part::RightWing),
            _ if own(&["aileron", "spoiler", "flight_spoiler", "ground_spoiler"]) => side(Part::LeftAileron, Part::RightAileron),
            _ if own(&["flap"]) => side(Part::LeftFlap, Part::RightFlap),
            "fin" => vec![Part::Fin],
            _ if own(&["rudder"]) => vec![Part::Rudder],
            "propeller" => vec![Part::Propeller],
            _ if own(&["main_rotor"]) => vec![Part::MainRotor],
            "tail_rotor" => vec![Part::TailRotor],
            _ if own(&["skid"]) => side(Part::LeftGear, Part::RightGear),
            // Its fairings about both legs' feet stay on the fuselage.
            "main_gear_foot_fairings" => Vec::new(),
            _ if own(&["main_gear", "main_brace", "main_door"]) => side(Part::LeftGear, Part::RightGear),
            _ if own(&["nose_gear", "nose_strut", "nose_brace", "nose_door", "tail_gear"]) => vec![Part::CentreGear],
            _ => Vec::new(),
        }
    };
    (0..model.nodes.len()).map(part).collect()
}
