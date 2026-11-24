//! Terrain tiles on the GPU: the vertex format, and the index buffers
//! every tile shares.
//!
//! A tile is a square grid of `GRID` vertices a side, in rows from the
//! south edge, each row west to east, followed by a skirt: a copy of each
//! edge's vertices pushed down into the ground, in the order south,
//! north, west, east. The skirt hides the cracks where a tile meets a
//! neighbour drawn at another level of detail.
//!
//! The grid can be drawn at full detail or thinned by a stride, and a
//! quadrant at a time, so that a tile can show the quarters that no finer
//! tile is covering.

use bytemuck::{Pod, Zeroable};

/// Vertices along each side of a tile.
pub const GRID: usize = 257;

/// The strides a tile can be drawn at: every vertex, every second, and
/// so on. Each divides a quadrant's width.
pub const STRIDES: [usize; 6] = [1, 2, 4, 8, 16, 32];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TerrainVertex {
    /// Relative to the tile's origin, m.
    pub position: [f32; 3],
    /// The surface normal, scaled to -127..127, then the fraction of
    /// water scaled to 0..127.
    pub normal_water: [i8; 4],
    /// Height above sea level, m.
    pub height: f32,
}

impl TerrainVertex {
    pub fn new(position: [f32; 3], normal: [f32; 3], water: f32, height: f32) -> TerrainVertex {
        let byte = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
        TerrainVertex {
            position,
            normal_water: [byte(normal[0]), byte(normal[1]), byte(normal[2]), byte(water)],
            height,
        }
    }
}

/// How many vertices a tile has, skirt included.
pub const VERTICES: usize = GRID * GRID + 4 * GRID;

/// Index of the grid vertex in column `i`, row `j`.
pub fn grid_vertex(i: usize, j: usize) -> usize {
    j * GRID + i
}

/// Index of the skirt vertex under the `n`th vertex of an edge: 0 south,
/// 1 north, 2 west, 3 east.
pub fn skirt_vertex(edge: usize, n: usize) -> usize {
    GRID * GRID + edge * GRID + n
}

/// Indices for drawing a tile at `stride`: its four quadrants one after
/// another, south-west, south-east, north-west, north-east, each the same
/// length and each with the skirt along its two outer edges.
pub fn indices(stride: usize) -> Vec<u32> {
    let half = (GRID - 1) / 2;
    let quad = |a: usize, b: usize, c: usize, d: usize| [a, b, d, a, d, c].map(|v| v as u32);
    [(0, 0), (1, 0), (0, 1), (1, 1)]
        .into_iter()
        .flat_map(|(east, north)| {
            let (i0, j0) = (east * half, north * half);
            let cells = move |from: usize| (from..from + half).step_by(stride);
            // The ground: two triangles a cell, wound anticlockwise seen
            // from above.
            let ground = cells(j0).flat_map(move |j| {
                cells(i0).flat_map(move |i| {
                    quad(
                        grid_vertex(i, j),
                        grid_vertex(i + stride, j),
                        grid_vertex(i, j + stride),
                        grid_vertex(i + stride, j + stride),
                    )
                })
            });
            // The skirt under the quadrant's southern or northern edge,
            // and under its western or eastern one.
            let (row, column) = (north * (GRID - 1), east * (GRID - 1));
            let along_row = cells(i0).flat_map(move |i| {
                quad(
                    grid_vertex(i, row),
                    grid_vertex(i + stride, row),
                    skirt_vertex(north, i),
                    skirt_vertex(north, i + stride),
                )
            });
            let along_column = cells(j0).flat_map(move |j| {
                quad(
                    grid_vertex(column, j),
                    grid_vertex(column, j + stride),
                    skirt_vertex(2 + east, j),
                    skirt_vertex(2 + east, j + stride),
                )
            });
            ground.chain(along_row).chain(along_column)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadrants_are_equal_and_cover_the_tile() {
        for stride in STRIDES {
            let indices = indices(stride);
            let cells = (GRID - 1) / 2 / stride;
            // Each quadrant: its cells, and a skirt along two edges.
            assert_eq!(indices.len(), 4 * 6 * (cells * cells + 2 * cells));
            assert!(indices.iter().all(|&v| (v as usize) < VERTICES));
            // The four corners of the tile are all used.
            for corner in [(0, 0), (GRID - 1, 0), (0, GRID - 1), (GRID - 1, GRID - 1)] {
                let v = grid_vertex(corner.0, corner.1) as u32;
                assert!(indices.contains(&v), "stride {stride} misses corner {corner:?}");
            }
        }
    }
}
