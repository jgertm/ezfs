//! Exact synchronous comparisons; timings are CPU build times, never FPS.
#[path = "../src/fetch.rs"]
mod fetch;
#[path = "../src/heightfield.rs"]
mod heightfield;
mod heightfield_oracle;

use glam::DVec3;
use render::{HEIGHTFIELD_SIZE as N, Heightfield};
use std::{collections::HashSet, time::Instant};
use terrain::{GRID, Geoid, Index, Tile, TileId, Tiles};

fn at(north: f64, east: f64) -> DVec3 {
    sim::geodesy::to_ecef(sim::geodesy::Geodetic {
        lat: 37.801f64.to_radians() + north / 6.37e6,
        lon: -122.4715f64.to_radians() + east / 5.0e6,
        height: 1000.0,
    })
}
fn bits(v: DVec3) -> [u64; 3] {
    v.to_array().map(f64::to_bits)
}
fn equal(a: &Heightfield, b: &Heightfield) {
    for (a, b) in [(a.origin, b.origin), (a.east, b.east), (a.north, b.north), (a.up, b.up)] {
        assert_eq!(bits(a), bits(b));
    }
    assert_eq!(a.radius.to_bits(), b.radius.to_bits());
    assert_eq!(
        a.heights.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        b.heights.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(
        a.fetch.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        b.fetch.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(a.marine, b.marine);
}
fn geodetic_positions(f: &Heightfield, level: usize) -> HashSet<[u64; 2]> {
    (0..N * N)
        .map(|k| {
            let g = sim::geodesy::from_ecef(Heightfield::position(f.origin, f.east, f.north, f.up, f.radius, level, k % N, k / N));
            [g.lat.to_degrees().to_bits(), g.lon.to_degrees().to_bits()]
        })
        .collect()
}
fn positions(f: &Heightfield, level: usize) -> HashSet<[u64; 3]> {
    (0..N * N)
        .map(|k| bits(Heightfield::position(f.origin, f.east, f.north, f.up, f.radius, level, k % N, k / N)))
        .collect()
}

#[test]
fn moving_grids_have_overlap_but_no_identical_samples() {
    let tiles = Tiles::new(Index::new(vec![]).unwrap());
    let geoid = Geoid::from_fn(1, |lat, lon| lat.sin() + lon.cos());
    let base = heightfield::build(at(0.0, 0.0), &tiles, &geoid, DVec3::ZERO);
    let previous = [positions(&base, 0), positions(&base, 1)];
    let previous_geodetic = [geodetic_positions(&base, 0), geodetic_positions(&base, 1)];
    // A cell, exact nominal recenter distance, diagonal, latitude change,
    // and return to the original anchor. All comparisons retain signed zero.
    for (north, east) in [(0.0, 60.0), (0.0, 1920.0), (1920.0, 1920.0), (1920.0, 0.0), (0.0, 0.0)] {
        let result = heightfield::build(at(north, east), &tiles, &geoid, DVec3::ZERO);
        equal(&result, &heightfield_oracle::build(at(north, east), &tiles, &geoid, DVec3::ZERO));
        for level in 0..2 {
            let count = positions(&result, level).intersection(&previous[level]).count();
            let geodetic = geodetic_positions(&result, level).intersection(&previous_geodetic[level]).count();
            let extent = N as f64 * render::HEIGHTFIELD_SPACING[level] / 2.0;
            let spatial = (0..N * N)
                .filter(|&k| {
                    let p = Heightfield::position(result.origin, result.east, result.north, result.up, result.radius, level, k % N, k / N) - base.origin;
                    p.dot(base.east).abs() < extent && p.dot(base.north).abs() < extent
                })
                .count();
            eprintln!(
                "overlap exact_lat_lon={geodetic} projected_inside={spatial} north={north} east={east} level={level} exact_positions={count}/{}",
                N * N
            );
            assert_eq!(geodetic, count);
            assert_eq!(count, if north == 0.0 && east == 0.0 { N * N } else { 0 });
        }
    }
}

fn tile(id: TileId, height: f32, wet: bool) -> Tile {
    Tile::new(
        id,
        (0..GRID * GRID).map(|k| height + (k % GRID) as f32 * 0.01),
        (0..GRID * GRID).map(|k| if wet && k % GRID < GRID * 3 / 4 { 1.0 } else { 0.0 }),
    )
}
#[test]
fn reversals_wind_and_stream_revisions_match_every_bit() {
    let id = TileId::containing(8, 37.801, -122.4715);
    let mut tiles = Tiles::new(Index::new(vec![terrain::testing::set("patch", 8, 8, 8, &[(id.x, id.y)])]).unwrap());
    let geoid = Geoid::from_fn(1, |lat, lon| lat.sin() + lon.cos());
    let mut prior = None;
    for (revision, reason) in ["initial", "arrival", "replacement", "eviction", "return"].into_iter().enumerate() {
        match revision {
            1 => tiles.insert(tile(id, 10.0, true)),
            2 => tiles.insert(tile(id, 80.0, false)),
            3 => tiles.remove(id),
            _ => {}
        }
        for (step, (north, east)) in [(0.0, 0.0), (0.0, 2000.0), (0.0, 4000.0), (0.0, 2000.0), (0.0, 0.0)].into_iter().enumerate() {
            for wind in [DVec3::ZERO, DVec3::new(3.0, -4.0, 0.0), DVec3::new(-3.0, 4.0, 0.0), DVec3::new(0.0, 1e-7, 0.0)] {
                let start = Instant::now();
                let result = heightfield::build(at(north, east), &tiles, &geoid, wind);
                let candidate = start.elapsed();
                let start = Instant::now();
                let oracle = heightfield_oracle::build(at(north, east), &tiles, &geoid, wind);
                let reference = start.elapsed();
                equal(&result, &oracle);
                if step == 0 && wind == DVec3::ZERO {
                    if let Some(old) = &prior {
                        if revision == 1 || revision == 2 || revision == 3 {
                            assert_ne!(result.heights, *old);
                        }
                    }
                    prior = Some(result.heights.clone());
                }
                eprintln!(
                    "build reason={reason} revision={revision} east={east} wind={wind:?} candidate_ms={:.3} oracle_ms={:.3} cross_build_reused=0 shared_geodetic={}",
                    candidate.as_secs_f64() * 1000.0,
                    reference.as_secs_f64() * 1000.0,
                    if wind.truncate().length() >= 1e-6 { N * N } else { 0 }
                );
            }
        }
    }
}

/// Explicitly run against a prepared site's actual terrain. I/O and oracle
/// comparisons are outside measured builds. ABBA alternates order per turn.
#[test]
#[ignore]
fn loaded_abba() {
    let root = std::path::PathBuf::from(std::env::var("SITE_ROOT").unwrap());
    let site = site::Site::open(&root, &std::fs::read_to_string(root.join("native/site_tars.txt")).unwrap()).unwrap();
    let index = Index::from_json(&String::from_utf8(site.read("assets/terrain/terrain.json").unwrap()).unwrap()).unwrap();
    let geoid = Geoid::decode(&site.read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    let mut tiles = Tiles::new(index);
    let paths = std::fs::read_to_string(std::env::var("TERRAIN_SNAPSHOT").unwrap()).unwrap();
    for path in paths.lines() {
        tiles.insert(terrain::decode(&site.read(path).unwrap()).unwrap());
    }
    let wind = sim::atmosphere::Weather::wind_from(300f64.to_radians(), 5.0 * 0.514444);
    let id = tiles.finest_loaded(37.801, -122.4715).unwrap().id;
    let mut previous_heights = None;
    for (revision, reason) in ["loaded", "eviction", "replacement"].into_iter().enumerate() {
        // Remove and replace a tile actually selected by a sample, so a
        // numerically irrelevant revision cannot masquerade as coverage.
        if revision == 1 {
            tiles.remove(id);
        }
        if revision == 2 {
            tiles.insert(tile(id, 900.0, true));
        }
        for (turn, east) in [0.0, 2000.0, 4000.0, 2000.0, 0.0].into_iter().enumerate() {
            let mut reference = Vec::new();
            let mut candidate = Vec::new();
            let mut oracle = None;
            for which in [false, true, true, false] {
                let start = Instant::now();
                let field = if which {
                    heightfield::build(at(0.0, east), &tiles, &geoid, wind)
                } else {
                    heightfield_oracle::build(at(0.0, east), &tiles, &geoid, wind)
                };
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                if which {
                    candidate.push(ms);
                } else {
                    reference.push(ms);
                }
                if let Some(old) = &oracle {
                    equal(&field, old);
                } else {
                    oracle = Some(field);
                }
            }
            if turn == 0 {
                let heights = &oracle.as_ref().unwrap().heights;
                if let Some(old) = &previous_heights {
                    assert_ne!(heights, old, "revision must change actual heights");
                }
                previous_heights = Some(heights.clone());
            }
            eprintln!(
                "loaded reason={reason} revision={revision} turn={turn} east={east} reference_ms={reference:?} candidate_ms={candidate:?} cross_build_reused=0 shared_geodetic={}",
                N * N
            );
        }
    }
}
