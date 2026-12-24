//! Trees far off: ever fewer of them, each drawn wider, so that a town or
//! a wood keeps its share of tree in the picture where a tree alone is
//! too small to draw (after Cook, Halstead, Planck and Ryu, "Stochastic
//! simplification of aggregate detail", SIGGRAPH 2007).
//!
//! A run of trees whose crowns are `NEAR_CROWN` pixels wide or more is
//! drawn whole. Farther, the share of it drawn falls as the square of the
//! crown's pixels: as many trees to a piece of the picture at any
//! distance. Which go first is by their place in the run, spread evenly
//! over it. Each shrinks to nothing as its turn comes, and the rest grow
//! by as much, so none comes or goes at once. All shrink to nothing from
//! `FADING_CROWN` to `FAR_CROWN` pixels.

pub const NEAR_CROWN: f32 = 3.0;
pub const FADING_CROWN: f32 = 0.65;
pub const FAR_CROWN: f32 = 0.5;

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

/// For a run of `count` trees, the widest `crown` pixels wide, `tall` times
/// as high as half its width, seen at the sine `down` below the level.
pub fn drawn(count: usize, crown: f32, tall: f32, down: f32) -> Drawn {
    if crown >= NEAR_CROWN {
        return Drawn::Whole;
    }
    if crown <= FAR_CROWN {
        return Drawn::Gone;
    }
    let share = (crown / NEAR_CROWN).powi(2);
    let mut trees = [[0.0; 2]; RUN];
    let mut left = 0.0;
    for (tree, [from, slope]) in trees.iter_mut().zip(EASES).take(count) {
        let size = smooth(((share - from) * slope).clamp(0.0, 1.0));
        *tree = [size; 2];
        left += size * size;
    }
    // The area each drawn tree stands in for, in its own. Of what a crown
    // covers, `top` shows from above and `side` from the side: it grows
    // less in height than across, to stay under the skyline.
    let grown = count as f32 / left;
    let (top, side) = (std::f32::consts::PI * down, 1.3 * tall * (1.0 - down * down).max(0.0).sqrt());
    let up = grown.sqrt().sqrt();
    let (a, b, c) = (top, side * up, grown * (top + side));
    let across = if a > 1e-4 { ((b * b + 4.0 * a * c).sqrt() - b) / (2.0 * a) } else { c / b };
    let end = smoothstep(FAR_CROWN, FADING_CROWN, crown);
    for tree in &mut trees {
        *tree = [tree[0] * across * end, tree[1] * up * end];
    }
    Drawn::Thinned(Thin(trees))
}

/// Each tree of a run has a place of its own from 0 to 1, evenly spread
/// over the run: its number's five bits turned about (van der Corput). It
/// shrinks to nothing as the share drawn falls from its place to that over
/// `EASE`: that share, and what the size grows by with it.
const EASES: [[f32; 2]; RUN] = {
    let mut out = [[0.0; 2]; RUN];
    let mut n = 0;
    while n < RUN {
        let place = (((n as u8).reverse_bits() >> 3) as f32 + 0.5) / RUN as f32;
        out[n] = [place / EASE, 1.0 / (place - place / EASE)];
        n += 1;
    }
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

    /// What a run covers, in crowns' own areas, at any distance: as much
    /// as all its trees, and nothing changes at once on the way out.
    #[test]
    fn a_run_covers_as_much_however_few_are_drawn() {
        for (count, tall, down) in [(32, 2.0, 0.05), (32, 2.0, 0.5), (17, 1.2, 0.9), (5, 3.0, 0.0), (1, 2.0, 0.1)] {
            let (top, side) = (std::f32::consts::PI * down, 1.3 * tall * (1.0 - down * down as f32).sqrt());
            let mut before: Option<Vec<[f32; 2]>> = None;
            for step in 0..=8000 {
                let crown = NEAR_CROWN + 0.1 - (NEAR_CROWN + 0.1 - FAR_CROWN) * step as f32 / 8000.0;
                let trees: Vec<[f32; 2]> = match drawn(count, crown, tall, down) {
                    Drawn::Whole => vec![[1.0; 2]; count],
                    Drawn::Thinned(Thin(trees)) => trees[..count].to_vec(),
                    Drawn::Gone => vec![[0.0; 2]; count],
                };
                if crown >= FADING_CROWN {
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
}
