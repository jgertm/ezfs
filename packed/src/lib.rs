//! Texel files packed for the wire: the clouds' noise
//! (`clouds::tables`) and the waves' tiles (`render::waves::tiles`) are
//! smooth fields of bytes, which a general compressor barely shrinks
//! (gzip takes 8 % off the noise) but which differ little from texel to
//! texel. Each is shipped packed, and the page unpacks it to the very
//! bytes the build made: nothing drawn changes.
//!
//! **The filter.** The file is read as a prefix kept as it is, then
//! blocks of texels, each `width` × `height` × `depth` texels of
//! `channels` bytes, x fastest, then y, then z, channels interleaved,
//! then a tail kept as it is. Each byte of a block becomes its
//! difference, modulo 256, from what its neighbours before it predict:
//! the Lorenzo predictor (Ibarria, Lindstrom, Rossignac and Szymczak,
//! "Out-of-core compression and decompression of large n-dimensional
//! scalar fields", Eurographics 2003), which in three dimensions is
//!
//! ```text
//! p = a(x-1) + a(y-1) + a(z-1) - a(x-1,y-1) - a(x-1,z-1) - a(y-1,z-1) + a(x-1,y-1,z-1)
//! ```
//!
//! a neighbour outside the block counting as 0. It is exact for any
//! field that is a sum of three functions of one coordinate each, and
//! leaves small numbers wherever the field is smooth. The differences
//! are written channel by channel (all of the first channel's, then the
//! second's), so that like follows like, and the whole is deflated.
//! Signed bytes (the waves' snorm) wrap the same way: the filter is on
//! bytes, not on what they mean.
//!
//! **The file**, `FORMAT`:
//!
//! | bytes | |
//! |---|---|
//! | 4 | `FSPK` |
//! | 4 | `FORMAT`, little-endian u32 |
//! | 8 | the unpacked length, u64 |
//! | 4 | the prefix's length, u32 |
//! | 4 | the number of blocks, u32 |
//! | 16 each | a block's width, height, depth and channels, u32 each |
//! | the rest | zlib (RFC 1950) of: the prefix, each block's differences, the tail |
//!
//! Measured on the files of 2026-12-05: the noise, 9,736,784 bytes,
//! packs to `noise_test`'s number and the waves' 8,650,760 to
//! `tiles_test`'s.

pub const MAGIC: &[u8; 4] = b"FSPK";
pub const FORMAT: u32 = 1;

/// A block of texels: width, height, depth, bytes a texel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub channels: u32,
}

impl Block {
    pub fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * self.depth as usize * self.channels as usize
    }

    /// The block written `WxHxDxC`, as the packer's command line takes it.
    pub fn parse(text: &str) -> Result<Block, String> {
        let n: Vec<u32> = text.split('x').map(|s| s.parse().map_err(|_| format!("{text}: not WxHxDxC"))).collect::<Result<_, _>>()?;
        match n[..] {
            [width, height, depth, channels] if n.iter().all(|&v| v > 0) => Ok(Block { width, height, depth, channels }),
            _ => Err(format!("{text}: not WxHxDxC of whole numbers above 0")),
        }
    }
}

/// The differences of a block's bytes from their prediction, channel
/// by channel (`forward`), or the bytes back from them (`!forward`).
fn filter(block: Block, from: &[u8], forward: bool) -> Vec<u8> {
    let (w, h, d, c) = (block.width as usize, block.height as usize, block.depth as usize, block.channels as usize);
    let n = w * h * d;
    let mut out = vec![0u8; n * c];
    // The field of one channel, as it is unfiltered: the prediction is
    // made from it in both directions.
    let mut field = vec![0u8; n];
    for ch in 0..c {
        for z in 0..d {
            for y in 0..h {
                for x in 0..w {
                    let at = (z * h + y) * w + x;
                    let a = |dx: usize, dy: usize, dz: usize| -> u8 {
                        if x < dx || y < dy || z < dz { 0 } else { field[((z - dz) * h + (y - dy)) * w + (x - dx)] }
                    };
                    let p = a(1, 0, 0)
                        .wrapping_add(a(0, 1, 0))
                        .wrapping_add(a(0, 0, 1))
                        .wrapping_sub(a(1, 1, 0))
                        .wrapping_sub(a(1, 0, 1))
                        .wrapping_sub(a(0, 1, 1))
                        .wrapping_add(a(1, 1, 1));
                    if forward {
                        let v = from[at * c + ch];
                        field[at] = v;
                        out[ch * n + at] = v.wrapping_sub(p);
                    } else {
                        let v = from[ch * n + at].wrapping_add(p);
                        field[at] = v;
                        out[at * c + ch] = v;
                    }
                }
            }
        }
    }
    out
}

/// Packs `bytes`: `prefix` bytes kept, then `blocks`, then whatever is
/// left kept. Fails if the blocks do not fit.
pub fn pack(bytes: &[u8], prefix: usize, blocks: &[Block]) -> Result<Vec<u8>, String> {
    let body: usize = blocks.iter().map(Block::bytes).sum();
    if prefix + body > bytes.len() {
        return Err(format!("{} bytes of prefix and blocks, and the file has {}", prefix + body, bytes.len()));
    }
    let mut filtered = bytes[..prefix].to_vec();
    let mut at = prefix;
    for &block in blocks {
        filtered.extend(filter(block, &bytes[at..at + block.bytes()], true));
        at += block.bytes();
    }
    filtered.extend_from_slice(&bytes[at..]);
    let mut out = MAGIC.to_vec();
    out.extend(FORMAT.to_le_bytes());
    out.extend((bytes.len() as u64).to_le_bytes());
    out.extend((prefix as u32).to_le_bytes());
    out.extend((blocks.len() as u32).to_le_bytes());
    for b in blocks {
        for v in [b.width, b.height, b.depth, b.channels] {
            out.extend(v.to_le_bytes());
        }
    }
    out.extend(miniz_oxide::deflate::compress_to_vec_zlib(&filtered, 10));
    Ok(out)
}

/// The bytes a packed file was made from.
pub fn unpack(packed: &[u8]) -> Result<Vec<u8>, String> {
    let word = |at: usize| -> Result<u32, String> {
        packed.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("four bytes"))).ok_or_else(|| "a packed file cut short".to_string())
    };
    if packed.get(..4) != Some(MAGIC) {
        return Err("not a packed file: it does not begin FSPK".into());
    }
    if word(4)? != FORMAT {
        return Err(format!("a packed file of format {}, and this reads {FORMAT}", word(4)?));
    }
    let length = usize::try_from(word(8)? as u64 | (word(12)? as u64) << 32).map_err(|_| "a packed file too large for this machine")?;
    let prefix = word(16)? as usize;
    let count = word(20)? as usize;
    let blocks = (0..count)
        .map(|n| {
            let at = 24 + 16 * n;
            Ok(Block { width: word(at)?, height: word(at + 4)?, depth: word(at + 8)?, channels: word(at + 12)? })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let body = packed.get(24 + 16 * count..).ok_or("a packed file cut short")?;
    let filtered = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(body, length).map_err(|e| format!("a packed file does not inflate: {e:?}"))?;
    let sizes: usize = prefix + blocks.iter().map(Block::bytes).sum::<usize>();
    if filtered.len() != length || sizes > length {
        return Err(format!("a packed file of {} bytes, which says it is {length}", filtered.len()));
    }
    let mut out = filtered[..prefix].to_vec();
    let mut at = prefix;
    for &block in &blocks {
        out.extend(filter(block, &filtered[at..at + block.bytes()], false));
        at += block.bytes();
    }
    out.extend_from_slice(&filtered[at..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_comes_back_as_it_was() {
        let blocks = [Block { width: 5, height: 4, depth: 3, channels: 2 }, Block { width: 7, height: 3, depth: 1, channels: 4 }];
        let length = 3 + blocks.iter().map(Block::bytes).sum::<usize>() + 5;
        // A smooth field and some noise, signed and unsigned alike.
        let bytes: Vec<u8> = (0..length).map(|i| ((i * 7) as u8).wrapping_add(((i * i * 31) % 251) as u8 / 16)).collect();
        let packed = pack(&bytes, 3, &blocks).unwrap();
        assert_eq!(unpack(&packed).unwrap(), bytes);
    }

    #[test]
    fn a_sum_of_one_dimensional_fields_leaves_nothing_but_its_edges() {
        let block = Block { width: 8, height: 8, depth: 8, channels: 1 };
        let bytes: Vec<u8> = (0..512).map(|i| ((i % 8) * 3 + (i / 8 % 8) * 5 + (i / 64) * 11) as u8).collect();
        let differences = filter(block, &bytes, true);
        let inside = (0..512).filter(|i| i % 8 > 0 && i / 8 % 8 > 0 && i / 64 > 0);
        assert!(inside.clone().all(|i| differences[i] == 0));
        assert_eq!(filter(block, &differences, false), bytes);
    }

    #[test]
    fn blocks_that_do_not_fit_are_refused() {
        assert!(pack(&[0; 10], 4, &[Block { width: 2, height: 2, depth: 2, channels: 1 }]).is_err());
        assert!(Block::parse("4x4x0x1").is_err());
        assert_eq!(Block::parse("256x256x1x4").unwrap().bytes(), 262_144);
    }
}
