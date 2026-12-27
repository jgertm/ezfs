//! Maps keyed by a map's ids, of which the tools hold tens of millions.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// A hash for one integer: the integer times an odd constant (Knuth's
/// multiplicative hashing, by the 64-bit golden ratio), its high bits
/// brought low, where a hash map looks. The standard library's hash is
/// made to withstand keys chosen to collide, which a map's ids are not,
/// and takes several times as long.
#[derive(Default)]
pub struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(byte as u64);
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.write_u64(n as u64);
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        let mixed = (self.0 ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 32);
    }

    fn write_i32(&mut self, n: i32) {
        self.write_u64(n as u32 as u64);
    }

    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}

/// A map from ids. What is read out of one in its own order must be
/// sorted before it is used, as with any hash map.
pub type IdMap<V> = HashMap<i64, V, BuildHasherDefault<IdHasher>>;

/// A map from the cells of a grid, each a pair of integers. What is
/// read out of one in its own order must be sorted, as with `IdMap`.
pub type CellMap<V> = HashMap<(i32, i32), V, BuildHasherDefault<IdHasher>>;

/// A map from the keys of what is drawn, which each frame asks for hundreds of
/// times: integers, or pairs of them.
pub type KeyMap<K, V> = HashMap<K, V, BuildHasherDefault<IdHasher>>;
pub type KeySet<K> = HashSet<K, BuildHasherDefault<IdHasher>>;

/// A set of ids.
pub type IdSet = HashSet<i64, BuildHasherDefault<IdHasher>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_ids_are_spread_out() {
        let mut map: IdMap<u32> = IdMap::default();
        for id in 0..100_000i64 {
            map.insert(id * 2 + 7_000_000_000, id as u32);
        }
        assert_eq!(map.len(), 100_000);
        assert_eq!(map.get(&7_000_000_014), Some(&7));
        // Ids a step apart do not land in the same few buckets: their
        // hashes' low bits are all different.
        let mut low: Vec<u64> = (0..1024i64)
            .map(|id| {
                let mut hasher = IdHasher::default();
                hasher.write_i64(id * 2 + 7_000_000_000);
                hasher.finish() & 0xFFFF
            })
            .collect();
        low.sort_unstable();
        low.dedup();
        assert!(low.len() > 1000, "{}", low.len());
    }
}
