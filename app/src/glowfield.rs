//! The light the land sends up around the camera at night, for the
//! sky's glow over cities and the eye's adaptation over them: the glow
//! field (`render::Renderer::set_glow_field`), from what the tiles of
//! roads that have arrived say of their land (`road::grid::upward`).
//! Made on the heightfield's plane, about its origin, after each new
//! heightfield and when tiles of roads have arrived since.

use glam::DVec3;
use render::{GLOW_FIELD_CELL, GLOW_FIELD_SIZE, GlowPlane};
use sim::geodesy;
use terrain::TileId;

use crate::roads::{self, Roads};

/// Which cell of which tile of roads each cell of the field reads: a matter
/// of its plane alone. Working them out takes the Steam Deck 8 ms, so that
/// a flight does it over several frames.
pub struct Field {
    /// The plane's origin (on the ellipsoid), its east, north and up, and
    /// the radius by which the earth curves away from it.
    plane: (DVec3, DVec3, DVec3, DVec3, f64),
    cells: Vec<(TileId, usize)>,
}

/// The rows of the field a frame of a flight works out.
const ROWS_A_FRAME: usize = 8;

impl Field {
    pub fn new(plane: (DVec3, DVec3, DVec3, DVec3, f64)) -> Field {
        Field { plane, cells: Vec::with_capacity(GLOW_FIELD_SIZE * GLOW_FIELD_SIZE) }
    }

    /// Works out the next rows, or all that are left `at_once`: whether
    /// none is left.
    pub fn prepare(&mut self, at_once: bool) -> bool {
        let (n, half) = (GLOW_FIELD_SIZE, GLOW_FIELD_SIZE as f64 / 2.0);
        let (origin, east, north, up, radius) = self.plane;
        let done = self.cells.len() / n;
        for j in done..if at_once { n } else { (done + ROWS_A_FRAME).min(n) } {
            self.cells.extend((0..n).map(|i| {
                let x = (i as f64 + 0.5 - half) * GLOW_FIELD_CELL;
                let y = (j as f64 + 0.5 - half) * GLOW_FIELD_CELL;
                let p = origin + east * x + north * y - up * ((x * x + y * y) / (2.0 * radius));
                let g = geodesy::from_ecef(p);
                roads::glow_cell(g.lat.to_degrees(), g.lon.to_degrees())
            }));
        }
        self.cells.len() == n * n
    }

    /// Where the field lies.
    pub fn plane(&self) -> GlowPlane {
        let (origin, east, north, ..) = self.plane;
        GlowPlane { origin, east, north }
    }

    /// The prepared field, lm/m²: rows from the south, each from the west.
    pub fn read(&self, roads: &Roads) -> Vec<f32> {
        self.cells.iter().map(|&(tile, cell)| roads.glow_of(tile, cell)).collect()
    }
}
