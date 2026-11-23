//! Lossless packing of a grid of integers that vary smoothly, such as
//! heights.
//!
//! Each value is stored as its difference from a prediction: the plane
//! through its west, south and south-west neighbours. On smooth data the
//! differences are small, so they are written as zigzag varints, mostly
//! one byte each, and the result is compressed with zlib.

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib;

/// What value `n` is expected to be, given the values before it in a grid
/// `width` wide.
fn prediction(values: &[i32], width: usize, n: usize) -> i32 {
    let (i, j) = (n % width, n / width);
    match (i > 0, j > 0) {
        (true, true) => values[n - 1]
            .wrapping_add(values[n - width])
            .wrapping_sub(values[n - width - 1]),
        (true, false) => values[n - 1],
        (false, true) => values[n - width],
        (false, false) => 0,
    }
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

fn unzigzag(v: u32) -> i32 {
    (v >> 1) as i32 ^ -((v & 1) as i32)
}

fn push_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn read_varint(bytes: &mut impl Iterator<Item = u8>) -> Option<u32> {
    let mut value = 0u32;
    for shift in (0..35).step_by(7) {
        let byte = bytes.next()?;
        value |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// Packs a grid of values stored row by row, `width` to a row.
pub fn pack(values: &[i32], width: usize) -> Vec<u8> {
    let mut residuals = Vec::with_capacity(values.len() * 2);
    for (n, &value) in values.iter().enumerate() {
        push_varint(
            &mut residuals,
            zigzag(value.wrapping_sub(prediction(values, width, n))),
        );
    }
    compress_to_vec_zlib(&residuals, 8)
}

/// Unpacks exactly `count` values, or `None` if the bytes are not that.
pub fn unpack(packed: &[u8], width: usize, count: usize) -> Option<Vec<i32>> {
    let mut bytes = decompress_to_vec_zlib(packed).ok()?.into_iter();
    let mut values = Vec::with_capacity(count);
    for n in 0..count {
        let residual = unzigzag(read_varint(&mut bytes)?);
        values.push(prediction(&values, width, n).wrapping_add(residual));
    }
    bytes.next().is_none().then_some(values)
}
