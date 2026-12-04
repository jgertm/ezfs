//! Millionaires' Row. Placement, dimensions and references are described in
//! assets/landmarks/mountain_view_tombs.md.
use super::{Skin, material};
use glam::{DVec2, DVec3};
use std::f64::consts::{FRAC_PI_4, TAU};

const STONE: u8 = material::PALE_MASONRY;
const BASE: u8 = material::CONCRETE;
const DOOR: u8 = material::UNLIT_GLAZING;

#[derive(Clone, Copy)]
pub struct Tomb {
    pub name: &'static str,
    pub way: i64,
    pub lat: f64,
    pub lon: f64,
    pub heading: f64,
    pub half: DVec2,
    pub apron: f64,
    shape: Shape,
}

#[derive(Clone, Copy)]
enum Shape {
    Crocker,
    Merritt,
    Delger,
}

pub const ROW: &[Tomb] = &[
    Tomb {
        name: "Charles Crocker",
        way: 476181318,
        lat: 37.834763,
        lon: -122.238092,
        heading: 234.,
        half: DVec2::new(6.8, 6.8),
        apron: 1.2,
        shape: Shape::Crocker,
    },
    Tomb {
        name: "Samuel Merritt",
        way: 476181319,
        lat: 37.834678,
        lon: -122.237939,
        heading: 213.,
        half: DVec2::new(3.7, 4.1),
        apron: 3.1,
        shape: Shape::Merritt,
    },
    Tomb {
        name: "Frederick Delger",
        way: 998050812,
        lat: 37.834942,
        lon: -122.238182,
        heading: 247.,
        half: DVec2::new(2.85, 2.95),
        apron: 1.6,
        shape: Shape::Delger,
    },
];

#[derive(Clone, Copy)]
pub struct Site {
    pub tomb: Tomb,
    pub centre: DVec2,
    right: DVec2,
    back: DVec2,
}

impl Site {
    pub fn new(tomb: Tomb, plan: landmark_format::plan::Plan) -> Self {
        let (east, north) = tomb.heading.to_radians().sin_cos();
        Self {
            tomb,
            centre: plan
                .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                    tomb.lat, tomb.lon, 0.,
                )))
                .truncate(),
            right: DVec2::new(-north, east),
            back: -DVec2::new(east, north),
        }
    }

    fn at(self, p: DVec2) -> DVec2 {
        self.centre + self.right * p.x + self.back * p.y
    }

    /// A conservative footprint for test and marker exclusion, including the
    /// steps. A row can cross it even when neither of its ends is inside.
    pub fn keepout(self) -> [DVec2; 4] {
        let half = self.tomb.half + DVec2::splat(0.5);
        rectangle(half).map(|mut p| {
            if p.y < 0. {
                p.y -= self.tomb.apron;
            }
            self.at(p)
        })
    }

    pub fn draw(self, skin: &mut Skin<'_>, level: usize) -> Result<(f64, f64), String> {
        let rim = if matches!(self.tomb.shape, Shape::Crocker) {
            circle(20, self.tomb.half.x)
        } else {
            rectangle(self.tomb.half).to_vec()
        };
        let plan = skin.plan;
        let origin = skin.model.origin;
        let ground = |p| skin.point(self.at(p), 0.);
        let mut ground_lo = f64::INFINITY;
        let mut ground_hi = f64::NEG_INFINITY;
        for p in rim.iter().copied().chain([DVec2::ZERO]) {
            let h = ground(p)?.dot(plan.up());
            ground_lo = ground_lo.min(h);
            ground_hi = ground_hi.max(h);
        }
        // Level deck above the terrain and the raised cemetery lawn skin.
        let datum = ground(DVec2::ZERO)?;
        let deck = ground_hi + 0.95;
        let mut masonry = Masonry {
            site: self,
            origin: datum + plan.up() * (deck - datum.dot(plan.up())),
            skin,
        };
        // Use the same plinth outline at every LOD so the contact line holds
        // still. The retaining skirt extends below each terrain sample.
        for i in 0..rim.len() {
            let a = rim[i];
            let b = rim[(i + 1) % rim.len()];
            let low_a = masonry.skin.point(self.at(a), -0.8)?;
            let low_b = masonry.skin.point(self.at(b), -0.8)?;
            let top_a = masonry.point(a, 0.);
            let top_b = masonry.point(b, 0.);
            let middle = masonry.point(DVec2::ZERO, 0.);
            masonry.skin.face([low_a, low_b, top_b, top_a], BASE);
            masonry.skin.face([top_a, top_b, middle, middle], STONE);
        }
        masonry.stairs(level)?;
        match self.tomb.shape {
            Shape::Crocker => crocker(&mut masonry, level),
            Shape::Merritt => merritt(&mut masonry, level),
            Shape::Delger => delger(&mut masonry, level),
        }
        let deck_height = geodesy::from_ecef(origin + masonry.origin).height;
        Ok((deck_height, ground_hi - ground_lo))
    }
}

fn rectangle(half: DVec2) -> [DVec2; 4] {
    [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| half * DVec2::new(x, y))
}

fn circle(n: usize, radius: f64) -> Vec<DVec2> {
    (0..n)
        .map(|i| {
            let angle = TAU * i as f64 / n as f64;
            DVec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect()
}

struct Masonry<'a, 'g> {
    site: Site,
    origin: DVec3,
    skin: &'a mut Skin<'g>,
}

impl Masonry<'_, '_> {
    fn point(&self, p: DVec2, z: f64) -> DVec3 {
        let offset = self.site.at(p) - self.site.centre;
        self.origin
            + self.skin.plan.east() * offset.x
            + self.skin.plan.north() * offset.y
            + self.skin.plan.up() * z
    }

    fn face(&mut self, corners: [(DVec2, f64); 4], mat: u8) {
        self.skin.face(corners.map(|(p, z)| self.point(p, z)), mat);
    }

    fn sides(&mut self, lo: &[DVec2], z0: f64, hi: &[DVec2], z1: f64, mat: u8) {
        for i in 0..lo.len() {
            let j = (i + 1) % lo.len();
            self.face([(lo[i], z0), (lo[j], z0), (hi[j], z1), (hi[i], z1)], mat);
        }
    }

    fn cap(&mut self, ring: &[DVec2], z: f64, mat: u8) {
        for i in 1..ring.len() - 1 {
            self.face(
                [
                    (ring[0], z),
                    (ring[i], z),
                    (ring[i + 1], z),
                    (ring[i + 1], z),
                ],
                mat,
            );
        }
    }

    fn block(&mut self, centre: DVec2, half: DVec2, z0: f64, z1: f64, mat: u8) {
        let ring = rectangle(half).map(|p| p + centre);
        self.sides(&ring, z0, &ring, z1, mat);
        self.cap(&ring, z1, mat);
    }

    fn courses(&mut self, profile: &[(f64, f64, f64)], mat: u8) {
        for pair in profile.windows(2) {
            let [(z0, x0, y0), (z1, x1, y1)] = [pair[0], pair[1]];
            self.sides(
                &rectangle(DVec2::new(x0, y0)),
                z0,
                &rectangle(DVec2::new(x1, y1)),
                z1,
                mat,
            );
        }
        let &(z, x, y) = profile.last().unwrap();
        self.cap(&rectangle(DVec2::new(x, y)), z, mat);
    }

    fn round(&mut self, n: usize, centre: DVec2, profile: &[(f64, f64)], mat: u8) {
        let ring = |r| {
            circle(n, r)
                .into_iter()
                .map(|p| p + centre)
                .collect::<Vec<_>>()
        };
        for pair in profile.windows(2) {
            let [(z0, r0), (z1, r1)] = [pair[0], pair[1]];
            self.sides(&ring(r0), z0, &ring(r1), z1, mat);
        }
        let &(z, r) = profile.last().unwrap();
        if r > 0. {
            self.cap(&ring(r), z, mat);
        }
    }

    fn stairs(&mut self, level: usize) -> Result<(), String> {
        let front = -self.site.tomb.half.y;
        let toe = front - self.site.tomb.apron;
        // The stair's edges meet the curved terrace slightly behind the
        // point where its centreline meets it.
        let edge = if matches!(self.site.tomb.shape, Shape::Crocker) {
            front + 0.25
        } else {
            front
        };
        let up = self.skin.plan.up();
        let grade = |y| {
            self.skin
                .point(self.site.at(DVec2::new(0., y)), 0.75)
                .map(|p| (p - self.origin).dot(up))
        };
        let start = grade(toe)?.min(-0.1);
        let bottom = start.min(grade(edge)?) - 0.9;
        let steps = [7, 4, 1][level];
        for i in 0..steps {
            let f = i as f64 / steps as f64;
            let next = (i + 1) as f64 / steps as f64;
            let y0 = toe + (edge - toe) * f;
            let y1 = toe + (edge - toe) * next;
            self.block(
                DVec2::new(0., (y0 + y1) / 2.),
                DVec2::new(1.45, (y1 - y0) / 2.),
                bottom,
                start * (1. - next),
                STONE,
            );
        }
        Ok(())
    }
}

fn crocker(m: &mut Masonry<'_, '_>, level: usize) {
    let n = [24, 16, 12][level];
    let coarse = [
        (0., 3.95),
        (0.5, 3.75),
        (4.1, 3.75),
        (4.4, 3.95),
        (4.7, 3.42),
        (12.2, 3.42),
        (12.5, 3.95),
        (13.25, 3.95),
        (13.45, 3.35),
        (14.65, 2.93),
        (15.65, 2.12),
        (16.4, 0.8),
        (16.55, 0.),
    ];
    m.round(n, DVec2::ZERO, &coarse, STONE);
    if level < 2 {
        for p in circle(10, 3.35) {
            m.round(
                [8, 5][level],
                p,
                &[
                    (4.45, 0.39),
                    (4.7, 0.32),
                    (11.95, 0.28),
                    (12.1, 0.43),
                    (12.4, 0.43),
                ],
                STONE,
            );
        }
        m.round(
            8,
            DVec2::ZERO,
            &[(16.4, 0.34), (16.65, 0.27), (16.9, 0.22), (17.1, 0.)],
            STONE,
        );
        let y = -3.73;
        m.block(DVec2::new(0., y), DVec2::new(1.22, 0.34), 0., 2.7, STONE);
        m.block(
            DVec2::new(0., y - 0.35),
            DVec2::new(0.77, 0.12),
            0.08,
            2.28,
            DOOR,
        );
    }
}

fn merritt(m: &mut Masonry<'_, '_>, level: usize) {
    m.courses(
        &[
            (0., 3.45, 3.7),
            (0.55, 3.45, 3.7),
            (0.7, 3.15, 3.4),
            (7.5, 3.15, 3.4),
            (7.5, 3.48, 3.7),
            (8.25, 3.48, 3.7),
        ],
        STONE,
    );
    let steps = [7, 5, 3][level];
    let mut roof = vec![(8.25, 3.48, 3.7)];
    for i in 0..steps {
        let (f, next) = (i as f64 / steps as f64, (i + 1) as f64 / steps as f64);
        let z = 8.25 + 2.05 * next;
        roof.push((z, 3.48 - 2.97 * f, 3.7 - 3.05 * f));
        roof.push((z, 3.48 - 2.97 * next, 3.7 - 3.05 * next));
    }
    m.courses(&roof, STONE);
    if level < 2 {
        m.block(
            DVec2::new(0., -3.42),
            DVec2::new(1.9, 0.06),
            0.7,
            3.55,
            DOOR,
        );
        m.block(
            DVec2::new(0., -3.51),
            DVec2::new(0.84, 0.06),
            0.7,
            2.75,
            material::WEATHERED_COPPER,
        );
        for x in [-2.18, -1.23, 1.23, 2.18] {
            m.round(
                8,
                DVec2::new(x, -3.63),
                &[(0.65, 0.34), (0.9, 0.25), (3.24, 0.21), (3.52, 0.34)],
                STONE,
            );
        }
        m.block(
            DVec2::new(0., -3.61),
            DVec2::new(2.62, 0.4),
            3.53,
            3.88,
            STONE,
        );
        for p in rectangle(DVec2::new(3.06, 3.28)) {
            m.block(p, DVec2::splat(0.22), 7.76, 8.72, STONE);
        }
    }
}

fn delger(m: &mut Masonry<'_, '_>, level: usize) {
    m.courses(
        &[
            (0., 2.65, 2.7),
            (0.55, 2.65, 2.7),
            (0.72, 2.38, 2.45),
            (3.64, 2.38, 2.45),
            (3.75, 2.54, 2.61),
        ],
        STONE,
    );
    // Four gables meet the central lantern. Each roof plane drains from a
    // gable ridge toward a diagonal valley.
    let eaves = rectangle(DVec2::new(2.54, 2.61));
    let collar = rectangle(DVec2::splat(0.81));
    for i in 0..4 {
        let (a, b) = (eaves[i], eaves[(i + 1) % 4]);
        let (c, d) = (collar[i], collar[(i + 1) % 4]);
        let gable = (a + b) * 0.5;
        let top = ((c + d) * 0.5, 6.72);
        m.face([(a, 3.75), (b, 3.75), (gable, 6.5), (gable, 6.5)], STONE);
        m.face([(a, 3.75), (gable, 6.5), top, (c, 5.5)], STONE);
        m.face([(gable, 6.5), (b, 3.75), (d, 5.5), top], STONE);
    }
    m.round(
        8,
        DVec2::ZERO,
        &[
            (5.45, 1.16),
            (6.63, 1.16),
            (6.83, 1.27),
            (7.03, 1.06),
            (8.63, 1.06),
            (8.85, 1.15),
            (9.24, 0.69),
            (10.02, 0.35),
            (10.9, 0.),
        ],
        STONE,
    );
    if level < 2 {
        let y = -2.47;
        m.block(DVec2::new(0., y), DVec2::new(0.78, 0.08), 0.72, 3.43, DOOR);
        for p in rectangle(DVec2::splat(2.24)) {
            m.block(p, DVec2::splat(0.30), 0.6, 3.9, BASE);
        }
        for i in 0..4 {
            let a = FRAC_PI_4 + TAU * i as f64 / 4.;
            let p = DVec2::new(a.cos(), a.sin()) * 1.1;
            m.round(4, p, &[(8.27, 0.19), (9.31, 0.13), (9.76, 0.)], STONE);
        }
        for p in [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y] {
            m.round(4, p * 2.45, &[(6., 0.21), (6.65, 0.18), (7.48, 0.)], STONE);
        }
    }
}
