//! Holds what is drawn of Palo Alto's airport, its plan, its sheet of
//! pavement and paint and what stands on it at every level of detail,
//! to the description they were made from, to the FAA's figures and its
//! marking standard, and to a flight: an aircraft that rolls the length
//! of the runway on the terrain the simulator draws, on pavement all
//! the way.

use std::cell::RefCell;
use std::fs;

use built::index;
use glam::{DVec2, DVec3, Vec2};
use landmark::aerodrome::{Plan, character};
use landmark::airport::{Airport, RoofKind};
use landmark::faa::FOOT;
use landmark::girder::Basis;
use landmark::index::{Entry, Index, left_out};
use landmark::mesh::{Mesh, Model, material};
use landmark::paint::{self, Sheet, kind};
use session::flight::Flight;
use session::pilot::{self, FRAME, Wanted, World};
use sim::{Aircraft, Earth};
use terrain::{Geoid, TileId, Tiles};

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn airport() -> Airport {
    Airport::from_json(&read("assets/airports/kpao_airport.airport.json")).unwrap()
}

fn plan() -> Plan {
    Plan::from_json(&read("assets/airports/kpao.plan.json")).unwrap()
}

fn entry() -> Entry {
    let index = Index::from_json(&read("assets/landmarks/landmarks.json")).unwrap();
    index.landmarks.into_iter().find(|l| l.name == "PALO ALTO airport").expect("the airport is listed")
}

fn sheet() -> Sheet {
    let paint = entry().paint.expect("the airport has a sheet");
    let bytes = fs::read(&paint.path).unwrap_or_else(|e| panic!("{}: {e}", paint.path));
    assert_eq!((bytes.len() as u64, landmark::index::digest(&bytes)), (paint.bytes, paint.digest));
    let sheet = Sheet::decode(&bytes).unwrap();
    assert_eq!(sheet.shapes.len() as u64, paint.shapes);
    sheet
}

/// Every level as the page reads it: finest first.
fn levels() -> Vec<(f64, Mesh)> {
    entry()
        .levels
        .iter()
        .map(|level| {
            let bytes = fs::read(&level.path).unwrap_or_else(|e| panic!("{}: {e}", level.path));
            assert_eq!(bytes.len() as u64, level.bytes, "{}", level.path);
            assert_eq!(landmark::index::digest(&bytes), level.digest, "{}", level.path);
            let mesh = Model::decode(&bytes).unwrap().mesh();
            assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
            (level.tolerance, mesh)
        })
        .collect()
}

/// The white or yellow shapes whose middles are in a box of a runway
/// end's frame.
fn painted(sheet: &Sheet, line: &landmark::airport::Line, colour: u8, stations: [f64; 2], offsets: [f64; 2]) -> Vec<paint::Shape> {
    sheet
        .finest()
        .filter(|s| s.kind == colour)
        .filter(|s| {
            let middle = s.corners.iter().fold(Vec2::ZERO, |sum, c| sum + *c) / 4.0;
            let (station, offset) = line.of(middle.as_dvec2());
            station >= stations[0] && station <= stations[1] && offset >= offsets[0] && offset <= offsets[1]
        })
        .copied()
        .collect()
}

#[test]
fn the_runway_is_marked_as_the_standard_marks_it() {
    let (airport, plan, sheet) = (airport(), plan(), sheet());
    let runway = &airport.runways[0];
    let marked = &plan.runways[0];
    let line = runway.line();
    let half = runway.width / 2.0;
    // Laid out on the published width: the lidar's is the same.
    assert_eq!((marked.width.basis, marked.width.value), (Basis::Inventory, runway.width));
    // Runway 13 is marked as a visual runway and 31 as a non-precision
    // one, as the record says: only 31 has threshold stripes, four of
    // them on 70 ft, which the lidar's picture has too.
    let [thirteen, thirty_one] = &marked.ends;
    assert_eq!((thirteen.category.value.as_str(), thirty_one.category.value.as_str()), ("visual", "non-precision"));
    assert!(thirteen.threshold_stripes.is_none());
    let stripes = &thirty_one.threshold_stripes.as_ref().unwrap().value;
    assert_eq!(stripes.len(), 4);
    for stripe in stripes {
        assert!((stripe.stations[0] - 20.0 * FOOT).abs() < 1e-9 && (stripe.stations[1] - 170.0 * FOOT).abs() < 1e-9);
        assert!(((stripe.offsets[1] - stripe.offsets[0]) - 5.75 * FOOT).abs() < 1e-9 && stripe.offsets[1].abs().max(stripe.offsets[0].abs()) <= half - 4.0 * FOOT);
    }
    // Neither is long enough for an aiming point, and the lidar has no
    // side stripes.
    assert!(marked.ends.iter().all(|e| e.aiming_point.is_none()) && marked.side_stripes.is_none());
    // A bar across each threshold, where the lidar has one.
    let survey = runway.surveyed.as_ref().unwrap();
    for (n, end) in marked.ends.iter().enumerate() {
        let bar = &end.threshold_bar.as_ref().expect("pavement before the threshold").value;
        let middle = (bar.stations[0] + bar.stations[1]) / 2.0;
        let seen = if n == 0 { survey.bars[0] } else { line.length - survey.bars[1] };
        assert!((middle - seen).abs() < 1.0, "runway {}: the bar's middle at {middle:.2} m, the lidar's at {seen:.2} m", end.id);
    }
    // Chevrons before both, pointing at the runway: before 13 where
    // the lidar has them, before 31 by the rule; both 50 ft apart.
    assert_eq!(thirteen.chevrons.as_ref().unwrap().basis, Basis::Measured);
    assert_eq!(thirty_one.chevrons.as_ref().unwrap().basis, Basis::Rule);
    for end in &marked.ends {
        let points = &end.chevrons.as_ref().unwrap().value;
        assert!(points.len() >= 3 && points.iter().all(|p| *p < 0.0), "runway {}: {points:?}", end.id);
        for pair in points.windows(2) {
            assert!((pair[0] - pair[1] - 50.0 * FOOT).abs() < 1.0, "runway {}: {points:?}", end.id);
        }
    }

    // The designators, in the sheet: at each end the end's own number,
    // its foot towards the threshold and its first numeral on the left
    // of an aircraft landing there.
    for (n, end) in marked.ends.iter().enumerate() {
        let from_end = if n == 0 { line } else { line.reversed() };
        let boxes = &end.designator.value;
        assert_eq!(boxes.iter().map(|(c, _)| *c).collect::<String>(), end.id);
        assert_eq!(end.designator_scale, 1.0);
        let foot = if n == 0 { 20.0 } else { 210.0 } * FOOT;
        let mut left_edge = f64::NEG_INFINITY;
        for (c, at) in boxes {
            assert!((at.stations[0] - foot).abs() < 1e-9 && (at.stations[1] - foot - 60.0 * FOOT).abs() < 1e-9, "runway {}: {at:?}", end.id);
            assert!(at.offsets[0] > left_edge && at.offsets[1] <= half - 2.0 * FOOT && at.offsets[0] >= -half + 2.0 * FOOT);
            left_edge = at.offsets[1];
            // Every stroke of the character is in the sheet, white, in
            // its box.
            let strokes = painted(&sheet, &from_end, kind::WHITE, at.stations, at.offsets);
            assert_eq!(strokes.len(), character(*c).unwrap().1.len(), "runway {}: the strokes of {c}", end.id);
        }
        // 13 is 7 + 15 + 20 ft across, 31 the same the other way round.
        let across = boxes.last().unwrap().1.offsets[1] - boxes[0].1.offsets[0];
        assert!((across - 42.0 * FOOT).abs() < 1e-9 && (boxes[0].1.offsets[0] + across / 2.0).abs() < 1e-9);
    }

    // The centreline: 18 in wide, as a non-precision runway's, from 40
    // ft past each designator, eleven stripes of 120 ft and gaps of 80
    // but about the middle, where 109 ft are taken out of three stripes
    // and four gaps.
    assert!((marked.centreline_width.value - 1.5 * FOOT).abs() < 1e-9);
    let stripes = &marked.centreline.value;
    assert_eq!(stripes.len(), 11);
    assert!((stripes[0][0] - 120.0 * FOOT).abs() < 1e-6 && (line.length - stripes[10][1] - 310.0 * FOOT).abs() < 1e-6);
    let lengths: Vec<f64> = stripes.iter().map(|s| (s[1] - s[0]) / FOOT).collect();
    assert!(lengths[..4].iter().chain(&lengths[7..]).all(|l| (l - 120.0).abs() < 1e-6), "{lengths:?}");
    assert!(lengths[4..7].iter().all(|l| (80.0..120.0).contains(l)), "{lengths:?}");
    let on_line = painted(&sheet, &line, kind::WHITE, [stripes[0][0], stripes[10][1]], [-0.3, 0.3]);
    assert_eq!(on_line.len(), 11);
}

#[test]
fn the_runway_in_the_sheet_is_the_records() {
    let (airport, sheet) = (airport(), sheet());
    let runway = &airport.runways[0];
    let line = runway.line();
    // Heading, length and width, from the sheet alone: the pavement
    // across the published line at every 10 m is as wide as published
    // to half a metre, and ends where the lidar has its end.
    let edge = |station: f64, sign: f64| (0..400).map(|n| n as f64 * 0.05).find(|o| sheet.paved(line.at(station, sign * o)).is_none()).unwrap_or(20.0);
    let mut widths: Vec<f64> = (2..73).map(|n| edge(n as f64 * 10.0, -1.0) + edge(n as f64 * 10.0, 1.0)).collect();
    widths.sort_by(f64::total_cmp);
    let width = widths[widths.len() / 2];
    assert!((width - runway.width).abs() < 0.5, "{width} m of pavement across the runway, {} m published", runway.width);
    assert!((width - 70.0 * FOOT).abs() < 0.5);
    // It is asphalt, as the record says.
    assert_eq!(sheet.paved(line.at(300.0, 3.0)), Some(kind::ASPHALT));
    // The white bars across it are 2,441 ft apart between their outer
    // edges, on the bearing the record gives: 142 degrees true.
    let bars: Vec<DVec2> = sheet
        .finest()
        .filter(|s| s.kind == kind::WHITE)
        .filter(|s| ((s.corners[1] - s.corners[0]).length().max((s.corners[2] - s.corners[1]).length()) as f64 - runway.width).abs() < 0.05)
        .filter(|s| (s.corners[1] - s.corners[0]).length().min((s.corners[2] - s.corners[1]).length()) < 4.0)
        .map(|s| (s.corners.iter().fold(Vec2::ZERO, |sum, c| sum + *c) / 4.0).as_dvec2())
        .collect();
    assert_eq!(bars.len(), 2);
    let between = bars[0].distance(bars[1]) + 10.0 * FOOT;
    assert!((between - 2441.0 * FOOT).abs() < 0.2, "{} ft between the thresholds", between / FOOT);
    let along = (bars[1] - bars[0]).normalize();
    let bearing = along.x.atan2(along.y).to_degrees().rem_euclid(180.0);
    assert!((bearing - 142.0).abs() < 0.5, "{bearing}");
    // In space the sheet's plan is the airport's, and its origin is
    // under the published reference point.
    let reference = geodesy::from_ecef(DVec3::from_array(airport.reference));
    let origin = geodesy::from_ecef(sheet.plan.origin());
    assert!((reference.lat - origin.lat).abs() < 1e-12 && (reference.lon - origin.lon).abs() < 1e-12 && origin.height.abs() < 1e-6);
}

#[test]
fn paint_is_on_pavement_and_holds_are_across_their_taxiways() {
    let (airport, plan, sheet) = (airport(), plan(), sheet());
    // Every painted shape has pavement under its middle but the tips
    // of a chevron on a pad narrower than the runway.
    let painted: Vec<_> = sheet.finest().filter(|s| !kind::paved(s.kind)).collect();
    let on = painted.iter().filter(|s| sheet.paved((s.corners.iter().fold(Vec2::ZERO, |sum, c| sum + *c) / 4.0).as_dvec2()).is_some()).count();
    assert!(painted.len() > 300 && on as f64 >= 0.97 * painted.len() as f64, "{on} of {} painted shapes are on pavement", painted.len());
    // The pavement's triangles are the description's areas: as much
    // area, to a thousandth.
    let area: f64 = sheet.finest().filter(|s| kind::paved(s.kind)).map(|s| ((s.corners[1] - s.corners[0]).perp_dot(s.corners[2] - s.corners[0]) / 2.0) as f64).sum();
    let described: f64 = airport.pavement.iter().map(|p| p.area()).sum();
    assert!((area / described - 1.0).abs() < 1e-3, "{area} m² in the sheet, {described} m² described");
    // And cover the same ground: of points every 7 m over the airport,
    // each is paved in the sheet if and only if it is in the description.
    let [west, south, east, north] = sheet.bounds().map(|b| b as f64);
    let mut differing = 0;
    let mut y = south;
    while y < north {
        let mut x = west;
        while x < east {
            let p = DVec2::new(x, y);
            differing += (sheet.paved(p).is_some() != airport.pavement.iter().any(|a| a.contains(p))) as usize;
            x += 7.0;
        }
        y += 7.0;
    }
    // But a few: where a straightened outline crosses itself by
    // centimetres, the triangles and the even-odd rule differ, and a
    // float of the sheet may fall the other side of an edge.
    assert!(differing <= 40, "{differing} points paved in one and not the other");

    // Holding positions: pattern A, the solid lines away from the
    // runway and the broken ones towards it, right across the pavement,
    // lines and spaces a foot wide because there is a control tower.
    assert_eq!(plan.holds.len(), airport.holding_positions.len());
    let runway = airport.runways[0].line();
    for hold in &plan.holds {
        assert!((hold.line.value - FOOT).abs() < 1e-9 && hold.line.source.contains("control tower"));
        let (p, towards) = (DVec2::from_array(hold.xy), DVec2::from_array(hold.towards_runway));
        // Towards the runway's line.
        assert!(runway.of(p + towards).1.abs() < runway.of(p).1.abs());
        let [left, right] = hold.reach.value;
        assert!((3.0..40.0).contains(&(left + right)), "a taxiway {} m wide at its holding position", left + right);
        let across = DVec2::new(-towards.y, towards.x);
        let near = |from: DVec2, to: DVec2| {
            sheet.finest().filter(|s| s.kind == kind::YELLOW).filter(move |s| {
                let middle = (s.corners.iter().fold(Vec2::ZERO, |sum, c| sum + *c) / 4.0).as_dvec2();
                let (along, side) = ((middle - p).dot(towards), (middle - p).dot(across));
                along >= from.x && along <= to.x && side >= from.y && side <= to.y
            })
        };
        // Two solid lines behind the mapped place, each one shape as
        // long as the taxiway is wide; dashes ahead of it.
        let solid: Vec<_> = near(DVec2::new(-3.5 * FOOT, -right - 1.0), DVec2::new(-0.5 * FOOT, left + 1.0)).filter(|s| (s.corners[1] - s.corners[0]).length() > 2.5).collect();
        assert_eq!(solid.len(), 2);
        let dashes = near(DVec2::new(0.5 * FOOT, -right - 1.0), DVec2::new(3.5 * FOOT, left + 1.0)).filter(|s| ((s.corners[1] - s.corners[0]).length() as f64 - 3.0 * FOOT).abs() < 1e-3).count();
        assert!(dashes >= 4 && dashes % 2 == 0, "{dashes} dashes");
    }
    // A yellow line along every mapped taxiway.
    let lines = sheet.finest().filter(|s| s.kind == kind::YELLOW && ((s.corners[3] - s.corners[0]).length() as f64 - plan.taxiway_line.value).abs() < 1e-3).count();
    let pieces: usize = airport.taxiways.iter().map(|t| t.line.len() - 1).sum();
    assert!(lines >= pieces, "{lines} pieces of taxiway line for {pieces} mapped");
}

#[test]
fn every_cell_lists_the_shapes_a_pixel_there_can_touch() {
    let sheet = sheet();
    let packed = sheet.packed();
    // Over the airport, at pixels from a centimetre to more than the
    // airport itself: whatever covers any of the pixel is in the list
    // the shader reads.
    let [west, south, east, north] = sheet.bounds();
    let mut checked = 0;
    for n in 0..4000u32 {
        // Places and sizes from the sheet's own numbers, the same every run.
        let (a, b) = ((n.wrapping_mul(2654435761) >> 8) as f32 / 16777216.0, (n.wrapping_mul(40503).wrapping_add(977) % 9973) as f32 / 9973.0);
        let p = Vec2::new(west + a * (east - west), south + b * (north - south));
        let reach = 0.01 * 10f32.powf(5.0 * (n % 17) as f32 / 16.0);
        let listed = packed.listed(p, reach);
        let (dx, dy) = (Vec2::X * reach * 0.75, Vec2::Y * reach * 0.25);
        let level = (0..paint::LEVELS).find(|&l| reach <= paint::REACHES[l]).unwrap_or(paint::LEVELS);
        for (k, shape) in sheet.shapes.iter().enumerate().filter(|(_, shape)| shape.levels >> level & 1 == 1) {
            if shape.cover(p, dx, dy) > 0.0 {
                assert!(listed.contains(&(k as u32)), "shape {k} covers a pixel of {reach} m at {p} and is not listed");
                checked += 1;
            }
        }
    }
    assert!(checked > 4000, "{checked} shapes found under pixels");
    // The packed form is a megabyte or so: what the page keeps on the GPU.
    assert!(packed.words.len() < 600_000, "{} words", packed.words.len());
    // Each level above the two finest has the pavement again with
    // fewer corners, and the same ground paved to its tolerance: of
    // points every 11 m, those paved at one level and not at the
    // finest are within the tolerance of an edge, or in a hole too
    // small for the level to keep.
    let fine = sheet.finest().filter(|s| kind::paved(s.kind)).count();
    let mut before = fine;
    for level in 2..=paint::LEVELS {
        let shapes: Vec<_> = sheet.shapes.iter().filter(|s| kind::paved(s.kind) && s.levels >> level & 1 == 1).collect();
        assert!(!shapes.is_empty() && shapes.len() < before, "level {level}: {} triangles of pavement, {before} at the level below", shapes.len());
        before = shapes.len();
        let (mut all, mut differing) = (0, 0);
        let mut y = south;
        while y < north {
            let mut x = west;
            while x < east {
                let p = Vec2::new(x, y);
                all += 1;
                differing += (shapes.iter().any(|s| s.contains(p)) != sheet.paved(p.as_dvec2()).is_some()) as usize;
                x += 11.0;
            }
            y += 11.0;
        }
        let share = differing as f64 / all as f64;
        assert!(share < 0.004 * paint::tolerance(level).max(1.0), "level {level}: {differing} of {all} points differ from the finest");
    }
    assert!(before < fine / 8, "{before} triangles in the coarsest list, {fine} in the finest");
}

#[test]
fn every_level_stands_where_the_buildings_are_described() {
    let (airport, plan, entry) = (airport(), plan(), entry());
    let levels = levels();
    assert_eq!(levels.len(), 5);
    assert!(levels.windows(2).all(|w| w[0].1.indices.len() >= w[1].1.indices.len()));
    let (centre, half) = (entry.centre(), entry.half.map(DVec3::from_array));
    for (tolerance, mesh) in &levels {
        let in_plan: Vec<DVec3> = mesh.vertices.iter().map(|v| airport.plan.of(mesh.origin + v.position.as_dvec3())).collect();
        for (vertex, p) in mesh.vertices.iter().zip(&in_plan) {
            assert!((vertex.normal.length() - 1.0).abs() < 1e-3 && vertex.material < material::COUNT);
            // In the list's box.
            let from_centre = airport.plan.position(*p) - centre;
            for axis in half {
                assert!(from_centre.dot(axis.normalize()).abs() <= axis.length() + 1e-3, "{tolerance}: a vertex outside the box");
            }
        }
        // Each triangle faces the way its corners' normals say.
        for triangle in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|n| mesh.vertices[triangle[n] as usize]);
            let facing = (b.position - a.position).cross(c.position - a.position);
            if facing.length() > 1e-6 {
                assert!(facing.normalize().dot(a.normal) > 0.25, "{tolerance}: a triangle facing {} with a normal {}", facing.normalize(), a.normal);
            }
        }
        for planned in &plan.buildings {
            let building = airport.buildings.iter().find(|b| b.way == planned.way).unwrap();
            let (c, axis) = (DVec2::from_array(building.centre), DVec2::from_array(building.axis));
            let across = DVec2::new(-axis.y, axis.x);
            let [long, wide] = building.half;
            let height = planned.top.value - planned.ground.value;
            if (2.0 * long).max(height) < left_out(*tolerance) {
                continue;
            }
            // Its vertices: within its rectangle, give or take.
            let own: Vec<&DVec3> = in_plan
                .iter()
                .filter(|p| {
                    let d = p.truncate() - c;
                    d.dot(axis).abs() <= long + 0.05 && d.dot(across).abs() <= wide + 0.05
                })
                .collect();
            assert!(own.len() >= 8, "{tolerance}: way {} has {} vertices", planned.way, own.len());
            // As long and as wide as described, to the tolerance.
            let reach = |along: DVec2| own.iter().map(|p| (p.truncate() - c).dot(along)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
            let (u, v) = (reach(axis), reach(across));
            assert!((u.1 - u.0 - 2.0 * long).abs() < 0.1 + tolerance && (v.1 - v.0 - 2.0 * wide).abs() < 0.1 + tolerance, "{tolerance}: way {} is {} by {} m, described {} by {}", planned.way, u.1 - u.0, v.1 - v.0, 2.0 * long, 2.0 * wide);
            // Its top is the plan's highest line, to the tolerance; its
            // foot is below the ground beside it.
            let heights = own.iter().map(|p| geodesy::from_ecef(airport.plan.position(**p)).height);
            let (bottom, top) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), h| (lo.min(h), hi.max(h)));
            let slack = 0.05;
            assert!(top <= planned.top.value + slack && top >= planned.top.value - tolerance - (planned.top.value - planned.eave.value) / 2.0 - slack, "{tolerance}: way {} reaches {top:.2}, described {:.2}", planned.way, planned.top.value);
            assert!(bottom < planned.ground.value - 3.0, "{tolerance}: way {} ends {bottom:.2}, the ground is at {:.2}", planned.way, planned.ground.value);
        }
    }
    // Close up, a gabled hangar has its ridge: vertices at the top
    // along the middle of its roof.
    let (_, finest) = &levels[0];
    let hangar = plan.buildings.iter().find(|b| b.roof.value == RoofKind::Gable && b.rectangular).expect("a gabled hangar");
    let building = airport.buildings.iter().find(|b| b.way == hangar.way).unwrap();
    let (c, axis) = (DVec2::from_array(building.centre), DVec2::from_array(building.axis));
    let ridge = finest
        .vertices
        .iter()
        .map(|v| airport.plan.of(finest.origin + v.position.as_dvec3()))
        .filter(|p| (p.truncate() - c).dot(DVec2::new(-axis.y, axis.x)).abs() < 0.05 && (p.truncate() - c).dot(axis).abs() <= building.half[0] + 0.05)
        .filter(|p| (geodesy::from_ecef(airport.plan.position(*p)).height - hangar.top.value).abs() < 0.05)
        .count();
    assert!(ridge >= 2, "{ridge} vertices on the ridge");
    // A roof of no simple shape is level, at the ninth decile of its
    // heights: the tower's is 11 to 14 m up, one height, and its walls
    // are its mapped outline's, six of them, not a heap of blocks.
    let tower = plan.buildings.iter().find(|b| b.kind == "tower").unwrap();
    assert_eq!((tower.roof.value, tower.eave.value), (RoofKind::Other, tower.top.value));
    assert!(tower.top.source.contains("ninth decile"));
    assert!((11.0..14.0).contains(&(tower.top.value - tower.ground.value)), "the tower is {} m", tower.top.value - tower.ground.value);
    let described = airport.buildings.iter().find(|b| b.way == tower.way).unwrap();
    let c = DVec2::from_array(described.centre);
    let roof: Vec<DVec3> = finest
        .vertices
        .iter()
        .map(|v| airport.plan.of(finest.origin + v.position.as_dvec3()))
        .filter(|p| p.truncate().distance(c) < 9.0 && (geodesy::from_ecef(airport.plan.position(*p)).height - tower.top.value).abs() < 0.05)
        .collect();
    let above = finest.vertices.iter().map(|v| airport.plan.of(finest.origin + v.position.as_dvec3())).filter(|p| p.truncate().distance(c) < 9.0 && geodesy::from_ecef(airport.plan.position(*p)).height > tower.top.value + 0.05).count();
    assert!(roof.len() >= 2 * described.outline.len() && above == 0, "{} vertices at the tower's roof, {above} above it", roof.len());
    // The walls are of the material the plan gives them.
    assert!(finest.vertices.iter().any(|v| v.material == material::PAINTED_METAL) && finest.vertices.iter().any(|v| v.material == material::CONCRETE));
    // The wind cones and the beacon stand close up and are left out
    // from far away, where the page has faded them.
    assert_eq!(plan.poles.len(), 3);
    assert!(finest.vertices.iter().any(|v| v.material == material::WINDSOCK));
    assert!(!levels[4].1.vertices.iter().any(|v| v.material == material::WINDSOCK));
}

#[test]
fn every_number_of_the_plan_says_what_it_rests_on() {
    let plan = plan();
    let text = read("assets/airports/kpao.plan.json");
    // Each of the three is there, and nothing without a source.
    for basis in ["\"measured\"", "\"inventory\"", "\"rule\""] {
        assert!(text.contains(basis), "nothing in the plan is {basis}");
    }
    assert!(!text.contains("\"source\": \"\""));
    for building in &plan.buildings {
        assert_eq!((building.eave.basis, building.roof.basis, building.walls.basis), (Basis::Measured, Basis::Measured, Basis::Rule));
    }
    // Lights are placed by rule for a later stage: edge lights no more
    // than 200 ft apart down both sides, two end identifier lights and
    // a two-box PAPI on the left of each end, 126 m in: a 4 degree
    // path through 29 ft over the threshold.
    let count = |kind: &str| plan.lights.iter().filter(|l| l.kind == kind).count();
    assert_eq!(count("runway_edge"), 2 * 14);
    assert_eq!(count("runway_end_identifier"), 4);
    assert_eq!(count("glide_slope_indicator"), 4);
    assert_eq!(count("beacon"), 1);
    let airport = airport();
    let line = airport.runways[0].line();
    for light in plan.lights.iter().filter(|l| l.kind == "glide_slope_indicator") {
        let from_end = if light.runway.as_deref() == Some("13") { line } else { line.reversed() };
        let (station, offset) = from_end.of(DVec2::from_array(light.xy));
        assert!((station - 29.0 * FOOT / 4f64.to_radians().tan()).abs() < 0.01 && offset < -10.0, "{station} {offset}");
    }
    // What a source names and nothing is made of is said.
    for missing in ["segmented_circle", "fences", "tie-downs"] {
        assert!(plan.not_made.iter().any(|line| line.contains(missing)), "{missing}: {:?}", plan.not_made);
    }
}

/// The world as built: every tile is there to be read when a flight gets
/// to it. As `//assets/terrain:flight_test` has it.
struct Ground {
    geoid: Geoid,
    tiles: RefCell<Tiles>,
}

impl Ground {
    fn open() -> Ground {
        Ground { geoid: Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap(), tiles: RefCell::new(Tiles::new(index().clone())) }
    }

    fn height(&self, lat: f64, lon: f64) -> f64 {
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        let mut tiles = self.tiles.borrow_mut();
        for id in tiles.chain(lat, lon) {
            if !tiles.is_loaded(id) {
                let path = tiles.index.locate(id).unwrap();
                tiles.insert(terrain::decode(&fs::read(&path).unwrap()).unwrap());
            }
        }
        tiles.height(lat, lon).unwrap()
    }
}

#[test]
fn a_172_rolls_the_length_of_the_runway_on_pavement() {
    // From the page's own start, with the page's own frame step and
    // keys, over the terrain as built: the ground under each wheel is
    // the finest tile there, which is the ground the pavement is drawn
    // on (`landmark::paint`). So a wheel is on the drawn runway exactly
    // when its place is paved in the sheet.
    let (airport, sheet) = (airport(), sheet());
    let aircraft = Aircraft::from_json(&read("assets/aircraft/c172sp/flight.json")).unwrap();
    let site = session::airport::Airport::from_json(&read("assets/airports/kpao.runways.json")).unwrap().site("31").unwrap();
    let ground = Ground::open();
    let (height, sea_level) = (|lat: f64, lon: f64| ground.height(lat, lon), |lat: f64, lon: f64| ground.geoid.height(lat.to_degrees(), lon.to_degrees()));
    let earth = Earth { ground: &height, sea_level: &sea_level, weather: sim::atmosphere::Weather::STANDARD };
    let world = World { aircraft: &aircraft, earth: &earth, site: &site };

    // The start is on the published line, 30 m from the end of 31.
    let runway = airport.runways[0].line().reversed();
    let place = |flight: &Flight| runway.of(sheet.plan_of(flight.state.pos));
    let mut flight = pilot::wait(&world, Flight::on_runway(&aircraft, &earth, &site), 3.0);
    let (station, offset) = place(&flight);
    // Its parking brake holds it there.
    assert!((29.5..32.0).contains(&station) && offset.abs() < 0.2, "the start is {station:.2} m along and {offset:.2} m off the line");
    // Standing on the terrain's runway: within half a metre of the
    // height the lidar has there.
    let survey = airport.runways[0].surveyed.as_ref().unwrap();
    let lidar = survey.sections.iter().min_by(|a, b| (a.station - (744.0 - 30.0)).abs().total_cmp(&(b.station - (744.0 - 30.0)).abs())).unwrap().height.unwrap();
    let wheels_at = |flight: &Flight| -> Vec<DVec3> {
        let depths = sim::ground::contact_depths(&aircraft, &earth, &flight.state);
        aircraft.contacts.iter().zip(depths).filter(|(_, depth)| *depth > -0.02).map(|(contact, _)| flight.state.pos + flight.state.att * contact.pos).collect()
    };
    let standing = wheels_at(&flight);
    assert_eq!(standing.len(), 3, "three wheels on the ground");
    for wheel in &standing {
        let h = geodesy::from_ecef(*wheel).height;
        assert!((h - lidar).abs() < 0.5, "a wheel at {h:.2} m, the lidar's runway at {lidar:.2} m");
    }

    // Rolls at 30 kt, steering along the line with the pedals, until
    // 200 m short of the far end, then brakes to a stop, still
    // steering: 30 m to 700 m and more of the runway's 744.
    let (mut furthest_off, mut frames, mut rolled) = (0.0f64, 0, 0.0);
    let mut learned = 0.0;
    loop {
        let seen = pilot::see(&world, &flight);
        assert!(!seen.state.crashed && seen.telemetry.on_ground, "left the ground {rolled:.0} m along");
        let (station, offset) = place(&flight);
        rolled = station;
        furthest_off = furthest_off.max(offset.abs());
        // Every wheel on the ground is on pavement, and the published
        // runway's at that: within its 70 ft.
        for wheel in wheels_at(&flight) {
            let p = sheet.plan_of(wheel);
            assert_eq!(sheet.paved(p), Some(kind::ASPHALT), "a wheel off the pavement {station:.0} m along, {offset:.2} m off the line");
            assert!(runway.of(p).1.abs() < airport.runways[0].width / 2.0);
        }
        let braking = rolled > 744.0 - 200.0;
        if braking && seen.telemetry.ias < 1.0 {
            break;
        }
        // Back towards the line, and along it.
        let aim = site.heading - (offset / 30.0).clamp(-0.2, 0.2);
        let off = pilot::turned(seen.telemetry.heading, aim);
        learned = (learned + 2.0 * off * FRAME).clamp(-1.0, 1.0);
        let yaw = (learned + 4.0 * off - 1.5 * seen.state.omega.z).clamp(-1.0, 1.0);
        let throttle = if braking { 0.0 } else if seen.telemetry.ias < 15.0 { 0.6 } else { 0.2 };
        let wanted = Wanted { pitch: 0.0, roll: 0.0, yaw, throttle, brake: braking };
        flight = pilot::frame(&world, &flight, &pilot::hands(&wanted, &flight.controls));
        frames += 1;
        assert!(frames < 200 * 60, "still rolling after 200 s, {rolled:.0} m along");
    }
    assert!(furthest_off < 3.0, "up to {furthest_off:.2} m off the line");
    // Stopped before the far threshold's bar, having rolled most of
    // the runway's length.
    assert!((600.0..744.0).contains(&rolled), "stopped {rolled:.1} m along");
    // Past the end there is grass again by the far end of the pad.
    assert_eq!(sheet.paved(runway.at(744.0 + 120.0, 0.0)), None);
    let _ = TileId::containing(13, 37.46, -122.11);
}

#[test]
fn an_aircraft_at_the_start_stands_until_its_pilot_lets_it_go() {
    // The page's start, in the page's default breeze, 5 kt from 300,
    // over the terrain as built, with nobody at the controls. The
    // runway falls 0.7% over its first 80 m from the end of 31, in the
    // terrain as in the lidar, and a 172 idling with its brakes off
    // rolls down that: so a flight starts with its parking brake set
    // (`Flight::parking_brake`), and stands.
    let airport = airport();
    let aircraft = Aircraft::from_json(&read("assets/aircraft/c172sp/flight.json")).unwrap();
    let site = session::airport::Airport::from_json(&read("assets/airports/kpao.runways.json")).unwrap().site("31").unwrap();
    let ground = Ground::open();
    let (height, sea_level) = (|lat: f64, lon: f64| ground.height(lat, lon), |lat: f64, lon: f64| ground.geoid.height(lat.to_degrees(), lon.to_degrees()));
    let weather = sim::atmosphere::Weather { wind: sim::atmosphere::Weather::wind_from(300f64.to_radians(), 5.0 * 1852.0 / 3600.0), ..sim::atmosphere::Weather::STANDARD };
    let earth = Earth { ground: &height, sea_level: &sea_level, weather };
    let world = World { aircraft: &aircraft, earth: &earth, site: &site };
    // The slope it stands on: the terrain's, and the lidar's.
    let fall = |from: f64, to: f64| {
        let at = |along: f64| {
            let g = site.on_centreline(along - site.length / 2.0);
            ground.height(g.lat, g.lon)
        };
        (at(from) - at(to)) / (to - from)
    };
    assert!((0.004..0.010).contains(&fall(0.0, 80.0)), "the terrain falls {:.2}% from the end of 31", 100.0 * fall(0.0, 80.0));
    let survey = airport.runways[0].surveyed.as_ref().unwrap();
    let lidar = |station: f64| survey.sections.iter().min_by(|a, b| (a.station - station).abs().total_cmp(&(b.station - station).abs())).unwrap().height.unwrap();
    let surveyed = (lidar(744.0) - lidar(664.0)) / 80.0;
    assert!((0.004..0.010).contains(&surveyed), "the lidar's runway falls {:.2}% from the end of 31", 100.0 * surveyed);

    let start = Flight { weather, ..Flight::on_runway(&aircraft, &earth, &site) };
    assert!(start.parking_brake);
    // Two minutes: it has not moved a decimetre, nor turned, and is
    // not settling: it was put on the ground at the ground's height.
    let mut flight = start;
    for second in 0..120 {
        flight = pilot::wait(&world, flight, 1.0);
        let seen = pilot::see(&world, &flight);
        let moved = flight.state.pos.distance(start.state.pos);
        assert!(flight.parking_brake && seen.telemetry.on_ground, "{second} s");
        assert!(moved < 0.1 && seen.telemetry.ground_speed < 0.05, "after {second} s it has moved {moved:.2} m and does {:.2} m/s", seen.telemetry.ground_speed);
        assert!(seen.telemetry.vertical_speed.abs() < 0.05 && pilot::turned(site.heading, seen.telemetry.heading).abs() < 0.01);
        // The airspeed indicator reads the breeze and nothing more.
        assert!((seen.telemetry.ias - 5.0 * 1852.0 / 3600.0).abs() < 0.3, "{} m/s indicated standing still", seen.telemetry.ias);
    }
    // A touch of the brakes takes the parking brake off, and then it
    // rolls, as it would at Palo Alto: more than 10 m in 20 s.
    let wanted = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: 0.0, brake: true };
    flight = pilot::frame(&world, &flight, &pilot::hands(&wanted, &flight.controls));
    assert!(!flight.parking_brake);
    let released = pilot::wait(&world, flight, 20.0);
    assert!(!released.parking_brake && released.controls.brake == 0.0);
    let rolled = released.state.pos.distance(start.state.pos);
    assert!(rolled > 10.0, "with its brakes off it rolled {rolled:.1} m in 20 s");
    // And so does opening the throttle.
    let wanted = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: 0.3, brake: false };
    let opened = pilot::frame(&world, &start, &pilot::hands(&wanted, &start.controls));
    assert!(!opened.parking_brake && opened.controls.brake == 0.0 && opened.controls.throttle > 0.0);
}

#[test]
fn an_unloaded_aircraft_settles_where_its_springs_put_it() {
    // What `//app:weight_balance_test` flies in the page, here without
    // one: standing at the start with the parking brake set, the 172
    // is unloaded from 2,550 lb at FS 44.0 to a pilot and 20 gal,
    // 1,932 lb at FS 38.6, the airframe left where it is. The main
    // gear carries 640 lb less and lets the tail up; the nose gear
    // carries 22 lb more, because the weight has moved 5.4 in forward,
    // and the airframe's datum, at the firewall just behind it, comes
    // down: 3 mm. It stays there, and the aircraft stays where it is.
    // Without the brake the lighter aircraft rolls off down the runway
    // and its datum's height is whatever the ground makes it.
    let base = Aircraft::from_json(&read("assets/aircraft/c172sp/flight.json")).unwrap();
    let site = session::airport::Airport::from_json(&read("assets/airports/kpao.runways.json")).unwrap().site("31").unwrap();
    let ground = Ground::open();
    let (height, sea_level) = (|lat: f64, lon: f64| ground.height(lat, lon), |lat: f64, lon: f64| ground.geoid.height(lat.to_degrees(), lon.to_degrees()));
    let weather = sim::atmosphere::Weather { wind: sim::atmosphere::Weather::wind_from(300f64.to_radians(), 5.0 * 1852.0 / 3600.0), ..sim::atmosphere::Weather::STANDARD };
    let earth = Earth { ground: &height, sea_level: &sea_level, weather };
    let datum = |ac: &Aircraft, f: &Flight| {
        let g = geodesy::from_ecef(f.state.pos + f.state.att * ac.description.datum);
        g.height - ground.height(g.lat, g.lon)
    };
    let world = World { aircraft: &base, earth: &earth, site: &site };
    let mut flight = pilot::wait(&world, Flight { weather, ..Flight::on_runway(&base, &earth, &site) }, 20.0);
    let (before, place) = (datum(&base, &flight), flight.state.pos);
    let mut loads = [0.0; sim::loading::MAX_STATIONS];
    loads[0] = 170.0 * 0.45359237;
    loads[4] = 120.0 * 0.45359237;
    let light = base.load(&loads).unwrap();
    assert!((light.mass / 0.45359237 - 1932.0).abs() < 0.1);
    // As the page does it: the centre of gravity moves in the airframe.
    let moved = light.cg - base.cg;
    flight.state.vel += flight.state.att * flight.state.omega.cross(moved);
    flight.state.pos += flight.state.att * moved;
    let world = World { aircraft: &light, earth: &earth, site: &site };
    flight = pilot::wait(&world, flight, 10.0);
    let after = datum(&light, &flight);
    let later = datum(&light, &pilot::wait(&world, flight, 5.0));
    assert!((-0.0045..-0.0015).contains(&(after - before)), "the datum went from {before:.4} m to {after:.4} m");
    assert!((later - after).abs() < 1e-4 && flight.parking_brake);
    assert!((flight.state.pos - flight.state.att * moved).distance(place) < 0.05, "it moved {:.3} m", (flight.state.pos - flight.state.att * moved).distance(place));
}
