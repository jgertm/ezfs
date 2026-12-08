//! What a turning part's blades are like, measured from its triangles:
//! for drawing them as what the eye sees of blades turning faster than
//! it can follow, the time-average of the blades over each frame.
//!
//! A rotor is a node that spins (`Kind::Spin`) and has blades: seen
//! along its axis, some radius of it is covered only in part. A wheel,
//! whole at every radius, is not one. Nothing about any one aircraft's
//! propeller is assumed: the blades' count, width, sweep, pitch and
//! colour all come from the mesh the model's build made, so a
//! propeller, a pair of them or a helicopter's rotor are found alike.
//!
//! The node's triangles are laid flat along the axis onto a polar grid
//! (`ROWS` radii by `COLUMNS` angles), each cell taking the middle of
//! the blade's thickness there (the mean of the two faces' heights
//! along the axis) and its material. The hub is the radii covered all
//! round; the blades are the radii beyond it covered in part, as runs of
//! cells, one a blade. Each of `BANDS` equal bands from the root to the
//! tip then says how wide a blade is there, where the first blade's
//! middle is (a scimitar blade's middle moves round with radius), how
//! it lies across the plane of rotation (its pitch, as how far its
//! surface rises along the axis per unit across) and what it is made
//! of. Seen along the axis that is exact to the grid; seen at a slant a
//! blade is taken as the flat plate its pitch says (`Band::slope`).

use glam::{Vec2, Vec3};

use crate::{Kind, Model};

/// Equal bands from a rotor's root to its tip.
pub const BANDS: usize = 24;

/// The grid the blades are measured on.
const ROWS: usize = 128;
const COLUMNS: usize = 2048;

/// Blades span at least this many rows.
const MIN_ROWS: usize = 8;

/// A row is the hub where at least this share of it is covered.
const HUB: f32 = 0.999;

/// A rotor: a spinning node with blades.
#[derive(Clone, Debug, PartialEq)]
pub struct Rotor {
    /// Index into `Model::nodes`.
    pub node: usize,
    /// The way it turns positively, right-handed about this unit vector
    /// in the node's axes: its articulation's axis times its sense.
    pub axis: Vec3,
    /// Square to the axis, in the node's axes: where angles about it are
    /// measured from, towards `axis.cross(first)`.
    pub first: Vec3,
    /// The plane of rotation, through the blades' middles: how far along
    /// the axis from the node's origin, m.
    pub plane: f32,
    pub blades: u32,
    /// Where the blades come out of the hub and where they end, m from the
    /// axis.
    pub root: f32,
    pub tip: f32,
    /// `BANDS` of them, from the root to the tip, each measured at its
    /// middle.
    pub bands: Vec<Band>,
}

/// A rotor's blades at one radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// The angle one blade covers seen along the axis, rad.
    pub width: f32,
    /// Where the first blade's middle is, rad from `Rotor::first` the way
    /// it turns, at the rotor's rest.
    pub centre: f32,
    /// How far the blade's middle rises along the axis per metre across
    /// it the way it turns: the tangent of its pitch, with a sign.
    pub slope: f32,
    /// How far the blade's middle is along the axis from the plane, m.
    pub offset: f32,
    /// Index into `Model::materials`: what most of it is made of.
    pub material: usize,
}

/// Whether a triangle of a rotor's node, its corners in the node's
/// axes, is of its blades rather than its hub: whether it reaches out
/// past the root by a twentieth of the blade. A blade's own triangles
/// inside the hub are hidden by it either way.
pub fn is_blade(rotor: &Rotor, corners: impl IntoIterator<Item = Vec3>) -> bool {
    let beyond = rotor.root + 0.05 * (rotor.tip - rotor.root);
    corners.into_iter().any(|p| (p - rotor.axis * p.dot(rotor.axis)).length() > beyond)
}

/// What the grid holds in a cell.
#[derive(Clone, Copy, Default)]
struct Cell {
    hits: u32,
    along: f32,
    material: usize,
}

/// Every rotor of a model, in the order of its nodes: as measured when
/// the model was read.
pub fn rotors(model: &Model) -> Vec<Rotor> {
    model.rotors.clone()
}

/// Measures every rotor of a model, in the order of its nodes. It draws
/// every triangle of a rotor on a grid: `Model::rotors` holds the result.
pub(crate) fn measured(model: &Model) -> Vec<Rotor> {
    model
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(node, n)| {
            let a = n.articulation.as_ref().filter(|a| a.kind == Kind::Spin)?;
            measure(model, node, a.axis.normalize() * a.sense.signum())
        })
        .collect()
}

/// The angle of `p` about the origin, from 0 to 2 pi.
fn angle(p: Vec2) -> f32 {
    p.y.atan2(p.x).rem_euclid(std::f32::consts::TAU)
}

/// The nearest a segment comes to the origin.
fn nearest(a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = (-a.dot(d) / d.dot(d).max(1e-12)).clamp(0.0, 1.0);
    (a + d * t).length()
}

fn measure(model: &Model, node: usize, axis: Vec3) -> Option<Rotor> {
    let mesh = model.nodes[node].mesh?;
    let first = axis.any_orthonormal_vector();
    let second = axis.cross(first);
    // Each corner: across, along the axis.
    let flat = |p: Vec3| (Vec2::new(p.dot(first), p.dot(second)), p.dot(axis));
    let triangles: Vec<([(Vec2, f32); 3], usize)> = model.meshes[mesh]
        .primitives
        .iter()
        .flat_map(|p| p.indices.chunks_exact(3).map(move |t| ([0, 1, 2].map(|i| flat(p.positions[t[i] as usize])), p.material)))
        .collect();
    let reach = triangles.iter().flat_map(|(t, _)| t.iter().map(|c| c.0.length())).fold(0.0, f32::max);
    if reach <= 0.0 {
        return None;
    }
    let dr = reach / ROWS as f32;
    let dt = std::f32::consts::TAU / COLUMNS as f32;
    // Where each column points: the same for every triangle and row.
    let towards: Vec<Vec2> = (0..COLUMNS)
        .map(|c| {
            let theta = (c as f32 + 0.5) * dt;
            Vec2::new(theta.cos(), theta.sin())
        })
        .collect();
    let mut grid = vec![Cell::default(); ROWS * COLUMNS];
    for (corners, material) in &triangles {
        let [p0, p1, p2] = corners.map(|c| c.0);
        let area = (p1 - p0).perp_dot(p2 - p0);
        // Edge on seen along the axis: it covers nothing.
        if area.abs() < 1e-10 {
            continue;
        }
        let inside = |p: Vec2| {
            let w0 = (p2 - p1).perp_dot(p - p1) / area;
            let w1 = (p0 - p2).perp_dot(p - p2) / area;
            let w2 = 1.0 - w0 - w1;
            (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0).then_some([w0, w1, w2])
        };
        let far = p0.length().max(p1.length()).max(p2.length());
        let (near, columns) = if inside(Vec2::ZERO).is_some() {
            (0.0, (0, COLUMNS as i64))
        } else {
            // The angles the corners span, unwrapped about the first's.
            let a0 = angle(p0);
            let span = |p: Vec2| {
                let d = (angle(p) - a0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                a0 + d
            };
            let (a1, a2) = (span(p1), span(p2));
            let (low, high) = (a0.min(a1).min(a2), a0.max(a1).max(a2));
            (
                nearest(p0, p1).min(nearest(p1, p2)).min(nearest(p2, p0)),
                ((low / dt).floor() as i64, (high / dt).ceil() as i64 + 1),
            )
        };
        let rows = ((near / dr).floor() as usize).min(ROWS - 1)..((far / dr).ceil() as usize).min(ROWS);
        for row in rows {
            let r = (row as f32 + 0.5) * dr;
            for column in columns.0..columns.1 {
                let c = column.rem_euclid(COLUMNS as i64) as usize;
                let p = Vec2::new(r * towards[c].x, r * towards[c].y);
                if let Some(w) = inside(p) {
                    let cell = &mut grid[row * COLUMNS + c];
                    cell.hits += 1;
                    cell.along += w[0] * corners[0].1 + w[1] * corners[1].1 + w[2] * corners[2].1;
                    cell.material = *material;
                }
            }
        }
    }
    let row = |i: usize| &grid[i * COLUMNS..(i + 1) * COLUMNS];
    let share = |i: usize| row(i).iter().filter(|c| c.hits > 0).count() as f32 / COLUMNS as f32;
    let outer = (0..ROWS).rev().find(|&i| share(i) > 0.0)?;
    // The hub: the rows covered all round, out from the axis.
    let hub = (0..=outer).take_while(|&i| share(i) >= HUB).count();
    let root_row = if hub > 0 { hub } else { (0..=outer).find(|&i| share(i) > 0.0)? };
    if root_row > outer {
        return None;
    }
    let (root, tip) = (root_row as f32 * dr, (outer + 1) as f32 * dr);
    // The runs of covered cells along a row, round the circle: where each
    // starts and how many cells it has.
    let runs = |i: usize| -> Vec<(usize, usize)> {
        let cells = row(i);
        let Some(gap) = cells.iter().position(|c| c.hits == 0) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut k = 0;
        while k < COLUMNS {
            let c = (gap + k) % COLUMNS;
            if cells[c].hits > 0 {
                let start = c;
                let mut n = 0;
                while k < COLUMNS && cells[(gap + k) % COLUMNS].hits > 0 {
                    n += 1;
                    k += 1;
                }
                out.push((start, n));
            } else {
                k += 1;
            }
        }
        out
    };
    // As many blades as most rows between the root and the tip have runs.
    let mut counts = std::collections::BTreeMap::<usize, usize>::new();
    for i in root_row..=outer {
        *counts.entry(runs(i).len()).or_default() += 1;
    }
    let (blades, rows_apart) = counts.iter().filter(|(n, _)| **n > 0).max_by_key(|(_, rows)| **rows).map(|(n, rows)| (*n, *rows))?;
    // Blades, not a wheel whose middle is open or a hub with holes: most
    // of what is beyond the hub is its blades, apart.
    // A wheel's polygon pokes a corner into its outermost row: blades
    // are more than a few rows long.
    if blades < 2 || outer + 1 - root_row < MIN_ROWS || 2 * rows_apart < outer + 1 - root_row {
        return None;
    }
    let spacing = std::f32::consts::TAU / blades as f32;
    // Each band from the rows within it that show every blade apart.
    let band_rows = |b: usize| {
        let from = root + (tip - root) * b as f32 / BANDS as f32;
        let to = root + (tip - root) * (b + 1) as f32 / BANDS as f32;
        let middle = |i: usize| (i as f32 + 0.5) * dr;
        let within: Vec<usize> = (root_row..=outer).filter(|&i| middle(i) >= from && middle(i) < to).collect();
        if within.is_empty() {
            // A band narrower than a row: the row it lies in.
            vec![((from + to) / 2.0 / dr).floor().clamp(root_row as f32, outer as f32) as usize]
        } else {
            within
        }
    };
    let mut measured: Vec<Option<(f32, f32, f32, f32, usize)>> = Vec::new();
    for b in 0..BANDS {
        let (mut width, mut n_width) = (0.0, 0.0);
        // The blades' middles, folded onto one blade by turning the
        // circle by the blade count: their mean direction.
        let mut fold = Vec2::ZERO;
        let mut materials = std::collections::BTreeMap::<usize, usize>::new();
        let mut cells = Vec::new();
        for i in band_rows(b) {
            let r = (i as f32 + 0.5) * dr;
            let found = runs(i);
            if found.len() != blades {
                continue;
            }
            for &(start, n) in &found {
                let middle = (start as f32 + n as f32 / 2.0) * dt;
                width += n as f32 * dt;
                n_width += 1.0;
                let folded = middle * blades as f32;
                fold += Vec2::new(folded.cos(), folded.sin());
                for k in 0..n {
                    let c = (start + k) % COLUMNS;
                    let cell = &row(i)[c];
                    let theta = (c as f32 + 0.5) * dt;
                    let off = (theta - middle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    cells.push((r * off, cell.along / cell.hits as f32));
                    *materials.entry(cell.material).or_default() += 1;
                }
            }
        }
        if n_width == 0.0 || cells.is_empty() {
            measured.push(None);
            continue;
        }
        let centre = fold.y.atan2(fold.x) / blades as f32;
        let mean = cells.iter().map(|c| c.1).sum::<f32>() / cells.len() as f32;
        let (sxy, sxx) = cells.iter().fold((0.0, 0.0), |(sxy, sxx), (x, y)| (sxy + x * (y - mean), sxx + x * x));
        let material = materials.iter().max_by_key(|(_, n)| **n).map(|(m, _)| *m)?;
        measured.push(Some((width / n_width, centre, sxy / sxx.max(1e-12), mean, material)));
    }
    // A band no row of which shows the blades apart (where they overlap,
    // near the root, or past the tip's last row) takes its neighbour's.
    let known: Vec<usize> = (0..BANDS).filter(|&b| measured[b].is_some()).collect();
    if known.is_empty() {
        return None;
    }
    let filled: Vec<_> = (0..BANDS)
        .map(|b| {
            let nearest = known.iter().min_by_key(|&&k| k.abs_diff(b)).copied().expect("some band is known");
            measured[nearest].expect("a known band")
        })
        .collect();
    let plane = filled.iter().map(|m| m.3).sum::<f32>() / BANDS as f32;
    // The first blade's middle, unwrapped from band to band so that a
    // blade that sweeps round is one blade.
    let mut bands: Vec<Band> = Vec::with_capacity(BANDS);
    for m in &filled {
        let mut centre = m.1;
        if let Some(last) = bands.last() {
            centre += ((last.centre - centre) / spacing).round() * spacing;
        }
        bands.push(Band {
            width: m.0.min(spacing),
            centre,
            slope: m.2,
            offset: m.3 - plane,
            material: m.4,
        });
    }
    Some(Rotor {
        node,
        axis,
        first,
        plane,
        blades: blades as u32,
        root,
        tip,
        bands,
    })
}
