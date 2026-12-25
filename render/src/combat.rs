//! What Air Combat adds to the picture: its targets, balloons, zeppelins
//! and aircraft, and its tracers, flashes, fire and smoke. Nothing of it is
//! made or drawn until a `View` has a `Fight`.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Quat, Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Balloon,
    Zeppelin,
}

/// A target to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub kind: Kind,
    /// Its middle, ECEF, m, and its axes (forward, right, down) to ECEF.
    pub pos: DVec3,
    pub rot: Quat,
    /// 0 for none to 1 for all it can take.
    pub damage: f32,
    /// How far a balloon has folded or a zeppelin has burned, 0 to 1.
    pub gone: f32,
    /// Picks its colours.
    pub number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// A tracer: a line from `from` to `to`, its head at `to`.
    Streak = 0,
    /// A gun's flash, or a shell's.
    Flash = 1,
    /// A ball of fire or smoke.
    Puff = 2,
    /// The disc a turning propeller blurs into, about the axis from
    /// `from` to `to`.
    Disc = 3,
}

/// A light or a puff that faces the camera, or a disc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    pub look: Look,
    pub from: DVec3,
    pub to: DVec3,
    /// m.
    pub radius: f32,
    /// What it shines with, in shares of the picture's white.
    pub glow: Vec3,
    /// The reflectance of its smoke.
    pub smoke: f32,
    /// How much of what is behind it hides, 0 to 1.
    pub cover: f32,
    /// Tells it from the others.
    pub number: f32,
    /// 0 to 1.
    pub age: f32,
}

/// An aircraft of the model the view's own is of, or a piece of one: an
/// enemy, or what has broken off the view's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Flyer {
    /// The model's origin, ECEF, m, and its axes to ECEF.
    pub pos: DVec3,
    pub rot: Quat,
    /// As `View::aircraft_nodes`.
    pub nodes: Vec<Mat4>,
    /// Whether it is in an enemy's livery (`livery`), not in its own.
    pub enemy: bool,
}

/// What a `View` shows of a round of Air Combat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fight {
    pub targets: Vec<Target>,
    pub flyers: Vec<Flyer>,
    pub sprites: Vec<Sprite>,
}

/// The parts of a target: `PART_` in targets.wgsl.
#[derive(Clone, Copy)]
enum Part {
    Envelope = 0,
    Basket = 1,
    Rope = 2,
    Hull = 3,
    Fin = 4,
    Car = 5,
}

/// `TargetIn` in targets.wgsl: a vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub look: [f32; 3],
}

/// `TargetIn` in targets.wgsl: an instance.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct TargetInstance {
    offset: [f32; 4],
    turn: [f32; 4],
    state: [f32; 4],
}

/// `SpriteIn` in effects.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    from: [f32; 4],
    to: [f32; 4],
    glow: [f32; 4],
    body: [f32; 4],
}

/// Triangles, counter-clockwise from outside.
#[derive(Default)]
pub(crate) struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// A target farther than this is not drawn, m.
const FARTHEST: f64 = 60_000.0;

/// An enemy's colour for a material by its name (`livery.materials` of an
/// airframe): one dull red over all that is painted, the marks of its air
/// force included, so that none of them shows. No real livery.
pub(crate) fn livery(name: &str, color: [f32; 4]) -> [f32; 4] {
    match name {
        "satin" | "navy" | "blue" | "white" | "black" | "red" | "green" => [0.17, 0.022, 0.016, color[3]],
        "seam" => [0.05, 0.008, 0.006, color[3]],
        _ => color,
    }
}

/// Whether a sphere, from the camera, m, may be in the picture.
pub(crate) fn in_picture(view_proj: Mat4, centre: Vec3, radius: f32) -> bool {
    let (x, y, w) = (view_proj.row(0), view_proj.row(1), view_proj.row(3));
    [w, w + x, w - x, w + y, w - y].into_iter().all(|plane| plane.dot(centre.extend(1.0)) >= -radius * plane.truncate().length())
}

impl Mesh {
    fn and(mut self, other: Mesh) -> Mesh {
        let base = self.vertices.len() as u32;
        self.vertices.extend(other.vertices);
        self.indices.extend(other.indices.into_iter().map(|i| i + base));
        self
    }

    /// Every triangle turned to face the way its normals do.
    fn faced(mut self) -> Mesh {
        for t in self.indices.chunks_exact_mut(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(self.vertices[i as usize].position));
            let normal: Vec3 = t.iter().map(|&i| Vec3::from(self.vertices[i as usize].normal)).sum();
            if (b - a).cross(c - a).dot(normal) < 0.0 {
                t.swap(1, 2);
            }
        }
        self
    }

    /// A surface of `across` by `along` cells, `at(u, v)` for u and v
    /// from 0 to 1. The normals are its own, smooth in both ways, or
    /// each strip along it flat.
    fn surface(part: Part, across: u32, along: u32, flat: bool, at: impl Fn(f32, f32) -> Vec3) -> Mesh {
        let step = |u: f32, v: f32| {
            let e = 1e-3;
            let (du, dv) = (at(u + e, v) - at(u - e, v), at(u, (v + e).min(1.0)) - at(u, (v - e).max(0.0)));
            du.cross(dv)
        };
        let normal = |u: f32, v: f32| {
            // At a pole the surface has no way round: from beside it.
            let n = step(u, v);
            if n.length() > 1e-7 { n.normalize() } else { step(u, v.clamp(0.02, 0.98)).normalize_or_zero() }
        };
        let vertex = |u: f32, v: f32, n: Vec3| Vertex { position: at(u, v).to_array(), normal: n.to_array(), look: [part as u32 as f32, u, v] };
        let mut mesh = Mesh::default();
        for i in 0..across {
            let (u0, u1) = (i as f32 / across as f32, (i + 1) as f32 / across as f32);
            for j in 0..=along {
                let v = j as f32 / along as f32;
                let (n0, n1) = if flat { [normal(0.5 * (u0 + u1), v); 2].into() } else { (normal(u0, v), normal(u1, v)) };
                mesh.vertices.extend([vertex(u0, v, n0), vertex(u1, v, n1)]);
            }
            let base = i * 2 * (along + 1);
            mesh.indices.extend((0..along).flat_map(|j| [0, 1, 3, 0, 3, 2].map(|k| base + 2 * j + k)));
        }
        mesh
    }

    /// A box between two corners.
    fn block(part: Part, a: Vec3, b: Vec3) -> Mesh {
        let middle = (a + b) / 2.0;
        let half = (b - a) / 2.0;
        [Vec3::X, Vec3::Y, Vec3::Z].into_iter().flat_map(|n| [n, -n]).fold(Mesh::default(), |mesh, n| {
            let (s, t) = if n.x != 0.0 { (Vec3::Y, Vec3::Z) } else { (Vec3::X, if n.y != 0.0 { Vec3::Z } else { Vec3::Y }) };
            let corner = |i: f32, j: f32| Vertex {
                position: (middle + (n + s * i + t * j) * half).to_array(),
                normal: n.to_array(),
                // Along is up its height, for windows.
                look: [part as u32 as f32, i * 0.5 + 0.5, if n.z != 0.0 { 0.0 } else { 0.5 - 0.5 * j }],
            };
            let vertices = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            mesh.and(Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3] })
        })
    }

    /// A straight round bar.
    fn bar(part: Part, a: Vec3, b: Vec3, radius: f32) -> Mesh {
        let (s, t) = (b - a).normalize().any_orthonormal_pair();
        Mesh::surface(part, 5, 1, false, |u, v| {
            let (sin, cos) = (u * std::f32::consts::TAU).sin_cos();
            a.lerp(b, v) + (s * cos + t * sin) * radius
        })
    }
}

/// A hot-air balloon, 17 m across and 20 m from its top to the floor of
/// its basket, the size of one for three or four people. The part of a
/// target a round can hit is the ellipsoid about it (`Kind::half` in the
/// crate `combat`).
pub(crate) fn balloon() -> Mesh {
    use std::f32::consts::{FRAC_PI_4, PI, TAU};
    const BEND: f32 = 3.0 * FRAC_PI_4;
    let (mouth, below) = (1.6, 6.7);
    let profile = |v: f32| {
        // Round over the top, then a cone down to the mouth.
        let round = |a: f32| Vec2::new(8.5 * a.sin(), -2.5 - 7.5 * a.cos());
        if v < 0.78 { round(BEND * v / 0.78) } else { round(BEND).lerp(Vec2::new(mouth, below), (v - 0.78) / 0.22) }
    };
    let envelope = Mesh::surface(Part::Envelope, 48, 28, false, |u, v| {
        let (sin, cos) = (u * TAU).sin_cos();
        let p = profile(v);
        // Each of its 24 gores a little full between its seams.
        let r = p.x * (1.0 + 0.012 * (u * 24.0 * PI).sin().abs());
        Vec3::new(r * cos, r * sin, p.y)
    });
    let basket = Mesh::block(Part::Basket, Vec3::new(-0.75, -0.75, 8.75), Vec3::new(0.75, 0.75, 9.95));
    let burner = Mesh::block(Part::Rope, Vec3::new(-0.3, -0.3, 7.5), Vec3::new(0.3, 0.3, 7.8));
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .into_iter()
        .map(|(x, y)| {
            let at = |r: f32, z: f32| Vec3::new(x * r, y * r, z);
            Mesh::bar(Part::Rope, at(0.7071 * mouth, below), at(0.72, 8.8), 0.03)
        })
        .fold(envelope.and(basket).and(burner), Mesh::and)
        .faced()
}

/// A rigid airship of our own design, 121 m long and 18.7 m across, the
/// size of a small one of about 1920.
pub(crate) fn zeppelin() -> Mesh {
    use std::f32::consts::TAU;
    let (half, radius) = (60.4, 9.35);
    let round = move |v: f32| {
        if v < 0.4 {
            (1.0 - ((0.4 - v) / 0.4).powi(2)).max(0.0).sqrt()
        } else if v < 0.6 {
            1.0
        } else {
            1.0 - ((v - 0.6) / 0.4).powf(2.2)
        }
    };
    let hull = Mesh::surface(Part::Hull, 24, 48, true, |u, v| {
        let (sin, cos) = (u * TAU).sin_cos();
        // Closer rings where the bow turns.
        let r = radius * round(v);
        Vec3::new(half - 2.0 * half * v, r * cos, r * sin)
    });
    // Four fins, up and down and to each side.
    let fin = |out: Vec3, side: Vec3| {
        let at = |x: f32, r: f32, y: f32| Vec3::X * x + out * r + side * y;
        // Root and tip, front and back.
        let rim = [(-34.0, 5.0), (-43.0, 12.2), (-55.5, 12.2), (-57.0, 1.5)];
        let face = |y: f32| {
            let n = side * y.signum();
            let vertices = rim.map(|(x, r)| Vertex { position: at(x, r, y).to_array(), normal: n.to_array(), look: [Part::Fin as u32 as f32, 0.0, (-34.0 - x) / 23.0] });
            let indices = if y > 0.0 { vec![0, 1, 2, 0, 2, 3] } else { vec![0, 2, 1, 0, 3, 2] };
            Mesh { vertices: vertices.to_vec(), indices }
        };
        let edge = (0..rim.len()).fold(Mesh::default(), |mesh, i| {
            let ((x0, r0), (x1, r1)) = (rim[i], rim[(i + 1) % rim.len()]);
            let n = (at(x1, r1, 0.0) - at(x0, r0, 0.0)).cross(side).normalize();
            let corner = |x: f32, r: f32, y: f32| Vertex { position: at(x, r, y).to_array(), normal: n.to_array(), look: [Part::Fin as u32 as f32, 0.0, (-34.0 - x) / 23.0] };
            mesh.and(Mesh { vertices: vec![corner(x0, r0, -0.25), corner(x1, r1, -0.25), corner(x1, r1, 0.25), corner(x0, r0, 0.25)], indices: vec![0, 1, 2, 0, 2, 3] })
        });
        face(0.25).and(face(-0.25)).and(edge)
    };
    let fins = [(Vec3::Y, Vec3::Z), (Vec3::Z, -Vec3::Y), (-Vec3::Y, -Vec3::Z), (-Vec3::Z, Vec3::Y)].map(|(out, side)| fin(out, side));
    // The control car under the bow and an engine car on each side.
    let egg = |middle: Vec3, half: Vec3| {
        Mesh::surface(Part::Car, 16, 10, false, move |u, v| {
            let (sin, cos) = (u * TAU).sin_cos();
            let (s, c) = (v * std::f32::consts::PI).sin_cos();
            middle + half * Vec3::new(c, s * cos, s * sin)
        })
    };
    let cars = Mesh::block(Part::Car, Vec3::new(20.0, -1.3, 7.0), Vec3::new(31.0, 1.3, 11.0))
        .and(egg(Vec3::new(-14.0, 9.6, 5.2), Vec3::new(3.0, 1.1, 1.1)))
        .and(egg(Vec3::new(-14.0, -9.6, 5.2), Vec3::new(3.0, 1.1, 1.1)))
        .and(Mesh::bar(Part::Rope, Vec3::new(-14.0, 7.8, 4.0), Vec3::new(-14.0, 9.2, 5.0), 0.15))
        .and(Mesh::bar(Part::Rope, Vec3::new(-14.0, -7.8, 4.0), Vec3::new(-14.0, -9.2, 5.0), 0.15));
    fins.into_iter().fold(hull.and(cars), Mesh::and).faced()
}

/// The instances of the targets near enough to draw, the balloons first,
/// and how many are balloons.
pub(crate) fn target_instances(fight: &Fight, camera: DVec3) -> (Vec<TargetInstance>, u32) {
    let of = |kind: Kind| {
        fight.targets.iter().filter(move |t| t.kind == kind && t.pos.distance(camera) < FARTHEST).map(move |t| TargetInstance {
            offset: (t.pos - camera).as_vec3().extend(t.gone).to_array(),
            turn: t.rot.to_array(),
            state: [t.damage, t.number as f32, 0.0, 0.0],
        })
    };
    let balloons: Vec<TargetInstance> = of(Kind::Balloon).collect();
    let count = balloons.len() as u32;
    (balloons.into_iter().chain(of(Kind::Zeppelin)).collect(), count)
}

/// The sprites, the farthest first, and the rectangle of the picture
/// they fall in, pixels: least x and y, greatest x and y.
pub(crate) fn sprite_instances(fight: &Fight, camera: DVec3, view_proj: Mat4, picture: (u32, u32)) -> (Vec<SpriteInstance>, [f32; 4]) {
    let (w, h) = (picture.0 as f32, picture.1 as f32);
    let mut sprites: Vec<(f32, SpriteInstance, [f32; 4])> = fight
        .sprites
        .iter()
        .filter_map(|s| {
            let (from, to) = ((s.from - camera).as_vec3(), (s.to - camera).as_vec3());
            let rect = [from, to].into_iter().try_fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |rect, p| {
                let clip = view_proj * p.extend(1.0);
                // Beside the camera: anywhere in the picture.
                if clip.w <= 2.0 * s.radius + 0.2 {
                    return (clip.w > -2.0 * s.radius).then_some([0.0, 0.0, w, h]);
                }
                // The picture's height is the projection's y scale; a
                // radius and a half for the picture's edges, where it is
                // stretched, and two pixels for the thinnest.
                let reach = 1.5 * s.radius / clip.w * view_proj.row(1).truncate().length() * 0.5 * h + 4.0;
                let (x, y) = ((clip.x / clip.w + 1.0) * 0.5 * w, (1.0 - clip.y / clip.w) * 0.5 * h);
                Some([rect[0].min(x - reach), rect[1].min(y - reach), rect[2].max(x + reach), rect[3].max(y + reach)])
            })?;
            // A puff thins as the camera comes to it and flies through: it
            // would fill the picture, over and over with those behind it.
            let near = ((from + to) / 2.0).length() / s.radius;
            let cover = if s.look == Look::Puff { s.cover * ((near - 1.0) / 2.5).clamp(0.0, 1.0) } else { s.cover };
            let seen = rect[0] < w && rect[1] < h && rect[2] > 0.0 && rect[3] > 0.0 && cover > 0.0;
            seen.then(|| {
                let instance = SpriteInstance {
                    from: from.extend(s.radius).to_array(),
                    to: to.extend(s.look as u32 as f32).to_array(),
                    glow: s.glow.extend(s.smoke).to_array(),
                    body: [cover, s.number, s.age, 0.0],
                };
                (((from + to) / 2.0).length(), instance, rect)
            })
        })
        .collect();
    sprites.sort_by(|a, b| b.0.total_cmp(&a.0));
    let rect = sprites.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, (_, _, s)| [r[0].min(s[0]), r[1].min(s[1]), r[2].max(s[2]), r[3].max(s[3])]);
    (sprites.into_iter().map(|(_, instance, _)| instance).collect(), rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each mesh is inside the ellipsoid a round can hit, but for the
    /// fins, the cars and the basket, and is as long and as wide as it.
    #[test]
    fn a_target_is_the_size_that_can_be_hit() {
        for (mesh, half) in [(balloon(), Vec3::new(8.5, 8.5, 10.0)), (zeppelin(), Vec3::new(60.4, 9.35, 9.35))] {
            let body = |part: f32| part == Part::Envelope as u32 as f32 || part == Part::Hull as u32 as f32;
            let reach = mesh.vertices.iter().filter(|v| body(v.look[0])).map(|v| (Vec3::from(v.position) / half).length()).fold(0.0, f32::max);
            assert!((0.98..1.12).contains(&reach), "{reach}");
            assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
        }
    }

    /// Every normal is a unit vector out of the target.
    #[test]
    fn a_target_faces_outwards() {
        for mesh in [balloon(), zeppelin()] {
            for v in &mesh.vertices {
                assert!((Vec3::from(v.normal).length() - 1.0).abs() < 1e-3, "{v:?}");
            }
            for t in mesh.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(mesh.vertices[i as usize].position));
                let n = (b - a).cross(c - a);
                let given: Vec3 = t.iter().map(|&i| Vec3::from(mesh.vertices[i as usize].normal)).sum();
                assert!(n.length() < 1e-4 || n.dot(given) >= 0.0, "{:?} {a} {b} {c}", mesh.vertices[t[0] as usize]);
            }
        }
    }
}
