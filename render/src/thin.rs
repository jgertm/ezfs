//! Trees far off: ever fewer of them, each drawn wider, so that a town or
//! a wood keeps its share of tree in the picture where a tree alone is
//! too small to draw (after Cook, Halstead, Planck and Ryu, "Stochastic
//! simplification of aggregate detail", SIGGRAPH 2007).
//!
//! A run of trees whose crowns are `NEAR_CROWN` pixels wide or more is
//! drawn whole. Of a closed wood, that is `CLOSED_CROWN`. Farther, the
//! share of it drawn falls as the square of the crown's pixels: as many
//! trees to a piece of the picture at any distance. Which go first is by
//! their place in the run, spread evenly over it. Each shrinks to nothing as its turn comes, and the rest grow
//! wider by as much, to `GROWN` at most, so none comes or goes at once. None
//! grows taller: against the sky, a tree is seen by its height. All shrink to nothing from
//! `FADING_CROWN` to `FAR_CROWN` pixels, in a closed wood from
//! `CLOSED_FADING` to `CLOSED_FAR`.
//!
//! A tile's coarser level has the trees alone that are left where it is
//! drawn (`landmark::trees`), and draws them as the finer level does.

pub const NEAR_CROWN: f32 = 6.0;
pub const CLOSED_CROWN: f32 = 13.5;
/// The most that a tree grows across, and one of a closed wood, whose trees
/// may leave some of the ground bare. ESTIMATES.
const GROWN: f32 = 2.2;
const CLOSED_GROWN: f32 = 1.6;
pub const FADING_CROWN: f32 = 2.4;
pub const FAR_CROWN: f32 = 1.5;
/// The same of a closed wood, whose ground is drawn as its canopy from afar
/// (`land`, terrain.wgsl).
const CLOSED_FADING: f32 = 6.0;
pub const CLOSED_FAR: f32 = 3.0;

/// The most trees in a run.
pub const RUN: usize = 32;

/// What each tree of a run has its `scale` across and up taken by; 0
/// across where it is not drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thin(pub [[f32; 2]; RUN]);

/// How a run is drawn: whole, or as `Thin` says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drawn {
    Whole,
    Thinned(Thin),
    Gone,
}

/// Whether a run whose widest crown is `crown` pixels wide has no tree left
/// to draw, and so none to cast a shadow.
pub fn gone(crown: f32, near: f32) -> bool {
    crown <= if near >= CLOSED_CROWN { CLOSED_FAR } else { FAR_CROWN }
}

/// For a run of `count` trees, the widest `crown` pixels wide, `tall` times
/// as high as half its width, seen at the sine `down` below the level: the
/// first go at `near` pixels. The run has one tree in 2^`halved` of a longer
/// one.
pub fn drawn(count: usize, crown: f32, tall: f32, down: f32, near: f32, halved: u8) -> Drawn {
    if crown >= near {
        return Drawn::Whole;
    }
    let closed = near >= CLOSED_CROWN;
    let (far, fading) = if closed { (CLOSED_FAR, CLOSED_FADING) } else { (FAR_CROWN, FADING_CROWN) };
    if gone(crown, near) {
        return Drawn::Gone;
    }
    let share = (crown / near).powi(2);
    let mut trees = [[0.0; 2]; RUN];
    let mut left = 0.0;
    for (n, tree) in trees.iter_mut().enumerate().take(count) {
        let [from, slope] = EASES[(n << halved) % RUN];
        let size = smooth(((share - from) * slope).clamp(0.0, 1.0));
        *tree = [size; 2];
        left += size * size;
    }
    // The area each drawn tree stands in for, in its own. Of what a crown
    // covers, `top` shows from above and `side` from the side.
    let grown = (count << halved) as f32 / left;
    let (top, side) = (std::f32::consts::PI * down, 1.3 * tall * (1.0 - down * down).max(0.0).sqrt());
    let (a, b, c) = (top, side, grown * (top + side));
    let across = if a > 1e-4 { ((b * b + 4.0 * a * c).sqrt() - b) / (2.0 * a) } else { c / b };
    let across = across.min(if closed { CLOSED_GROWN } else { GROWN });
    let end = smoothstep(far, fading, crown);
    for tree in &mut trees {
        *tree = [tree[0] * across * end, tree[1] * end];
    }
    Drawn::Thinned(Thin(trees))
}

/// Each tree of a run has a place of its own from 0 to 1, evenly spread
/// over the run: its number's five bits turned about (van der Corput). It
/// shrinks to nothing as the share drawn falls from its place to that over
/// `EASE`: that share, and what the size grows by with it. The first stays
/// for all.
const EASES: [[f32; 2]; RUN] = {
    let mut out = [[0.0; 2]; RUN];
    let mut n = 0;
    while n < RUN {
        let place = (((n as u8).reverse_bits() >> 3) as f32 + 0.5) / RUN as f32;
        out[n] = [place / EASE, 1.0 / (place - place / EASE)];
        n += 1;
    }
    out[0] = [-1.0, 1.0];
    out
};
const EASE: f32 = 1.3;

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    smooth(((x - from) / (to - from)).clamp(0.0, 1.0))
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a run covers, in crowns' own areas: as much as all its trees
    /// until they are as wide as they grow. None is taller than it is, and
    /// nothing changes at once on the way out.
    #[test]
    fn a_run_covers_as_much_however_few_are_drawn() {
        for (count, tall, down) in [(32, 2.0, 0.05), (32, 2.0, 0.5), (17, 1.2, 0.9), (5, 3.0, 0.0), (1, 2.0, 0.1)] {
            let (top, side) = (std::f32::consts::PI * down, 1.3 * tall * (1.0 - down * down as f32).sqrt());
            let mut before: Option<Vec<[f32; 2]>> = None;
            for step in 0..=20_000 {
                let crown = NEAR_CROWN + 0.1 - (NEAR_CROWN + 0.1 - FAR_CROWN) * step as f32 / 20_000.0;
                let trees: Vec<[f32; 2]> = match drawn(count, crown, tall, down, NEAR_CROWN, 0) {
                    Drawn::Whole => vec![[1.0; 2]; count],
                    Drawn::Thinned(Thin(trees)) => trees[..count].to_vec(),
                    Drawn::Gone => vec![[0.0; 2]; count],
                };
                assert!(trees.iter().all(|[across, up]| *up <= 1.0 && *across <= GROWN), "at {crown}: {trees:?}");
                if trees.iter().all(|[across, _]| *across < GROWN - 1e-3) && crown >= FADING_CROWN {
                    let covers: f32 = trees.iter().map(|[across, up]| top * across * across + side * across * up).sum();
                    let share = covers / (count as f32 * (top + side));
                    assert!((share - 1.0).abs() < 1e-3, "{count} trees at {crown} pixels cover {share}");
                }
                // No crown changes by a twentieth of a pixel in a step of
                // a two-thousandth of a pixel.
                if let Some(before) = &before {
                    for (a, b) in before.iter().zip(&trees) {
                        assert!((a[0] - b[0]).abs() * crown < 0.05, "at {crown}: {a:?} then {b:?}");
                    }
                }
                before = Some(trees);
            }
        }
    }
    /// Where a coarser level is drawn in place of the finer, each tree of it
    /// is as large as it was, and none of the others was drawn.
    #[test]
    fn a_coarser_level_draws_the_same_trees() {
        for (halved, crown) in [(1, 7.5), (2, 5.7), (2, 4.5)] {
            let run = |halved| match drawn(RUN, crown, 5.0, 0.3, CLOSED_CROWN, halved) {
                Drawn::Thinned(Thin(trees)) => trees,
                other => panic!("{other:?}"),
            };
            let (fine, coarse) = (run(0), run(halved));
            for (n, tree) in fine.iter().enumerate() {
                let held = (n % (1 << halved) == 0).then(|| coarse[n >> halved]).unwrap_or_default();
                assert!((tree[0] - held[0]).abs() < 1e-4 && (tree[1] - held[1]).abs() < 1e-4, "tree {n} at {crown}: {tree:?}, then {held:?}");
            }
        }
    }
}
