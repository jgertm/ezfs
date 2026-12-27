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
//! - no clouds, whose light is not bounded here;
//! - by day, the sun at least `DAY_ELEVATION` up, its elevation within
//!   `sun_turn` of what the table was made for: the moon's light and the
//!   night sky's are then less than a ten-thousandth of the sky's, and
//!   the city's lights are off (`gpu::DAY_ELEVATION`);
//! - at night, the sun lower than that, the sun and the moon each within
//!   `NIGHT_TURN` of where they were, and the camera within
//!   `GLOW_TRAVEL` of where it was, for the city's glow, or anywhere
//!   while the sky keeps the city's lights off (`UNLIT`); and the limits
//!   on the climb and the horizon below `NIGHT_CLIMB` as wide;
//! - the camera's height, at least `MIN_HEIGHT` above the sphere the sky
//!   is drawn on, within `CLIMB` of it in ln h, and the horizon's angle
//!   within `HORIZON_SHIFT`; or, however low, both radii the same in the
//!   32-bit floats of the shaders (`radii`), which make the same table;
//! - the planet's radius under the camera within `RADIUS_DRIFT`, and
//!   the sun's light within `LIGHT_DRIFT`, relative;
//! - the air and the renderer's tuning as they were (`Renderer`
//!   forgets the table when either changes, or the scene is cut).
//!
//! At night the sky is dark, and a share of its light says little of
//! what is seen. The measure there is a step of the picture's 255: the
//! sky's mean shown as a middle grey, no texel changes by one as the sun
//! or the moon turns by `NIGHT_TURN`, but where it is within the day's
//! tolerance.
//!
//! The thresholds are held to these by
//! render/tests/sky_view_reuse.rs, which integrates the sky on the CPU
//! (`sky::scattering`, the renderer's model) at each texel's direction
//! for the table as made and at the edge of every rule at once, from the
//! ground to 40 km, the sun from `DAY_ELEVATION` to the zenith, in clear
//! air and in haze. The same test holds the haze volume's light and
//! transmittance to the tolerance at its slices' distances. The exposure
//! is not among them: the tables keep the exposure they were made with,
//! which their readers divide by. It may change only so far (`REEXPOSED`
//! at night, `REEXPOSED_DAY` by day).

use glam::{DVec3, Vec3};

/// What a texel's luminance may change by, by day, while the
/// table is kept.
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

/// How far the sun and the moon may each turn at night, degrees: the
/// earth turns as far in a quarter of a second.
pub const NIGHT_TURN: f64 = 0.001;

/// How far the camera may move at night, m. The glow the air scatters
/// comes from a field of cells `GLOW_FIELD_CELL` across, read between
/// their middles (common.wgsl, `city_glow`): so far, the light under a
/// point of a line of sight changes by no more than 0.7 % of the
/// difference between two neighbouring cells along each axis.
pub const GLOW_TRAVEL: f64 = 0.007 * crate::GLOW_FIELD_CELL;

/// How many times the exposure may change at night. The table's light is
/// kept times the exposure it was made with, in 16-bit floats: a night
/// sky at the exposure of a day, with which a flight can start, is lost in
/// them.
pub const REEXPOSED: f32 = 2.0;

/// The same by day: four stops. After a jump of the clock from night to day
/// the first table is made with the night's exposure, and the sky near the
/// sun is then beyond what 16-bit floats hold.
pub const REEXPOSED_DAY: f32 = 16.0;

/// Whether the exposure changed by no more than `times`.
fn same_exposure(made: &Made, now: &Made, times: f32) -> bool {
    (1.0 / times..=times).contains(&(now.night.exposure / made.night.exposure))
}

/// The share of `CLIMB` and of `HORIZON_SHIFT` kept at night, when the
/// light beside the horizon is a larger share of what is seen.
pub const NIGHT_CLIMB: f64 = 0.5;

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
    /// What only a night's table depends on, but for the exposure.
    pub night: Night,
}

/// What the sky depends on at night, besides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Night {
    /// Where the camera is, ECEF, m.
    pub camera: DVec3,
    /// Unit vectors towards the sun and the moon, ECEF.
    pub sun: Vec3,
    pub moon: Vec3,
    /// The moon's illuminance outside the air, and the night sky's own
    /// luminance.
    pub moon_light: [f32; 3],
    pub sky: [f32; 3],
    /// The exposure, which the table's light is kept times.
    pub exposure: f32,
}

fn is_day(made: &Made) -> bool {
    made.sun_elevation >= DAY_ELEVATION
}

/// Whether a light changed by no more than `LIGHT_DRIFT`.
fn same_light(a: &[f32; 3], b: &[f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| ((b - a).abs() as f64) <= LIGHT_DRIFT * (*a as f64).abs())
}

/// The sun's elevation, degrees, from which the sky is too bright for any
/// photocell to switch the city's lights on (`city_night`, common.wgsl), the
/// highest that the camera may then be, m, and the least of the sun's light
/// outside the air, lx, which an eclipse takes: half of the whole.
pub const UNLIT: f64 = 0.0;
pub const UNLIT_HEIGHT: f64 = 3000.0;
pub const UNLIT_LIGHT: f64 = 64_000.0;

/// Whether no city glows in the air: `GLOW_TRAVEL` is then no limit.
fn unlit(made: &Made) -> bool {
    let light = Vec3::from(made.sun_light).dot(Vec3::new(0.2126, 0.7152, 0.0722)) as f64;
    made.sun_elevation >= UNLIT && made.height <= UNLIT_HEIGHT && light >= UNLIT_LIGHT
}

/// Whether the night at `now` is that at `made`, within the rule, but for
/// how far the camera moved.
fn same_night(made: &Night, now: &Night) -> bool {
    let turned = |a: Vec3, b: Vec3| a.as_dvec3().distance(b.as_dvec3()) <= NIGHT_TURN.to_radians();
    turned(made.sun, now.sun)
        && turned(made.moon, now.moon)
        && same_light(&made.moon_light, &now.moon_light)
        && same_light(&made.sky, &now.sky)
}

/// The radii of the camera and of the planet as the shaders have them
/// (`gpu::FrameUniform::sky_x`, `sky_y`): half a metre is the least step of
/// 32-bit floats so far from the planet's centre.
pub fn radii(made: &Made) -> [f32; 2] {
    [(made.radius + made.height) as f32, made.radius as f32]
}

/// Whether a table made for `made` stands for the sky at `now` within
/// the tolerance.
pub fn holds(made: &Made, now: &Made) -> bool {
    let clear = !made.clouded && !now.clouded;
    // Below the least height the rule takes, a change of height is not
    // seen by it.
    let high = made.height >= MIN_HEIGHT && now.height >= MIN_HEIGHT;
    let lights = match (is_day(made), is_day(now)) {
        (true, true) => (now.sun_elevation - made.sun_elevation).abs() <= sun_turn(made.sun_elevation.min(now.sun_elevation)) && same_exposure(made, now, REEXPOSED_DAY),
        (false, false) => same_night(&made.night, &now.night) && (unlit(made) && unlit(now) || made.night.camera.distance(now.night.camera) <= GLOW_TRAVEL) && same_exposure(made, now, REEXPOSED),
        _ => false,
    };
    let part = climb_kept(is_day(made));
    let climb = (now.height / made.height).ln().abs() <= part * CLIMB;
    let horizon = (horizon(now.height, now.radius) - horizon(made.height, made.radius)).abs() <= part * HORIZON_SHIFT;
    let radius = (now.radius - made.radius).abs() <= RADIUS_DRIFT;
    let seen_alike = radii(made) == radii(now) || (high && climb && horizon && radius);
    clear && lights && seen_alike && same_light(&made.sun_light, &now.sun_light)
}

/// The share of `CLIMB` and `HORIZON_SHIFT` kept by day or at night.
fn climb_kept(day: bool) -> f64 {
    if day { 1.0 } else { NIGHT_CLIMB }
}

/// The heights furthest below and above `height` that `holds` keeps a
/// table made there for, by day or at night, the planet's radius the
/// same.
pub fn kept_heights(height: f64, radius: f64, day: bool) -> [f64; 2] {
    let part = climb_kept(day);
    let h = height.max(MIN_HEIGHT);
    let beta = std::f64::consts::PI - horizon(h, radius);
    let by_horizon = |sign: f64| radius / (beta - sign * part * HORIZON_SHIFT).min(std::f64::consts::FRAC_PI_2).sin() - radius;
    let by_climb = |sign: f64| h * (sign * part * CLIMB).exp();
    [by_horizon(-1.0).max(by_climb(-1.0)).max(MIN_HEIGHT), by_horizon(1.0).min(by_climb(1.0))]
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f64 = 6_371_008.8;

    fn at(height: f64, sun_elevation: f64) -> Made {
        let (sin, cos) = (sun_elevation as f32).to_radians().sin_cos();
        let night = Night { camera: DVec3::new(0.0, 0.0, R + height), sun: Vec3::new(cos, 0.0, sin), moon: Vec3::Y, moon_light: [0.3; 3], sky: [2e-4; 3], exposure: 1.0 };
        Made { height, radius: R, sun_elevation, sun_light: [1.0e5; 3], clouded: false, night }
    }

    #[test]
    fn the_rule_keeps_what_it_says() {
        for h in [0.1, 3.0, 100.0, 3000.0, 20000.0] {
            let [low, high] = kept_heights(h, R, true);
            assert!(low <= h.max(MIN_HEIGHT) && high > h, "{h}: {low} {high}");
            assert!(holds(&at(h, 30.0), &at(high * (1.0 - 1e-12), 30.0)), "{h}");
            let above = at(high * (1.0 + 1e-6), 30.0);
            assert_eq!(holds(&at(h, 30.0), &above), radii(&at(h, 30.0)) == radii(&above), "{h}");
        }
        assert!(holds(&at(1000.0, 30.0), &at(1000.0, 30.0 + 0.99 * sun_turn(30.0))));
        assert!(!holds(&at(1000.0, 30.0), &at(1000.0, 30.0 + 1.01 * sun_turn(30.0))));
        // Low down, half a metre up or down is another table, by day and at
        // night, and less is the same one.
        for (height, elevation) in [(-1.0, 30.0), (0.0, 30.0), (30.0, 30.0), (30.0, -30.0)] {
            let step = |by: f64| holds(&at(height + 0.2, elevation), &at(height + 0.2 + by, elevation));
            assert!(step(0.2) && step(-0.2) && !step(0.6) && !step(-0.6), "{height} {elevation}");
        }
        // A table made at a night's exposure does not serve the day.
        let exposed = |times: f32| {
            let day = at(1000.0, 30.0);
            holds(&day, &Made { night: Night { exposure: times * day.night.exposure, ..day.night }, ..day })
        };
        assert!(exposed(15.0) && exposed(1.0 / 15.0) && !exposed(17.0) && !exposed(1.0 / 17.0));
        // Not from day to night, nor under clouds.
        assert!(!holds(&at(1000.0, 3.0), &at(1000.0, 2.9999)));
        assert!(!holds(&Made { clouded: true, ..at(1000.0, 30.0) }, &at(1000.0, 30.0)));
    }

    #[test]
    fn a_night_is_kept_until_it_changes() {
        let made = at(1000.0, -30.0);
        let night = |change: &dyn Fn(&mut Night)| {
            let mut now = made;
            change(&mut now.night);
            holds(&made, &now)
        };
        let turned = |v: Vec3, by: f64| (v + v.any_orthonormal_vector() * by.to_radians() as f32).normalize();
        assert!(holds(&made, &made));
        assert!(night(&|n| n.camera.x += 0.9 * GLOW_TRAVEL));
        assert!(!night(&|n| n.camera.x += 1.1 * GLOW_TRAVEL));
        // With the sun up no city glows: the camera may go on.
        let gone = |made: Made| holds(&made, &Made { night: Night { camera: made.night.camera + DVec3::X * 1.0e3, ..made.night }, ..made });
        assert!(gone(at(1000.0, 1.0)));
        assert!(!gone(at(1000.0, -1.0)) && !gone(at(9000.0, 1.0)) && !gone(Made { sun_light: [1.0e4; 3], ..at(1000.0, 1.0) }));
        assert!(night(&|n| n.sun = turned(n.sun, 0.9 * NIGHT_TURN)));
        assert!(!night(&|n| n.sun = turned(n.sun, 1.1 * NIGHT_TURN)));
        assert!(!night(&|n| n.moon = turned(n.moon, 1.1 * NIGHT_TURN)));
        assert!(!night(&|n| n.moon_light[1] *= 1.001));
        assert!(night(&|n| n.exposure = 1.9));
        assert!(!night(&|n| n.exposure = 0.4));
        assert!(!holds(&made, &at(1002.0, -30.0)));
    }
}
