//! What the tall buildings towards the sun hide from the finest shadow maps.
//!
//! With a low sun a street lies in the shadow of many buildings, one behind
//! the other. Each covers much of the map of the 25 m about the camera, and
//! the GPU takes as long to refuse a hidden one as to draw it. A building all
//! in front of a cascade's cube is drawn at the face of the cube
//! (landmark_shadow.wgsl), so nothing behind it changes the map. The largest
//! of them mark here which cells of a grid over the map they cover whole, and
//! the other tall buildings with nothing outside these cells are left out.
//! The map comes out the same.

use glam::{Mat4, Vec2, Vec3};
use std::ops::Range;

/// The cells of the grid each way, over the part of the map that is read
/// (`shadow::read`): a bit each of a row's word. Chosen.
const CELLS: usize = 64;

/// How far inside a building's outline a cell has to be, texels, and how far
/// outside its own bounds it may be drawn: the GPU's rounding, and a thin part
/// that is widened to a texel (`widened`, parts.wgsl).
const INSIDE: f32 = 0.25;
const OUTSIDE: f32 = 2.0;

/// The cascades whose buildings are told apart (`open`), and those in which
/// the hidden ones are left out: in the second they are 2 % of the triangles
/// in the centre of San Francisco, for 0.07 ms of the Steam Deck's CPU.
pub const OPEN_CASCADES: usize = 2;
pub const COVERED_CASCADES: usize = 1;

/// The most buildings that cover, the largest first, and the least share of
/// the part read that one takes up. Chosen: one more hides little more.
const MOST: usize = 24;
const LEAST_SHARE: f32 = 0.01;

/// The share of the part read under which a building is drawn with those about
/// it, hidden or not: a range of its own costs more. Chosen.
const SMALL: f32 = 0.002;

/// From this height, m, a building is tried: houses hide little of each
/// other. Chosen.
pub const TALL: f32 = 15.0;

/// A tall building of a tile, from the tile's origin, m.
#[derive(Clone, Debug)]
pub struct Tall {
    /// Its number among the mesh's parts.
    pub part: u32,
    /// The box about it (`building::mesh::Shape`): its middle and its half
    /// sides.
    pub centre: Vec3,
    pub half: [Vec3; 3],
    /// Where it hides all that is behind it: a convex outline, and how far up
    /// from it its walls stand on every side. An empty outline where it has no
    /// such shape.
    pub outline: Vec<Vec3>,
    pub rise: Vec3,
}

/// A direction or a place from the camera in the texels of a cascade's map
/// `size` texels square, its rows down, and its depth.
#[derive(Clone, Copy)]
pub struct Map {
    light: Mat4,
    size: f32,
    /// The depth of a metre along the sunlight.
    deep: f32,
}

impl Map {
    pub fn new(light: Mat4, size: u32) -> Map {
        Map { light, size: size as f32, deep: light.row(2).truncate().length() }
    }

    fn along(&self, v: Vec3) -> Vec3 {
        self.light.transform_vector3(v) * Vec3::new(0.5 * self.size, -0.5 * self.size, 1.0)
    }

    fn at(&self, p: Vec3) -> Vec3 {
        self.light.transform_point3(p) * Vec3::new(0.5 * self.size, -0.5 * self.size, 1.0) + Vec3::new(0.5 * self.size, 0.5 * self.size, 0.0)
    }
}

/// Where a tall building is on a map: the bounds of its shadow, texels, and
/// whether all of it is in front of the cube.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub low: Vec2,
    pub high: Vec2,
    pub in_front: bool,
}

impl Tall {
    /// `offset`: its tile's origin from the camera.
    pub fn place(&self, map: &Map, offset: Vec3) -> Place {
        let at = map.at(offset + self.centre);
        let reach = self.half.iter().fold(Vec3::ZERO, |sum, half| sum + map.along(*half).abs());
        Place { low: at.truncate() - reach.truncate(), high: at.truncate() + reach.truncate(), in_front: at.z + reach.z <= 0.0 }
    }
}

/// The cells of the part read of a map that are covered.
#[derive(Clone, Debug)]
pub struct Covers {
    /// The first corner of the part read and a cell's sides, texels.
    first: Vec2,
    cell: Vec2,
    rows: [u64; CELLS],
}

impl Covers {
    /// `read`: `shadow::read`.
    pub fn new([x, y, width, height]: [u32; 4]) -> Covers {
        Covers { first: Vec2::new(x as f32, y as f32), cell: Vec2::new(width as f32, height as f32) / CELLS as f32, rows: [0; CELLS] }
    }

    /// The share of the part read that a place's bounds take up.
    pub fn share(&self, place: &Place) -> f32 {
        let within = |p: Vec2| ((p - self.first) / (self.cell * CELLS as f32)).clamp(Vec2::ZERO, Vec2::ONE);
        let across = within(place.high) - within(place.low);
        across.x * across.y
    }

    /// Whether every cell is covered.
    pub fn full(&self) -> bool {
        self.rows.iter().all(|&row| row == u64::MAX)
    }

    /// Whether nothing of what is drawn within the bounds can be read or seen.
    pub fn hide(&self, place: &Place) -> bool {
        let low = ((place.low - OUTSIDE - self.first) / self.cell).floor().max(Vec2::ZERO);
        let high = ((place.high + OUTSIDE - self.first) / self.cell).ceil().min(Vec2::splat(CELLS as f32));
        if low.x >= high.x || low.y >= high.y {
            return true;
        }
        let columns = columns(low.x as usize, high.x as usize);
        self.rows[low.y as usize..high.y as usize].iter().all(|row| row & columns == columns)
    }

    /// Marks the cells that a tall building in front of the cube covers, and
    /// says whether any was not covered before. From the sun the walls over a
    /// convex outline are the outline swept along the way up: the half planes
    /// along each of its sides, and the two along the way up.
    pub fn cover(&mut self, tall: &Tall, place: &Place, map: &Map, offset: Vec3) -> bool {
        let outline: Vec<Vec2> = tall.outline.iter().map(|&p| map.at(offset + p).truncate()).collect();
        // With the sun under its floor, which it lacks, it is open.
        if outline.len() < 3 || map.along(tall.rise).z >= 0.0 {
            return false;
        }
        let up = map.along(tall.rise).truncate();
        let sides = outline.iter().zip(outline.iter().cycle().skip(1)).map(|(a, b)| *b - *a).chain([up]);
        let planes: Vec<(Vec2, f32)> = sides
            .filter_map(|side| side.perp().try_normalize())
            .flat_map(|normal| [normal, -normal])
            .map(|normal| (normal, outline.iter().map(|p| normal.dot(*p)).fold(f32::NEG_INFINITY, f32::max) + normal.dot(up).max(0.0) - INSIDE))
            .collect();
        let mut more = false;
        let [top, bottom] = [place.low.y, place.high.y].map(|y| ((y - self.first.y) / self.cell.y).clamp(0.0, CELLS as f32) as usize);
        for (n, row) in self.rows.iter_mut().enumerate().take(bottom).skip(top) {
            let (top, bottom) = (self.first.y + n as f32 * self.cell.y, self.first.y + (n + 1) as f32 * self.cell.y);
            let (left, right) = planes.iter().fold((f32::NEG_INFINITY, f32::INFINITY), |(left, right), (normal, most)| {
                let rest = most - (normal.y * top).max(normal.y * bottom);
                if normal.x > 1e-6 {
                    (left, right.min(rest / normal.x))
                } else if normal.x < -1e-6 {
                    (left.max(rest / normal.x), right)
                } else if rest < 0.0 {
                    (f32::INFINITY, right)
                } else {
                    (left, right)
                }
            });
            let first = ((left - self.first.x) / self.cell.x).ceil().clamp(0.0, CELLS as f32);
            let end = ((right - self.first.x) / self.cell.x).floor().clamp(0.0, CELLS as f32);
            if first < end {
                let columns = columns(first as usize, end as usize);
                more |= columns & !*row != 0;
                *row |= columns;
            }
        }
        more
    }
}

/// A cell of buildings that casts into a map: its tile's origin from the
/// camera, where the tile's indices begin, a sphere about it from the tile's
/// origin, the vertical there, its tall buildings, and the ranges of its
/// indices that are drawn, those of parts wider than a texel before the others.
pub struct Casting<'a> {
    pub offset: Vec3,
    pub tile: u32,
    pub centre: Vec3,
    pub radius: f32,
    pub up: Vec3,
    pub tall: &'a [(Range<u32>, Tall)],
    pub ranges: [Range<u32>; 2],
}

/// What of the buildings changes a map, by how it is drawn: the ranges of
/// those all in front of the cube, by the faces towards the sun alone; of the
/// others; and of those with parts thinner than a texel. At the face of the
/// cube the faces behind add nothing. Inside it they do: a wall that the
/// sunlight grazes is pushed back from the sun a long way
/// (`wgpu::DepthBiasState`), and the wall behind it is what shades.
pub type Open = [Vec<Range<u32>>; 3];

/// What of `cells` changes the part `read` of a map, and whether it covers it
/// all: then nothing else drawn into it changes it. None where all is to be
/// drawn as it is. `covered`: whether the hidden ones are looked for.
pub fn open(cells: &[Casting], map: &Map, read: [u32; 4], covered: bool) -> (Option<Open>, bool) {
    let mut covers = Covers::new(read);
    // A building has no floor: with the sun under it, it is open.
    let front: Vec<bool> = cells.iter().map(|cell| map.along(cell.up).z < 0.0 && map.at(cell.offset + cell.centre).z + cell.radius * map.deep <= 0.0).collect();
    // Each tall building drawn that is large enough on the map to matter: its
    // cell, its indices, where it is, its share of what is read.
    let places: Vec<(usize, Range<u32>, &Tall, Place, f32)> = cells
        .iter()
        .enumerate()
        .flat_map(|(n, cell)| cell.tall.iter().map(move |(range, tall)| (n, cell.tile + range.start..cell.tile + range.end, tall)))
        .filter(|(n, range, _)| range.end <= cells[*n].ranges[1].end)
        .map(|(n, range, tall)| (n, range, tall, tall.place(map, cells[n].offset)))
        .map(|(n, range, tall, place)| (n, range, tall, place, covers.share(&place)))
        .filter(|(.., share)| *share >= SMALL)
        .collect();
    let whole = |n: usize, range: &Range<u32>| range.end <= cells[n].ranges[0].end;
    let mut largest: Vec<usize> = (0..places.len()).filter(|&i| covered && places[i].3.in_front && places[i].4 >= LEAST_SHARE && !places[i].2.outline.is_empty() && whole(places[i].0, &places[i].1)).collect();
    largest.sort_by(|&a, &b| places[b].4.total_cmp(&places[a].4).then(a.cmp(&b)));
    let mut kept = Vec::new();
    for i in largest {
        let (n, _, tall, place, _) = &places[i];
        if !covers.hide(place) && covers.cover(tall, place, map, cells[*n].offset) {
            kept.push(i);
        }
        if covers.full() {
            return (Some([kept.iter().map(|&i| places[i].1.clone()).collect(), Vec::new(), Vec::new()]), true);
        }
        if kept.len() == MOST {
            break;
        }
    }
    let mut open = Open::default();
    let mut places = places.iter().enumerate().peekable();
    let mut changed = false;
    for (n, cell) in cells.iter().enumerate() {
        let mut add = |range: Range<u32>, front: bool| {
            changed |= front;
            // A building may have parts of both widths.
            let middle = cell.ranges[0].end.clamp(range.start, range.end);
            for (kind, range) in [(usize::from(!front), range.start..middle), (2, middle..range.end)].into_iter().filter(|(_, range)| !range.is_empty()) {
                match open[kind].last_mut().filter(|last| last.end == range.start) {
                    Some(last) => last.end = range.end,
                    None => open[kind].push(range),
                }
            }
        };
        let mut at = cell.ranges[0].start;
        let mut left_out = false;
        while let Some((i, (_, range, tall, place, _))) = places.next_if(|(_, place)| place.0 == n) {
            let hidden = covers.hide(place) && !kept.contains(&i);
            let in_front = place.in_front && map.along(tall.rise).z < 0.0;
            if hidden || in_front != front[n] {
                add(at..range.start, front[n]);
                if !hidden {
                    add(range.clone(), in_front);
                }
                left_out |= hidden;
                at = range.end;
            }
        }
        add(at..cell.ranges[1].end, front[n]);
        changed |= left_out;
    }
    (changed.then_some(open), false)
}

/// The bits from `first` up to `end`.
fn columns(first: usize, end: usize) -> u64 {
    (u64::MAX >> (64 - (end - first))) << first
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    /// A street among towers, up along x: some with six sides, some that are
    /// not convex as far as their tile says.
    fn town() -> Vec<Tall> {
        (0..500u32)
            .map(|n| {
                let any = |stream: u32| noise::xxh32(stream, &[n]) as f32 / 2.0_f32.powi(32);
                let foot = Vec3::new(0.0, (any(0) - 0.5) * 3000.0, (any(1) - 0.5) * 3000.0);
                let (height, half, turn) = (15.0 + 180.0 * any(2).powi(2), Vec2::new(8.0 + 30.0 * any(3), 8.0 + 30.0 * any(4)), Vec2::from_angle(any(5) * 6.3));
                let corners: &[[f32; 2]] = if n % 3 == 0 { &[[1.0, 0.0], [0.5, 1.0], [-0.5, 1.0], [-1.0, 0.0], [-0.5, -1.0], [0.5, -1.0]] } else { &[[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]] };
                let across = |p: Vec2| { let p = turn.rotate(p); Vec3::new(0.0, p.x, p.y) };
                Tall {
                    part: n,
                    centre: foot + Vec3::X * (height - 4.0) / 2.0,
                    half: [across(Vec2::X * half.x), across(Vec2::Y * half.y), Vec3::X * (height + 4.0) / 2.0],
                    outline: if n % 7 == 0 { Vec::new() } else { corners.iter().map(|&c| foot + across(Vec2::from(c) * half)).collect() },
                    rise: Vec3::X * (height - 5.0),
                }
            })
            .collect()
    }

    /// Whether the ray from `from` towards `sun` meets the walls or the roof of
    /// a building: its outline, from 4 m under the ground to its height. One
    /// without an outline stands for its box.
    fn meets(tall: &Tall, from: Vec3, sun: Vec3) -> bool {
        let sides: Vec<Vec3> = if tall.outline.is_empty() { [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]].map(|[a, b]| tall.centre + tall.half[0] * a + tall.half[1] * b).to_vec() } else { tall.outline.clone() };
        let (low, high) = (tall.centre.x - tall.half[2].x, tall.centre.x + tall.half[2].x);
        let mut within = (f32::NEG_INFINITY, f32::INFINITY);
        let mut clip = |at: f32, along: f32| {
            // Inside where at + t along >= 0.
            if along > 0.0 { within.0 = within.0.max(-at / along) } else if along < 0.0 { within.1 = within.1.min(-at / along) } else if at < 0.0 { within = (1.0, 0.0) }
        };
        clip(from.x - low, sun.x);
        clip(high - from.x, -sun.x);
        for (a, b) in sides.iter().zip(sides.iter().cycle().skip(1)) {
            let inward = Vec3::X.cross(b - a) * (tall.centre - a).dot(Vec3::X.cross(b - a)).signum();
            clip((from - a).dot(inward), sun.dot(inward));
        }
        within.0 < within.1
    }

    /// Along the sunlight through each texel looked at, a building left out
    /// has one that is drawn at the face of the cube, and those drawn by their
    /// faces towards the sun are all in front of it.
    #[test]
    fn what_is_left_out_is_behind_what_is_drawn_at_the_face() {
        let (mut left_out, mut in_front, mut fulls) = (0, 0, 0);
        for (elevation, azimuth) in [(1.0f32, 0.3f32), (4.0, 2.0), (9.0, 4.0), (25.0, 5.5), (60.0, 1.0)] {
            let sun = Vec3::new(elevation.to_radians().sin(), elevation.to_radians().cos() * azimuth.cos(), elevation.to_radians().cos() * azimuth.sin());
            let cascades = crate::shadow::cascades_of(DVec3::X * 6.378e6, sun, 2048);
            for (layer, cascade, read) in cascades.iter().take(OPEN_CASCADES).enumerate().flat_map(|(n, c)| [(n, c, [0, 0, 2048, 2048]), (n, c, [300, 700, 900, 613])]) {
                let map = Map::new(cascade.light, 2048);
                let tall: Vec<(Range<u32>, Tall)> = town().into_iter().enumerate().map(|(n, tall)| (36 * (n as u32 % 100)..36 * (n as u32 % 100 + 1), tall)).collect();
                // The camera 2 m above the ground, each cell a tile of its own.
                let offset = Vec3::X * -2.0;
                let cells: Vec<Casting> = tall
                    .chunks(100)
                    .enumerate()
                    .map(|(n, tall)| {
                        let tile = 3600 * n as u32;
                        Casting { offset, tile, centre: Vec3::ZERO, radius: 3000.0, up: Vec3::X, tall, ranges: [tile..tile + 3300, tile + 3300..tile + 3600] }
                    })
                    .collect();
                let (open, full) = open(&cells, &map, read, layer < COVERED_CASCADES);
                // With a high sun nothing may be in front: then all is drawn.
                let Some(open) = open else { continue };
                let drawn = |n: usize| (0..3).find(|&kind| open[kind].iter().any(|r| r.contains(&(36 * n as u32))));
                assert_eq!(open.iter().flatten().map(|r| r.len()).sum::<usize>(), 36 * (0..500).filter(|&n| drawn(n).is_some()).count(), "none in two draws");
                let back = cascade.light.inverse();
                for i in 0..48 * 48 {
                    let texel = Vec2::new(read[0] as f32, read[1] as f32) + (Vec2::new((i % 48) as f32, (i / 48) as f32) + 0.5) / 48.0 * Vec2::new(read[2] as f32, read[3] as f32);
                    let from = back.transform_point3(Vec3::new(texel.x / 1024.0 - 1.0, 1.0 - texel.y / 1024.0, 1.0)) - offset;
                    let met: Vec<usize> = (0..500).filter(|&n| meets(&tall[n].1, from, sun)).collect();
                    let at_face = met.iter().any(|&n| drawn(n) == Some(0));
                    assert!(at_face || (!full && met.iter().all(|&n| drawn(n).is_some())), "{elevation} degrees, {texel}: {met:?}");
                }
                for (n, (_, tall)) in tall.iter().enumerate() {
                    left_out += usize::from(drawn(n).is_none());
                    if drawn(n) == Some(0) {
                        in_front += 1;
                        for k in 0..8 {
                            let at = tall.centre + (0..3).map(|a| tall.half[a] * if k >> a & 1 == 0 { -1.0 } else { 1.0 }).sum::<Vec3>();
                            assert!(cascade.light.transform_point3(offset + at).z <= 1e-5);
                        }
                    }
                }
                fulls += usize::from(full);
            }
        }
        assert!(left_out > 100 && in_front > 100 && fulls > 0, "{left_out} {in_front} {fulls}");
    }
}
