//! What can cast a shadow into each cascade of the shadow maps
//! (`render::shadow`): the views the scene's traversal is walked from to
//! find the casters, one for each cascade.
//!
//! A cascade's view is its cube and the camera's pyramid, both swept
//! towards the sun as far as a shadow can fall into them from outside: a
//! caster whose top is `h` above the ellipsoid shades points no lower
//! than `LOWEST` at most `(h - LOWEST) / sin(elevation)` from it along
//! the sunlight (`scene::Sweep`). So a caster is kept only where its
//! shadow can be in the picture. Sizes, and so levels, are the camera's;
//! a coarse cascade then takes a coarser level of a tree of bridges or
//! buildings, as its texel asks (`bridges::cascaded`).
//!
//! The renderer keeps choosing, for each group of a caster's parts,
//! whether it reaches the cube and whether its shadow can reach the
//! picture (`render::shadow::casts_into`, `Sight::sees_shadow`): these views
//! hold everything it would draw, so that no shadow is lost, and leave
//! out what can shade nothing.

use glam::{DVec3, Vec3};
use render::shadow::{self, CASCADES};
use scene::{Cull, Eye, Sweep, View};
use sim::geodesy;

/// The lowest a shadow can be received: `scene::LOWEST`.
use scene::LOWEST;

/// What the renderer adds to a caster's sphere when it tests it against
/// a cascade, in texels (`prepare_casters` in render/src/gpu.rs), and a
/// metre more for its working in f32 relative to the camera.
const TEXELS: f64 = 4.0;
const SLACK: f64 = 1.0;

/// How much lower the sun may stand at a caster than at the camera: the
/// local vertical turns a degree in 111 km, and casters are sought at
/// most a few tens of kilometres away; towards the sun, where the
/// casters are, it stands higher.
const TURN: f64 = 0.5 * std::f64::consts::PI / 180.0;

/// Below this elevation, less `TURN`, a shadow is not followed to where
/// it ends: the sweep reaches as far towards the sun as the renderer
/// draws, which is without end.
const LOW_SUN: f64 = 2.0 * std::f64::consts::PI / 180.0;

/// The views of the cascades for a camera at `eye` with the sun towards
/// `sun`, as the renderer has them this frame.
pub fn views(eye: &Eye, sun: Vec3, size: u32) -> [View; CASCADES] {
    let cascades = shadow::cascades_of(eye.position, sun, size);
    let (x, y, z) = shadow::axes(sun.as_dvec3());
    let g = geodesy::from_ecef(eye.position);
    let up = DVec3::new(g.lat.cos() * g.lon.cos(), g.lat.cos() * g.lon.sin(), g.lat.sin());
    let elevation = z.dot(up).clamp(-1.0, 1.0).asin() - TURN;
    let sweep = (elevation >= LOW_SUN).then(|| Sweep { floor: LOWEST, per_metre: 1.0 / elevation.sin() });
    cascades.map(|cascade| View {
        cull: Cull::cascade_seen(cascade.centre, x, y, z, cascade.reach + TEXELS * cascade.texel + SLACK, sweep, eye.planes()),
        horizon: None,
        ground: None,
        eye: eye.position,
        focal: eye.focal(),
    })
}
