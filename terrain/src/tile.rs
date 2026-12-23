//! One tile's heights.

use crate::address::TileId;
pub use crate::address::GRID;

/// Heights are held as whole multiples of this, m: a 1024th of a metre,
/// a millimetre near enough, the same everywhere.
pub const UNIT: f64 = 1.0 / 1024.0;

/// How many steps a tile's heights may span: its step is at least the
/// finest power of two of `UNIT`s that spans its range in fewer than
/// this, so that its samples cost no more than sixteen bits each before
/// they are packed (`codec`): a mountain's tile of 2 km from lowest to
/// highest 64 `UNIT`s.
pub const SPAN: i64 = 1 << 16;

/// The grade a step may make between neighbouring samples: a step is the
/// coarsest power of two of `UNIT`s no more than this times the tile's
/// sample spacing, its shorter way, so the slope it can add between
/// neighbours is between half this and this. Eight thousandths, for the
/// tiles as cut: a step of 31 mm between samples 7.6 m apart at San
/// Francisco's latitude on the finest level, a slope of 0.41 %, against
/// the decimetres of 3DEP's own noise. Of the grades measured
/// (`//assets/terrain:grade_table`: 0.1, 0.2, 0.4 and 0.8 %), the
/// coarsest, and the Bay Area's terrain 352 MB against 551 MB at 0.1 %.
pub const GRADE: f64 = 8.0 / 1000.0;

/// The grade of a tile a carve reaches, a runway or a field cut into
/// it: a thousandth, a step of 3.9 mm on the finest level, so that a
/// runway's surveyed profile is held to millimetres (`carve_test`).
pub const FINE_GRADE: f64 = 1.0 / 1000.0;

/// The coarsest step there is, as a power of two of `UNIT`s: an eighth
/// of a metre, what every tile was held to before (format 2).
pub const COARSEST_STEP: u8 = 7;

/// The coarsest step, as a power of two of `UNIT`s, that is at most
/// `grade` of the sample spacing of tile `id`.
fn graded_step(id: TileId, grade: f64) -> u8 {
    (0..=COARSEST_STEP).rev().find(|&e| UNIT * (1u64 << e) as f64 <= grade * id.spacing()).unwrap_or(0)
}

/// The top of the scale of ground covers, `Tile::ground`: sixteen steps
/// for each of its three parts, 1% of reflectance in the widest.
pub const GROUND_STEPS: u8 = 48;

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: TileId,
    /// Heights above the ellipsoid in `UNIT`s, row by row from the south
    /// edge, each row west to east. `GRID * GRID` of them. Inside the
    /// tile each is a whole number of steps, `1 << step` `UNIT`s, above
    /// the lowest; on its edges, which it shares with its neighbours, a
    /// whole number of `UNIT`s, so that every tile with a sample has it
    /// alike whatever its own step.
    pub heights: Vec<i32>,
    /// How much of the ground around each sample is water, from 0 for
    /// none to 255 for all, in the same order as the heights. Where it
    /// is water, the height is that of the water's surface.
    pub water: Vec<u8>,
    /// What people have put over the ground around each sample, from 0
    /// for none to `GROUND_STEPS`, a place on the scale of ground covers
    /// (`//ground`), in the same order. Empty where the tile has none.
    /// 0 where there is any water: the page holds the two in one number.
    pub ground: Vec<u8>,
    /// The step of its heights inside it, as a power of two of `UNIT`s.
    pub step: u8,
}

/// Whether sample `n` of a tile is on its edge.
pub fn on_edge(n: usize) -> bool {
    let (i, j) = (n % GRID, n / GRID);
    i == 0 || j == 0 || i == GRID - 1 || j == GRID - 1
}

impl Tile {
    /// Builds a tile from heights in metres and the fraction of water
    /// at each sample, from 0 to 1.
    pub fn new(id: TileId, metres: impl IntoIterator<Item = f32>, water: impl IntoIterator<Item = f32>) -> Tile {
        Tile::new_to(id, metres, water, GRADE)
    }

    /// `new`, to steps of `grade` of the sample spacing (`quantise_to`).
    pub fn new_to(
        id: TileId,
        metres: impl IntoIterator<Item = f32>,
        water: impl IntoIterator<Item = f32>,
        grade: f64,
    ) -> Tile {
        let heights: Vec<i32> = metres
            .into_iter()
            .map(|m| (m as f64 / UNIT).round() as i32)
            .collect();
        let water: Vec<u8> = water
            .into_iter()
            .map(|w| (w.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect();
        assert_eq!(heights.len(), GRID * GRID, "a tile is {GRID} samples square");
        assert_eq!(water.len(), GRID * GRID, "a tile is {GRID} samples square");
        let mut tile = Tile { id, heights, water, ground: Vec::new(), step: 0 };
        tile.quantise_to(grade);
        tile
    }

    /// Builds a tile of dry land from heights in metres.
    pub fn from_metres(id: TileId, metres: impl IntoIterator<Item = f32>) -> Tile {
        Tile::new(id, metres, std::iter::repeat_n(0.0, GRID * GRID))
    }

    /// Chooses the step from the heights as they are, and rounds those
    /// inside the tile to it, the edges left as they are: after the
    /// heights have been changed (a carve, `tiler carve`).
    pub fn quantise(&mut self) {
        self.quantise_to(GRADE)
    }

    /// `quantise` to steps of `grade` of the sample spacing: `GRADE` for
    /// the tiles as cut, `FINE_GRADE` for those a carve reaches.
    pub fn quantise_to(&mut self, grade: f64) {
        let (low, high) = self.heights.iter().fold((i32::MAX, i32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        let range = high as i64 - low as i64;
        // Fewer than SPAN - 1, so that the rounding, which may lift the
        // highest by half a step, leaves the same step chosen again.
        let spanned = (0..31u8).find(|&e| range >> e < SPAN - 1).unwrap_or(31);
        let step = spanned.max(graded_step(self.id, grade));
        if step > 0 {
            let half = 1i64 << (step - 1);
            for (_, h) in self.heights.iter_mut().enumerate().filter(|(n, _)| !on_edge(*n)) {
                let above = *h as i64 - low as i64;
                *h = (low as i64 + (((above + half) >> step) << step)) as i32;
            }
        }
        self.step = step;
    }

    /// The step of its heights inside it, m.
    pub fn step_metres(&self) -> f64 {
        UNIT * (1u64 << self.step) as f64
    }

    /// The step its heights had as cut, at `GRADE`, m: its step, or the
    /// coarser one of the cut if a carve made it finer (`FINE_GRADE`).
    /// A carve leaves its water as cut, rounded to this.
    pub fn cut_step_metres(&self) -> f64 {
        UNIT * (1u64 << self.step.max(graded_step(self.id, GRADE))) as f64
    }

    /// Fraction of water at grid sample (column `i`, row `j`), 0 to 1.
    pub fn water_at(&self, i: usize, j: usize) -> f64 {
        self.water[j * GRID + i] as f64 / 255.0
    }

    /// Water and ground cover at grid sample (column `i`, row `j`) as one
    /// number, which the page draws from: the fraction of water, or where
    /// there is none, less than 0 by the place on the scale of covers.
    pub fn cover_at(&self, i: usize, j: usize) -> f64 {
        match self.ground.get(j * GRID + i) {
            Some(&g) if g > 0 => -(g as f64) / GROUND_STEPS as f64,
            _ => self.water_at(i, j),
        }
    }

    /// Height of grid sample (column `i`, row `j`), m.
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.heights[j * GRID + i] as f64 * UNIT
    }

    /// Lowest and highest heights in the tile, m.
    pub fn range(&self) -> (f64, f64) {
        let (low, high) = self
            .heights
            .iter()
            .fold((i32::MAX, i32::MIN), |(low, high), &h| (low.min(h), high.max(h)));
        (low as f64 * UNIT, high as f64 * UNIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile whose height rises one metre per column and ten per row.
    fn ramp() -> Tile {
        let id = TileId { level: 13, x: 2634, y: 5800 };
        Tile::from_metres(
            id,
            (0..GRID * GRID).map(|n| (n % GRID) as f32 + 10.0 * (n / GRID) as f32),
        )
    }

    #[test]
    fn knows_its_range() {
        assert_eq!(ramp().range(), (0.0, 2816.0));
    }

    #[test]
    fn a_step_is_as_fine_as_the_grade_and_the_range_allow() {
        // 2816 m over 65536 steps: 43 mm, so 64 UNITs of 62.5 mm.
        assert_eq!(ramp().step, 6);
        // A flat tile of the finest level at 37 degrees: samples 7.6 m
        // apart east and west, eight thousandths of which is 61 mm: 32
        // UNITs; carved, a thousandth, 7.6 mm: 4 UNITs.
        let mut flat = Tile::from_metres(TileId { level: 13, x: 2634, y: 5800 }, (0..GRID * GRID).map(|n| 10.0 + 0.001 * (n % 7) as f32));
        assert_eq!(flat.step, 5);
        flat.quantise_to(FINE_GRADE);
        assert_eq!(flat.step, 2);
        // A tile of the world's, samples 600 m apart: no coarser than an
        // eighth of a metre.
        let world = Tile::from_metres(TileId { level: 7, x: 41, y: 90 }, (0..GRID * GRID).map(|_| 0.0));
        assert_eq!(world.step, COARSEST_STEP);
    }

    #[test]
    fn the_edges_are_held_to_a_unit_whatever_the_step() {
        // A mountain's tile beside a flat one: the samples they share are
        // the same in both.
        let id = TileId { level: 13, x: 2634, y: 5800 };
        let edge: Vec<f32> = (0..GRID).map(|j| 100.0 + 0.0137 * j as f32).collect();
        let steep = Tile::from_metres(id, (0..GRID * GRID).map(|n| if n % GRID == GRID - 1 { edge[n / GRID] } else { 3000.0 * (n % GRID) as f32 / 256.0 }));
        let flat = Tile::from_metres(TileId { x: id.x + 1, ..id }, (0..GRID * GRID).map(|n| if n % GRID == 0 { edge[n / GRID] } else { 100.0 }));
        assert!(steep.step > flat.step);
        for j in 0..GRID {
            assert_eq!(steep.heights[j * GRID + GRID - 1], flat.heights[j * GRID]);
        }
    }

    #[test]
    fn quantising_again_changes_nothing() {
        let mut tile = ramp();
        let before = tile.clone();
        tile.quantise();
        assert_eq!(tile, before);
    }
}
