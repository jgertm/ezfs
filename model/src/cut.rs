//! Cuts a node of a model in two, each with a lid over the cut: for an
//! aircraft that can lose a part which its model has in one mesh with
//! another.

use glam::Vec3;

use crate::{Mesh, Model, Node, Primitive, pose};

/// A corner: its place and its normal.
type Corner = (Vec3, Vec3);

/// Moves the triangles of node `node` that are beyond a plane into a new
/// node on it, `named`. The plane is square to the model's x axis, at `at`
/// m, with the model at rest; `beyond` is 1.0 for the side of greater x and
/// -1.0 for the other. The new node, or None where nothing is beyond.
pub fn cut(model: &mut Model, node: usize, at: f32, beyond: f32, named: String) -> Option<usize> {
    // An armament is a point where it is not carried.
    let to_model = pose(model, model.nodes[node].armament.as_deref(), |_| true, |_, _| 0.0)[node];
    let mesh = model.nodes[node].mesh?;
    let away = to_model.inverse().transform_vector3(Vec3::X * beyond).normalize();
    let off = |p: Vec3| {
        let off = (to_model.transform_point3(p).x - at) * beyond;
        // A corner made by a cut here before is on the plane.
        if off.abs() < 1e-4 { 0.0 } else { off }
    };
    let (mut kept, mut gone, mut edges) = (Vec::new(), Vec::new(), Vec::new());
    for p in &model.meshes[mesh].primitives {
        let (mut here, mut there) = (Vec::new(), Vec::new());
        for t in p.indices.chunks_exact(3) {
            let corners: [Corner; 3] = [0, 1, 2].map(|i| (p.positions[t[i] as usize], p.normals[t[i] as usize]));
            let side = corners.map(|(p, _)| off(p));
            if side.iter().all(|&s| s <= 0.0) {
                here.extend(corners);
                // Its edge along the cut, if it ends there.
                let along = (0..3).find(|&i| side[i] == 0.0 && side[(i + 1) % 3] == 0.0 && side[(i + 2) % 3] < 0.0);
                edges.extend(along.map(|i| ([corners[i].0, corners[(i + 1) % 3].0], p.material)));
            } else if side.iter().all(|&s| s >= 0.0) {
                there.extend(corners);
            } else {
                let (near, edge) = clipped(&corners, side);
                here.extend(fan(&near));
                there.extend(fan(&clipped(&corners, side.map(|s| -s)).0));
                edges.extend(edge.map(|edge| (edge, p.material)));
            }
        }
        kept.push((here, p.material));
        gone.push((there, p.material));
    }
    if gone.iter().all(|(corners, _)| corners.is_empty()) {
        return None;
    }
    // The lid: from the middle of the cut to each of its edges.
    if let Some(&(_, material)) = edges.first() {
        let middle = edges.iter().map(|([a, b], _)| (*a + *b) / 2.0).sum::<Vec3>() / edges.len() as f32;
        let lid = |out: Vec3, turned: bool| {
            let corners = edges.iter().flat_map(move |&([a, b], _)| if turned { [a, b, middle] } else { [b, a, middle] });
            corners.map(move |p| (p, out)).collect::<Vec<Corner>>()
        };
        kept.push((lid(away, false), material));
        gone.push((lid(-away, true), material));
    }
    model.meshes[mesh] = made(kept);
    model.meshes.push(made(gone));
    model.nodes.push(Node { name: named, parent: Some(node), translation: Vec3::ZERO, articulation: None, armament: None, outside_only: false, mesh: Some(model.meshes.len() - 1) });
    Some(model.nodes.len() - 1)
}

fn made(parts: Vec<(Vec<Corner>, usize)>) -> Mesh {
    let primitives = parts.into_iter().filter(|(corners, _)| !corners.is_empty()).map(|(corners, material)| {
        let indices = (0..corners.len() as u32).collect();
        let (positions, normals) = corners.into_iter().unzip();
        Primitive { positions, normals, indices, material }
    });
    Mesh { primitives: primitives.collect() }
}

/// What of a triangle is where `side` is negative, and its edge along the
/// cut, the way round the triangle goes.
fn clipped(corners: &[Corner; 3], side: [f32; 3]) -> (Vec<Corner>, Option<[Vec3; 2]>) {
    let (mut out, mut crossed) = (Vec::new(), Vec::new());
    for i in 0..3 {
        let j = (i + 1) % 3;
        if side[i] <= 0.0 {
            out.push(corners[i]);
        }
        if side[i] * side[j] < 0.0 {
            // From the same end for both triangles of an edge, so that they
            // meet to the bit.
            let (a, b) = if corners[i].0.to_array() < corners[j].0.to_array() { (i, j) } else { (j, i) };
            let t = side[a] / (side[a] - side[b]);
            let new = (corners[a].0.lerp(corners[b].0, t), corners[a].1.lerp(corners[b].1, t).normalize_or(corners[a].1));
            crossed.push((new.0, side[i] < 0.0));
            out.push(new);
        } else if side[i] == 0.0 {
            crossed.push((corners[i].0, side[(i + 2) % 3] < 0.0));
        }
    }
    let leaves = crossed.iter().find(|c| c.1).map(|c| c.0);
    let enters = crossed.iter().find(|c| !c.1).map(|c| c.0);
    (out, leaves.zip(enters).map(|(a, b)| [a, b]))
}

fn fan(corners: &[Corner]) -> Vec<Corner> {
    (2..corners.len()).flat_map(|i| [corners[0], corners[i - 1], corners[i]]).collect()
}
