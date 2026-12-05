//! The sun's shadow maps of the landmarks: cascades around the camera.
//!
//! # Why cascades, and these
//!
//! The terrain shadows itself from its heightfield (`sun_shadow.wgsl`) and
//! the aircraft from a map fitted to it (`gpu::light_view_proj`). What
//! stands on the ground, the bridges and buildings, needs a map that is
//! fine where the camera is and reaches far: a pole's shadow on a deck
//! from the ramp, a deck's on the water from 20 km. So there are
//! `CASCADES` maps of `CASCADE_SIZE` texels square, each looking along the
//! sunlight at a cube about the camera `CASCADE_REACH[k]` metres either
//! way; each reaches six times as far as the one before and is six times
//! as coarse, but the last, which reaches 24 km. A point is shaded from the finest map that holds it.
//!
//! A cube about the camera, not about the part of the view's frustum a
//! cascade serves, as Valient ("Stable Rendering of Cascaded Shadow
//! Maps", ShaderX6, 2008) has it: with the cockpit's 70 degree field of
//! view the sphere about a slice of the frustum is half as wide again as
//! the slice is long, and the cube about the camera is the smaller of
//! the two. Either way its size depends on nothing that changes as the
//! camera turns, which is what keeps the shadows still.
//!
//! # Why they do not shimmer
//!
//! A shadow map's texels are where its edges are drawn. If they moved
//! with the camera by a fraction of a texel, every edge would crawl. So
//! the cube's size is fixed, its axes are fixed to the earth and the sun
//! (`axes`), and its centre is moved only in whole texels, in the earth's
//! axes (`cascades`): a point of the world falls on the same place in a
//! texel whatever the camera does, and a map drawn from a camera a few
//! texels on is the same picture shifted by whole texels. The sun moves
//! across the sky by 0.004 degrees a second, which moves the shadow of a
//! 50 m building's top by 3 mm a second: it creeps as a real one does.

use glam::{DVec3, Mat4, Vec3, Vec4};

/// How many cascades, and the texels along each side of each.
pub const CASCADES: usize = 5;
pub const CASCADE_SIZE: u32 = 2048;

/// How far each cascade reaches from the camera along each of its axes,
/// m: its texels are `2 * reach / CASCADE_SIZE` across, 2.4 cm, 15 cm,
/// 88 cm, 5.3 m and 23 m. A cascade's texels are at most three times
/// the size of a pixel of the cockpit's view (70 degrees over 720
/// pixels) where it begins to be used, at the reach of the one before,
/// and half of it at its own reach. Landmarks farther than the last
/// cast no shadow; the last fades out over its outer part
/// (`landmark_shadow`, common.wgsl).
pub const CASCADE_REACH: [f64; CASCADES] = [25.0, 150.0, 900.0, 5400.0, 24000.0];

/// A cascade as one frame has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cascade {
    /// From a point relative to the camera to the map: x and y from -1
    /// to 1 across it, z from 0 nearest the sun to 1 farthest from it.
    pub light: Mat4,
    /// The size of a texel, m.
    pub texel: f64,
    /// The middle of the cube, ECEF, m, and how far it reaches along each
    /// of its axes.
    pub centre: DVec3,
    pub reach: f64,
}

/// The cascades' axes, ECEF unit vectors: across the map, then towards
/// the sun. The first lies in the plane of the equator, so that they
/// turn only as the sun moves; the earth's axis is never near the sun's
/// direction (the sun's declination is at most 23.44 degrees), but a
/// direction is chosen for it anyway.
pub fn axes(sun: DVec3) -> (DVec3, DVec3, DVec3) {
    let z = sun.normalize();
    let mut x = DVec3::Z.cross(z);
    if x.length() < 1e-6 {
        x = DVec3::X.cross(z);
    }
    let x = x.normalize();
    let y = z.cross(x);
    (x, y, z)
}

/// The cascades for a camera at `camera`, ECEF, with the sun towards
/// `sun`, of `CASCADE_SIZE` texels square.
pub fn cascades(camera: DVec3, sun: Vec3) -> [Cascade; CASCADES] {
    cascades_of(camera, sun, CASCADE_SIZE)
}

/// The cascades of `size` texels square: a device with little memory
/// has maps of 1024 or 512 (`render::memory::Plan`), the same reach in
/// coarser texels.
pub fn cascades_of(camera: DVec3, sun: Vec3, size: u32) -> [Cascade; CASCADES] {
    let (x, y, z) = axes(sun.as_dvec3());
    std::array::from_fn(|k| {
        let reach = CASCADE_REACH[k];
        let texel = 2.0 * reach / size as f64;
        // The camera's place along each axis, moved to a whole number of
        // texels: worked out in the earth's axes, in f64, so that the
        // grid does not depend on where the camera is.
        let snap = |axis: DVec3| (camera.dot(axis) / texel).round() * texel;
        let (cx, cy, cz) = (snap(x), snap(y), snap(z));
        // For a point p relative to the camera: (axis . p + axis . camera
        // - c) over the reach. The offsets are differences of numbers of
        // millions of metres, taken in f64 and small enough for f32.
        let offset = |axis: DVec3, c: f64| (camera.dot(axis) - c) as f32;
        let row = |axis: DVec3, scale: f64, c: f64| {
            let a = (axis * scale).as_vec3();
            Vec4::new(a.x, a.y, a.z, offset(axis, c) * scale as f32)
        };
        // Depth: 0 at the face towards the sun, `reach` that way from the
        // centre, 1 at the face away from it.
        let depth = {
            let scale = 1.0 / (2.0 * reach);
            let a = (z * -scale).as_vec3();
            Vec4::new(a.x, a.y, a.z, ((cz + reach - camera.dot(z)) * scale) as f32)
        };
        let light = Mat4::from_cols(row(x, 1.0 / reach, cx), row(y, 1.0 / reach, cy), depth, Vec4::W).transpose();
        Cascade {
            light,
            texel,
            centre: x * cx + y * cy + z * cz,
            reach,
        }
    })
}

/// Whether a sphere, its centre relative to the camera, can cast a
/// shadow into a cascade: its shadow falls across the map and it is not
/// wholly behind the cube, away from the sun. Anything in front of the
/// cube, towards the sun, can: it is drawn at the cube's face
/// (`landmark_shadow.wgsl`).
pub fn casts_into(cascade: &Cascade, centre: Vec3, radius: f32) -> bool {
    let at = cascade.light.transform_point3(centre);
    let across = radius / cascade.reach as f32;
    at.x.abs() <= 1.0 + across && at.y.abs() <= 1.0 + across && at.z - across / 2.0 <= 1.0
}

/// Whether any point downstream of a caster's bounding sphere can
/// reach both the camera frustum and this cascade's receiver cube.
/// Clip the shadow ray against each plane expanded by the sphere
/// radius. Four extra texels cover widening, normal offset and PCF.
pub fn shadow_in_view(cascade: &Cascade, centre: Vec3, radius: f32, sun: Vec3, camera: glam::Quat, tan_y: f32, aspect: f32) -> bool {
    let radius = radius + 4.0 * cascade.texel as f32;
    let eye = camera.conjugate() * centre;
    let ray = camera.conjugate() * -sun;
    let tan_x = tan_y * aspect;
    // Along -sun the light-space x and y stay fixed, while the map's
    // normalized depth increases by 1 / (2 * reach) per metre. Clip
    // against the actual snapped receiver cube before its view planes.
    let at = cascade.light.transform_point3(centre);
    let reach = cascade.reach as f32;
    if at.x.abs().max(at.y.abs()) > 1.0 + radius / reach {
        return false;
    }
    let mut start = (-2.0 * reach * at.z - radius).max(0.0);
    let mut end = 2.0 * reach * (1.0 - at.z) + radius;
    for plane in [Vec3::new(1.0, 0.0, -tan_x), Vec3::new(-1.0, 0.0, -tan_x), Vec3::new(0.0, 1.0, -tan_y), Vec3::new(0.0, -1.0, -tan_y)] {
        let offset = plane.dot(eye) + radius * plane.length();
        let slope = plane.dot(ray);
        if slope > 0.0 {
            start = start.max(-offset / slope);
        } else if slope < 0.0 {
            end = end.min(-offset / slope);
        } else if offset < 0.0 {
            return false;
        }
    }
    start <= end
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `landmark_shadow` in common.wgsl finds a point in every cascade
    /// from its place in the first: each cascade's map is the first's
    /// scaled by the first's texel over its own, and offset.
    #[test]
    fn the_cascades_differ_only_in_scale_and_offset() {
        let all = cascades(DVec3::new(-2.7e6, -4.3e6, 3.8e6), Vec3::new(-0.3, -0.75, 0.6).normalize());
        let first = all[0];
        for cascade in &all[1..] {
            let scale = (first.texel / cascade.texel) as f32;
            for p in [Vec3::new(1000.0, -20.0, 3.0), Vec3::new(-5.0, 700.0, -90.0)] {
                let expected = first.light.transform_vector3(p) * scale;
                let got = cascade.light.transform_vector3(p);
                assert!((got - expected).length() <= 1e-5 * expected.length(), "{got} against {expected}");
            }
        }
    }

    fn sun() -> Vec3 {
        Vec3::new(-0.3, -0.75, 0.6).normalize()
    }

    #[test]
    fn an_offscreen_caster_is_kept_if_its_shadow_can_enter_the_view() {
        let sun = Vec3::X;
        let cascade = cascades(DVec3::ZERO, sun)[2];
        let visible = |x| shadow_in_view(&cascade, Vec3::new(x, 0.0, -50.0), 2.0, sun, glam::Quat::IDENTITY, 0.5, 1.0);
        assert!(visible(0.0));
        assert!(visible(200.0)); // Sunward: its shadow crosses the frustum.
        assert!(!visible(-200.0));
    }

    #[test]
    fn a_shadow_must_enter_the_view_before_leaving_the_receiver_cube() {
        let sun = Vec3::X;
        let cascade = cascades(DVec3::ZERO, sun)[1];
        // At y=100 the frustum looking along -X begins near x=-200.
        // The sunward caster can reach this frustum, but only beyond
        // the far face of the 150 m receiver cube.
        let camera = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let visible = |y| shadow_in_view(&cascade, Vec3::new(100., y, 0.), 1., sun, camera, 0.5, 1.);
        assert!(visible(50.));
        assert!(!visible(100.));
    }

    /// Where a point of the world falls in a cascade's map, texels.
    fn texel_of(cascade: &Cascade, camera: DVec3, point: DVec3) -> glam::DVec2 {
        let at = cascade.light.as_dmat4().transform_point3(point - camera);
        let size = CASCADE_SIZE as f64;
        glam::DVec2::new((at.x * 0.5 + 0.5) * size, (0.5 - at.y * 0.5) * size)
    }

    /// The axes are a right-handed frame with the third towards the sun.
    #[test]
    fn the_axes_look_along_the_sunlight() {
        let (x, y, z) = axes(sun().as_dvec3());
        assert!((z - sun().as_dvec3()).length() < 1e-6);
        assert!(x.dot(y).abs() < 1e-12 && x.dot(z).abs() < 1e-12);
        assert!((x.cross(y) - z).length() < 1e-12);
        assert_eq!(x.z, 0.0);
    }

    /// The camera is in the middle of every cascade, within a texel, at
    /// depth one half; the sun's side is nearer.
    #[test]
    fn the_camera_is_in_the_middle() {
        let camera = DVec3::new(-2_694_000.3, -4_297_000.7, 3_857_000.1);
        for cascade in cascades(camera, sun()) {
            let at = cascade.light.transform_point3(Vec3::ZERO);
            assert!(at.x.abs() <= 1.0 / CASCADE_SIZE as f32 + 1e-6, "{at}");
            assert!(at.y.abs() <= 1.0 / CASCADE_SIZE as f32 + 1e-6, "{at}");
            assert!((at.z - 0.5).abs() <= 0.5 / CASCADE_SIZE as f32 + 1e-6, "{at}");
            let towards = cascade.light.transform_point3(sun() * cascade.reach as f32 * 0.5);
            assert!(towards.z < at.z);
        }
    }

    /// A point of the world falls on the same place in a texel from any
    /// camera, whatever it does: the edges a map draws are fixed to the
    /// world. To a thousandth of a texel in the finest cascade, which
    /// is a fortieth of a millimetre.
    #[test]
    fn the_texels_stay_where_they_are_as_the_camera_moves() {
        let camera = DVec3::new(-2_694_000.3, -4_297_000.7, 3_857_000.1);
        let point = camera + DVec3::new(11.3, -7.9, 5.2);
        let first = cascades(camera, sun());
        for step in 1..40 {
            // Flying at 60 m/s, a frame at a time.
            let moved = camera + DVec3::new(0.7, -0.6, 0.3) * step as f64 / 60.0 * 60.0 / 1.0;
            let then = cascades(moved, sun());
            for k in 0..CASCADES {
                let a = texel_of(&first[k], camera, point);
                let b = texel_of(&then[k], moved, point);
                let shift = b - a;
                // A whole number of texels.
                assert!((shift - shift.round()).length() < 1e-3, "cascade {k}: {shift}");
            }
        }
    }

    /// A sphere is drawn into the cascades whose map it shades, and not
    /// into those it is behind.
    #[test]
    fn casters_are_drawn_where_they_shade() {
        let camera = DVec3::new(6_378_137.0, 0.0, 0.0);
        let all = cascades(camera, sun());
        let side = axes(sun().as_dvec3()).0.as_vec3();
        // Beside the camera, a hundred metres off.
        let near = side * 100.0;
        assert!(!casts_into(&all[0], near, 10.0));
        assert!(casts_into(&all[1], near, 10.0));
        // Far towards the sun, over the camera: it shades it.
        assert!(casts_into(&all[0], sun() * 5000.0, 10.0));
        // Far behind it, away from the sun: its shadow falls on nothing
        // the map holds.
        assert!(!casts_into(&all[1], -sun() * 5000.0, 10.0));
        assert!(casts_into(&all[3], -sun() * 5000.0, 10.0));
    }
}
