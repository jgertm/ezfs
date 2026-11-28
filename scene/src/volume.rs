//! Bounding volumes: a sphere always, and an oriented box where it holds
//! the thing more closely. All in the earth's axes (ECEF), m, in f64, so
//! that nothing depends on where on the earth a thing is: a box across
//! the antimeridian or about a pole is the same as any other.

use geodesy::WGS84;
use glam::DVec3;

/// A box at any angle: its middle and three vectors at right angles from
/// the middle to the middles of three of its faces. The landmark index's
/// and the bridges' `centre` and `half`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obb {
    pub centre: DVec3,
    pub half: [DVec3; 3],
}

impl Obb {
    /// How far a point is from the box, m: 0 inside it.
    pub fn distance(&self, point: DVec3) -> f64 {
        let from_centre = point - self.centre;
        self.half
            .iter()
            .map(|&half| {
                let length = half.length().max(1e-9);
                (from_centre.dot(half / length).abs() - length).max(0.0)
            })
            .fold(0.0, |sum: f64, d| sum + d * d)
            .sqrt()
    }

    /// How far the box reaches from its middle along a unit vector.
    pub fn extent(&self, along: DVec3) -> f64 {
        self.half.iter().map(|h| h.dot(along).abs()).sum()
    }
}

/// What a node's content occupies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub centre: DVec3,
    /// Of the sphere about `centre` that holds it all.
    pub radius: f64,
    /// A box that holds it more closely, if there is one: distances are
    /// then measured to the box.
    pub obb: Option<Obb>,
}

impl Volume {
    pub fn sphere(centre: DVec3, radius: f64) -> Volume {
        Volume { centre, radius, obb: None }
    }

    /// A box, with the sphere about the box's middle given: a box's own
    /// is `obb.half` summed, but a list may store a closer one.
    pub fn obb(obb: Obb, radius: f64) -> Volume {
        Volume { centre: obb.centre, radius, obb: Some(obb) }
    }

    /// How far a point is from the volume, m: to the box if there is one,
    /// else to the sphere, which is negative inside it.
    pub fn distance(&self, point: DVec3) -> f64 {
        match &self.obb {
            Some(obb) => obb.distance(point),
            None => self.centre.distance(point) - self.radius,
        }
    }

    /// How far the volume reaches from `centre` along a unit vector: the
    /// box's extent where it is the smaller.
    pub fn extent(&self, along: DVec3) -> f64 {
        match &self.obb {
            Some(obb) if obb.centre == self.centre => obb.extent(along).min(self.radius),
            _ => self.radius,
        }
    }

    /// The most the volume can reach above the WGS 84 ellipsoid, m. The
    /// ellipsoid's radius is taken along the line from the earth's centre
    /// to the volume's, not along the normal: for anything within a few
    /// kilometres of the ground that is the height to centimetres, and
    /// it can only overstate it.
    pub fn top_height(&self) -> f64 {
        let length = self.centre.length();
        if length == 0.0 {
            return self.radius;
        }
        let u = self.centre / length;
        let (a, b) = (WGS84.a, WGS84.a * (1.0 - WGS84.f));
        let ellipsoid = 1.0 / ((u.x * u.x + u.y * u.y) / (a * a) + u.z * u.z / (b * b)).sqrt();
        length - ellipsoid + self.radius
    }

    /// A sphere that holds every one of `spheres`, centres and radii:
    /// close to the smallest, never smaller than needed.
    pub fn union_sphere(spheres: impl IntoIterator<Item = (DVec3, f64)> + Clone) -> (DVec3, f64) {
        // Ritter's bounding sphere, grown from the first two farthest
        // apart; good to a few percent of the least, and conservative.
        let mut it = spheres.clone().into_iter();
        let Some((first, r0)) = it.next() else { return (DVec3::ZERO, 0.0) };
        let far = |from: DVec3| {
            spheres
                .clone()
                .into_iter()
                .max_by(|a, b| (a.0.distance(from) + a.1).total_cmp(&(b.0.distance(from) + b.1)))
                .unwrap()
        };
        let (p, rp) = far(first);
        let (q, rq) = far(p);
        let d = p.distance(q);
        let mut radius = ((d + rp + rq) / 2.0).max(r0).max(rp).max(rq);
        let mut centre = if d > 0.0 { p + (q - p) / d * (radius - rp) } else { p };
        for (c, r) in spheres {
            let reach = centre.distance(c) + r;
            if reach > radius {
                let grown = (radius + reach) / 2.0;
                let towards = (c - centre).normalize_or_zero();
                centre += towards * (grown - radius);
                radius = grown;
            }
        }
        // Rounding in the moves above can leave a member out by a
        // millimetre at a thousand kilometres.
        (centre, radius * (1.0 + 1e-12) + 1e-6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::Geodetic;

    #[test]
    fn distance_is_to_the_box_where_there_is_one() {
        let obb = Obb { centre: DVec3::ZERO, half: [DVec3::X * 10.0, DVec3::Y * 2.0, DVec3::Z * 1.0] };
        let v = Volume::obb(obb, 10.25);
        assert_eq!(v.distance(DVec3::new(5.0, 1.0, 0.0)), 0.0);
        assert!((v.distance(DVec3::new(0.0, 5.0, 0.0)) - 3.0).abs() < 1e-12);
        assert!((Volume::sphere(DVec3::ZERO, 2.0).distance(DVec3::X * 5.0) - 3.0).abs() < 1e-12);
        assert!((v.extent(DVec3::Y) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn the_top_is_the_height_above_the_ellipsoid() {
        for (lat, lon) in [(0.0, 0.0), (37.5, -122.1), (89.99, 45.0), (-90.0, 0.0), (-33.9, 179.999)] {
            let c = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 120.0));
            let top = Volume::sphere(c, 30.0).top_height();
            assert!((top - 150.0).abs() < 0.05, "{lat} {lon}: {top}");
        }
    }

    #[test]
    fn a_union_holds_every_member() {
        // Spread over the antimeridian and a pole.
        let members: Vec<(DVec3, f64)> = [(10.0, 179.9), (10.0, -179.9), (89.9, 0.0), (89.9, 180.0), (-5.0, 170.0)]
            .iter()
            .enumerate()
            .map(|(n, &(lat, lon))| (geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0)), 100.0 * n as f64))
            .collect();
        let (c, r) = Volume::union_sphere(members.iter().copied());
        for (m, rm) in &members {
            assert!(c.distance(*m) + rm <= r, "{} > {r}", c.distance(*m) + rm);
        }
    }
}
