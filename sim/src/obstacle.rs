//! Solid structures that an aircraft can fly into: plain data from the
//! landmark that owns each one, and one pure test.
//!
//! A `Tube` is a straight hollow prism, open at both ends: walls, a roof
//! and a floor slab around a clear rectangular section. Each piece runs
//! between two points of a floor profile in the landmark's plan (east,
//! north, up, m). The generator writes the pieces beside its meshes
//! (`landmark/tunnel`). The solid part of a piece is four boxes: two
//! walls, the roof and the floor slab. The hull points span a box in the
//! piece's axes. An aircraft whose span overlaps one of the four crashes,
//! as a hull point below the ground does (`ground::ground_loads`). A
//! wall thinner than the space between two hull points thus still stops
//! the aircraft. Near a portal's edge the test can find a touch that the
//! hull itself misses: it tests the box axes only.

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
    /// Whether the span of some ECEF points, a hull, touches the solid
    /// part of the tube: a wall, the roof or the floor slab.
    pub fn touches(&self, points: &[DVec3]) -> bool {
        let plan: Vec<DVec3> = points.iter().map(|&p| self.frame.of(p)).collect();
        let [outer_half, top, bottom] = self.outer;
        let [clear_half, clear_height] = self.clear;
        self.pieces.iter().any(|piece| {
            let a = DVec3::from_array(piece.from);
            let b = DVec3::from_array(piece.to);
            let length = (b - a).truncate().length();
            let axis = (b - a).truncate() / length;
            // Along the axis, to the left of it, and above the floor.
            let (mut low, mut high) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
            for q in &plan {
                let d = q.truncate() - a.truncate();
                let along = d.dot(axis);
                // Beyond the piece's ends, the floor of its neighbour
                // starts at the end's height.
                let floor = a.z + (b.z - a.z) * along.clamp(0.0, length) / length;
                let local = DVec3::new(along, axis.perp_dot(d), q.z - floor);
                low = low.min(local);
                high = high.max(local);
            }
            let overlaps = |from: DVec3, to: DVec3| (low.cmple(to) & high.cmpge(from)).all();
            let walls = [
                (DVec3::new(0.0, clear_half, -bottom), DVec3::new(length, outer_half, top)),
                (DVec3::new(0.0, -outer_half, -bottom), DVec3::new(length, -clear_half, top)),
                (DVec3::new(0.0, -outer_half, clear_height), DVec3::new(length, outer_half, top)),
                (DVec3::new(0.0, -outer_half, -bottom), DVec3::new(length, outer_half, 0.0)),
            ];
            walls.iter().any(|&(from, to)| overlaps(from, to))
        })
    }

    /// Whether one ECEF point is in the solid part of the tube.
    pub fn solid(&self, p: DVec3) -> bool {
        self.touches(&[p])
    }
}

/// Whether the span of `points`, ECEF, touches the solid part of any
/// tube.
pub fn hit(tubes: &[Tube], points: impl IntoIterator<Item = DVec3>) -> bool {
    if tubes.is_empty() {
        return false;
    }
    let points: Vec<DVec3> = points.into_iter().collect();
    tubes.iter().any(|t| t.touches(&points))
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

    #[test]
    fn a_wall_between_two_hull_points_touches() {
        let t = tube();
        // A fuselage 5 m off the axis and a wing tip 5.5 m beyond it:
        // neither point is in the 0.6 m wall, but the wing crosses it.
        let wing = [DVec3::new(50.0, 5.0, 13.0), DVec3::new(50.0, 10.5, 13.0), DVec3::new(50.0, -0.5, 13.0)];
        assert!(!wing.iter().any(|&p| t.solid(p)));
        assert!(t.touches(&wing));
        // The same wing on the axis, and above the roof.
        let centred = wing.map(|p| p - DVec3::new(0.0, 5.0, 0.0));
        assert!(!t.touches(&centred));
        let above = centred.map(|p| p + DVec3::new(0.0, 0.0, 5.0));
        assert!(!t.touches(&above));
    }
}
