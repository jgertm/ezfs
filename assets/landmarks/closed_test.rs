//! No level of a landmark lets the background through where the finest
//! level is solid. Each level is drawn from all round at the pixel sizes at
//! which the page draws it, with the back faces left out and thin parts
//! widened and faded as `render/shaders/parts.wgsl` does it.
use glam::{Vec2, Vec3};
use landmark::{
    index::{Entry, FLAT_ENOUGH, GONE, Index},
    mesh::{PlacedLevel, Placement},
};
use std::fs;

/// Samples along each side of a pixel.
const SAMPLES: usize = 3;
/// The most pixels along a side of a picture, and the least across a
/// landmark that has an inside to look at.
const PIXELS: (f32, f32) = (240., 6.);
/// How much of the background may show in a pixel: less than the eye sees
/// in the haze of the distance.
const SHOWS: f32 = 0.1;
/// The least pixels that are a hole, and the most of the solid pixels that
/// may be open: with faces faded or turned away, and with faces left out. A
/// coarse level leaves out more: a low wing, a canopy.
const HOLE: usize = 8;
const OPEN: [f32; 2] = [0.15, 0.4];
/// What is solid only as many thin things behind each other.
const NOT_SOLID: [&str; 4] = [
    // Not built: they thin out with distance.
    "Ground vegetation",
    "trees",
    // Rows of boxes and of shafts, each less than a pixel across.
    "container storage yards",
    "Palace of Fine Arts columns",
];
/// Rock and lawns laid on hills, which hide their backs.
const LAID_ON_TERRAIN: [&str; 2] = ["Tomales Point and Bird Rock", "Mountain View Cemetery and adjoining grounds"];

/// A corner of a triangle, m from the middle of the landmark, and what its
/// part is: `Vertex` of `landmark::mesh`.
struct Corner {
    at: Vec3,
    middle: Vec3,
    right: Vec3,
    up: Vec3,
    reach: f32,
}

struct Shape {
    corners: Vec<Corner>,
    indices: Vec<u32>,
}

fn shape(path: &str, centre: glam::DVec3) -> Shape {
    let level = PlacedLevel::decode(&fs::read(path).unwrap()).unwrap();
    let mesh = level.model.mesh();
    let origin = (mesh.origin - centre).as_vec3();
    let one = [Placement { translation: Vec3::ZERO, rotation: glam::Quat::IDENTITY, scale: Vec3::ONE }];
    let places = if level.placements.is_empty() { &one[..] } else { &level.placements };
    let (mut corners, mut indices) = (vec![], vec![]);
    for p in places {
        let turn = |v: Vec3| p.rotation * (p.scale * v);
        let first = corners.len() as u32;
        corners.extend(mesh.vertices.iter().map(|v| {
            let axis = v.reach_up.cross(v.reach_right).normalize_or_zero();
            let (right, up) = (turn(v.reach_right), turn(v.reach_up));
            let at = origin + p.point(v.position);
            Corner { at, middle: at - right * v.uv[0] - up * v.uv[1], right, up, reach: v.reach * (p.scale * axis).length() }
        }));
        indices.extend(mesh.indices.iter().map(|i| first + i));
    }
    Shape { corners, indices }
}

/// `widened` of parts.wgsl: where a corner is moved to, and its cover.
fn widened(c: &Corner, sight: Vec3, pixel: f32) -> (Vec3, f32) {
    let axis = c.up.cross(c.right).normalize_or_zero();
    let thin = axis.cross(sight).try_normalize().unwrap_or_else(|| sight.any_orthonormal_vector());
    let long = sight.cross(thin);
    let half_thin = c.right.dot(thin).abs() + c.up.dot(thin).abs();
    let half_section = c.right.dot(long).abs() + c.up.dot(long).abs();
    let half_axis = c.reach * axis.dot(long).abs();
    let (mut widen, mut lengthen, mut cover) = (1f32, 1f32, 1f32);
    if half_thin > 0. {
        widen = (0.5 * pixel / half_thin).max(1.);
        let gone = GONE as f32;
        let t = ((2. * half_thin / pixel - gone) / gone).clamp(0., 1.);
        cover = t * t * (3. - 2. * t) / widen;
    }
    if half_section > 0. {
        lengthen = ((0.5 * pixel - half_axis) / half_section).max(1.);
        cover *= (half_axis + half_section) / (half_axis + lengthen * half_section);
    }
    let from = c.at - c.middle;
    (c.at + (widen - 1.) * from.dot(thin) * thin + (lengthen - 1.) * from.dot(long) * long, cover)
}

/// Call `sample` for each sample that a triangle covers, with the cover
/// there. The corners are in samples.
fn fill(p: [Vec2; 3], cover: [f32; 3], side: usize, mut sample: impl FnMut(usize, f32)) {
    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let low = p[0].min(p[1]).min(p[2]).ceil().max(Vec2::ZERO);
    let high = p[0].max(p[1]).max(p[2]).floor().min(Vec2::splat(side as f32 - 1.));
    for y in low.y as usize..(high.y + 1.).max(0.) as usize {
        for x in low.x as usize..(high.x + 1.).max(0.) as usize {
            let q = Vec2::new(x as f32, y as f32);
            let w = [1, 2, 0].map(|i| (p[(i + 1) % 3] - p[i]).perp_dot(q - p[i]) / area);
            if w.iter().all(|w| *w >= -1e-4) {
                sample(y * side + x, w[0] * cover[0] + w[1] * cover[1] + w[2] * cover[2]);
            }
        }
    }
}

/// How many pixels are solid in the finest level, and how many of them let
/// the background through in `level`: as it is drawn, with nothing faded,
/// and with the back faces drawn too.
fn through(finest: &Shape, level: &Shape, sight: Vec3, up: Vec3, radius: f32, pixel: f32) -> (usize, [usize; 3]) {
    let right = sight.cross(up).normalize();
    let up = right.cross(sight);
    let pixels = (2. * radius / pixel).ceil() as usize + 4;
    let side = pixels * SAMPLES;
    let place = |p: Vec3| Vec2::new(p.dot(right), p.dot(up)) * (SAMPLES as f32 / pixel) + side as f32 / 2.;
    let mut solid = vec![false; side * side];
    let at: Vec<_> = finest.corners.iter().map(|c| place(c.at)).collect();
    for t in finest.indices.chunks_exact(3) {
        fill([0, 1, 2].map(|i| at[t[i] as usize]), [1.; 3], side, |n, _| solid[n] = true);
    }
    let mut left = [(); 3].map(|_| vec![1f32; side * side]);
    let at: Vec<_> = level.corners.iter().map(|c| widened(c, sight, pixel)).collect();
    for t in level.indices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| at[t[i] as usize]);
        let front = (b.0 - a.0).cross(c.0 - a.0).dot(sight) < 0.;
        fill([a, b, c].map(|p| place(p.0)), [a.1, b.1, c.1], side, |n, cover| {
            if front {
                left[0][n] *= 1. - cover.clamp(0., 1.);
                left[1][n] = 0.;
            }
            left[2][n] = 0.;
        });
    }
    let whole: Vec<bool> = (0..pixels * pixels)
        .map(|n| {
            let (x, y) = (n % pixels * SAMPLES, n / pixels * SAMPLES);
            (0..SAMPLES * SAMPLES).all(|s| solid[(y + s / SAMPLES) * side + x + s % SAMPLES])
        })
        .collect();
    let (mut inside, mut open) = (0, [0; 3]);
    for y in 1..pixels - 1 {
        for x in 1..pixels - 1 {
            // A level may be a pixel from the finest one: only what is
            // solid a pixel all round is inside.
            if (0..9).all(|n| whole[(y + n / 3 - 1) * pixels + x + n % 3 - 1]) {
                inside += 1;
                for (open, left) in open.iter_mut().zip(&left) {
                    let shows: f32 = (0..SAMPLES * SAMPLES)
                        .map(|s| left[(y * SAMPLES + s / SAMPLES) * side + x * SAMPLES + s % SAMPLES])
                        .sum();
                    *open += (shows > SHOWS * (SAMPLES * SAMPLES) as f32) as usize;
                }
            }
        }
    }
    (inside, open)
}

/// The pixel sizes to look at a level with: as it comes, half way and as it
/// goes, m.
fn sizes(entry: &Entry, n: usize) -> Vec<f32> {
    let across = 2. * entry.radius;
    let tolerance = |n: usize| entry.levels[n].tolerance / FLAT_ENOUGH;
    let far = across / PIXELS.1 as f64;
    let from = if n == 0 { tolerance(0) / 4. } else { tolerance(n) * 1.001 };
    let to = if n + 1 < entry.levels.len() { tolerance(n + 1) * 0.999 } else { far };
    let (from, to) = (from.max(across / PIXELS.0 as f64), to.min(far));
    if from > to {
        return vec![];
    }
    [0., 0.33, 0.67, 1.].map(|f| (from * (to / from).powf(f)) as f32).to_vec()
}

#[test]
fn no_level_shows_the_background_through_a_solid_part() {
    let list = fs::read_to_string("assets/landmarks/landmarks.json").unwrap();
    let index = Index::from_json(&list).unwrap();
    let entries: Vec<&Entry> = index
        .landmarks
        .iter()
        .filter(|e| !NOT_SOLID.iter().any(|name| e.name.contains(name)) && !LAID_ON_TERRAIN.contains(&e.name.as_str()))
.collect();
    let mut found: Vec<(f32, String)> = laps::parallel::map(&entries, |_, entry| {
        let up = entry.centre().normalize();
        let east = glam::DVec3::Z.cross(up).normalize();
        let north = up.cross(east);
        let mut finest = None;
        let mut out = vec![];
        for n in 0..entry.levels.len() {
            let sizes = sizes(entry, n);
            if sizes.is_empty() {
                continue;
            }
            let finest = finest.get_or_insert_with(|| shape(&entry.levels[0].path, entry.centre()));
            let level = shape(&entry.levels[n].path, entry.centre());
            let mut worst = (0f32, String::new());
            for pixel in sizes {
                for k in 0..5 {
                    for down in [1f64, 6., 30.] {
                        let (s, c) = (k as f64 * 72. + 11.).to_radians().sin_cos();
                        let (sd, cd) = down.to_radians().sin_cos();
                        let sight = ((east * s + north * c) * cd - up * sd).as_vec3();
                        let (inside, open) = through(finest, &level, sight, up.as_vec3(), entry.radius as f32, pixel);
                        let [all, inverted, missing] = open;
                        let shares = [all - missing, missing].map(|n| n as f32 / inside.max(1) as f32);
                        let share = shares[0].max(shares[1]);
                        if all >= HOLE && (shares[0] > OPEN[0] || shares[1] > OPEN[1]) && share > worst.0 {
                            worst = (share, format!("{} faded, {} inside out, {missing} missing of {inside} px of {pixel:.2} m, from azimuth {} at {down} deg", all - inverted, inverted - missing, (k * 72 + 191) % 360));
                        }
                    }
                }
            }
            if worst.0 > 0. {
                out.push((worst.0, format!("{:5.1} % {} level {n} ({} m): {}", worst.0 * 100., entry.name, entry.levels[n].tolerance, worst.1)));
            }
        }
        out
    })
    .into_iter()
    .flatten()
    .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let lines: Vec<_> = found.into_iter().map(|(_, line)| line).collect();
    assert!(lines.is_empty(), "{} levels of {} landmarks let the background through:\n{}", lines.len(), entries.len(), lines.join("\n"));
}
