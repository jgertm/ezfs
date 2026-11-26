//! Where a value is: a place on a lattice fixed to the earth.
//!
//! The lattice is cubic cells in the earth-centred, earth-fixed axes of
//! WGS 84 (`geodesy`): a position's lattice coordinates are its ECEF
//! coordinates in metres divided by the cell's size. Nothing about it
//! knows of latitude or longitude, so it has no pole, no antimeridian
//! and no faces to join, and every cell is the same cube. The README's
//! "Randomness" says why this and not a grid on the surface.
//!
//! A `Point` is a whole-numbered cell and a place within it. The cell's
//! numbers are kept in 32 bits and wrap, so a field repeats every 2^32
//! cells along each axis: across the earth and its atmosphere, never
//! with cells of 4 mm or more.

use geodesy::Geodetic;
use glam::DVec3;

/// A place on a lattice of `N` axes: the cell it is in, and how far
/// through the cell it is along each axis, from 0 up to but not 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point<const N: usize> {
    pub cell: [i32; N],
    pub frac: [f64; N],
}

impl<const N: usize> Point<N> {
    /// The place with the lattice coordinates `coords`, in cells.
    pub fn new(coords: [f64; N]) -> Point<N> {
        Point { cell: [0; N], frac: [0.0; N] }.offset(coords)
    }

    /// The place `by` cells from this one.
    ///
    /// This is how a shader finds its place: the renderer gives it the
    /// `Point` of its floating origin, exact, and the shader adds a
    /// fragment's small offset from the origin (`noise_at3` in
    /// noise.wgsl). The cell's number then comes out of whole-number
    /// arithmetic, the same whichever origin the offset was from.
    pub fn offset(self, by: [f64; N]) -> Point<N> {
        let mut point = self;
        for axis in 0..N {
            let along = self.frac[axis] + by[axis];
            let mut whole = along.floor();
            let mut frac = along - whole;
            // A step below a whole number can round up to it.
            if frac >= 1.0 {
                (whole, frac) = (whole + 1.0, 0.0);
            }
            point.cell[axis] = self.cell[axis].wrapping_add(whole as i64 as i32);
            point.frac[axis] = frac;
        }
        point
    }

    /// The same place on the lattice of the `octave`th term of a fractal
    /// sum, whose cells are 2^octave times smaller.
    pub fn octave(self, octave: u32) -> Point<N> {
        let mut point = self;
        let scale = (1u64 << octave) as f64;
        for axis in 0..N {
            // Exact: a power of two times a fraction.
            let along = self.frac[axis] * scale;
            let whole = along.floor();
            point.cell[axis] = self.cell[axis].wrapping_shl(octave).wrapping_add(whole as i64 as i32);
            point.frac[axis] = along - whole;
        }
        point
    }
}

/// Lattice coordinates of an ECEF position, m, in cubic cells `cell`
/// metres across: for a field that fills space, such as turbulence.
/// From geodetic coordinates, go through `geodesy::to_ecef`.
pub fn volume(ecef: DVec3, cell: f64) -> [f64; 3] {
    (ecef / cell).to_array()
}

/// Lattice coordinates of the point of the WGS 84 ellipsoid straight
/// below (or above) an ECEF position: for a field that is the same at
/// every height, a map drawn on the earth.
pub fn surface(ecef: DVec3, cell: f64) -> [f64; 3] {
    let below = Geodetic { height: 0.0, ..geodesy::from_ecef(ecef) };
    volume(geodesy::to_ecef(below), cell)
}

/// Lattice coordinates on four axes, the point of the ellipsoid below in
/// cells `cell` metres across and then the height above the ellipsoid in
/// layers `layer` metres thick: for a field that varies differently with
/// height than along the ground, such as layered cloud.
pub fn layered(ecef: DVec3, cell: f64, layer: f64) -> [f64; 4] {
    let at = geodesy::from_ecef(ecef);
    let [x, y, z] = volume(geodesy::to_ecef(Geodetic { height: 0.0, ..at }), cell);
    [x, y, z, at.height / layer]
}

/// Three lattice coordinates and a time, UTC in seconds since 1970 as
/// `Flight::utc` counts it, in cells `period` seconds long: for a field
/// that changes smoothly with time. The time is one more lattice axis,
/// so the field is keyed on whole-numbered instants and interpolated
/// between them like any other.
pub fn timed(coords: [f64; 3], utc: f64, period: f64) -> [f64; 4] {
    [coords[0], coords[1], coords[2], utc / period]
}

#[cfg(test)]
mod tests {
    use super::Point;

    #[test]
    fn a_point_is_its_cell_and_the_rest() {
        let point = Point::new([2.25, -0.25, -3.0]);
        assert_eq!(point, Point { cell: [2, -1, -3], frac: [0.25, 0.75, 0.0] });
        // The smallest step below zero is in the cell below, or at the
        // very start of this one: never a whole cell through it.
        let point = Point::new([-1e-30]);
        assert!(point.frac[0] < 1.0);
        assert_eq!((point.cell[0] as f64 + point.frac[0]).abs(), 0.0);
    }

    #[test]
    fn cells_wrap_at_32_bits() {
        let cells = 2f64.powi(32);
        assert_eq!(Point::new([5.5 + cells, 5.5 - 3.0 * cells]), Point::new([5.5, 5.5]));
        assert_eq!(Point::new([2f64.powi(31) + 0.5]).cell, [i32::MIN]);
    }

    #[test]
    fn an_octave_is_the_place_on_a_finer_lattice() {
        for coords in [[3.3, -7.7], [-0.001, 1e9 + 0.37]] {
            for octave in 0..12 {
                let scale = (1u64 << octave) as f64;
                let finer = Point::new(coords.map(|c| c * scale));
                let derived = Point::new(coords).octave(octave);
                assert_eq!(derived.cell, finer.cell);
                for axis in 0..2 {
                    assert!((derived.frac[axis] - finer.frac[axis]).abs() < 1e-3, "{coords:?} octave {octave}");
                }
            }
        }
    }
}
