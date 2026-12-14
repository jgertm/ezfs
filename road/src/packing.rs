//! The on-disk shader table, from version 5 of a tile on (version 6
//! has no areas, sides or marks; version 7 adds the routes' segments).
//! Its first 16 words are the
//! shader header, little endian. The header already gives every section
//! boundary. Within each section, store one field for every record before
//! the next field. A byte mask precedes each column, low bit first: the
//! corresponding little-endian byte plane follows only when nonzero
//! somewhere in the column. Empty sections have no columns on disk.
//! DEFLATE compresses this stream. GPU record order and word values are
//! restored here before upload; the road geometry stream is independent.
//!
//! In the routes' segments, word 1 (where a segment begins on its route)
//! is stored less where the record before says the next begins: its
//! own word 1 plus 256 times its word 2. Along a line that is zero.

use crate::grid;

const HEADER: usize = 16;
/// At most one extra byte per column of all six sections combined.
pub const OVERHEAD: usize = grid::CELL_WORDS + 1 + grid::SEGMENT_WORDS + grid::ROUTE_WORDS + 3 + 1;

fn sections(header: &[u32], length: usize) -> Option<[(usize, usize); 6]> {
    let glow = header[grid::GLOW_WORD] as usize;
    let end = if glow == 0 { length } else { glow };
    // The routes' segments, between the segments and the far field.
    let routes = match header[grid::ROUTES_WORD] as usize {
        0 => header[4] as usize,
        at => at,
    };
    let sections = match header[0] {
        0 if end == HEADER => [(HEADER, 1), (HEADER, 1), (HEADER, 1), (HEADER, 1), (HEADER, 1), (length, 1)],
        1 if header[1] as usize == HEADER => [
            (header[2] as usize, grid::CELL_WORDS),
            (header[3] as usize, 1),
            (routes, grid::SEGMENT_WORDS),
            (header[4] as usize, grid::ROUTE_WORDS),
            (end, 3),
            (length, 1),
        ],
        _ => return None,
    };
    let mut start = HEADER;
    for (end, fields) in sections {
        if end > length || end < start || (end - start) % fields != 0 {
            return None;
        }
        start = end;
    }
    Some(sections)
}

/// Where the route's segment before `record` says it begins.
fn predicted(before: &[u32]) -> u32 {
    before[1].wrapping_add(before[2].wrapping_mul(256))
}

pub fn pack(words: &[u32]) -> Vec<u8> {
    let mut words = words.to_vec();
    if let Some(routes) = route_section(&words) {
        for at in routes.rev().skip(1) {
            let next = at + grid::ROUTE_WORDS;
            words[next + 1] = words[next + 1].wrapping_sub(predicted(&words[at..at + grid::ROUTE_WORDS]));
        }
    }
    let words = &words[..];
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for &word in &words[..HEADER] {
        bytes.extend(word.to_le_bytes());
    }
    let mut start = HEADER;
    for (end, fields) in sections(words, words.len()).expect("the built shader table's sections") {
        let records = &words[start..end];
        start = end;
        if records.is_empty() { continue; }
        for field in 0..fields {
            let column = || records[field..].iter().step_by(fields).copied();
            let present = column().fold(0, |all, word| all | word).to_le_bytes();
            let mask = present.iter().enumerate().fold(0u8, |mask, (p, &b)| mask | (u8::from(b != 0) << p));
            bytes.push(mask);
            for p in 0..4 {
                if mask & (1 << p) != 0 {
                    bytes.extend(column().map(|word| (word >> (8 * p)) as u8));
                }
            }
        }
    }
    bytes
}

pub fn unpack(bytes: &[u8], length: usize) -> Option<Vec<u32>> {
    if length < HEADER { return None; }
    let (header, mut rest) = bytes.split_at_checked(HEADER * 4)?;
    let mut words = vec![0; length];
    for (word, four) in words.iter_mut().zip(header.chunks_exact(4)) {
        *word = u32::from_le_bytes(four.try_into().ok()?);
    }
    let mut start = HEADER;
    for (end, fields) in sections(&words, length)? {
        let records = &mut words[start..end];
        start = end;
        if records.is_empty() { continue; }
        let count = records.len() / fields;
        for field in 0..fields {
            let (&mask, after) = rest.split_first()?;
            if mask > 15 { return None; }
            rest = after;
            for p in 0..4 {
                if mask & (1 << p) != 0 {
                    let (plane, after) = rest.split_at_checked(count)?;
                    rest = after;
                    for (word, byte) in records[field..].iter_mut().step_by(fields).zip(plane) {
                        *word |= u32::from(*byte) << (8 * p);
                    }
                }
            }
        }
    }
    if !rest.is_empty() {
        return None;
    }
    if let Some(routes) = route_section(&words) {
        for at in routes.skip(1) {
            let before = at - grid::ROUTE_WORDS;
            words[at + 1] = words[at + 1].wrapping_add(predicted(&words[before..at]));
        }
    }
    Some(words)
}

/// The first word of each route's segment in a table.
fn route_section(words: &[u32]) -> Option<std::iter::StepBy<std::ops::Range<usize>>> {
    let at = *words.get(grid::ROUTES_WORD).filter(|&&at| at != 0)? as usize;
    let end = words[4] as usize;
    Some((at..end).step_by(grid::ROUTE_WORDS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_table_and_glow_round_trip_and_truncated_columns_are_rejected() {
        let plain = grid::empty();
        assert_eq!(unpack(&pack(&plain), plain.len()), Some(plain.clone()));
        let mut glowing = plain;
        glowing[grid::GLOW_WORD] = glowing.len() as u32;
        glowing.extend([0x0034_0012, 0, 0x00ab_00cd]);
        let packed = pack(&glowing);
        assert_eq!(unpack(&packed, glowing.len()), Some(glowing.clone()));
        assert!(unpack(&packed[..packed.len()-1], glowing.len()).is_none());
        let mut invalid = packed;
        invalid[HEADER*4] = 0xff;
        assert!(unpack(&invalid, glowing.len()).is_none());
    }

    #[test]
    fn routes_round_trip() {
        use crate::class::Class;
        use crate::tile::tests::{line, tile};
        let mut road = line(Class::Motorway, 20.0, &[[0, 0], [8000, 300], [16000, 9000], [20000, 12000]]);
        road.route = Some(crate::tile::Route { key: 0xabcd, speed: 21, volume: 200, along: vec![1 << 40, (1 << 40) + 25_000, (1 << 40) + 60_000, (1 << 40) + 80_000] });
        let table = grid::build(&tile(vec![road])).words;
        assert_ne!(table[grid::ROUTES_WORD], 0);
        assert_eq!(unpack(&pack(&table), table.len()), Some(table));
    }
}
