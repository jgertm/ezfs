//! When the sky-view table is kept from one frame to the next, and the
//! haze volume with it (aerial_perspective.wgsl): the two are made in
//! the same frame, for the same camera radius, planet radius and
//! exposure, and kept together.
//!
//! The table (atmosphere.wgsl, `sky_view_dir`; Hillaire 2020, section
//! 5.3) is the sky seen from the camera in every direction, its
//! azimuths measured from the sun's. It depends on the camera's height,
//! the size of the planet under it, the sun's elevation and light, the
//! air, and, through their light, the moon, the night sky, the city's
//! glow and the clouds. The renderer makes it again only when one of
//! them has changed enough to move some texel's luminance by more than
//! half a percent (`TOLERANCE`), or the horizon, where the table's rows
//! are gathered and a texel beside it goes from sky to ground with any
//! change of height, by more than `HORIZON_SHIFT`:
//!
//! - by day, the sun at least `DAY_ELEVATION` up, and no clouds: the
//!   moon's light and the night sky's are then less than a ten-thousandth
//!   of the sky's, the city's lights are off (`gpu::DAY_ELEVATION`), and
//!   the clouds' light is not bounded here;
//! - the sun's elevation within `sun_turn` of what the table was made
//!   for;
//! - the camera's height, at least `MIN_HEIGHT` above the sphere the sky
//!   is drawn on, within `CLIMB` of it in ln h, and the horizon's angle
//!   within `HORIZON_SHIFT`;
//! - the planet's radius under the camera within `RADIUS_DRIFT`, and
//!   the sun's light within `LIGHT_DRIFT`, relative;
//! - the air and the renderer's tuning as they were (`Renderer`
//!   forgets the table when either changes, or the scene is cut).
//!
//! The thresholds are held to the tolerance by
//! //render:sky_view_reuse_test, which integrates the sky on the CPU
//! (`sky::scattering`, the renderer's model) at each texel's direction
//! for the table as made and at the edge of every rule at once, from the
//! ground to 40 km, the sun from `DAY_ELEVATION` to the zenith, in clear
//! air and in haze. The same test holds the haze volume's light and
//! transmittance to the tolerance at its slices' distances. The exposure
//! is not among them: the tables keep the exposure they were made with,
//! which their readers divide by.

/// What a texel's luminance may change by while the table is kept.
pub const TOLERANCE: f64 = 0.005;

/// The least elevation of the sun, degrees, at which the table is kept:
/// `gpu::DAY_ELEVATION`, below which the city's lights may be on.
pub const DAY_ELEVATION: f64 = 3.0;

/// How far the camera's height h may change, in ln h (h at least
/// `MIN_HEIGHT`): the ground just below the horizon, seen at a grazing
/// angle, changes as h's ratio does.
pub const CLIMB: f64 = 0.0015;

/// The least height the rule takes, m: `gpu::MIN_HEIGHT`.
pub const MIN_HEIGHT: f64 = 0.1;

/// How far the horizon may move, rad: a fortieth of a pixel of the
/// user's canvas, 3024 pixels across a 60 degree view.
pub const HORIZON_SHIFT: f64 = 1e-5;

/// How far the planet's radius under the camera may change, m: the
/// ellipsoid's fitted sphere changes by about 0.2 m per km flown north
/// or south. Everything but the horizon (`HORIZON_SHIFT`) changes with
/// it by less than a millionth.
pub const RADIUS_DRIFT: f64 = 10.0;

/// How far the sun's light may change, relative, in each channel.
pub const LIGHT_DRIFT: f64 = 1e-4;

/// How far the sun's elevation may change, degrees, from `elevation`:
/// the sky changes faster the lower the sun (with the sun 3 degrees up,
/// by 1.1% for a hundredth of a degree in the most polluted air tested,
/// overhead by 0.06%).
pub fn sun_turn(elevation: f64) -> f64 {
    (0.0008 * elevation).min(0.025)
}

/// The horizon's angle from the zenith, rad, seen from `height` above
/// a planet of `radius`, m.
pub fn horizon(height: f64, radius: f64) -> f64 {
    std::f64::consts::PI - (radius / (radius + height.max(MIN_HEIGHT))).asin()
}

/// What the table is made for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Made {
    /// The camera's height above the sphere the sky is drawn on, m.
    pub height: f64,
    /// That sphere's radius, m.
    pub radius: f64,
    /// The sun's elevation, degrees.
    pub sun_elevation: f64,
    /// The sun's illuminance outside the air.
    pub sun_light: [f32; 3],
    /// Whether clouds are drawn.
    pub clouded: bool,
}

/// Whether a table made for `made` stands for the sky at `now` within
/// the tolerance.
pub fn holds(made: &Made, now: &Made) -> bool {
    let day = made.sun_elevation >= DAY_ELEVATION && now.sun_elevation >= DAY_ELEVATION && !made.clouded && !now.clouded;
    // Below the least height the rule takes, a change of height is not
    // seen by it.
    let high = made.height >= MIN_HEIGHT && now.height >= MIN_HEIGHT;
    let sun = (now.sun_elevation - made.sun_elevation).abs() <= sun_turn(made.sun_elevation.min(now.sun_elevation));
    let climb = (now.height / made.height).ln().abs() <= CLIMB;
    let horizon = (horizon(now.height, now.radius) - horizon(made.height, made.radius)).abs() <= HORIZON_SHIFT;
    let radius = (now.radius - made.radius).abs() <= RADIUS_DRIFT;
    let light = made.sun_light.iter().zip(&now.sun_light).all(|(a, b)| ((b - a).abs() as f64) <= LIGHT_DRIFT * (*a as f64).abs());
    day && high && sun && climb && horizon && radius && light
}

/// The heights furthest below and above `height` that `holds` keeps a
/// table made there for, the planet's radius the same.
pub fn kept_heights(height: f64, radius: f64) -> [f64; 2] {
    let h = height.max(MIN_HEIGHT);
    let beta = std::f64::consts::PI - horizon(h, radius);
    let by_horizon = |sign: f64| radius / (beta - sign * HORIZON_SHIFT).min(std::f64::consts::FRAC_PI_2).sin() - radius;
    let by_climb = |sign: f64| h * (sign * CLIMB).exp();
    [by_horizon(-1.0).max(by_climb(-1.0)).max(MIN_HEIGHT), by_horizon(1.0).min(by_climb(1.0))]
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f64 = 6_371_008.8;

    fn at(height: f64, sun_elevation: f64) -> Made {
        Made { height, radius: R, sun_elevation, sun_light: [1.0e5; 3], clouded: false }
    }

    #[test]
    fn the_rule_keeps_what_it_says() {
        for h in [0.1, 3.0, 100.0, 3000.0, 20000.0] {
            let [low, high] = kept_heights(h, R);
            assert!(low <= h.max(MIN_HEIGHT) && high > h, "{h}: {low} {high}");
            assert!(holds(&at(h, 30.0), &at(high * (1.0 - 1e-12), 30.0)), "{h}");
            assert!(!holds(&at(h, 30.0), &at(high * (1.0 + 1e-6), 30.0)), "{h}");
        }
        assert!(holds(&at(1000.0, 30.0), &at(1000.0, 30.0 + 0.99 * sun_turn(30.0))));
        assert!(!holds(&at(1000.0, 30.0), &at(1000.0, 30.0 + 1.01 * sun_turn(30.0))));
        // Not at dusk, nor under clouds.
        assert!(!holds(&at(1000.0, 2.9), &at(1000.0, 2.9)));
        assert!(!holds(&Made { clouded: true, ..at(1000.0, 30.0) }, &at(1000.0, 30.0)));
    }
}
