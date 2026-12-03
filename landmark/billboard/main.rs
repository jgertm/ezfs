//! Billboards grounded on the built terrain, with artwork UVs on the
//! display faces and ordinary landmark materials on the steelwork.
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec3;
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use landmark_ground::Ground;
use std::{fs, path::PathBuf};

const PANEL_DEPTH: f64 = 0.7;
const BACK: u8 = material::METAL_ROOF;
const ART: u8 = 77; // BILLBOARD_FACE in render/shaders/landmark.wgsl
const STEEL: u8 = material::GALVANIZED_STEEL;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    name: String,
    #[arg(long)]
    latitude: f64,
    #[arg(long, allow_negative_numbers = true)]
    longitude: f64,
    /// Bearing of the front normal, clockwise from true north.
    #[arg(long)]
    bearing: f64,
    #[arg(long)]
    width: f64,
    #[arg(long)]
    height: f64,
    #[arg(long)]
    bottom: f64,
    #[arg(long)]
    double_sided: bool,
    #[arg(long)]
    two_posts: bool,
    #[arg(long)]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, num_args = 1..=2)]
    out: Vec<PathBuf>,
    #[arg(long, num_args = 1..=2)]
    path: Vec<String>,
}

struct Site {
    plan: Plan,
    right: DVec3,
    behind: DVec3,
}

impl Site {
    fn offset(&self, p: DVec3) -> DVec3 {
        self.right * p.x + self.behind * p.y + self.plan.up() * p.z
    }

    fn ground(&self, ground: &Ground, x: f64, y: f64) -> Result<f64, String> {
        let local = self
            .plan
            .of(self.plan.origin() + self.offset(DVec3::new(x, y, 0.0)));
        let at = geodesy::from_ecef(self.plan.on_ellipsoid(local.truncate(), 0.0));
        let (lat, lon) = (at.lat.to_degrees(), at.lon.to_degrees());
        let height = ground
            .height(lat, lon)
            .ok_or("billboard lies outside terrain")?;
        if ground.water(lat, lon).is_some_and(|water| water > 0.5) {
            return Err(format!("billboard lies over water at {lat}, {lon}"));
        }
        let at = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, height));
        Ok(self.plan.of(at).z)
    }

    fn face(&self, model: &mut Model, points: [DVec3; 4], material: u8) {
        let [a, b, c, d] = points.map(|p| self.offset(p));
        let right = (b - a).normalize();
        let normal = (b - a).cross(d - a).normalize();
        let template = model
            .templates
            .iter()
            .position(|t| t.vertices[0].material == material)
            .unwrap_or_else(|| {
                model.templates.push(Template {
                    vertices: [-1.0, 1.0]
                        .into_iter()
                        .map(|u| TemplateVertex {
                            u,
                            v: 0.0,
                            normal: [0.0, 1.0, 0.0],
                            material,
                            light: 1.0,
                            across: u * 0.5 + 0.5,
                        })
                        .collect(),
                    edges: vec![[0, 1]],
                });
                model.templates.len() - 1
            });
        let ring = |p: DVec3, q: DVec3, along| Ring {
            anchor: ((p + q) * 0.5).as_vec3(),
            right: right.as_vec3(),
            up: normal.as_vec3(),
            half: [(p.distance(q) * 0.5) as f32, 0.0],
            along,
            light: 1.0,
            shape: vec![],
            sky: vec![],
        };
        model.sweeps.push(Sweep {
            template: template as u16,
            reach: (a.distance(d) * 0.5) as f32,
            rings: vec![ring(a, b, 1.0), ring(d, c, 0.0)],
        });
    }

    // Front and rear start at the bottom-left as seen from outside.
    // Both faces therefore read upright, with the rear UVs unmirrored.
    fn cuboid(&self, model: &mut Model, lo: DVec3, hi: DVec3, front: u8, rear: u8, edges: u8) {
        let a = DVec3::new(lo.x, lo.y, lo.z);
        let b = DVec3::new(hi.x, lo.y, lo.z);
        let c = DVec3::new(hi.x, hi.y, lo.z);
        let d = DVec3::new(lo.x, hi.y, lo.z);
        let up = DVec3::Z * (hi.z - lo.z);
        for (p, q, material) in [(a, b, front), (b, c, edges), (c, d, rear), (d, a, edges)] {
            self.face(model, [p, q, q + up, p + up], material);
        }
        self.face(model, [d, c, b, a], edges);
        self.face(model, [a + up, b + up, c + up, d + up], edges);
    }
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let level_count = if args.double_sided { 1 } else { 2 };
    if args.out.len() != level_count || args.path.len() != level_count {
        return Err(format!("expected {level_count} LOD outputs and paths"));
    }
    let ground = Ground::new(&args.terrain, 13)?;
    let base = ground
        .height(args.latitude, args.longitude)
        .ok_or("missing billboard terrain")?;
    let plan = Plan::at(Geodetic::from_degrees(args.latitude, args.longitude, 0.0));
    let (east, north) = args.bearing.to_radians().sin_cos();
    let behind = -(east * plan.east() + north * plan.north());
    let site = Site {
        plan,
        right: behind.cross(plan.up()),
        behind,
    };
    let (w, d) = (args.width * 0.5, PANEL_DEPTH * 0.5);
    let bottom = base + args.bottom;
    let top = bottom + args.height;
    if !(w > 0.0 && args.height > 0.0 && args.bottom > 0.0) {
        return Err("billboard dimensions must be positive".into());
    }
    for x in [-w, 0.0, w] {
        for y in [-d, d] {
            let clearance = bottom - site.ground(&ground, x, y)?;
            if clearance <= 0.0 {
                return Err(format!("{} panel clearance is {clearance:.2} m", args.name));
            }
        }
    }

    let mut body = Model {
        origin: plan.origin(),
        tolerance: 3.0,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let v = DVec3::new;
    site.cuboid(
        &mut body,
        v(-w, -d, bottom),
        v(w, d, top),
        ART,
        if args.double_sided { ART } else { BACK },
        BACK,
    );
    let span = w * 0.54;
    let posts: &[f64] = if args.two_posts {
        &[-span, span]
    } else {
        &[0.0]
    };
    for &x in posts {
        let half = if args.two_posts { 0.30 } else { 0.45 };
        let root = site.ground(&ground, x, 0.0)? - 1.0;
        site.cuboid(
            &mut body,
            v(x - half, -half, root),
            v(x + half, half, bottom + 0.12),
            STEEL,
            STEEL,
            STEEL,
        );
    }
    let mut fine = body.clone();
    fine.tolerance = 0.0;
    // The rails behind a one-sided board are under a tenth of a pixel
    // thick where the coarse level takes over.
    if !args.double_sided {
        for y in [0.22, 0.77] {
            let z = bottom + args.height * y;
            site.cuboid(
                &mut fine,
                v(-w * 0.96, d - 0.02, z),
                v(w * 0.96, d + 0.17, z + 0.20),
                STEEL,
                STEEL,
                STEEL,
            );
        }
    }

    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    let mut levels = Vec::new();
    for (i, model) in [fine, body].into_iter().take(level_count).enumerate() {
        let bytes = model.encode();
        fs::write(&args.out[i], &bytes).map_err(|e| e.to_string())?;
        let mesh = model.rounded().mesh();
        for vertex in &mesh.vertices {
            let p = plan.of(model.origin + vertex.position.as_dvec3());
            lo = lo.min(p);
            hi = hi.max(p);
        }
        levels.push(Level {
            tolerance: model.tolerance as f64,
            path: args.path[i].clone(),
            bytes: bytes.len() as u64,
            inflated: model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: mesh.indices.len() as u64 / 3,
            pavement: None,
        });
    }
    let half = (hi - lo) * 0.5;
    let centre = plan.position((lo + hi) * 0.5);
    let tile = index::owner(centre, half.length());
    let entry = Entry {
        name: args.name,
        attribution: vec![landmark_records::osm::ATTRIBUTION.into()],
        centre: centre.to_array(),
        half: [
            plan.east() * half.x,
            plan.north() * half.y,
            plan.up() * half.z,
        ]
        .map(|v| v.to_array()),
        radius: half.length(),
        thickness: args.height.min(args.width),
        tile: [tile.level as u32, tile.x, tile.y],
        levels,
        lights: None,
    };
    let json = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
    fs::write(args.entry, json).map_err(|e| e.to_string())
}
