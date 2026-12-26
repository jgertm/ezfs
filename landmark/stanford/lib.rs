//! The shapes that the sandstone buildings of Stanford University share:
//! arcades, hipped tile roofs, drums and domes.
//!
//! A builder gives heights in NAVD 88, as the lidar gives them. `Works`
//! moves them to the ground of the site. A
//! caller gives a direction away from the building, not the order of corners.
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::{Row, Solid};
use std::f64::consts::PI;

pub const STONE: u8 = material::QUAD_STONE;
pub const TILE: u8 = material::QUAD_TILE;

/// The finishes of the walls of a building.
#[derive(Clone, Copy)]
pub struct Finish {
    pub wall: u8,
    pub windows: u8,
    /// Arches as the far levels paint them.
    pub arcade: u8,
    /// Whether narrow piers are round columns.
    pub columns: bool,
}

pub const SANDSTONE: Finish = Finish { wall: STONE, windows: material::QUAD_WINDOWS, arcade: material::QUAD_ARCADE, columns: true };
pub const STUCCO: Finish = Finish { wall: material::CAMPUS_STUCCO, windows: material::STUCCO_WINDOWS, arcade: material::STUCCO_ARCADE, columns: false };

pub struct Works<'a> {
    pub out: &'a mut Solid,
    /// Height of the ground of the site, in the heights of the builder, m.
    pub datum: f64,
    pub finish: Finish,
}

/// Part of a wall: its foot, its top, its finish and the width of a window
/// bay, m. A plain part has no bay.
#[derive(Clone, Copy)]
pub struct Storey(pub f64, pub f64, pub u8, pub f64);

/// The line of a wall. Seen from outside, it goes from left to right.
#[derive(Clone, Copy)]
pub struct Line(pub [f64; 2], pub [f64; 2]);

/// A window or a door that shows on a wall: its middle along the wall, half
/// its width, its sill, the springing of its head and the rise of the head.
#[derive(Clone, Copy)]
pub struct Opening {
    pub middle: f64,
    pub half: f64,
    pub sill: f64,
    pub spring: f64,
    pub rise: f64,
}

/// A level rectangle: west, east, south and north sides, m.
#[derive(Clone, Copy)]
pub struct Rect(pub f64, pub f64, pub f64, pub f64);

impl Rect {
    /// The rectangle on the other side of the axis of the site.
    pub fn mirrored(self) -> Rect {
        Rect(-self.1, -self.0, self.2, self.3)
    }

    pub fn grown(self, by: f64) -> Rect {
        Rect(self.0 - by, self.1 + by, self.2 - by, self.3 + by)
    }
}

/// A tiled roof with eaves on a rectangle.
#[derive(Clone, Copy)]
pub struct Roof {
    pub plan: Rect,
    pub eave: f64,
    pub slope: f64,
    /// The roof is level at this height, if its slopes do not meet first.
    pub top: f64,
    /// How far each eave stands above `eave`, m: west, east, south, north.
    /// `GABLE` makes the side a gable.
    pub lifts: [f64; 4],
    /// Radius of each corner: southwest, southeast, northeast, northwest.
    pub corners: [f64; 4],
}

pub const HIPPED: [f64; 4] = [0.; 4];
pub const GABLE: f64 = f64::INFINITY;
pub const GABLE_X: [f64; 4] = [GABLE, GABLE, 0., 0.];
pub const GABLE_Y: [f64; 4] = [0., 0., GABLE, GABLE];
pub const SQUARE: [f64; 4] = [0.; 4];

/// One arch of an arcade: its middle along the wall, half its width and the
/// height of its springing.
#[derive(Clone, Copy, Debug)]
pub struct Arch {
    pub middle: f64,
    pub half: f64,
    pub spring: f64,
}

impl Arch {
    fn crown(&self) -> f64 {
        self.spring + self.half
    }

    /// Half the opening at a height.
    fn open(&self, z: f64) -> f64 {
        let up = (z - self.spring).max(0.);
        (self.half * self.half - up * up).max(0.).sqrt()
    }
}

/// `count` arches with a common spacing.
pub fn arches(first: f64, pitch: f64, count: usize, half: f64, spring: f64) -> Vec<Arch> {
    (0..count).map(|i| Arch { middle: first + pitch * i as f64, half, spring }).collect()
}

/// A wall with arches in it. Seen from outside, it goes from left to right.
pub struct Arcade<'a> {
    pub from: DVec2,
    pub to: DVec2,
    pub foot: f64,
    pub top: f64,
    pub arches: &'a [Arch],
    /// Finish above the springing.
    pub upper: u8,
    /// Depth of the arches, m.
    pub depth: f64,
    /// Distance to the wall behind, its finish and the width of its bays, m.
    pub behind: Option<(f64, u8, f64)>,
}

/// Corners of a rectangle with round corners, `inset` m inside its sides
/// (west, east, south, north).
/// Every inset gives the same number of points, anticlockwise.
fn outline(plan: Rect, inset: [f64; 4], corners: [f64; 4], steps: usize) -> Vec<DVec2> {
    let Rect(w, e, s, n) = plan;
    let sides = [[w, s], [e, s], [e, n], [w, n]];
    let insets = [[inset[0], inset[2]], [-inset[1], inset[2]], [-inset[1], -inset[3]], [inset[0], -inset[3]]];
    let mut points = Vec::new();
    for k in 0..4 {
        let corner = DVec2::from(sides[k]);
        let inner = corner + DVec2::from(insets[k]);
        let radius = corners[k];
        if radius <= 0. {
            points.push(inner);
            continue;
        }
        let left = (radius - inset[0]).max(0.);
        let centre = inner + DVec2::from([[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]][k]) * left;
        let start = PI + k as f64 * PI / 2.;
        for i in 0..=steps {
            points.push(centre + DVec2::from_angle(start + PI / 2. * i as f64 / steps as f64) * left);
        }
    }
    points
}

impl Works<'_> {
    pub fn at(&self, x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z - self.datum)
    }

    fn up(&self, p: DVec2, z: f64) -> DVec3 {
        self.at(p.x, p.y, z)
    }

    /// Whether a level shows the relief of the walls.
    pub fn relief(&self) -> bool {
        self.out.tolerance < 1.
    }

    pub fn finest(&self) -> bool {
        self.out.tolerance < 0.5
    }

    /// A face from its bottom and its top edge. `out` is a direction away
    /// from the building.
    pub fn face(&mut self, [a, b, c, d]: [DVec3; 4], out: DVec3, material: u8) {
        let size = [a.distance(b).max(c.distance(d)), a.distance(c).max(b.distance(d))];
        self.panes([a, b, c, d], out, material, size);
    }

    pub fn panes(&mut self, [a, b, c, d]: [DVec3; 4], out: DVec3, material: u8, bays: [f64; 2]) {
        let bottom = if a.distance(b) > 1e-6 { b - a } else { d - c };
        let climb = (c + d - a - b) / 2.;
        let corners = if bottom.cross(climb).dot(out) >= 0. { [a, b, c, d] } else { [b, a, d, c] };
        self.out.panes(corners, material, bays);
    }

    /// Where a wall that starts below the ground comes out of the paving. A
    /// corner below the ground sees no sky, so the wall needs a corner here
    /// to have the right shade at its foot.
    fn buried(&self, foot: f64, top: f64) -> Option<f64> {
        let sill = self.datum + 0.45;
        (foot < self.datum - 1. && top > sill + 0.1).then_some(sill)
    }

    /// An upright wall. Seen from outside, it goes from left to right.
    pub fn wall(&mut self, a: DVec2, b: DVec2, foot: f64, top: f64, material: u8) {
        self.bays(a, b, foot, top, material, [a.distance(b), top - foot]);
    }

    /// A wall with a number of window bays and storeys.
    pub fn bays(&mut self, a: DVec2, b: DVec2, foot: f64, top: f64, material: u8, count: [f64; 2]) {
        if let Some(sill) = self.buried(foot, top) {
            self.wall(a, b, foot, sill, material);
            return self.bays(a, b, sill, top, material, count);
        }
        self.out.panes([self.up(a, foot), self.up(b, foot), self.up(a, top), self.up(b, top)], material, count);
    }

    /// A level surface.
    pub fn floor(&mut self, plan: Rect, z: f64, material: u8) {
        let Rect(w, e, s, n) = plan;
        self.face([self.at(w, s, z), self.at(e, s, z), self.at(w, n, z), self.at(e, n, z)], DVec3::Z, material);
    }

    /// The four walls of a rectangle. `finish` gives the finish and the bays
    /// for the length of a wall.
    pub fn walls(&mut self, plan: Rect, foot: f64, top: f64, corners: [f64; 4], finish: impl Fn(f64) -> (u8, [f64; 2])) {
        let steps = if self.relief() { 4 } else { 2 };
        let points = outline(plan, [0.; 4], corners, steps);
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            let length = a.distance(b);
            if length > 1e-6 {
                let (material, count) = finish(length);
                self.bays(a, b, foot, top, material, count);
            }
        }
    }

    pub fn plain(&mut self, plan: Rect, foot: f64, top: f64, material: u8) {
        self.walls(plan, foot, top, SQUARE, |l| (material, [l, top - foot]));
    }

    /// A box with a lid.
    pub fn block(&mut self, plan: Rect, foot: f64, top: f64, material: u8) {
        self.plain(plan, foot, top, material);
        self.floor(plan, top, material);
    }

    pub fn roof(&mut self, roof: &Roof) {
        let Rect(w, e, s, n) = roof.plan;
        // A high eave starts to go inward later than the lowest one.
        let late = roof.lifts.map(|lift| lift / roof.slope);
        let ridge = ((e - w + late[0] + late[1]) / 2.).min((n - s + late[2] + late[3]) / 2.);
        let rise = ((roof.top - roof.eave) / roof.slope).min(ridge);
        let inset = |by: f64| late.map(|l| (by - l).max(0.));
        let turn = roof.corners.iter().copied().fold(0., f64::max);
        let mut levels = vec![0.];
        levels.extend(late.into_iter().chain([turn]).filter(|&by| by > 0. && by < rise));
        levels.push(rise);
        levels.sort_by(f64::total_cmp);
        levels.dedup();
        let steps = if self.relief() { 4 } else { 2 };
        let ring = |by: f64| outline(roof.plan, inset(by), roof.corners, steps);
        for pair in levels.windows(2) {
            let (low, high) = (ring(pair[0]), ring(pair[1]));
            let heights = [pair[0], pair[1]].map(|by| roof.eave + by * roof.slope);
            for i in 0..low.len() {
                let j = (i + 1) % low.len();
                let side = low[j] - low[i];
                if side.length() < 1e-6 {
                    continue;
                }
                // Below a high eave, the side is a wall.
                let wall = low[i].lerp(low[j], 0.5).distance(high[i].lerp(high[j], 0.5)) < 1e-6;
                let corners = [self.up(low[i], heights[0]), self.up(low[j], heights[0]), self.up(high[i], heights[1]), self.up(high[j], heights[1])];
                let away = DVec3::new(side.y, -side.x, 0.);
                self.face(corners, away + DVec3::Z * 1e-3, if wall { self.finish.wall } else { TILE });
            }
        }
        let top = ring(rise);
        let size = top.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max) - top.iter().copied().fold(DVec2::INFINITY, DVec2::min);
        if size.min_element() > 0.05 {
            let inner = outline(roof.plan, inset(rise), SQUARE, 0);
            let z = roof.eave + rise * roof.slope;
            self.face([self.up(inner[0], z), self.up(inner[1], z), self.up(inner[3], z), self.up(inner[2], z)], DVec3::Z, TILE);
        }
    }

    /// The storeys that a level shows. The far levels have no narrow bands:
    /// the windows above or below take their place.
    fn storeys(&self, storeys: &[Storey]) -> Vec<Storey> {
        if self.relief() {
            return storeys.to_vec();
        }
        let sill = self.datum + 0.45;
        let mut shown: Vec<Storey> = Vec::new();
        for &Storey(foot, top, finish, bay) in storeys {
            let from = shown.last().map_or(foot, |s| s.1);
            match shown.last_mut() {
                None if bay == 0. && top < sill + 1. && storeys.len() > 1 => shown.push(Storey(foot, sill, finish, bay)),
                Some(below) if bay == 0. && top - foot < 1.8 => below.1 = top,
                _ => shown.push(Storey(from, top, finish, bay)),
            }
        }
        shown
    }

    /// The walls and the roof of a building. `back` gives the distance from
    /// each eave to the wall below it: west, east, south and north.
    pub fn hall(&mut self, roof: &Roof, back: [f64; 4], storeys: &[Storey]) {
        let Rect(w, e, s, n) = roof.plan;
        let plan = Rect(w + back[0], e - back[1], s + back[2], n - back[3]);
        for Storey(foot, top, finish, bay) in self.storeys(storeys) {
            self.walls(plan, foot, top, SQUARE, |l| (finish, if bay > 0. { [(l / bay).round().max(1.), 1.] } else { [l, top - foot] }));
        }
        self.roof(roof);
    }

    /// A building with a flat roof behind a parapet.
    pub fn flat(&mut self, plan: Rect, storeys: &[Storey], deck: f64, roofing: u8) {
        for Storey(foot, top, finish, bay) in self.storeys(storeys) {
            self.walls(plan, foot, top, SQUARE, |l| (finish, if bay > 0. { [(l / bay).round().max(1.), 1.] } else { [l, top - foot] }));
        }
        let Some(&Storey(_, top, finish, _)) = storeys.last() else { return };
        let inner = plan.grown(-0.4);
        if !self.relief() || top - deck < 0.2 {
            return self.floor(plan, top, roofing);
        }
        self.floor(inner, deck, roofing);
        let corners = |r: Rect| [[r.0, r.2], [r.1, r.2], [r.1, r.3], [r.0, r.3]].map(DVec2::from);
        let (a, b) = (corners(plan), corners(inner));
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.wall(b[j], b[i], deck, top, finish);
            self.face([self.up(a[i], top), self.up(a[j], top), self.up(b[i], top), self.up(b[j], top)], DVec3::Z, finish);
        }
    }

    /// Glass or doors on a wall. They stand a little out of it.
    pub fn openings(&mut self, Line(from, to): Line, openings: &[Opening], material: u8) {
        let (from, to) = (DVec2::from(from), DVec2::from(to));
        let side = (to - from).normalize();
        let proud = DVec2::new(side.y, -side.x) * 0.06;
        let steps = if self.finest() { 8 } else { 4 };
        for o in openings {
            let row = |half: f64, z: f64| Row {
                ends: [-half, half].map(|s| self.up(from + side * (o.middle + s) + proud, z)),
                normal: None,
                along: z - o.sill,
            };
            let mut rows = vec![row(o.half, o.sill), row(o.half, o.spring)];
            if o.rise > 0. {
                rows.extend((1..=steps).map(|i| {
                    let turn = PI / 2. * f64::from(i) / f64::from(steps);
                    row(o.half * turn.cos(), o.spring + o.rise * turn.sin())
                }));
            }
            self.out.patch(&rows, material, [0., 2. * o.half]);
        }
    }

    /// Part of a round or faceted wall, from its profile of radii and
    /// heights. Angles are in degrees, anticlockwise from `x`.
    pub fn turned(&mut self, centre: DVec2, profile: &[[f64; 2]], span: [f64; 2], facets: usize, material: u8, bays: Option<[f64; 2]>) {
        if let Some(sill) = self.buried(profile[0][1], profile[1][1]) {
            let radius = profile[0][0];
            self.turned(centre, &[[radius, profile[0][1]], [radius, sill]], span, facets, material, None);
            let above: Vec<_> = [[radius, sill]].into_iter().chain(profile[1..].iter().copied()).collect();
            return self.turned(centre, &above, span, facets, material, bays);
        }
        let angle = |i: usize| (span[0] + (span[1] - span[0]) * i as f64 / facets as f64).to_radians();
        for i in 0..facets {
            let ends = [DVec2::from_angle(angle(i)), DVec2::from_angle(angle(i + 1))];
            let facing = (ends[0] + ends[1]).normalize();
            let normal = |k: usize| {
                let (a, b) = (profile[k.saturating_sub(1)], profile[(k + 1).min(profile.len() - 1)]);
                let (r, z) = (b[0] - a[0], b[1] - a[1]);
                (facing * z).extend(-r).normalize()
            };
            let mut along = 0.;
            let widest = profile.iter().map(|p| p[0]).fold(0., f64::max) * ends[0].distance(ends[1]);
            let rows: Vec<_> = profile
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    if k > 0 {
                        along += DVec2::from(*p).distance(profile[k - 1].into());
                    }
                    Row {
                        ends: ends.map(|e| self.up(centre + e * p[0], p[1])),
                        normal: (profile.len() > 2).then(|| normal(k)),
                        along,
                    }
                })
                .collect();
            let rows = match bays {
                Some([_, storeys]) => rows.into_iter().map(|r| Row { along: r.along / along * storeys, ..r }).collect(),
                None => rows,
            };
            let first = i as f64;
            self.out.patch(&rows, material, bays.map_or([first * widest, (first + 1.) * widest], |b| [first * b[0], (first + 1.) * b[0]]));
        }
    }

    /// Facets for a radius at this level.
    pub fn facets(&self, radius: f64, turn: f64) -> usize {
        let most = if self.finest() { 24. } else { 16. };
        let whole = (PI / (1. - (self.out.tolerance.min(1.) * 0.35 / radius).min(1.)).acos()).clamp(6., most);
        (whole * turn / 360.).ceil().max(2.) as usize
    }

    /// Arches with their piers, the thickness of the wall and what stands
    /// behind it. The far levels paint the arches on the wall.
    pub fn arcade(&mut self, arcade: &Arcade) {
        let Arcade { from, to, foot, top, arches, upper, depth, behind } = *arcade;
        let length = from.distance(to);
        let side = (to - from) / length;
        let inward = DVec2::new(-side.y, side.x);
        let place = |s: f64, back: f64| from + side * s + inward * back;
        let ground = self.datum - EMBED;
        if !self.relief() {
            self.painted(arcade, &|s| place(s, 0.));
            return;
        }
        let steps = if self.finest() { 5 } else { 3 };
        let crown = arches.iter().map(Arch::crown).fold(f64::NEG_INFINITY, f64::max);
        // A wall with a walk on both sides also shows its back.
        let back = behind.is_none() && !self.finish.columns;
        // The rows of every pier are at the points of the arches beside it.
        for k in 0..=arches.len() {
            let left = (k > 0).then(|| arches[k - 1]);
            let right = arches.get(k).copied();
            let edges = |z: f64| {
                [
                    left.map_or(0., |a| a.middle + a.open(z)),
                    right.map_or(length, |a| a.middle - a.open(z)),
                ]
            };
            let [a, b] = edges(foot);
            let low = [left, right].into_iter().flatten().map(|a| a.spring).fold(f64::INFINITY, f64::min);
            if b - a > 1.7 || !self.finish.columns {
                self.wall(place(a, 0.), place(b, 0.), ground, low, self.finish.wall);
                if back {
                    self.wall(place(b, depth), place(a, depth), ground, low, self.finish.wall);
                }
            } else {
                self.column(place((a + b) / 2., depth / 2.), foot, low, (b - a).max(0.7));
            }
            let mut heights: Vec<f64> = [left, right]
                .into_iter()
                .flatten()
                .flat_map(|a| (0..=steps).map(move |i| a.spring + a.half * (PI / 2. * i as f64 / steps as f64).sin()))
                .chain([crown])
                .collect();
            heights.sort_by(f64::total_cmp);
            heights.dedup_by(|a, b| (*a - *b).abs() < 0.02);
            let rows: Vec<_> = heights.iter().map(|&z| Row { ends: edges(z).map(|s| self.up(place(s, 0.), z)), normal: None, along: z - foot }).collect();
            self.out.patch(&rows, upper, [0., b - a]);
            if back {
                let far = |z: f64| {
                    let [a, b] = edges(z);
                    [b, a].map(|s| self.up(place(s, depth), z))
                };
                let rows: Vec<_> = heights.iter().map(|&z| Row { ends: far(z), normal: None, along: z - foot }).collect();
                self.out.patch(&rows, upper, [0., b - a]);
            }
        }
        if top > crown + 0.01 {
            self.wall(from, to, crown, top, upper);
            if back {
                self.wall(place(length, depth), place(0., depth), crown, top, upper);
            }
        }
        for arch in arches {
            let ring = |i: usize| {
                let angle = PI * i as f64 / (2 * steps) as f64;
                (arch.middle - arch.half * angle.cos(), arch.spring + arch.half * angle.sin())
            };
            for i in 0..2 * steps {
                let ((a, za), (b, zb)) = (ring(i), ring(i + 1));
                let corners = [self.up(place(a, 0.), za), self.up(place(a, depth), za), self.up(place(b, 0.), zb), self.up(place(b, depth), zb)];
                let middle = self.up(place(arch.middle, depth / 2.), arch.spring);
                self.face(corners, middle - (corners[0] + corners[3]) / 2., self.finish.wall);
            }
            for (s, toward) in [(arch.middle - arch.half, side), (arch.middle + arch.half, -side)] {
                let sill = self.datum + 0.45;
                for (foot, head) in [(ground, sill), (sill, arch.spring)] {
                    let low = [place(s, 0.), place(s, depth)];
                    self.face([self.up(low[0], foot), self.up(low[1], foot), self.up(low[0], head), self.up(low[1], head)], toward.extend(0.), self.finish.wall);
                }
            }
        }
        if let Some((walk, finish, bay)) = behind {
            let (a, b) = (place(0., walk), place(length, walk));
            self.bays(a, b, foot, top.min(crown + 0.6), finish, [(length / bay).round().max(1.), 1.]);
            let floor = [self.up(place(0., 0.), foot), self.up(place(length, 0.), foot), self.up(a, foot), self.up(b, foot)];
            self.face(floor, DVec3::Z, material::QUAD_PAVING);
        }
    }

    /// A round column with its base and its capital.
    fn column(&mut self, at: DVec2, foot: f64, spring: f64, width: f64) {
        let radius = width * 0.38;
        let square = |half: f64| Rect(at.x - half, at.x + half, at.y - half, at.y + half);
        self.turned(at, &[[radius, foot], [radius, spring]], [0., 360.], 6, self.finish.wall, None);
        self.plain(square(width / 2.), spring - 0.45, spring, self.finish.wall);
        if self.finest() {
            self.plain(square(width / 2.), foot - 0.3, foot + 0.35, self.finish.wall);
        }
    }

    /// Arches as a finish on a flat wall, in runs of equal arches.
    fn painted(&mut self, arcade: &Arcade, place: &dyn Fn(f64) -> DVec2) {
        let Arcade { from, to, foot, top, arches, upper, .. } = *arcade;
        let length = from.distance(to);
        // The finish draws an arch over this share of its bay
        // (`QUAD_ARCADE` in materials.wgsl).
        let (wide, high) = (0.76, 0.945);
        let mut done = 0.;
        let mut k = 0;
        let ground = self.datum - EMBED;
        while k < arches.len() {
            let a = arches[k];
            let bay = 2. * a.half / wide;
            let mut last = k;
            while last + 1 < arches.len() && (arches[last + 1].middle - arches[last].middle - bay).abs() < 0.35 * bay && arches[last + 1].half == a.half && arches[last + 1].spring == a.spring {
                last += 1;
            }
            let start = (a.middle - bay / 2.).max(done);
            let end = (arches[last].middle + bay / 2.).min(length);
            let head = (foot + (a.crown() - foot) / high).min(top);
            if start > done + 0.05 {
                self.wall(place(done), place(start), ground, top, self.finish.wall);
            }
            self.bays(place(start), place(end), foot, head, self.finish.arcade, [(last - k + 1) as f64, 1.]);
            self.wall(place(start), place(end), ground, foot, self.finish.wall);
            if top > head + 0.05 {
                self.wall(place(start), place(end), head, top, upper);
            }
            done = end;
            k = last + 1;
        }
        if length > done + 0.05 {
            self.wall(place(done), place(length), ground, top, self.finish.wall);
        }
    }
}
