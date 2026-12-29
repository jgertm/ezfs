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
//! (`axes`), and its centre is moved only in whole texels (`cascades`): a
//! point of the world falls on the same place in a texel whatever the
//! camera does, and a map drawn from a camera a few texels on is the same
//! picture shifted by whole texels. The sun moves across the sky by 0.004
//! degrees a second, which moves the shadow of a 50 m building's top by
//! 3 mm a second: it creeps as a real one does.
//!
//! The grid of texels turns with the sun. It turns about its corner at the
//! middle of the map (`cascades_after`): in a frame, the grid then moves by
//! about a thousandth of a texel at the map's edge, and less nearer the
//! camera. About the middle of the earth, it would move by many texels.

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
/// casters about them reach (`Lit::tops`): 56 m of the third cascade's
/// 1.8 km. Chosen.
pub const TOPS: usize = 32;

/// How high the casters about the squares of a cascade's map reach: x
/// fastest, both from -1.
pub type Tops = [f32; TOPS * TOPS];

/// The top where there is no caster, m: below any point.
pub const NO_TOP: f32 = -1e9;

/// The squares along each side of a `Heights`' place of a cascade, and how
/// many times as wide as the cascade's map that is, for what is read past
/// the map's edges: 35 m of the third cascade's 1.8 km. Chosen.
const HEIGHTS: usize = 64;
const BLOCKS: usize = HEIGHTS.ilog2() as usize;
const WIDER: f64 = 1.25;

/// How far across the sunlight a caster in the way of what the shaders read
/// about a point may be, texels along each axis: they read depths up to 3.5
/// away (`cascade_texels`, common.wgsl), and a thin part is widened by half
/// a texel.
const READ: f32 = 4.0;

/// The same for a point of a surface that is in the maps itself, which is
/// looked up as much as a texel out along its normal: one more for where it
/// is, and one for which square it is in.
const READ_OUT: f32 = READ + 2.0;

/// What bounds some of the ground or of what stands on it: a sphere, and how
/// low and how high it reaches within that along a vertical, m. The middle
/// and the two from the origin of what holds it, or from the camera.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub centre: Vec3,
    pub radius: f32,
    pub low: f32,
    pub high: f32,
}

impl Bounds {
    /// About `points`, along `up`.
    pub fn about(points: impl Iterator<Item = Vec3> + Clone, up: Vec3) -> Bounds {
        let (from, to) = points.clone().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(from, to), p| (from.min(p), to.max(p)));
        let centre = if from.x > to.x { Vec3::ZERO } else { (from + to) / 2.0 };
        let (radius, low, high) = points.fold((0.0_f32, f32::INFINITY, f32::NEG_INFINITY), |(radius, low, high), p| (radius.max(p.distance(centre)), low.min(p.dot(up)), high.max(p.dot(up))));
        Bounds { centre, radius, low, high }
    }

    /// The same from the camera, `offset` from it to the origin, along the
    /// camera's `up` where these are along `their_up`.
    pub fn from_camera(&self, offset: Vec3, their_up: Vec3, up: Vec3) -> Bounds {
        Bounds {
            centre: offset + self.centre,
            radius: self.radius,
            low: -top(-offset, -self.centre, self.radius, -self.low, their_up, up),
            high: top(offset, self.centre, self.radius, self.high, their_up, up),
        }
    }

    /// Whether any of it is higher than `floor` m from the camera along the
    /// camera's vertical `up` (`shades_above`), where these are as for
    /// `from_camera`.
    pub fn reaches_above(&self, floor: f32, offset: Vec3, their_up: Vec3, up: Vec3) -> bool {
        top(offset, self.centre, self.radius, self.high, their_up, up) > floor
    }

    /// How far it reaches from its middle along each of the maps' axes, of
    /// length 1, `lean` of each along `up` and `level` across it: what is
    /// flat reaches little across a low sun.
    fn along(&self, up: Vec3, lean: [f32; 2], level: [f32; 2]) -> [f32; 2] {
        let middle = self.centre.dot(up);
        // The vertical's own rounding over the kilometres it is taken over.
        let rise = (self.high - middle).max(middle - self.low) + 0.1;
        std::array::from_fn(|n| (self.radius * level[n] + rise * lean[n].abs()).min(self.radius))
    }
}

/// The most that lies between the middles of the things of a lump, m, along
/// each axis: about a square of `Heights` in the third cascade. Chosen.
const LUMP: f32 = 100.0;

/// `things`, whose middles `middle` gives, in lumps of what is near each other
/// (`LUMP`), each to have bounds of its own: how high a caster reaches is asked
/// every frame of every lump. Halved until small enough, so few hold little.
pub fn lumps<T>(things: Vec<T>, middle: impl Fn(&T) -> Vec3) -> Vec<Vec<T>> {
    let (mut done, mut left) = (Vec::new(), vec![things]);
    while let Some(held) = left.pop() {
        let (low, high) = held.iter().map(&middle).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
        let axis = (high - low).max_position();
        if held.is_empty() {
            continue;
        }
        if (high - low)[axis] <= LUMP {
            done.push(held);
            continue;
        }
        let half = (low[axis] + high[axis]) / 2.0;
        let (near, far) = held.into_iter().partition(|thing| middle(thing)[axis] <= half);
        left.extend([far, near]);
    }
    done
}

/// How high the casters of all the cascades reach, m above the camera along
/// the vertical there, by where they are across the sunlight: over each of
/// `HEIGHTS` by `HEIGHTS` squares of the place of each cascade, x fastest,
/// both from -1. Where a square has no caster it is `NO_TOP`. A thing `d` m
/// in front of a point is `d` times the sine of the sun's elevation higher
/// than it, whatever the ground does, so no point has anything farther in
/// front than its square's top allows.
#[derive(Clone, Debug)]
pub struct Heights<'a> {
    held: Vec<f32>,
    /// The highest of each row of squares.
    rows: Vec<f32>,
    /// What is not yet in either (`settle`): in each cascade's place, how high
    /// what covers the block of 2, 4, ... `HEIGHTS` squares a side from each
    /// square on reaches. Empty where no block of a size has any.
    blocks: [[Vec<f32>; BLOCKS]; CASCADES],
    cascades: &'a [Cascade; CASCADES],
    /// The camera's vertical, and how much of it is along each of the two
    /// axes of the maps, which the cascades share.
    up: Vec3,
    lean: [f32; 2],
    /// How much of what is level is along each at most.
    level: [f32; 2],
    /// From across the sunlight, m, to the place of each cascade: the scale
    /// and the offset.
    places: [(f32, [f32; 2]); CASCADES],
    /// The lowest and the highest that anything is in the place of each
    /// cascade, m.
    range: [[f32; 2]; CASCADES],
}

impl<'a> Heights<'a> {
    /// Without casters, over ground `below` m under the camera.
    pub fn new(cascades: &'a [Cascade; CASCADES], up: Vec3, below: f32) -> Heights<'a> {
        let places = cascades.each_ref().map(|Cascade { light, reach, .. }| ((1.0 / (reach * WIDER)) as f32, [light.w_axis.x / WIDER as f32, light.w_axis.y / WIDER as f32]));
        let mut heights = Heights { held: vec![NO_TOP; CASCADES * HEIGHTS * HEIGHTS], rows: vec![NO_TOP; CASCADES * HEIGHTS], blocks: Default::default(), cascades, up, lean: [0.0; 2], level: [0.0; 2], places, range: [[-below; 2]; CASCADES] };
        heights.lean = heights.across(up);
        heights.level = heights.lean.map(|lean| (1.0 - lean * lean).max(0.0).sqrt());
        heights
    }

    /// Where something is across the sunlight, m along the maps' axes.
    fn across(&self, p: Vec3) -> [f32; 2] {
        let p = self.cascades[0].light.transform_vector3(p) * self.cascades[0].reach as f32;
        [p.x, p.y]
    }

    /// The same in the place of a cascade, and how far `half` m is there.
    fn place(&self, n: usize, at: [f32; 2], half: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let (scale, from) = self.places[n];
        ([at[0] * scale + from[0], at[1] * scale + from[1]], half.map(|half| half * scale))
    }

    /// With a caster, from the camera, of any cascade.
    pub fn add(&mut self, caster: &Bounds) {
        let at = self.across(caster.centre);
        let half = caster.along(self.up, self.lean, self.level);
        for n in (0..CASCADES).rev() {
            let ([x, y], r) = self.place(n, at, half);
            // Off this one's place, and so off the finer ones'.
            if x.abs() - r[0] > 1.0 || y.abs() - r[1] > 1.0 {
                return;
            }
            let [low, high] = &mut self.range[n];
            (*low, *high) = (low.min(caster.low), high.max(caster.high));
            // In the largest blocks that fit, which lie over each other at
            // the end: near the camera one caster covers half the squares.
            let (x, y) = (squares(x, r[0]), squares(y, r[1]));
            let Some(size) = x.len().min(y.len()).checked_ilog2() else { continue };
            let (side, size) = (1 << size, size as usize);
            let held = match size.checked_sub(1) {
                None => &mut self.held[n * HEIGHTS * HEIGHTS..],
                Some(size) => {
                    let blocks = &mut self.blocks[n][size];
                    blocks.resize(HEIGHTS * HEIGHTS, NO_TOP);
                    &mut blocks[..]
                }
            };
            for at_y in y.clone().step_by(side) {
                for at_x in x.clone().step_by(side) {
                    let held = &mut held[at_y.min(y.end - side) * HEIGHTS + at_x.min(x.end - side)];
                    *held = if caster.high > *held { caster.high } else { *held };
                }
            }
        }
    }

    /// Puts the blocks in the squares: each in the four of half its size.
    fn settle(&mut self) {
        for n in 0..CASCADES {
            for size in (0..BLOCKS).rev() {
                let blocks = std::mem::take(&mut self.blocks[n][size]);
                if blocks.is_empty() {
                    continue;
                }
                let half = 1 << size;
                let held = match size.checked_sub(1) {
                    None => &mut self.held[n * HEIGHTS * HEIGHTS..][..HEIGHTS * HEIGHTS],
                    Some(size) => {
                        self.blocks[n][size].resize(HEIGHTS * HEIGHTS, NO_TOP);
                        &mut self.blocks[n][size][..]
                    }
                };
                for (down, across) in [(0, 0), (0, half), (half, 0), (half, half)] {
                    for (from, to) in blocks.chunks_exact(HEIGHTS).zip(held.chunks_exact_mut(HEIGHTS).skip(down)) {
                        highest_of(&mut to[across..], from);
                    }
                }
            }
        }
        for (row, held) in self.rows.iter_mut().zip(self.held.chunks_exact(HEIGHTS)) {
            *row = held.iter().fold(NO_TOP, |a, b| a.max(*b));
        }
    }

    /// Whether something is so far across the sunlight that it is in the
    /// places of the coarser cascades alone, whose squares are 210 m.
    pub fn far(&self, centre: Vec3, radius: f32) -> bool {
        let ([x, y], r) = self.place(2, self.across(centre), [radius; 2]);
        x.abs() - r[0] > 1.0 || y.abs() - r[1] > 1.0
    }

    /// The most of `shadows`, which gives no less for more height, over the
    /// highest within `half` m along each axis of `at` across the sunlight,
    /// and `worst`: by the finest place, from cascade `n`'s on, that holds
    /// all of that. It reads no row that cannot make it more.
    fn worst(&self, n: usize, at: [f32; 2], half: [f32; 2], worst: Shadows, shadows: impl Fn(f32) -> Shadows) -> Shadows {
        let holds = |&n: &usize| {
            let ([x, y], r) = self.place(n, at, half);
            x.abs() + r[0] < 1.0 && y.abs() + r[1] < 1.0
        };
        let n = (n..CASCADES - 1).find(holds).unwrap_or(CASCADES - 1);
        let ([x, y], r) = self.place(n, at, half);
        let across = squares(x, r[0]);
        squares(y, r[1]).map(|y| n * HEIGHTS + y).fold(worst, |worst, row| {
            if worst == Shadows::Soft || shadows(self.rows[row]) <= worst {
                return worst;
            }
            worst.max(shadows(self.held[row * HEIGHTS..][across.clone()].iter().fold(NO_TOP, |a, b| if *b > a { *b } else { a })))
        })
    }
}

/// Each of `to`, or of `from` where that is higher.
fn highest_of(to: &mut [f32], from: &[f32]) {
    for (to, from) in to.iter_mut().zip(from) {
        *to = if *from > *to { *from } else { *to };
    }
}

/// The squares of a `Heights` within `r` of `x`, both as the map has them.
/// It rounds with `as`: `floor` is a call into the C library on x86-64.
fn squares(x: f32, r: f32) -> std::ops::Range<usize> {
    let square = |x: f32| (x * 0.5 + 0.5) * HEIGHTS as f32;
    let whole = |x: f32| x.clamp(0.0, HEIGHTS as f32) as usize;
    let end = square(x + r);
    whole(square(x - r))..if end < 0.0 { 0 } else { (whole(end) + 1).min(HEIGHTS) }
}

/// The tallest thing that stands on the ground anywhere, m: the Burj
/// Khalifa, 828 m (Council on Tall Buildings and Urban Habitat, 2010),
/// rounded up.
const TALLEST: f32 = 830.0;

/// The sun and what stands in it, in a frame.
pub struct Lit<'a> {
    heights: &'a Heights<'a>,
    /// The sine of the sun's elevation, and the tangent of its angular radius.
    sin_e: f32,
    tan_r: f32,
    /// For each cascade, the map that is searched for how far in front the
    /// things are that shade a point in it (`penumbra_lit`, common.wgsl):
    /// the finest, that one or a coarser, whose texels read about a point
    /// hold the widest penumbra that anything about its map can throw on
    /// level ground.
    pub searched: [usize; CASCADES],
}

impl<'a> Lit<'a> {
    /// `sun`: its direction, and its angular radius, rad.
    pub fn new(heights: &'a mut Heights<'a>, sun: Vec3, sun_radius: f32) -> Lit<'a> {
        heights.settle();
        let heights = &*heights;
        let (sin_e, tan_r) = (sun.dot(heights.up), sun_radius.tan());
        let searched = std::array::from_fn(|n| {
            let [low, high] = heights.range[n];
            let widest = (high - low).min(TALLEST) * tan_r * (1.0 - sin_e * sin_e).max(0.0).sqrt() / sin_e.max(1e-3);
            (n..CASCADES - 1).find(|&s| 2.5 * heights.cascades[s].texel as f32 >= widest).unwrap_or(CASCADES - 1)
        });
        Lit { heights, sin_e, tan_r, searched }
    }

    /// Whether something is too far off for `Heights` to tell places a
    /// hundred metres apart.
    pub fn far(&self, centre: Vec3, radius: f32) -> bool {
        self.heights.far(centre, radius)
    }

    /// How high the casters reach that the shaders may read of about each
    /// square of each cascade's map, in it or in the map searched for its
    /// shadows (`searched`), with how much higher than what is in front of
    /// a point they may be for being beside it (`cascade_front`,
    /// common.wgsl).
    pub fn tops(&self) -> [Tops; CASCADES] {
        let heights = self.heights;
        std::array::from_fn(|k| {
            let texel = heights.cascades[self.searched[k]].texel as f32;
            let reach = READ_OUT * texel;
            let higher = reach * (heights.lean[0].abs() + heights.lean[1].abs()) + texel;
            // From the finest place that holds the map and that much more.
            let side = heights.cascades[k].reach;
            let n = (k..CASCADES - 1).find(|&n| side + f64::from(reach) < 0.99 * WIDER * heights.cascades[n].reach).unwrap_or(CASCADES - 1);
            let light = &heights.cascades[k].light;
            let half = side as f32 / TOPS as f32;
            let middle = |i: usize, offset: f32| ((2 * i + 1) as f32 / TOPS as f32 - 1.0 - offset) * side as f32;
            let at: [(std::ops::Range<usize>, std::ops::Range<usize>); TOPS] = std::array::from_fn(|i| {
                let ([x, y], r) = heights.place(n, [middle(i, light.w_axis.x), middle(i, light.w_axis.y)], [half + reach; 2]);
                (squares(x, r[0]), squares(y, r[1]))
            });
            // Along y, whole rows at once, then along x.
            let mut bands = [[NO_TOP; HEIGHTS]; TOPS];
            for (band, (_, y)) in bands.iter_mut().zip(&at) {
                heights.held[n * HEIGHTS * HEIGHTS..][y.start * HEIGHTS..y.end * HEIGHTS].chunks_exact(HEIGHTS).for_each(|row| highest_of(band, row));
            }
            std::array::from_fn(|i| bands[i / TOPS][at[i % TOPS].0.clone()].iter().fold(NO_TOP, |a, b| if *b > a { *b } else { a }) + higher)
        })
    }

    /// The landmarks' shadows on some ground, from the camera.
    pub fn shadows(&self, ground: &Bounds) -> Shadows {
        let Heights { cascades, up, lean, level, .. } = *self.heights;
        let sin_e = self.sin_e;
        // The least that the shader divides by (`penumbra_lit`).
        if sin_e < 2e-3 {
            return Shadows::Soft;
        }
        let middle = self.heights.across(ground.centre);
        let half = ground.along(up, lean, level);
        let in_map = |n: usize, worst: Shadows| {
            // The highest thing in what is read of any of the maps to the
            // one searched, above the lowest point, and how far in front
            // that is.
            let reach = READ * cascades[self.searched[n]].texel as f32;
            self.heights.worst(n, middle, half.map(|half| half + reach), worst, |highest| {
                let above = highest - ground.low + reach * (lean[0].abs() + lean[1].abs());
                if above <= 0.0 {
                    Shadows::None
                } else if 1.001 * above / sin_e + 0.1 < 0.5 * cascades[n].texel as f32 / self.tan_r {
                    Shadows::Sharp
                } else {
                    Shadows::Soft
                }
            })
        };
        let mut worst = Shadows::None;
        for k in 0..CASCADES {
            let at = cascades[k].light.transform_point3(ground.centre);
            let r = 1.001 * ground.radius / cascades[k].reach as f32;
            let [x, y] = half.map(|half| 1.001 * half / cascades[k].reach as f32);
            if at.x.abs() - x > 1.0 || at.y.abs() - y > 1.0 || at.z + r < 0.0 || at.z - r > 1.0 {
                continue;
            }
            worst = in_map(k, worst);
            let edge = (at.x.abs() + x).max(at.y.abs() + y);
            // Blended into the next map from 0.8 of the way to its edge.
            if edge > 0.79 && k + 1 < CASCADES {
                worst = in_map(k + 1, worst);
            }
            // No point of it is left to the coarser maps.
            if worst == Shadows::Soft || (edge < 0.99 && at.z - r > 0.0 && at.z + r < 1.0) {
                break;
            }
        }
        worst
    }
}

/// What `landmark_shadow` (common.wgsl) finds all over some ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shadows {
    /// It is 1: no landmark is in front.
    None,
    /// No landmark is far enough in front to blur its shadow more than its
    /// map does (`penumbra_lit`): the search for how much finds nothing.
    Sharp,
    Soft,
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
    cascades_about(&[DVec3::ZERO; CASCADES], camera, sun, size)
}

/// The cascades of a frame, and what they were made for.
#[derive(Clone, Copy, Debug)]
pub struct Made {
    pub camera: DVec3,
    pub sun: Vec3,
    pub size: u32,
    pub cascades: [Cascade; CASCADES],
}

/// The cascades of the frame after `before`, each with its grid turned about
/// the corner that was its middle; none before, as `cascades_of`. A still
/// keeps the ones it began with, bit for bit.
pub fn cascades_after(before: Option<&Made>, camera: DVec3, sun: Vec3, size: u32) -> [Cascade; CASCADES] {
    match before {
        None => cascades_of(camera, sun, size),
        Some(made) if (made.camera, made.sun, made.size) == (camera, sun, size) => made.cascades,
        Some(made) => cascades_about(&made.cascades.map(|cascade| cascade.centre), camera, sun, size),
    }
}

/// The cascades with a corner of each one's grid at `corners`, ECEF, m.
fn cascades_about(corners: &[DVec3; CASCADES], camera: DVec3, sun: Vec3, size: u32) -> [Cascade; CASCADES] {
    let (x, y, z) = axes(sun.as_dvec3());
    std::array::from_fn(|k| {
        let reach = CASCADE_REACH[k];
        let texel = 2.0 * reach / size as f64;
        // The camera's place along each axis from the grid's corner, moved
        // to a whole number of texels, in f64.
        let corner = corners[k];
        let camera = camera - corner;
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
            centre: corner + (x * cx + y * cy + z * cz),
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
    /// How high it reaches, m from the camera along the vertical there.
    pub high: f32,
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
    /// The camera's vertical.
    pub up: Vec3,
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
    /// least a sixteenth of a texel wide (`GONE` in parts.wgsl) and high
    /// enough (`shades_above`).
    pub fn needed(&self, caster: &Caster) -> [bool; CASCADES] {
        let length = shadow_length(caster.tallest, self.elevation);
        let sight = Sight::new(self.sun, self.rotation, self.tan_y, self.aspect);
        std::array::from_fn(|k| {
            caster.widest >= self.cascades[k].texel as f32 / 16.0
                && needs(&self.cascades, k, caster.centre, caster.radius, length, &sight)
                && caster.high > shades_above(&self.cascades[k], &sight, &[], self.up, self.sun)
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
pub fn needs(cascades: &[Cascade; CASCADES], k: usize, centre: Vec3, radius: f32, length: f32, sight: &Sight) -> bool {
    let cascade = &cascades[k];
    let depth = cascade.light.transform_point3(centre).z;
    casts_into(cascade, centre, radius)
        && depth + (radius + length + 4.0 * cascade.texel as f32) / (2.0 * cascade.reach as f32) >= 0.0
        && !inside_finer(cascades, k, centre, radius, length)
        && sight.sees_shadow(cascade, centre, radius, length)
}

/// How much higher than a point a caster that shades it may at least be,
/// texels: a lookup reads depths up to `READ_OUT` texels about the point,
/// each on a plane that may slope by 5 (`landmark_shadow`, common.wgsl), and
/// a thin part is widened by half a texel.
const LOWER: f64 = 40.0;

/// How high a caster must reach to shade anything that the picture reads
/// from a cascade (`read`), m from the camera along `up`: higher than the
/// lowest of what is in view in the cube, since sunlight only goes down.
/// High over the ground, nothing there casts into the finer cascades. With
/// the sun no higher than level, any caster may.
pub fn shades_above(cascade: &Cascade, sight: &Sight, apart: &[(Vec3, f32)], up: Vec3, sun: Vec3) -> f32 {
    if sun.dot(up) <= 0.0 {
        return f32::NEG_INFINITY;
    }
    let back = cascade.light.inverse();
    let seen = in_view(cascade, sight).map(|at| back.transform_point3(at).dot(up));
    let lowest = seen.chain(apart.iter().map(|&(centre, radius)| centre.dot(up) - radius)).fold(0.0, f32::min);
    lowest - (LOWER * cascade.texel + ABOUT * cascade.reach) as f32
}

/// How far a shadow of a thing `tallest` m high runs along the sunlight
/// at most, m, with the sun `elevation` rad up: as far as the bridges'
/// casters follow it (`gpu::Renderer::prepare_bridge_casters`).
pub fn shadow_length(tallest: f32, elevation: f32) -> f32 {
    tallest / elevation.sin().max(0.02)
}

/// The camera's view as the shadows fall across it: what of `Sight::sees_shadow`
/// is the same for every caster of a frame.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    /// From the world to the camera.
    turn: glam::Quat,
    /// Each side of the view: its normal in the camera's axes, inward, how
    /// long that is, and how fast the sunlight goes in through it.
    sides: [(Vec3, f32, f32); 4],
}

impl Sight {
    /// `sun`: towards it. `camera`: its rotation. `tan_y`: the tangent of half
    /// its field of view up and down.
    pub fn new(sun: Vec3, camera: glam::Quat, tan_y: f32, aspect: f32) -> Sight {
        let turn = camera.conjugate();
        let (ray, tan_x) = (turn * -sun, tan_y * aspect);
        let sides = [Vec3::new(1.0, 0.0, -tan_x), Vec3::new(-1.0, 0.0, -tan_x), Vec3::new(0.0, 1.0, -tan_y), Vec3::new(0.0, -1.0, -tan_y)];
        Sight { turn, sides: sides.map(|side| (side, side.length(), side.dot(ray))) }
    }

    /// Whether any point downstream of a caster's bounding sphere, up to
    /// `length` m along the sunlight from it, where its shadow meets the ground
    /// (`shadow_length`), can reach both the camera frustum and this cascade's
    /// receiver cube. Clip the shadow ray against each plane expanded by the
    /// sphere radius. Four extra texels cover widening, normal offset and PCF.
    pub fn sees_shadow(&self, cascade: &Cascade, centre: Vec3, radius: f32, length: f32) -> bool {
        let radius = radius + 4.0 * cascade.texel as f32;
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
        let eye = self.turn * centre;
        for (side, long, slope) in self.sides {
            let offset = side.dot(eye) + radius * long;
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
}

/// How far out of the view something may read a map, of the cascade's reach:
/// a tree far off is lit at its corners, some of them out of the view.
const ABOUT: f64 = 1.0 / 30.0;

/// The corners of what the camera's view holds of a cascade's cube, as its
/// map has them, but for the camera itself.
fn in_view<'a>(cascade: &Cascade, sight: &'a Sight) -> impl Iterator<Item = Vec3> + 'a {
    let back = cascade.light.inverse();
    let corner = |i: usize| Vec3::new(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { 0.0 } else { 1.0 });
    // How far a point of the cube is within a side of the view.
    let within = move |at: Vec3, side: Vec3| side.dot(sight.turn * back.transform_point3(at));
    // The view is a pyramid from the camera, so what it holds of the cube is
    // between the camera and what it holds of the cube's faces.
    let faces = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
    faces.into_iter().flat_map(move |face| {
        sight.sides.iter().fold(face.map(corner).to_vec(), |polygon, &(side, ..)| {
            (0..polygon.len()).flat_map(|i| {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                let (in_a, in_b) = (within(a, side), within(b, side));
                let crossed = (in_a >= 0.0) != (in_b >= 0.0);
                [(in_a >= 0.0).then_some(a), crossed.then(|| a.lerp(b, in_a / (in_a - in_b)))].into_iter().flatten()
            }).collect()
        })
    })
}

/// The part of a cascade's map that a picture reads, texels from its first
/// column and row: the first and the count each way. All in the camera's
/// view and in the cascade's cube, whichever finer cascade holds it, and
/// each of `apart`: a sphere, its centre relative to the camera, that reads
/// the map though it may be out of the view, such as a rotor's hub. The rest
/// of the map need not be drawn. `Sight::sees_shadow` leaves out the casters
/// by the same view.
///
/// About it go the texels that a lookup reads (`cascade_texels`,
/// common.wgsl) with the normal's offset, and `ABOUT`.
pub fn read(cascade: &Cascade, sight: &Sight, apart: &[(Vec3, f32)], size: u32) -> [u32; 4] {
    let camera = cascade.light.transform_point3(Vec3::ZERO);
    let spheres = apart.iter().flat_map(|&(centre, radius)| {
        let (at, across) = (cascade.light.transform_point3(centre), Vec3::splat(radius / cascade.reach as f32));
        [at - across, at + across]
    });
    let (low, high) = in_view(cascade, sight).chain(spheres).fold((camera, camera), |(low, high), at| (low.min(at), high.max(at)));
    let texels = size as f32;
    let margin = 8.0 + texels * (0.5 * ABOUT) as f32;
    // The map's rows go down as its y goes up.
    let span = |low: f32, high: f32| {
        let first = ((low * 0.5 + 0.5) * texels - margin).floor().clamp(0.0, texels) as u32;
        let end = ((high * 0.5 + 0.5) * texels + margin).ceil().clamp(0.0, texels) as u32;
        [first, end - first]
    };
    let ([x, width], [y, height]) = (span(low.x, high.x), span(-high.y, -low.y));
    [x, y, width, height]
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
    let far = shaded_to(cascade);
    let turn = (far / (sphere - far).max(1.0)).atan();
    let elevation = f64::from(sun.normalize().dot(up.normalize())).clamp(-1.0, 1.0).asin();
    in_sight(elevation + turn, (altitude + AIRCRAFT_ABOVE).max(HIGHEST_RECEIVER), radius)
}

/// How far from the camera the corners may be of a triangle with a pixel in
/// the cascade's cube, m (`sunlit`).
pub fn shaded_to(cascade: &Cascade) -> f64 {
    2.0 * 3f64.sqrt() * (cascade.reach + 2.0 * cascade.texel)
}

/// Whether some of the sun, of angular radius `radius`, is above the
/// horizon at `height` m above sea level, where it is `elevation` up, both
/// rad: `above_horizon` (atmosphere.wgsl), with `sunlit`'s margin.
fn in_sight(elevation: f64, height: f64, radius: f32) -> bool {
    let mu_s = elevation.min(std::f64::consts::FRAC_PI_2).sin();
    let sin_h = R_TABLES / (R_TABLES + height.max(0.0));
    let cos_h = -(1.0 - sin_h * sin_h).max(0.0).sqrt();
    mu_s - cos_h > -sin_h * f64::from(radius) - 1e-4
}

/// The sun as the shaders have it for the things in a frame: for each,
/// how near the camera it may light any of it. After sunset it lights no
/// low ground, whatever higher ground there is elsewhere on the earth.
pub struct Sunlight {
    /// The camera from the centre of the sphere that the shaders turn up
    /// on (`up_at` in terrain.wgsl, `landmark_up` in landmark.wgsl), m.
    camera: DVec3,
    up: Vec3,
    altitude: f64,
    sun: DVec3,
    radius: f32,
}

impl Sunlight {
    /// `up`, `altitude` and `sphere` as `sunlit` has them.
    pub fn new(up: Vec3, altitude: f64, sphere: f64, sun: Vec3, radius: f32) -> Sunlight {
        Sunlight { camera: up.as_dvec3().normalize() * sphere, up, altitude, sun: sun.as_dvec3().normalize(), radius }
    }

    /// How near the camera it may light a point within `around` m of
    /// `centre`, from the camera, that is at most `height` m above sea level
    /// and in view: m, and infinite if it lights none.
    ///
    /// What is in view is no further round the earth than the camera's
    /// horizon and the point's own together, and the sun no more than that
    /// higher there. The shaders work the light out at a triangle's corners,
    /// and one of them may be farther than what is seen of it: ground at its
    /// coarsest has triangles half of `around` long (`terrain::STRIDES`).
    pub fn nearest(&self, centre: Vec3, around: f32, height: f64) -> f32 {
        let at = self.camera + centre.as_dvec3();
        let turn = f64::from(around) / at.length();
        let elevation = |up: DVec3| up.normalize().dot(self.sun).clamp(-1.0, 1.0).asin();
        let horizon = |height: f64| (R_TABLES / (R_TABLES + height.max(0.0))).acos();
        let there = elevation(at) + turn.min(1.0).asin();
        let seen = elevation(self.camera) + horizon(self.altitude) + horizon(height) + (turn / 2.0).min(1.0).asin();
        if in_sight(there.min(seen), height, self.radius) { (centre.length() - around).max(0.0) } else { f32::INFINITY }
    }

    /// The same for all that `bounds` holds, from the camera and along its
    /// vertical.
    pub fn nearest_of(&self, bounds: &Bounds) -> f32 {
        self.nearest(bounds.centre, bounds.radius, self.altitude + f64::from(bounds.high))
    }

    /// The same for a ball, before what is in it is asked.
    pub fn nearest_in_ball(&self, centre: Vec3, radius: f32) -> f32 {
        self.nearest(centre, radius, self.altitude + f64::from(centre.dot(self.up) + radius))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every point that a picture can show has the texels that its lookup
    /// reads in the part of each map that is drawn, however the camera is
    /// turned, and by a level view that part is a good deal less than the map.
    #[test]
    fn a_picture_reads_the_part_of_a_map_that_is_drawn() {
        let (tan_y, aspect) = (0.47_f32, 1.6_f32);
        let camera = DVec3::new(-2.7e6, -4.3e6, 3.8e6);
        let up = camera.normalize().as_vec3();
        let east = Vec3::Z.cross(up).normalize();
        let turned = |yaw: f32, pitch: f32, roll: f32| {
            let north = up.cross(east);
            glam::Quat::from_mat3(&glam::Mat3::from_cols(east, up, -north)) * glam::Quat::from_euler(glam::EulerRot::YXZ, yaw, pitch, roll)
        };
        let mut shares = Vec::new();
        for elevation in [0.03_f32, 0.5, 1.5] {
            let sun = (east * elevation.cos() + up * elevation.sin()).normalize();
            let all = cascades(camera, sun);
            for (yaw, pitch, roll) in (0..12).flat_map(|k| [(0.0, 0.0), (-0.6, 0.4), (1.2, 3.0)].map(|(pitch, roll)| (k as f32 * 0.55, pitch, roll))) {
                let rotation = turned(yaw, pitch, roll);
                let sight = Sight::new(sun, rotation, tan_y, aspect);
                for cascade in &all {
                    let [x, y, width, height] = read(cascade, &sight, &[], CASCADE_SIZE);
                    let floor = shades_above(cascade, &sight, &[], up, sun);
                    assert!(x + width <= CASCADE_SIZE && y + height <= CASCADE_SIZE);
                    if pitch == 0.0 {
                        shares.push((width * height) as f64 / (CASCADE_SIZE as f64).powi(2));
                    }
                    for k in 0..20 * 20 * 12 {
                        let part = |n: u32| (n as f32 + 0.5) / 20.0 * 2.0 - 1.0;
                        let ray = rotation * Vec3::new(part(k % 20) * tan_y * aspect, part(k / 20 % 20) * tan_y, -1.0);
                        let at = cascade.light.transform_point3(ray * cascade.reach as f32 * 1.8 * ((k / 400) as f32 + 0.5) / 12.0);
                        if at.x.abs().max(at.y.abs()) >= 1.0 || !(0.0..=1.0).contains(&at.z) {
                            continue;
                        }
                        let texel = (Vec3::new(at.x, -at.y, 0.0) * 0.5 + 0.5) * CASCADE_SIZE as f32;
                        let drawn = |t: f32, first: u32, count: u32| (t - 6.0).max(0.0) >= first as f32 && (t + 6.0).min(CASCADE_SIZE as f32) <= (first + count) as f32;
                        assert!(drawn(texel.x, x, width) && drawn(texel.y, y, height), "{texel} outside {x} {y} {width} {height}");
                        // What is in front of it, as far aside as it is read.
                        let place = cascade.light.inverse().transform_point3(at);
                        let aside = READ_OUT * cascade.texel as f32;
                        assert!(place.dot(up) - aside > floor, "{} m up is under {floor}", place.dot(up) - aside);
                    }
                }
            }
        }
        let mean = shares.iter().sum::<f64>() / shares.len() as f64;
        println!("a level view reads {:.0} % of a map", 100.0 * mean);
        assert!(mean < 0.6, "{mean}");
    }

    /// From 600 m over the ground, what stands on it casts into the coarser
    /// maps alone, and by a level sun into any.
    #[test]
    fn nothing_far_below_casts_into_the_finest_maps() {
        let camera = DVec3::new(-2.7e6, -4.3e6, 3.8e6);
        let up = camera.normalize().as_vec3();
        let east = Vec3::Z.cross(up).normalize();
        let rotation = glam::Quat::from_mat3(&glam::Mat3::from_cols(east, up, east.cross(up)));
        for (elevation, none) in [(1.0_f32, 2), (0.3, 2), (-0.01, 0)] {
            let sun = east * elevation.cos() + up * elevation.sin();
            let sight = Sight::new(sun, rotation, 0.7, 1.6);
            let floors = cascades(camera, sun).map(|cascade| shades_above(&cascade, &sight, &[], up, sun));
            assert_eq!(floors.iter().filter(|floor| -600.0 + 50.0 <= **floor).count(), none, "{floors:?} at {elevation}");
        }
    }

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
        let visible = |x| Sight::new(sun, glam::Quat::IDENTITY, 0.5, 1.0).sees_shadow(&cascade, Vec3::new(x, 0.0, -50.0), 2.0, f32::INFINITY);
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
        let visible = |y| Sight::new(sun, camera, 0.5, 1.).sees_shadow(&cascade, Vec3::new(100., y, 0.), 1., f32::INFINITY);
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

    /// Nor does it move in the texels as the sun does, wherever on the earth
    /// and however fast the camera flies: by less than a five hundredth of a
    /// texel from frame to frame at the edge of any map. And the camera stays
    /// in the middle.
    #[test]
    fn the_texels_stay_where_they_are_as_the_sun_moves() {
        // The earth's turn in a frame of 60 a second.
        let turn = std::f64::consts::TAU / 86_164.0 / 60.0;
        for (lat, lon) in [(0.0f64, 0.0f64), (37.8, -122.4), (-54.8, -68.3), (89.9, 10.0)] {
            let (lat, lon) = (lat.to_radians(), lon.to_radians());
            let up = DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
            let east = DVec3::Z.cross(up).normalize();
            for speed in [0.0, 60.0, 600.0] {
                let mut before: Option<Made> = None;
                for frame in 0..600 {
                    let camera = up * 6.371e6 + east * speed * f64::from(frame) / 60.0;
                    let sun = (glam::DQuat::from_rotation_z(-turn * f64::from(frame)) * (up + east).normalize()).as_vec3();
                    let cascades = cascades_after(before.as_ref(), camera, sun, CASCADE_SIZE);
                    if let Some(was) = before {
                        for k in 0..CASCADES {
                            let (x, y, _) = axes(sun.as_dvec3());
                            for side in [x, -x, y, -y] {
                                let point = camera + side * CASCADE_REACH[k];
                                let shift = texel_of(&cascades[k], camera, point) - texel_of(&was.cascades[k], was.camera, point);
                                assert!((shift - shift.round()).length() < 2e-3, "map {k} at {speed} m/s, frame {frame}: {shift}");
                            }
                            let at = cascades[k].light.transform_point3(Vec3::ZERO);
                            assert!(at.truncate().abs().max_element() <= 1.0 / CASCADE_SIZE as f32 + 1e-6, "{at}");
                        }
                    }
                    before = Some(Made { camera, sun, size: CASCADE_SIZE, cascades });
                }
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

    /// Each square has the highest of the casters that cover it, however many
    /// squares each covers.
    #[test]
    fn each_square_has_the_highest_caster_over_it() {
        let all = cascades(DVec3::new(6_378_137.0, 0.0, 0.0), sun());
        let mut heights = Heights::new(&all, Vec3::X, 60.0);
        let mut want = vec![NO_TOP; CASCADES * HEIGHTS * HEIGHTS];
        for n in 0..600_u32 {
            let any = |stream: u32| noise::xxh32(stream, &[n]) as f32 / 2.0_f32.powi(32);
            let wide = 10.0_f32.powf(4.0 * any(1));
            let place = |stream: u32| (any(stream) - 0.5) * 10.0_f32.powf(1.0 + 3.0 * any(5));
            let caster = Bounds { centre: Vec3::new(place(2), place(3), place(4)), radius: wide, low: 0.0, high: 100.0 * any(6) };
            heights.add(&caster);
            let (at, half) = (heights.across(caster.centre), caster.along(heights.up, heights.lean, heights.level));
            for k in 0..CASCADES {
                let ([x, y], r) = heights.place(k, at, half);
                for y in squares(y, r[1]) {
                    for x in squares(x, r[0]) {
                        let square = &mut want[(k * HEIGHTS + y) * HEIGHTS + x];
                        *square = square.max(caster.high);
                    }
                }
            }
        }
        heights.settle();
        assert!(heights.held == want);
        assert!(want.iter().any(|h| *h == NO_TOP) && want.iter().any(|h| *h > 0.0));
    }

    /// Nothing a caster holds is farther in front of a point than its
    /// square's top allows (`cascade_front`, common.wgsl), however far off
    /// their verticals are, wherever the caster is under its top and the
    /// point is in the map, the texels read about it in the map searched
    /// among them. And a square far from every caster has none.
    #[test]
    fn nothing_is_farther_in_front_than_the_tops_allow() {
        let radius = 6_371_000.0_f64;
        let camera = DVec3::new(radius + 300.0, 0.0, 0.0);
        let up = Vec3::X;
        let sun_radius = 0.00465_f32;
        for degrees in [2.0_f64, 10.0, 35.0, 75.0, 90.0] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let sun = DVec3::new(sin, 0.8 * cos, 0.6 * cos);
            let all = cascades(camera, sun.as_vec3());
            let far = Vec3::new(700.0, -20_000.0, 9_000.0);
            assert!((all[0].light.transform_vector3(far).dot(up_along(&all[0], up)) - far.dot(up)).abs() < 0.1);
            let (across, along, _) = axes(sun);
            for (k, cascade) in all.iter().enumerate() {
                for i in 0..64 {
                    // A caster `tall` m high and `half` m to each side, on
                    // the ground some way from the camera.
                    let part = |n: u32| f64::from((i * n) % 64) / 32.0 - 1.0;
                    let vertical = DVec3::new(1.0, part(5) * 0.9 * cascade.reach / radius, part(11) * 0.9 * cascade.reach / radius).normalize();
                    let (tall, half) = (3.0 + f64::from(i) * 5.0, 2.0 + f64::from(i % 7) * 20.0);
                    let origin = vertical * radius;
                    let side = vertical.cross(DVec3::Z).normalize();
                    let caster = Bounds { centre: (vertical * (tall / 2.0)).as_vec3(), radius: (tall / 2.0).hypot(half) as f32, low: 0.0, high: tall as f32 };
                    let mut heights = Heights::new(&all, up, 300.0);
                    heights.add(&caster.from_camera((origin - camera).as_vec3(), vertical.as_vec3(), up));
                    let lit = Lit::new(&mut heights, sun.as_vec3(), sun_radius);
                    let (tops, texel) = (lit.tops()[k], all[lit.searched[k]].texel);
                    for (sideways, rise) in [(-1.0, 1.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (-1.0, 0.5)] {
                        let caster = origin + side * (half * sideways) + vertical * (tall * rise);
                        for front in [0.0, 1.0, 20.0, 600.0, 3_000.0] {
                            for (x, y) in [(0.0, 0.0), (4.5, 4.5), (-4.5, 4.5), (4.5, -4.5)] {
                                let point = caster - sun * front + (across * x + along * y) * texel - camera;
                                let at = cascade.light.transform_point3(point.as_vec3());
                                if at.x.abs() >= 1.0 || at.y.abs() >= 1.0 {
                                    continue;
                                }
                                let square = |x: f32| ((x * 0.5 + 0.5) * TOPS as f32) as usize;
                                let held = tops[square(at.y) * TOPS + square(at.x)];
                                let most = (f64::from(held) - point.x) / sin;
                                assert!(most >= front - 0.01, "sun {degrees}, reach {}: {front} m in front, {most} allowed", cascade.reach);
                            }
                        }
                    }
                    assert!(f64::from(caster.radius) + 2.0 * READ_OUT as f64 * texel > cascade.reach / 4.0 || tops.iter().any(|top| *top < -1e8));
                }
            }
        }
    }

    /// Ground said to have no landmark's shadow has none in front of any
    /// point of it, as far along the maps as they are read about it; and
    /// ground said to have a sharp one, none as far in front as the shader
    /// searches from (`penumbra_lit`). And each is said of some ground.
    #[test]
    fn ground_is_said_to_be_shaded_no_less_than_it_is() {
        let radius = 6_371_000.0_f64;
        let camera = DVec3::new(radius + 60.0, 0.0, 0.0);
        let sun_radius = 0.00465_f32;
        let mut said = [0; 3];
        for degrees in [4.0_f64, 20.0, 50.0, 80.0] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let sun = DVec3::new(sin, 0.8 * cos, 0.6 * cos);
            let all = cascades(camera, sun.as_vec3());
            let (across, along, _) = axes(sun);
            for i in 0..200_u32 {
                let part = |n: u32, of: f64| (f64::from((i * n) % 101) / 50.0 - 1.0) * of;
                let of = [60.0, 400.0, 3_000.0][i as usize % 3];
                // A caster on the ground, and ground some way from it.
                let (tall, half) = (2.0 + f64::from(i % 9) * 9.0, 2.0 + f64::from(i % 5) * 12.0);
                let foot = DVec3::new(radius, part(7, of), part(31, of)) - camera;
                let middle = foot + DVec3::X * (tall / 2.0);
                let r = (tall / 2.0).hypot(half);
                let mut heights = Heights::new(&all, Vec3::X, 60.0);
                let caster = Bounds { centre: middle.as_vec3(), radius: r as f32, low: foot.x as f32, high: (foot.x + tall) as f32 };
                heights.add(&caster);
                let ground = foot + DVec3::new(0.0, part(13, of), part(47, of));
                let wide = 5.0 + f64::from(i % 4) * 25.0;
                let lit = Lit::new(&mut heights, sun.as_vec3(), sun_radius);
                let is = lit.shadows(&Bounds { centre: ground.as_vec3(), radius: wide as f32, low: ground.x as f32, high: ground.x as f32 });
                said[is as usize] += 1;
                for (y, z) in (-4..=4).flat_map(|y| (-4..=4).map(move |z| (f64::from(y) / 4.0, f64::from(z) / 4.0))).filter(|(y, z)| y.hypot(*z) <= 1.0) {
                    let point = ground + DVec3::new(0.0, y, z) * wide;
                    let at = |n: usize| all[n].light.transform_point3(point.as_vec3());
                    let Some(k) = (0..CASCADES).find(|&n| at(n).x.abs().max(at(n).y.abs()) < 1.0) else { continue };
                    let next = if at(k).x.abs().max(at(k).y.abs()) > 0.8 { (k + 1).min(CASCADES - 1) } else { k };
                    for n in k..=next {
                        let reach = 5.0 * all[n].texel;
                        let far = [-1.0, 0.0, 1.0].into_iter().flat_map(|y| [-1.0, 0.0, 1.0].map(|z| (y, z))).flat_map(|(y, z)| [0.0, 0.5, 1.0].map(|x| foot + DVec3::new(x * tall, y * half / 2f64.sqrt(), z * half / 2f64.sqrt())));
                        let front = far.map(|c| c - point).filter(|c| c.dot(across).abs() <= reach && c.dot(along).abs() <= reach).map(|c| c.dot(sun)).fold(f64::NEG_INFINITY, f64::max);
                        let most = match is {
                            Shadows::None => 0.0,
                            Shadows::Sharp => 0.5 * all[n].texel / f64::from(sun_radius).tan(),
                            Shadows::Soft => f64::INFINITY,
                        };
                        assert!(front <= most, "sun {degrees}, {i}: {front} m in front of ground said to be {is:?}");
                    }
                }
            }
        }
        assert!(said.iter().all(|n| *n > 10), "{said:?}");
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

    /// Where `Sunlight` says no, the shader's sunlight is zero at every
    /// point of the bounds; and it says no soon after sunset to low ground,
    /// and later to high ground.
    #[test]
    fn what_the_sun_does_not_light_has_no_sunlight() {
        const SPHERE: f64 = 6.372e6;
        let radius = 0.27_f32.to_radians();
        // The first of the sun's elevations, in twentieths of a degree, at
        // which nothing at `height` within `around` of a place is lit.
        let dark_from = |altitude: f64, away: f64, around: f64, height: f64| {
            let horizon = |height: f64| SPHERE * (R_TABLES / (R_TABLES + height)).acos();
            let centre = DVec3::new((away / SPHERE).cos() - 1.0, (away / SPHERE).sin(), 0.0) * SPHERE;
            (0..400).map(|n| -f64::from(n) / 20.0).find(|degrees: &f64| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                let sun = DVec3::new(sin, cos, 0.0);
                let unlit = Sunlight::new(Vec3::X, altitude, SPHERE, sun.as_vec3(), radius).nearest(centre.as_vec3(), around as f32, height) == f32::INFINITY;
                for (n, h) in (0..=8).flat_map(|n| [0.0, 0.5, 1.0].map(|h| (n, h * height))).filter(|_| unlit) {
                    let angle = f64::from(n) / 8.0 * std::f64::consts::TAU;
                    let point = centre + DVec3::new(0.0, angle.cos(), angle.sin()) * around;
                    let up = (point + DVec3::X * SPHERE).normalize();
                    if SPHERE * up.dot(DVec3::X).acos() > horizon(altitude) + horizon(h) {
                        continue;
                    }
                    assert_eq!(above_horizon(h, up.dot(sun), f64::from(radius)), 0.0, "{degrees} degrees, {point} m, {h} m up");
                }
                unlit
            }).unwrap()
        };
        assert!(dark_from(150.0, 0.0, 1000.0, 100.0) > -0.8);
        for (altitude, away, around) in [(150.0, 0.0, 500.0), (150.0, 40_000.0, 10_000.0), (3000.0, -150_000.0, 30_000.0)] {
            let [low, hills, everest] = [0.0, 1200.0, 8849.0].map(|height| dark_from(altitude, away, around, height));
            assert!(low > hills && hills > everest, "{low} {hills} {everest}");
        }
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
