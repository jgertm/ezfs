//! An airliner's shape at each level of detail: sweeps of a few rings,
//! each closed; and the plain parts that the jet bridges are made of
//! (`bridges.rs`). An airliner's axes: x forward of the main legs, y left, z up from
//! the ground.

use glam::{DVec3, Vec3};
use landmark_format::mesh::{Model, Ring, Sweep, Template, TemplateVertex, material};

use parked::Livery;

use crate::kinds::{Chord, Kind};

/// The levels, finest first: how far each is from the finest, m.
pub const LEVELS: [f64; 4] = [0.05, 0.25, 0.7, 2.0];

/// Plain paints of no airline: the fuselage, the fin with the engines and
/// the winglets, a second colour, and the belly; and whether the cabin's
/// lights are on.
pub const LIVERIES: [Livery; 4] = [
    livery(material::AIRLINER_NAVY, material::AIRLINER_GREY, true),
    livery(material::AIRLINER_RED, material::AIRLINER_WHITE, false),
    livery(material::AIRLINER_TEAL, material::AIRLINER_WHITE, true),
    livery(material::AIRLINER_NAVY, material::AIRLINER_NAVY, false),
];

const fn livery(accent: u8, belly: u8, lit: bool) -> Livery {
    Livery { base: material::AIRLINER_WHITE, accent, trim: accent, belly, lit }
}

const METAL: u8 = material::AIRCRAFT_METAL;
const STEEL: u8 = material::GALVANIZED_STEEL;
pub const TYRE: u8 = material::REGIONAL_ROOF + 5;

/// What a side sees of the sky, by how much its normal points up: chosen.
fn sky(up: f32) -> f32 {
    (0.6 + 0.4 * up).clamp(0.25, 1.0)
}

/// Adds a part. Parts of one template share it.
fn sweep(model: &mut Model, template: Template, rings: Vec<Ring>) {
    let n = model.templates.iter().position(|t| *t == template).unwrap_or_else(|| {
        model.templates.push(template);
        model.templates.len() - 1
    });
    let reach = rings[0].anchor.distance(rings[rings.len() - 1].anchor) / 2.0;
    model.sweeps.push(Sweep { template: n as u16, reach, rings });
}

struct Build<'a> {
    kind: &'a Kind,
    model: Model,
}

impl Build<'_> {
    fn sweep(&mut self, template: Template, rings: Vec<Ring>) {
        sweep(&mut self.model, template, rings);
    }

    /// A place of the drawing: `back` from the nose, `left`, `up`.
    fn at(&self, back: f32, left: f32, up: f32) -> Vec3 {
        Vec3::new(self.kind.main_gear - back, left, up)
    }

    /// A round body along x, its rings from the tail to the nose: how far
    /// back each is, its half width and depth, and the height of its middle.
    fn body(&mut self, template: Template, left: f32, rings: &[(f32, f32, f32, f32)], pitch: f32) {
        let rings = rings.iter().map(|&(back, wide, deep, up)| ring(self.at(back, left, up), Vec3::Y, Vec3::Z, [wide, deep], back / pitch)).collect();
        self.sweep(template, rings);
    }

    /// A wing: its sections from the root to the tip, closed there.
    /// `side` is 1 for the left one, -1 for the right one.
    fn wing(&mut self, sections: &[Chord], thickness: f32, side: f32, material: u8) {
        let rings = sections
            .iter()
            .map(|c| {
                let half = (c.lead - c.trail).abs() / 2.0;
                ring(self.at((c.lead + c.trail) / 2.0, side * c.out, c.height), side * Vec3::Z, Vec3::X, [half * thickness, half], 0.0)
            })
            .collect::<Vec<_>>();
        self.sweep(foil(material, side), tipped(rings));
    }

    fn fin(&mut self, material: u8) {
        let rings = self
            .kind
            .fin
            .iter()
            .map(|c| {
                let half = (c.trail - c.lead) / 2.0;
                ring(self.at((c.lead + c.trail) / 2.0, 0.0, c.out), -Vec3::Y, Vec3::X, [half * 0.1, half], 0.0)
            })
            .collect::<Vec<_>>();
        self.sweep(foil(material, 0.0), tipped(rings));
    }

    /// A wheel or a pair of them across: a drum along y, flat at its ends.
    fn wheel(&mut self, back: f32, left: f32, width: f32, sides: usize) {
        let r = self.kind.wheel / 2.0;
        let across = |y: f32| ring(self.at(back, y, r), Vec3::Z, Vec3::X, [r, r], 0.0);
        let (from, to) = (across(left - width / 2.0), across(left + width / 2.0));
        self.sweep(round(sides, |_| TYRE), closed(vec![from, to]));
    }

    fn leg(&mut self, back: f32, left: f32, thick: f32) {
        let up = |z: f32| ring(self.at(back, left, z), Vec3::X, Vec3::Y, [thick, thick], 0.0);
        let top = self.kind.belly + 0.3 * self.kind.depth;
        self.sweep(round(4, |_| STEEL), vec![up(self.kind.wheel / 2.0), up(top)]);
    }
}

fn ring(anchor: Vec3, right: Vec3, up: Vec3, half: [f32; 2], along: f32) -> Ring {
    Ring { anchor, right, up, half, along, light: 1.0, shape: vec![], sky: vec![] }
}

fn tipped(mut rings: Vec<Ring>) -> Vec<Ring> {
    let last = rings[rings.len() - 1].clone();
    rings.push(Ring { half: [0.0; 2], ..last });
    rings
}

fn closed(mut rings: Vec<Ring>) -> Vec<Ring> {
    rings.insert(0, Ring { half: [0.0; 2], ..rings[0].clone() });
    tipped(rings)
}

/// A wing's section: a flat hexagon, `u` through it and `v` along it.
/// `side` turns `u` up; 0 for a fin, both of whose sides see half the sky.
fn foil(material: u8, side: f32) -> Template {
    let vertex = |u: f32, v: f32, nu: f32, nv: f32| TemplateVertex {
        u,
        v,
        normal: Vec3::new(nu, nv, 0.0).normalize().to_array(),
        material,
        light: sky(side * nu),
        across: 0.0,
    };
    Template {
        vertices: vec![vertex(1.0, 0.3, 1.0, 0.05), vertex(0.0, 1.0, 1.0, 0.6), vertex(0.0, 1.0, -1.0, 0.6), vertex(-1.0, 0.3, -1.0, 0.05), vertex(0.0, -1.0, -1.0, -0.1), vertex(0.0, -1.0, 1.0, -0.1)],
        edges: vec![[0, 1], [2, 3], [3, 4], [5, 0]],
    }
}

/// A round section of the angles given (degrees from the left, up), each
/// side with a finish of its own. Sides of one finish share their corners,
/// for fewer vertices; `across` is 0 at a side's first corner and 1 at its
/// last where it has both alone.
fn section(angles: &[f32], open: bool, finish: impl Fn(usize) -> u8) -> Template {
    let count = angles.len();
    let sides = count - usize::from(open);
    let corner = |n: usize, material: u8, across: f32| {
        let (v, u) = angles[n % count].to_radians().sin_cos();
        TemplateVertex { u, v, normal: [u, v, 0.0], material, light: sky(v), across }
    };
    let (mut vertices, mut edges) = (Vec::<TemplateVertex>::new(), Vec::new());
    for n in 0..sides {
        let of = finish(n);
        if n == 0 || finish(n - 1) != of {
            vertices.push(corner(n, of, 0.0));
        }
        let from = vertices.len() as u16 - 1;
        if n + 1 == sides && !open && finish(0) == of {
            edges.push([from, 0]);
        } else {
            vertices.push(corner(n + 1, of, 1.0));
            edges.push([from, from + 1]);
        }
    }
    Template { vertices, edges }
}

/// A circle's polygon, as wide in the mean from all round as the circle.
fn round(sides: usize, finish: impl Fn(usize) -> u8) -> Template {
    let angles: Vec<f32> = (0..sides).map(|n| (n as f32 + 0.5) * 360.0 / sides as f32 - 90.0).collect();
    let half = std::f32::consts::PI / sides as f32;
    let mut template = section(&angles, false, finish);
    for v in &mut template.vertices {
        (v.u, v.v) = (v.u * half / half.sin(), v.v * half / half.sin());
    }
    template
}

/// The fuselage's sides: the belly, the windows' belt and the crown.
const BELT: [f32; 2] = [5.0, 17.0];

fn fuselage(level: usize, livery: Livery, windows: bool) -> Template {
    let belt = if livery.lit { material::AIRLINER_CABIN_LIT } else { material::AIRLINER_CABIN };
    let [low, high] = BELT;
    // From the left side's belt up and round, by the side each begins.
    let angles: Vec<f32> = match level {
        0 => vec![low, high, 45.0, 75.0, 105.0, 135.0, 180.0 - high, 180.0 - low, 205.0, 232.0, 257.0, 283.0, 308.0, 335.0],
        1 => vec![low, high, 90.0, 180.0 - high, 180.0 - low, 235.0, 305.0],
        2 => vec![0.0, 60.0, 120.0, 180.0, 270.0],
        _ => vec![0.0, 90.0, 180.0, 270.0],
    };
    let count = angles.len();
    let of = angles.clone();
    section(&angles, false, move |n| {
        let (from, to) = (of[n], of[(n + 1) % count]);
        let middle = if to < from { from + (to + 360.0 - from) / 2.0 } else { (from + to) / 2.0 };
        if level < 2 && windows && ((from == low && to == high) || (from == 180.0 - high && to == 180.0 - low)) {
            belt
        } else if (200.0..340.0).contains(&middle) {
            livery.belly
        } else {
            material::AIRLINER_WHITE
        }
    })
}

/// The airliner at a level, its origin on the ground between its main legs.
pub fn model(kind: &Kind, livery: Livery, level: usize) -> Model {
    let model = Model { origin: DVec3::ZERO, tolerance: LEVELS[level] as f32, lines: vec![], templates: vec![], sweeps: vec![] };
    let mut b = Build { kind, model };
    let (wide, deep) = (kind.width / 2.0, kind.depth / 2.0);
    let axis = kind.belly + deep;
    let [front, back] = kind.cabin;
    // The nose and the tail are of the fuselage's width: lengths and
    // shares measured on the drawings, about the same for the four.
    let nose = |s: f32, w: f32, d: f32, sink: f32| (s * kind.width, wide * w, deep * d, axis - sink * deep);
    let noses = [nose(1.35, 1.0, 1.0, 0.0), nose(0.85, 0.93, 0.92, 0.08), nose(0.42, 0.72, 0.68, 0.24), nose(0.13, 0.42, 0.38, 0.36), nose(0.0, 0.0, 0.0, 0.4)];
    let tail = |s: f32, w: f32, d: f32, rise: f32| (back + s * (kind.body - back), wide * w, deep * d, axis + rise * deep);
    let tails = [tail(1.0, 0.0, 0.0, 0.62), tail(0.985, 0.1, 0.14, 0.62), tail(0.6, 0.55, 0.55, 0.42), tail(0.25, 0.92, 0.88, 0.12), tail(0.0, 1.0, 1.0, 0.0)];
    let cabin = [(back, wide, deep, axis), (front, wide, deep, axis)];
    let whole = |rings: &[(f32, f32, f32, f32)]| rings.to_vec();
    match level {
        0 | 1 => {
            let (tails, noses) = if level == 0 { (whole(&tails), whole(&noses)) } else { (vec![tails[0], tails[2], tails[4]], vec![noses[0], noses[2], noses[4]]) };
            b.body(fuselage(level, livery, false), 0.0, &tails, 1.0);
            b.body(fuselage(level, livery, true), 0.0, &cabin, kind.pitch);
            let mut fore = vec![cabin[1]];
            fore.extend(noses);
            b.body(fuselage(level, livery, false), 0.0, &fore, 1.0);
        }
        2 => b.body(fuselage(level, livery, false), 0.0, &[tails[0], tails[4], noses[0], noses[2], noses[4]], 1.0),
        _ => b.body(fuselage(level, livery, false), 0.0, &[tails[0], tails[4], noses[1], noses[4]], 1.0),
    }
    if level < 2 {
        // The windscreen: a strip a little outside the nose.
        let out = |(back, w, d, up): (f32, f32, f32, f32)| (back, w * 1.012, d * 1.012, up);
        let mid = |a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t, a.3 + (b.3 - a.3) * t);
        let (from, to) = if level == 0 { (mid(noses[1], noses[2], 0.35), noses[2]) } else { (mid(noses[0], noses[2], 0.75), noses[2]) };
        let angles: &[f32] = if level == 0 { &[22.0, 45.0, 75.0, 105.0, 135.0, 158.0] } else { &[22.0, 60.0, 120.0, 158.0] };
        b.body(section(angles, true, |_| material::UNLIT_GLAZING), 0.0, &[out(from), out(to)], 1.0);
    }
    if level == 0 {
        // The fairing over the wing's root.
        let sections = &kind.wing[0];
        let (lead, trail) = (sections.lead - 0.4 * kind.width, sections.trail + 0.4 * kind.width);
        let low = axis - 0.62 * deep;
        let half = 0.5 * deep;
        b.body(round(8, |_| livery.belly), 0.0, &[(trail, 0.0, 0.0, low), (trail - 0.25 * (trail - lead), wide * 0.98, half, low), (lead + 0.25 * (trail - lead), wide * 0.98, half, low), (lead, 0.0, 0.0, low)], 1.0);
    }
    let wing: Vec<Chord> = match level {
        0 | 1 => kind.wing.to_vec(),
        2 => vec![kind.wing[0], kind.wing[1], kind.wing[3]],
        _ => vec![kind.wing[0], kind.wing[3]],
    };
    for side in [1.0, -1.0] {
        b.wing(&wing, 0.11, side, material::AIRLINER_GREY);
        // Of the coarsest, the fuselage, the wings and the fin are seen.
        if level < 3 {
            b.wing(&kind.stabilizer, 0.09, side, material::AIRLINER_GREY);
        }
    }
    b.fin(livery.accent);
    if level < 3 {
        let r = kind.engine / 2.0;
        let up = kind.engine_clear + r;
        let (inlet, exit) = (kind.inlet, kind.inlet + kind.nacelle);
        let sides = [12, 6, 4][level];
        for side in [1.0, -1.0] {
            let left = side * kind.engine_out;
            // The bare metal of the inlet's lip begins here.
            let lip = (inlet + 0.05 * kind.nacelle, 0.93 * r, 0.93 * r, up);
            let barrel: &[(f32, f32, f32, f32)] = match level {
                0 => &[(exit, 0.55 * r, 0.55 * r, up), (inlet + 0.72 * kind.nacelle, 0.86 * r, 0.86 * r, up), (inlet + 0.25 * kind.nacelle, r, r, up), lip],
                1 => &[(exit, 0.6 * r, 0.6 * r, up), (inlet + 0.3 * kind.nacelle, r, r, up), lip],
                _ => &[(exit, 0.6 * r, 0.6 * r, up), (inlet + 0.3 * kind.nacelle, r, r, up), (inlet, 0.86 * r, 0.86 * r, up)],
            };
            b.body(round(sides, |_| livery.accent), left, barrel, 1.0);
            // The inlet's dark throat, the dark behind the exhaust, and its cone.
            let throat = inlet + 0.02;
            if level < 2 {
                b.body(round(sides, |_| METAL), left, &[lip, (inlet, 0.86 * r, 0.86 * r, up)], 1.0);
                b.body(round(sides, |_| TYRE), left, &[(throat, 0.86 * r, 0.86 * r, up), (throat, 0.0, 0.0, up)], 1.0);
            }
            if level < 2 {
                b.body(round(sides, |_| TYRE), left, &[(exit - 0.02, 0.0, 0.0, up), (exit - 0.02, barrel[0].1, barrel[0].1, up)], 1.0);
            }
            if level == 0 {
                b.body(round(sides / 2, |_| METAL), left, &[(exit + 0.22 * kind.nacelle, 0.0, 0.0, up), (exit - 0.02, 0.5 * r, 0.5 * r, up)], 1.0);
            }
            if level < 2 {
                // The pylon, from the nacelle's top to the wing.
                let at = kind.wing.windows(2).find(|w| w[1].out >= kind.engine_out).expect("the engine is under the wing");
                let t = (kind.engine_out - at[0].out) / (at[1].out - at[0].out);
                let lead = at[0].lead + t * (at[1].lead - at[0].lead);
                let height = at[0].height + t * (at[1].height - at[0].height);
                let pylon = |z: f32, from: f32, to: f32| {
                    let half = (to - from) / 2.0;
                    ring(b.at((from + to) / 2.0, left, z), -Vec3::Y, Vec3::X, [0.09 * r + 0.1, half], 0.0)
                };
                let foot = up + 0.7 * r;
                if height > foot {
                    let rings = vec![pylon(foot, inlet + 0.3 * kind.nacelle, exit + 0.1 * kind.nacelle), pylon(height, lead + 0.2, lead + 0.5 * kind.nacelle)];
                    b.sweep(foil(livery.belly, 0.0), rings);
                }
            }
        }
    }
    if level < 2 {
        // The legs and wheels.
        let width = 0.38 * kind.wheel;
        let sides = [10, 4][level];
        if level == 0 {
            b.leg(kind.nose_gear, 0.0, 0.08 * kind.wheel);
        }
        b.wheel(kind.nose_gear, 0.0, 1.6 * width, sides);
        for side in [1.0, -1.0] {
            let left = side * kind.track / 2.0;
            b.leg(kind.main_gear, left, 0.14 * kind.wheel);
            if level == 1 {
                // A leg's wheels as one block.
                b.wheel(kind.main_gear, left, 2.6 * width, sides);
                continue;
            }
            for axle in 0..kind.axles {
                let back = kind.main_gear + (axle as f32 - (kind.axles - 1) as f32 / 2.0) * 1.1 * kind.wheel;
                b.wheel(back, left, 2.6 * width, sides);
            }
        }
    }
    outward(&b.model);
    b.model
}

/// A box from one place to the other: `left` of the way there, `up`, and
/// half its size along each. It is closed at both ends.
pub fn block(model: &mut Model, [a, b]: [Vec3; 2], left: Vec3, up: Vec3, half: [f32; 2], material: u8) {
    let corner = |u: f32, v: f32, normal: [f32; 3]| TemplateVertex { u, v, normal, material, light: sky(normal[1]), across: 0.0 };
    let turn = |[u, v]: [f32; 2]| [-v, u];
    let sides = [[1.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0]];
    let faces = Template {
        vertices: (0..4)
            .flat_map(|n| {
                let (from, to) = (sides[n], turn(sides[n]));
                let normal = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0, 0.0];
                [from, to].map(|[u, v]| corner(u, v, normal))
            })
            .collect(),
        edges: (0..4).map(|n| [2 * n, 2 * n + 1]).collect(),
    };
    let end = |out: f32| Template { vertices: sides.map(|[u, v]| corner(u, v, [0.0, 0.0, out])).to_vec(), edges: (0..4).map(|n| [n, (n + 1) % 4]).collect() };
    tube(model, [faces, end(1.0), end(-1.0)], [ring(a, left, up, half, 0.0), ring(b, left, up, half, a.distance(b))]);
}

/// A drum from one place to the other, `right` and `up` across it.
pub fn drum(model: &mut Model, [a, b]: [Vec3; 2], right: Vec3, up: Vec3, radius: f32, sides: usize, material: u8) {
    let faces = round(sides, |_| material);
    let end = |out: f32| {
        let mut end = faces.clone();
        end.vertices.iter_mut().for_each(|v| (v.normal, v.light) = ([0.0, 0.0, out], sky(0.0)));
        end
    };
    let (near, far) = (end(1.0), end(-1.0));
    tube(model, [faces, near, far], [ring(a, right, up, [radius; 2], 0.0), ring(b, right, up, [radius; 2], a.distance(b))]);
}

/// The sides, the near end and the far end of a part between two rings.
fn tube(model: &mut Model, [sides, near, far]: [Template; 3], [a, b]: [Ring; 2]) {
    let point = |ring: &Ring| Ring { half: [0.0; 2], ..ring.clone() };
    let ends = [vec![point(&a), a.clone()], vec![b.clone(), point(&b)]];
    sweep(model, sides, vec![a, b]);
    let [first, last] = ends;
    sweep(model, near, first);
    sweep(model, far, last);
}

/// Every triangle on the side its normals say.
pub fn outward(model: &Model) {
    let mesh = model.mesh();
    for t in mesh.indices.chunks(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| &mesh.vertices[i as usize]);
        let n = (b.position - a.position).cross(c.position - a.position);
        let normal = a.normal + b.normal + c.normal;
        // An end's cap, across the sweep, has its rim's normals.
        if n.length() > 1e-5 && n.normalize().dot(normal.normalize()).abs() > 0.05 {
            assert!(n.dot(normal) > 0.0, "a triangle faces away from its normals: {n:?} {normal:?} at {:?}", a.position);
        }
    }
}
