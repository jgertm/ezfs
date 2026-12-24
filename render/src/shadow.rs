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

/// The squares along each side of a cascade's map that say how high the
/// casters over them reach (`Tops`).
pub const TOPS: usize = 16;

/// How far the shaders look about a point in a cascade's map, texels:
/// `TOPS_REACH` in common.wgsl. They read depths up to 3.5 texels away
/// along each axis (`cascade_texels`, common.wgsl), 5 across the corner,
/// and a point moves up to a texel along its normal. The rest is to spare.
const TOPS_REACH: f32 = 8.0;

/// How high the casters of one cascade reach, m above the camera along the
/// vertical there, over each of `TOPS` by `TOPS` squares of its map: x
/// fastest, both from -1. Where a square has no caster it is `NO_TOP`. A
/// thing `d` m in front of a point is `d` times the sine of the sun's
/// elevation higher than it, whatever the ground does, so no point has
/// anything farther in front than its square's top allows
/// (`cascade_front`, common.wgsl).
#[derive(Clone, Debug, PartialEq)]
pub struct Tops(pub [f32; TOPS * TOPS]);

/// The top where there is no caster, m: below any point.
pub const NO_TOP: f32 = -1e9;

impl Tops {
    pub const EMPTY: Tops = Tops([NO_TOP; TOPS * TOPS]);

    /// With a caster within `radius` m of `centre`, relative to the camera,
    /// that reaches `top` m, in every square from which the shaders may
    /// look at it.
    pub fn add(&mut self, cascade: &Cascade, centre: Vec3, radius: f32, top: f32) {
        let at = cascade.light.transform_point3(centre);
        let r = (radius + TOPS_REACH * cascade.texel as f32) / cascade.reach as f32;
        let square = |x: f32| ((x * 0.5 + 0.5) * TOPS as f32).floor();
        let squares = |x: f32| (square(x - r).max(0.0) as usize)..((square(x + r) + 1.0).clamp(0.0, TOPS as f32) as usize);
        for y in squares(at.y) {
            for x in squares(at.x) {
                let held = &mut self.0[y * TOPS + x];
                *held = held.max(top);
            }
        }
    }
}

/// What to multiply a direction or a place by, as `cascade` turns and scales
/// it without its offset, for how far along `up` it is, m.
pub fn up_along(cascade: &Cascade, up: Vec3) -> Vec3 {
    let turn = glam::Mat3::from_mat4(cascade.light);
    turn.inverse().transpose() * up
}

/// How high points about an origin reach along `up`, m from the camera:
/// `offset` is the origin from the camera, the points are within `radius`
/// of `centre` from the origin, and reach `high` from it along `their_up`.
/// A bound for any two verticals.
pub fn top(offset: Vec3, centre: Vec3, radius: f32, high: f32, their_up: Vec3, up: Vec3) -> f32 {
    let turn = up - their_up;
    offset.dot(up) + (high + centre.dot(turn) + radius * turn.length()).min(centre.dot(up) + radius)
}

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

/// A thing that casts into the shadow maps as a frame drew it
/// (`Renderer::shadow_casting`).
#[derive(Clone, Debug)]
pub struct Caster {
    /// Its key in the renderer.
    pub key: u64,
    /// A sphere about it, its centre relative to the camera, m.
    pub centre: Vec3,
    pub radius: f32,
    /// A tile's tallest thing above the ground, m.
    pub tallest: f32,
    /// A landmark's group's widest part across the sunlight, m: in a
    /// cascade whose texel is wider, it casts as a faint part or not at
    /// all (`landmark_shadow.wgsl`). Without end for a tile.
    pub widest: f32,
    /// A cell of a tile of buildings: its thickest building
    /// (`bridges::Cell::thickest`); without end for anything else.
    pub thickest: f32,
    /// A tile of buildings, not of decks.
    pub buildings: bool,
    /// Whether it was drawn in sight.
    pub drawn: bool,
    /// Whether it was drawn into each cascade.
    pub cascades: [bool; CASCADES],
}

/// What a frame drew into the shadow maps, and what it drew them from.
#[derive(Clone, Debug)]
pub struct Casting {
    pub cascades: [Cascade; CASCADES],
    /// Towards the sun, and its elevation at the camera, rad.
    pub sun: Vec3,
    pub elevation: f32,
    /// The camera's rotation, the tangent of half its field of view up
    /// and down, and the picture's width over its height.
    pub rotation: glam::Quat,
    pub tan_y: f32,
    pub aspect: f32,
    /// The tiles of bridges and the cells of the tiles of buildings
    /// (`bridges::Cell`), drawn in sight or only for their shadows.
    pub tiles: Vec<Caster>,
    /// The landmarks drawn in sight.
    pub landmarks: Vec<Caster>,
    /// The tiles chosen to cast into each cascade (`View::bridge_cascaded`).
    pub cast: [Vec<u64>; CASCADES],
    /// The triangles of bridges and buildings drawn into each cascade.
    pub triangles: [u64; CASCADES],
}

impl Casting {
    /// The cascades a caster must be drawn into: `needs`, where it is at
    /// least a sixteenth of a texel wide (`GONE` in parts.wgsl).
    pub fn needed(&self, caster: &Caster) -> [bool; CASCADES] {
        let length = shadow_length(caster.tallest, self.elevation);
        std::array::from_fn(|k| {
            caster.widest >= self.cascades[k].texel as f32 / 16.0
                && needs(&self.cascades, k, caster.centre, caster.radius, length, self.sun, self.rotation, self.tan_y, self.aspect)
        })
    }
}

/// Where the shader blends a cascade into the next: from this share of
/// its reach from the camera across the map (`landmark_shadow`,
/// common.wgsl, `smoothstep(0.8, 0.95, edge)`).
pub const BLEND: f32 = 0.8;

/// Whether a sphere, its centre relative to the camera, and its shadow
/// `length` m along the sunlight are all where the cascade finer than
/// `k` serves alone: within `BLEND` of the finer cube's reach across the
/// map, and inside its depth. A shadow falls along the sunlight, so its
/// place across the map is its caster's. Such a caster shades no point
/// that the shader reads from cascade `k`.
pub fn inside_finer(cascades: &[Cascade; CASCADES], k: usize, centre: Vec3, radius: f32, length: f32) -> bool {
    k > 0 && {
        let finer = &cascades[k - 1];
        let at = finer.light.transform_point3(centre);
        let reach = finer.reach as f32;
        let r = (radius + 2.0 * finer.texel as f32) / reach;
        at.x.abs() + r < BLEND && at.y.abs() + r < BLEND && at.z - r / 2.0 > 0.0 && at.z + (r + length / reach) / 2.0 < 1.0
    }
}

/// Whether a caster's sphere, its shadow `length` m along the sunlight
/// (`shadow_length`), must be drawn into cascade `k` for its shadow to
/// be in the picture: it can cast into the cube, its shadow reaches the
/// cube from the sun's side, its shadow reaches the view before the
/// ground, and it is not all where a finer cascade serves.
#[allow(clippy::too_many_arguments)]
pub fn needs(cascades: &[Cascade; CASCADES], k: usize, centre: Vec3, radius: f32, length: f32, sun: Vec3, camera: glam::Quat, tan_y: f32, aspect: f32) -> bool {
    let cascade = &cascades[k];
    let depth = cascade.light.transform_point3(centre).z;
    casts_into(cascade, centre, radius)
        && depth + (radius + length + 4.0 * cascade.texel as f32) / (2.0 * cascade.reach as f32) >= 0.0
        && shadow_in_view_within(cascade, centre, radius, length, sun, camera, tan_y, aspect)
        && !inside_finer(cascades, k, centre, radius, length)
}

/// How far a shadow of a thing `tallest` m high runs along the sunlight
/// at most, m, with the sun `elevation` rad up: as far as the bridges'
/// casters follow it (`gpu::Renderer::prepare_bridge_casters`).
pub fn shadow_length(tallest: f32, elevation: f32) -> f32 {
    tallest / elevation.sin().max(0.02)
}

/// Whether any point downstream of a caster's bounding sphere can
/// reach both the camera frustum and this cascade's receiver cube.
/// Clip the shadow ray against each plane expanded by the sphere
/// radius. Four extra texels cover widening, normal offset and PCF.
pub fn shadow_in_view(cascade: &Cascade, centre: Vec3, radius: f32, sun: Vec3, camera: glam::Quat, tan_y: f32, aspect: f32) -> bool {
    shadow_in_view_within(cascade, centre, radius, f32::INFINITY, sun, camera, tan_y, aspect)
}

/// `shadow_in_view` of a shadow that ends `length` m along the sunlight
/// from the sphere, where it meets the ground (`shadow_length`).
#[allow(clippy::too_many_arguments)]
pub fn shadow_in_view_within(cascade: &Cascade, centre: Vec3, radius: f32, length: f32, sun: Vec3, camera: glam::Quat, tan_y: f32, aspect: f32) -> bool {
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
    let mut end = (2.0 * reach * (1.0 - at.z)).min(length) + radius;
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

/// The radius of the sphere of the atmosphere's tables, m: `R_TABLES`
/// in atmosphere.wgsl.
const R_TABLES: f64 = 6_371_008.8;

/// The highest point that takes a shadow from the maps, m above sea
/// level, apart from the camera's aircraft: the highest ground, Mount
/// Everest at 8,849 m (Nepal Survey Department, 2020), with what stands
/// on it, rounded up.
const HIGHEST_RECEIVER: f64 = 10_000.0;

/// How far above the camera its aircraft can be, m: the chase camera's
/// reach, rounded up.
const AIRCRAFT_ABOVE: f64 = 1_000.0;

/// Whether the sun lights any point that takes a shadow from this
/// cascade. If not, its casters change no pixel, and the map is not drawn.
///
/// The sunlight at a point is zero where `above_horizon` (atmosphere.wgsl)
/// is zero: where mu_s - cos_h <= -sin_h * radius for its height h, with
/// sin_h = R / (R + h) and cos_h = -sqrt(1 - sin_h^2). That bound falls
/// as h rises, so the highest point decides. A point takes a shadow from
/// the map only inside the cascade's cube. The shader works out its light
/// at the vertices, so every vertex of a triangle with a pixel in the cube
/// counts: within twice the cube's diagonal of the camera. Its up
/// (`up_at` in terrain.wgsl, `landmark_up` in landmark.wgsl) turns from
/// the camera's by at most atan(D / (S - D)) at a distance D, where S is
/// the sphere's `reach` (`gpu::frame_uniform`). The sun's sine of
/// elevation there is thus at most that of its elevation at the camera
/// plus this angle. A margin of 1e-4 covers the shader's f32 arithmetic.
///
/// `up` is up at the camera, `altitude` the camera's height above sea
/// level, and `sphere` the radius of the sphere the shader turns up on,
/// m. `sun` is towards the sun, and `radius` the sun's angular radius, rad.
pub fn sunlit(cascade: &Cascade, up: Vec3, altitude: f64, sphere: f64, sun: Vec3, radius: f32) -> bool {
    let diagonal = 3f64.sqrt() * (cascade.reach + 2.0 * cascade.texel);
    let far = 2.0 * diagonal;
    let turn = (far / (sphere - far).max(1.0)).atan();
    let elevation = f64::from(sun.normalize().dot(up.normalize())).clamp(-1.0, 1.0).asin();
    let mu_s = (elevation + turn).min(std::f64::consts::FRAC_PI_2).sin();
    let height = (altitude + AIRCRAFT_ABOVE).max(HIGHEST_RECEIVER);
    let sin_h = R_TABLES / (R_TABLES + height);
    let cos_h = -(1.0 - sin_h * sin_h).max(0.0).sqrt();
    mu_s - cos_h > -sin_h * f64::from(radius) - 1e-4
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

    /// Nothing a caster holds is farther in front of a point than its
    /// square's top allows (`cascade_front`, common.wgsl), however far off
    /// their verticals are, wherever the caster is under its top and the
    /// point is in the map, the texels read about it among them. And a
    /// square far from every caster has none.
    #[test]
    fn nothing_is_farther_in_front_than_the_tops_allow() {
        let radius = 6_371_000.0_f64;
        let camera = DVec3::new(radius + 300.0, 0.0, 0.0);
        let up = Vec3::X;
        for degrees in [2.0_f64, 10.0, 35.0, 75.0, 90.0] {
            let (s, c) = degrees.to_radians().sin_cos();
            let sun = DVec3::new(s, 0.8 * c, 0.6 * c);
            let all = cascades(camera, sun.as_vec3());
            let far = Vec3::new(700.0, -20_000.0, 9_000.0);
            assert!((all[0].light.transform_vector3(far).dot(up_along(&all[0], up)) - far.dot(up)).abs() < 0.1);
            for cascade in &all {
                let (across, along, _) = axes(sun);
                for i in 0..64 {
                    // A caster `tall` m high and `half` m to each side, on
                    // the ground some way from the camera.
                    let part = |n: u32| f64::from((i * n) % 64) / 32.0 - 1.0;
                    let vertical = DVec3::new(1.0, part(5) * 0.9 * cascade.reach / radius, part(11) * 0.9 * cascade.reach / radius).normalize();
                    let (tall, half) = (3.0 + f64::from(i) * 5.0, 2.0 + f64::from(i % 7) * 20.0);
                    let origin = vertical * radius;
                    let side = vertical.cross(DVec3::Z).normalize();
                    let centre = vertical * (tall / 2.0);
                    let r = (tall / 2.0).hypot(half);
                    let offset = (origin - camera).as_vec3();
                    let mut tops = Tops::EMPTY;
                    let high = top(offset, centre.as_vec3(), r as f32, tall as f32, vertical.as_vec3(), up);
                    tops.add(cascade, offset + centre.as_vec3(), r as f32, high);
                    for (sideways, rise) in [(-1.0, 1.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (-1.0, 0.5)] {
                        let caster = origin + side * (half * sideways) + vertical * (tall * rise);
                        for front in [0.0, 1.0, 20.0, 600.0, 3_000.0] {
                            for (x, y) in [(0.0, 0.0), (4.5, 4.5), (-4.5, 4.5), (4.5, -4.5)] {
                                let point = caster - sun * front + (across * x + along * y) * cascade.texel - camera;
                                let at = cascade.light.transform_point3(point.as_vec3());
                                if at.x.abs() >= 1.0 || at.y.abs() >= 1.0 {
                                    continue;
                                }
                                let square = |x: f32| ((x * 0.5 + 0.5) * TOPS as f32) as usize;
                                let held = tops.0[square(at.y) * TOPS + square(at.x)];
                                let most = (f64::from(held) - point.x + f64::from(TOPS_REACH) * cascade.texel) / s;
                                assert!(most >= front - 0.01, "sun {degrees}, reach {}: {front} m in front, {most} allowed", cascade.reach);
                            }
                        }
                    }
                    assert!(r > cascade.reach / 4.0 || tops.0.contains(&NO_TOP));
                }
            }
        }
    }

    /// `above_horizon` in atmosphere.wgsl, in f64.
    fn above_horizon(height: f64, mu_s: f64, radius: f64) -> f64 {
        let r = R_TABLES + height.max(0.0);
        let sin_h = R_TABLES / r;
        let cos_h = -(1.0 - sin_h * sin_h).max(0.0).sqrt();
        let (low, high) = (-sin_h * radius, sin_h * radius);
        let t = ((mu_s - cos_h - low) / (high - low)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Where `sunlit` says no, the shader's sunlight is zero at every
    /// point that the cascade can shade, as atmosphere.wgsl works it out
    /// point by point; and it does say no at night.
    #[test]
    fn no_point_a_dark_cascade_shades_has_sunlight() {
        let up = Vec3::Z;
        let radius = 0.004_65_f32;
        let sphere = 6_371_000.0;
        for altitude in [0.0, 300.0, 3_000.0, 12_000.0] {
            for degrees in (-200..=0).map(|d| d as f64 / 10.0) {
                let e = degrees.to_radians();
                let sun = Vec3::new(e.cos() as f32, 0.0, e.sin() as f32);
                let all = cascades(DVec3::new(0.0, 0.0, sphere + altitude), sun);
                for cascade in &all {
                    if sunlit(cascade, up, altitude, sphere, sun, radius) {
                        continue;
                    }
                    let far = 2.0 * 3f64.sqrt() * (cascade.reach + 2.0 * cascade.texel);
                    for k in 0..=64 {
                        // Towards the sun, where it is highest, on the ground
                        // and as high as a receiver can be.
                        let x = far * k as f64 / 64.0;
                        for z in [-altitude, HIGHEST_RECEIVER - altitude, AIRCRAFT_ABOVE] {
                            let p = DVec3::new(x, 0.0, z);
                            let at = (p + DVec3::Z * sphere).normalize();
                            let mu_s = at.dot(sun.as_dvec3());
                            let height = altitude + p.z;
                            let light = above_horizon(height, mu_s, f64::from(radius));
                            assert_eq!(light, 0.0, "{degrees} degrees, camera at {altitude} m, cascade of {} m, point {p}", cascade.reach);
                        }
                    }
                }
            }
        }
        // Astronomical night, from the ground and from 10 km: no cascade is lit.
        for altitude in [0.0, 10_000.0] {
            let e = (-18f64).to_radians();
            let sun = Vec3::new(e.cos() as f32, 0.0, e.sin() as f32);
            let all = cascades(DVec3::new(0.0, 0.0, sphere + altitude), sun);
            assert!(all.iter().all(|c| !sunlit(c, up, altitude, sphere, sun, radius)));
        }
        // By day, every one is.
        let all = cascades(DVec3::new(0.0, 0.0, sphere), Vec3::new(0.0, 0.6, 0.8));
        assert!(all.iter().all(|c| sunlit(c, up, 0.0, sphere, Vec3::new(0.0, 0.6, 0.8), radius)));
    }
}
