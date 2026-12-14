//! A line on the ellipsoid to measure along and across: a road's
//! centreline as mapped, then the middle of a deck as surveyed.
//!
//! Everything is worked out in WGS 84's earth-centred axes. Distances
//! along the line are sums of chords between points a few metres apart
//! on the ellipsoid, which are the distances on the ellipsoid to a part
//! in a million million; nothing is flattened onto a plane.

use geodesy::Geodetic;
use glam::DVec3;
use landmark::bridge::up;

#[derive(Clone, Debug)]
pub struct Axis {
    /// The line's points, on the ellipsoid, ECEF.
    feet: Vec<DVec3>,
    /// The distance along the line to each, m.
    stations: Vec<f64>,
}

/// The point of the ellipsoid under a point.
fn foot(p: DVec3) -> DVec3 {
    geodesy::to_ecef(Geodetic { height: 0.0, ..geodesy::from_ecef(p) })
}

/// A point of the line and the level axes there.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub foot: DVec3,
    pub right: DVec3,
    pub up: DVec3,
}

impl Axis {
    /// The line through `points`, heights ignored, with its first point
    /// at `first_station`.
    pub fn new(points: &[Geodetic], first_station: f64) -> Axis {
        let feet: Vec<DVec3> = points
            .iter()
            .map(|&g| geodesy::to_ecef(Geodetic { height: 0.0, ..g }))
            .collect();
        let mut stations = vec![first_station];
        for pair in feet.windows(2) {
            stations.push(stations[stations.len() - 1] + pair[0].distance(pair[1]));
        }
        Axis { feet, stations }
    }

    /// The station a share `t` of the way along segment `n`, from point
    /// `n` to point `n + 1`.
    pub fn along(&self, n: usize, t: f64) -> f64 {
        self.stations[n] + t * (self.stations[n + 1] - self.stations[n])
    }

    pub fn first(&self) -> f64 {
        self.stations[0]
    }

    pub fn last(&self) -> f64 {
        self.stations[self.stations.len() - 1]
    }

    /// The line's points as positions.
    pub fn points(&self) -> Vec<Geodetic> {
        self.feet.iter().map(|&p| geodesy::from_ecef(p)).collect()
    }

    /// The segment a station is on and how far along it, from 0 to 1;
    /// beyond the ends, the end segment carried on.
    fn segment(&self, station: f64) -> (usize, f64) {
        let n = self.stations.partition_point(|&s| s <= station).clamp(1, self.stations.len() - 1) - 1;
        (n, (station - self.stations[n]) / (self.stations[n + 1] - self.stations[n]))
    }

    pub fn frame(&self, station: f64) -> Frame {
        let (n, t) = self.segment(station);
        let foot = foot(self.feet[n].lerp(self.feet[n + 1], t));
        let up = up(geodesy::from_ecef(foot));
        let chord = self.feet[n + 1] - self.feet[n];
        let along = (chord - up * chord.dot(up)).normalize();
        Frame { foot, right: along.cross(up), up }
    }

    /// The position at a station and an offset to the right, on the ellipsoid.
    pub fn position(&self, station: f64, offset: f64) -> Geodetic {
        let frame = self.frame(station);
        Geodetic { height: 0.0, ..geodesy::from_ecef(frame.foot + frame.right * offset) }
    }

    /// The station and offset of a position: of the point of the line
    /// nearest to it.
    pub fn locate(&self, lat: f64, lon: f64) -> (f64, f64) {
        let g = Geodetic { lat, lon, height: 0.0 };
        let (p, up) = (geodesy::to_ecef(g), up(g));
        // The nearest of every eighth point, then the segments around it.
        const STRIDE: usize = 8;
        let coarse = (0..self.feet.len())
            .step_by(STRIDE)
            .min_by(|&a, &b| self.feet[a].distance_squared(p).total_cmp(&self.feet[b].distance_squared(p)))
            .unwrap_or(0);
        let last = self.feet.len() - 2;
        let mut best = (f64::INFINITY, 0.0, 0.0);
        for n in coarse.saturating_sub(STRIDE + 1)..=(coarse + STRIDE).min(last) {
            let chord = self.feet[n + 1] - self.feet[n];
            let along = (chord - up * chord.dot(up)).normalize();
            let t = ((p - self.feet[n]).dot(along) / chord.dot(along)).clamp(
                if n == 0 { f64::NEG_INFINITY } else { 0.0 },
                if n == last { f64::INFINITY } else { 1.0 },
            );
            let off = p - self.feet[n].lerp(self.feet[n + 1], t);
            if off.length_squared() < best.0 {
                best = (
                    off.length_squared(),
                    self.stations[n] + t * (self.stations[n + 1] - self.stations[n]),
                    off.dot(along.cross(up)),
                );
            }
        }
        (best.1, best.2)
    }

    /// The same line with a point every `step` metres from station
    /// `from` to the last such at or before `to`; the stations are
    /// counted anew from `first_station`.
    pub fn resampled(&self, from: f64, to: f64, step: f64, first_station: f64) -> Axis {
        let count = ((to - from) / step + 1e-9).floor() as usize + 1;
        let points: Vec<Geodetic> = (0..count).map(|n| self.position(from + n as f64 * step, 0.0)).collect();
        Axis::new(&points, first_station)
    }

    /// The line with each point moved to the right by `offset` of its
    /// station.
    pub fn shifted(&self, offset: impl Fn(f64) -> f64) -> Axis {
        let points: Vec<Geodetic> = self.stations.iter().map(|&s| self.position(s, offset(s))).collect();
        Axis::new(&points, self.first())
    }

    /// The line carried on straight by `reach` metres at both ends.
    pub fn extended(&self, reach: f64, step: f64) -> Axis {
        let count = (reach / step).ceil() as usize;
        let (first, last) = (self.first(), self.last());
        let before = (1..=count).rev().map(|n| self.position(first - n as f64 * step, 0.0));
        let after = (1..=count).map(|n| self.position(last + n as f64 * step, 0.0));
        let points: Vec<Geodetic> = before.chain(self.points()).chain(after).collect();
        Axis::new(&points, first - count as f64 * step)
    }
}

/// The line midway between lines that run side by side the same way:
/// each is walked at the same share of its own length.
pub fn midway(lines: &[Axis], step: f64) -> Axis {
    let longest = lines.iter().map(|l| l.last() - l.first()).fold(0.0, f64::max);
    let count = (longest / step).ceil() as usize;
    let points: Vec<Geodetic> = (0..=count)
        .map(|n| {
            let share = n as f64 / count as f64;
            let mean = lines
                .iter()
                .map(|l| l.frame(l.first() + share * (l.last() - l.first())).foot)
                .sum::<DVec3>()
                / lines.len() as f64;
            Geodetic { height: 0.0, ..geodesy::from_ecef(mean) }
        })
        .collect();
    Axis::new(&points, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2 km north-east from near the Dumbarton Bridge, a point every 5 m.
    fn line() -> Axis {
        let local = geodesy::local(geodesy::to_ecef(Geodetic::from_degrees(37.5, -122.12, 0.0)));
        let points: Vec<Geodetic> = (0..=400)
            .map(|n| {
                let d = n as f64 * 5.0 / 2f64.sqrt();
                Geodetic { height: 0.0, ..geodesy::from_ecef(geodesy::to_ecef(local.offset(DVec3::new(d, d, 0.0)))) }
            })
            .collect();
        Axis::new(&points, 0.0)
    }

    #[test]
    fn a_position_is_found_where_it_was_put() {
        let axis = line();
        for (station, offset) in [(0.0, 0.0), (3.2, -11.0), (777.7, 42.0), (1999.0, -58.0), (-30.0, 5.0), (axis.last() + 40.0, -5.0)] {
            let g = axis.position(station, offset);
            let (s, o) = axis.locate(g.lat, g.lon);
            assert!((s - station).abs() < 1e-6 && (o - offset).abs() < 1e-6, "{station} {offset}: {s} {o}");
        }
    }

    /// A line of 2 km is a great-circle arc near enough: its ends are a
    /// chord apart, shorter than the way along by L³ / 24 R², and the
    /// earth is L² / 8 R below the chord in the middle.
    #[test]
    fn the_line_lies_on_a_curved_earth() {
        let axis = line();
        let (length, radius) = (axis.last(), 6_371_000.0);
        let (a, m, b) = (axis.frame(0.0), axis.frame(length / 2.0), axis.frame(length));
        let chord = a.foot.distance(b.foot);
        assert!((length - chord - length.powi(3) / (24.0 * radius * radius)).abs() < 1e-5, "{}", length - chord);
        let sag = (m.foot - (a.foot + b.foot) / 2.0).dot(m.up);
        assert!((sag - length * length / (8.0 * radius)).abs() < 2e-4, "{sag}");
    }

    #[test]
    fn lines_are_shifted_resampled_and_averaged() {
        let axis = line();
        let right = axis.shifted(|_| 10.0);
        let left = axis.shifted(|s| -4.0 - s / 1000.0);
        let g = right.position(500.0, 0.0);
        let (s, o) = axis.locate(g.lat, g.lon);
        assert!((s - 500.0).abs() < 1e-2 && (o - 10.0).abs() < 1e-6, "{s} {o}");

        let middle = midway(&[right, left], 5.0);
        let g = middle.position(1000.0, 0.0);
        let (s, o) = axis.locate(g.lat, g.lon);
        assert!((s - 1000.0).abs() < 0.1 && (o - 2.5).abs() < 0.01, "{s} {o}");

        let part = axis.resampled(102.5, 300.0, 10.0, -20.0);
        assert_eq!((part.first(), part.points().len()), (-20.0, 20));
        let g = part.position(0.0, 0.0);
        assert!((axis.locate(g.lat, g.lon).0 - 122.5).abs() < 1e-6);

        let longer = axis.extended(50.0, 5.0);
        assert!((longer.first() + 50.0).abs() < 1e-9 && (longer.last() - axis.last() - 50.0).abs() < 1e-6);
        let g = longer.position(-50.0, 0.0);
        assert!((axis.locate(g.lat, g.lon).0 + 50.0).abs() < 1e-6);
    }
}
