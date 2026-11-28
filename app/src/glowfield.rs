//! The light the land sends up around the camera at night, for the
//! sky's glow over cities and the eye's adaptation over them: the glow
//! field (`render::Renderer::set_glow_field`), from what the tiles of
//! roads that have arrived say of their land (`road::grid::upward`).
//! Made on the heightfield's plane, about its origin, whenever the
//! heightfield is made and when tiles of roads have arrived since.

use glam::DVec3;
use render::{GLOW_FIELD_CELL, GLOW_FIELD_SIZE};
use sim::geodesy;

use crate::roads::Roads;

/// The field about `origin` (on the ellipsoid) in the plane of `east`
/// and `north`, the earth curving away by `radius`: lm/m², rows from the
/// south, each from the west.
pub fn build(roads: &Roads, origin: DVec3, east: DVec3, north: DVec3, up: DVec3, radius: f64) -> Vec<f32> {
    let n = GLOW_FIELD_SIZE;
    let half = n as f64 / 2.0;
    let mut out = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            let x = (i as f64 + 0.5 - half) * GLOW_FIELD_CELL;
            let y = (j as f64 + 0.5 - half) * GLOW_FIELD_CELL;
            let p = origin + east * x + north * y - up * ((x * x + y * y) / (2.0 * radius));
            let g = geodesy::from_ecef(p);
            out.push(roads.glow_at(g.lat.to_degrees(), g.lon.to_degrees()));
        }
    }
    out
}
