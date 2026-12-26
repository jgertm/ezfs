//! Aircraft models as plain data: reads the glTF binary that the asset
//! build writes (`assets/aircraft/README.md` is the contract) and poses
//! its moving parts. No graphics and no simulation here.
//!
//! Everything is in the model frame: x right, y up, z aft, origin at the
//! manufacturer's datum, metres and radians.

mod cut;
mod legs;
mod rotor;

use std::collections::BTreeMap;

use glam::{Mat4, Vec3};
use serde::Deserialize;

pub use cut::cut;
pub use legs::{Leg, legs};
pub use rotor::{BANDS, Band, Rotor, is_blade, rotors};

#[derive(Clone, Debug)]
pub struct Model {
    /// The root node's `aircraft` record.
    pub aircraft: Record,
    /// Every node, parents before their children.
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    /// Its rotors, measured once when the model is read (`rotors`).
    pub rotors: Vec<Rotor>,
}

/// What a loader needs besides geometry.
#[derive(Clone, Debug, Deserialize)]
pub struct Record {
    pub name: String,
    pub icao_type: String,
    /// The centre of gravity the flight model is written about.
    pub reference_cg: Vec3,
    pub reference_weight_kg: f32,
    /// Height of the ground under the model origin with the aircraft
    /// standing normally.
    pub ground_y: f32,
    /// The attitude it stands at, rad, nose up: the ground rises aft by
    /// this angle in the model frame. Zero for ground parallel to the
    /// waterlines.
    #[serde(default)]
    pub ground_pitch: f32,
    /// Where the pilot's eyes are.
    pub pilot_eye: Vec3,
    /// How far below the nose the pilot looks at rest, rad: enough to see a
    /// panel that is low. Zero along the nose.
    #[serde(default)]
    pub pilot_gaze: f32,
    /// The inputs the moving parts respond to, by name.
    pub controls: BTreeMap<String, Control>,
    /// The aircraft's own lights.
    #[serde(default)]
    pub lights: Vec<Light>,
}

/// One of an aircraft's own lights: what it is, where it is and which
/// way its axis points in the model frame, and which switch works it.
#[derive(Clone, Debug, Deserialize)]
pub struct Light {
    pub fixture: lights::Fixture,
    pub position: Vec3,
    pub axis: Vec3,
    /// `exterior` (position and anticollision lights) or `landing`
    /// (landing and taxi lights).
    pub switch: String,
    pub source: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Control {
    /// What a positive value means, in words.
    pub positive: String,
    /// The values the input takes. Absent for an angle that runs freely.
    pub range: Option<[f32; 2]>,
    /// `rad` for an angle that runs freely.
    pub unit: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    /// Index into `Model::nodes`; always smaller than the node's own.
    pub parent: Option<usize>,
    /// Of the node's origin, its pivot, from its parent's.
    pub translation: Vec3,
    pub articulation: Option<Articulation>,
    /// The armament it is part of (`sim::armament`): not there with
    /// another (`pose`).
    pub armament: Option<String>,
    /// Whether the cockpit view leaves it out: the posts, the roof and
    /// their lining. It is drawn from outside, and it always casts a shadow.
    pub outside_only: bool,
    /// Index into `Model::meshes`.
    pub mesh: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Rotation about the axis through the node's origin, within limits.
    Hinge,
    /// Translation along the axis, within limits.
    Slide,
    /// Rotation without limit.
    Spin,
}

/// How a node moves.
#[derive(Clone, Debug, Deserialize)]
pub struct Articulation {
    pub kind: Kind,
    /// Unit vector. Rotations follow the right-hand rule.
    pub axis: Vec3,
    /// Limits, rad or m; `min` is negative or zero. Zero for a spin.
    #[serde(default)]
    pub min: f32,
    #[serde(default)]
    pub max: f32,
    /// The input that drives the node, a key of `Record::controls`.
    pub control: String,
    /// +1 or -1: how the control's sign maps to this node's.
    pub sense: f32,
}

impl Articulation {
    /// The node's displacement, rad or m, for a value of its control. The
    /// control times `sense` is the node's own command: 1 runs to `max`,
    /// -1 to `min`, and no further either way, so unequal travels come
    /// out right. A spin takes its angle as it is.
    pub fn displacement(&self, control: f32) -> f32 {
        let command = control * self.sense;
        match self.kind {
            Kind::Spin => command,
            Kind::Hinge | Kind::Slide => {
                let command = command.clamp(-1.0, 1.0);
                if command >= 0.0 { command * self.max } else { -command * self.min }
            }
        }
    }

    /// The node's motion, in its own axes, for a value of its control.
    pub fn motion(&self, control: f32) -> Mat4 {
        let displacement = self.displacement(control);
        match self.kind {
            Kind::Slide => Mat4::from_translation(self.axis * displacement),
            Kind::Hinge | Kind::Spin => Mat4::from_axis_angle(self.axis, displacement),
        }
    }
}

/// The triangles of one node, relative to its origin.
#[derive(Clone, Debug)]
pub struct Mesh {
    pub primitives: Vec<Primitive>,
}

/// Triangles that share a material.
#[derive(Clone, Debug)]
pub struct Primitive {
    pub positions: Vec<Vec3>,
    /// Unit vectors, one per position.
    pub normals: Vec<Vec3>,
    /// Three per triangle, counter-clockwise seen from outside.
    pub indices: Vec<u32>,
    /// Index into `Model::materials`.
    pub material: usize,
}

/// A flat material: the same everywhere on the surface.
#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    /// Linear RGB and opacity.
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Whether the surface is meant to be seen from behind as well.
    pub double_sided: bool,
}

/// What nodes carry in `extras`.
#[derive(Default, Deserialize)]
struct Extras {
    aircraft: Option<Record>,
    articulation: Option<Articulation>,
    armament: Option<String>,
    #[serde(default)]
    outside_only: bool,
}

fn extras(node: &gltf::Node) -> Result<Extras, String> {
    match node.extras() {
        Some(raw) => serde_json::from_str(raw.get())
            .map_err(|e| format!("node {:?}: {e}", node.name().unwrap_or(""))),
        None => Ok(Extras::default()),
    }
}

/// Adds a node and everything below it, depth first, so that parents come
/// before their children. Returns the `aircraft` records found.
fn visit(node: &gltf::Node, parent: Option<usize>, nodes: &mut Vec<Node>) -> Result<Vec<Record>, String> {
    let name = node.name().ok_or("a node has no name")?.to_string();
    let (translation, rotation, scale) = node.transform().decomposed();
    let turned = rotation.iter().zip([0.0, 0.0, 0.0, 1.0]).any(|(a, b)| (a - b).abs() > 1e-6);
    let scaled = scale.iter().any(|s| (s - 1.0).abs() > 1e-6);
    if turned || scaled {
        return Err(format!("node {name:?} is rotated or scaled; nodes carry translations only"));
    }
    let extras = extras(node)?;
    let index = nodes.len();
    nodes.push(Node {
        name,
        parent,
        translation: Vec3::from(translation),
        articulation: extras.articulation,
        armament: extras.armament,
        outside_only: extras.outside_only,
        mesh: node.mesh().map(|mesh| mesh.index()),
    });
    node.children().try_fold(Vec::from_iter(extras.aircraft), |mut records, child| {
        records.extend(visit(&child, Some(index), nodes)?);
        Ok(records)
    })
}

fn primitive(primitive: &gltf::Primitive, blob: &[u8], mesh: &str) -> Result<Primitive, String> {
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        return Err(format!("mesh {mesh:?} is not made of triangles"));
    }
    // The one buffer of a binary file is its binary chunk.
    let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(blob));
    let positions: Vec<Vec3> = reader
        .read_positions()
        .ok_or(format!("mesh {mesh:?} has no positions"))?
        .map(Vec3::from)
        .collect();
    let normals: Vec<Vec3> = reader
        .read_normals()
        .ok_or(format!("mesh {mesh:?} has no normals"))?
        .map(Vec3::from)
        .collect();
    let indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..positions.len() as u32).collect(),
    };
    if normals.len() != positions.len()
        || indices.len() % 3 != 0
        || indices.iter().any(|&i| i as usize >= positions.len())
    {
        return Err(format!("mesh {mesh:?} is malformed"));
    }
    Ok(Primitive {
        positions,
        normals,
        indices,
        material: primitive
            .material()
            .index()
            .ok_or(format!("mesh {mesh:?} has a primitive without a material"))?,
    })
}

/// Reads a glTF binary (`.glb`).
pub fn load(glb: &[u8]) -> Result<Model, String> {
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice(glb).map_err(|e| e.to_string())?;
    let blob = blob.ok_or("the file has no binary chunk")?;
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or("the file has no scene")?;

    let mut nodes = Vec::new();
    let mut records = Vec::new();
    for root in scene.nodes() {
        records.extend(visit(&root, None, &mut nodes)?);
    }
    let roots = nodes.iter().filter(|node| node.parent.is_none()).count();
    let aircraft = match (roots, records.len()) {
        (1, 1) => records.remove(0),
        _ => return Err("expected one root node, carrying the only `aircraft` record".into()),
    };
    for node in &nodes {
        if let Some(a) = &node.articulation {
            if !aircraft.controls.contains_key(&a.control) {
                return Err(format!("node {:?} is driven by an unknown control {:?}", node.name, a.control));
            }
        }
    }

    let meshes = document
        .meshes()
        .map(|mesh| {
            let name = mesh.name().unwrap_or("");
            mesh.primitives()
                .map(|p| primitive(&p, &blob, name))
                .collect::<Result<_, _>>()
                .map(|primitives| Mesh { primitives })
        })
        .collect::<Result<_, String>>()?;
    let materials = document
        .materials()
        .map(|material| {
            let pbr = material.pbr_metallic_roughness();
            Material {
                name: material.name().unwrap_or("").to_string(),
                base_color: pbr.base_color_factor(),
                metallic: pbr.metallic_factor(),
                roughness: pbr.roughness_factor(),
                double_sided: material.double_sided(),
            }
        })
        .collect();
    let mut model = Model { aircraft, nodes, meshes, materials, rotors: Vec::new() };
    model.rotors = rotor::measured(&model);
    Ok(model)
}

/// Where every node is, as the transform from the node's own axes to the
/// model frame, with each moving node displaced by `control(index,
/// articulation)`: the value of the input that drives it. Nodes that
/// share an input usually get the same value, but need not: wheels of
/// different sizes share `wheel` and turn through different angles.
///
/// The parts of an armament other than `armament`, and the nodes that are
/// not `there`, shrink to a point with all below them, so they cover
/// nothing: what is carried and what has broken off changes no draw.
pub fn pose(model: &Model, armament: Option<&str>, there: impl Fn(usize) -> bool, control: impl Fn(usize, &Articulation) -> f32) -> Vec<Mat4> {
    model.nodes.iter().enumerate().fold(Vec::new(), |mut placed: Vec<Mat4>, (index, node)| {
        let parent = node.parent.map_or(Mat4::IDENTITY, |p| placed[p]);
        let motion = node
            .articulation
            .as_ref()
            .map_or(Mat4::IDENTITY, |a| a.motion(control(index, a)));
        let there = there(index) && (node.armament.is_none() || node.armament.as_deref() == armament);
        let size = if there { Mat4::IDENTITY } else { Mat4::from_scale(Vec3::ZERO) };
        placed.push(parent * Mat4::from_translation(node.translation) * motion * size);
        placed
    })
}

/// The pose with every control at zero and no armament: the model as it
/// was drawn.
pub fn rest(model: &Model) -> Vec<Mat4> {
    pose(model, None, |_| true, |_, _| 0.0)
}

/// How far the model as it was drawn reaches from `point` (model frame):
/// the radius of the smallest sphere about the point that holds every
/// corner of every mesh, m. A measure of the aircraft's size that grows
/// with it whatever its shape, from wing tip, nose or tail.
pub fn reach(model: &Model, point: Vec3) -> f32 {
    let placed = rest(model);
    (0..model.nodes.len())
        .flat_map(|node| triangles(model, node).flatten().map(move |p| (node, p)))
        .map(|(node, p)| placed[node].transform_point3(p).distance(point))
        .fold(0.0, f32::max)
}

/// The lowest and the highest corner of the box, along the model's axes,
/// that holds the model as it was drawn, without the parts of any armament.
/// None for a model that has no triangles.
pub fn bounds(model: &Model) -> Option<(Vec3, Vec3)> {
    let placed = rest(model);
    (0..model.nodes.len())
        .filter(|&node| model.nodes[node].armament.is_none())
        .flat_map(|node| triangles(model, node).flatten().map(move |p| (node, p)))
        .map(|(node, p)| placed[node].transform_point3(p))
        .fold(None, |held, p| Some(held.map_or((p, p), |(low, high): (Vec3, Vec3)| (low.min(p), high.max(p)))))
}

/// The corners of every triangle of a node's own mesh, in the node's axes.
pub fn triangles(model: &Model, node: usize) -> impl Iterator<Item = [Vec3; 3]> + '_ {
    model.nodes[node]
        .mesh
        .into_iter()
        .flat_map(|mesh| &model.meshes[mesh].primitives)
        .flat_map(|p| p.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|i| p.positions[t[i] as usize])))
}

/// Whether `node` is `ancestor` or below it.
pub fn is_within(model: &Model, node: usize, ancestor: usize) -> bool {
    node == ancestor || model.nodes[node].parent.is_some_and(|p| is_within(model, p, ancestor))
}

impl Model {
    /// The index of the node with this name.
    pub fn node(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.name == name)
    }

    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().flat_map(|m| &m.primitives).map(|p| p.indices.len() / 3).sum()
    }
}

impl Record {
    /// How far a point of the model frame is above the ground it stands
    /// on, measured square to the ground.
    pub fn height_above_ground(&self, point: Vec3) -> f32 {
        (point.y - (self.ground_y + point.z * self.ground_pitch.tan())) * self.ground_pitch.cos()
    }
}
