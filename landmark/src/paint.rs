//! What is laid on the ground: pavement and the paint on it, as flat
//! shapes in a plan. `<name>.pnt`, written by `modeller` and read here,
//! by the page and by the tests.
//!
//! # Why not a mesh
//!
//! A runway is not a thing that stands on the terrain; it is what the
//! terrain is made of there. The ground the page draws is a terrain
//! tile of whatever level of detail the distance asks for, and the
//! wheels roll on the finest tile loaded (README, "Terrain in the
//! simulator"). A mesh of pavement laid over that would have to match
//! every level's surface to the millimetre or float, sink and flicker.
//! So pavement is not geometry. A sheet says, for a point of the
//! ground given by its plan coordinates (`crate::plan`), what covers
//! it; the terrain's own shader asks that for each pixel of terrain it
//! draws and colours the pixel (`render/shaders/paint.wgsl`). The
//! pavement is then on the drawn ground at every level of detail by
//! construction, it is the surface the wheels are on, and it costs no
//! triangles.
//!
//! # Shapes
//!
//! A sheet is a list of shapes, each a convex quadrilateral or a
//! triangle with corners in plan coordinates, anticlockwise, of one
//! `kind`: asphalt, concrete, or a colour of paint. Later shapes cover
//! earlier ones. A paved area of any outline is its triangles; a
//! stripe is one quadrilateral.
//!
//! Each side of a shape is soft or hard. A **soft** side is an edge of
//! the thing: a pixel across it is covered by the share of it inside,
//! the box filter the shared materials use for lines, so that a stripe
//! thinner than a pixel is as much fainter and neither aliases nor
//! disappears. A **hard** side is a seam between two triangles of one
//! area: a pixel belongs to the triangle its middle is in, and to
//! exactly one, because both triangles work the side out from the same
//! two corners in the same order (`side`).
//!
//! `cover` is how much of a pixel a shape covers, and is the same
//! arithmetic as `paint_cover` in the shader: the first and third
//! sides are taken as one pair of opposite sides and the second and
//! fourth as the other, each pair covering what both of its sides do,
//! and the shape covers the product. For a stripe that is exact across
//! its width and along its length. A triangle has its third corner
//! twice, and a fourth side that covers everything.
//!
//! # Finding the shapes at a point
//!
//! The shader cannot look through a few thousand shapes for every
//! pixel. `Sheet::packed` sorts them into square cells at several
//! levels (`CELLS`), each for samples that reach four times as far
//! over the ground as the level before (`REACHES`), and lists for
//! every cell the shapes that come within half that reach of it. A
//! sample reads the list of the cell its middle is in, at the finest
//! level whose reach is at least its own, the lengths of its two sides
//! together, so every shape the sample touches is in the list. Cells
//! are as small as their level's reach, so that a list holds little
//! that its sample cannot touch: the lists are what a pixel pays for.
//! Above
//! the coarsest cells there is one list, for when the whole sheet is a
//! few pixels.
//!
//! # Levels of detail
//!
//! A pixel that sees the ground from far away reaches over many metres
//! of it, and must not pay for every corner of an apron's edge. So a
//! shape says which lists it is in (`levels`): the generator makes the
//! paved areas again for each size of cell, their outlines straightened
//! to a tolerance that grows with the cell (`tolerance`), and leaves
//! out of the coarse lists paint that a sample that large cannot show.
//! A level is a different set of shapes for the same ground, and
//! `Sheet::at` and `Sheet::paved` read the finest.
//!
//! A pixel that grazes the ground reaches far along its line of sight
//! and little across it: from 5 m up over a runway, 4 m by 15 cm a
//! hundred metres ahead. One sample of that size would read the lists
//! of the third level, whose edges are straightened by a metre. The
//! shader takes up to four samples along the pixel's long side
//! instead, as anisotropic filtering does for a texture, where that
//! brings them down to the two finest levels, whose shapes are the
//! traced ones. A pixel longer than that is taken whole, with one
//! walk of a coarse list: every shape's cover is exact for a pixel of
//! any length, straight edges stay where they are at every level, and
//! what a pixel pays for is the lists it walks. (With 16 samples and
//! cells four times their reach, the default view from the runway took
//! 30 ms of an RTX 3060 at 640 by 480, ten times the frame without the
//! sheet; with these, 5 to 6 ms against 2.8.)
//!
//! # The file
//!
//! Little-endian.
//!
//! | Bytes | What |
//! |---|---|
//! | 4 | `PNT1` |
//! | 4 | the length of the rest once inflated, u32 |
//! | rest | raw DEFLATE (RFC 1951) of the body |
//!
//! The body:
//!
//! | Bytes | What |
//! |---|---|
//! | 96 | the plan: `origin`, `east`, `north`, `up`, 3 × f64 each |
//! | 4 | the number of shapes, u32 |
//! | 35 each | shapes: four corners, `x` and `y` as f32, m; `kind` u8; `soft` u8, bit n set if the side from corner n is soft; `levels` u8, bit n set if it is in the lists of level n, bit `LEVELS` if in the one list above them |
//!
//! The cells are not in the file: the page works them out when it
//! loads the sheet, as the tests do.
//!
//! # The packed form
//!
//! What the shader reads, 32-bit words, a float as its bits:
//!
//! | Words | What |
//! |---|---|
//! | 0 | the number of shapes |
//! | 1 | the number of levels |
//! | 2 | where the shapes begin |
//! | 3 | where the one list above the levels begins: its length, then the shapes |
//! | 4..8 | the sheet's bounds: west, south, east, north, m |
//! | 6 each | levels, finest first: the cell's side; columns; rows; where its cells begin; where its lists begin; the reach it serves, m |
//! | | each level's cells: for each cell, by rows, where its list begins among the level's lists; and one more, where the last ends |
//! | | each level's lists: shapes, in the sheet's order |
//! | 9 each | shapes: the corners' eight floats, then `kind | soft << 8` |
//!
//! Places are counted from the sheet's own first word, so sheets can be
//! put one after another in one buffer.

use glam::{DVec2, DVec3, Vec2};

use crate::plan::Plan;

pub const MAGIC: [u8; 4] = *b"PNT1";

/// What a shape is of.
pub mod kind {
    pub const ASPHALT: u8 = 0;
    pub const CONCRETE: u8 = 1;
    pub const WHITE: u8 = 2;
    pub const YELLOW: u8 = 3;
    /// Black paint: the border round a marking on light pavement.
    pub const BLACK: u8 = 4;
    /// How many there are.
    pub const COUNT: u8 = 5;

    /// Whether it is pavement and not paint.
    pub fn paved(kind: u8) -> bool {
        kind <= CONCRETE
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Anticlockwise seen from above. A triangle has its third corner twice.
    pub corners: [Vec2; 4],
    /// One of `kind`.
    pub kind: u8,
    /// Bit n: the side from corner n to the next is an edge, not a seam.
    pub soft: u8,
    /// Bit n: it is in the lists of level n; bit `LEVELS`: in the one
    /// list above them.
    pub levels: u8,
}

/// In every list.
pub const EVERY_LEVEL: u8 = (1 << (LEVELS + 1)) - 1;

/// How far the outline of a paved area may be straightened for the
/// lists of a level, m (`LEVELS` for the one list above them); and the
/// least a painted shape's longer side may be to be in them. A level's
/// samples reach at least an eighth of its cell's side, and the level
/// above the finest takes the finest's shapes: an eighth of that reach,
/// which a sample cannot show.
pub fn tolerance(level: usize) -> f64 {
    if level <= 1 { 0.0 } else { 4f64.powi(level as i32) / 16.0 }
}

/// How many levels of cells there are, how far over the ground a
/// sample may reach to be served by each, m, and the side of each
/// level's cells, m. A level's cells list the shapes within half its
/// reach of them.
pub const LEVELS: usize = 4;
pub const REACHES: [f32; LEVELS] = [2.0, 8.0, 32.0, 128.0];
pub const CELLS: [f32; LEVELS] = [4.0, 8.0, 32.0, 128.0];

/// Words to a level in the packed form's table.
pub const LEVEL_WORDS: usize = 6;

/// How far a point is inside the line from `a` to `b`: positive to its
/// left. The two triangles either side of a seam give exactly opposite
/// numbers, because the line is always worked out from the lesser of
/// its two corners to the greater.
pub fn side(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let swapped = (a.x, a.y) > (b.x, b.y);
    let (from, to) = if swapped { (b, a) } else { (a, b) };
    let along = to - from;
    let d = (along.x * (p.y - from.y) - along.y * (p.x - from.x)) / along.length();
    if swapped { -d } else { d }
}

impl Shape {
    pub fn quad(corners: [Vec2; 4], kind: u8) -> Shape {
        Shape { corners, kind, soft: 0b1111, levels: EVERY_LEVEL }
    }

    pub fn triangle(corners: [Vec2; 3], kind: u8, soft: [bool; 3]) -> Shape {
        Shape {
            corners: [corners[0], corners[1], corners[2], corners[2]],
            kind,
            // The side from the third corner back to the first is the
            // fourth of the four; the third is no side at all.
            soft: soft[0] as u8 | (soft[1] as u8) << 1 | (soft[2] as u8) << 3,
            levels: EVERY_LEVEL,
        }
    }

    /// How much of a pixel at `p` the shape covers, 0 to 1. `dx` and
    /// `dy` are how far a step of one pixel across the picture and one
    /// down it move over the ground, in plan coordinates.
    pub fn cover(&self, p: Vec2, dx: Vec2, dy: Vec2) -> f32 {
        // Nothing of a pixel that is further from the shape's box than
        // half its reach: two soft sides that meet at a sharp corner
        // would otherwise both half-cover a long way past it.
        let half = (dx.abs() + dy.abs()) / 2.0;
        let (min, max) = self.corners.iter().fold((Vec2::MAX, Vec2::MIN), |(min, max), c| (min.min(*c), max.max(*c)));
        if p.x < min.x - half.x || p.y < min.y - half.y || p.x > max.x + half.x || p.y > max.y + half.y {
            return 0.0;
        }
        let mut sides = [1.0f32; 4];
        for n in 0..4 {
            let (a, b) = (self.corners[n], self.corners[(n + 1) % 4]);
            if a == b {
                continue;
            }
            let d = side(a, b, p);
            sides[n] = if self.soft >> n & 1 == 1 {
                let normal = Vec2::new(-(b - a).y, (b - a).x).normalize();
                let reach = dx.dot(normal).abs() + dy.dot(normal).abs() + 1e-6;
                (0.5 + d / reach).clamp(0.0, 1.0)
            } else if (a.x, a.y) > (b.x, b.y) {
                // The other triangle of the seam has the point on it.
                (d > 0.0) as u8 as f32
            } else {
                (d >= 0.0) as u8 as f32
            };
        }
        (sides[0] + sides[2] - 1.0).max(0.0) * (sides[1] + sides[3] - 1.0).max(0.0)
    }

    /// Whether a point is in the shape.
    pub fn contains(&self, p: Vec2) -> bool {
        (0..4).all(|n| {
            let (a, b) = (self.corners[n], self.corners[(n + 1) % 4]);
            a == b || if (a.x, a.y) > (b.x, b.y) { side(a, b, p) > 0.0 } else { side(a, b, p) >= 0.0 }
        })
    }

    /// Whether the shape comes within `margin` of the square from `lo`
    /// to `hi`, give or take: never no when it does. By the separating
    /// axes of the square and of the shape's sides.
    fn near(&self, lo: Vec2, hi: Vec2, margin: f32) -> bool {
        let (lo, hi) = (lo - margin, hi + margin);
        let (min, max) = self.corners.iter().fold((Vec2::MAX, Vec2::MIN), |(min, max), c| (min.min(*c), max.max(*c)));
        if min.x > hi.x || max.x < lo.x || min.y > hi.y || max.y < lo.y {
            return false;
        }
        let square = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
        (0..4).all(|n| {
            let (a, b) = (self.corners[n], self.corners[(n + 1) % 4]);
            // Outside this side with every corner: apart.
            a == b || !square.iter().all(|corner| side(a, b, *corner) < 0.0)
        })
    }
}

/// A sheet of pavement and paint.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub plan: Plan,
    /// In the order they are laid down.
    pub shapes: Vec<Shape>,
}

/// A sheet as the shader reads it: see the module's notes.
#[derive(Clone, Debug, PartialEq)]
pub struct Packed {
    pub words: Vec<u32>,
    /// West, south, east, north, m.
    pub bounds: [f32; 4],
}

/// How many words a shape takes in the packed form.
pub const SHAPE_WORDS: usize = 9;

impl Sheet {
    /// West, south, east and north of everything, m.
    pub fn bounds(&self) -> [f32; 4] {
        let (min, max) = self.shapes.iter().flat_map(|s| s.corners).fold((Vec2::MAX, Vec2::MIN), |(min, max), c| (min.min(c), max.max(c)));
        [min.x, min.y, max.x, max.y]
    }

    /// The shapes of the finest level: the sheet as it is close up.
    pub fn finest(&self) -> impl DoubleEndedIterator<Item = &Shape> {
        self.shapes.iter().filter(|shape| shape.levels & 1 == 1)
    }

    /// What covers a point, uppermost: the kind of the last shape of
    /// the finest level that holds it.
    pub fn at(&self, p: DVec2) -> Option<u8> {
        self.finest().rev().find(|shape| shape.contains(p.as_vec2())).map(|shape| shape.kind)
    }

    /// What pavement, if any, is at a point, whatever is painted on it.
    pub fn paved(&self, p: DVec2) -> Option<u8> {
        self.finest().rev().find(|shape| kind::paved(shape.kind) && shape.contains(p.as_vec2())).map(|shape| shape.kind)
    }

    /// The plan coordinates of a position.
    pub fn plan_of(&self, ecef: DVec3) -> DVec2 {
        self.plan.of(ecef).truncate()
    }

    /// The numbers of columns and rows of a level's cells.
    fn cells(&self, level: usize) -> (f32, usize, usize) {
        let [west, south, east, north] = self.bounds();
        let cell = CELLS[level];
        (cell, (((east - west) / cell).ceil() as usize).max(1), (((north - south) / cell).ceil() as usize).max(1))
    }

    /// The shapes a level lists for one of its cells.
    pub fn listed(&self, level: usize, column: usize, row: usize) -> Vec<u32> {
        let [west, south, ..] = self.bounds();
        let (cell, ..) = self.cells(level);
        let lo = Vec2::new(west + column as f32 * cell, south + row as f32 * cell);
        (0..self.shapes.len() as u32)
            .filter(|&n| self.shapes[n as usize].levels >> level & 1 == 1 && self.shapes[n as usize].near(lo, lo + cell, REACHES[level] / 2.0))
            .collect()
    }

    pub fn packed(&self) -> Packed {
        let bounds = self.bounds();
        let [west, south, ..] = bounds;
        let mut words = vec![self.shapes.len() as u32, LEVELS as u32, 0, 0];
        words.extend(bounds.map(f32::to_bits));
        let table = words.len();
        words.resize(table + LEVEL_WORDS * LEVELS, 0);
        for level in 0..LEVELS {
            let (cell, columns, rows) = self.cells(level);
            // Each shape into the cells its box touches, then the exact test.
            let mut lists: Vec<Vec<u32>> = vec![Vec::new(); columns * rows];
            for (n, shape) in self.shapes.iter().enumerate().filter(|(_, shape)| shape.levels >> level & 1 == 1) {
                let (min, max) = shape.corners.iter().fold((Vec2::MAX, Vec2::MIN), |(min, max), c| (min.min(*c), max.max(*c)));
                let margin = REACHES[level] / 2.0;
                let span = |lo: f32, hi: f32, origin: f32, count: usize| {
                    let first = (((lo - margin - origin) / cell).floor().max(0.0) as usize).min(count - 1);
                    let last = (((hi + margin - origin) / cell).floor().max(0.0) as usize).min(count - 1);
                    first..=last
                };
                for row in span(min.y, max.y, south, rows) {
                    for column in span(min.x, max.x, west, columns) {
                        let lo = Vec2::new(west + column as f32 * cell, south + row as f32 * cell);
                        if shape.near(lo, lo + cell, margin) {
                            lists[row * columns + column].push(n as u32);
                        }
                    }
                }
            }
            let cells_at = words.len();
            let mut start = 0;
            for list in &lists {
                words.push(start);
                start += list.len() as u32;
            }
            words.push(start);
            let lists_at = words.len();
            words.extend(lists.iter().flatten());
            words[table + LEVEL_WORDS * level..table + LEVEL_WORDS * (level + 1)].copy_from_slice(&[cell.to_bits(), columns as u32, rows as u32, cells_at as u32, lists_at as u32, REACHES[level].to_bits()]);
        }
        words[3] = words.len() as u32;
        let above: Vec<u32> = (0..self.shapes.len() as u32).filter(|&n| self.shapes[n as usize].levels >> LEVELS & 1 == 1).collect();
        words.push(above.len() as u32);
        words.extend(above);
        words[2] = words.len() as u32;
        for shape in &self.shapes {
            words.extend(shape.corners.iter().flat_map(|c| [c.x.to_bits(), c.y.to_bits()]));
            words.push(shape.kind as u32 | (shape.soft as u32) << 8);
        }
        Packed { words, bounds }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for axis in [self.plan.origin, self.plan.east, self.plan.north, self.plan.up] {
            body.extend(axis.iter().flat_map(|c| c.to_le_bytes()));
        }
        body.extend((self.shapes.len() as u32).to_le_bytes());
        for shape in &self.shapes {
            body.extend(shape.corners.iter().flat_map(|c| [c.x.to_le_bytes(), c.y.to_le_bytes()]).flatten());
            body.extend([shape.kind, shape.soft, shape.levels]);
        }
        let mut out = MAGIC.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Sheet, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a sheet of paint: it does not begin PNT1".into());
        }
        let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], length).map_err(|e| format!("inflating: {e}"))?;
        if body.len() != length || length < 100 {
            return Err(format!("{} bytes inflated, {length} promised", body.len()));
        }
        let f64_at = |at: usize| f64::from_le_bytes(body[at..at + 8].try_into().unwrap());
        let axis = |n: usize| [f64_at(n * 24), f64_at(n * 24 + 8), f64_at(n * 24 + 16)];
        let plan = Plan { origin: axis(0), east: axis(1), north: axis(2), up: axis(3) };
        let count = u32::from_le_bytes(body[96..100].try_into().unwrap()) as usize;
        if body.len() != 100 + 35 * count {
            return Err(format!("{count} shapes do not fill {} bytes", body.len() - 100));
        }
        let shapes = body[100..]
            .chunks(35)
            .map(|chunk| {
                let f = |n: usize| f32::from_le_bytes(chunk[4 * n..4 * n + 4].try_into().unwrap());
                let shape = Shape { corners: [0, 1, 2, 3].map(|n| Vec2::new(f(2 * n), f(2 * n + 1))), kind: chunk[32], soft: chunk[33], levels: chunk[34] };
                if shape.kind >= kind::COUNT {
                    return Err(format!("kind {}: there are {}", shape.kind, kind::COUNT));
                }
                Ok(shape)
            })
            .collect::<Result<_, String>>()?;
        Ok(Sheet { plan, shapes })
    }
}

impl Packed {
    /// The shapes listed where the shader looks for a sample at `p`
    /// that reaches `reach` metres over the ground, the lengths of its
    /// two sides together: no shape more than half that from `p`
    /// covers any of it.
    pub fn listed(&self, p: Vec2, reach: f32) -> &[u32] {
        let w = &self.words;
        let [west, south, east, north] = self.bounds;
        if p.x < west || p.y < south || p.x >= east || p.y >= north {
            return &[];
        }
        for level in 0..w[1] as usize {
            let t = 8 + LEVEL_WORDS * level;
            let cell = f32::from_bits(w[t]);
            if reach > f32::from_bits(w[t + 5]) {
                continue;
            }
            let (columns, rows) = (w[t + 1] as usize, w[t + 2] as usize);
            let column = (((p.x - west) / cell) as usize).min(columns - 1);
            let row = (((p.y - south) / cell) as usize).min(rows - 1);
            let at = w[t + 3] as usize + row * columns + column;
            let lists = w[t + 4] as usize;
            return &w[lists + w[at] as usize..lists + w[at + 1] as usize];
        }
        let all = w[3] as usize;
        &w[all + 1..all + 1 + w[all] as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::Geodetic;

    fn sheet() -> Sheet {
        let v = Vec2::new;
        // A square of asphalt 40 m across as two triangles, with a
        // white stripe 0.3 m wide across it and a yellow one beside.
        let (a, b, c, d) = (v(0.0, 0.0), v(40.0, 0.0), v(40.0, 40.0), v(0.0, 40.0));
        Sheet {
            plan: Plan::at(Geodetic::from_degrees(37.46, -122.11, 0.0)),
            shapes: vec![
                Shape { levels: 0b00111, ..Shape::triangle([a, b, c], kind::ASPHALT, [true, true, false]) },
                Shape { levels: 0b00111, ..Shape::triangle([a, c, d], kind::ASPHALT, [false, true, true]) },
                Shape::quad([v(5.0, 19.85), v(35.0, 19.85), v(35.0, 20.15), v(5.0, 20.15)], kind::WHITE),
                Shape::quad([v(300.0, 0.0), v(310.0, 0.0), v(310.0, 0.5), v(300.0, 0.5)], kind::YELLOW),
                // The square again as one shape, for the two coarsest
                // lists alone.
                Shape { levels: 0b11000, ..Shape::quad([a, b, c, d], kind::CONCRETE) },
            ],
        }
    }

    #[test]
    fn the_file_round_trips() {
        let sheet = sheet();
        let bytes = sheet.encode();
        assert_eq!(Sheet::decode(&bytes).unwrap(), sheet);
        assert!(Sheet::decode(&bytes[..bytes.len() - 2]).is_err());
        assert!(Sheet::decode(b"LMK1\0\0\0\0").is_err());
    }

    #[test]
    fn a_seam_belongs_to_one_triangle() {
        let sheet = sheet();
        // Along the seam and either side of it, every point is in
        // exactly one of the two triangles.
        for n in 1..390 {
            let t = n as f32 * 0.1;
            for off in [0.0, 1e-6, -1e-6, 0.3] {
                let p = Vec2::new(t + off, t);
                let holding = sheet.shapes[..2].iter().filter(|s| s.contains(p)).count();
                assert_eq!(holding, 1, "{p}");
                let cover: f32 = sheet.shapes[..2].iter().map(|s| s.cover(p, Vec2::X * 0.01, Vec2::Y * 0.01)).sum();
                assert!((cover - 1.0).abs() < 1e-6, "{p}: {cover}");
            }
        }
        assert_eq!(sheet.at(DVec2::new(20.0, 20.0)), Some(kind::WHITE));
        assert_eq!(sheet.paved(DVec2::new(20.0, 20.0)), Some(kind::ASPHALT));
        assert_eq!(sheet.at(DVec2::new(20.0, 25.0)), Some(kind::ASPHALT));
        assert_eq!(sheet.at(DVec2::new(50.0, 25.0)), None);
    }

    #[test]
    fn a_stripe_covers_what_it_covers_of_a_pixel() {
        let stripe = sheet().shapes[2];
        let cover = |y: f32, pixel: f32| stripe.cover(Vec2::new(20.0, y), Vec2::X * pixel, Vec2::Y * pixel);
        // Sharp close up; a tenth as bright when a pixel is ten widths.
        assert_eq!(cover(20.0, 0.01), 1.0);
        assert_eq!(cover(20.5, 0.01), 0.0);
        assert!((cover(20.0, 3.0) - 0.1).abs() < 1e-5);
        assert!((cover(21.0, 3.0) - 0.1).abs() < 1e-5);
        assert_eq!(cover(22.0, 3.0), 0.0);
        // Summed over the pixels across it, its width whatever their size.
        for pixel in [0.07f32, 0.3, 1.1, 4.0] {
            let sum: f32 = (-100..100).map(|n| cover(20.0 + (n as f32 + 0.37) * pixel, pixel) * pixel).sum();
            assert!((sum - 0.3).abs() < 1e-3, "{pixel}: {sum}");
        }
    }

    #[test]
    fn every_level_lists_what_a_pixel_touches() {
        let sheet = sheet();
        let packed = sheet.packed();
        assert_eq!(packed.words[0], 5);
        for (reach, at) in [(0.5f32, Vec2::new(20.0, 20.0)), (1.9, Vec2::new(3.9, 20.0)), (7.0, Vec2::new(36.0, 23.0)), (30.0, Vec2::new(250.0, 10.0)), (500.0, Vec2::new(100.0, 30.0))] {
            let listed = packed.listed(at, reach);
            let level = (0..LEVELS).find(|&l| reach <= REACHES[l]).unwrap_or(LEVELS);
            for (n, shape) in sheet.shapes.iter().enumerate() {
                // Whatever of its level is within half the pixel's
                // reach is listed.
                let touches = shape.levels >> level & 1 == 1 && shape.near(at, at, reach / 2.0);
                assert!(!touches || listed.contains(&(n as u32)), "shape {n} at {at} with reach {reach}: {listed:?}");
            }
        }
        // Close up, far from the stripes, only the pavement.
        assert_eq!(packed.listed(Vec2::new(30.0, 5.0), 0.1), [0]);
        // From far away the square is the one shape made for that.
        assert_eq!(packed.listed(Vec2::new(30.0, 5.0), 100.0), [2, 4]);
        assert_eq!(sheet.paved(DVec2::new(30.0, 5.0)), Some(kind::ASPHALT));
        assert_eq!((tolerance(0), tolerance(1), tolerance(2), tolerance(4)), (0.0, 0.0, 1.0, 16.0));
        assert!(packed.listed(Vec2::new(100.0, 30.0), 0.1).is_empty());
        assert!(packed.listed(Vec2::new(-1.0, 30.0), 0.1).is_empty());
        // The packed lists are the ones `listed` gives.
        let t = 8;
        let (columns, cells, lists) = (packed.words[t + 1] as usize, packed.words[t + 3] as usize, packed.words[t + 4] as usize);
        for (column, row) in [(0, 0), (5, 5), (9, 4), (76, 0)] {
            let at = cells + row * columns + column;
            assert_eq!(packed.words[lists + packed.words[at] as usize..lists + packed.words[at + 1] as usize], sheet.listed(0, column, row));
        }
    }
}
