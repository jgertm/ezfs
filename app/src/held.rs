//! When a thing that was fetched was last of use, and so when it is let
//! go of: the bridges', the buildings' and the terrain's tiles, and an
//! airport's pavement. One that comes after the view has left it is let
//! go of as any other is.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};

/// The last use of a thing that has just arrived, until `note` gives it
/// one.
pub const ARRIVED: u64 = u64::MAX / 2;

/// Notes in `held` what was `used` in `frame`. What has arrived and was
/// not used counts from the frame before, so that a picture that keeps
/// only what `frame` used does not keep it.
pub fn note<K: Eq + Hash, T, S: BuildHasher>(held: &mut HashMap<K, (T, u64), S>, used: &[K], frame: u64) {
    for (_, last) in held.values_mut().filter(|(_, last)| *last == ARRIVED) {
        *last = frame.saturating_sub(1);
    }
    for id in used {
        if let Some((_, last)) = held.get_mut(id) {
            *last = frame;
        }
    }
}

/// How many frames before `frame` a thing was last of use; one that never
/// was counts from the frame this first asks.
pub fn idle<K: Eq + Hash, S: BuildHasher>(last_used: &mut HashMap<K, u64, S>, id: K, frame: u64) -> u64 {
    frame - *last_used.entry(id).or_insert(frame)
}

/// Whether a pavement that has come by itself has a use: its level's mesh
/// is `held` still, or it is the far one of an airport of `levels`
/// levels, which has no mesh.
pub fn wants_pavement(held: &ids::KeyMap<(usize, usize), u64>, level: (usize, usize), levels: usize) -> bool {
    level.1 == levels || held.contains_key(&level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_that_comes_after_the_view_has_left_is_let_go_of() {
        let mut held = HashMap::from([("late", ((), ARRIVED)), ("seen", ((), ARRIVED))]);
        let mut last_used = HashMap::new();
        for frame in 1..=601 {
            note(&mut held, &["seen"], frame);
            idle(&mut last_used, "late", frame);
            assert_eq!(held["seen"].1, frame);
            assert!(held["late"].1 < frame, "kept by a still at frame {frame}");
        }
        assert_eq!((held["late"].1, idle(&mut last_used, "late", 601)), (0, 600));
    }

    /// The mesh of an airport's level was let go of while its pavement was
    /// on its way: the level is not held for the pavement alone, which
    /// would be drawn without the airport's buildings.
    #[test]
    fn a_late_pavement_does_not_hold_a_level_without_its_mesh() {
        let held = ids::KeyMap::from_iter([((7, 0), 1)]);
        assert!(wants_pavement(&held, (7, 0), 3) && wants_pavement(&held, (7, 3), 3));
        assert!(!wants_pavement(&held, (7, 1), 3));
    }
}
