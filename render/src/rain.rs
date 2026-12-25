//! The rain about the camera: the streaks of the drops that fall near it,
//! and in the cockpit the drops on the canopy. A pure function of the rain
//! and the time: every drop is a slot of the noise's, with a life after
//! which another takes its place. Nothing of it is made or drawn where no
//! cloud can rain.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Quat, Vec3, Vec4Swizzles};
use noise::{RAIN_DROPS, xxh32};

/// The rain about the camera of a `View`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rain {
    /// How hard it falls there, mm/h.
    pub rate: f32,
    /// The velocity of the air, and of the camera, over the ground, ECEF
    /// axes, m/s.
    pub air: Vec3,
    pub camera: Vec3,
    /// In the cockpit, the aircraft's axes (forward, right, down) to ECEF.
    pub canopy: Option<Quat>,
}

/// `DropIn` in rain.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct Instance {
    /// The middles of its two ends, in the picture's -1 to 1 each way.
    ends: [f32; 4],
    /// Its radius across and up the picture; how much it hides; and how far
    /// a surface must be to be behind it, m.
    look: [f32; 4],
}

/// How fast a drop of 3 mm falls, m/s (Gunn and Kinzer, "The Terminal
/// Velocity of Fall for Water Droplets in Stagnant Air", J. Meteorology 6,
/// 243, 1949).
const FALL: f32 = 8.06;
/// How long the eye sees a streak, s: a frame of film.
const EXPOSURE: f32 = 1.0 / 48.0;

/// The streaks: the side of the cube about the camera that they fill, m, how
/// many there are in the hardest rain, how long each falls, s, and its
/// radius, m.
const ROOM: f64 = 20.0;
const STREAKS: u32 = 1500;
const STREAK_LIFE: f64 = 2.0;
const STREAK_RADIUS: f32 = 1.5e-3;
/// How much of what is behind it a streak hides at its middle where the
/// camera stands still, and the narrowest one drawn, in pixels. Choices: many
/// drops too faint to see are drawn as a few that are not.
const STREAK_COVER: f32 = 0.6;
const THINNEST: f32 = 0.6;

/// The drops on the canopy: how many there are in the hardest rain, over
/// the part of the sphere about the eye that has glass, and how long each
/// lasts, s.
const DROPS: u32 = 2600;
const DROP_LIFE: [f64; 2] = [1.5, 5.0];
/// The radius of a drop, rad: 1.4 to 6 mm at 0.7 m.
const DROP_RADIUS: [f32; 2] = [0.002, 0.009];
/// The glass is nearer than this, m, and what is outside is farther.
const GLASS: f32 = 1.5;
/// How fast a drop runs, rad/s: down the glass by its weight, and back from
/// the nose with the air at 50 m/s. The air's drag on it goes as the square
/// of its speed. Choices.
const RUNS_DOWN: f32 = 0.04;
const RUNS_BACK: f32 = 0.5;
const FASTEST: f32 = 3.0;

/// How much of the hardest rain's drops there are at `rate` mm/h: half in
/// moderate rain.
fn share(rate: f32) -> f32 {
    1.0 - (-0.17 * rate.max(0.0)).exp()
}

/// Numbers from 0 to 1 of a drop: of its slot `i` of a kind, in its life
/// `life`.
fn numbers<const N: usize>(kind: u32, i: u32, life: u64) -> [f32; N] {
    std::array::from_fn(|k| (xxh32(RAIN_DROPS.key().0, &[kind << 24 | i, life as u32, k as u32]) >> 8) as f32 / 16_777_216.0)
}

/// Which life the slot `i` is in at `utc`, s, where each lasts `length` s,
/// and how long ago it began, s.
fn life(kind: u32, i: u32, utc: f64, length: f64) -> (u64, f64) {
    let [phase] = numbers(kind + 16, i, 0);
    let lives = utc / length + phase as f64;
    (lives.floor() as u64, lives.fract() * length)
}

/// The rain seen by a camera at `eye` (ECEF, m) at `utc`, in a picture
/// `size` pixels large, with `up` there.
pub(crate) fn instances(rain: &Rain, eye: DVec3, up: Vec3, utc: f64, view_proj: Mat4, size: (u32, u32)) -> Vec<Instance> {
    let much = share(rain.rate);
    if much <= 0.01 {
        return Vec::new();
    }
    let pixel = 2.0 / size.1 as f32;
    let aspect = size.1 as f32 / size.0 as f32;
    // How large an angle of 1 rad is in the middle of the picture.
    let scale = view_proj.row(1).xyz().length();
    // A drop from `a` to `b`, both from the camera; `radius` rad.
    let drawn = |a: Vec3, b: Vec3, radius: f32, cover: f32, far: f32| {
        let [a, b] = [a, b].map(|p| view_proj * p.extend(1.0));
        if a.w < 0.05 || b.w < 0.05 {
            return None;
        }
        let ends = [a.x / a.w, a.y / a.w, b.x / b.w, b.y / b.w];
        let r = radius * scale;
        let wide = r.max(THINNEST * pixel);
        let seen = ends[0].min(ends[2]) < 1.0 && ends[0].max(ends[2]) > -1.0 && ends[1].min(ends[3]) < 1.0 && ends[1].max(ends[3]) > -1.0;
        seen.then_some(Instance { ends, look: [wide * aspect, wide, cover * r / wide, far] })
    };

    let streaks = (0..(STREAKS as f32 * much) as u32).filter_map(|i| {
        let (n, age) = life(0, i, utc, STREAK_LIFE);
        let place = DVec3::from_array(numbers::<3>(0, i, n).map(|x| x as f64));
        let falls = rain.air - up * FALL;
        // Fixed to the ground but for its fall, in the cube about the eye
        // that the camera has moved to.
        let at = place * ROOM + falls.as_dvec3() * age - eye;
        let at = (at - (at / ROOM).round() * ROOM).as_vec3();
        let past = falls - rain.camera;
        let far = at.length();
        // A faster drop is over each point of its streak for less long.
        let cover = STREAK_COVER * (FALL / past.length().max(FALL)).sqrt() * ((0.5 * ROOM as f32 - far) / 3.0).clamp(0.0, 1.0);
        // The glass and the airframe hide those nearer.
        if far < GLASS || cover <= 0.0 { None } else { drawn(at - past * EXPOSURE, at, STREAK_RADIUS / far, cover, far) }
    });

    let on_glass = rain.canopy.into_iter().flat_map(|canopy| {
        let wind = canopy.conjugate() * (rain.air - rain.camera);
        let down = canopy.conjugate() * -up;
        let drag = RUNS_BACK * (wind.length() / 50.0).powi(2);
        (0..(DROPS as f32 * much) as u32).filter_map(move |i| {
            let [length] = numbers(17, i, 1);
            // The air blows them off sooner.
            let length = (DROP_LIFE[0] + (DROP_LIFE[1] - DROP_LIFE[0]) * length as f64) / (1.0 + drag as f64);
            let (n, age) = life(1, i, utc, length);
            let [round, high, large, rest] = numbers(1, i, n);
            // Forward and to the sides, from a little below the eye to
            // overhead: even over the sphere.
            let (sin, cos) = ((round - 0.5) * 4.0).sin_cos();
            let height = -0.25 + 1.2 * high;
            let level = (1.0 - height * height).max(0.0).sqrt();
            let at = Vec3::new(cos * level, sin * level, -height);
            let radius = DROP_RADIUS[0] + (DROP_RADIUS[1] - DROP_RADIUS[0]) * large * large;
            // It stays until it is heavy enough, then runs along the glass;
            // a large one sooner and faster.
            let force = (wind.normalize_or_zero() * drag + down * RUNS_DOWN) * (0.4 + 1.2 * large);
            let run = force - at * force.dot(at);
            let run = run.clamp_length_max(FASTEST);
            let since = (age as f32 - 0.6 * rest * length as f32).max(0.0);
            let went = |t: f32| (at + run * (t.max(0.0) * t.max(0.0) / (t.max(0.0) + 0.3))).normalize();
            let appears = (age as f32 / 0.05).min(1.0) * ((length - age) as f32 / 0.2).clamp(0.0, 1.0);
            // Its wet trail is behind it.
            let [tail, head] = [since - 0.08, since].map(|t| canopy * went(t));
            drawn(tail, head, radius, 0.85 * appears, GLASS)
        }).collect::<Vec<_>>()
    });
    streaks.chain(on_glass).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(rain: &Rain, utc: f64) -> Vec<Instance> {
        // Level, looking along the ECEF x axis with z up.
        let f = 1.0 / 0.5f32.tan();
        let view_proj = Mat4::from_cols(glam::Vec4::W, glam::Vec4::X * (-f / 1.6), glam::Vec4::Y * f, glam::Vec4::Z * 0.1);
        instances(rain, DVec3::new(4.0e6, 2.0e6, 4.5e6), Vec3::Z, utc, view_proj, (1280, 800))
    }

    const STANDING: Rain = Rain { rate: 4.0, air: Vec3::ZERO, camera: Vec3::ZERO, canopy: None };

    #[test]
    fn rain_is_the_same_whenever_it_is_drawn_and_none_when_it_is_dry() {
        let utc = 1_798_000_000.25;
        assert_eq!(seen(&STANDING, utc), seen(&STANDING, utc));
        assert!(seen(&Rain { rate: 0.0, ..STANDING }, utc).is_empty());
        let count = |rate: f32| seen(&Rain { rate, ..STANDING }, utc).len();
        assert!(count(1.0) < count(4.0) && count(4.0) < count(12.0));
    }

    #[test]
    fn rain_falls_and_comes_at_the_camera_that_flies_into_it() {
        // Standing: every streak ends below where it begins.
        let utc = 1_798_000_000.25;
        let fall = seen(&STANDING, utc);
        assert!(fall.len() > 20 && fall.iter().all(|d| d.ends[3] < d.ends[1]));
        // At 60 m/s they come from ahead: away from the picture's middle.
        let flying = seen(&Rain { camera: Vec3::X * 60.0, ..STANDING }, utc);
        let outward = flying.iter().filter(|d| d.ends[2].hypot(d.ends[3]) > d.ends[0].hypot(d.ends[1])).count();
        assert!(outward * 10 > flying.len() * 8, "{outward} of {}", flying.len());
    }

    #[test]
    fn drops_run_down_the_glass_and_back_with_the_air() {
        let canopy = Quat::from_mat3(&glam::Mat3::from_cols(Vec3::X, Vec3::NEG_Y, Vec3::NEG_Z));
        let parked = Rain { canopy: Some(canopy), ..STANDING };
        let on = |rain: &Rain| -> Vec<Instance> { (0..20).flat_map(|k| seen(rain, 1.798e9 + k as f64)).filter(|d| d.look[3] == GLASS).collect() };
        let runs = |drops: &[Instance], way: fn(&Instance) -> f32| drops.iter().filter(|d| way(d) > 0.0).count() as f32 / drops.iter().filter(|d| way(d) != 0.0).count() as f32;
        let still = on(&parked);
        assert!(still.len() > 1000);
        assert!(runs(&still, |d| d.ends[1] - d.ends[3]) > 0.95);
        let fast = on(&Rain { camera: Vec3::X * 60.0, ..parked });
        assert!(runs(&fast, |d| d.ends[2].hypot(d.ends[3]) - d.ends[0].hypot(d.ends[1])) > 0.9);
    }
}
