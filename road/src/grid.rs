//! A tile of roads as the terrain's shader reads it: one table of
//! 32-bit words (`render/shaders/roads.wgsl` is the reader, and
//! `sample` here its twin for tests).
//!
//! # Coordinates
//!
//! The shader knows where a fragment is in the tile as two numbers from
//! 0 to 256, east and north: the terrain grid's own coordinates, a unit
//! being the distance between two of a tile's samples. Segments are in
//! the same units. A unit is `spacing` metres north to south, and the
//! table's reaches are multiples of it.
//!
//! # The table
//!
//! | words          | content                                              |
//! |----------------|------------------------------------------------------|
//! | 0              | `n`: cells along a side of the grid; 0 for no roads  |
//! | 1              | where the cells begin                                |
//! | 2              | where the references begin                           |
//! | 3              | where the segments begin                             |
//! | 4              | where the far field begins                           |
//! | 5              | the number of segments                               |
//! | 6, 7           | zero                                                 |
//! | `n * n`        | a cell each, rows from the south: the index of its first reference, times 256, plus how many it has |
//! | ...            | references: the index of a segment each              |
//! | 8 each         | segments                                             |
//! | 2 each         | the far field: `FAR` by `FAR` cells, then half as many a side, down to one |
//!
//! A segment:
//!
//! | word | content                                                      |
//! |------|--------------------------------------------------------------|
//! | 0, 1 | its beginning, east and north, as f32                        |
//! | 2, 3 | its end                                                      |
//! | 4    | half its paved width, m, f32                                 |
//! | 5    | the distance along its way at its beginning, m, f32          |
//! | 6    | bits 0-3 surface, 4-7 lanes, 8 one way, 9-11 style, 12-15 how many levels above the tile's its `min_level` is, 16-19 its class's rank, 20-25 and 26-31 its shoulders left and right in units of 0.2 m |
//! | 7    | its chain                                                    |
//!
//! A cell lists every segment whose pavement comes within `REACH`
//! samples of it, so a fragment in the cell finds there every road
//! that can cover any of a pixel up to twice that across.
//!
//! # The far field
//!
//! Towards the horizon a pixel is much longer on the ground than it is
//! wide, and spans more road than any list of segments should be
//! walked for. There the shader stops asking which segments cover the
//! pixel and asks how much of the ground is road: the share of each
//! cell of a grid `FAR` to a side that is paved, and the same for the
//! cells of every coarser grid down to one cell for the tile, between
//! which it reads as a texture's levels are read. A cell is two words,
//! eight shares of 0 to 255: for each of four groups of fading
//! (`min_level` 0, 1, 2 and 3 or more levels above the tile's), the
//! share that is dark pavement (asphalt) in the first word and the
//! share that is light (concrete, gravel, ballast) in the second.

use crate::class::Surface;
use crate::tile::{RoadTile, UNITS};

/// Units of the shader's coordinates along a tile's side: the terrain
/// grid's cells.
pub const SIDE: f32 = 256.0;

/// How far beyond its own edges a cell lists segments, in samples: a
/// pixel up to twice this across finds all its roads.
pub const REACH: f32 = 2.0;

/// Cells along a side of the far field's finest grid.
pub const FAR: usize = 64;

/// Words to a segment.
pub const SEGMENT_WORDS: usize = 8;

const HEADER: usize = 8;

/// The most cells along a side, and the most segments a cell may list
/// before a finer grid is tried.
const FINEST: usize = 128;
const CROWDED: usize = 24;

/// The table for a tile with no roads: what the shader reads where
/// there is no tile.
pub fn empty() -> Vec<u32> {
    vec![0; HEADER]
}

/// A tile's table.
pub struct Table {
    pub words: Vec<u32>,
    /// Segments left out of a cell's list because it was full: 255 is
    /// the most a cell holds. None in any tile built so far.
    pub dropped: usize,
}

struct Segment {
    a: [f32; 2],
    b: [f32; 2],
    half_width: f32,
    start: f32,
    attributes: u32,
    chain: u32,
    /// Fading group, and whether its surface is a light one.
    group: usize,
    light: bool,
}

/// Metres to a unit of the shader's coordinates at the tile's middle:
/// east, north.
pub fn metres(tile: &RoadTile) -> [f32; 2] {
    let lat = tile.id.south() + tile.id.size() / 2.0;
    tile.metres(lat).map(|m| (m * UNITS as f64 / SIDE as f64) as f32)
}

fn segments(tile: &RoadTile) -> Vec<Segment> {
    let scale = SIDE / UNITS as f32;
    let metres = metres(tile);
    let mut out = Vec::new();
    for line in &tile.lines {
        let above = tile.id.level.saturating_sub(line.min_level).min(15) as u32;
        let shoulder = |m: f32| ((m * 5.0).round() as u32).min(63);
        let attributes = line.surface as u32
            | (line.lanes.min(15) as u32) << 4
            | (line.one_way as u32) << 8
            | (line.style as u32 & 7) << 9
            | above << 12
            | (line.class.rank() & 15) << 16
            | shoulder(line.shoulders[0]) << 20
            | shoulder(line.shoulders[1]) << 26;
        let mut start = line.start;
        for pair in line.points.windows(2) {
            let a = [pair[0][0] as f32 * scale, pair[0][1] as f32 * scale];
            let b = [pair[1][0] as f32 * scale, pair[1][1] as f32 * scale];
            let length = ((b[0] - a[0]) * metres[0]).hypot((b[1] - a[1]) * metres[1]);
            if length > 0.0 {
                out.push(Segment {
                    a,
                    b,
                    half_width: line.width / 2.0,
                    start,
                    attributes,
                    chain: line.chain,
                    group: (above as usize).min(3),
                    light: line.surface != Surface::Asphalt,
                });
            }
            start += length;
        }
    }
    out
}

/// The distance from a point to a segment, both in metres.
fn distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (d, e) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let along = ((d[0] * e[0] + d[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
    (d[0] - e[0] * along).hypot(d[1] - e[1] * along)
}

/// For each cell of a grid `n` to a side, the segments within reach.
fn cells(segments: &[Segment], n: usize, metres: [f32; 2]) -> Vec<Vec<u32>> {
    let cell = SIDE / n as f32;
    let mut lists = vec![Vec::new(); n * n];
    // Half a cell's diagonal, m: a segment within reach of any point of
    // a cell is within this much more of its middle. Longitude's metres
    // change across a tile by under 2% anywhere short of 80 degrees.
    let diagonal = 0.5 * (cell * metres[0]).hypot(cell * metres[1]) * 1.02;
    for (index, segment) in segments.iter().enumerate() {
        let reach = segment.half_width + REACH * metres[1];
        let grown = [reach / metres[0] * 1.02, reach / metres[1]];
        let span = |axis: usize| {
            let (low, high) = (segment.a[axis].min(segment.b[axis]) - grown[axis], segment.a[axis].max(segment.b[axis]) + grown[axis]);
            let clamp = |v: f32| (v / cell).floor().clamp(0.0, n as f32 - 1.0) as usize;
            (high >= 0.0 && low <= SIDE).then(|| clamp(low)..=clamp(high))
        };
        let (Some(columns), Some(rows)) = (span(0), span(1)) else { continue };
        let in_metres = |p: [f32; 2]| [p[0] * metres[0], p[1] * metres[1]];
        for row in rows {
            for column in columns.clone() {
                let middle = [(column as f32 + 0.5) * cell, (row as f32 + 0.5) * cell];
                if distance(in_metres(middle), in_metres(segment.a), in_metres(segment.b)) <= reach + diagonal {
                    lists[row * n + column].push(index as u32);
                }
            }
        }
    }
    lists
}

/// The far field: for each level, each cell's eight shares.
fn far_field(segments: &[Segment], metres: [f32; 2]) -> Vec<u32> {
    let cell = SIDE / FAR as f32;
    let area = cell * metres[0] * cell * metres[1];
    let mut level = vec![[0f32; 8]; FAR * FAR];
    for segment in segments {
        let (a, b) = (segment.a, segment.b);
        let length = ((b[0] - a[0]) * metres[0]).hypot((b[1] - a[1]) * metres[1]);
        // A quarter of a cell at a time along the segment.
        let steps = (length / (0.25 * cell * metres[1])).ceil().max(1.0) as usize;
        let paved = length / steps as f32 * 2.0 * segment.half_width / area;
        for step in 0..steps {
            let along = (step as f32 + 0.5) / steps as f32;
            let p = [a[0] + (b[0] - a[0]) * along, a[1] + (b[1] - a[1]) * along];
            if p[0] < 0.0 || p[1] < 0.0 || p[0] >= SIDE || p[1] >= SIDE {
                continue;
            }
            let index = (p[1] / cell) as usize * FAR + (p[0] / cell) as usize;
            level[index][segment.group + 4 * segment.light as usize] += paved;
        }
    }
    let mut words = Vec::new();
    let mut side = FAR;
    loop {
        for shares in &level {
            for half in 0..2 {
                let byte = |n: usize| (shares[half * 4 + n].clamp(0.0, 1.0) * 255.0).round() as u32;
                words.push(byte(0) | byte(1) << 8 | byte(2) << 16 | byte(3) << 24);
            }
        }
        if side == 1 {
            return words;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|n| {
                let (row, column) = (n / half, n % half);
                let mut mean = [0f32; 8];
                for (dr, dc) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let child = level[(2 * row + dr) * side + 2 * column + dc];
                    for (slot, share) in mean.iter_mut().zip(child) {
                        *slot += share.min(1.0) / 4.0;
                    }
                }
                mean
            })
            .collect();
        side = half;
    }
}

/// Builds a tile's table.
pub fn build(tile: &RoadTile) -> Table {
    let metres = metres(tile);
    let segments = segments(tile);
    if segments.is_empty() {
        return Table { words: empty(), dropped: 0 };
    }
    // The coarsest grid whose cells are not crowded.
    let (n, lists) = [32, 64, FINEST]
        .into_iter()
        .map(|n| (n, cells(&segments, n, metres)))
        .find(|(n, lists)| *n == FINEST || lists.iter().all(|list| list.len() <= CROWDED))
        .expect("the finest grid is taken whatever it holds");
    let mut dropped = 0;
    let mut words = vec![0u32; HEADER + n * n];
    let mut references = Vec::new();
    for (slot, mut list) in words[HEADER..].iter_mut().zip(lists) {
        if list.len() > 255 {
            // The widest stay.
            list.sort_by(|a, b| segments[*b as usize].half_width.total_cmp(&segments[*a as usize].half_width));
            dropped += list.len() - 255;
            list.truncate(255);
        }
        *slot = (references.len() as u32) << 8 | list.len() as u32;
        references.extend(list);
    }
    let cells_at = HEADER;
    let references_at = cells_at + n * n;
    let segments_at = references_at + references.len();
    let far_at = segments_at + segments.len() * SEGMENT_WORDS;
    words[..6].copy_from_slice(&[n as u32, cells_at as u32, references_at as u32, segments_at as u32, far_at as u32, segments.len() as u32]);
    words.extend(references);
    for segment in &segments {
        words.extend([
            segment.a[0].to_bits(),
            segment.a[1].to_bits(),
            segment.b[0].to_bits(),
            segment.b[1].to_bits(),
            segment.half_width.to_bits(),
            segment.start.to_bits(),
            segment.attributes,
            segment.chain,
        ]);
    }
    words.extend(far_field(&segments, metres));
    Table { words, dropped }
}

/// What the shader finds at a point of a table, for a pixel with no
/// size: the widest-ranked segment whose pavement holds the point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub half_width: f32,
    /// Metres from the segment's middle, to its right positive.
    pub offset: f32,
    /// Metres along its way.
    pub along: f32,
    pub attributes: u32,
    pub chain: u32,
}

/// Walks a table as the shader does: the cell of `at` (east and north,
/// 0 to `SIDE`), its references, their segments. `metres` is `metres`
/// of the tile.
pub fn sample(words: &[u32], at: [f32; 2], metres: [f32; 2]) -> Option<Hit> {
    let n = words[0] as usize;
    if n == 0 || at[0] < 0.0 || at[1] < 0.0 || at[0] >= SIDE || at[1] >= SIDE {
        return None;
    }
    let cell = SIDE / n as f32;
    let entry = words[words[1] as usize + (at[1] / cell) as usize * n + (at[0] / cell) as usize];
    let (first, count) = ((entry >> 8) as usize, (entry & 255) as usize);
    let mut best: Option<Hit> = None;
    for reference in &words[words[2] as usize + first..][..count] {
        let segment = &words[words[3] as usize + *reference as usize * SEGMENT_WORDS..][..SEGMENT_WORDS];
        let float = |n: usize| f32::from_bits(segment[n]);
        let d = [(at[0] - float(0)) * metres[0], (at[1] - float(1)) * metres[1]];
        let e = [(float(2) - float(0)) * metres[0], (float(3) - float(1)) * metres[1]];
        let length = e[0].hypot(e[1]);
        let along = ((d[0] * e[0] + d[1] * e[1]) / (length * length)).clamp(0.0, 1.0);
        let off = [d[0] - e[0] * along, d[1] - e[1] * along];
        let distance = off[0].hypot(off[1]);
        if distance > float(4) {
            continue;
        }
        let side = if e[0] * d[1] - e[1] * d[0] <= 0.0 { 1.0 } else { -1.0 };
        let hit = Hit { half_width: float(4), offset: side * distance, along: float(5) + along * length, attributes: segment[6], chain: segment[7] };
        let rank = |hit: &Hit| hit.attributes >> 16 & 15;
        if best.is_none_or(|best| rank(&hit) > rank(&best)) {
            best = Some(hit);
        }
    }
    best
}

/// The shares of a far-field cell: `level` 0 is `FAR` cells a side.
pub fn far(words: &[u32], level: usize, column: usize, row: usize) -> [f32; 8] {
    let before: usize = (0..level).map(|l| (FAR >> l) * (FAR >> l)).sum();
    let side = FAR >> level;
    let at = words[4] as usize + 2 * (before + row * side + column);
    std::array::from_fn(|n| (words[at + n / 4] >> (8 * (n % 4)) & 255) as f32 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class::Class;
    use crate::tile::tests::{line, tile};

    #[test]
    fn a_tile_without_roads_is_a_header() {
        let table = build(&tile(Vec::new()));
        assert_eq!(table.words, empty());
        assert_eq!(sample(&table.words, [10.0, 10.0], [9.5, 9.5]), None);
    }

    /// A street 10 m wide across the tile from west to east at a third
    /// of the way up, and a motorway carriageway of 20 m crossing it.
    fn crossing() -> RoadTile {
        let mut motorway = line(Class::Motorway, 20.0, &[[4000, -200], [4000, 5000], [5000, 17000]]);
        motorway.chain = 9;
        motorway.min_level = 7;
        motorway.start = 100.0;
        tile(vec![line(Class::Street, 10.0, &[[-100, 5461], [9000, 5461], [16500, 5461]]), motorway])
    }

    #[test]
    fn the_table_holds_what_the_lines_say() {
        let tile = crossing();
        let metres = metres(&tile);
        let table = build(&tile);
        assert_eq!(table.dropped, 0);
        assert_eq!(table.words[5], 4, "segments");
        let unit = |lattice: f32| lattice * SIDE / UNITS as f32;
        // On the street, 3 m north of its middle: to the left of a way
        // running east.
        let on_street = sample(&table.words, [unit(12000.0), unit(5461.0) + 3.0 / metres[1]], metres).unwrap();
        assert_eq!((on_street.half_width, on_street.chain), (5.0, 7));
        assert!((on_street.offset + 3.0).abs() < 0.01, "{}", on_street.offset);
        assert!((on_street.along - 12100.0 / 16384.0 * 256.0 * metres[0]).abs() < 0.5);
        // Off it.
        assert_eq!(sample(&table.words, [unit(12000.0), unit(5461.0) + 6.0 / metres[1]], metres), None);
        // Where they cross, the motorway is on top, and its distance
        // along runs on from where the line began.
        let crossed = sample(&table.words, [unit(4000.0), unit(5461.0)], metres).unwrap();
        assert_eq!(crossed.chain, 9);
        assert!(crossed.along > 100.0 + 5000.0 / 16384.0 * 256.0 * metres[1]);
        // East of a way running north is its right.
        let right = sample(&table.words, [unit(4000.0) + 4.0 / metres[0], unit(2000.0)], metres).unwrap();
        assert!((right.offset - 4.0).abs() < 0.01, "{}", right.offset);
    }

    #[test]
    fn every_cell_lists_what_is_within_reach_of_it() {
        // Brute force against the lists: at points all over the tile,
        // the table finds a road exactly where the lines put one.
        let tile = crossing();
        let metres = metres(&tile);
        let table = build(&tile);
        let mut on = 0;
        for j in 0..200 {
            for i in 0..200 {
                let at = [(i as f32 + 0.37) * SIDE / 200.0, (j as f32 + 0.61) * SIDE / 200.0];
                let step = crate::tile::step(tile.id.level);
                let (lat, lon) = (tile.id.south() + (at[1] / SIDE * UNITS as f32) as f64 * step, tile.id.west() + (at[0] / SIDE * UNITS as f32) as f64 * step);
                // Clear of the edge of the pavement, where the table's
                // one scale for the whole tile and the lines' own differ.
                let inside = !tile.near(lat, lon, -0.05).is_empty();
                let outside = tile.near(lat, lon, 0.05).is_empty();
                let hit = sample(&table.words, at, metres).is_some();
                assert!(!(inside && !hit) && !(outside && hit), "{at:?}");
                on += hit as usize;
            }
        }
        assert!(on > 300, "{on}");
    }

    #[test]
    fn the_far_field_holds_the_paved_share_of_the_tile() {
        let tile = crossing();
        let metres = metres(&tile);
        let table = build(&tile);
        // The whole tile, in the coarsest level's one cell: a street of
        // 10 m in the last group to fade (it is two levels below its
        // coarsest), a carriageway of 20 m in the first.
        let whole = far(&table.words, 6, 0, 0);
        let side = [SIDE * metres[0], SIDE * metres[1]];
        let street = 10.0 * side[0] / (side[0] * side[1]);
        assert!((whole[2] - street).abs() < 0.15 * street, "{whole:?} {street}");
        assert!(whole[3] > 1.5 * whole[2] && whole[0] == 0.0 && whole[4..] == [0.0; 4], "{whole:?}");
        // A fine cell on the street is paved over a quarter of it.
        let cell = far(&table.words, 0, 40, 21);
        assert!((cell[2] - 10.0 / (4.0 * metres[1])).abs() < 0.08, "{cell:?}");
    }
}
