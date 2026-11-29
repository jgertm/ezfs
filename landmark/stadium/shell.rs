//! The outside of a covered bowl. Survey rings run from the roof centre down
//! to grade. All bearings retain the same rows, including the edge of a cap.
use super::{Builder, stations};
use glam::{DVec2, DVec3};
use landmark_format::mesh::material;
use serde::Deserialize;
use std::f64::consts::TAU;

#[derive(Deserialize)]
pub(super) struct Shell {
    rows: Vec<Row>,
    // A repeated concrete X between the glazing and the outer roof ring.
    braces: Option<Braces>,
    atria: Vec<Atrium>,
}

#[derive(Deserialize)]
struct Atrium {
    angle: f64,
    width: f64,
    top: f64,
}

#[derive(Deserialize)]
struct Braces {
    count: usize,
    radius: f64,
    top: f64,
    height: f64,
    width: f64,
    phase: f64,
}

#[derive(Deserialize)]
struct Row {
    // One [radius, elevation] per bearing in the survey plane.
    profile: Vec<[f64; 2]>,
    finish: Finish,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Finish {
    Membrane,
    Metal,
    Concrete,
    Glass,
}

impl Finish {
    fn material(self) -> u8 {
        match self {
            Self::Membrane => material::AVIATION_WHITE,
            Self::Metal => material::PAINTED_METAL,
            Self::Concrete => material::PALE_MASONRY,
            Self::Glass => material::UNLIT_GLAZING,
        }
    }
}

fn distance(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let line = b - a;
    let t = if line.length_squared() > 0. {
        ((p - a).dot(line) / line.length_squared()).clamp(0., 1.)
    } else {
        0.
    };
    p.distance(a + line * t)
}

impl Shell {
    pub(super) fn draw(&self, out: &mut Builder, tol: f64) -> Result<(), String> {
        let n = self
            .rows
            .first()
            .ok_or("arena without sections")?
            .profile
            .len();
        if n < 4 || self.rows.len() < 3 || self.rows.iter().any(|r| r.profile.len() != n) {
            return Err("incomplete arena section".into());
        }
        let point = |i: usize, j: usize| {
            let [r, z] = self.rows[j].profile[i % n];
            (DVec2::from_angle(TAU * (i % n) as f64 / n as f64) * r).extend(z)
        };
        let levels = stations(self.rows.len() - 1, tol, |a, b, k| {
            // Retain substantial glass-to-metal and concrete-to-roof joins.
            (0..n)
                .map(|i| {
                    let p = point(i, k);
                    let mut error = distance(p, point(i, a), point(i, b));
                    if self.rows[k].finish.material() != self.rows[k + 1].finish.material() {
                        error = error.max(p.distance(point(i, b)).min(p.distance(point(i, a))));
                    }
                    error
                })
                .fold(0., f64::max)
        });
        let bearings = stations(n, tol, |a, b, k| {
            levels
                .iter()
                .map(|&j| distance(point(k, j), point(a, j), point(b, j)))
                .fold(0., f64::max)
        });
        for pair in bearings.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let roof_width = self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| matches!(row.finish, Finish::Membrane | Finish::Concrete))
                .map(|(j, _)| point(a, j).distance(point(b, j)) * 0.5)
                .fold(0., f64::max);
            for rows in levels.windows(2) {
                let (u, v) = (rows[0], rows[1]);
                let (lower, upper) = (point(a, v), point(a, u));
                let angle = TAU * (a + b) as f64 / (2. * n as f64);
                let glass = matches!(self.rows[v].finish, Finish::Metal)
                    && upper.z - lower.z > tol
                    && self.atria.iter().any(|atrium| {
                        let delta = (angle - atrium.angle + TAU * 0.5).rem_euclid(TAU) - TAU * 0.5;
                        delta.abs() * lower.truncate().length() < atrium.width * 0.5
                            && (lower.z + upper.z) * 0.5 < atrium.top
                    });
                out.skin(
                    [point(b, u), point(a, u), point(b, v), point(a, v)],
                    if glass {
                        material::UNLIT_GLAZING
                    } else {
                        self.rows[v].finish.material()
                    },
                    if matches!(self.rows[v].finish, Finish::Membrane | Finish::Concrete) {
                        [roof_width, 0.]
                    } else {
                        [0.; 2]
                    },
                );
            }
        }
        if let Some(brace) = &self.braces
            && brace.width > tol
        {
            for i in 0..brace.count {
                let angle = |j: f64| brace.phase + TAU * (i as f64 + j) / brace.count as f64;
                let edge = |j: f64, z| (DVec2::from_angle(angle(j)) * brace.radius).extend(z);
                let half = brace.width * 0.5 / (TAU * brace.radius / brace.count as f64);
                for (lo, hi) in [(0., 1.), (1., 0.)] {
                    let base = brace.top - brace.height;
                    out.panel(
                        [
                            edge(lo - half, base),
                            edge(lo + half, base),
                            edge(hi - half, brace.top),
                            edge(hi + half, brace.top),
                        ],
                        material::PALE_MASONRY,
                    );
                }
            }
        }
        Ok(())
    }
}
