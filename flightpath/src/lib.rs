//! A path over the earth with the time at each of its points, as plain
//! data: `Point` and `Path`. What makes one (a recorded flight) converts
//! its units and datums; what flies one (`session::fms`) asks where it is
//! at a time (`Path::at`).

use geodesy::{Geodetic, from_ecef, ned_frame, to_ecef};
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// One point of a path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// UTC, seconds since 1970 as POSIX counts them (`sky::time`).
    pub utc: f64,
    /// WGS 84 latitude and longitude, rad.
    pub lat: f64,
    pub lon: f64,
    /// Above the WGS 84 ellipsoid, m.
    pub height: f64,
    pub on_ground: bool,
    /// m/s.
    #[serde(default)]
    pub true_airspeed: Option<f64>,
    /// Over the ground, rad clockwise from true north.
    #[serde(default)]
    pub track: Option<f64>,
    /// m/s, positive up.
    #[serde(default)]
    pub vertical_speed: Option<f64>,
    /// rad, positive to the right.
    #[serde(default)]
    pub bank: Option<f64>,
}

impl Point {
    /// A point in the air with nothing but its place and its time.
    pub fn new(utc: f64, at: Geodetic) -> Point {
        Point { utc, lat: at.lat, lon: at.lon, height: at.height, on_ground: false, true_airspeed: None, track: None, vertical_speed: None, bank: None }
    }

    fn place(&self) -> Geodetic {
        Geodetic { lat: self.lat, lon: self.lon, height: self.height }
    }
}

/// Two points or more, their times increasing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Point>", into = "Vec<Point>")]
pub struct Path {
    points: Vec<Point>,
}

/// Where a path is at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    pub place: Geodetic,
    /// Over the ground, north, east and down there, m/s.
    pub velocity: DVec3,
    /// Between two points on the ground.
    pub on_ground: bool,
}

impl TryFrom<Vec<Point>> for Path {
    type Error = String;

    fn try_from(points: Vec<Point>) -> Result<Path, String> {
        Path::new(points)
    }
}

impl From<Path> for Vec<Point> {
    fn from(path: Path) -> Vec<Point> {
        path.points
    }
}

impl Path {
    pub fn new(points: Vec<Point>) -> Result<Path, String> {
        if points.len() < 2 {
            return Err(format!("a path of {} points", points.len()));
        }
        let given = |p: &Point| [p.true_airspeed, p.track, p.vertical_speed, p.bank].into_iter().flatten().all(f64::is_finite);
        let sound = |p: &Point| p.utc.is_finite() && p.height.is_finite() && p.lat.abs() <= std::f64::consts::FRAC_PI_2 && p.lon.is_finite() && given(p);
        if let Some(i) = points.iter().position(|p| !sound(p)) {
            return Err(format!("point {i} is no place at a time: {:?}", points[i]));
        }
        if let Some(i) = points.windows(2).position(|w| w[1].utc <= w[0].utc) {
            return Err(format!("point {} is not after the one before it", i + 1));
        }
        Ok(Path { points })
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// The first time and the last.
    pub fn span(&self) -> (f64, f64) {
        (self.points[0].utc, self.points[self.points.len() - 1].utc)
    }

    /// Whether a point on the ground comes within `seconds` of `utc`.
    pub fn lands_within(&self, utc: f64, seconds: f64) -> bool {
        let next = self.points.partition_point(|p| p.utc < utc);
        self.points[next..].iter().take_while(|p| p.utc <= utc + seconds).any(|p| p.on_ground)
    }

    /// Where the path is at `utc`; before its start and after its end,
    /// at that end, with the velocity there.
    ///
    /// Over the ground it is the cubic through each two points with their
    /// velocities (Hermite's), found in ECEF and set back on the ellipsoid,
    /// so that a leg of an hour is a great circle and the date line and the
    /// poles are places like others. The velocity at a point is that of the
    /// parabola through it and its neighbours. The height is a cubic of its
    /// own whose slopes keep it between those of the two points (Fritsch
    /// and Butland, "A method for constructing local monotone piecewise
    /// cubic interpolants", SIAM J. Sci. Stat. Comput. 5(2), 1984).
    pub fn at(&self, utc: f64) -> At {
        let (first, last) = self.span();
        let utc = utc.clamp(first, last);
        let i = self.points.partition_point(|p| p.utc <= utc).clamp(1, self.points.len() - 1) - 1;
        let (a, b) = (&self.points[i], &self.points[i + 1]);
        let span = b.utc - a.utc;
        let s = (utc - a.utc) / span;
        // Hermite's four and their slopes in time.
        let (s2, s3) = (s * s, s * s * s);
        let basis = [2.0 * s3 - 3.0 * s2 + 1.0, (s3 - 2.0 * s2 + s) * span, 3.0 * s2 - 2.0 * s3, (s3 - s2) * span];
        let slopes = [6.0 * (s2 - s) / span, 3.0 * s2 - 4.0 * s + 1.0, 6.0 * (s - s2) / span, 3.0 * s2 - 2.0 * s];

        let surface = |p: &Point| to_ecef(Geodetic { height: 0.0, ..p.place() });
        let ends = [surface(a), self.velocity(i, surface), surface(b), self.velocity(i + 1, surface)];
        let sum = |w: [f64; 4]| ends.iter().zip(w).map(|(v, w)| *v * w).sum::<DVec3>();
        let under = from_ecef(sum(basis));
        // The cubic of a long leg leaves the ellipsoid a little: its place
        // is the one on it, and its speed there is as much more or less.
        let chord = sum(slopes);
        let raised = geodesy::WGS84.a / (geodesy::WGS84.a + under.height);

        let heights = [a.height, self.climb(i), b.height, self.climb(i + 1)];
        let line = |w: [f64; 4]| heights.iter().zip(w).map(|(v, w)| v * w).sum::<f64>();
        let place = Geodetic { height: line(basis), ..under };
        let along = ned_frame(under.lat, under.lon).conjugate() * chord * raised * (1.0 + place.height / geodesy::WGS84.a);
        At { place, velocity: DVec3::new(along.x, along.y, -line(slopes)), on_ground: a.on_ground && b.on_ground }
    }

    /// The velocity over the ellipsoid at the `i`th point, ECEF.
    fn velocity(&self, i: usize, surface: impl Fn(&Point) -> DVec3) -> DVec3 {
        let p = &self.points;
        // Along the great circle from the `i`th to the `j`th point, at
        // the `i`th, going forward in time.
        let leg = |i: usize, j: usize| {
            let (from, to) = (surface(&p[i]), surface(&p[j]));
            let across = to - from * (to.dot(from) / from.length_squared());
            let angle = across.length().atan2(to.dot(from) / from.length());
            across.normalize_or_zero() * (from.length() * angle / (p[j].utc - p[i].utc))
        };
        match i {
            0 => leg(0, 1),
            i if i + 1 == p.len() => leg(i, i - 1),
            i => {
                let (before, after) = (p[i].utc - p[i - 1].utc, p[i + 1].utc - p[i].utc);
                (leg(i, i - 1) * after + leg(i, i + 1) * before) / (before + after)
            }
        }
    }

    /// The climb at the `i`th point, m/s: none at a top or a bottom.
    fn climb(&self, i: usize) -> f64 {
        let p = &self.points;
        let leg = |i: usize| (p[i + 1].height - p[i].height) / (p[i + 1].utc - p[i].utc);
        match i {
            0 => leg(0),
            i if i + 1 == p.len() => leg(i - 1),
            i => {
                let (before, after) = (p[i].utc - p[i - 1].utc, p[i + 1].utc - p[i].utc);
                let (d0, d1) = (leg(i - 1), leg(i));
                let share = (1.0 + after / (before + after)) / 3.0;
                if d0 * d1 > 0.0 { d0 * d1 / (share * d1 + (1.0 - share) * d0) } else { 0.0 }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(points: &[(f64, f64, f64, f64)]) -> Path {
        Path::new(points.iter().map(|&(t, lat, lon, h)| Point::new(t, Geodetic::from_degrees(lat, lon, h))).collect()).unwrap()
    }

    fn apart(a: Geodetic, b: Geodetic) -> f64 {
        to_ecef(a).distance(to_ecef(b))
    }

    #[test]
    fn it_goes_through_its_points_and_its_velocity_is_its_motion() {
        // A turn across the date line, with a climb that ends.
        let p = path(&[(0.0, 10.0, 179.98, 1000.0), (10.0, 10.0, 179.995, 1050.0), (14.0, 10.004, -179.997, 1080.0), (30.0, 10.02, -179.99, 1080.0), (31.0, 10.0215, -179.99, 1070.0)]);
        for q in p.points() {
            assert!(apart(p.at(q.utc).place, q.place()) < 1e-3);
        }
        for i in 1..310 {
            let t = i as f64 * 0.1;
            let (before, now, after) = (p.at(t - 1e-3), p.at(t), p.at(t + 1e-3));
            let frame = ned_frame(now.place.lat, now.place.lon).conjugate();
            let moved = frame * (to_ecef(after.place) - to_ecef(before.place)) / 2e-3;
            // At a point the acceleration jumps: 10 m/s^2 for a millisecond.
            assert!((moved - now.velocity).length() < 0.05, "{t}: {moved} against {}", now.velocity);
            assert!((1000.0..=1080.0).contains(&now.place.height), "{t}: {}", now.place.height);
        }
        let end = p.at(1e9);
        assert!(apart(end.place, p.points()[4].place()) < 1e-3);
        let landed = Path::new(vec![p.points()[0], Point { on_ground: true, ..p.points()[1] }]).unwrap();
        assert!(landed.lands_within(0.0, 10.0) && !landed.lands_within(0.0, 9.0) && !p.lands_within(0.0, 100.0));
    }

    #[test]
    fn a_leg_of_hours_is_the_great_circle_at_its_height() {
        // San Francisco to Tokyo at 10 km in ten hours.
        let p = path(&[(0.0, 37.6, -122.4, 10_000.0), (36_000.0, 35.5, 139.8, 10_000.0)]);
        let normal = to_ecef(p.at(0.0).place).cross(to_ecef(p.at(36_000.0).place)).normalize();
        let mut last = p.at(0.0).place;
        for i in 1..=100 {
            let now = p.at(i as f64 * 360.0);
            assert!((now.place.height - 10_000.0).abs() < 1e-6);
            // The normal section's plane, near enough on the ellipsoid.
            assert!((to_ecef(now.place).normalize().dot(normal)).abs() < 0.002);
            // At one speed all the way: the earth's curvature differs
            // by less than a hundredth.
            assert!((now.velocity.length() - 8270.0e3 / 36_000.0).abs() < 4.0, "{:?}", now.velocity);
            assert!((apart(now.place, last) / 360.0 - now.velocity.length()).abs() < 1.0);
            last = now.place;
        }
        assert!(last.lat < 36f64.to_radians());
        assert!(p.at(18_000.0).place.lat > 47f64.to_radians(), "over the Aleutians");
    }

    #[test]
    fn it_refuses_what_is_no_path_and_reads_what_it_writes() {
        let at = Geodetic::from_degrees(1.0, 2.0, 3.0);
        assert!(Path::new(vec![Point::new(0.0, at)]).is_err());
        assert!(Path::new(vec![Point::new(0.0, at), Point::new(0.0, at)]).is_err());
        assert!(Path::new(vec![Point::new(0.0, at), Point { height: f64::NAN, ..Point::new(1.0, at) }]).is_err());
        assert!(Path::new(vec![Point::new(0.0, at), Point { bank: Some(f64::NAN), ..Point::new(1.0, at) }]).is_err());
        let p = Path::new(vec![Point::new(0.0, at), Point { on_ground: true, bank: Some(0.1), ..Point::new(1.0, at) }]).unwrap();
        assert_eq!(Path::try_from(Vec::from(p.clone())).unwrap(), p);
    }
}
