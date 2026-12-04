//! Prefilter habitat at the land tile's sample spacing and mix reflectance
//! into the usual monthly planes. Streets and water still use their own
//! materials in the terrain shader.
use habitat::*;
use terrain::TileId;

use land::SIDE as POINTS;

pub fn reaches(cover: &Cover, id: TileId) -> bool {
    let pad = id.size() / (POINTS - 1) as f64;
    cover.reaches(
        id.south() - pad,
        id.west() - pad,
        id.south() + id.size() + pad,
        id.west() + id.size() + pad,
    )
}

const SAMPLES: usize = 4;
const WEIGHTS: [f32; 7] = [0., 0.52, 0.55, 0.64, 0.58, 0.46, 0.45];

pub type Mix = [f32; 7];

pub fn tile_cover(cover: &Cover, id: TileId) -> Vec<Mix> {
    if !reaches(cover, id) {
        return Vec::new();
    }
    let spacing = id.size() / (POINTS - 1) as f64;
    (0..POINTS * POINTS)
        .map(|n| {
            let lat = id.south() + (n / POINTS) as f64 * spacing;
            let lon = id.west() + (n % POINTS) as f64 * spacing;
            let mut bins = [0.; 7];
            for j in 0..SAMPLES {
                for i in 0..SAMPLES {
                    let off = |k| ((k as f64 + 0.5) / SAMPLES as f64 - 0.5) * spacing;
                    let row = cell(lat + off(j));
                    let col = cell(lon + off(i));
                    let class = usize::from(cover.get(row, col));
                    bins[class] += 1.;
                }
            }
            for (count, weight) in bins.iter_mut().zip(WEIGHTS) {
                *count *= weight / (SAMPLES * SAMPLES) as f32;
            }
            bins
        })
        .collect()
}

pub fn reflectance(month: usize) -> [[f64; 3]; 7] {
    // Dry inland grass turns golden through summer and greens with winter
    // rains. Managed turf and riparian cover retain greener reflectance.
    let dry = [
        0.08, 0.05, 0.07, 0.18, 0.50, 0.83, 1.0, 1.0, 0.96, 0.82, 0.42, 0.17,
    ][month];
    let season = |green: [f64; 3], straw: [f64; 3], amount| {
        std::array::from_fn(|c| green[c] + (straw[c] - green[c]) * amount)
    };
    let mut out = [[0.; 3]; 7];
    out[SCRUB as usize] = season([0.095, 0.142, 0.056], [0.148, 0.155, 0.065], dry);
    out[GRASS as usize] = season([0.126, 0.19, 0.065], [0.32, 0.251, 0.105], dry);
    out[SALT_MARSH as usize] = season([0.093, 0.135, 0.055], [0.168, 0.151, 0.067], dry);
    out[FRESH_MARSH as usize] = season([0.092, 0.16, 0.053], [0.16, 0.19, 0.066], dry);
    out[RIPARIAN as usize] = [0.086, 0.144, 0.049];
    out[MANAGED as usize] = [0.094, 0.168, 0.046];
    out
}

pub fn blend(base: [f64; 3], mix: &Mix, palette: &[[f64; 3]; 7]) -> [f64; 3] {
    let share = f64::from(mix.iter().sum::<f32>());
    let mut result = base.map(|v| v * (1. - share));
    for (&weight, color) in mix.iter().zip(palette) {
        for (out, channel) in result.iter_mut().zip(color) {
            *out += f64::from(weight) * channel;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighboring_tiles_sample_the_same_habitat_on_the_edge() {
        let west = TileId::containing(13, 37.5, -122.5);
        let east = TileId {
            x: west.x + 1,
            ..west
        };
        let row = cell(west.south() + west.size() / 2.);
        let col = cell(east.west());
        let mut cover = Cover::default();
        for y in row - 10..row + 15 {
            cover.paint(y, col - 40, col + 2, SCRUB);
            cover.paint(y, col + 3, col + 20, GRASS);
        }
        let a = tile_cover(&cover, west);
        let b = tile_cover(&cover, east);
        assert!(a.iter().any(|mix| mix[SCRUB as usize] > 0.));
        assert!(b.iter().any(|mix| mix[GRASS as usize] > 0.));
        for y in 0..POINTS {
            assert_eq!(a[y * POINTS + POINTS - 1], b[y * POINTS]);
        }
    }
}
