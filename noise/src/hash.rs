//! The one hash everything random comes from: XXH32.
//!
//! Yann Collet's xxHash, 32-bit variant, as its specification defines it
//! ("xxHash fast digest algorithm", version 0.2.0,
//! https://github.com/Cyan4973/xxHash/blob/dev/doc/xxhash_spec.md), over
//! an input of whole 32-bit words read little-endian. Jarzynski and
//! Olano, "Hash Functions for GPU Rendering", Journal of Computer
//! Graphics Techniques 9(3), 20-38, 2020, measured hashes of
//! neighbouring lattice coordinates with TestU01's BigCrush and by their
//! speed on a GPU: xxhash32 is on their Pareto frontier for every number
//! of inputs to one output, and is what they call a good default for
//! three inputs to one.
//!
//! It is integer arithmetic modulo 2^32 and nothing else, which is the
//! same on every CPU and GPU. `render/shaders/noise.wgsl` has it again
//! for one to four words; `//noise:wgsl_test` holds the two together.

/// The specification's five primes.
pub const PRIME_1: u32 = 0x9E37_79B1;
pub const PRIME_2: u32 = 0x85EB_CA77;
pub const PRIME_3: u32 = 0xC2B2_AE3D;
pub const PRIME_4: u32 = 0x27D4_EB2F;
pub const PRIME_5: u32 = 0x1656_67B1;

/// The specification's round for a stripe's lane.
const fn round(acc: u32, lane: u32) -> u32 {
    acc.wrapping_add(lane.wrapping_mul(PRIME_2)).rotate_left(13).wrapping_mul(PRIME_1)
}

/// XXH32 of `words`, each as its four bytes little-endian, with `seed`.
pub const fn xxh32(seed: u32, words: &[u32]) -> u32 {
    let mut rest = words;
    let mut acc = if words.len() >= 4 {
        // Stripes of 16 bytes, a lane to each of four accumulators.
        let mut lanes = [
            seed.wrapping_add(PRIME_1).wrapping_add(PRIME_2),
            seed.wrapping_add(PRIME_2),
            seed,
            seed.wrapping_sub(PRIME_1),
        ];
        while let [a, b, c, d, tail @ ..] = rest {
            lanes = [round(lanes[0], *a), round(lanes[1], *b), round(lanes[2], *c), round(lanes[3], *d)];
            rest = tail;
        }
        lanes[0]
            .rotate_left(1)
            .wrapping_add(lanes[1].rotate_left(7))
            .wrapping_add(lanes[2].rotate_left(12))
            .wrapping_add(lanes[3].rotate_left(18))
    } else {
        seed.wrapping_add(PRIME_5)
    };
    // The input's length in bytes.
    acc = acc.wrapping_add((words.len() as u32).wrapping_mul(4));
    while let [word, tail @ ..] = rest {
        acc = acc.wrapping_add(word.wrapping_mul(PRIME_3)).rotate_left(17).wrapping_mul(PRIME_4);
        rest = tail;
    }
    // The avalanche.
    acc ^= acc >> 15;
    acc = acc.wrapping_mul(PRIME_2);
    acc ^= acc >> 13;
    acc = acc.wrapping_mul(PRIME_3);
    acc ^ (acc >> 16)
}

#[cfg(test)]
mod tests {
    use super::xxh32;

    /// The reference is the `xxhash-rust` crate, an implementation of
    /// its own, over the same bytes: every length that takes a different
    /// path through the algorithm, and seeds and words of every size.
    #[test]
    fn it_is_xxh32() {
        // The digest of nothing, which the reference's own tests give.
        assert_eq!(xxh32(0, &[]), 0x02CC_5D05);
        let mut tried = 0;
        for length in 0..=11 {
            for round in 0..200u32 {
                // Words and a seed from the hash itself: no generator.
                let seed = if round == 0 { 0 } else { xxh32(round, &[length as u32, 0]) };
                let words: Vec<u32> = (0..length).map(|i| xxh32(round, &[length as u32, 1, i as u32])).collect();
                let small: Vec<u32> = words.iter().map(|w| w % 5).collect();
                for words in [words, small] {
                    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
                    assert_eq!(xxh32(seed, &words), xxhash_rust::xxh32::xxh32(&bytes, seed), "{seed:#x} {words:x?}");
                    tried += 1;
                }
            }
        }
        assert_eq!(tried, 12 * 200 * 2);
    }
}
