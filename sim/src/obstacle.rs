//! Solid structures that an aircraft can fly into: plain data from the
//! landmark that owns each one, and one pure test.
//!
//! A `Tube` is a straight hollow prism, open at both ends: walls, a roof
//! and a floor slab around a clear rectangular section. Each piece runs
//! between two points of a floor profile in the landmark's plan (east,
//! north, up, m). The generator writes the pieces beside its meshes
//! (`landmark/tunnel`). A hull point inside the solid part of a piece
//! crashes the aircraft, as a hull point below the ground does
//! (`ground::ground_loads`).

use glam::DVec3;
use serde::{Deserialize, Serialize};

/// A plan's frame: an ECEF origin and three unit axes, as
/// `landmark::plan::Plan` writes them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub origin: [f64; 3],
    pub east: [f64; 3],
    pub north: [f64; 3],
    pub up: [f64; 3],
}

impl Frame {
    /// An ECEF point in plan coordinates.
    pub fn of(&self, p: DVec3) -> DVec3 {
        let d = p - DVec3::from_array(self.origin);
        DVec3::new(d.dot(DVec3::from_array(self.east)), d.dot(DVec3::from_array(self.north)), d.dot(DVec3::from_array(self.up)))
    }
}

/// One straight piece of a tube. `from` and `to` are the middle of the
/// clear floor at each end, in plan coordinates, m.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub from: [f64; 3],
    pub to: [f64; 3],
}

/// A hollow prism along a floor profile. All sizes are in metres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tube {
    pub name: String,
    pub frame: Frame,
    pub pieces: Vec<Piece>,
    /// Half the clear width, and the clear height above the floor.
    pub clear: [f64; 2],
    /// Half the outer width, the top of the roof above the floor, and
    /// the bottom of the floor slab below it.
    pub outer: [f64; 3],
}

impl Tube {
    /// Whether an ECEF point is in the solid part of the tube: in a
    /// wall, the roof or the floor slab.
    pub fn solid(&self, p: DVec3) -> bool {
        let q = self.frame.of(p);
        self.pieces.iter().any(|piece| {
            let a = DVec3::from_array(piece.from);
            let b = DVec3::from_array(piece.to);
            let axis = (b - a).truncate();
            let length = axis.length();
            let along = (q.truncate() - a.truncate()).dot(axis) / length;
            if !(0.0..=length).contains(&along) {
                return false;
            }
            let across = (q.truncate() - a.truncate()).perp_dot(axis / length).abs();
            let floor = a.z + (b.z - a.z) * along / length;
            let height = q.z - floor;
            let [outer_half, top, bottom] = self.outer;
            let [clear_half, clear_height] = self.clear;
            let outside = across > outer_half || height > top || height < -bottom;
            let clear = across < clear_half && height > 0.0 && height < clear_height;
            !outside && !clear
        })
    }
}

/// Whether any of `points`, ECEF, is in the solid part of any tube.
pub fn hit(tubes: &[Tube], points: impl IntoIterator<Item = DVec3>) -> bool {
    points.into_iter().any(|p| tubes.iter().any(|t| t.solid(p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tube() -> Tube {
        Tube {
            name: "test".into(),
            frame: Frame { origin: [0.0; 3], east: [1.0, 0.0, 0.0], north: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0] },
            pieces: vec![Piece { from: [0.0, 0.0, 10.0], to: [100.0, 0.0, 9.5] }],
            clear: [6.9, 7.2],
            outer: [7.5, 7.6, 1.0],
        }
    }

    #[test]
    fn the_clear_section_and_the_outside_are_free_and_the_walls_are_solid() {
        let t = tube();
        let at = |x: f64, y: f64, z: f64| t.solid(DVec3::new(x, y, z));
        // Centred at mid height, half way along: the floor there is 9.75.
        assert!(!at(50.0, 0.0, 9.75 + 3.6));
        // In the left wall, the roof and the floor slab.
        assert!(at(50.0, 7.2, 9.75 + 3.0));
        assert!(at(50.0, 0.0, 9.75 + 7.4));
        assert!(at(50.0, 0.0, 9.75 - 0.5));
        // Above the roof, beside the walls, and beyond the open ends.
        assert!(!at(50.0, 0.0, 9.75 + 8.0));
        assert!(!at(50.0, 8.0, 9.75 + 3.0));
        assert!(!at(-1.0, 7.2, 13.0));
        assert!(!at(101.0, 7.2, 13.0));
    }
}
