//! What is drawn, at what level of detail, what casts a shadow, and what
//! is fetched: one kind of node and one traversal, for everything that
//! stands in the world.
//!
//! # The model
//!
//! The one globe renderers and flight simulators use: Cesium's 3D Tiles
//! (as a model, not its file format), Unreal's hierarchical levels of
//! detail. A tree of nodes, each with
//!
//! - a bounding volume: a sphere, and an oriented box where it holds the
//!   thing more closely (`Volume`), in the earth's axes in f64, so that
//!   it is the same at any latitude, across the antimeridian and about
//!   the poles;
//! - a geometric error, m: how wrong it is to draw this node instead of
//!   its children;
//! - a thickness, m, for thin things: once that comes to less than `GONE`
//!   of a pixel nothing under the node is drawn, looked into or fetched;
//! - whether its children replace it (the terrain, the bridges' tiles) or
//!   add to it (landmarks standing on the terrain, and the cells of
//!   their index), `Refine`;
//! - its content, which the tree's own type stands for: what to draw,
//!   and what to fetch, perhaps at several levels of detail of its own
//!   (a landmark's meshes);
//! - its children.
//!
//! # The rule
//!
//! The same everywhere: a node, or a level of its content, is fine
//! enough where its error comes to no more than a threshold in pixels at
//! its nearest point, `FLAT_ENOUGH` for everything drawn today. Sizes
//! are taken from the camera's eye whatever the view (`View`), so a
//! caster outside the picture is drawn into its shadow at the level it
//! will be drawn at when it comes into sight.
//!
//! # The traversal
//!
//! `traverse` walks the tree from its roots for a view and returns what
//! to draw, at which level, what to keep, and what it wanted and did not
//! have: the fetch queue, coarsest first. It is a pure function of the
//! tree's answers and the view. The camera calls it with its pyramid
//! and horizon (`Eye::view`); each shadow cascade with its cube swept
//! towards the sun (`Cull::cascade`), which keeps a caster outside the
//! cube whose shadow falls into it.
//!
//! # Not yet
//!
//! Occlusion culling (what the terrain hides) and culling on the GPU.
//! Both fit: an occlusion test is another reason `View::sees` can say no,
//! taking a node's volume and a depth pyramid of the last frame; and on
//! the GPU the same nodes, flattened, are tested in a compute pass that
//! writes the draws. Neither changes the node or the order of the walk.

mod traverse;
mod view;
mod volume;

pub use traverse::{Chosen, Limits, Node, Refine, Status, Tree, WHOLE, Want, traverse};
pub use view::{Cull, Eye, Ground, Plane, Sweep, View};
pub use volume::{Obb, Volume};

/// A surface or a level drawn within this many pixels of the finest is
/// fine enough: the terrain thins its triangles by it, and the landmarks
/// and the bridges choose their levels by it.
pub const FLAT_ENOUGH: f64 = 1.0;

/// The lowest any surface is, m above the WGS 84 ellipsoid: the shore of
/// the Dead Sea, about 430 m below sea level, the lowest dry land, with
/// the EGM2008 geoid at most 107 m below the ellipsoid anywhere (south
/// of India). Below sea level elsewhere there is only water, at sea
/// level. What the horizon and the shadows' sweep take the ground to go
/// no lower than.
pub const LOWEST: f64 = -430.0 - 107.0;

/// A part whose thickness comes to less than this share of a pixel is
/// not drawn. Mirrored in `render/shaders/landmark.wgsl`.
pub const GONE: f64 = 1.0 / 16.0;

#[cfg(test)]
mod tests;
