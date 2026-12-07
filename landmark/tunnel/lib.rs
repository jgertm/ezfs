//! A fly-through tunnel along the line of a straight hall: an enlarged
//! section carried along the hall's survey, open at both ends. This is
//! a game element, not the real building. See README.md beside this file.
//!
//! The section is a clear rectangle with ribs, lamps and bays inside it.
//! Outside, the walls, fascia and roof keep the hall's materials. Bays
//! stand against both walls at a fixed pitch. The same numbers give the
//! meshes and the collision volume (`sim::obstacle::Tube`).
use glam::{DVec2, DVec3, Vec3};
use landmark_format::{
    mesh::{EMBED, Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use sim::obstacle::{Frame, Piece, Tube};

/// The cross-section and the repeated parts, in metres.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    /// Half the clear width and the clear height above the floor.
    pub clear: [f64; 2],
    /// How far the walls and the ceiling stand behind the faces of the ribs.
    pub recess: [f64; 2],
    /// The thickness of the walls and of the roof behind the recess.
    pub shell: [f64; 2],
    /// The depth of the heavy fascia band at the top of each outer wall.
    pub fascia: f64,
    /// The distance between ribs, and the length of one rib.
    pub rib: [f64; 2],
    /// The distance between bays and the length of a bay on each side.
    pub bay: [f64; 3],
    /// How far a bay stands out from each wall.
    pub bay_depth: f64,
    /// The thickness of the floor slab for the collision volume.
    pub slab: f64,
}

impl Section {
    /// Half the outer width.
    pub fn outer_half(&self) -> f64 {
        self.clear[0] + self.recess[0] + self.shell[0]
    }

    /// The top of the roof above the floor, at the walls.
    pub fn top(&self) -> f64 {
        self.clear[1] + self.recess[1] + self.shell[1]
    }
}

/// The rise of the roof's ridge above its edges.
const CROWN: f64 = 0.15;
/// How far a lamp or a panel stands in front of the surface behind it.
const STANDOFF: f64 = 0.05;
/// A wall lamp: its length, the height of its middle below the clear
/// height, and its own height.
const LAMP: [f64; 3] = [2.0, 0.9, 0.4];
/// A floor guide light: its length and its half width.
const GUIDE: [f64; 2] = [1.5, 0.15];
/// The width of the lit frame round each portal.
const FRAME: f64 = 0.5;

/// The tunnel's line: the floor at stations along a straight axis.
#[derive(Clone, Debug)]
pub struct Line {
    pub plan: Plan,
    /// The west and east ends of the axis, plan coordinates.
    pub ends: [DVec2; 2],
    /// Distance along the axis and floor `z`, in order.
    pub floor: Vec<[f64; 2]>,
    /// Stretches of the axis left open, in order: under a bridge whose
    /// deck crosses the line lower than the tunnel's roof would stand.
    pub gaps: Vec<[f64; 2]>,
}

impl Line {
    pub fn length(&self) -> f64 {
        self.ends[0].distance(self.ends[1])
    }

    pub fn axis(&self) -> DVec2 {
        (self.ends[1] - self.ends[0]).normalize()
    }

    /// The direction across the axis, to the right when the axis points ahead.
    pub fn across(&self) -> DVec2 {
        let a = self.axis();
        DVec2::new(a.y, -a.x)
    }

    /// The stretches of the axis the tunnel covers, in order.
    pub fn runs(&self) -> Vec<[f64; 2]> {
        let mut runs = vec![];
        let mut from = 0.0;
        for g in &self.gaps {
            if g[0] > from {
                runs.push([from, g[0]]);
            }
            from = from.max(g[1]);
        }
        if from < self.length() {
            runs.push([from, self.length()]);
        }
        runs
    }

    /// The stations of `among` strictly inside a run, with the run's ends.
    pub fn stations_in(&self, among: &[f64], r0: f64, r1: f64) -> Vec<f64> {
        std::iter::once(r0).chain(among.iter().copied().filter(|&x| x > r0 && x < r1)).chain(std::iter::once(r1)).collect()
    }

    /// The floor `z` at a distance along the axis.
    pub fn floor_at(&self, s: f64) -> f64 {
        let f = &self.floor;
        let k = f.partition_point(|p| p[0] < s).clamp(1, f.len() - 1);
        let (a, b) = (f[k - 1], f[k]);
        a[1] + (b[1] - a[1]) * ((s - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0)
    }

    /// The middle of the floor at a distance along the axis, plan coordinates.
    pub fn point(&self, s: f64) -> DVec3 {
        (self.ends[0] + self.axis() * s).extend(self.floor_at(s))
    }

    /// The floor stations that keep the profile within `tolerance` of the
    /// finest one: Douglas–Peucker on distance and height.
    pub fn thinned(&self, tolerance: f64) -> Vec<[f64; 2]> {
        let f = &self.floor;
        let mut keep = vec![0, f.len() - 1];
        let mut j = 0;
        while j + 1 < keep.len() {
            let (a, b) = (f[keep[j]], f[keep[j + 1]]);
            let worst = (keep[j] + 1..keep[j + 1])
                .map(|k| {
                    let t = (f[k][0] - a[0]) / (b[0] - a[0]);
                    (k, (f[k][1] - (a[1] + t * (b[1] - a[1]))).abs())
                })
                .max_by(|x, y| x.1.total_cmp(&y.1));
            match worst {
                Some((k, e)) if e > tolerance => keep.insert(j + 1, k),
                _ => j += 1,
            }
        }
        keep.into_iter().map(|k| f[k]).collect()
    }
}

/// How the floor clears the drawn ground.
#[derive(Clone, Copy, Debug)]
pub struct Clearing {
    /// The distance between the floor's stations, m.
    pub spacing: f64,
    /// How far the floor stands above the highest drawn ground, m.
    pub clearance: f64,
    /// The steepest grade from the floor up to ground that stands
    /// higher, along the axis.
    pub ramp: f64,
    /// How far beyond each end the floor looks for that ground, m.
    pub beyond: f64,
}

/// The floor profile: the hall's published grade fitted through its
/// measured bases, raised where the drawn ground stands above it. The
/// floor also rises at no more than `ramp` toward higher ground ahead,
/// inside or up to `beyond` past an end, so that an aircraft that holds
/// its height above the floor can climb over that ground. `ground_max`
/// gives the highest drawn ground in plan `z` over a stretch of the
/// axis, across the outer width. Returns the stations and the most the
/// floor was raised anywhere.
pub fn floor_profile(
    stations: &[[f64; 5]],
    ends: [DVec2; 2],
    grade: f64,
    clearing: Clearing,
    ground_max: impl Fn(f64, f64) -> f64,
) -> (Vec<[f64; 2]>, f64) {
    let Clearing { spacing, clearance, ramp, beyond } = clearing;
    let axis = (ends[1] - ends[0]).normalize();
    let length = ends[0].distance(ends[1]);
    // The least-squares level of a line with the published grade.
    let along = |p: &[f64; 5]| (DVec2::new(p[0], p[1]) - ends[0]).dot(axis);
    let level = stations.iter().map(|p| p[2] - grade * along(p)).sum::<f64>() / stations.len() as f64;
    let n = (length / spacing).ceil() as usize;
    let at = |k: usize| length * k as f64 / n as f64;
    // The ground that the floor must clear: under it, and ahead of each end.
    let outside = (beyond / spacing).ceil() as usize;
    let mut high: Vec<[f64; 2]> = (0..=n)
        .map(|k| {
            let s = at(k);
            [s, ground_max((s - spacing / 2.0).max(0.0), (s + spacing / 2.0).min(length)) + clearance]
        })
        .collect();
    for k in 1..=outside {
        let d = beyond * k as f64 / outside as f64;
        high.push([-d, ground_max(-d - spacing / 2.0, -d + spacing / 2.0) + clearance]);
        high.push([length + d, ground_max(length + d - spacing / 2.0, length + d + spacing / 2.0) + clearance]);
    }
    let mut lifted: f64 = 0.0;
    let floor = (0..=n)
        .map(|k| {
            let s = at(k);
            let base = level + grade * s;
            let need = high.iter().map(|&[t, z]| z - ramp * (s - t).abs()).fold(f64::NEG_INFINITY, f64::max);
            lifted = lifted.max(need - base);
            [s, base.max(need)]
        })
        .collect();
    (floor, lifted)
}

#[cfg(test)]
mod floor_tests {
    use super::*;

    #[test]
    fn the_floor_ramps_up_to_higher_ground_beyond_an_end() {
        let ends = [DVec2::ZERO, DVec2::new(300.0, 0.0)];
        let stations = [[0.0, 0.0, 10.0, 0.0, 0.0], [300.0, 0.0, 10.0, 0.0, 0.0]];
        let clearing = Clearing { spacing: 15.0, clearance: 0.0, ramp: 0.03, beyond: 150.0 };
        // The ground is at 9 m under the hall and at 16 m from 30 m past its east end.
        let ground = |_: f64, s1: f64| if s1 > 330.0 { 16.0 } else { 9.0 };
        let (floor, lifted) = floor_profile(&stations, ends, 0.0, clearing, ground);
        let z = |s: f64| floor.iter().find(|f| (f[0] - s).abs() < 1e-6).unwrap()[1];
        assert_eq!(z(0.0), 10.0);
        // 6 m above the level at the end, falling 3% toward the west.
        assert!(lifted > 5.0 && lifted < 6.1, "{lifted}");
        assert!((z(300.0) - 10.0 - lifted).abs() < 1e-9);
        for w in floor.windows(2) {
            assert!((w[1][1] - w[0][1]) / (w[1][0] - w[0][0]) <= 0.03 + 1e-9);
        }
    }
}

/// The collision volume of the tunnel.
pub fn tube(name: &str, line: &Line, section: &Section) -> Tube {
    let p = line.plan;
    Tube {
        name: name.into(),
        frame: Frame { origin: p.origin, east: p.east, north: p.north, up: p.up },
        pieces: line
            .runs()
            .into_iter()
            .flat_map(|[r0, r1]| {
                let stations = line.stations_in(&line.floor.iter().map(|f| f[0]).collect::<Vec<_>>(), r0, r1);
                stations.windows(2).map(|w| Piece { from: line.point(w[0]).to_array(), to: line.point(w[1]).to_array() }).collect::<Vec<_>>()
            })
            .collect(),
        clear: section.clear,
        outer: [section.outer_half(), section.top(), section.slab],
    }
}

/// What a level of the model holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Detail {
    /// Everything: ribs, lamps, guide lights and bays.
    Full,
    /// The shell, the plain inside, the portal frames and the bays.
    Plain,
    /// The shell and the plain inside alone.
    Shell,
}

struct Builder<'a> {
    model: &'a mut Model,
    line: &'a Line,
    right: Vec3,
    up: Vec3,
}

/// A template vertex at plan offsets `(x, z)` within a ring of `half`.
fn vertex(p: DVec2, half: [f64; 2], base: f64, normal: [f32; 3], material: u8) -> TemplateVertex {
    TemplateVertex {
        u: (p.x / half[0]) as f32,
        v: ((p.y - base) / half[1]) as f32,
        normal,
        material,
        light: 1.0,
        across: p.x as f32,
    }
}

/// A template of separate faces, each from `a` to `b`, with the normal
/// `(-d.y, d.x)` of its direction `d` in the section's plane.
fn faces(half: [f64; 2], base: f64, edges: &[(DVec2, DVec2, u8)]) -> Template {
    let mut t = Template { vertices: vec![], edges: vec![] };
    for &(a, b, m) in edges {
        let d = (b - a).normalize();
        let normal = [-d.y as f32, d.x as f32, 0.0];
        let first = t.vertices.len() as u16;
        t.vertices.extend([vertex(a, half, base, normal, m), vertex(b, half, base, normal, m)]);
        t.edges.push([first, first + 1]);
    }
    t
}

impl Builder<'_> {
    /// A ring at distance `s`, its anchor `rise` above the floor there.
    fn ring(&self, s: f64, rise: f64, half: [f64; 2]) -> Ring {
        let at = self.line.point(s) + DVec3::Z * rise;
        Ring {
            anchor: (self.line.plan.position(at) - self.model.origin).as_vec3(),
            right: self.right,
            up: self.up,
            half: [half[0] as f32, half[1] as f32],
            along: s as f32,
            light: 1.0,
            shape: vec![],
            sky: vec![],
        }
    }

    fn sweep(&mut self, template: Template, rings: Vec<Ring>) {
        let reach = rings.first().zip(rings.last()).map_or(0.0, |(a, b)| (b.along - a.along).abs() / 2.0);
        let index = self.model.templates.len() as u16;
        self.model.templates.push(template);
        self.model.sweeps.push(Sweep { template: index, reach, rings });
    }

    /// A face across the axis at `s`, between two outlines of the same
    /// template: the end of a wall, or the end of a bay. `facing` is +1
    /// for a face that looks along the axis, -1 for one that looks back.
    fn cap(&mut self, s: f64, template: Template, inner: (f64, [f64; 2]), outer: (f64, [f64; 2]), facing: f64) {
        let mut t = template;
        for v in &mut t.vertices {
            v.normal = [0.0, 0.0, facing as f32];
        }
        if facing > 0.0 {
            for e in &mut t.edges {
                e.swap(0, 1);
            }
        }
        let rings = vec![self.ring(s, inner.0, inner.1), self.ring(s, outer.0, outer.1)];
        self.sweep(t, rings);
    }
}

/// The meshes of one level, made to `tolerance`.
pub fn model(line: &Line, section: &Section, tolerance: f64, detail: Detail) -> Model {
    let plan = line.plan;
    let across = line.across();
    let mut model = Model { origin: plan.origin(), tolerance: tolerance as f32, lines: vec![], templates: vec![], sweeps: vec![] };
    let mut b = Builder {
        right: (plan.east() * across.x + plan.north() * across.y).as_vec3(),
        up: plan.up().as_vec3(),
        line,
        model: &mut model,
    };
    let thinned: Vec<f64> = line.thinned(tolerance).iter().map(|p| p[0]).collect();
    for [r0, r1] in line.runs() {
        let stations = line.stations_in(&thinned, r0, r1);
        let length = r1 - r0;
        let s = *section;
        // The long faces near the eye split every two ribs: the renderer
        // works out the haze at the corners of a face, and a face
        // hundreds of metres long would show a distant corner's haze
        // close up.
        let split = if detail == Detail::Full {
            let n = (length / (2.0 * s.rib[0])).ceil() as usize;
            let mut all: Vec<f64> = (0..=n).map(|k| r0 + length * k as f64 / n as f64).chain(stations.iter().copied()).collect();
            all.sort_by(f64::total_cmp);
            all.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            all
        } else {
            stations.clone()
        };
        let [ch, cv] = s.clear;
        let (wi, ci) = (ch + s.recess[0], cv + s.recess[1]);
        let (oh, top) = (s.outer_half(), s.top());
        let p = |x: f64, z: f64| DVec2::new(x, z);

        // The outer shell: siding, fascia and a low-pitched roof, from below
        // the ground (`EMBED`) to the ridge.
        let shell_half = [oh, top + CROWN + EMBED];
        let eave = top - s.fascia;
        let siding = material::PALE_ROOF_SHEETS;
        let heavy = material::ARENA_CLADDING;
        let shell = faces(shell_half, -EMBED, &[
            (p(-oh, -EMBED), p(-oh, eave), siding),
            (p(-oh, eave), p(-oh, top), heavy),
            (p(-oh, top), p(0.0, top + CROWN), heavy),
            (p(0.0, top + CROWN), p(oh, top), heavy),
            (p(oh, top), p(oh, eave), heavy),
            (p(oh, eave), p(oh, -EMBED), siding),
        ]);
        let rings = split.iter().map(|&x| b.ring(x, -EMBED, shell_half)).collect();
        b.sweep(shell, rings);

        // The inside: walls and ceiling behind the ribs, and the floor.
        let inner_half = [wi, ci];
        let inner = |material| faces(inner_half, 0.0, &[
            (p(-wi, ci), p(-wi, 0.0), material),
            (p(wi, ci), p(-wi, ci), material),
            (p(wi, 0.0), p(wi, ci), material),
        ]);
        let rib_half = [ch, cv];
        let ribs: Vec<f64> = if detail == Detail::Full {
            let n = ((length - s.rib[1]) / s.rib[0]).floor() as usize;
            let start = (length - n as f64 * s.rib[0]) / 2.0;
            (0..=n).map(|k| r0 + start + k as f64 * s.rib[0]).collect()
        } else {
            vec![]
        };
        // Rings at the floor's stations, and four at each rib: the step in
        // to its face, its face, and the step back out.
        let mut marks: Vec<(f64, [f64; 2])> = split.iter().map(|&x| (x, inner_half)).collect();
        for &r in &ribs {
            let (a, z) = (r - s.rib[1] / 2.0, r + s.rib[1] / 2.0);
            marks.retain(|m| m.0 <= a || m.0 >= z);
            marks.extend([(a, inner_half), (a, rib_half), (z, rib_half), (z, inner_half)]);
        }
        marks.sort_by(|x, y| x.0.total_cmp(&y.0));
        let rings = marks.iter().map(|&(x, half)| b.ring(x, 0.0, half)).collect();
        b.sweep(inner(material::TUNNEL_CONCRETE), rings);
        let floor_half = [wi, 1.0];
        let floor = faces(floor_half, 0.0, &[(p(-wi, 0.0), p(wi, 0.0), material::TUNNEL_CONCRETE)]);
        let rings = split.iter().map(|&x| b.ring(x, 0.0, floor_half)).collect();
        b.sweep(floor, rings);

        // Each end: the face of the walls and roof round the opening.
        let u_path = |m| faces([1.0, 1.0], 0.0, &[(p(-1.0, 0.0), p(-1.0, 1.0), m), (p(-1.0, 1.0), p(1.0, 1.0), m), (p(1.0, 1.0), p(1.0, 0.0), m)]);
        b.cap(r0, u_path(heavy), (0.0, inner_half), (-EMBED, [oh, top + EMBED]), -1.0);
        b.cap(r1, u_path(heavy), (0.0, inner_half), (-EMBED, [oh, top + EMBED]), 1.0);
        if detail != Detail::Shell {
            // A lit frame round each opening to line up on.
            let framed = [wi + FRAME, ci + FRAME];
            b.cap(r0 - STANDOFF, u_path(material::TUNNEL_LAMP), (0.0, inner_half), (0.0, framed), -1.0);
            b.cap(r1 + STANDOFF, u_path(material::TUNNEL_LAMP), (0.0, inner_half), (0.0, framed), 1.0);

            // Bays against both outer walls, at the hall's own pitch.
            let first = s.bay[0] / 2.0;
            let mut k = 0;
            while first + k as f64 * s.bay[0] < r1 + s.bay[1] {
                let middle = first + k as f64 * s.bay[0];
                k += 1;
                for (side, long) in [(-1.0, s.bay[1]), (1.0, s.bay[2])] {
                    let (a, z) = ((middle - long / 2.0).max(r0), (middle + long / 2.0).min(r1));
                    if z - a < 1.0 {
                        continue;
                    }
                    let wide = oh + s.bay_depth;
                    let half = [wide, eave + EMBED];
                    let x0 = oh / wide;
                    let faces_of = |m| {
                        if side < 0.0 {
                            faces([1.0, 1.0], 0.0, &[(p(-1.0, 0.0), p(-1.0, 1.0), m), (p(-1.0, 1.0), p(-x0, 1.0), m)])
                        } else {
                            faces([1.0, 1.0], 0.0, &[(p(x0, 1.0), p(1.0, 1.0), m), (p(1.0, 1.0), p(1.0, 0.0), m)])
                        }
                    };
                    b.sweep(faces_of(siding), vec![b.ring(a, -EMBED, half), b.ring(z, -EMBED, half)]);
                    let end = |m| {
                        let (u0, u1) = if side < 0.0 { (-1.0, -x0) } else { (x0, 1.0) };
                        faces([1.0, 1.0], 0.0, &[(p(u0, 1.0), p(u1, 1.0), m)])
                    };
                    b.cap(a, end(siding), (-EMBED, [wide, 0.0]), (-EMBED, half), -1.0);
                    b.cap(z, end(siding), (-EMBED, [wide, 0.0]), (-EMBED, half), 1.0);
                }
            }
        }
        if detail == Detail::Full {
            // Painted bays inside, against the recessed walls between ribs,
            // opposite each outside bay.
            let panel = wi - STANDOFF;
            let first = s.bay[0] / 2.0;
            let mut k = 0;
            while first + k as f64 * s.bay[0] < r1 + s.bay[1] {
                let middle = first + k as f64 * s.bay[0];
                k += 1;
                let (a, z) = ((middle - s.bay[1] / 2.0).max(r0), (middle + s.bay[1] / 2.0).min(r1));
                if z - a < 1.0 {
                    continue;
                }
                let half = [panel, cv];
                let t = faces(half, 0.0, &[(p(-panel, cv), p(-panel, 0.0), material::TUNNEL_BAY), (p(panel, 0.0), p(panel, cv), material::TUNNEL_BAY)]);
                b.sweep(t, vec![b.ring(a, 0.0, half), b.ring(z, 0.0, half)]);
            }
            // Lamps on both walls in every second gap between ribs, and a
            // guide light on the floor's middle in the others.
            for (n, w) in ribs.windows(2).enumerate() {
                let middle = (w[0] + w[1]) / 2.0;
                if n % 2 == 0 {
                    let (a, z) = (middle - LAMP[0] / 2.0, middle + LAMP[0] / 2.0);
                    let (lo, hi) = (cv - LAMP[1] - LAMP[2] / 2.0, cv - LAMP[1] + LAMP[2] / 2.0);
                    let half = [panel, cv];
                    let t = faces(half, 0.0, &[(p(-panel, hi), p(-panel, lo), material::TUNNEL_LAMP), (p(panel, lo), p(panel, hi), material::TUNNEL_LAMP)]);
                    b.sweep(t, vec![b.ring(a, 0.0, half), b.ring(z, 0.0, half)]);
                } else {
                    let (a, z) = (middle - GUIDE[0] / 2.0, middle + GUIDE[0] / 2.0);
                    let half = [GUIDE[1], 1.0];
                    let t = faces(half, 0.0, &[(p(-GUIDE[1], 0.0), p(GUIDE[1], 0.0), material::TUNNEL_LAMP)]);
                    b.sweep(t, vec![b.ring(a, STANDOFF, half), b.ring(z, STANDOFF, half)]);
                }
            }
        }
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Line {
        Line {
            plan: Plan { origin: [0.; 3], east: [1., 0., 0.], north: [0., 1., 0.], up: [0., 0., 1.] },
            ends: [DVec2::ZERO, DVec2::new(300.0, 0.0)],
            floor: vec![[0.0, 0.0], [150.0, -0.75], [300.0, -1.5]],
            gaps: vec![[200.0, 230.0]],
        }
    }

    pub const SECTION: Section = Section {
        clear: [6.9, 7.2],
        recess: [0.25, 0.2],
        shell: [0.35, 0.2],
        fascia: 2.5,
        rib: [6.096, 0.6],
        bay: [101.6, 15.85, 12.5],
        bay_depth: 3.35,
        slab: 0.5,
    };

    #[test]
    fn every_face_looks_the_way_its_normal_says() {
        for detail in [Detail::Full, Detail::Plain, Detail::Shell] {
            let model = model(&line(), &SECTION, 0.5, detail);
            let mesh = Model::decode(&model.encode()).unwrap().mesh();
            for tri in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| &mesh.vertices[i as usize]);
                let cross = (b.position - a.position).cross(c.position - a.position);
                if cross.length() < 1e-6 {
                    continue;
                }
                // The steps in and out at a rib face along the axis and
                // keep the wall's normal: they are lit by the lamps alone.
                let facing = cross.normalize().dot(a.normal);
                if facing.abs() < 0.2 {
                    continue;
                }
                assert!(facing > 0.99, "{detail:?}: {:?} {:?}", a.position, a.normal);
            }
        }
    }

    #[test]
    fn the_collision_volume_matches_the_drawn_section() {
        let t = tube("t", &line(), &SECTION);
        let at = |x: f64, y: f64, z: f64| t.solid(DVec3::new(x, y, z));
        // The axis points east; the floor falls 0.5 % to the east.
        assert!(!at(100.0, 0.0, -0.5 + 3.6));
        assert!(at(100.0, 7.0, -0.5 + 3.6));
        assert!(at(100.0, 0.0, -0.5 + 7.3));
        assert!(!at(100.0, 0.0, -0.5 + 7.7));
        assert!(!at(100.0, 7.6, -0.5 + 3.6));
        // Under the bridge the tunnel is open.
        assert!(!at(215.0, 7.0, -1.075 + 3.6));
        assert!(at(235.0, 7.0, -1.175 + 3.6));
    }
}
