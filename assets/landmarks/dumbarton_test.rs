//! Holds the Dumbarton Bridge as measured to the real world: the lidar
//! survey, the map and the inventory against each other, a second
//! survey against the first, and the terrain against all of them. Each
//! tolerance says where it comes from.

use terrain::Surface;
use std::fs;

use built::index;
use geodesy::Geodetic;
use landmark::bridge::{Basis, Bridge, Section};
use landmark::nbi::Record;
use landmark::osm::Extract;
use landmark::profile::Profile;
use terrain::Geoid;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn bridge() -> Bridge {
    Bridge::from_json(&read("assets/landmarks/dumbarton_bridge.bridge.json")).unwrap()
}

fn inventory() -> Record {
    Record::from_json(&read("assets/landmarks/dumbarton_inventory.nbi.json")).unwrap()
}

fn map() -> Extract {
    Extract::from_json(&read("assets/landmarks/dumbarton_map.osm.json")).unwrap()
}

/// The simulator's sea level, EGM2008.
fn sea_level() -> Geoid {
    Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap()
}

/// Height above sea level of a point of the axis.
fn above_sea(section: &Section, sea: &Geoid) -> f64 {
    let g = geodesy::from_ecef(section.position());
    g.height - sea.height(g.lat.to_degrees(), g.lon.to_degrees())
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Mean high water above mean sea level at the bridge, m: NOAA tide
/// station 9414509, Dumbarton Bridge, datums of the 1983-2001 epoch,
/// MHW 6.095 m and MSL 5.085 m on the station's datum.
/// <https://tidesandcurrents.noaa.gov/datums.html?id=9414509>
const MEAN_HIGH_WATER: f64 = 1.010;

/// Caltrans lays a slab 30 ft long on the fill at each end of a bridge,
/// from the abutment's paving notch out: structure approach type N(30),
/// Caltrans Memo to Designers 5-3.
const APPROACH_SLAB: f64 = 9.144;

#[test]
fn the_deck_is_as_long_as_the_inventory_says() {
    let (bridge, inventory) = (bridge(), inventory());
    // The inventory measures between the abutments' paving notches. The
    // survey's bridge-deck class runs as far as someone took the surface
    // for a deck, which may take in the approach slab at either end and
    // cannot stop short of the abutments. A metre for telling where
    // the class ends.
    let longer = bridge.length - inventory.structure_length;
    assert!(
        (-1.0..=2.0 * APPROACH_SLAB + 1.0).contains(&longer),
        "the survey's deck is {:.1} m long, the inventory's {} m",
        bridge.length,
        inventory.structure_length
    );
    // Either way, well within a hundredth.
    assert!((longer / inventory.structure_length).abs() < 0.01);

    // The map's bridge begins and ends where the survey's does. Ways
    // are cut where a mapper saw the bridge begin in aerial imagery:
    // ten metres.
    let (from, to) = bridge.ways.iter().filter(|w| w.highway == "motorway").fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(from, to), w| (from.min(w.stations[0]), to.max(w.stations[1])),
    );
    assert!(from.abs() < 10.0 && (to - bridge.length).abs() < 10.0, "mapped from {from:.1} to {to:.1} of {:.1}", bridge.length);
}

#[test]
fn the_deck_is_as_wide_as_the_inventory_says() {
    let (bridge, inventory) = (bridge(), inventory());
    let widths: Vec<f64> = bridge.deck().filter(|s| s.basis == Basis::Surveyed).filter_map(|s| s.width()).collect();
    let width = median(widths.clone());
    // Each edge is found to a cell of 0.25 m, and the survey's laser
    // lights a patch 0.37 m across (0.18 mrad from 2067 m, its
    // metadata's figures), so a return is recorded up to 0.19 m beyond
    // an edge: 0.44 m an edge, 0.9 m for both.
    assert!(
        (width - inventory.deck_width).abs() < 0.9,
        "the survey's deck is {width:.2} m wide, the inventory's {} m",
        inventory.deck_width
    );
    // It is one deck from end to end: nowhere half as wide again, as
    // it would be if something beside it had been taken for it.
    let (narrowest, widest) = widths.iter().fold((f64::INFINITY, 0.0f64), |(a, b), &w| (a.min(w), b.max(w)));
    assert!(narrowest > 0.9 * width && widest < 1.1 * width, "{narrowest:.1} to {widest:.1} m");
    // The roadway falls away from the middle at 1.5% to 2.5%, as a
    // highway's does (2% is Caltrans's standard: Highway Design Manual,
    // index 301.3).
    for section in bridge.deck().filter(|s| s.basis == Basis::Surveyed && s.station > 50.0 && s.station < bridge.length - 50.0) {
        let [left, right] = section.crossfall.unwrap();
        assert!(
            (-0.03..=-0.01).contains(&left) && (-0.03..=-0.01).contains(&right),
            "station {}: crossfalls {left:.4} and {right:.4}",
            section.station
        );
    }
}

#[test]
fn the_piers_seen_and_the_spans_counted_agree() {
    let (bridge, inventory) = (bridge(), inventory());
    let [hole_from, hole_to] = bridge.unsurveyed[0];
    let stations: Vec<f64> = bridge.piers.iter().map(|p| p.station).collect();
    let spans: Vec<(f64, f64)> = stations.windows(2).map(|w| (w[0], w[1])).collect();
    let (hidden, seen): (Vec<_>, Vec<_>) = spans.iter().partition(|&&(a, b)| a < hole_to && b > hole_from);
    let seen: Vec<f64> = seen.iter().map(|(a, b)| b - a).collect();
    println!("piers at {stations:.1?}; spans seen {seen:.1?}");

    // The survey sees the footings of the piers that stand in deep
    // water, either side of its hole, and none of the low trestles'.
    assert!(seen.len() >= 6, "only {} spans seen", seen.len());
    assert_eq!(hidden.len(), 1, "piers on both sides of the hole");
    let pitch = median(seen.clone());
    for &span in &seen {
        // No span is longer than the inventory's longest, and those
        // seen are of a kind: within a fifth of their median.
        assert!(span <= inventory.max_span + 1.0, "a span of {span:.1} m");
        assert!((span / pitch - 1.0).abs() < 0.2, "a span of {span:.1} m among spans of {pitch:.1} m");
    }

    // Those are the spans of the main unit, the steel one. If so, the
    // inventory's count of them leaves this many for the hole, one of
    // them its longest span, over the channel:
    let across = hidden[0].1 - hidden[0].0;
    let in_hole = inventory.main_spans as usize - seen.len();
    assert!(in_hole >= 3, "{in_hole} spans in the hole");
    // and the others in the hole come out the length of the spans seen,
    // or a little longer, as the spans flanking a long one are: within
    // a tenth. (They do: 64.0 m against 61.0 m, with seven in the hole.
    // One span more or fewer in the count would make it 54.9 or 76.8.)
    let others = (across - inventory.max_span) / (in_hole - 1) as f64;
    println!("{across:.1} m across the hole: {in_hole} spans, one of {} m and the rest of {others:.1} m; seen, {pitch:.1} m", inventory.max_span);
    assert!(others >= pitch * 0.98 && others <= pitch * 1.1, "{others:.1} m against {pitch:.1} m");
    // The hole holds the navigation channel, which the inventory makes
    // 61 m wide between fenders.
    assert!(across > inventory.navigation_horizontal_clearance.unwrap());
}

#[test]
fn the_deck_is_high_enough_for_the_clearance_the_inventory_gives() {
    let (bridge, inventory, sea) = (bridge(), inventory(), sea_level());
    // The channel span is in the hole in the survey, so its own height
    // is not measured. What is: the highest surveyed point of the deck,
    // at the hole's edge, and the interpolated crest in it.
    let highest = |basis: Basis| {
        bridge
            .deck()
            .filter(|s| s.basis == basis)
            .map(|s| (above_sea(s, &sea), s.station, s.uncertainty))
            .fold((f64::NEG_INFINITY, 0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
    };
    let (surveyed, at, _) = highest(Basis::Surveyed);
    let (crest, crest_at, crest_off) = highest(Basis::Interpolated);
    println!("highest surveyed {surveyed:.2} m above sea level at station {at}; crest {crest:.2} m at {crest_at}, good to {crest_off:.2} m");
    let [hole_from, hole_to] = bridge.unsurveyed[0];
    assert!(at >= hole_from - 5.0 && at <= hole_to + 5.0, "the deck's highest surveyed point is at {at}, away from the hole");
    assert!(crest >= surveyed && crest - surveyed < 1.0, "{crest} against {surveyed}");

    // Under the deck's roadway is a steel box girder spanning the
    // inventory's longest span, and under that the clearance the
    // inventory gives above mean high water. What is left for the
    // girder and the deck on it must be a girder's depth: AASHTO LRFD
    // Bridge Design Specifications, table 2.5.2.6.3-1, asks 0.032 of
    // the span of a continuous steel girder with its deck, and one
    // haunched over its piers has less at midspan; from 0.025 to 0.06
    // of the span. Mean sea level is taken as the geoid, which it is to
    // a decimetre or two here.
    let clearance = inventory.navigation_vertical_clearance.unwrap();
    let depth = crest - MEAN_HIGH_WATER - clearance;
    let span = inventory.max_span;
    println!("{depth:.2} m between the roadway and the clearance of {clearance} m, {:.3} of the span", depth / span);
    assert!(depth > 0.025 * span && depth < 0.06 * span, "{depth:.2} m for the girder of a {span} m span");
    // And without the interpolation: the deck is at least this high.
    assert!(surveyed - MEAN_HIGH_WATER - clearance > 0.025 * span);
}

#[test]
fn the_mapped_carriageways_lie_on_the_surveyed_deck() {
    let (bridge, inventory, map) = (bridge(), inventory(), map());
    let carriageways: Vec<_> = bridge.ways.iter().filter(|w| w.highway == "motorway").collect();
    assert_eq!(carriageways.len(), 4);
    for way in &carriageways {
        // Every mapped node is over the deck.
        let nodes = &map.way(way.id).unwrap().nodes;
        for node in nodes.iter().map(|&id| map.node(id).unwrap()) {
            let point = geodesy::to_ecef(Geodetic::from_degrees(node.lat, node.lon, 0.0));
            let (station, offset, _) = bridge.locate(point, 100.0).unwrap();
            if station > 0.0 && station < bridge.length {
                let (a, b) = (bridge.sections.iter().rfind(|s| s.station <= station).unwrap(), station);
                let [left, right] = a.edges.unwrap();
                assert!(offset > left && offset < right, "node {} of way {} at station {b:.0} is {offset:.1} m off the axis", node.id, way.id);
            }
        }
        // Traffic keeps right in California: a carriageway is on the
        // right of the axis for someone going its way.
        assert!(way.direction != 0 && way.offset * way.direction as f64 > 0.0, "way {}: {:?}", way.id, way);
        // A carriageway's middle is a quarter of the roadway from the
        // axis, and half the median more: 5.3 m and upwards. The map
        // is traced from imagery placed to a few metres: 3 m.
        let expected = inventory.roadway_width / 4.0 + (inventory.deck_width - inventory.roadway_width - inventory.right_sidewalk) / 4.0;
        assert!((way.offset.abs() - expected).abs() < 3.0, "way {} is {:.1} m off the axis, not {expected:.1} m", way.id, way.offset);
    }
    // The axis the map alone would give is the mean of the four.
    let mapped = carriageways.iter().map(|w| w.offset).sum::<f64>() / 4.0;
    println!("the mapped centreline is {mapped:.2} m right of the surveyed one");
    assert!(mapped.abs() < 3.0, "the mapped centreline is {mapped:.1} m off the surveyed one");

    // The inventory has a sidewalk on the right and none on the left;
    // the map has the Bay Trail on the bridge; it is on the right, at
    // the deck's edge.
    let path = bridge.ways.iter().find(|w| w.highway == "cycleway").unwrap();
    let right = median(bridge.deck().filter_map(|s| s.edges.map(|e| e[1])).collect());
    assert!(inventory.right_sidewalk > inventory.left_sidewalk);
    assert!(path.offset > 0.0 && (path.offset - (right - inventory.right_sidewalk / 2.0)).abs() < 3.0, "{path:?}");
}

#[test]
fn the_map_and_the_inventory_count_the_same_lanes() {
    let (bridge, inventory) = (bridge(), inventory());
    let lanes = |direction: i8| {
        bridge
            .ways
            .iter()
            .filter(|w| w.direction == direction)
            .filter_map(|w| w.lanes)
            .max()
            .unwrap_or(0)
    };
    assert_eq!(lanes(1) + lanes(-1), inventory.lanes_on);
    assert_eq!(inventory.spans(), 85);
    assert_eq!(inventory.main.material, "steel continuous");
}

#[test]
fn the_survey_of_2010_has_the_deck_where_the_survey_of_2025_has_it() {
    let bridge = bridge();
    let profile = Profile::from_json(&read("assets/landmarks/dumbarton_2010.profile.json")).unwrap();
    assert!(profile.crs.starts_with("NAD83(NSRS2007)"), "{}", profile.crs);
    let middle = (profile.strip[0] + profile.strip[1]) / 2.0;
    let differences: Vec<(f64, f64)> = profile
        .samples
        .iter()
        .flat_map(|sample| {
            let section = bridge.sections.iter().find(|s| s.station == sample.station).unwrap();
            let surveyed = section.basis == Basis::Surveyed;
            [(sample.left, 0), (sample.right, 1)]
                .into_iter()
                .filter(move |_| surveyed)
                .filter_map(move |(height, side)| Some((sample.station, height? - section.height() - section.crossfall?[side] * middle)))
        })
        .collect();
    let typical = median(differences.iter().map(|&(_, d)| d).collect());
    let (worst_at, worst) = differences.iter().fold((0.0, 0.0f64), |a, &(s, d)| if d.abs() > a.1.abs() { (s, d) } else { a });
    println!("{} heights: 2010 is {typical:+.3} m from 2025 in the median, {worst:+.3} m at station {worst_at}", differences.len());
    // Both surveys have the deck over at least three quarters of what
    // the first has.
    assert!(differences.len() > 600, "{} heights compared", differences.len());
    // The 2010 survey tested at 0.12 m at 95% confidence (its
    // metadata); the 2025 one was flown to the USGS's specification,
    // 0.196 m at 95%. Both errors are mostly one offset for a whole
    // survey. Half of the first for the median; the two together,
    // 0.23 m, for any one place, where fifteen years of the bridge
    // settling into the bay's mud come on top.
    assert!(typical.abs() < 0.12, "2010 is {typical:+.3} m from 2025");
    assert!(worst.abs() < 0.25, "2010 is {worst:+.3} m from 2025 at station {worst_at}");
}

#[test]
fn the_inventory_places_the_bridge() {
    let (bridge, inventory) = (bridge(), inventory());
    let point = geodesy::to_ecef(Geodetic::from_degrees(inventory.lat, inventory.lon, 0.0));
    // "The beginning of the bridge, or another consistent point", in
    // no stated datum: on the bridge or within 250 m of it.
    let (station, offset, _) = bridge.locate(point, 250.0).expect("the inventory's position is not at the bridge");
    println!("the inventory's position is at station {station:.0}, {offset:.0} m off the axis");
    assert!(station > -250.0 && station < bridge.length + 250.0);
}

#[test]
fn the_deck_follows_the_curve_of_the_earth() {
    let bridge = bridge();
    let foot = |station: f64| {
        let frame = bridge.frame(station);
        (geodesy::to_ecef(Geodetic { height: 0.0, ..geodesy::from_ecef(frame.position) }), frame.up)
    };
    let ((a, _), (m, up), (b, _)) = (foot(0.0), foot(bridge.length / 2.0), foot(bridge.length));
    // The ends are a chord of the earth apart; the ground under the
    // middle of the bridge is c² / 8 R above the chord's middle, 0.13 m
    // for 2.6 km. On a flat map it would be nothing.
    let chord = a.distance(b);
    let rise = (m - (a + b) / 2.0).dot(up);
    let expected = chord * chord / (8.0 * 6_371_000.0);
    println!("the earth rises {rise:.3} m above the chord of {chord:.1} m between the bridge's ends");
    assert!((rise - expected).abs() < 0.01, "{rise:.3} m, not {expected:.3} m");
    // The axis is a little longer than the chord: the bridge bends.
    assert!(bridge.length > chord && bridge.length < chord * 1.01);

    // Sections are evenly apart along the ground, one of them where the
    // deck begins, and each basis is where it belongs.
    for pair in bridge.sections.windows(2) {
        assert!((pair[1].station - pair[0].station - bridge.step).abs() < 1e-6);
        let ground = |s: &Section| geodesy::to_ecef(Geodetic { height: 0.0, ..geodesy::from_ecef(s.position()) });
        assert!((ground(&pair[0]).distance(ground(&pair[1])) - bridge.step).abs() < 1e-3, "station {}", pair[0].station);
    }
    assert!(bridge.sections.iter().any(|s| s.station.abs() < 1e-6));
    for section in &bridge.sections {
        let on_deck = section.station >= 0.0 && section.station <= bridge.length;
        let in_hole = bridge.unsurveyed.iter().any(|&[from, to]| section.station > from && section.station < to);
        let expected = match (on_deck, in_hole) {
            (false, _) => Basis::Ground,
            (true, true) => Basis::Interpolated,
            (true, false) => Basis::Surveyed,
        };
        assert_eq!(section.basis, expected, "station {}", section.station);
        assert_eq!(section.uncertainty > 0.0, in_hole, "station {}", section.station);
    }
    assert_eq!(bridge.attribution.len(), 1);
    assert!(bridge.attribution[0].contains("OpenStreetMap contributors"));
}

#[test]
fn light_poles_stand_along_both_edges() {
    let bridge = bridge();
    let left = bridge.poles.iter().filter(|p| p.offset < 0.0).count();
    let right = bridge.poles.len() - left;
    println!("{left} poles on the left, {right} on the right");
    assert!(left >= 20 && right >= 20);
    for pole in &bridge.poles {
        let section = bridge.sections.iter().rfind(|s| s.station <= pole.station).unwrap();
        let [l, r] = section.edges.unwrap();
        // A lamp's arm reaches a few metres in over the roadway.
        let from_edge = if pole.offset < 0.0 { pole.offset - l } else { r - pole.offset };
        assert!((-1.0..5.0).contains(&from_edge), "a pole at station {:.0}, {from_edge:.1} m in from the edge", pole.station);
    }
    // Lamps are 12 m above the roadway.
    let height = median(bridge.poles.iter().map(|p| p.above_deck).collect());
    assert!((11.0..13.5).contains(&height), "{height:.1} m");
}

#[test]
fn the_terrain_has_water_where_the_bridge_is() {
    let (bridge, sea) = (bridge(), sea_level());
    let terrain = |section: &Section| {
        let g = geodesy::from_ecef(section.position());
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let id = index().finest(lat, lon).expect("no terrain at the bridge");
        let path = index().locate(id).unwrap();
        let tile = terrain::decode(&fs::read(&path).unwrap()).unwrap();
        (tile.height(lat, lon), tile.water(lat, lon), g.height, sea.height(lat, lon))
    };
    // The terrain is the bare earth: between the shores it is the bay,
    // water at sea level from shore to shore, with the deck well above
    // it. The bridge is not in the terrain, and has to be drawn. (The
    // source has the flats either side of the channel as mud a metre
    // below sea level, as lidar found them at low tide; the map's
    // coastline says they are the sea's: README, "Terrain tiles".)
    let mut over_the_bay = 0;
    for section in bridge.deck().filter(|s| s.station > 300.0 && s.station < bridge.length - 350.0) {
        let (ground, water, deck, sea) = terrain(section);
        assert!(water > 0.99, "station {}: water {water:.2}", section.station);
        assert!((ground - sea).abs() < 0.1, "station {}: water {:.2} m above sea level", section.station, ground - sea);
        assert!(deck - ground > 5.0, "station {}: the deck is {:.1} m above the water", section.station, deck - ground);
        over_the_bay += 1;
    }
    assert!(over_the_bay > 350);

    // The causeways the road reaches the bridge on are in the terrain:
    // where the survey has the road on the ground before and after the
    // deck, the terrain is that ground. Its samples are 10 m apart on
    // a bank 40 m wide, and its source is a model made from older
    // surveys: 1.5 m.
    for section in bridge.sections.iter().filter(|s| s.basis == Basis::Ground) {
        let (ground, water, road, _) = terrain(section);
        assert!(water < 0.01, "station {}: water {water:.2} where the road is on the ground", section.station);
        assert!((road - ground).abs() < 1.5, "station {}: the road is {:.2} m above the terrain", section.station, road - ground);
    }
}
