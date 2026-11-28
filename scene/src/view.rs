//! What a traversal looks from: a volume things must be in to matter,
//! the earth's curve, and the eye that sizes them.
//!
//! The camera's view is its pyramid and its horizon. A shadow cascade's
//! is the cascade's cube swept towards the sun, as far as a caster's
//! shadow can reach: what is outside the cube but between it and the sun
//! can shade it. Either way the size of a thing, and so its level of
//! detail and whether it is drawn at all, is taken from the camera's eye,
//! so that a caster is drawn into its shadow at the level it is drawn at
//! when it comes into sight.

use geodesy::WGS84;
use glam::{DQuat, DVec3};

use crate::volume::Volume;

/// What a camera sees, for deciding what to draw.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub position: DVec3,
    pub rotation: DQuat,
    /// Vertical field of view, rad.
    pub fov_y: f64,
    pub aspect: f64,
    /// Height of the picture, pixels.
    pub pixels: f64,
}

impl Eye {
    /// Pixels a metre covers one metre away.
    pub fn focal(&self) -> f64 {
        self.pixels / (2.0 * (self.fov_y / 2.0).tan())
    }

    /// The view's pyramid: inward normals of its left, right, bottom and
    /// top sides in camera axes, x right, y up, looking down -z.
    fn sides(&self) -> [DVec3; 4] {
        let half_y = self.fov_y / 2.0;
        let half_x = (half_y.tan() * self.aspect).atan();
        [
            DVec3::new(half_x.cos(), 0.0, -half_x.sin()),
            DVec3::new(-half_x.cos(), 0.0, -half_x.sin()),
            DVec3::new(0.0, half_y.cos(), -half_y.sin()),
            DVec3::new(0.0, -half_y.cos(), -half_y.sin()),
        ]
    }

    /// Whether any of a sphere could be in the picture: in front of each
    /// side of the view's pyramid, and not hidden by the curve of the
    /// earth.
    pub fn sees(&self, centre: DVec3, radius: f64) -> bool {
        self.view().sees(&Volume::sphere(centre, radius))
    }

    /// How many pixels a metre covers at the nearest point of a sphere.
    pub fn pixels_per_metre(&self, centre: DVec3, radius: f64) -> f64 {
        self.view().pixels_per_metre(&Volume::sphere(centre, radius))
    }

    /// The camera's view: its pyramid, its horizon, its eye.
    pub fn view(&self) -> View {
        View {
            cull: Cull::Pyramid { position: self.position, inverse: self.rotation.conjugate(), sides: self.sides() },
            horizon: Some(self.position),
            eye: self.position,
            focal: self.focal(),
        }
    }
}

/// A plane bounding a convex volume: a point p is inside it where
/// `normal . p + offset >= 0`. `normal` is a unit vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: DVec3,
    pub offset: f64,
}

/// The volume a thing must reach into to matter.
#[derive(Clone, Debug)]
pub enum Cull {
    /// Everything.
    All,
    /// A camera's pyramid, open at the far end.
    Pyramid { position: DVec3, inverse: DQuat, sides: [DVec3; 4] },
    /// Within `reach` of a point, measured to the volume's box where it
    /// has one.
    Ball { centre: DVec3, reach: f64 },
    /// A convex volume, and with `sweep` one swept towards the sun: see
    /// `Sweep`.
    Planes { planes: Vec<Plane>, sweep: Option<Sweep> },
    /// What any of these views sees, each with its own horizon: one walk
    /// for the camera and the shadow cascades together, which refines
    /// the same node the same way for all of them.
    Any(Vec<View>),
}

/// How far a shadow can fall: a caster whose top is `h` above the
/// ellipsoid shades points as low as `floor` at most `(h - floor) /
/// sin(elevation)` from it along the sunlight. The last plane of a
/// swept `Cull::Planes`, the one facing away from the sun, is moved out
/// by that for each volume tested against it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    /// The lowest a shadow is received, m above the ellipsoid.
    pub floor: f64,
    /// 1 / sin of the sun's elevation, at the least elevation that
    /// matters.
    pub per_metre: f64,
}

impl Cull {
    /// A shadow cascade's cube, of `reach` m either way from `centre`
    /// along unit axes `x`, `y` and `towards_sun`, swept towards the sun
    /// by `sweep`, or without end where there is none: what can cast a
    /// shadow into the cube.
    pub fn cascade(centre: DVec3, x: DVec3, y: DVec3, towards_sun: DVec3, reach: f64, sweep: Option<Sweep>) -> Cull {
        let slab = |axis: DVec3| {
            let at = axis.dot(centre);
            [Plane { normal: axis, offset: reach - at }, Plane { normal: -axis, offset: reach + at }]
        };
        let [west, east] = slab(x);
        let [south, north] = slab(y);
        let at = towards_sun.dot(centre);
        // Behind the cube, away from the sun, nothing shades it.
        let behind = Plane { normal: towards_sun, offset: reach - at };
        // Towards the sun, as far as the sweep says: last.
        let sunward = Plane { normal: -towards_sun, offset: reach + at };
        let mut planes = vec![west, east, south, north, behind];
        if sweep.is_some() {
            planes.push(sunward);
        }
        Cull::Planes { planes, sweep }
    }
}

/// What a traversal looks from.
#[derive(Clone, Debug)]
pub struct View {
    pub cull: Cull,
    /// The eye whose horizon hides what is beyond it, if any. A shadow
    /// cascade has none: a caster over the camera's horizon can shade
    /// what the camera sees.
    pub horizon: Option<DVec3>,
    /// Where sizes are measured from.
    pub eye: DVec3,
    /// Pixels a metre covers one metre from `eye`.
    pub focal: f64,
}

impl View {
    /// Whether any of a volume could matter: inside the cull and not
    /// over the horizon.
    pub fn sees(&self, volume: &Volume) -> bool {
        let (centre, radius) = (volume.centre, volume.radius);
        // How far the centre is from the eye whose horizon it is: from
        // the pyramid's vector where they share an eye, as `sees` always
        // has, to the last bit.
        let mut from_eye = None;
        let inside = match &self.cull {
            Cull::All => true,
            Cull::Pyramid { position, inverse, sides } => {
                let to_centre = *inverse * (centre - *position);
                if self.horizon == Some(*position) {
                    from_eye = Some(to_centre.length());
                }
                !sides.iter().any(|side| side.dot(to_centre) < -radius)
            }
            Cull::Ball { centre: from, reach } => volume.distance(*from) <= *reach,
            Cull::Planes { planes, sweep } => {
                let last = planes.len().wrapping_sub(1);
                planes.iter().enumerate().all(|(n, plane)| {
                    let extra = match sweep {
                        Some(sweep) if n == last => (volume.top_height() - sweep.floor).max(0.0) * sweep.per_metre,
                        _ => 0.0,
                    };
                    plane.normal.dot(centre) + plane.offset + extra >= -volume.extent(plane.normal)
                })
            }
            Cull::Any(views) => views.iter().any(|view| view.sees(volume)),
        };
        inside && self.horizon.is_none_or(|eye| this_side_of_the_horizon(eye, from_eye.unwrap_or_else(|| (centre - eye).length()), volume))
    }

    /// How many pixels a metre covers at the nearest point of a volume.
    pub fn pixels_per_metre(&self, volume: &Volume) -> f64 {
        self.focal / volume.distance(self.eye).max(1.0)
    }
}

/// Whether some of a sphere is this side of the horizon seen from `eye`:
/// nearer than the eye's horizon plus the distance from which the top of
/// the sphere could peek over it. The earth is taken at its smallest
/// radius, to err on the side of drawing. Right from the ground to orbit:
/// below the smallest radius the reach is nothing, and far out it is all
/// of the earth's near side.
/// `distance` is from the eye to the volume's centre.
fn this_side_of_the_horizon(eye: DVec3, distance: f64, volume: &Volume) -> bool {
    let earth = WGS84.a * (1.0 - WGS84.f);
    let reach = |from_centre: f64| (from_centre * from_centre - earth * earth).max(0.0).sqrt();
    let top = volume.centre.length() + volume.radius;
    distance - volume.radius <= reach(eye.length()) + reach(top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::Geodetic;

    fn at(lat: f64, lon: f64, height: f64) -> DVec3 {
        geodesy::to_ecef(Geodetic::from_degrees(lat, lon, height))
    }

    /// A camera at `from` looking at `to`, up roughly away from the earth.
    fn eye(from: DVec3, to: DVec3) -> Eye {
        let forward = (to - from).normalize();
        let up = from.normalize();
        let right = forward.cross(up).normalize();
        let up = right.cross(forward);
        let m = glam::DMat3::from_cols(right, up, -forward);
        Eye { position: from, rotation: DQuat::from_mat3(&m), fov_y: 55f64.to_radians(), aspect: 16.0 / 9.0, pixels: 720.0 }
    }

    #[test]
    fn the_pyramid_holds_what_is_ahead_and_not_behind() {
        for (lat, lon) in [(37.46, -122.11), (0.0, 179.9999), (89.999, 10.0), (-89.999, -170.0)] {
            let from = at(lat, lon, 100.0);
            let ahead = from + (at(lat + 0.001, lon, 100.0) - from).normalize_or(DVec3::X) * 500.0;
            let e = eye(from, ahead);
            assert!(e.sees(ahead, 1.0), "{lat} {lon}");
            assert!(!e.sees(from * 2.0 - ahead, 1.0), "{lat} {lon}");
            // A sphere just off the side is in once it is large enough.
            let side = e.rotation * DVec3::X;
            let off = ahead + side * 2000.0;
            assert!(!e.sees(off, 10.0) && e.sees(off, 1500.0));
        }
    }

    #[test]
    fn the_horizon_hides_what_is_beyond_it_from_the_ground_to_orbit() {
        // About the pole, where the earth's radius is the smallest it is
        // taken at. From 2 m up, a point on the ground 20 km off is
        // hidden and a mountain top there is not.
        let from = at(90.0, 0.0, 2.0);
        let view = View { cull: Cull::All, horizon: Some(from), eye: from, focal: 1000.0 };
        assert!(!view.sees(&Volume::sphere(at(89.82, 0.0, 0.0), 1.0)));
        assert!(view.sees(&Volume::sphere(at(89.82, 0.0, 50.0), 1.0)));
        // From 100 km up the horizon is 1130 km off.
        let high = at(90.0, 0.0, 100_000.0);
        let view = View { horizon: Some(high), ..view };
        assert!(view.sees(&Volume::sphere(at(81.0, 0.0, 0.0), 1.0)));
        assert!(!view.sees(&Volume::sphere(at(79.0, 0.0, 0.0), 1.0)));
        // From the moon's distance, the near side: as far as the equator,
        // where the earth is wider than it is taken to be.
        let far = at(90.0, 0.0, 384_000_000.0);
        let view = View { horizon: Some(far), ..view };
        assert!(view.sees(&Volume::sphere(at(1.0, 58.0, 0.0), 1.0)));
        assert!(!view.sees(&Volume::sphere(at(-10.0, 58.0, 0.0), 1.0)));
        // Elsewhere the earth is wider than its smallest radius, and the
        // test errs towards drawing: from 2 m up over the bay, ground
        // 300 km off is not hidden.
        let bay = at(37.0, -122.0, 2.0);
        let view = View { horizon: Some(bay), ..view };
        assert!(view.sees(&Volume::sphere(at(39.7, -122.0, 0.0), 1.0)));
    }

    #[test]
    fn a_cascade_keeps_what_shades_it_from_outside() {
        let centre = at(37.46, -122.11, 0.0);
        let up = centre.normalize();
        let east = DVec3::Z.cross(up).normalize();
        let north = up.cross(east);
        // The sun in the east, 10 degrees up.
        let elevation = 10f64.to_radians();
        let sun = (east * elevation.cos() + up * elevation.sin()).normalize();
        let x = DVec3::Z.cross(sun).normalize();
        let y = sun.cross(x);
        let sweep = Sweep { floor: -50.0, per_metre: 1.0 / elevation.sin() };
        let cull = Cull::cascade(centre, x, y, sun, 1000.0, Some(sweep));
        let view = View { cull, horizon: None, eye: centre, focal: 1000.0 };
        let tower = |east_m: f64, north_m: f64, height: f64| {
            // A sphere about a tower `height` tall standing on the ground.
            let foot = centre + east * east_m + north * north_m;
            Volume::sphere(foot + up * height / 2.0, height / 2.0)
        };
        // A 300 m tower 2 km east throws its shadow 1.7 km west: into the
        // cube. A 30 m one does not reach; neither does the tall one 2 km
        // west, whose shadow falls away.
        assert!(view.sees(&tower(2000.0, 0.0, 300.0)));
        assert!(!view.sees(&tower(2000.0, 0.0, 30.0)));
        assert!(!view.sees(&tower(-2000.0, 0.0, 300.0)));
        // With the sun too low to follow a shadow to its end, everything
        // towards the sun is kept.
        let Cull::Planes { planes, .. } = &view.cull else { unreachable!() };
        let unswept = Cull::cascade(centre, x, y, sun, 1000.0, None);
        let Cull::Planes { planes: fewer, .. } = &unswept else { unreachable!() };
        assert_eq!(fewer.len() + 1, planes.len());
        let low = View { cull: unswept, ..view.clone() };
        assert!(low.sees(&tower(2000.0, 0.0, 30.0)) && low.sees(&Volume::sphere(centre + sun * 50_000.0, 1.0)));
        assert!(!low.sees(&tower(-2000.0, 0.0, 300.0)));
        // Beside the cube, across the sunlight: out.
        assert!(!view.sees(&tower(0.0, 1500.0, 300.0)));
        assert!(view.sees(&tower(0.0, 900.0, 30.0)));
    }
}
