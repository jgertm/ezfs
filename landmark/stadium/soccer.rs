//! The goal lines locate a rectangular pitch. Partition its turf and paint
//! in one plane, so that no marking can fight the surface below it. Law 1,
//! https://www.theifab.com/laws/latest/the-field-of-play/, for all markings.
use super::Builder;
use glam::DVec2;
use landmark_format::mesh::material;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Soccer {
    goals: [DVec2; 2],
    width: f64,
    #[serde(default)]
    turf_edge: Vec<DVec2>,
}
impl Soccer {
    pub(super) fn draw(
        &self,
        out: &mut Builder,
        opening: &[DVec2],
        z: f64,
        tol: f64,
    ) -> Result<(), String> {
        let opening = if !self.turf_edge.is_empty() && tol <= 0.5 {
            out.surface(opening, Some(&self.turf_edge), z, material::TERRACOTTA)?;
            &self.turf_edge
        } else {
            opening
        };
        if tol > 2. {
            return out.surface(opening, None, z, material::FILL);
        }
        let [a, b] = self.goals;
        let along = (b - a).normalize();
        let across = DVec2::new(along.y, -along.x);
        let centre = (a + b) * 0.5;
        let l = a.distance(b) * 0.5;
        let w = self.width * 0.5;
        let pos = |x, y| centre + along * y + across * x;
        let edge = [pos(-w, -l), pos(w, -l), pos(w, l), pos(-w, l)];
        out.surface(opening, Some(&edge), z, material::FILL)?;
        // Four symmetrical quadrants. Chords meet the exact circle at each
        // sample; the two edges of the painted arc share those stations.
        const PAINT: f64 = 0.12;
        const CIRCLE: f64 = 9.15;
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                let mut ys = vec![
                    0.,
                    PAINT * 0.5,
                    CIRCLE - PAINT,
                    CIRCLE,
                    l - 16.5,
                    l - 16.5 + PAINT,
                    l - 5.5,
                    l - 5.5 + PAINT,
                    l - PAINT,
                    l,
                ];
                for i in 1..12 {
                    ys.push(CIRCLE * (i as f64 * std::f64::consts::FRAC_PI_2 / 12.).sin());
                }
                ys.sort_by(f64::total_cmp);
                let boundaries = |y: f64| {
                    let circle = |r: f64| (r * r - y * y).max(0.).sqrt();
                    vec![
                        0.,
                        circle(CIRCLE - PAINT),
                        circle(CIRCLE),
                        (7.32 * 0.5 + 5.5 - PAINT).max(circle(CIRCLE)),
                        7.32 * 0.5 + 5.5,
                        7.32 * 0.5 + 16.5 - PAINT,
                        7.32 * 0.5 + 16.5,
                        w - PAINT,
                        w,
                    ]
                };
                for v in ys.windows(2) {
                    let lo = boundaries(v[0]);
                    let hi = boundaries(v[1]);
                    let y = (v[0] + v[1]) * 0.5;
                    for i in 0..lo.len() - 1 {
                        if lo[i] == lo[i + 1] && hi[i] == hi[i + 1] {
                            continue;
                        }
                        let white = y < PAINT * 0.5
                            || y >= l - PAINT
                            || i == 7
                            || i == 1
                            || (y >= l - 16.5 && (i == 5 || (i <= 5 && y < l - 16.5 + PAINT)))
                            || (y >= l - 5.5 && (i == 3 || (i <= 3 && y < l - 5.5 + PAINT)));
                        let p = |x, y| pos(x * sx, y * sy).extend(z);
                        let [a, b, c, d] = [
                            p(lo[i], v[0]),
                            p(lo[i + 1], v[0]),
                            p(hi[i], v[1]),
                            p(hi[i + 1], v[1]),
                        ];
                        let face = if sx * sy > 0. {
                            [a, b, c, d]
                        } else {
                            [b, a, d, c]
                        };
                        // Turf and paint meet in a single continuous playing
                        // surface. The pitch determines its apparent extent;
                        // the paint boundary changes only its material.
                        out.skin(
                            face,
                            if white {
                                material::AVIATION_WHITE
                            } else {
                                material::FILL
                            },
                            [w, l],
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
