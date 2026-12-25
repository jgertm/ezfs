//! Terrain tiles on the GPU: the vertex format, and the index buffers
//! every tile shares.
//!
//! A tile is a square grid of `GRID` vertices a side, in rows from the
//! south edge, each row west to east, followed by skirts: a copy of each
//! edge's vertices pushed down into the ground, in the order south,
//! north, west, east, then the same under the lines between the quadrants,
//! the middle row and the middle column.
//!
//! The grid can be drawn at full detail or thinned by a stride, and a
//! quadrant at a time, so that a tile can show the quarters that no finer
//! tile is covering, each at its own stride. Skirts hide the cracks where
//! a tile meets a neighbour drawn at another level of detail, and where a
//! quadrant meets one drawn at another stride.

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
    /// water scaled to 0..127, or below 0 the ground's cover
    /// (`terrain::Tile::cover_at`).
    pub normal_water: [i8; 4],
    /// Height above sea level, m.
    pub height: f32,
}

impl TerrainVertex {
    pub fn new(position: [f32; 3], normal: [f32; 3], water: f32, height: f32) -> TerrainVertex {
        TerrainVertex {
            position,
            normal_water: [byte(normal[0]), byte(normal[1]), byte(normal[2]), byte(water)],
            height,
        }
    }
}

/// A number from -1 to 1 as a byte from -127 to 127, to the nearest and
/// a half away from zero: `(v.clamp(-1.0, 1.0) * 127.0).round() as i8`
/// without `f32::round`, which is a call in the page and this is not.
/// What is past the whole part is exact at this size.
pub fn byte(v: f32) -> i8 {
    let scaled = v.clamp(-1.0, 1.0) * 127.0;
    let whole = scaled as i32;
    let past = scaled - whole as f32;
    (whole + (past >= 0.5) as i32 - (past <= -0.5) as i32) as i8
}

/// How many vertices a tile has, skirts included.
pub const VERTICES: usize = GRID * GRID + 6 * GRID;

/// Index of the grid vertex in column `i`, row `j`.
pub fn grid_vertex(i: usize, j: usize) -> usize {
    j * GRID + i
}

/// Index of the skirt vertex under the `n`th vertex of an edge: 0 south,
/// 1 north, 2 west, 3 east, then the lines between the quadrants: 4 the
/// middle row, 5 the middle column.
pub fn skirt_vertex(edge: usize, n: usize) -> usize {
    GRID * GRID + edge * GRID + n
}

/// Where vertex `index` is on the tile's grid, column and row: a skirt's
/// is the edge's it hangs under (terrain.wgsl's `grid_of`).
pub fn grid_of(index: usize) -> (usize, usize) {
    if index < GRID * GRID {
        return (index % GRID, index / GRID);
    }
    let (edge, n) = ((index - GRID * GRID) / GRID, (index - GRID * GRID) % GRID);
    let (last, middle) = (GRID - 1, (GRID - 1) / 2);
    match edge {
        0 => (n, 0),
        1 => (n, last),
        2 => (0, n),
        3 => (last, n),
        4 => (n, middle),
        _ => (middle, n),
    }
}

/// The water's shares of a vertex, as the vertex holds them, out of 127,
/// above which its fragments have some water, and at and above which
/// they are all water (`smoothstep(0.35, 0.65, water)` in
/// terrain.wgsl).
const WET_FROM: f32 = 0.35 * 127.0;
const WET_ALL: f32 = 0.65 * 127.0;

/// How much of a quadrant of a tile is water: some of its fragments,
/// and all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuadrantWater {
    pub some: bool,
    pub all: bool,
}

/// How much water each quadrant of a tile (south-west, south-east,
/// north-west, north-east, as `indices` draws them) has, from the
/// vertices of the finest triangles it is drawn with: one with water on
/// it, and so fragments with some; and none without all of it. A
/// quadrant that is all water is drawn as water alone, one that is
/// partly water has its triangles sorted (`split_triangles`).
pub fn water_of_quadrants(vertices: &[TerrainVertex]) -> [QuadrantWater; 4] {
    let middle = (GRID - 1) / 2;
    let mut water = [QuadrantWater { some: false, all: true }; 4];
    for (index, vertex) in vertices.iter().enumerate() {
        let share = f32::from(vertex.normal_water[3]);
        let (i, j) = grid_of(index);
        for (quadrant, (east, north)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
            let across = if east { i >= middle } else { i <= middle };
            let up = if north { j >= middle } else { j <= middle };
            if across && up {
                water[quadrant].some |= share > WET_FROM;
                water[quadrant].all &= share >= WET_ALL;
            }
        }
    }
    water
}

/// A tile's triangles where it is partly water, sorted by how much:
/// those all water (`indices[..open]`), those with none
/// (`indices[open..land]`), and the shore's, part of each
/// (`indices[land..]`): each drawn with a shader of its own, so that land
/// and open water are not held to the registers of the shore's, which
/// has both (render::gpu, `Shores`).
#[derive(Clone, Debug, PartialEq)]
pub struct SplitTriangles {
    pub indices: Vec<u32>,
    pub open: u32,
    pub land: u32,
}

/// What is under a triangle (`triangle_waters`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriangleWater {
    Open,
    Land,
    Shore,
}

/// What is under each of `triangles` (some of `indices`, whole cells and
/// three indices a triangle) by the water at the tile's samples, `shares`
/// (`TerrainVertex::normal_water[3]` of each vertex), about them. The
/// terrain's fragment reads the water from the tile's samples, mipmapped
/// (terrain.wgsl, `tile_surface`), not from the triangle's vertices: a
/// triangle is all water where every sample within its own width of it,
/// around it, has all of it, and has none where none of those has any. A
/// triangle is drawn about a pixel wide, so the level a fragment reads is
/// no coarser than that.
pub fn triangle_waters(triangles: &[u32], wet: &WetSamples) -> Vec<TriangleWater> {
    // The two triangles of a cell are on the same columns and rows, those
    // between the first's first and last vertices: one answer for both.
    triangles
        .chunks_exact(6)
        .flat_map(|cell| {
            let ((i0, j0), (i1, j1)) = (grid_of(cell[0] as usize), grid_of(cell[2] as usize));
            let width = (i1 - i0).max(j1 - j0).max(1);
            let (from, to) = ((i0.saturating_sub(width), j0.saturating_sub(width)), ((i1 + width).min(GRID - 1), (j1 + width).min(GRID - 1)));
            let water = match wet.within(from, to) {
                (0, _) => TriangleWater::Open,
                (_, 0) => TriangleWater::Land,
                _ => TriangleWater::Shore,
            };
            [water; 2]
        })
        .collect()
}

/// How many of a tile's samples up to each column and row are not all
/// water, and how many have some: the samples of any rectangle are
/// counted from its four corners, whatever its size.
pub struct WetSamples {
    /// The samples south and west of each corner between them, the first
    /// count in the low half of a number and the second in the high one.
    /// A tile has more samples than a half holds, but a sum that wraps
    /// still gives the differences, and no triangle's rectangle has so many.
    sums: Vec<u32>,
}

impl WetSamples {
    const SIDE: usize = GRID + 1;

    pub fn new(shares: &[i8]) -> WetSamples {
        let mut sums = vec![0u32; Self::SIDE * Self::SIDE];
        for (j, row) in shares[..GRID * GRID].chunks_exact(GRID).enumerate() {
            let (south, north) = sums[j * Self::SIDE..][..2 * Self::SIDE].split_at_mut(Self::SIDE);
            let mut along = 0u32;
            for ((share, south), north) in row.iter().zip(&south[1..]).zip(&mut north[1..]) {
                let share = f32::from(*share);
                along += u32::from(share < WET_ALL) | u32::from(share > WET_FROM) << 16;
                *north = south.wrapping_add(along);
            }
        }
        WetSamples { sums }
    }

    /// The samples from column and row `from` to `to`, both among them,
    /// that are not all water, and those with some.
    fn within(&self, from: (usize, usize), to: (usize, usize)) -> (u32, u32) {
        let at = |i: usize, j: usize| self.sums[j * Self::SIDE + i];
        let (i, j) = (to.0 + 1, to.1 + 1);
        let both = at(i, j).wrapping_sub(at(from.0, j)).wrapping_sub(at(i, from.1)).wrapping_add(at(from.0, from.1));
        (both & 0xffff, both >> 16)
    }
}

/// Sorts the triangles of `lists`, each with its `triangle_waters`.
pub fn split_triangles(lists: &[(&[u32], &[TriangleWater])]) -> SplitTriangles {
    let mut indices = Vec::with_capacity(lists.iter().map(|(triangles, _)| triangles.len()).sum());
    let [open, land, _] = [TriangleWater::Open, TriangleWater::Land, TriangleWater::Shore].map(|water| {
        for (triangles, waters) in lists {
            indices.extend(triangles.chunks_exact(3).zip(*waters).filter(|(_, w)| **w == water).flat_map(|(triangle, _)| [triangle[0], triangle[1], triangle[2]]));
        }
        indices.len() as u32
    });
    SplitTriangles { indices, open, land }
}

/// `indices` at each of `STRIDES`.
pub fn index_lists() -> &'static [Vec<u32>] {
    static LISTS: std::sync::OnceLock<Vec<Vec<u32>>> = std::sync::OnceLock::new();
    LISTS.get_or_init(|| STRIDES.iter().map(|&stride| indices(stride)).collect())
}

/// Indices for drawing a tile at `stride`: its four quadrants one after
/// another, south-west, south-east, north-west, north-east, each the same
/// length and each with a skirt along all four of its edges. Quadrants
/// next to each other may be drawn at different strides, and a tile next
/// to one at another level of detail: where their edges do not meet,
/// the skirts fill the gap.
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
            // And under the quadrant's edges with its neighbours in the
            // tile: the middle row and the middle column.
            let inner_row = cells(i0).flat_map(move |i| {
                quad(grid_vertex(i, half), grid_vertex(i + stride, half), skirt_vertex(4, i), skirt_vertex(4, i + stride))
            });
            let inner_column = cells(j0).flat_map(move |j| {
                quad(grid_vertex(half, j), grid_vertex(half, j + stride), skirt_vertex(5, j), skirt_vertex(5, j + stride))
            });
            ground.chain(along_row).chain(along_column).chain(inner_row).chain(inner_column)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_byte_is_rounded_as_round_does() {
        let plain = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
        // Numbers of every size and sign, a prime apart in their bits,
        // and the three about every half between two bytes.
        let spread = (0..u32::MAX / 4099).map(|n| f32::from_bits(n * 4099));
        let halves = (-255..=255).flat_map(|k| {
            let half = k as f32 / 254.0;
            [half.next_down(), half, half.next_up()]
        });
        for v in spread.chain(halves).chain([f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0]) {
            assert_eq!(byte(v), plain(v), "{v:e}");
        }
    }

    #[test]
    fn quadrants_are_equal_and_cover_the_tile() {
        for stride in STRIDES {
            let indices = indices(stride);
            let cells = (GRID - 1) / 2 / stride;
            // Each quadrant: its cells, and a skirt along four edges.
            assert_eq!(indices.len(), 4 * 6 * (cells * cells + 4 * cells));
            assert!(indices.iter().all(|&v| (v as usize) < VERTICES));
            // The four corners of the tile are all used.
            for corner in [(0, 0), (GRID - 1, 0), (0, GRID - 1), (GRID - 1, GRID - 1)] {
                let v = grid_vertex(corner.0, corner.1) as u32;
                assert!(indices.contains(&v), "stride {stride} misses corner {corner:?}");
            }
        }
    }

    /// What is under each triangle, sample by sample.
    fn plain_waters(triangles: &[u32], shares: &[i8]) -> Vec<TriangleWater> {
        let water = |triangle: &[u32]| {
            let at = [0, 1, 2].map(|n| grid_of(triangle[n] as usize));
            let span = |of: [usize; 3]| (of[0].min(of[1]).min(of[2]), of[0].max(of[1]).max(of[2]));
            let ((i0, i1), (j0, j1)) = (span(at.map(|a| a.0)), span(at.map(|a| a.1)));
            let width = (i1 - i0).max(j1 - j0).max(1);
            // The least and the most water of the samples about it.
            let (mut least, mut most) = (i8::MAX, i8::MIN);
            for j in j0.saturating_sub(width)..=(j1 + width).min(GRID - 1) {
                for &share in &shares[grid_vertex(i0.saturating_sub(width), j)..=grid_vertex((i1 + width).min(GRID - 1), j)] {
                    (least, most) = (least.min(share), most.max(share));
                }
            }
            if f32::from(least) >= WET_ALL {
                TriangleWater::Open
            } else if f32::from(most) <= WET_FROM {
                TriangleWater::Land
            } else {
                TriangleWater::Shore
            }
        };
        triangles.chunks_exact(3).map(water).collect()
    }

    /// The running sums give each triangle what its samples do, one by
    /// one: on tiles all of one kind, whose sums are the largest, on
    /// shores, and on samples with no order to them.
    #[test]
    fn a_triangles_water_is_that_of_every_sample_about_it() {
        let mixed = |i: usize, j: usize| ((i * 7919 + j * 104_729) ^ (i * j)) % 128;
        let kinds: [&dyn Fn(usize, usize) -> i8; 6] = [
            &|_, _| 0,
            &|_, _| 127,
            // Between some and all of it.
            &|_, _| 64,
            &|i, j| if (i as i32 - 90).pow(2) + (j as i32 - 140).pow(2) < 3000 { 127 } else { -40 },
            &|i, j| if mixed(i, j) == 0 { 60 } else { 127 },
            &|i, j| mixed(i / 16, j / 16) as i8,
        ];
        for (kind, share) in kinds.into_iter().enumerate() {
            let shares: Vec<i8> = (0..VERTICES).map(grid_of).map(|(i, j)| share(i, j)).collect();
            let wet = WetSamples::new(&shares);
            for (stride, triangles) in STRIDES.iter().zip(index_lists()) {
                assert!(triangle_waters(triangles, &wet) == plain_waters(triangles, &shares), "kind {kind}, stride {stride}");
            }
        }
    }

    /// A quadrant's triangles sorted by their water: each where its
    /// vertices put it, and every one of them once.
    #[test]
    fn a_quadrants_triangles_are_sorted_by_their_water() {
        let mut shares = vec![0i8; VERTICES];
        // Water east of column 100, a shore across columns 98 to 102.
        for index in 0..VERTICES {
            let (i, _) = grid_of(index);
            let share = ((i as f32 - 98.0) / 4.0).clamp(0.0, 1.0);
            shares[index] = TerrainVertex::new([0.0; 3], [0.0, 0.0, 1.0], share, 0.0).normal_water[3];
        }
        for stride in STRIDES {
            let all = indices(stride);
            let per = all.len() / 4;
            let quadrant = &all[..per];
            let split = split_triangles(&[(quadrant, &triangle_waters(quadrant, &WetSamples::new(&shares)))]);
            let (open, land) = (split.open as usize, split.land as usize);
            // All water from column 101 on, none to column 99: a triangle
            // is held to the samples a triangle's width about it.
            let columns = |t: &[u32]| {
                let i: Vec<usize> = t.iter().map(|&v| grid_of(v as usize).0).collect();
                let (lo, hi) = (*i.iter().min().unwrap(), *i.iter().max().unwrap());
                let j: Vec<usize> = t.iter().map(|&v| grid_of(v as usize).1).collect();
                let width = (hi - lo).max(j.iter().max().unwrap() - j.iter().min().unwrap()).max(1);
                (lo.saturating_sub(width), hi + width)
            };
            for t in split.indices[..open].chunks_exact(3) {
                assert!(columns(t).0 >= 101, "{t:?} at {:?}", columns(t));
            }
            for t in split.indices[open..land].chunks_exact(3) {
                assert!(columns(t).1 <= 99, "{t:?} at {:?}", columns(t));
            }
            for t in split.indices[land..].chunks_exact(3) {
                let (lo, hi) = columns(t);
                assert!(hi >= 100 && lo <= 100, "{t:?} at {:?}", (lo, hi));
            }
            // Coarse triangles reach the shore from further off: at
            // stride 32 none in the quadrant is a width from it.
            assert!((open > 0 || stride > 8) && land > open && split.indices.len() > land, "stride {stride}: {open} {land} {}", split.indices.len());
            let sorted = |t: &[u32]| {
                let mut t: Vec<[u32; 3]> = t.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
                t.sort();
                t
            };
            assert_eq!(sorted(&split.indices), sorted(quadrant));
        }
    }

    /// A quadrant is all water when every vertex it draws has all of it,
    /// at the share at and above which a fragment is all water.
    #[test]
    fn a_quadrant_is_all_water_when_every_vertex_is() {
        let at = |share: f32| TerrainVertex::new([0.0; 3], [0.0, 0.0, 1.0], share, 0.0);
        let mut vertices = vec![at(0.65); VERTICES];
        assert!(water_of_quadrants(&vertices).iter().all(|q| q.some && q.all));
        // One vertex short of it, on the middle row: the two quadrants
        // that share it are not.
        let middle = (GRID - 1) / 2;
        vertices[grid_vertex(10, middle)] = at(0.64);
        let all = water_of_quadrants(&vertices).map(|q| q.all);
        assert_eq!(all, [false, true, false, true]);
        // A skirt's vertex counts as the edge's it hangs under.
        vertices[grid_vertex(10, middle)] = at(0.65);
        vertices[skirt_vertex(3, 200)] = at(0.0);
        assert_eq!(water_of_quadrants(&vertices).map(|q| q.all), [true, true, true, false]);
    }

    /// A quadrant that draws a vertex with water on it, at any stride,
    /// is drawn as water; and at every vertex, a quadrant is so where
    /// its finest triangles reach it and not elsewhere.
    #[test]
    fn the_quadrants_with_water_are_those_that_draw_it() {
        let quadrant = |indices: &[u32], q: usize| {
            let per = indices.len() / 4;
            let mut used = vec![false; VERTICES];
            for &v in &indices[q * per..(q + 1) * per] {
                used[v as usize] = true;
            }
            used
        };
        let finest = indices(1);
        let used: Vec<Vec<bool>> = (0..4).map(|q| quadrant(&finest, q)).collect();
        let coarser: Vec<Vec<Vec<bool>>> = STRIDES[1..].iter().map(|&stride| (0..4).map(|q| quadrant(&indices(stride), q)).collect()).collect();
        let dry = TerrainVertex::new([0.0; 3], [0.0, 0.0, 1.0], 0.0, 0.0);
        let mut vertices = vec![dry; VERTICES];
        let some = |vertices: &[TerrainVertex]| water_of_quadrants(vertices).map(|q| q.some);
        assert_eq!(some(&vertices), [false; 4]);
        assert!(water_of_quadrants(&vertices).iter().all(|q| !q.all));
        // Every grid vertex near the quadrants' edges and a lattice of
        // the rest, and every skirt's.
        let middle = (GRID - 1) / 2;
        let near = |i: usize| i <= 1 || i + 2 >= GRID || i.abs_diff(middle) <= 1 || i % 37 == 0;
        for index in (0..VERTICES).filter(|&v| v >= GRID * GRID || near(v % GRID) && near(v / GRID)) {
            vertices[index] = TerrainVertex::new([0.0; 3], [0.0, 0.0, 1.0], 0.36, 0.0);
            let wet = some(&vertices);
            for q in 0..4 {
                assert_eq!(wet[q], used[q][index], "vertex {index}, quadrant {q}");
                for stride in &coarser {
                    assert!(wet[q] || !stride[q][index], "vertex {index}, quadrant {q}");
                }
            }
            // Water at the share below which a fragment has none is none.
            vertices[index] = TerrainVertex::new([0.0; 3], [0.0, 0.0, 1.0], 0.35, 0.0);
            assert_eq!(some(&vertices), [false; 4], "vertex {index}");
            vertices[index] = dry;
        }
    }
}
