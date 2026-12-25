//! Palo Alto's pavement and paint as meshes laid on the ground
//! (`landmark_paving`), each level held to the ground it lies on, to the
//! description it was made from (`kpao.pavement.json`), to the airport
//! as measured, and to the terrain the page may draw under it.

use std::fs;
use std::path::PathBuf;

use glam::{DVec2, DVec3};
use landmark::airport::Airport;
use landmark::pavement::{Pavement, kind};
use landmark_ground::Ground;
use landmark_paving::{Paving, Vertex, drawn};
use terrain::{Surface, TileId};

/// The tolerances the levels are made at: `aerodrome`'s.
const TOLERANCES: [f64; 5] = [0.1, 0.4, 1.6, 6.4, 25.6];

/// The finest level of the terrain the airport is laid on.
const LEAF: u8 = 13;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn pavement() -> Pavement {
    Pavement::from_json(&read("assets/airports/kpao.pavement.json")).unwrap()
}

fn airport() -> Airport {
    Airport::from_json(&read("assets/airports/kpao_airport.airport.json")).unwrap()
}

fn levels() -> Vec<Paving> {
    (0..TOLERANCES.len())
        .map(|n| {
            let path = format!("assets/airports/kpao.{n}.pav");
            Paving::decode(&fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
        })
        .collect()
}

fn ground() -> Ground {
    let dirs: Vec<PathBuf> = fs::read_dir("assets/terrain")
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("bay_area_"))
        .collect();
    Ground::new(&dirs, LEAF).unwrap()
}

/// A vertex where it is: ECEF, and latitude, longitude in degrees and
/// height.
fn placed(origin: DVec3, v: &Vertex) -> (DVec3, f64, f64, f64) {
    let p = origin + glam::Vec3::from_array(v.position).as_dvec3();
    let g = geodesy::from_ecef(p);
    (p, g.lat.to_degrees(), g.lon.to_degrees(), g.height)
}

/// A level's triangles: their corners in ECEF, with their kind.
fn triangles(level: &Paving) -> Vec<([DVec3; 3], u8)> {
    level
        .chunks
        .iter()
        .flat_map(|c| {
            c.indices.chunks_exact(3).map(move |t| ([t[0], t[1], t[2]].map(|i| placed(c.origin, &c.vertices[i as usize]).0), c.vertices[t[0] as usize].kind))
        })
        .collect()
}

/// Where a point is on the finest terrain's lattice, in cells.
fn lattice(lat: f64, lon: f64) -> DVec2 {
    let cell = TileId::size_at(LEAF) / 256.0;
    DVec2::new((lon + 180.0) / cell, (lat + 90.0) / cell)
}

#[test]
fn the_finest_level_is_the_finest_ground_and_lies_in_its_triangles() {
    let (levels, ground) = (levels(), ground());
    let level = &levels[0];
    let mut worst = 0.0f64;
    for chunk in &level.chunks {
        let places: Vec<(DVec3, f64, f64, f64)> = chunk.vertices.iter().map(|v| placed(chunk.origin, v)).collect();
        for &(_, lat, lon, height) in &places {
            worst = worst.max((height - ground.height(lat, lon).unwrap()).abs());
        }
        // Every triangle is within one triangle of the terrain's lattice:
        // the one its middle is in.
        for t in chunk.indices.chunks_exact(3) {
            let uv = [t[0], t[1], t[2]].map(|i| {
                let (_, lat, lon, _) = places[i as usize];
                lattice(lat, lon)
            });
            let middle = (uv[0] + uv[1] + uv[2]) / 3.0;
            let (cell, f) = (middle.floor(), middle - middle.floor());
            let upper = f.y > f.x;
            for p in uv {
                let q = p - cell;
                // To a millimetre: what 32-bit positions hold.
                let e = 1e-4;
                let inside = q.x >= -e && q.y >= -e && q.x <= 1.0 + e && q.y <= 1.0 + e && if upper { q.y >= q.x - e } else { q.x >= q.y - e };
                assert!(inside, "a triangle of the finest level crosses the terrain's lattice at {p:?}");
            }
        }
    }
    // A tenth of a millimetre is what 32-bit positions a kilometre from
    // their origin hold.
    assert!(worst < 0.002, "the finest level is up to {worst} m off the finest ground");
}

#[test]
fn coarser_levels_never_sink_into_the_ground_and_float_by_half_their_tolerance_at_most() {
    let (levels, ground) = (levels(), ground());
    for (level, tolerance) in levels.iter().zip(TOLERANCES).skip(1) {
        let (mut below, mut above) = (0.0f64, 0.0f64);
        for (corners, _) in triangles(level) {
            let g = corners.map(geodesy::from_ecef);
            let uv = g.map(|g| lattice(g.lat.to_degrees(), g.lon.to_degrees()));
            // At every sample of the finest ground within the triangle.
            let (lo, hi) = (uv[0].min(uv[1]).min(uv[2]), uv[0].max(uv[1]).max(uv[2]));
            let area = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]);
            if area.abs() < 1e-12 {
                continue;
            }
            for j in lo.y.ceil() as i64..=hi.y.floor() as i64 {
                for i in lo.x.ceil() as i64..=hi.x.floor() as i64 {
                    let p = DVec2::new(i as f64, j as f64);
                    let w = [(uv[2] - uv[1]).perp_dot(p - uv[1]) / area, (uv[0] - uv[2]).perp_dot(p - uv[2]) / area, (uv[1] - uv[0]).perp_dot(p - uv[0]) / area];
                    if w.iter().any(|&w| w < -1e-9) {
                        continue;
                    }
                    let plane = w[0] * g[0].height + w[1] * g[1].height + w[2] * g[2].height;
                    let cell = TileId::size_at(LEAF) / 256.0;
                    let finest = ground.height(p.y * cell - 90.0, p.x * cell - 180.0).unwrap();
                    below = below.max(finest - plane);
                    above = above.max(plane - finest);
                }
            }
        }
        println!("level of {tolerance} m: up to {below:.4} m below the finest ground and {above:.3} m above it, {} m above as it says", level.error);
        assert!(below < 0.002, "the level of {tolerance} m sinks {below} m into the ground");
        assert!(above <= tolerance / 2.0 + 0.002, "the level of {tolerance} m floats {above} m over the ground");
    }
}

/// The airfield is flat but for its banks, so a level that is coarse
/// wherever the ground lets it has half the triangles of the one before.
#[test]
fn a_level_is_coarse_wherever_the_ground_is_flat() {
    let counts: Vec<usize> = levels().iter().map(|level| level.triangles()).collect();
    println!("triangles by level: {counts:?}");
    assert!(2 * counts[1] <= counts[0], "the level of 0.4 m has {} triangles of the finest's {}", counts[1], counts[0]);
    assert!(2 * counts[2] <= counts[1], "the level of 1.6 m has {} triangles of the finer one's {}", counts[2], counts[1]);
}

/// The plan area of a level's triangles of pavement, and of its paint,
/// and the paint's triangles in the plan.
fn areas(pavement: &Pavement, level: &Paving) -> (f64, f64, Vec<[DVec2; 3]>) {
    let (mut paved, mut paint, mut painted) = (0.0, 0.0, Vec::new());
    for (corners, kind) in triangles(level) {
        let p = corners.map(|c| pavement.plan_of(c));
        let a = (p[1] - p[0]).perp_dot(p[2] - p[0]) / 2.0;
        if kind::paved(kind) {
            paved += a
        } else {
            paint += a;
            painted.push(p);
        }
    }
    (paved, paint, painted)
}

/// Points spread evenly over a triangle: the middles of the 64 small
/// triangles of its sides cut in eight.
fn spread(t: [DVec2; 3]) -> Vec<DVec2> {
    let mut out = Vec::new();
    for i in 0..8 {
        for j in 0..8 - i {
            let at = |a: f64, b: f64| t[0] + (t[1] - t[0]) * (a / 8.0) + (t[2] - t[0]) * (b / 8.0);
            let (i, j) = (i as f64, j as f64);
            out.push((at(i, j) + at(i + 1.0, j) + at(i, j + 1.0)) / 3.0);
            if i + j < 7.0 {
                out.push((at(i + 1.0, j) + at(i + 1.0, j + 1.0) + at(i, j + 1.0)) / 3.0);
            }
        }
    }
    out
}

/// The area of the marks on what `made` paves, from points spread over
/// each: paint is only on pavement.
fn paint_on_pavement(made: &landmark_paving::Drawn) -> f64 {
    let mut area = 0.0;
    for mark in &made.marks {
        let c = mark.corners.map(DVec2::from_array);
        for t in [[c[0], c[1], c[2]], [c[0], c[2], c[3]]] {
            let points = spread(t);
            let on = points.iter().filter(|p| made.paved(**p)).count() as f64 / points.len() as f64;
            area += (t[1] - t[0]).perp_dot(t[2] - t[0]) / 2.0 * on;
        }
    }
    area
}

#[test]
fn each_level_paves_what_the_description_does_and_paints_its_marks() {
    let (pavement, levels) = (pavement(), levels());
    let described: f64 = pavement.areas.iter().map(|a| a.area()).sum();
    let marks: f64 = pavement.marks.iter().map(|m| landmark::pavement::twice_area(&m.corners) / 2.0).sum();
    for (k, (level, tolerance)) in levels.iter().zip(TOLERANCES).enumerate() {
        let (paved, paint, paint_triangles) = areas(&pavement, level);
        // A level that is the coarser one's mesh draws that one's
        // outline; one that is the finer one's, the finer one's.
        let source = (0..=k).find(|&j| levels[j].chunks == level.chunks).unwrap();
        let made = drawn(&pavement, TOLERANCES[source], source == 0);
        let meant: f64 = made.areas.iter().map(|a| a.area()).sum();
        let painted = paint_on_pavement(&made);
        println!(
            "level of {tolerance} m: {} triangles, {paved:.0} m² paved of {described:.0} described ({:+.2}%), {paint:.1} m² of paint of {marks:.1}, {} marks of {}",
            level.triangles(),
            100.0 * (paved / described - 1.0),
            made.marks.len(),
            pavement.marks.len()
        );
        // What the level draws, to a hundredth of a percent: the cut
        // loses nothing.
        assert!((paved / meant - 1.0).abs() < 1e-4, "level of {tolerance} m: {paved} m² of {meant}");
        // The paint on the pavement, to the share points spread over
        // each mark find it (64 to a half of a mark: a 2% estimate where
        // a straightened outline crosses paint), and none off it.
        assert!((paint / painted - 1.0).abs() < 0.02, "level of {tolerance} m: {paint} m² of paint of {painted}");
        for t in paint_triangles.into_iter().filter(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() / 2.0 > 1e-4) {
            let middle = (t[0] + t[1] + t[2]) / 3.0;
            assert!(made.paved(middle), "level of {tolerance} m: paint at {middle} is off the pavement");
        }
    }
    // At the finest level, the fitted outline must preserve the surveyed area within 0.5 percent.
    // Paint must stay within the area of the surveyed markings.
    let (paved, paint, _) = areas(&pavement, &levels[0]);
    assert!((paved / described - 1.0).abs() < 5e-3 && paint <= marks, "the finest level paves {paved} m² of {described}, and paints {paint} m² of {marks}");
}

#[test]
fn what_a_level_leaves_out_fades_in_the_level_before() {
    let levels = levels();
    for (k, level) in levels.iter().enumerate() {
        let fades: Vec<f32> = level.chunks.iter().flat_map(|c| c.vertices.iter().map(|v| v.fade)).filter(|f| *f > 0.0).collect();
        // Gone by the time a level that leaves it out is drawn: where a
        // pixel is the next different level's tolerance (a level that is
        // the finer one, sharing its file, fades for the one after).
        let next = (k + 1..levels.len()).find(|&j| levels[j].chunks != level.chunks);
        match next {
            Some(j) => assert!(fades.iter().all(|&f| (f as f64 - TOLERANCES[j]).abs() < TOLERANCES[j] * 1e-3), "level {k}: {fades:?}"),
            None => assert!(fades.is_empty(), "the coarsest level fades {} vertices", fades.len()),
        }
    }
}

#[test]
fn a_taxiway_is_in_every_level_it_is_wider_than_a_pixel_of() {
    let (pavement, airport) = (pavement(), airport());
    let made: Vec<_> = TOLERANCES.iter().enumerate().map(|(k, &t)| drawn(&pavement, t, k == 0)).collect();
    for taxiway in &airport.taxiways {
        let line: Vec<DVec2> = taxiway.line.iter().map(|p| DVec2::from_array(*p)).collect();
        // Points every 5 m along the line, moved onto the middle of the
        // pavement the survey found under it.
        let mut points = Vec::new();
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let right = (b - a).perp().normalize_or_zero() * -1.0;
            let n = ((b - a).length() / 5.0).ceil().max(1.0) as usize;
            points.extend((0..n).map(|k| a + (b - a) * (k as f64 / n as f64) + right * taxiway.offset.unwrap_or(0.0)));
        }
        let shares: Vec<f64> = made.iter().map(|m| points.iter().filter(|p| m.paved(**p)).count() as f64 / points.len().max(1) as f64).collect();
        println!(
            "{:?} {:?}, {}: paved under its line {:?}",
            taxiway.kind,
            taxiway.name,
            taxiway.width.map_or("width unsurveyed".into(), |w| format!("{w:.1} m wide")),
            shares.iter().map(|s| format!("{:.0}%", 100.0 * s)).collect::<Vec<_>>()
        );
        // Where the survey has its width, it is in every level whose
        // pixel is narrower than half of it, as the finest has it.
        if let Some(width) = taxiway.width {
            for (k, &tolerance) in TOLERANCES.iter().enumerate() {
                if tolerance <= width / 2.0 {
                    assert!(shares[k] >= shares[0] - 0.1, "{:?} {:?}, {width:.1} m wide, is {:.0}% paved at {tolerance} m and {:.0}% at the finest", taxiway.kind, taxiway.name, 100.0 * shares[k], 100.0 * shares[0]);
                }
            }
        }
    }
}

#[test]
fn the_terrain_drawn_under_the_pavement_is_within_the_window() {
    // The terrain drawn at a coarser level than the finest stands at
    // most this many pixels above the finest ground under the pavement,
    // where the page draws that level: from where its samples are four
    // pixels apart (`app/src/terrain_view.rs`), so a height h is
    // 4 h / spacing pixels. With `FLAT_ENOUGH` for the strides within a
    // level, it is what `pavement.wgsl`'s `WINDOW_PIXELS` allows for.
    let (levels, ground) = (levels(), ground());
    let tiles = |level: u8, lat: f64, lon: f64| -> f64 {
        let id = TileId::containing(level, lat, lon);
        ground.tile(id).unwrap_or_else(|| panic!("no tile {id:?}")).height(lat, lon)
    };
    for level in 8..LEAF {
        let spacing = TileId::size_at(level).to_radians() * geodesy::WGS84.a / 256.0;
        let mut worst = 0.0f64;
        for chunk in &levels[0].chunks {
            for v in &chunk.vertices {
                let (_, lat, lon, _) = placed(chunk.origin, v);
                worst = worst.max(tiles(level, lat, lon) - ground.height(lat, lon).unwrap());
            }
        }
        let pixels = 4.0 * worst / spacing;
        println!("terrain level {level}, samples {spacing:.0} m apart: up to {worst:.2} m above the finest ground under the pavement, {pixels:.3} pixels where it is drawn");
        assert!(pixels <= 1.0, "level {level}: {pixels} pixels");
    }
}

#[test]
fn every_triangle_of_pavement_covers_its_middle() {
    // What the shader makes of a triangle's distances where a pixel is a
    // point: inside every line of a pair, or of either pair at a corner
    // where the outline turns in (`pavement.wgsl`).
    for (n, level) in levels().iter().enumerate() {
        let mut bare = 0;
        let mut total = 0;
        for chunk in &level.chunks {
            for t in chunk.indices[..chunk.paint as usize].chunks_exact(3) {
                let v = [t[0], t[1], t[2]].map(|i| chunk.vertices[i as usize]);
                // A fringe outside the outline, pushed out by the vertex
                // shader, is meant to be bare in its middle.
                if v.iter().any(|v| v.push != [0.0; 3]) {
                    continue;
                }
                let e: [f32; 4] = std::array::from_fn(|k| (v[0].edges[k] + v[1].edges[k] + v[2].edges[k]) / 3.0);
                // To a millimetre: a sliver at a corner of the lattice, on the
                // outline, is as near its line as its corners are rounded.
                let inside = |e: f32| e >= -1e-3;
                let (first, second) = (inside(e[0]) && inside(e[2]), inside(e[1]) && inside(e[3]));
                let covered = if v[0].union { first || second } else { first && second };
                total += 1;
                if !covered {
                    bare += 1;
                }
            }
        }
        assert_eq!(bare, 0, "level {n}: {bare} of {total} triangles of pavement leave their middle bare");
    }
}

#[test]
fn fringes_are_blurred_and_the_pavement_has_no_seams() {
    type At = [u32; 3];
    for (n, level) in levels().iter().enumerate() {
        let mut unlined = 0;
        let mut open = 0;
        let mut total = 0;
        for chunk in &level.chunks {
            let at = |i: u32| chunk.vertices[i as usize].position.map(f32::to_bits);
            let mut sides: std::collections::HashMap<(At, At), u32> = std::collections::HashMap::new();
            let mut outline: std::collections::HashSet<(At, At)> = std::collections::HashSet::new();
            let key = |a: At, b: At| if a <= b { (a, b) } else { (b, a) };
            for t in chunk.indices[..chunk.paint as usize].chunks_exact(3) {
                let v = [t[0], t[1], t[2]].map(|i| chunk.vertices[i as usize]);
                if v.iter().any(|v| v.push != [0.0; 3]) {
                    // A fringe fades by the lines of the side it is out of.
                    if v.iter().all(|v| v.edges.iter().all(|&e| e >= 4000.0)) {
                        unlined += 1;
                    }
                    // Its inner side is the outline's.
                    let inner: Vec<u32> = (0..3).filter(|&k| v[k].push == [0.0; 3]).map(|k| t[k]).collect();
                    if inner.len() == 2 {
                        outline.insert(key(at(inner[0]), at(inner[1])));
                    }
                    continue;
                }
                // A triangle with a corner twice (a corner of the
                // clipping) draws nothing and is no side's other. One
                // whose corners are in a line is: it closes a T, its long
                // side the other of the two short ones' others.
                if (0..3).any(|k| at(t[k]) == at(t[(k + 1) % 3])) {
                    continue;
                }
                for k in 0..3 {
                    *sides.entry(key(at(t[k]), at(t[(k + 1) % 3]))).or_default() += 1;
                }
            }
            // Each triangle is in one square of its chunk: the page draws
            // squares beside each other at different levels.
            for t in chunk.indices.chunks_exact(3) {
                for axis in 0..2 {
                    let along = [0, 1, 2].map(|k| chunk.vertices[t[k] as usize].grid[axis] / landmark_paving::SQUARE as f32);
                    let (low, high) = along.iter().fold((f32::MAX, f32::MIN), |(low, high), &x| (low.min(x), high.max(x)));
                    assert!(high <= (low + 1e-3).floor() + 1.0 + 1e-3, "level {n}: a triangle from {low} to {high} squares");
                }
            }
            // Every side of the pavement's own triangles is another's, to
            // the last bit, or the outline's, or on the chunk's edge.
            // A chunk is a block of its tile (`BLOCK`): its edges are
            // the block's.
            let (block, blocks) = (landmark_paving::BLOCK as f32, landmark_paving::BLOCKS);
            let low = [(chunk.block % blocks) as f32 * block, (chunk.block / blocks) as f32 * block];
            let on_edge = |a: At| {
                let g = chunk.vertices.iter().find(|v| v.position.map(f32::to_bits) == a).unwrap().grid;
                g.iter().zip(low).any(|(&c, low)| (c - low).abs() < 1e-3 || (c - low - block).abs() < 1e-3)
            };
            if std::env::var_os("SHOW").is_some() {
                let grid = |a: At| chunk.vertices.iter().find(|v| v.position.map(f32::to_bits) == a).unwrap().grid;
                for (side, _) in sides.iter().filter(|(side, count)| **count == 1 && !outline.contains(*side) && !(on_edge(side.0) && on_edge(side.1))).take(8) {
                    println!("open: {:?} {:?}", grid(side.0), grid(side.1));
                }
            }
            // Shorter than a centimetre, a gap is under a pixel from
            // anywhere a camera can be.
            let length = |(a, b): &(At, At)| (glam::Vec3::from_array(a.map(f32::from_bits)) - glam::Vec3::from_array(b.map(f32::from_bits))).length();
            total += sides.len();
            open += sides.iter().filter(|(side, count)| **count == 1 && !outline.contains(*side) && !(on_edge(side.0) && on_edge(side.1)) && length(side) >= 0.01).count();
        }
        assert_eq!(unlined, 0, "level {n}: {unlined} triangles of fringe with no line to fade by");
        // What is left: where the outline runs along a line of the
        // lattice, unblurred, and points a few millimetres apart worked
        // out two ways near a corner of the lattice.
        println!("level {n}: {open} sides of {total} that no other has, inside the pavement");
        // The coarsest level is drawn from 18 km, where a pixel is 25 m.
        if n + 1 < TOLERANCES.len() {
            assert!(open * 1000 <= total, "level {n}: {open} sides of the pavement's triangles that no other has, inside it");
        }
    }
}

/// The runway's two edges in the finest level's outline, against the
/// FAA's record of runway 13/31: 2,443 by 70 ft (`kpao.runways.json`,
/// from the record). Every 10 m along it, but for 100 m at either end,
/// the paved width across its line; where a taxiway joins and the
/// pavement runs on, more than 5 m wider than published, left out. The
/// fitted outline (`landmark_paving::fitted`) must be as wide as
/// published, within a metre, and no less so than the trace it was
/// fitted to; and each edge straight: its offsets about their own
/// least-squares line along the runway, root mean square, within half of
/// what the fit may move an edge (0.375 m), and no further from straight
/// than the trace's by more than 5 cm.
#[test]
fn the_runway_s_edges_are_straight_and_as_wide_as_published() {
    let (pavement, airport) = (pavement(), airport());
    let line = airport.runways[0].line();
    let published = 70.0 * 0.3048;
    let fitted = drawn(&pavement, TOLERANCES[0], true);
    // Each side's offset from the line, m, where the pavement there stops.
    let edges = |paved: &dyn Fn(DVec2) -> bool| -> Vec<(f64, f64, f64)> {
        let mut out = Vec::new();
        let mut station = 100.0;
        while station < line.length - 100.0 {
            let reach = |sign: f64| {
                let mut off = 0.0;
                while off < 40.0 && paved(line.at(station, sign * (off + 0.02))) {
                    off += 0.02;
                }
                off
            };
            let (left, right) = (reach(-1.0), reach(1.0));
            if (left + right - published).abs() < 5.0 {
                out.push((station, left, right));
            }
            station += 10.0;
        }
        out
    };
    let measured = |name: &str, paved: &dyn Fn(DVec2) -> bool| -> (f64, f64) {
        let e = edges(paved);
        let mut widths: Vec<f64> = e.iter().map(|(_, l, r)| l + r).collect();
        widths.sort_by(f64::total_cmp);
        let width = widths[widths.len() / 2];
        // Each edge's wander about its own line along the runway.
        let wander = |side: usize| {
            let points: Vec<(f64, f64)> = e.iter().map(|&(s, l, r)| (s, if side == 0 { l } else { r })).collect();
            let n = points.len() as f64;
            let (ms, mo) = (points.iter().map(|p| p.0).sum::<f64>() / n, points.iter().map(|p| p.1).sum::<f64>() / n);
            let slope = points.iter().map(|p| (p.0 - ms) * (p.1 - mo)).sum::<f64>() / points.iter().map(|p| (p.0 - ms).powi(2)).sum::<f64>();
            (points.iter().map(|p| (p.1 - mo - slope * (p.0 - ms)).powi(2)).sum::<f64>() / n).sqrt()
        };
        let wander = (wander(0) + wander(1)) / 2.0;
        println!("{name}: {} stations, {width:.2} m wide of {published:.2} published, edges wander {wander:.3} m", e.len());
        (width, wander)
    };
    let (traced_width, traced_wander) = measured("the trace", &|p| pavement.paved(p).is_some());
    let (width, wander) = measured("fitted", &|p| fitted.paved(p));
    assert!((width - published).abs() < 1.0, "the fitted runway is {width} m wide of {published}");
    assert!((width - published).abs() <= (traced_width - published).abs() + 0.05, "fitted {width} m against the trace's {traced_width} m, of {published}");
    assert!(wander < 0.375 && wander <= traced_wander + 0.05, "the fitted edges wander {wander} m, the trace's {traced_wander} m");
}

/// The far field (`kpao.far`) against the finest level's mesh: as much
/// paved, within a fifth of a percent, and as much paint, within one
/// percent (each counted at 64 points a texel of 2 m, against triangles
/// summed exactly); and its far mesh holds all of it, its triangles over
/// every texel with any pavement.
#[test]
fn the_far_field_paves_and_paints_what_the_mesh_does() {
    let (pavement, levels) = (pavement(), levels());
    let far = landmark_paving::far_field::FarField::decode(&fs::read("assets/airports/kpao.far").unwrap()).unwrap();
    let (paved, paint, _) = areas(&pavement, &levels[0]);
    let [far_paved, _, white, yellow] = far.areas();
    println!("far field: {far_paved:.0} m² paved of the mesh's {paved:.0}, {:.0} m² of paint of {paint:.0}", white + yellow);
    assert!((far_paved / paved - 1.0).abs() < 2e-3, "the far field paves {far_paved} m² of {paved}");
    assert!(((white + yellow) / paint - 1.0).abs() < 1e-2, "the far field paints {} m² of {paint}", white + yellow);
    let mesh = Paving::decode(&fs::read("assets/airports/kpao.far.pav").unwrap()).unwrap();
    let covered: Vec<[DVec2; 3]> = triangles(&mesh).into_iter().map(|(corners, _)| corners.map(|c| pavement.plan_of(c))).collect();
    let inside = |p: DVec2| covered.iter().any(|t| (0..3).all(|k| (t[(k + 1) % 3] - t[k]).perp_dot(p - t[k]) >= -1e-6) || (0..3).all(|k| (t[(k + 1) % 3] - t[k]).perp_dot(p - t[k]) <= 1e-6));
    let mut missed = 0;
    for y in 0..far.height {
        for x in 0..far.width {
            if far.levels[0][(y * far.width + x) as usize][0] > 0 {
                let middle = DVec2::new(far.west + (x as f64 + 0.5) * far.texel, far.south + (y as f64 + 0.5) * far.texel);
                if !inside(middle) {
                    missed += 1;
                }
            }
        }
    }
    assert_eq!(missed, 0, "{missed} texels with pavement have no far mesh under them");
}
