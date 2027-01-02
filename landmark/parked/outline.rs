//! The outline of each level that the build shaped against the playable
//! model's, from above, from the side and from ahead.

use glam::{Vec2, Vec3};

use crate::soup;

/// The cells that something covers, seen along an axis.
struct Mask {
    wide: usize,
    high: usize,
    held: Vec<bool>,
}

/// Cells about the picture, for what is beside it.
const EDGE: f32 = 12.0;

impl Mask {
    fn of(triangles: &[[Vec3; 3]], axis: usize, [low, high]: [Vec3; 2], cell: f32) -> Mask {
        let flat = |p: Vec3| Vec2::new(p[(axis + 1) % 3], p[(axis + 2) % 3]);
        let size = ((flat(high) - flat(low)) / cell + 2.0 * EDGE).ceil();
        let (wide, high) = (size.x as usize, size.y as usize);
        let mut held = vec![false; wide * high];
        for t in triangles {
            let [a, b, c] = t.map(|p| (flat(p) - flat(low)) / cell + EDGE);
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-6 {
                continue;
            }
            let (from, to) = (a.min(b).min(c).floor().max(Vec2::ZERO), a.max(b).max(c).ceil().min(size - 1.0));
            for y in from.y as usize..=to.y as usize {
                for x in from.x as usize..=to.x as usize {
                    let p = Vec2::new(x as f32, y as f32);
                    if [(a, b), (b, c), (c, a)].iter().all(|&(q, r)| (r - q).perp_dot(p - q) * area.signum() >= 0.0) {
                        held[y * wide + x] = true;
                    }
                }
            }
        }
        Mask { wide, high, held }
    }

    /// Wider by `by` cells all round, or narrower.
    fn grown(&self, by: usize, more: bool) -> Mask {
        let along = |held: &[bool], step: usize, count: usize| -> Vec<bool> {
            (0..held.len()).map(|n| {
                let k = (n / step) % count;
                (k.saturating_sub(by)..=(k + by).min(count - 1)).any(|m| held[n + m * step - k * step] == more) == more
            }).collect()
        };
        Mask { held: along(&along(&self.held, 1, self.wide), self.wide, self.high), ..*self }
    }

    fn count(&self) -> usize {
        self.held.iter().filter(|h| **h).count()
    }

    /// Those that are not in the other.
    fn less(&self, other: &Mask) -> usize {
        self.held.iter().zip(&other.held).filter(|(a, b)| **a && !**b).count()
    }
}

/// Each level covers what the playable model does, but for what is thinner
/// than the level shows, and nothing else: to one and a half times its
/// tolerance.
fn check(id: &str) {
    let glb = std::fs::read(format!("assets/aircraft/{id}/{id}.glb")).unwrap();
    let playable: Vec<[Vec3; 3]> = soup::read(&model::load(&glb).unwrap()).unwrap().faces.iter().map(|f| f.at).collect();
    let bounds = soup::bounds(playable.iter().flatten().copied());
    for (n, (tolerance, faces)) in crate::built(id).iter().enumerate() {
        // The finest is far nearer than its tolerance: 2 cm shows enough.
        let cell = tolerance.max(0.04) as f32 / 2.0;
        let shape: Vec<[Vec3; 3]> = faces.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|k| faces.vertices[t[k] as usize].position)).collect();
        for axis in 0..3 {
            let [real, made] = [&playable, &shape].map(|t| Mask::of(t, axis, bounds, cell));
            // What is as wide as two pixels of the level.
            let wide = real.grown(2, false).grown(2, true);
            let missing = wide.less(&made.grown(3, true)) as f64 / wide.count().max(1) as f64;
            let beside = made.less(&real.grown(3, true)) as f64 / real.count() as f64;
            println!("{id} level {n} along {axis}: {:.2} % missing, {:.2} % beside", 100.0 * missing, 100.0 * beside);
            assert!(missing < 0.01 && beside < 0.01, "{id} level {n} along axis {axis}");
        }
    }
}

#[test]
fn b738_has_its_outline() { check("b738"); }

#[test]
fn crj7_has_its_outline() { check("crj7"); }

#[test]
fn c172sp_has_its_outline() { check("c172sp"); }

#[test]
fn pa28_has_its_outline() { check("pa28"); }

#[test]
fn sr22_has_its_outline() { check("sr22"); }
