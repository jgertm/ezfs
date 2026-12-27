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

use crate::LOWEST;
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

    /// The sides of the view's pyramid as planes, inward.
    pub fn planes(&self) -> [Plane; 4] {
        self.sides().map(|side| {
            let normal = self.rotation * side;
            Plane { normal, offset: -normal.dot(self.position) }
        })
    }

    /// The camera's view: its pyramid, its horizon, its eye.
    pub fn view(&self) -> View {
        View {
            cull: Cull::Pyramid { position: self.position, inverse: self.rotation.conjugate(), sides: self.sides() },
            horizon: Some(self.position),
            ground: None,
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
/// swept `Cull::Planes` faces away from the sun. Each plane is moved out
/// by as much of that length as runs along the last plane's normal, for
/// each volume tested against it.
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

    /// A cascade's cube (`cascade`), less what can shade only the part of
    /// it out of sight: the camera's pyramid is swept towards the sun as
    /// the cube is. Without a sweep, a side that faces away from the sun
    /// would be moved without end, and is left out.
    pub fn cascade_seen(centre: DVec3, x: DVec3, y: DVec3, towards_sun: DVec3, reach: f64, sweep: Option<Sweep>, seen: [Plane; 4]) -> Cull {
        let Cull::Planes { mut planes, sweep } = Cull::cascade(centre, x, y, towards_sun, reach, sweep) else { unreachable!() };
        let sides = seen.into_iter().filter(|side| sweep.is_some() || side.normal.dot(towards_sun) >= 0.0);
        // The sunward side stays last.
        let at = if sweep.is_some() { planes.len() - 1 } else { planes.len() };
        planes.splice(at..at, sides);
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
    /// The ground drawn about the eye, if it is known: the horizon is
    /// then where that ground puts it, not where the lowest ground on
    /// earth would (`Ground`). Only for things drawn over the ground,
    /// which it hides.
    pub ground: Option<std::sync::Arc<Ground>>,
    /// Where sizes are measured from.
    pub eye: DVec3,
    /// Pixels a metre covers one metre from `eye`.
    pub focal: f64,
}

/// How far from its bound a quick test must come out to be trusted without
/// the exact one, m: far more than the numbers are rounded by.
const CLEAR: f64 = 1e-3;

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
                let away = planes.last().map_or(DVec3::ZERO, |last| last.normal);
                // Most of what is looked at is a sphere clear of a side that
                // no shadow runs against, and how high it stands is dear.
                if planes.iter().any(|plane| plane.normal.dot(centre) + plane.offset < -radius - CLEAR && plane.normal.dot(away) < 1e-12) {
                    return false;
                }
                // With a sweep, the last plane faces away from the sun. A
                // shadow as long as the sweep says runs against each plane
                // by as much of it as goes the last one's way.
                let length = sweep.map_or(0.0, |sweep| (volume.top_height() - sweep.floor).max(0.0) * sweep.per_metre);
                planes.iter().all(|plane| {
                    let extra = length * plane.normal.dot(away).max(0.0);
                    plane.normal.dot(centre) + plane.offset + extra >= -volume.extent(plane.normal)
                })
            }
            Cull::Any(views) => views.iter().any(|view| view.sees(volume)),
        };
        inside && self.horizon.is_none_or(|eye| this_side_of_the_horizon(eye, from_eye.unwrap_or_else(|| (centre - eye).length()), volume, self.ground.as_deref()))
    }

    /// How many pixels a metre covers at the nearest point of a volume.
    pub fn pixels_per_metre(&self, volume: &Volume) -> f64 {
        self.focal / volume.distance(self.eye).max(1.0)
    }
}

/// Whether some of a sphere could be this side of the horizon seen from
/// `eye`, `distance` from its centre: whether the line from the eye to
/// some point of it can pass over the earth.
///
/// The earth is taken as a ball about its centre inside everything such
/// a line could meet: the smallest the WGS 84 ellipsoid is over the
/// stretch of the earth the line passes over, which is between the
/// directions of the eye and of the sphere seen from the earth's centre
/// (`smallest_radius`), less the depth of the lowest ground there is
/// (`LOWEST`). A line passes over that ball only if the sphere is no
/// farther than the eye's horizon plus the distance from which the
/// sphere's top could peek over it. So it errs on the side of drawing at
/// any latitude, from the ground to orbit: under the ball's surface the
/// reach is nothing, and far out it is all of the near side. The page
/// draws the ground without refraction, so the horizon is the geometric
/// one; and a coarse tile's chord sags under the curve it spans, but
/// where it is drawn its samples are a few pixels apart, which is
/// centimetres of sag at the horizon, well inside the ground's depth
/// below the ellipsoid that the ball allows for nearly everywhere.
///
/// With the ground drawn known (`Ground`), near enough, the ground sets
/// it instead: `over_the_ground_drawn`.
fn this_side_of_the_horizon(eye: DVec3, distance: f64, volume: &Volume, ground: Option<&Ground>) -> bool {
    if let Some(ground) = ground
        && let Some(under) = &ground.under
        && under.eye == eye
        && distance + volume.radius <= Ground::FARTHEST
    {
        return over_the_ground_drawn(under, distance, volume, ground);
    }
    let (from_centre, top) = (eye.length(), volume.centre.length() + volume.radius);
    let sees_over = |earth: f64| {
        let reach = |from_centre: f64| (from_centre * from_centre - earth * earth).max(0.0).sqrt();
        distance - volume.radius <= reach(from_centre) + reach(top)
    };
    // The larger the ball, the less is seen over it: what is seen over the
    // largest there is, or not over the smallest, needs no radius worked out.
    if sees_over(WGS84.a + LOWEST + CLEAR) {
        return true;
    }
    if !sees_over(WGS84.a * (1.0 - WGS84.f) + LOWEST - CLEAR) {
        return false;
    }
    sees_over(smallest_radius(eye, volume.centre, volume.radius) + LOWEST)
}

/// `this_side_of_the_horizon` with the ground drawn known (`Ground`):
/// the ball is the sphere `Under` about the eye, inside the ellipsoid
/// for `Ground::FARTHEST` around, lowered by the lowest of the ground
/// drawn within the line's reach, which stands as high over that sphere
/// at least. The volume's top is its box's where it has one. Whatever is
/// over that horizon is behind the ground the picture draws, and none of
/// it would be seen.
fn over_the_ground_drawn(under: &Under, distance: f64, volume: &Volume, ground: &Ground) -> bool {
    let from = volume.centre - under.centre;
    let length = from.length();
    let up = from / length.max(1.0);
    // A metre for a point of the box off the line through its middle,
    // which stands higher by the square of its offset over twice the
    // radius: 2.5 cm a kilometre off.
    let top = (length + volume.extent(up) + 1.0).min(length + volume.radius);
    // A point of the line is no farther from the eye than the volume's
    // far side, and the ground under it no farther than that and its
    // height over the lowest there is.
    let eye = under.eye.distance(under.centre);
    let height = |radius: f64| radius - under.radius - LOWEST;
    let within = distance + volume.radius + height(eye).max(height(top)).max(0.0);
    let ball = under.radius + ground.lowest_within(within);
    let reach = |from_centre: f64| (from_centre * from_centre - ball * ball).max(0.0).sqrt();
    distance - volume.radius <= reach(eye) + reach(top)
}

/// The sphere the ground drawn sets the horizon on, for one eye: it
/// touches the ellipsoid under the eye and curves as much as the
/// ellipsoid does where it curves most within `Ground::FARTHEST` (the
/// meridian's radius of curvature at the latitude there nearest the
/// equator), so that the ellipsoid stands on or above it all that way.
#[derive(Clone, Debug)]
struct Under {
    eye: DVec3,
    centre: DVec3,
    radius: f64,
}

impl Under {
    fn new(eye: DVec3) -> Under {
        let at = geodesy::from_ecef(eye);
        let normal = DVec3::new(at.lat.cos() * at.lon.cos(), at.lat.cos() * at.lon.sin(), at.lat.sin());
        let spread = Ground::FARTHEST / (WGS84.a * (1.0 - WGS84.f));
        let (south, north) = (at.lat - spread, at.lat + spread);
        let flattest = if south <= 0.0 && north >= 0.0 { 0.0 } else { south.abs().min(north.abs()) };
        let e2 = WGS84.f * (2.0 - WGS84.f);
        let radius = WGS84.a * (1.0 - e2) / (1.0 - e2 * flattest.sin().powi(2)).powf(1.5);
        Under { eye, centre: eye - normal * (at.height + radius), radius }
    }
}

/// The ground the page draws about the eye, for the horizon
/// (`View::ground`): how low it goes within each distance of the eye, as
/// the drawn surface stands, below its samples by the chord of the
/// earth's curve its triangles cut. A line from the eye that passes
/// under the lowest of the ground within its length crosses that ground
/// first, which is drawn, and hides what is beyond: the terrain, the
/// water and their tiles' skirts are the picture's nearest surface along
/// it.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    /// Distances from the eye, nearest first, each with the lowest of the
    /// ground at most that far, m above the WGS 84 ellipsoid: never
    /// rising.
    within: Vec<(f64, f64)>,
    under: Option<Under>,
}

impl Ground {
    /// How far off a volume and all of it may be for the ground drawn
    /// to set its horizon, m: within it the ellipsoid's curve is held by
    /// `Under`'s; beyond it the lowest ground on earth sets it.
    pub const FARTHEST: f64 = 300_000.0;

    /// From the eye, and each piece of ground drawn: how near the eye it
    /// comes, m, and the lowest of its surface as drawn, m above the
    /// ellipsoid.
    pub fn new(eye: DVec3, pieces: impl IntoIterator<Item = (f64, f64)>) -> Ground {
        let mut pieces: Vec<(f64, f64)> = pieces.into_iter().collect();
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut within: Vec<(f64, f64)> = Vec::with_capacity(pieces.len());
        for (near, low) in pieces {
            let low = within.last().map_or(low, |&(_, before)| low.min(before));
            within.push((near, low));
        }
        Ground { within, under: Some(Under::new(eye)) }
    }

    /// The lowest of the ground drawn within `distance` of the eye, m
    /// above the ellipsoid; the lowest on earth (`LOWEST`) where none is
    /// known to be drawn, or none is that near.
    pub fn lowest_within(&self, distance: f64) -> f64 {
        let n = self.within.partition_point(|&(near, _)| near <= distance);
        if n == 0 { LOWEST } else { self.within[n - 1].1.max(LOWEST) }
    }
}

/// The smallest the WGS 84 ellipsoid's radius is over the stretch of the
/// earth a line from `eye` to some point within `radius` of `centre`
/// passes over: at the highest latitude, north or south, of the great
/// circle's arc between the two as seen from the earth's centre, and
/// further by the angle the sphere spans from there. The line goes from
/// the eye's direction to the point's and no further round, so nothing
/// outside that stretch is under it.
fn smallest_radius(eye: DVec3, centre: DVec3, radius: f64) -> f64 {
    let (major, minor) = (WGS84.a, WGS84.a * (1.0 - WGS84.f));
    let at_latitude = |latitude: f64| {
        let sin2 = latitude.sin().powi(2);
        1.0 / ((1.0 - sin2) / (major * major) + sin2 / (minor * minor)).sqrt()
    };
    let (u, v) = (eye.normalize_or(DVec3::Z), centre.normalize_or(DVec3::Z));
    let mut highest = u.z.abs().max(v.z.abs());
    let normal = u.cross(v);
    if normal.length() > 1e-12 {
        let normal = normal.normalize();
        // The great circle's highest point, and its lowest: on the arc
        // between u and v if each is on the near side of both ends.
        let top = (DVec3::Z - normal * normal.z).normalize_or_zero();
        for w in [top, -top] {
            if u.cross(w).dot(normal) >= 0.0 && w.cross(v).dot(normal) >= 0.0 {
                highest = highest.max(w.z.abs());
            }
        }
    }
    let spread = (radius / centre.length().max(radius)).clamp(0.0, 1.0).asin();
    at_latitude((highest.clamp(0.0, 1.0).asin() + spread).min(std::f64::consts::FRAC_PI_2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::Obb;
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

    /// With the ground drawn known, a container yard 10 m high and 1 km
    /// across, 42 km off over the sea, is under the horizon of an eye 5 m
    /// over the water, as the earth puts it; and 15 km off it is not. With
    /// the lowest ground on earth taken instead, both are drawn.
    #[test]
    fn the_ground_drawn_puts_the_horizon_where_the_earth_does() {
        let (lat, lon) = (37.46, -122.11);
        let eye = at(lat, lon, 5.0);
        let ground = std::sync::Arc::new(Ground::new(eye, [(0.0, 0.0)]));
        let yard = |km: f64| {
            let centre = at(lat + km / 111.0, lon, 5.0);
            let up = centre.normalize();
            let east = DVec3::Z.cross(up).normalize();
            let north = up.cross(east);
            Volume::obb(Obb { centre, half: [east * 500.0, north * 500.0, up * 5.0] }, 710.0)
        };
        let view = View { cull: Cull::All, horizon: Some(eye), ground: Some(ground), eye, focal: 1000.0 };
        assert!(!view.sees(&yard(42.0)));
        assert!(view.sees(&yard(15.0)));
        let anywhere = View { ground: None, ..view.clone() };
        assert!(anywhere.sees(&yard(42.0)));
        // No ground known that near: the lowest on earth.
        let far = View { ground: Some(std::sync::Arc::new(Ground::new(eye, [(60_000.0, 0.0)]))), ..view };
        assert!(far.sees(&yard(42.0)));
    }

    #[test]
    fn the_horizon_hides_what_is_beyond_it_from_the_ground_to_orbit() {
        // The ground is taken to be as low as the Dead Sea's shore: from
        // 2 m up, the horizon is 83 km off, and a point on the ground
        // peeks over it from 83 km more, or a little more where the
        // ellipsoid there stands higher than at the eye.
        for (lat, lon) in [(90.0, 0.0), (37.0, -122.0), (0.0, 179.9), (-60.0, 30.0)] {
            let from = at(lat, lon, 2.0);
            let view = View { cull: Cull::All, horizon: Some(from), ground: None, eye: from, focal: 1000.0 };
            // 150 km and 230 km along the earth, towards the equator or
            // east.
            let along = |km: f64, east: bool| {
                let degrees = km / 111.2;
                if east {
                    let g = geodesy::from_ecef(from);
                    at(lat.clamp(-89.0, 89.0), g.lon.to_degrees() + degrees / g.lat.cos().max(0.017), 0.0)
                } else if lat > 0.0 {
                    at(lat - degrees, lon, 0.0)
                } else {
                    at(lat + degrees, lon, 0.0)
                }
            };
            for east in [false, true] {
                if lat == 90.0 && east {
                    continue;
                }
                assert!(view.sees(&Volume::sphere(along(150.0, east), 1.0)), "{lat} {lon} {east}");
                assert!(!view.sees(&Volume::sphere(along(230.0, east), 1.0)), "{lat} {lon} {east}");
                // A mountain top 3 km up there is seen.
                let top = along(230.0, east);
                assert!(view.sees(&Volume::sphere(top + top.normalize() * 3000.0, 1.0)), "{lat} {lon} {east}");
            }
        }
        // From 100 km up the horizon is 1130 km off, and more.
        let high = at(90.0, 0.0, 100_000.0);
        let view = View { cull: Cull::All, horizon: Some(high), ground: None, eye: high, focal: 1000.0 };
        assert!(view.sees(&Volume::sphere(at(81.0, 0.0, 0.0), 1.0)));
        assert!(!view.sees(&Volume::sphere(at(78.0, 0.0, 0.0), 1.0)));
        // From the moon's distance, the near side.
        let far = at(90.0, 0.0, 384_000_000.0);
        let view = View { horizon: Some(far), ..view };
        assert!(view.sees(&Volume::sphere(at(1.0, 58.0, 0.0), 1.0)));
        assert!(!view.sees(&Volume::sphere(at(-10.0, 58.0, 0.0), 1.0)));
        // Whatever the line passes over, the ball is inside the earth: no
        // point of the ellipsoid less `LOWEST` on the way is under it.
        let eye = at(37.0, -122.0, 10_000.0);
        for target in [at(40.0, -110.0, 0.0), at(-20.0, 100.0, 0.0), at(80.0, 60.0, 0.0), at(37.0, 58.0, 0.0)] {
            let ball = smallest_radius(eye, target, 0.0) + LOWEST;
            for n in 0..=100 {
                // The ellipsoid's radius under the line, less `LOWEST`.
                let d = eye.lerp(target, n as f64 / 100.0).normalize();
                let (a, b) = (WGS84.a, WGS84.a * (1.0 - WGS84.f));
                let ground = 1.0 / ((d.x * d.x + d.y * d.y) / (a * a) + d.z * d.z / (b * b)).sqrt() + LOWEST;
                assert!(ball <= ground + 1e-6, "{ball} over {ground}");
            }
        }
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
        let view = View { cull, horizon: None, ground: None, eye: centre, focal: 1000.0 };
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
