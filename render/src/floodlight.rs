//! The floodlit aprons: what an airport's masts light, as a table
//! (`lights::apron`), and which of them a frame draws. Two are kept in
//! the heightfield's table at a time, the nearest two to the camera, so
//! that each fragment looks at two at most, however many airports there
//! are. The second goes out as a third comes as near.

use glam::{DVec3, Vec3};

/// The cells across a field and along it.
pub const ACROSS: usize = 256;
pub const ALONG: usize = 512;
/// How many are kept at a time.
pub const KEPT: usize = 2;
/// The values of a cell, each a block of `ALONG` rows of the table.
pub const PARTS: usize = 4;

/// The light of an apron's masts, as `lights::apron::Apron` has it.
#[derive(Clone, Debug)]
pub struct Apron {
    pub corner: DVec3,
    pub across: DVec3,
    pub along: DVec3,
    pub up: DVec3,
    pub size: glam::DVec2,
    pub height: f64,
    pub colour: Vec3,
    pub cells: Vec<[f32; PARTS]>,
}

/// Mirrors `Apron` in common.wgsl: the corner from the camera and how
/// much of its light is drawn; a metre across, along and up as shares of
/// the field's size and the lamps' height; in their w the colour.
pub type Uniform = [[f32; 4]; 4];

impl Apron {
    fn middle(&self) -> DVec3 {
        self.corner + self.across * self.size.x / 2.0 + self.along * self.size.y / 2.0
    }

    pub fn uniform(&self, camera: DVec3, share: f32) -> Uniform {
        [
            (self.corner - camera).as_vec3().extend(share).to_array(),
            (self.across / self.size.x).as_vec3().extend(self.colour.x).to_array(),
            (self.along / self.size.y).as_vec3().extend(self.colour.y).to_array(),
            (self.up / self.height).as_vec3().extend(self.colour.z).to_array(),
        ]
    }
}

/// How near the third nearest apron's distance one of the nearest two is
/// when it begins to go out, as a share of it: a choice.
const GOING: f64 = 0.8;

/// The aprons a frame draws, from their middles: the nearest two and how
/// much of each one's light, which is none for one no nearer than the
/// next left out, so that none comes or goes at once.
pub fn nearest(middles: &[DVec3], camera: DVec3) -> [Option<(usize, f32)>; KEPT] {
    let mut by: Vec<(f64, usize)> = middles.iter().enumerate().map(|(n, m)| (m.distance(camera), n)).collect();
    by.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    let left_out = by.get(KEPT).map_or(f64::INFINITY, |next| next.0);
    std::array::from_fn(|k| {
        let &(distance, n) = by.get(k)?;
        let share = if left_out.is_finite() { ((1.0 - distance / left_out) / (1.0 - GOING)).clamp(0.0, 1.0) } else { 1.0 };
        Some((n, share as f32))
    })
}

/// The aprons there are, and which lie in the table's two places.
#[derive(Default)]
pub struct Aprons {
    pub all: Vec<Apron>,
    pub held: [Option<usize>; KEPT],
}

impl Aprons {
    /// The uniform for a frame, and the places of the table to fill
    /// first, each with the number of its apron. One that stays keeps
    /// its place.
    pub fn frame(&mut self, camera: DVec3) -> ([Uniform; KEPT], Vec<(usize, usize)>) {
        let middles: Vec<DVec3> = self.all.iter().map(Apron::middle).collect();
        let wanted = nearest(&middles, camera);
        let mut fill = Vec::new();
        for (n, _) in wanted.iter().flatten() {
            if !self.held.contains(&Some(*n)) {
                let place = self.held.iter().position(|held| !wanted.iter().flatten().any(|(w, _)| *held == Some(*w))).expect("as many places as are wanted");
                self.held[place] = Some(*n);
                fill.push((place, *n));
            }
        }
        let uniform = self.held.map(|held| {
            let shown = wanted.iter().flatten().find(|(n, _)| held == Some(*n));
            shown.map_or([[0.0; 4]; 4], |&(n, share)| self.all[n].uniform(camera, share))
        });
        (uniform, fill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a way past many airports no apron's light comes or goes at
    /// once, and the nearest is lit.
    #[test]
    fn no_apron_comes_or_goes_at_once() {
        let middles: Vec<DVec3> = [(0.0, 0.0), (18e3, 4e3), (30e3, -20e3), (55e3, 3e3), (80e3, 0.0)].map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec();
        let shares = |x: f64| {
            let mut shares = [0.0f32; 5];
            for (n, share) in nearest(&middles, DVec3::new(x, 1000.0, 900.0)).into_iter().flatten() {
                shares[n] = share;
            }
            shares
        };
        for step in 0..8000 {
            let (a, b) = (shares(step as f64 * 10.0), shares(step as f64 * 10.0 + 10.0));
            for n in 0..5 {
                assert!((a[n] - b[n]).abs() < 0.02, "apron {n} at {} m: {} to {}", step * 10, a[n], b[n]);
            }
        }
        assert_eq!(shares(100.0)[0], 1.0);
    }
}
