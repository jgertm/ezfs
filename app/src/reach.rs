//! What the buildings' reach costs here and now (`render::scale`,
//! "Reach"), and how far the air lets it go. The controller is told,
//! for each step of `render::scale::REACH`, the share of the budget
//! the buildings would take (`scale::Input::Cost`).
//!
//! **The cost** of a step is that of the tiles a picture at it would
//! draw (`buildings::Buildings::cost`): their triangles and their
//! bytes (`share`). **The budget** is what a dense city costs at full
//! detail without the reach, on a picture as tall (`budget`): a device
//! that draws a city draws as much elsewhere. So a sparse place reaches
//! out as far as a city costs, and a city does not reach out at all.
//! Memory and frame time go with these, and the frame time is the
//! controller's own measure besides.
//!
//! **Here and ahead.** Each step is measured from the eye, and from
//! where the aircraft will be in `LOOK_AHEAD` along its track, looking
//! the same way; the larger counts. A flight towards a city steps in
//! before it gets there.
//!
//! **The air.** A step whose houses would fade out past where the air
//! lets anything be seen is not taken (`seen`).
//!
//! The steps are measured one a frame in turn (`Gauge`): a walk of the
//! tree is a fraction of a millisecond, and twelve in one frame are not.

use render::scale::REACH;

/// Where the cost of the reach is measured from besides the eye: this
/// far ahead along the track, s. At Mach 2 that is 7 km, at 172 knots
/// 900 m. Longer than a step takes to ease in and its tiles to come.
pub const LOOK_AHEAD: f64 = 10.0;

/// How fast the reach drawn follows the level's, s: the time for it to
/// go the most of the way, as a fade.
pub const EASE: f64 = 0.5;

/// What the buildings at a reach cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    pub tiles: f64,
    pub triangles: f64,
    pub bytes: f64,
}

/// What a dense city costs at full detail without the reach on a
/// picture `pixels` high (`Eye::pixels`): `CITY`, between its heights
/// as a power of the height, and as at its least and most outside them.
pub fn budget(pixels: f64) -> Cost {
    let p = pixels.max(1.0);
    let n = CITY.iter().position(|(rows, _)| *rows >= p).unwrap_or(CITY.len() - 1).max(1);
    let ((r0, c0), (r1, c1)) = (CITY[n - 1], CITY[n]);
    let t = ((p.clamp(CITY[0].0, CITY[CITY.len() - 1].0) / r0).ln() / (r1 / r0).ln()).clamp(0.0, 1.0);
    let between = |a: f64, b: f64| a * (b / a).powf(t);
    Cost { tiles: between(c0.tiles, c1.tiles), triangles: between(c0.triangles, c1.triangles), bytes: between(c0.bytes, c1.bytes) }
}

/// The city: the middle of San Francisco from 450 m over SoMa, looking
/// north-north-east to the Financial District, at full detail without
/// the reach, by the picture's height. Measured with
/// `app/tests/headless_reach.rs`, `costs`, on 2026-12-23. At 800 rows
/// it is that at 720, and at 1080 its bytes are, the more: a budget does
/// not fall as the picture grows.
pub const CITY: [(f64, Cost); 5] = [
    (720.0, Cost { tiles: 85.0, triangles: 262530.0, bytes: 476100.0 }),
    (800.0, Cost { tiles: 85.0, triangles: 262530.0, bytes: 476100.0 }),
    (1080.0, Cost { tiles: 91.0, triangles: 266540.0, bytes: 476100.0 }),
    (1440.0, Cost { tiles: 118.0, triangles: 416870.0, bytes: 795300.0 }),
    (2160.0, Cost { tiles: 162.0, triangles: 667376.0, bytes: 1166200.0 }),
];

/// The share of `budget` that `cost` takes: of its triangles, which go
/// with the GPU's memory and time, and its bytes, which go with the
/// network and the page's time to read and mesh them, the most. The
/// tiles are not counted: a tile is 16 bytes of the arenas and adds no
/// draw, and sparse country has many tiles that hold few buildings.
pub fn share(cost: &Cost, budget: &Cost) -> f64 {
    (cost.triangles / budget.triangles).max(cost.bytes / budget.bytes)
}

/// The most reach whose houses fade out within what the air lets be
/// seen, from `height` m above the ground, on a picture `pixels` high
/// of `fov_y` radians, in air of `visibility` m at the ground whose
/// haze thins with `scale_height` m.
///
/// The visibility is the range at which a black object's contrast
/// against the sky falls to 5% (`sim::atmosphere::VISIBILITY_CONTRAST`,
/// WMO's meteorological optical range); a house, less dark, goes
/// sooner. Looking down from `height`, the haze thins as exp(-z/H)
/// along the path, and the range is the visibility over the mean
/// density, H/h (1 - exp(-h/H)), along it. A low building has faded
/// where a pixel is 25.6 m times the reach (landmark.wgsl); at a range
/// L a pixel is L 2 tan(fov/2) / pixels.
pub fn seen(pixels: f64, fov_y: f64, visibility: f64, scale_height: f64, height: f64) -> f64 {
    let h = height.max(1.0) / scale_height.max(1.0);
    let thinning = if h < 1e-6 { 1.0 } else { (1.0 - (-h).exp()) / h };
    let range = visibility / thinning;
    range * 2.0 * (fov_y / 2.0).tan() / (FADED * pixels.max(1.0))
}

/// Where a low building has faded, m to a pixel at a reach of 1
/// (landmark.wgsl).
pub const FADED: f64 = 25.6;

/// The reach drawn `dt` s after `from`, following `to`: an easing in
/// proportion, so that each step fades in the same time.
pub fn ease(from: f64, to: f64, dt: f64) -> f64 {
    if !(from > 0.0) || !dt.is_finite() {
        return to;
    }
    let left = (-dt.max(0.0) / EASE).exp();
    let eased = to * (from / to).powf(left);
    // Within half a percent the fade has no step left to show.
    if (eased / to - 1.0).abs() < 5e-3 { to } else { eased }
}

/// The steps measured so far in a round: each step from the eye and
/// from ahead, one a frame.
#[derive(Clone, Debug)]
pub struct Gauge {
    next: usize,
    shares: [f64; REACH.len()],
}

impl Default for Gauge {
    fn default() -> Gauge {
        Gauge { next: 0, shares: [0.0; REACH.len()] }
    }
}

impl Gauge {
    /// The measure due this frame: the step, and whether from ahead.
    pub fn due(&self) -> (usize, bool) {
        (self.next / 2, self.next % 2 == 1)
    }

    /// Takes the share the measure due came to; at the end of a round,
    /// says each step's, the most of here and ahead.
    pub fn record(&mut self, share: f64) -> Option<[f64; REACH.len()]> {
        let (step, ahead) = self.due();
        self.shares[step] = if ahead { self.shares[step].max(share) } else { share };
        self.next += 1;
        if self.next < 2 * REACH.len() {
            return None;
        }
        self.next = 0;
        Some(self.shares)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The budget is the city's at its heights, and grows between them.
    #[test]
    fn the_budget_is_the_city_s() {
        let near = |a: Cost, b: Cost| (a.triangles / b.triangles - 1.0).abs() < 1e-9 && (a.bytes / b.bytes - 1.0).abs() < 1e-9;
        assert!(near(budget(1080.0), CITY[2].1));
        assert!(near(budget(400.0), CITY[0].1));
        assert!(near(budget(4000.0), CITY[4].1));
        let mid = budget(1800.0).triangles;
        assert!(mid > CITY[3].1.triangles && mid < CITY[4].1.triangles);
    }

    #[test]
    fn ease_comes_to_the_step() {
        let mut r = 1.0;
        for _ in 0..120 {
            r = ease(r, 1.2, 1.0 / 60.0);
        }
        assert_eq!(r, 1.2);
        assert!(ease(1.0, 2.0, 0.1) > 1.0 && ease(1.0, 2.0, 0.1) < 1.2);
    }

    /// On a clear day the air hides nothing a Deck reaches; in haze of
    /// 8 km at the ground it does.
    #[test]
    fn the_air_bounds_the_reach_only_in_haze() {
        let fov = 70f64.to_radians();
        assert!(seen(800.0, fov, 32_000.0, 1200.0, 300.0) > 1.25);
        assert!(seen(800.0, fov, 8000.0, 1200.0, 300.0) < 1.25);
        // From high up the haze is below.
        assert!(seen(800.0, fov, 8000.0, 1200.0, 6000.0) > seen(800.0, fov, 8000.0, 1200.0, 300.0) * 3.0);
    }

    #[test]
    fn the_gauge_takes_the_most_of_here_and_ahead() {
        let mut g = Gauge::default();
        let mut out = None;
        for n in 0..2 * REACH.len() {
            out = g.record(if n % 2 == 1 { 0.5 } else { 0.25 + n as f64 });
        }
        let out = out.expect("a round");
        assert_eq!(out[0], 0.5);
        assert_eq!(out[1], 2.25);
    }
}
