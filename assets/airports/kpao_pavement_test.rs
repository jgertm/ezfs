//! Palo Alto's pavement and paint as the page draws them: cut into the
//! tiles of roads (`paver`), and read back the way the terrain's shader
//! reads them (`road::grid`), against the description they were made
//! from (`kpao.pavement.json`).

use std::fs;

use glam::DVec2;
use landmark::pavement::{Pavement, kind};
use road::grid::{self, SIDE};
use road::tile::{FINE, Paint, RoadTile, UNITS};
use road::Surface;
use terrain::TileId;

fn pavement() -> Pavement {
    let path = "assets/airports/kpao.pavement.json";
    Pavement::from_json(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// The tiles of a level that hold any of the airport.
fn tiles(pavement: &Pavement, level: u8) -> Vec<RoadTile> {
    let [west, south, east, north] = pavement.bounds();
    let mut ids: Vec<TileId> = [[west, south], [east, south], [west, north], [east, north]]
        .iter()
        .map(|&[x, y]| {
            let (lat, lon) = pavement.geodetic(DVec2::new(x, y));
            TileId::containing(level, lat, lon)
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter().map(|id| built::tile(id).expect("a tile over the airport")).collect()
}

/// Where a point of the plan is in a tile: the shader's units.
fn units(tile: &RoadTile, pavement: &Pavement, p: DVec2) -> [f32; 2] {
    let (lat, lon) = pavement.geodetic(p);
    tile.place(lat, lon).map(|v| (v * SIDE as f64 / UNITS as f64) as f32)
}

/// Every point of a grid over the airport, `step` metres apart.
fn grid_over(pavement: &Pavement, step: f64) -> impl Iterator<Item = DVec2> {
    let [west, south, east, north] = pavement.bounds();
    let (columns, rows) = (((east - west) / step) as usize, ((north - south) / step) as usize);
    (0..rows).flat_map(move |j| (0..columns).map(move |i| DVec2::new(west + (i as f64 + 0.37) * step, south + (j as f64 + 0.71) * step)))
}

/// The rings of an area's version in the shader's units.
fn rings(version: &road::tile::Version) -> Vec<Vec<[f64; 2]>> {
    let to_units = SIDE as f64 / (UNITS as f64 * FINE as f64);
    version.rings.iter().map(|r| r.iter().map(|q| [q[0] as f64 * to_units, q[1] as f64 * to_units]).collect()).collect()
}

/// Whether a point is within `d` of a side of the rings.
fn near(rings: &[Vec<[f64; 2]>], p: [f64; 2], d: f64) -> bool {
    rings.iter().any(|r| {
        (0..r.len()).any(|k| {
            let (a, b) = (r[k], r[(k + 1) % r.len()]);
            let (u, e) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
            let t = ((u[0] * e[0] + u[1] * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0.0, 1.0);
            (u[0] - e[0] * t).hypot(u[1] - e[1] * t) < d
        })
    })
}

#[test]
fn the_tiles_hold_the_pavement_the_airport_has() {
    let pavement = pavement();
    let (mut paved, mut checked) = (0, 0);
    for tile in tiles(&pavement, 13) {
        assert_eq!(tile.areas.len(), pavement.areas.len());
        let table = grid::build(&tile);
        assert_eq!((table.dropped, table.unclear), (0, 0));
        let versions: Vec<Vec<Vec<[f64; 2]>>> = tile.areas[0].versions.iter().map(rings).collect();
        // Points on a grid of 1.3 m all over the airport, in the tile: the
        // table says what the outline does wherever the point is clear of
        // its sides, for pixels of every size.
        // Some 400,000 points, each against the outline's every side: on
        // every core.
        let points: Vec<DVec2> = grid_over(&pavement, 1.3).collect();
        let counted = laps::parallel::map(&points, |_, &p| {
            let (mut checked, mut paved) = (0usize, 0usize);
            let at = units(&tile, &pavement, p);
            if !(0.0..SIDE).contains(&at[0]) || !(0.0..SIDE).contains(&at[1]) {
                return (checked, paved);
            }
            let point = [at[0] as f64, at[1] as f64];
            for reach in [0.001f32, 0.03, 0.4, 3.0] {
                let (_, depth, _) = grid::cell_at(&table.words, at, reach);
                let version = tile.areas[0].versions.iter().position(|v| v.coarsest as usize <= depth).expect("a version for every depth");
                let truth = road::tile::inside(&versions[version], point);
                let found = grid::area_at(&table.words, at, reach) != 0;
                assert!(found == truth || near(&versions[version], point, 1e-3), "{p} in tile {:?} for a pixel of {reach} units, depth {depth}: {found}", tile.id);
                checked += 1;
                paved += truth as usize;
            }
            // A fragment on a triangle's edge at the tile's edge is shaded
            // where its pixel's middle is, which may be a hair outside the
            // tile: it is what is at the edge.
            for (axis, edge) in [(0, 0.0f32), (0, SIDE), (1, 0.0), (1, SIDE)] {
                if (at[axis] - edge).abs() < 2.0 {
                    let mut beyond = at;
                    beyond[axis] = edge + if edge == 0.0 { -2e-4 } else { 2e-4 };
                    let mut held = beyond;
                    held[axis] = held[axis].clamp(0.0, SIDE - 1e-3);
                    let (_, depth, _) = grid::cell_at(&table.words, held, 0.001);
                    let version = tile.areas[0].versions.iter().position(|v| v.coarsest as usize <= depth).unwrap();
                    let truth = road::tile::inside(&versions[version], [held[0] as f64, held[1] as f64]);
                    let found = grid::area_at(&table.words, beyond, 0.001) != 0;
                    assert!(found == truth || near(&versions[version], [held[0] as f64, held[1] as f64], 1e-3), "{beyond:?} beyond the edge of {:?}", tile.id);
                    checked += 1;
                }
            }
            // For the smallest pixels, the description itself, but where
            // a side is within the finest tolerance.
            let found = grid::surface_of(&table.words, grid::area_at(&table.words, at, 0.001));
            let want = pavement.paved(p).map(|kind| if kind == kind::CONCRETE { Surface::Concrete } else { Surface::Asphalt });
            let tolerance = grid::tolerance(13, grid::DEEPEST) / tile.metres(37.46)[1] / (UNITS as f64 / SIDE as f64);
            assert!(found == want || near(&versions[0], point, tolerance * 1.5), "{p}: {found:?} for {want:?}");
            (checked, paved)
        });
        checked += counted.iter().map(|c| c.0).sum::<usize>();
        paved += counted.iter().map(|c| c.1).sum::<usize>();
    }
    assert!(checked > 300_000 && paved > 50_000, "{checked} {paved}");
}

#[test]
fn the_tiles_hold_the_paint_the_airport_has() {
    let pavement = pavement();
    let bounds = |m: &landmark::pavement::Mark| {
        m.corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[0]), b[3].max(c[1])])
    };
    let (mut painted, mut marks) = (0, 0);
    for tile in tiles(&pavement, 13) {
        let table = grid::build(&tile);
        // Round every mark, on a grid of a fifth of its narrower side: the
        // uppermost mark there, clear of the edges of marks by more than
        // the lattice moves them, is what the table has.
        // Each mark by itself, on every core.
        let counted = laps::parallel::map(&pavement.marks, |_, mark| {
            let mut painted = 0usize;
            let [west, south, east, north] = bounds(mark);
            let c = mark.corners.map(DVec2::from_array);
            let step = ((c[1] - c[0]).length().min((c[2] - c[1]).length()) / 5.0).max(0.03);
            let others: Vec<_> = pavement.marks.iter().filter(|m| {
                let b = bounds(m);
                b[0] <= east + 0.5 && b[2] >= west - 0.5 && b[1] <= north + 0.5 && b[3] >= south - 0.5
            }).collect();
            let uppermost = |p: DVec2| others.iter().rposition(|m| m.contains(p));
            let mut inside_tile = false;
            let (columns, rows) = (((east - west + 0.4) / step) as usize, ((north - south + 0.4) / step) as usize);
            for j in 0..rows.min(400) {
                for i in 0..columns.min(400) {
                    let p = DVec2::new(west - 0.2 + (i as f64 + 0.5) * step, south - 0.2 + (j as f64 + 0.5) * step);
                    let at = units(&tile, &pavement, p);
                    if !(0.0..SIDE).contains(&at[0]) || !(0.0..SIDE).contains(&at[1]) {
                        continue;
                    }
                    inside_tile = true;
                    let truth = uppermost(p);
                    if [DVec2::X, DVec2::Y, -DVec2::X, -DVec2::Y].iter().any(|d| uppermost(p + *d * 0.02) != truth) {
                        continue;
                    }
                    let want = truth.map(|n| match others[n].kind {
                        kind::WHITE => Paint::White,
                        kind::YELLOW => Paint::Yellow,
                        _ => Paint::Black,
                    });
                    let found = grid::mark_at(&table.words, at, 0.001);
                    assert_eq!(found, want, "{p} in {:?}", tile.id);
                    painted += found.is_some() as usize;
                }
            }
            (painted, inside_tile)
        });
        painted += counted.iter().map(|c| c.0).sum::<usize>();
        marks += counted.iter().filter(|c| c.1).count();
    }
    assert!(marks >= pavement.marks.len() && painted > 10_000, "{marks} marks, {painted} points painted");
}


#[test]
fn coarser_outlines_have_fewer_corners_and_pave_the_same_ground() {
    let pavement = pavement();
    for level in [9u8, 11, 13] {
        for tile in tiles(&pavement, level) {
            let area = &tile.areas[0];
            let corners: Vec<usize> = area.versions.iter().map(|v| v.rings.iter().map(Vec::len).sum()).collect();
            assert!(corners.windows(2).all(|w| w[0] > w[1]) && corners.len() > 2, "level {level}: {corners:?} corners, finest first");
            // Of points every 3 m over the airport, those paved by one
            // version and not by the finest are few, and fewer the finer
            // the version: within its tolerance of a side, or in a hole
            // too small for it to keep.
            let finest = rings(&area.versions[0]);
            for version in &area.versions[1..] {
                let coarse = rings(version);
                let points: Vec<DVec2> = grid_over(&pavement, 3.0).collect();
                let all = points.len();
                let differing = laps::parallel::map(&points, |_, &p| {
                    let at = units(&tile, &pavement, p);
                    let point = [at[0] as f64, at[1] as f64];
                    road::tile::inside(&coarse, point) != road::tile::inside(&finest, point)
                })
                .into_iter()
                .filter(|differs| *differs)
                .count();
                let tolerance = grid::tolerance(level, version.coarsest as usize);
                let share = differing as f64 / all as f64;
                assert!(share < 0.004 * tolerance.max(1.0), "level {level}, depth {}: {differing} of {all} points differ from the finest", version.coarsest);
            }
        }
    }
}
