//! Landing gear that gives: which nodes let a wheel move up and down,
//! and how far to move them for a given compression.

use glam::{Vec2, Vec3};

use crate::{Articulation, Kind, Model, is_within, pose, triangles};

/// A node that lets a wheel move up and down, and the point that is the
/// bottom of that wheel when it hangs free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    /// Index into `Model::nodes`.
    pub node: usize,
    /// Index into the contact points the leg was found for.
    pub contact: usize,
    /// Height of the lowest point the node carries, in the model frame,
    /// with the node's input at -1, 0 and 1: hanging free, standing as
    /// drawn, and pushed up as far as it goes.
    pub lowest: [f32; 3],
}

impl Leg {
    /// The value of the node's input that lifts the wheel `compression` m
    /// from where it hangs. The travel either side of the drawn position
    /// is short enough to take as even.
    pub fn input(&self, compression: f32) -> f32 {
        let [hanging, drawn, pushed] = self.lowest;
        let bottom = hanging + compression.max(0.0);
        if bottom <= drawn {
            (bottom - hanging) / (drawn - hanging) - 1.0
        } else {
            ((bottom - drawn) / (pushed - drawn)).min(1.0)
        }
    }
}

/// How close the bottom of a hanging wheel must be to a contact point to
/// be that contact, m: in height, and along the ground. Along the ground
/// a tyre's lowest vertex is anywhere under its width.
const FIT: Vec2 = Vec2::new(0.02, 0.15);

/// Finds the legs among a model's nodes, given the points where a flight
/// model's gear springs start (model frame): a leg is a limited moving
/// node whose lowest point, with the node at its negative stop, is one of
/// those points. A flight model whose springs start where the wheels hang
/// thereby says which parts of the model its springs are.
pub fn legs(model: &Model, contacts: &[Vec3]) -> Vec<Leg> {
    let lowest = |node: usize, value: f32| {
        let placed = pose(model, None, |_| true, |i, _| if i == node { value } else { 0.0 });
        (0..model.nodes.len())
            .filter(|&i| is_within(model, i, node))
            .flat_map(|i| triangles(model, i).flatten().map(move |p| (i, p)))
            .map(|(i, p)| placed[i].transform_point3(p))
            .min_by(|a, b| a.y.total_cmp(&b.y))
    };
    let limited = |a: &Articulation| a.kind != Kind::Spin && a.min < 0.0 && a.max > 0.0;
    model
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.articulation.as_ref().is_some_and(limited))
        .filter_map(|(node, _)| {
            let hanging = lowest(node, -1.0)?;
            let contact = contacts.iter().position(|&point| {
                let apart = point - hanging;
                apart.y.abs() < FIT.x && Vec2::new(apart.x, apart.z).length() < FIT.y
            })?;
            let lowest = [hanging.y, lowest(node, 0.0)?.y, lowest(node, 1.0)?.y];
            (lowest[0] < lowest[1] && lowest[1] < lowest[2]).then_some(Leg { node, contact, lowest })
        })
        .collect()
}
