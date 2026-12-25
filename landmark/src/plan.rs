//! A plan: flat coordinates for a place a few kilometres across, such
//! as an airport, defined exactly.
//!
//! A plan has an origin on the ellipsoid and the level axes there. A
//! point's plan coordinates are the parts of its offset from the origin
//! along those axes, in WGS 84's earth-centred axes (ECEF): `x` east,
//! `y` north, `z` along the origin's vertical. That is a rotation and a
//! shift, with no projection in it: every point of space has plan
//! coordinates and they give the point back to the last bit.
//!
//! `z` is not a height. A point on the ellipsoid `d` metres from the
//! origin has a `z` of about `-d² / 2R`: 2 cm at 500 m, 31 cm at 2 km.
//! Whatever needs a height takes it from the position, `height_of`.
//!
//! What is drawn on the ground by plan coordinates (`paint`) lands where
//! the vertical through the origin's plane puts it, which differs from
//! the local vertical by the angle `d / R`: for ground `h` metres from
//! the ellipsoid, `h d / R` sideways, 0.3 mm for 10 m of height at 2 km.

use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// A point of the ellipsoid, ECEF, m.
    pub origin: [f64; 3],
    /// Unit vectors there: east, north and up.
    pub east: [f64; 3],
    pub north: [f64; 3],
    pub up: [f64; 3],
}

impl Plan {
    /// The plan whose origin is the point of the ellipsoid under `at`.
    pub fn at(at: Geodetic) -> Plan {
        let foot = geodesy::to_ecef(Geodetic { height: 0.0, ..at });
        let frame = geodesy::ned_frame(at.lat, at.lon);
        Plan {
            origin: foot.to_array(),
            east: (frame * DVec3::Y).to_array(),
            north: (frame * DVec3::X).to_array(),
            up: (frame * DVec3::NEG_Z).to_array(),
        }
    }

    pub fn origin(&self) -> DVec3 {
        DVec3::from_array(self.origin)
    }

    pub fn east(&self) -> DVec3 {
        DVec3::from_array(self.east)
    }

    pub fn north(&self) -> DVec3 {
        DVec3::from_array(self.north)
    }

    pub fn up(&self) -> DVec3 {
        DVec3::from_array(self.up)
    }

    /// A position's plan coordinates.
    pub fn of(&self, ecef: DVec3) -> DVec3 {
        let d = ecef - self.origin();
        DVec3::new(d.dot(self.east()), d.dot(self.north()), d.dot(self.up()))
    }

    /// A geodetic position's plan coordinates.
    pub fn of_geodetic(&self, at: Geodetic) -> DVec3 {
        self.of(geodesy::to_ecef(at))
    }

    /// The plan coordinates of a mapped place, degrees, on the ellipsoid.
    pub fn flat(&self, lat: f64, lon: f64) -> DVec3 {
        self.of_geodetic(Geodetic::from_degrees(lat, lon, 0.0))
    }

    /// The position of plan coordinates.
    pub fn position(&self, p: DVec3) -> DVec3 {
        self.origin() + self.east() * p.x + self.north() * p.y + self.up() * p.z
    }

    /// The point of the ellipsoid, raised by `height`, whose plan
    /// coordinates are `(x, y)`: where the line through `(x, y)` along
    /// the origin's vertical meets that surface.
    pub fn on_ellipsoid(&self, xy: DVec2, height: f64) -> DVec3 {
        // The height of a point of that line grows with z all but
        // exactly, so two steps of Newton's are enough for a nanometre.
        let mut z = height;
        for _ in 0..4 {
            let p = self.position(xy.extend(z));
            z += height - geodesy::from_ecef(p).height;
        }
        self.position(xy.extend(z))
    }
}

/// A position's height above the ellipsoid, m.
pub fn height_of(ecef: DVec3) -> f64 {
    geodesy::from_ecef(ecef).height
}

/// Whether a point is inside a closed outline: the even-odd rule.
pub fn inside(outline: &[[f64; 2]], p: DVec2) -> bool {
    let mut inside = false;
    for (n, a) in outline.iter().enumerate() {
        let b = outline[(n + 1) % outline.len()];
        if (a[1] > p.y) != (b[1] > p.y) && p.x < a[0] + (p.y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_coordinates_give_the_position_back() {
        let plan = Plan::at(Geodetic::from_degrees(37.4611, -122.115, 12.0));
        assert!(height_of(plan.origin()).abs() < 1e-8);
        let there = geodesy::to_ecef(Geodetic::from_degrees(37.47, -122.10, 30.0));
        let p = plan.of(there);
        assert!((plan.position(p) - there).length() < 1e-8);
        // 1.33 km east and 0.99 km north, and below the plane by what
        // the earth curves in 1.65 km less the 30 m.
        assert!((p.x - 1327.0).abs() < 1.0 && (p.y - 988.0).abs() < 1.0, "{p}");
        assert!((p.z - (30.0 - 0.215)).abs() < 0.01, "{p}");
        let ground = plan.on_ellipsoid(p.truncate(), -28.5);
        assert!((height_of(ground) + 28.5).abs() < 1e-8);
        assert!((plan.of(ground).truncate() - p.truncate()).length() < 1e-8);
    }
}
