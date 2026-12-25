//! Build a landmark from flat and curved patches and steel members.
//!
//! A builder works in metres in the local frame of a site: `x` and `y` are
//! level, `y` points along the axis of the building, and `z` is the height
//! above the measured ground. `//surveyor:surveyor_sited` places the frame.
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
pub use landmark_levels::Args;
use serde::Deserialize;

/// The output of `//surveyor:surveyor_sited`.
#[derive(Deserialize)]
struct Site {
    name: String,
    attribution: Vec<String>,
    plan: Plan,
    /// Plan coordinates of the origin and the height of the ground, m.
    origin: DVec3,
    /// Direction of `y` in the plan.
    north: DVec2,
}

pub struct Solid {
    model: Model,
    axes: [DVec3; 3],
    /// Largest allowed distance from the finest shape, m.
    pub tolerance: f64,
}

/// One side-to-side line across a patch. The patch joins consecutive rows.
pub struct Row {
    pub ends: [DVec3; 2],
    /// Smooth normal, or `None` for a flat patch.
    pub normal: Option<DVec3>,
    /// Texture coordinate along the patch.
    pub along: f64,
}

impl Solid {
    fn direction(&self, v: DVec3) -> DVec3 {
        self.axes[0] * v.x + self.axes[1] * v.y + self.axes[2] * v.z
    }

    /// Join rows from bottom to top. Seen from outside, each row goes from
    /// left to right. `across` gives the texture coordinate of each side.
    pub fn patch(&mut self, rows: &[Row], material: u8, across: [f64; 2]) {
        let width = |r: &Row| r.ends[0].distance(r.ends[1]);
        let extent = rows.iter().map(width).fold(0., f64::max) / 2.;
        if extent < 1e-6 {
            return;
        }
        let right = rows
            .iter()
            .max_by(|a, b| width(a).total_cmp(&width(b)))
            .map(|r| (r.ends[1] - r.ends[0]).normalize())
            .unwrap();
        let middle = |r: &Row| (r.ends[0] + r.ends[1]) / 2.;
        let mut rings = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let side = if width(row) > 1e-6 {
                (row.ends[1] - row.ends[0]).normalize()
            } else {
                right
            };
            let climb = middle(&rows[(i + 1).min(rows.len() - 1)]) - middle(&rows[i.saturating_sub(1)]);
            let normal = row.normal.unwrap_or_else(|| side.cross(climb));
            let normal = (normal - side * normal.dot(side)).normalize();
            let k = (width(row) / 2. / extent) as f32;
            rings.push(Ring {
                anchor: self.direction(middle(row)).as_vec3(),
                right: self.direction(side).as_vec3(),
                up: self.direction(normal).as_vec3(),
                half: [extent as f32; 2],
                along: row.along as f32,
                light: 1.,
                shape: vec![[-k, 0.], [k, 0.]],
                sky: vec![],
            });
        }
        let vertices: Vec<_> = [(-1., across[0]), (1., across[1])]
            .map(|(u, across)| TemplateVertex {
                u,
                v: 0.,
                normal: [0., 1., 0.],
                material,
                light: 1.,
                across: across as f32,
            })
            .to_vec();
        self.sweep(Template { vertices, edges: vec![[0, 1]] }, rings, extent);
    }

    fn sweep(&mut self, template: Template, rings: Vec<Ring>, reach: f64) {
        let known = self.model.templates.iter().position(|t| *t == template);
        let index = known.unwrap_or_else(|| {
            self.model.templates.push(template);
            self.model.templates.len() - 1
        });
        self.model.sweeps.push(Sweep { template: index as u16, reach: reach as f32, rings });
    }

    /// A flat face: bottom left, bottom right, top left, top right from
    /// outside. Texture coordinates are metres.
    pub fn face(&mut self, [a, b, c, d]: [DVec3; 4], material: u8) {
        let size = [a.distance(b).max(c.distance(d)), a.distance(c).max(b.distance(d))];
        self.panes([a, b, c, d], material, size);
    }

    /// A flat face with a number of window bays and rows for its texture.
    pub fn panes(&mut self, [a, b, c, d]: [DVec3; 4], material: u8, [bays, rows]: [f64; 2]) {
        // A vertex holds the baked shade. Small cells keep the shade of a
        // corner near that corner.
        let cell = if self.tolerance < 1. {
            10.
        } else if self.tolerance < 4. {
            25.
        } else {
            f64::INFINITY
        };
        let count = |p: DVec3, q: DVec3, r: DVec3, s: DVec3| (p.distance(q).max(r.distance(s)) / cell).ceil().max(1.) as usize;
        let (columns, courses) = (count(a, b, c, d), count(a, c, b, d));
        for i in 0..columns {
            let sides = [i, i + 1].map(|k| k as f64 / columns as f64);
            let rows: Vec<_> = (0..=courses)
                .map(|k| {
                    let t = k as f64 / courses as f64;
                    let (left, right) = (a.lerp(c, t), b.lerp(d, t));
                    Row { ends: sides.map(|s| left.lerp(right, s)), normal: None, along: rows * t }
                })
                .collect();
            self.patch(&rows, material, sides.map(|s| s * bays));
        }
    }

    /// A vertical wall on a line that keeps the building on its left.
    pub fn wall(&mut self, a: DVec2, b: DVec2, foot: f64, top: [f64; 2], material: u8) {
        self.face([a.extend(foot), b.extend(foot), a.extend(top[0]), b.extend(top[1])], material);
    }

    /// The walls and the lid of an upright box.
    pub fn block(&mut self, lo: DVec3, hi: DVec3, material: u8) {
        let corners = [(lo.x, lo.y), (hi.x, lo.y), (hi.x, hi.y), (lo.x, hi.y)].map(|(x, y)| DVec2::new(x, y));
        for i in 0..4 {
            self.wall(corners[i], corners[(i + 1) % 4], lo.z, [hi.z; 2], material);
        }
        let [a, b, c, d] = corners.map(|p| p.extend(hi.z));
        self.face([a, b, d, c], material);
    }

    /// A square steel member between two points.
    pub fn strut(&mut self, p: DVec3, q: DVec3, width: f64, material: u8) {
        let Some(axis) = (q - p).try_normalize() else { return };
        let side = if axis.z.abs() > 0.9 { DVec3::X } else { DVec3::Z };
        let right = axis.cross(side).normalize();
        // A sweep goes along up x right.
        let up = right.cross(axis);
        let half = (width / 2.) as f32;
        let ring = |at: DVec3, along: f64| Ring {
            anchor: self.direction(at).as_vec3(),
            right: self.direction(right).as_vec3(),
            up: self.direction(up).as_vec3(),
            half: [half; 2],
            along: along as f32,
            light: 1.,
            shape: vec![],
            sky: vec![],
        };
        let rings = vec![ring(p, 0.), ring(q, p.distance(q))];
        let corners: [[f32; 2]; 4] = [[1., -1.], [1., 1.], [-1., 1.], [-1., -1.]];
        let normals = [[1., 0., 0.], [0., 1., 0.], [-1., 0., 0.], [0., -1., 0.]];
        let vertices = (0..4)
            .flat_map(|i| {
                [corners[i], corners[(i + 1) % 4]].map(|[u, v]| TemplateVertex {
                    u,
                    v,
                    normal: normals[i],
                    material,
                    light: 1.,
                    across: 0.,
                })
            })
            .collect();
        let edges = (0..4).map(|i| [2 * i + 1, 2 * i]).collect();
        self.sweep(Template { vertices, edges }, rings, p.distance(q) / 2.);
    }
}

/// Build each level, bake its ambient occlusion, and write the entry.
pub fn bake(args: Args, build: impl Fn(&mut Solid) + Sync) -> Result<(), String> {
    let site: Site = landmark_levels::load(&args.survey)?;
    let (east, north, up) = (site.plan.east(), site.plan.north(), site.plan.up());
    let n = site.north.normalize();
    let written = args.outputs.bake(&site.plan, |tolerance| {
        let mut solid = Solid {
            model: Model {
                origin: site.plan.position(site.origin),
                tolerance: tolerance as f32,
                lines: vec![],
                templates: vec![],
                sweeps: vec![],
            },
            axes: [east * n.y - north * n.x, east * n.x + north * n.y, up],
            tolerance,
        };
        build(&mut solid);
        Ok(solid.model)
    })?;
    args.outputs
        .finish(&written.entry(site.name, site.attribution, &site.plan))
}
