//! Palo Alto's airport as measured, against the real world: each
//! source against the others, the description against a second survey
//! and against the terrain the simulator draws.

use terrain::Surface;
use std::fs;

use built::index;
use glam::DVec2;
use landmark::airport::{Airport, Heights, RoofKind, TaxiwayKind};
use landmark::faa::FOOT;
use terrain::TileId;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn airport() -> Airport {
    Airport::from_json(&read("assets/airports/kpao_airport.airport.json")).unwrap()
}

#[test]
fn the_record_is_palo_altos() {
    let airport = airport();
    assert_eq!((airport.ident.as_str(), airport.icao.as_deref()), ("PAO", Some("KPAO")));
    assert_eq!(airport.faa.cycle, "2026/11/26");
    assert_eq!(airport.runways.len(), 1);
    let runway = &airport.runways[0];
    // 2,441 by 70 ft of asphalt.
    assert_eq!(runway.id, "13/31");
    assert!((runway.length - 2441.0 * FOOT).abs() < 1e-9 && (runway.width - 70.0 * FOOT).abs() < 1e-9);
    assert_eq!(runway.surface, "ASPH");
    assert_eq!((runway.ends[0].id.as_str(), runway.ends[1].id.as_str()), ("13", "31"));
    assert_eq!((runway.ends[0].markings.as_str(), runway.ends[1].markings.as_str()), ("BSC", "NPI"));
    // A control tower, a beacon of white and green, a lighted wind
    // cone, a segmented circle.
    assert!(airport.faa.tower.is_some() && airport.faa.segmented_circle);
    assert_eq!(airport.faa.beacon.as_deref(), Some("WG"));
    // The field is 6.7 ft above sea level, which is 31 m below the
    // ellipsoid here: GEOID18 is -32.6 m.
    assert!((airport.faa.elevation - 6.7 * FOOT).abs() < 1e-9);
    assert!((airport.elevation + 31.1).abs() < 0.1, "{}", airport.elevation);
}

#[test]
fn the_records_ends_are_as_far_apart_as_its_length_and_lie_as_it_says() {
    let airport = airport();
    let runway = &airport.runways[0];
    let line = runway.line();
    // The length is given to a foot and the ends to a ten-thousandth
    // of a second of arc, 3 mm.
    assert!((line.length - runway.length).abs() < 0.2, "{} m between the ends, {} m published", line.length, runway.length);
    // The same in space as in the plan, to a millimetre.
    let [a, b] = runway.ends.clone().map(|e| glam::DVec3::from_array(e.position));
    assert!((a.distance(b) - line.length).abs() < 2e-3);
    // True alignment, to the whole degree it is rounded to.
    for (n, end) in runway.ends.iter().enumerate() {
        let along = if n == 0 { line.along } else { -line.along };
        let bearing = along.x.atan2(along.y).to_degrees().rem_euclid(360.0);
        assert!((bearing - end.true_alignment.unwrap()).abs() <= 0.5, "runway {}: {bearing:.2} against {:?}", end.id, end.true_alignment);
        // Its number is its magnetic bearing in tens of degrees: the
        // record's variation is 15 degrees east, of 1995.
        let variation: f64 = airport.faa.items["MAG_VARN"].parse().unwrap();
        assert_eq!(airport.faa.items["MAG_HEMIS"], "E");
        let number: f64 = end.id.parse().unwrap();
        assert!(((bearing - variation) / 10.0 - number).abs() <= 0.75, "runway {}: {:.1} degrees magnetic", end.id, bearing - variation);
    }
}

#[test]
fn the_lidar_has_the_runway_where_the_record_puts_it() {
    let airport = airport();
    let runway = &airport.runways[0];
    let survey = runway.surveyed.as_ref().expect("the runway in the lidar");
    // The pavement between the edges is as wide as published, to a
    // cell of the lidar's grid, and its middle is on the line between
    // the published ends to as much.
    assert!((survey.width - runway.width).abs() < 0.5, "{} m in the lidar, {} m published", survey.width, runway.width);
    assert!(survey.offset.abs() < 0.5, "the pavement's middle is {} m off the published line", survey.offset);
    // The ends: a white bar 10 ft wide is painted across each with its
    // outer edge on the threshold (AC 150/5340-1M, figure A-9), and
    // the lidar has both, their middles 5 ft in from the published
    // ends to a metre.
    let length = runway.line().length;
    assert_eq!(survey.bars.len(), 2, "{:?}", survey.bars);
    assert!((survey.bars[0] - 5.0 * FOOT).abs() < 1.0, "the bar at {} m", survey.bars[0]);
    assert!((length - survey.bars[1] - 5.0 * FOOT).abs() < 1.0, "the bar {} m from the end", length - survey.bars[1]);
    // Pavement runs on before both thresholds, 55 m and more: the
    // blast pads.
    assert!(survey.pavement[0] < -50.0 && survey.pavement[1] > length + 50.0, "{:?}", survey.pavement);
    // On the pad before runway 13, chevrons 50 ft apart: four points
    // of paint on the line.
    let points: Vec<f64> = survey.paint.iter().map(|p| (p[0] + p[1]) / 2.0).filter(|at| *at < -5.0).collect();
    let nearest = points.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for n in 0..4 {
        let at = nearest - n as f64 * 50.0 * FOOT;
        assert!(points.iter().any(|p| (p - at).abs() < 1.0), "no paint {at:.1} m along: {points:?}");
    }
    // The first 55 ft before the threshold.
    assert!((nearest + 55.0 * FOOT).abs() < 1.5, "{nearest}");
    // No stripes along its edges.
    assert!(survey.edge_paint < 0.1);
    // Heights: the published ends are on the surface the lidar has, to
    // the survey's decimetre and the tenth of a foot they are given to.
    for (end, station) in runway.ends.iter().zip([0.0, length]) {
        let nearest = survey.sections.iter().min_by(|a, b| (a.station - station).abs().total_cmp(&(b.station - station).abs())).unwrap();
        let seen = nearest.height.unwrap();
        assert!((seen - end.height).abs() < 0.15, "runway {}: {seen:.3} m in the lidar, {:.3} m published", end.id, end.height);
    }
    // The runway is not level: its middle has sunk half a metre below
    // its ends, as fill on bay mud does.
    let middle = survey.sections.iter().filter(|s| (s.station - length / 2.0).abs() < 50.0).filter_map(|s| s.height).fold(f64::INFINITY, f64::min);
    let sag = runway.ends[0].height.min(runway.ends[1].height) - middle;
    assert!((0.3..0.8).contains(&sag), "the middle is {sag} m below the ends");
}

#[test]
fn a_second_survey_has_the_runway_at_the_same_heights() {
    // The USGS's survey of 2010, fifteen years before the one the
    // airport is measured in, flown by another contractor with another
    // instrument: 2 returns a square metre against 12.
    let airport = airport();
    let heights = Heights::from_json(&read("assets/airports/kpao_2010.heights.json")).unwrap();
    assert!(heights.crs.contains("NSRS2007"), "{}", heights.crs);
    let survey = airport.runways[0].surveyed.as_ref().unwrap();
    let differences: Vec<f64> = heights.runways[0]
        .sections
        .iter()
        .filter_map(|&(station, height, _)| {
            let ours = survey.sections.iter().find(|s| s.station == station)?.height?;
            Some(ours - height?)
        })
        .collect();
    assert!(differences.len() > 120, "{} sections in both", differences.len());
    let mean = differences.iter().sum::<f64>() / differences.len() as f64;
    let worst = differences.iter().fold(0.0f64, |w, d| w.max(d.abs()));
    // Within the two surveys' accuracy and what the ground has moved
    // and been repaved by in fifteen years.
    assert!(mean.abs() < 0.2 && worst < 0.4, "2025 is {mean:.3} m above 2010 on average, {worst:.3} m at worst");
}

#[test]
fn the_map_has_the_runway_where_the_record_does() {
    let airport = airport();
    let runway = &airport.runways[0];
    let mapped = runway.mapped.as_ref().expect("the runway in OpenStreetMap");
    // Traced from imagery: its ends within 6 m of the surveyed ones,
    // its line within 2 m of theirs, its width the same to a metre.
    let line = runway.line();
    for (end, at) in runway.ends.iter().zip(mapped.ends) {
        let off = DVec2::from_array(end.xy).distance(DVec2::from_array(at));
        assert!(off < 6.0, "runway {}: mapped {off:.1} m away", end.id);
        assert!(line.of(DVec2::from_array(at)).1.abs() < 2.0);
    }
    assert!((mapped.width.unwrap() - runway.width).abs() < 1.0);
    assert_eq!(mapped.surface.as_deref(), Some("asphalt"));
}

#[test]
fn the_pavement_holds_the_runway_and_the_taxiways() {
    let airport = airport();
    let paved = |p: DVec2| airport.pavement.iter().any(|area| area.contains(p));
    // The runway, to within half a metre of its published edges.
    let runway = &airport.runways[0];
    let line = runway.line();
    let half = runway.width / 2.0 - 0.5;
    let (mut on, mut all) = (0, 0);
    let mut station = 0.0;
    while station <= line.length {
        for share in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            all += 1;
            on += paved(line.at(station, share * half)) as usize;
        }
        station += 2.0;
    }
    assert!(on as f64 >= 0.995 * all as f64, "{on} of {all} points of the runway are paved");
    // Ten metres outside its edges it is grass, but where a taxiway joins.
    let beside = (0..372).filter(|n| paved(line.at(*n as f64 * 2.0, half + 10.0)) || paved(line.at(*n as f64 * 2.0, -half - 10.0))).count();
    assert!(beside < 80, "{beside} of 372 stations have pavement beside the runway");
    // The mapped taxiways run on the lidar's pavement: traced from
    // imagery to a metre or two, on pavement 10 m wide and more.
    let mut named = 0;
    let (mut on_all, mut all) = (0, 0);
    for taxiway in airport.taxiways.iter().filter(|t| t.kind == TaxiwayKind::Taxiway) {
        let points: Vec<DVec2> = taxiway.line.windows(2).flat_map(|w| (0..10).map(move |n| DVec2::from_array(w[0]).lerp(DVec2::from_array(w[1]), n as f64 / 10.0))).collect();
        let on = points.iter().filter(|p| paved(**p)).count();
        assert!(on as f64 >= 0.75 * points.len() as f64, "taxiway {:?}: {on} of {} points paved", taxiway.name, points.len());
        (on_all, all) = (on_all + on, all + points.len());
        named += taxiway.name.is_some() as usize;
    }
    assert!(named >= 7, "{named} named taxiways");
    assert!(on_all as f64 >= 0.92 * all as f64, "{on_all} of {all} points of the taxiways are paved");
    // The parallel taxiway, Z, is 10 m wide in the lidar.
    let z = airport.taxiways.iter().find(|t| t.name.as_deref() == Some("Z")).unwrap();
    assert!((z.width.unwrap() - 10.0).abs() < 1.5 && z.offset.unwrap().abs() < 1.5, "{:?} {:?}", z.width, z.offset);
    // In all about 23 hectares of pavement in one piece, the aprons to
    // their painted edge, with the grass between the taxiways as holes in it.
    let area: f64 = airport.pavement.iter().map(|p| p.area()).sum();
    assert!((215_000.0..240_000.0).contains(&area), "{area} m² paved");
    assert!(airport.pavement[0].holes.len() > 20);
    // Every holding position is on a taxiway and on pavement.
    assert_eq!(airport.holding_positions.len(), 4);
    for hold in &airport.holding_positions {
        assert!(hold.taxiway.is_some() && paved(DVec2::from_array(hold.xy)), "{hold:?}");
        // Between 25 and 60 m from the runway's line: FAA AC
        // 150/5300-13B has 125 ft for small aircraft on a visual
        // runway and 200 ft on others.
        let (_, offset) = line.of(DVec2::from_array(hold.xy));
        assert!((25.0..60.0).contains(&offset.abs()), "a holding position {offset} m from the runway's line");
    }
}

#[test]
fn the_buildings_are_where_the_map_has_them_and_as_tall_as_the_lidar_has_them() {
    let airport = airport();
    let measured: Vec<_> = airport.buildings.iter().filter(|b| b.roof.is_some()).collect();
    assert!(measured.len() >= 15 && measured.len() == airport.buildings.len(), "{} of {} buildings measured", measured.len(), airport.buildings.len());
    for b in &measured {
        let (roof, ground) = (b.roof.as_ref().unwrap(), b.ground.unwrap());
        // The mapped outline is on the lidar's building to 2.5 m:
        // outlines are the city's of 2013, to a metre or so, and a
        // roof overhangs its walls.
        let shift = DVec2::from_array(b.shift.unwrap()).length();
        assert!(shift < 2.5, "way {}: the lidar's building is {shift:.2} m from the mapped outline", b.way);
        // On the ground the airport is on, and of a building's height.
        assert!((ground - airport.elevation).abs() < 2.0, "way {}: ground at {ground}", b.way);
        let height = roof.top - ground;
        assert!((2.0..16.0).contains(&height), "way {}: {height} m tall", b.way);
        assert!(roof.eave <= roof.top + 1e-9);
    }
    // The hangars: rows with gabled roofs but for one with a flat one,
    // their eaves 4 to 9 m up. The map's own heights for them, 2.9 m
    // every one, are not heights anyone measured.
    let hangars: Vec<_> = measured.iter().filter(|b| b.kind == "hangar").collect();
    assert_eq!(hangars.len(), 9);
    assert!(hangars.iter().filter(|b| b.roof.as_ref().unwrap().kind == RoofKind::Gable).count() >= 7);
    for b in &hangars {
        let eave = b.roof.as_ref().unwrap().eave - b.ground.unwrap();
        assert!((3.5..9.5).contains(&eave), "way {}: its eave {eave} m up", b.way);
        assert!(b.mapped_height.is_none_or(|h| h < eave));
    }
    // The control tower: 13 m to its top, the tallest thing on the
    // field, and no shape the lidar can name.
    let tower = measured.iter().find(|b| b.kind == "tower").unwrap();
    let roof = tower.roof.as_ref().unwrap();
    assert!((12.0..15.0).contains(&(roof.top - tower.ground.unwrap())));
    assert!(roof.kind == RoofKind::Other && roof.heights.is_some());
    // Two wind cones on poles of 6 and 9 m, and the beacon 20 m up.
    let tall = |kind: &str| -> Vec<f64> { airport.objects.iter().filter(|o| o.kind == kind).filter_map(|o| Some(o.top? - o.ground?)).collect() };
    let cones = tall("windsock");
    assert!(cones.len() == 2 && cones.iter().all(|h| (4.0..11.0).contains(h)), "{cones:?}");
    let beacon = tall("beacon");
    assert!(beacon.len() == 1 && (15.0..25.0).contains(&beacon[0]), "{beacon:?}");
    // The record says there is a segmented circle; nothing says where.
    assert!(airport.objects.iter().any(|o| o.kind == "segmented_circle" && o.xy.is_none()));
}

#[test]
fn every_light_the_sources_name_is_kept() {
    let airport = airport();
    let kinds = |kind: &str| airport.lights.iter().filter(|l| l.kind == kind).count();
    assert_eq!(kinds("runway_edge"), 1);
    assert_eq!(kinds("runway_end_identifier"), 2);
    assert_eq!(kinds("glide_slope_indicator"), 2);
    assert_eq!(kinds("wind_indicator"), 1);
    let beacon = airport.lights.iter().find(|l| l.kind == "beacon").unwrap();
    // Its colours from the record, its place from the map.
    assert_eq!(beacon.colour.as_deref(), Some("white-green"));
    assert!(beacon.xy.is_some() && beacon.source.contains("FAA") && beacon.source.contains("OpenStreetMap"));
    for light in &airport.lights {
        assert!(!light.source.is_empty() && !light.detail.is_empty());
    }
}

#[test]
fn the_terrain_drawn_is_the_ground_the_lidar_has() {
    // What the simulator draws under the runway, and what the wheels
    // roll on, is a terrain tile: at the finest level, 10 m between
    // samples, cut from the USGS's 3DEP. It has the runway's sag, and
    // is within half a metre of the lidar's surface all along it.
    let airport = airport();
    let runway = &airport.runways[0];
    let line = runway.line();
    let ground = |level: u8, xy: DVec2| {
        let g = geodesy::from_ecef(airport.position(xy.to_array(), 0.0));
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let path = index().locate(TileId::containing(level, lat, lon)).unwrap_or_else(|| panic!("no tile of level {level} at the airport"));
        terrain::decode(&fs::read(&path).unwrap()).unwrap().height(lat, lon)
    };
    let survey = runway.surveyed.as_ref().unwrap();
    let mut worst = 0.0f64;
    for section in survey.sections.iter().filter(|s| s.station >= 0.0 && s.station <= line.length) {
        let drawn = ground(13, line.at(section.station, 0.0));
        worst = worst.max((drawn - section.height.unwrap()).abs());
    }
    assert!(worst < 0.5, "the finest terrain is up to {worst:.2} m from the lidar's runway");
    // Across the runway the drawn ground is level to four decimetres
    // in its 21 m: nothing for a wing to dip into.
    for station in [100.0, 370.0, 640.0] {
        let across: Vec<f64> = [-10.0, -5.0, 0.0, 5.0, 10.0].iter().map(|o| ground(13, line.at(station, *o))).collect();
        let spread = across.iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b)) - across.iter().fold(f64::INFINITY, |a, b| a.min(*b));
        assert!(spread < 0.4, "at {station} m the drawn runway is {spread:.2} m from side to side");
    }
    // Coarser levels, drawn from further away, lie within a few metres
    // of that: the pavement is painted on whichever is drawn.
    for (level, within) in [(12u8, 1.0), (11, 1.5), (10, 3.0), (8, 6.0)] {
        for station in [0.0, 370.0, 744.0] {
            let off = (ground(level, line.at(station, 0.0)) - ground(13, line.at(station, 0.0))).abs();
            assert!(off < within, "level {level} is {off:.2} m from the finest at {station} m");
        }
    }
}
