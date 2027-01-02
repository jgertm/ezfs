//! No level that the build shaped lets the background through where the
//! playable model is solid, and the finest has no gaps that are lines of dots.
//! Each is drawn from all round at the pixels that the page draws it at,
//! with the back faces left out and thin parts widened and faded as
//! `render/shaders/parts.wgsl` does it.

use glam::{Vec2, Vec3};
use landmark_format::{index::{FLAT_ENOUGH, GONE}, mesh::Faces};

use crate::soup;

/// Samples along each side of a pixel.
const SAMPLES: usize = 3;
/// The most pixels along a side of a picture, and the least across an
/// aircraft that has an inside to look at.
const PIXELS: (f32, f32) = (240.0, 6.0);
/// How much of the background may show in a pixel: less than the eye sees
/// in the haze of the distance.
const SHOWS: f32 = 0.1;
/// The most pixels of the solid ones that may be open, and the share.
const HOLE: usize = 8;
const OPEN: f32 = 0.02;

/// A corner of a triangle, and what its part is: `FaceVertex`.
struct Corner {
    at: Vec3,
    middle: Vec3,
    right: Vec3,
    up: Vec3,
    reach: f32,
}

fn corners(faces: &Faces) -> Vec<Corner> {
    faces.vertices.iter().map(|v| {
        let s = &faces.sections[usize::from(v.section)];
        Corner { at: v.position, middle: v.position - s.right * v.uv[0] - s.up * v.uv[1], right: s.right, up: s.up, reach: s.reach }
    }).collect()
}

/// `widened` of parts.wgsl: where a corner is moved to, and its cover.
fn widened(c: &Corner, sight: Vec3, pixel: f32) -> (Vec3, f32) {
    let axis = c.up.cross(c.right).normalize_or_zero();
    let thin = axis.cross(sight).try_normalize().unwrap_or_else(|| sight.any_orthonormal_vector());
    let long = sight.cross(thin);
    let half_thin = c.right.dot(thin).abs() + c.up.dot(thin).abs();
    let half_section = c.right.dot(long).abs() + c.up.dot(long).abs();
    let half_axis = c.reach * axis.dot(long).abs();
    let (mut widen, mut lengthen, mut cover) = (1.0f32, 1.0f32, 1.0f32);
    if half_thin > 0.0 {
        widen = (0.5 * pixel / half_thin).max(1.0);
        let gone = GONE as f32;
        let t = ((2.0 * half_thin / pixel - gone) / gone).clamp(0.0, 1.0);
        cover = t * t * (3.0 - 2.0 * t) / widen;
    }
    if half_section > 0.0 {
        lengthen = ((0.5 * pixel - half_axis) / half_section).max(1.0);
        cover *= (half_axis + half_section) / (half_axis + lengthen * half_section);
    }
    let from = c.at - c.middle;
    (c.at + (widen - 1.0) * from.dot(thin) * thin + (lengthen - 1.0) * from.dot(long) * long, cover)
}

/// Calls `sample` for each sample that a triangle covers, with the value
/// there of what its corners have. The corners are in samples.
fn fill(p: [Vec2; 3], cover: [f32; 3], side: usize, mut sample: impl FnMut(usize, f32)) {
    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let low = p[0].min(p[1]).min(p[2]).ceil().max(Vec2::ZERO);
    let high = p[0].max(p[1]).max(p[2]).floor().min(Vec2::splat(side as f32 - 1.0));
    for y in low.y as usize..(high.y + 1.0).max(0.0) as usize {
        for x in low.x as usize..(high.x + 1.0).max(0.0) as usize {
            let q = Vec2::new(x as f32, y as f32);
            let w = [1, 2, 0].map(|i| (p[(i + 1) % 3] - p[i]).perp_dot(q - p[i]) / area);
            if w.iter().all(|w| *w >= -1e-4) {
                sample(y * side + x, w[0] * cover[0] + w[1] * cover[1] + w[2] * cover[2]);
            }
        }
    }
}

/// How many pixels the playable model fills with a pixel all round, and how
/// many of them let the background through in a level.
fn through(real: &[[Vec3; 3]], level: &(Vec<Corner>, Vec<u32>), sight: Vec3, middle: Vec3, radius: f32, pixel: f32) -> (usize, usize) {
    let right = sight.cross(Vec3::Z).normalize();
    let up = right.cross(sight);
    let pixels = (2.0 * radius / pixel).ceil() as usize + 4;
    let side = pixels * SAMPLES;
    let place = |p: Vec3| Vec2::new((p - middle).dot(right), (p - middle).dot(up)) * (SAMPLES as f32 / pixel) + side as f32 / 2.0;
    let mut solid = vec![false; side * side];
    for t in real {
        fill(t.map(place), [1.0; 3], side, |n, _| solid[n] = true);
    }
    let mut left = vec![1.0f32; side * side];
    let at: Vec<_> = level.0.iter().map(|c| widened(c, sight, pixel)).collect();
    for t in level.1.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| at[t[i] as usize]);
        if (b.0 - a.0).cross(c.0 - a.0).dot(sight) < 0.0 {
            fill([a, b, c].map(|p| place(p.0)), [a.1, b.1, c.1], side, |n, cover| left[n] *= 1.0 - cover.clamp(0.0, 1.0));
        }
    }
    let samples = |x: usize, y: usize| (0..SAMPLES * SAMPLES).map(move |s| (y * SAMPLES + s / SAMPLES) * side + x * SAMPLES + s % SAMPLES);
    let whole: Vec<bool> = (0..pixels * pixels).map(|n| samples(n % pixels, n / pixels).all(|s| solid[s])).collect();
    let (mut inside, mut open) = (0, 0);
    for y in 1..pixels - 1 {
        for x in 1..pixels - 1 {
            // A level may be a pixel from the model: only what is solid a
            // pixel all round is inside.
            if (0..9).all(|n| whole[(y + n / 3 - 1) * pixels + x + n % 3 - 1]) {
                inside += 1;
                open += usize::from(samples(x, y).map(|s| left[s]).sum::<f32>() > SHOWS * (SAMPLES * SAMPLES) as f32);
            }
        }
    }
    (inside, open)
}

/// The most dots in the mean of the pictures, for each pixel of their width:
/// what is left are frames of windows and the like.
const DOTS: f32 = 0.13;
/// How far the surfaces either side of a dot face the same way, and how far
/// it does not: cosines.
const LIKE: f32 = 0.95;
const UNLIKE: f32 = 0.7;

/// How many pixels of a level are dots: the surface is the same either side,
/// and between is the background, or something as deep or deeper that faces
/// another way or has another finish. A gap thinner than a pixel is a line of
/// them, and they come and go as the aircraft is passed.
fn dots(faces: &Faces, sight: Vec3, middle: Vec3, radius: f32, pixel: f32) -> f32 {
    let right = sight.cross(Vec3::Z).normalize();
    let up = right.cross(sight);
    let side = (2.0 * radius / pixel).ceil() as usize + 4;
    let place = |p: Vec3| Vec2::new((p - middle).dot(right), (p - middle).dot(up)) / pixel + side as f32 / 2.0;
    let mut seen: Vec<(f32, Vec3, u8)> = vec![(f32::INFINITY, Vec3::ZERO, 0); side * side];
    for t in faces.indices.chunks_exact(3) {
        let c = [0, 1, 2].map(|i| &faces.vertices[t[i] as usize]);
        if (c[1].position - c[0].position).cross(c[2].position - c[0].position).dot(sight) < 0.0 {
            let normal = (c[0].normal + c[1].normal + c[2].normal).normalize_or_zero();
            fill(c.map(|c| place(c.position)), c.map(|c| c.position.dot(sight)), side, |n, far| if far < seen[n].0 { seen[n] = (far, normal, c[0].material) });
        }
    }
    let between = |n: usize, step: usize| {
        let ((a, b), it) = ((seen[n - step], seen[n + step]), seen[n]);
        a.0.is_finite() && b.0.is_finite() && a.2 == b.2 && a.1.dot(b.1) > LIKE && it.0 > (a.0 + b.0) / 2.0 - pixel
            && (it.0.is_infinite() || it.2 != a.2 || it.1.dot(a.1 + b.1) < 2.0 * UNLIKE)
    };
    (side + 1..side * (side - 1) - 1).filter(|&n| between(n, 1) || between(n, side)).count() as f32 / side as f32
}

/// The finest level has no lines of dots.
fn undotted(id: &str, levels: &[(f64, Faces)], middle: Vec3, radius: f32) {
    // As it comes, and nearer.
    let pixels = [0.999, 0.5].map(|f| (levels[1].0 / FLAT_ENOUGH) as f32 * f);
    let views: Vec<(f32, usize, f32)> = pixels.into_iter().flat_map(|pixel| (0..5).flat_map(move |k| [6.0f32, 20.0, 40.0].map(|down| (pixel, k, down)))).collect();
    let found = laps::parallel::map(&views, |_, &(pixel, k, down)| dots(&levels[0].1, sight(k, down), middle, radius, pixel));
    let mean = found.iter().sum::<f32>() / found.len() as f32;
    println!("{id}: {mean:.3} dots for each pixel of the width");
    assert!(mean <= DOTS, "{id}: lines of dots, for each pixel of the width of each picture: {found:.2?}");
}

/// The way of the k-th of five looks round an aircraft, some degrees down.
fn sight(k: usize, down: f32) -> Vec3 {
    let ((s, c), (sd, cd)) = ((k as f32 * 72.0 + 11.0).to_radians().sin_cos(), down.to_radians().sin_cos());
    Vec3::new(c * cd, s * cd, -sd)
}

fn check(id: &str) {
    let glb = std::fs::read(format!("assets/aircraft/{id}/{id}.glb")).unwrap();
    let real: Vec<[Vec3; 3]> = soup::read(&model::load(&glb).unwrap()).unwrap().faces.iter().map(|f| f.at).collect();
    let [low, high] = soup::bounds(real.iter().flatten().copied());
    let (middle, radius) = ((low + high) / 2.0, (high - low).length() / 2.0);
    let levels = crate::built(id);
    undotted(id, &levels, middle, radius);
    let mut views = Vec::new();
    for n in 0..levels.len() {
        // As it comes, half way, and as it goes.
        let from = ((levels[n].0 / FLAT_ENOUGH) as f32).max(2.0 * radius / PIXELS.0);
        let to = levels.get(n + 1).map_or(2.0 * radius / PIXELS.1, |next| (next.0 / FLAT_ENOUGH) as f32 * 0.999);
        let sizes = [0.0, 0.5, 1.0].map(|f| from * (to / from).powf(f));
        views.extend(sizes.into_iter().filter(|_| from <= to).flat_map(|pixel| (0..5).flat_map(move |k| [1.0f32, 6.0, 30.0].map(|down| (n, pixel, k, down)))));
    }
    let shapes: Vec<(Vec<Corner>, Vec<u32>)> = levels.iter().map(|(_, faces)| (corners(faces), faces.indices.clone())).collect();
    let found: Vec<String> = laps::parallel::map(&views, |_, &(n, pixel, k, down)| {
        let (inside, open) = through(&real, &shapes[n], sight(k, down), middle, radius, pixel);
        (open >= HOLE && open as f32 > OPEN * inside as f32).then(|| format!("{id} level {n}: {open} of {inside} pixels of {pixel:.2} m, towards {} degrees at {down} down", k * 72 + 11))
    }).into_iter().flatten().collect();
    assert!(found.is_empty(), "the background shows through:\n{}", found.join("\n"));
}

#[test]
fn b738_is_closed() { check("b738"); }

#[test]
fn crj7_is_closed() { check("crj7"); }

#[test]
fn c172sp_is_closed() { check("c172sp"); }

#[test]
fn pa28_is_closed() { check("pa28"); }

#[test]
fn sr22_is_closed() { check("sr22"); }
