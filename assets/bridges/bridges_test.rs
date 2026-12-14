//! Holds the map's bridges as built to the real world: the inventory's
//! records to the decks they are matched to, every deck to the
//! clearance over what passes under it and to the ground its roads are
//! drawn on at its ends, the roads to stopping where a deck begins and
//! running on under it, the grades to the rule, and the tree the page
//! reads to its digests and its budget.

use terrain::Surface;
use std::collections::HashMap;
use std::fs;
use std::sync::OnceLock;

use geodesy::Geodetic;
use glam::DVec3;
use landmark::bridges::{Root, Tile, tolerance};
use landmark::span::{End, Span, Spans};
use landmark::viaduct::Summary;
use road::Class;
use terrain::TileId;

/// The spacing of the terrain's finest lattice, m: level 13's.
const LATTICE: f64 = 9.6;

fn spans() -> &'static Spans {
    static SPANS: OnceLock<Spans> = OnceLock::new();
    SPANS.get_or_init(|| Spans::from_json(&fs::read_to_string("assets/bridges/bay_area.spans.json").unwrap()).unwrap())
}

fn summaries() -> &'static HashMap<i64, Summary> {
    static SUMMARIES: OnceLock<HashMap<i64, Summary>> = OnceLock::new();
    SUMMARIES.get_or_init(|| {
        let all: Vec<Summary> = serde_json::from_str(&fs::read_to_string("assets/bridges/bridges.summaries.json").unwrap()).unwrap();
        all.into_iter().map(|s| (s.id, s)).collect()
    })
}

fn root() -> Root {
    Root::from_json(&fs::read_to_string("assets/bridges/bridges.json").unwrap()).unwrap()
}

/// A tile of the tree by its address: the file, checked against the
/// digest its parent names, decoded.
fn tile(id: TileId) -> Option<Tile> {
    let path = format!("{}/{}", root().dir, id.file("brg"));
    let bytes = fs::read(&path).ok()?;
    Some(Tile::decode(&bytes).unwrap_or_else(|e| panic!("{path}: {e}")))
}

/// Latitude and longitude of a point of a span's axis, degrees.
fn on_axis(span: &Span, station: f64) -> (f64, f64) {
    let mut at = 0.0;
    for pair in span.axis.windows(2) {
        let (a, b) = (Geodetic::from_degrees(pair[0][0], pair[0][1], 0.0), Geodetic::from_degrees(pair[1][0], pair[1][1], 0.0));
        let length = geodesy::to_ecef(a).distance(geodesy::to_ecef(b));
        if at + length >= station || std::ptr::eq(pair, span.axis.windows(2).last().unwrap()) {
            let t = ((station - at) / length.max(1e-9)).clamp(-10.0, 10.0);
            return (pair[0][0] + (pair[1][0] - pair[0][0]) * t, pair[0][1] + (pair[1][1] - pair[0][1]) * t);
        }
        at += length;
    }
    (span.axis[0][0], span.axis[0][1])
}

fn named(name: &str, class: Class) -> Vec<&'static Span> {
    spans()
        .spans
        .iter()
        .filter(|s| s.name == name && summaries().get(&s.id).is_some_and(|m| m.carries == class.name()))
        .collect()
}

/// The heights of a deck's surfaces as built at its finest, straight
/// down through a point: where a vertical line through it meets the
/// deck's triangles in its leaf tile, above the ellipsoid, m.
fn surfaces(id: i64, lat: f64, lon: f64) -> Vec<f64> {
    let mut out = Vec::new();
    // The deck's middle files it; a long one's pieces each by their own.
    let leaves: Vec<TileId> = (-1..=1)
        .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
        .map(|(dx, dy)| {
            let id = TileId::containing(landmark::bridges::LEAF_LEVEL, lat, lon);
            TileId { x: (id.x as i64 + dx) as u32, y: (id.y as i64 + dy) as u32, ..id }
        })
        .collect();
    let g = Geodetic::from_degrees(lat, lon, 0.0);
    let up = landmark::bridge::up(g);
    let foot = geodesy::to_ecef(g);
    for leaf in leaves {
        let Some(tile) = tile(leaf) else { continue };
        let mesh = tile.model.mesh();
        let mut first = 0usize;
        for part in &tile.parts {
            let sweeps = &tile.model.sweeps[part.sweeps[0] as usize..(part.sweeps[0] + part.sweeps[1]) as usize];
            let count: usize = sweeps.iter().map(|s| tile.model.templates[s.template as usize].vertices.len() * s.rings.len()).sum();
            if part.id == id {
                let range = first as u32..(first + count) as u32;
                for t in mesh.indices.chunks(3).filter(|t| range.contains(&t[0])) {
                    let [a, b, c] = [0, 1, 2].map(|n| mesh.origin + mesh.vertices[t[n] as usize].position.as_dvec3() - foot);
                    // Where the line foot + up * h meets the triangle.
                    let normal = (b - a).cross(c - a);
                    let along = normal.dot(up);
                    if along.abs() < 1e-9 {
                        continue;
                    }
                    let h = normal.dot(a) / along;
                    let p = up * h;
                    let inside = |u: DVec3, v: DVec3| (v - u).cross(p - u).dot(normal) >= -1e-9;
                    if inside(a, b) && inside(b, c) && inside(c, a) {
                        out.push(h);
                    }
                }
            }
            first += count;
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// The inventory's records lie on the decks they are matched to, and
/// say they are as long: the National Bridge Inventory and the map are
/// independent, and most decks of the map are within a few metres of
/// the length their record gives.
#[test]
fn the_inventory_agrees_with_the_decks_it_is_matched_to() {
    let matched: Vec<&Span> = spans().spans.iter().filter(|s| s.inventory.is_some()).collect();
    assert!(matched.len() > 4000, "{} decks with a record", matched.len());
    let mut off: Vec<f64> = matched
        .iter()
        .map(|s| {
            let record = &s.inventory.as_ref().unwrap().record;
            ((s.mapped[1] - s.mapped[0]) / record.structure_length - 1.0).abs()
        })
        .collect();
    off.sort_by(f64::total_cmp);
    let median = off[off.len() / 2];
    let within = off.iter().filter(|&&o| o < 0.25).count() as f64 / off.len() as f64;
    assert!(median < 0.1 && within > 0.75, "lengths off by {median:.3} in the median, {within:.3} within a quarter");
    // Embarcadero Road over US 101 in Palo Alto: Caltrans 37 0150, two
    // decks side by side in the map.
    let embarcadero = named("Embarcadero Road", Class::Primary);
    let over_101: Vec<&&Span> = embarcadero.iter().filter(|s| s.inventory.as_ref().is_some_and(|m| m.record.structure_number.trim() == "37 0150")).collect();
    assert_eq!(over_101.len(), 2, "{:?}", embarcadero.iter().map(|s| (s.id, s.inventory.as_ref().map(|m| &m.record.structure_number))).collect::<Vec<_>>());
    for s in over_101 {
        let m = s.inventory.as_ref().unwrap();
        assert!(m.distance < 30.0 && m.record.facility_carried.contains("EMBARCADERO"), "{}: {:?}", s.id, m.why);
        assert!(s.crossings.iter().filter(|c| c.what == "motorway").count() == 2, "{}: passes over both carriageways of US 101", s.id);
    }
}

/// Every deck leaves what passes under it the clearance asked for: the
/// plan says so of each, and the deck as built, cast through from above
/// where it crosses US 101 at Embarcadero Road, has its soffit there. A
/// surveyed deck's roadway is as measured: where it leaves less, the
/// height of what passes under, sampled from the ground, is the doubt,
/// and such crossings are named and must stay few.
#[test]
fn every_deck_clears_what_passes_under() {
    let mut short = Vec::new();
    let mut measured = Vec::new();
    let mut count = 0;
    for summary in summaries().values() {
        let surveyed = spans().get(summary.id).is_some_and(|s| !s.surveyed.is_empty());
        for c in &summary.crossings {
            count += 1;
            if c.soffit - c.under < c.clearance.value - 0.01 {
                let at = (summary.id, c.what.clone(), c.soffit - c.under, c.clearance.value);
                if surveyed { measured.push(at) } else { short.push(at) }
            }
        }
    }
    println!("{} crossings under surveyed decks short of their clearance: {measured:?}", measured.len());
    assert!(count > 15_000, "{count} crossings");
    assert!(short.is_empty(), "{} crossings short of their clearance: {:?}", short.len(), &short[..short.len().min(10)]);
    assert!(measured.len() <= 4, "{} crossings under surveyed decks short of their clearance: {measured:?}", measured.len());
    // The deck as built.
    for s in named("Embarcadero Road", Class::Primary).iter().filter(|s| s.crossings.iter().any(|c| c.what == "motorway")) {
        let summary = &summaries()[&s.id];
        for c in summary.crossings.iter().filter(|c| c.what == "motorway") {
            let (lat, lon) = on_axis(s, c.station);
            let hits = surfaces(s.id, lat, lon);
            assert!(hits.len() >= 2, "deck {} at {:.0} m: {hits:?}", s.id, c.station);
            let soffit = hits[0];
            assert!(soffit - c.under >= c.clearance.value - 0.05, "deck {}: its soffit {:.2} m over US 101, not {:.2}", s.id, soffit - c.under, c.clearance.value);
            // The clearance is the inventory's: 4.62 m, item 54B.
            assert!((c.clearance.value - 4.62).abs() < 0.01, "{:?}", c.clearance);
        }
    }
}

/// A deck meets the road on the ground at both ends: its roadway on the
/// axis there is `END_BELOW` over the terrain the page draws, read here
/// from the built tiles, not from what the surveyor sampled.
#[test]
fn every_deck_meets_the_ground_at_its_ends() {
    let index = built::index();
    let terrain = |lat: f64, lon: f64| -> f64 {
        let id = (0..=13u8).rev().map(|l| TileId::containing(l, lat, lon)).find(|&id| index.locate(id).is_some()).unwrap();
        terrain::decode(&fs::read(index.locate(id).unwrap()).unwrap()).unwrap().height(lat, lon)
    };
    // How far a point is outside the nearest road on the ground beside
    // a deck or joined to its approach, m.
    let ground_road = |s: &Span, lat: f64, lon: f64| -> f64 {
        let at = |p: [f64; 2]| geodesy::to_ecef(Geodetic::from_degrees(p[0], p[1], 0.0));
        let here = at([lat, lon]);
        s.beside
            .iter()
            .chain(&s.branches)
            .flat_map(|b| {
                b.axis.windows(2).map(move |w| {
                    let (a, c) = (at(w[0]), at(w[1]));
                    let t = ((here - a).dot(c - a) / (c - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                    (a + (c - a) * t).distance(here) - b.width / 2.0
                })
            })
            .fold(f64::INFINITY, f64::min)
    };
    let mut checked = 0;
    let mut off = Vec::new();
    let mut shared = Vec::new();
    for (n, s) in spans().spans.iter().enumerate().filter(|(n, _)| n % 7 == 0) {
        let _ = n;
        let Some(summary) = summaries().get(&s.id) else { continue };
        for end in 0..2 {
            // Where it was carried on over the road, or a mapped end on
            // the ground.
            let carried = summary.deck[end] != s.mapped[end];
            if !carried && !matches!(s.ends[end], End::Ground { .. }) {
                continue;
            }
            let (lat, lon) = on_axis(s, summary.deck[end]);
            let ground = terrain(lat, lon);
            // The terrain is carved to `END_BELOW` under the roadway at a
            // deck's end, so that the road on the ground meets the deck.
            let miss = (summary.ends[end][0] - ground - landmark::embankment::END_BELOW).abs();
            if miss > 0.03 {
                // A road on the ground within a cell of the terrain's
                // finest lattice keeps its ground (`landmark::embankment`).
                if ground_road(s, lat, lon) < LATTICE { shared.push((s.id, end, miss)) } else { off.push((s.id, end, miss)) }
            }
            checked += 1;
        }
    }
    off.sort_by(|a, b| b.2.total_cmp(&a.2));
    shared.sort_by(|a, b| b.2.total_cmp(&a.2));
    println!("{} of {checked} ends more than 3 cm off the terrain: {:?}", off.len(), off);
    println!("{} of {checked} more beside a road on the ground: {:?}", shared.len(), shared);
    assert!(checked > 1500, "{checked} ends");
    // Where the carve cannot reach the road: an end over another deck
    // (README.md, what is still simplified).
    assert!((off.len() as f64) < 0.005 * checked as f64, "{} of {checked} ends more than 3 cm off {} m over the ground: {:?}", off.len(), landmark::embankment::END_BELOW, &off[..off.len().min(10)]);
    // Where a road on the ground passes within a cell of the end: the
    // lattice cannot hold both, and the road on the ground keeps its
    // ground (README.md, what is still simplified).
    assert!((shared.len() as f64) < 0.03 * checked as f64, "{} of {checked} ends beside a road on the ground: {:?}", shared.len(), &shared[..shared.len().min(10)]);
}

/// The roads stop where a deck begins and run on where it ends; what
/// passes under it runs on underneath. Embarcadero Road over US 101:
/// on its deck there is no road of its class on the ground, past each
/// end a road is, and under it the freeway is whole.
#[test]
fn roads_stop_at_a_deck_and_run_on_under_it() {
    use roads_built::at;
    for s in named("Embarcadero Road", Class::Primary).iter().filter(|s| s.crossings.iter().any(|c| c.what == "motorway")) {
        let summary = &summaries()[&s.id];
        let [from, to] = summary.deck;
        let primary_at = |lat: f64, lon: f64| at(13, lat, lon).is_some_and(|tile| tile.at(lat, lon).iter().any(|(line, _)| line.class == Class::Primary));
        for k in 1..10 {
            let station = from + 3.0 + (to - from - 6.0) * k as f64 / 10.0;
            let (lat, lon) = on_axis(s, station);
            assert!(!primary_at(lat, lon), "deck {}: Embarcadero Road drawn on the ground under its deck at {station:.0} m", s.id);
        }
        for (station, what) in [(from - 4.0, "before"), (to + 4.0, "after")] {
            if station < 0.0 || station > s.length {
                continue;
            }
            // The road the axis runs on: past a junction at the deck's
            // end, the way straight on, of whatever class.
            let (lat, lon) = on_axis(s, station);
            let any = at(13, lat, lon).is_some_and(|tile| !tile.at(lat, lon).is_empty());
            assert!(any, "deck {}: no road on the ground {what} it, at {station:.0} m", s.id);
        }
        // What passes under the deck, not under its approaches.
        for c in s.crossings.iter().filter(|c| c.what == "motorway" && (from..=to).contains(&c.station)) {
            let (lat, lon) = on_axis(s, c.station);
            let under = at(13, lat, lon).map_or(Vec::new(), |tile| tile.at(lat, lon).into_iter().map(|(line, _)| line.class).collect());
            assert!(under.contains(&Class::Motorway), "deck {}: US 101 not drawn under it at {:.0} m: {under:?}", s.id, c.station);
        }
    }
}

/// The road rises and falls no steeper than its class's grade
/// (landmark/src/grade.rs, from Caltrans's Highway Design Manual, table
/// 204.3), but where a survey has the deck, or a joint in the air or a
/// crossing's clearance leaves it no room: those are counted, and must
/// stay few.
#[test]
fn grades_are_the_rule_s() {
    let all: Vec<&Summary> = summaries().values().collect();
    let rule = |s: &Summary| {
        let class = road::class::CLASSES.iter().copied().find(|c| c.name() == s.carries).unwrap_or(Class::Street);
        landmark::grade::design(class).grade
    };
    let steep: Vec<(i64, f64)> = all.iter().filter(|s| s.length > 20.0 && s.surveyed_off.is_none() && s.grade > rule(s) + 0.0005).map(|s| (s.id, s.grade)).collect();
    let share = steep.len() as f64 / all.len() as f64;
    println!("{} of {} decks steeper than their class's grade", steep.len(), all.len());
    assert!(share < 0.02, "{} of {} decks of 20 m and more steeper than their class's grade: {:?}", steep.len(), all.len(), &steep[..steep.len().min(10)]);
}

/// The tree: every node's file is there under the digest its parent
/// names, decodes, holds decks of the level's tolerance, and the whole
/// is held to its budget.
#[test]
fn the_tree_is_sound_and_held_to_its_budget() {
    let root = root();
    let mut stack = root.roots.clone();
    let (mut files, mut bytes, mut parts) = (0usize, 0u64, 0usize);
    let mut largest = 0u64;
    while let Some(node) = stack.pop() {
        let path = node.path(&root.dir);
        let file = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(landmark::index::digest(&file), node.digest, "{path}");
        assert_eq!(file.len() as u64, node.bytes);
        let tile = Tile::decode(&file).unwrap();
        assert_eq!(tile.id, node.id());
        assert!((tile.model.tolerance as f64 - tolerance(tile.id.level)).abs() < 1e-6);
        for child in &tile.children {
            assert_eq!(child.id().ancestor(tile.id.level), tile.id);
            assert!(child.fade <= node.fade + 1e-3);
        }
        files += 1;
        bytes += file.len() as u64;
        largest = largest.max(file.len() as u64);
        parts += tile.parts.len();
        stack.extend(tile.children);
    }
    assert!(files > 5_000 && parts > 30_000, "{files} files, {parts} parts");
    // The budget: no tile over 512 kB, the whole under 90 MB.
    assert!(largest <= 512_000, "a tile of {largest} bytes");
    assert!(bytes <= 90_000_000, "{bytes} bytes in all");
}

/// What the generator does not make is said of each deck: the Golden
/// Gate Bridge is a suspension bridge, drawn as its deck alone.
#[test]
fn structures_not_made_are_named() {
    let golden_gate: Vec<&Summary> = summaries().values().filter(|s| s.name == "Golden Gate Bridge" && s.carries == "motorway").collect();
    assert!(!golden_gate.is_empty());
    assert!(golden_gate.iter().all(|s| s.unmade.is_some()), "{:?}", golden_gate.iter().map(|s| &s.unmade).collect::<Vec<_>>());
}

/// Where a survey has the deck, its heights are the survey's: the 2025
/// survey's returns classified as bridge deck over US 101 at
/// Embarcadero Road set both of Embarcadero's decks, which then come
/// down to the ground at the rule's grade beyond the survey.
#[test]
fn lidar_sets_the_heights_where_a_survey_has_them() {
    let surveyed: Vec<&Summary> = summaries().values().filter(|s| s.surveyed_off.is_some()).collect();
    assert!(surveyed.len() >= 12, "{} decks with heights from lidar", surveyed.len());
    for s in named("Embarcadero Road", Class::Primary).iter().filter(|s| s.crossings.iter().any(|c| c.what == "motorway")) {
        let summary = &summaries()[&s.id];
        assert_eq!(summary.heights, landmark::girder::Basis::Measured, "deck {}", s.id);
        let [mean, most] = summary.surveyed_off.unwrap();
        // The survey and the rule agree to a metre over the freeway on
        // average, and to 1.5 m at most: the rule's girders are AASHTO's
        // least depth for the deeper of the main and approach spans.
        assert!(mean < 1.0 && most < 1.5, "deck {}: {mean:.2} m from the rule on average, {most:.2} m at most", s.id);
    }
}

/// No regional deck runs on fill: the terrain is shaped to the
/// approaches at build time (landmark/src/embankment.rs), and the deck
/// is the mapped bridge.
#[test]
fn approaches_are_terrain_not_fill() {
    let filled: Vec<i64> = summaries().values().filter(|s| !s.fills.is_empty()).map(|s| s.id).collect();
    assert!(filled.is_empty(), "{} decks on fill: {:?}", filled.len(), &filled[..filled.len().min(10)]);
}

/// Where a ramp leaves a viaduct in the air and the two overlap, the
/// ramp's roadway is under the viaduct's, by `UNDER` at least, so that
/// the two do not fight for depth; its barriers begin where it leaves.
#[test]
fn a_ramp_is_under_the_deck_it_leaves() {
    let mut checked = 0;
    for s in spans().spans.iter() {
        let Some(summary) = summaries().get(&s.id) else { continue };
        for end in 0..2 {
            let End::Deck { span: parent, .. } = s.ends[end] else { continue };
            let Some(other) = summaries().get(&parent) else { continue };
            // The end itself: under the parent's roadway there.
            let parent_span = spans().get(parent).unwrap();
            let foot = landmark::viaduct::Footprint::new(parent_span, other);
            let (lat, lon) = on_axis(s, summary.deck[end]);
            if !foot.contains(lat, lon, 0.0) || summary.crossings.iter().any(|c| (c.station - summary.deck[end]).abs() < 30.0) {
                continue;
            }
            let ours = summary.ends[end][0];
            let theirs = summary.ends[end][1] + landmark::viaduct::UNDER;
            assert!(ours <= theirs - landmark::viaduct::UNDER + 0.005, "deck {}: its end at {ours:.3} m, the deck it leaves at {theirs:.3} m", s.id);
            checked += 1;
        }
    }
    assert!(checked > 100, "{checked} ends checked");
}

/// Golden Gate Bridge District, Design & Construction Stats: 4,200 ft
/// between towers. NOAA's September 2025 topobathymetry stops offshore;
/// the 2010 Golden Gate survey measures the road across the channel.
#[test]
fn the_golden_gate_has_a_measured_deck_and_an_open_main_span() {
    let decks:Vec<_>=spans().spans.iter().filter(|s|s.name=="Golden Gate Bridge").collect();
    assert_eq!(decks.len(),2);
    for deck in decks {
        assert!(deck.surveyed.len()>500);
        let made=&summaries()[&deck.id];
        assert!(made.piers.windows(2).any(|p|((p[1]-p[0])-4200.*0.3048).abs()<5.));
        assert!(made.piers.len()>2,"the approaches still have supports");
    }
}

/// OPAC's cross section for Caltrans (Fig. 4) gives the two slab
/// surfaces separated by 137 / 352 of its dimensioned 66 ft width.
/// Check both *regional meshes* at the same point in the W2 side span.
#[test]
fn the_west_bay_bridge_has_two_stacked_roadways() {
    let (lat, lon) = (37.79006, -122.38656);
    let road = |id| surfaces(id, lat, lon).into_iter().reduce(f64::max).unwrap();
    let (upper, lower) = (road(23874736), road(661905446));
    let underside = surfaces(23874736, lat, lon)[0];
    let headroom = underside - lower;
    assert!((headroom - (137.0 - 29.0) / 352.0 * 66.0 * 0.3048).abs() < 0.3,
            "upper underside {underside}, lower roadway {lower}, headroom {headroom}");
    let separation = upper-lower;
    // About two drawing pixels, plus the modeled pavement's crossfall.
    assert!((separation - 137.0/352.0*66.0*0.3048).abs()<0.3,
            "upper {upper}, lower {lower}, separation {separation}");
}

/// The two main slabs are at the engineering drawing's grade at T1.
#[test]
fn east_bay_suspension_decks_follow_the_published_elevation() {
    let sea = terrain::Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    let frame = landmark::plan::Plan::at(Geodetic::from_degrees(37.815265, -122.358506, 0.));
    for (id, height) in [(236348361, 55.173), (237731428, 54.333)] {
        let span = spans().get(id).unwrap();
        // Locate the point along each distinct mapped carriageway nearest
        // to the tower instead of testing the open space between the decks.
        let (_, lat, lon) = (0..=span.length as usize)
            .map(|s| {
                let (lat, lon) = on_axis(span, s as f64);
                let g = Geodetic::from_degrees(lat, lon, 0.);
                (frame.of(geodesy::to_ecef(g)).truncate().length(), lat, lon)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        let tops = surfaces(id, lat, lon);
        assert!(
            tops.iter()
                .any(|z| (z - sea.height(lat, lon) - height).abs() < 0.5),
            "{id} {tops:?}"
        );
        assert!(
            summaries()[&id]
                .profile_source
                .as_deref()
                .unwrap()
                .contains("TBPOC")
        );
    }
}

/// Hold the *built* underside to FHWA 35 0054, item 39, and the open
/// space between its supports to item 48. NOAA's Q TIDAL mark ties
/// local MHW to NAVD88 at this crossing.
#[test]
fn san_mateo_leaves_its_shipping_channel_open() {
    let geoid = source::load(
        std::path::Path::new(&std::env::var("GEOID18").unwrap()),
        source::Bounds {
            south: 37.57,
            west: -122.27,
            north: 37.60,
            east: -122.22,
        },
    )
    .unwrap()
    .unwrap();
    let decks = named("San Mateo - Hayward Bridge", Class::Motorway);
    assert_eq!(decks.len(), 2);
    for s in decks {
        let plan = &summaries()[&s.id];
        let record = &s.inventory.as_ref().unwrap().record;
        let channel = plan
            .piers
            .windows(2)
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
            .unwrap();
        assert!((channel[1] - channel[0] - record.max_span).abs() < 0.1);
        let half_channel = record.navigation_horizontal_clearance.expect("NBI item 40") / 2.;
        let published = record.navigation_vertical_clearance.expect("NBI item 39");
        for offset in [-half_channel, 0., half_channel] {
            let (lat, lon) = on_axis(s, plan.deck[0] + (channel[0] + channel[1]) / 2. + offset);
            let z = surfaces(s.id, lat, lon);
            let underside = geodesy::wgs84_to_nad83(Geodetic::from_degrees(lat, lon, z[0]));
            let navd = underside.height
                - geoid
                    .at(underside.lat.to_degrees(), underside.lon.to_degrees())
                    .unwrap();
            let clearance = navd - (4.801 - 2.932);
            // NBI reports decimetres. The source benchmark's published
            // vertical uncertainty is 0.052 m and the mesh has finite LOD.
            assert!(
                (clearance - published).abs() < 0.25,
                "way {} at {offset} m: underside clearance {clearance} m, NBI {published} m",
                s.id
            );
        }
        let mut gaps: Vec<_> = plan.piers.windows(2).map(|p| p[1] - p[0]).collect();
        gaps.sort_by(f64::total_cmp);
        let expected = if s.id == 42248740 { 30. } else { 90. } * 0.3048;
        assert!((gaps[gaps.len() / 2] - expected).abs() < 0.1);
    }
}

#[test]
fn san_mateo_approaches_agree_with_the_earlier_survey() {
    let measured: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/bridges/san_mateo.check.json").unwrap()).unwrap();
    // Test pavement well inside both shores, away from easing where
    // the terrestrial roads meet the drawn terrain. Use the point of
    // each independent five-metre bin, including its lateral offset.
    for (a, b) in [(-122.2619, -122.2606), (-122.1574, -122.1561)] {
        let mut residuals = Vec::new();
        for p in measured["profile"].as_array().unwrap().iter().step_by(4) {
            let (lat, lon, h) = (
                p[0].as_f64().unwrap(),
                p[1].as_f64().unwrap(),
                p[2].as_f64().unwrap(),
            );
            if lon < a || lon > b {
                continue;
            }
            let top = surfaces(42248740, lat, lon)
                .into_iter()
                .reduce(f64::max)
                .unwrap();
            residuals.push((top - h).abs());
        }
        residuals.sort_by(f64::total_cmp);
        assert!(residuals.len() >= 3, "{a}..{b}: {residuals:?}");
        eprintln!(
            "approach {a}..{b}: 2010 median {:.3} m from mesh ({} samples)",
            residuals[residuals.len() / 2],
            residuals.len()
        );
        // Dewberry's 21 checks on the older flight give 0.12 m at 95%.
        // The 2025 survey gives 0.0345 m RMSE (0.068 m at 95%).
        assert!(
            residuals[residuals.len() / 2] < 0.12 + 0.068,
            "{residuals:?}"
        );
    }
}

/// September 2025 lidar, class 90: three successive west-approach
/// standards and four at the east end, measured along the eastbound way.
/// Compare the emitted points with the tops above the actual deck mesh.
#[test]
fn san_mateo_lamps_follow_the_surveyed_standards() {
    let lamps: lights::Set =
        serde_json::from_slice(&fs::read("assets/bridges/san_mateo.lights.json").unwrap()).unwrap();
    assert!(lamps.lights.iter().all(|l| l.what == "roadway"));
    let deck = spans().get(42248740).unwrap();
    for (station, mount, offset) in [
        (173.2, 12.3, -5.8),
        (211.1, 12.3, -5.8),
        (249.2, 12.3, -5.8),
        (10732.2, 12.5, 5.9),
        (10777.7, 12.5, 5.9),
        (10823.5, 12.5, 5.9),
        (10869.5, 12.5, 5.9),
    ] {
        // The regional axis also includes the approach road before the
        // first bridge node, where the lidar stations begin.
        let along = deck.mapped[0] + station;
        let (lat, lon) = on_axis(deck, along);
        let (next_lat, next_lon) = on_axis(deck, along + 1.);
        let road = surfaces(deck.id, lat, lon)
            .into_iter()
            .reduce(f64::max)
            .unwrap();
        let g = Geodetic::from_degrees(lat, lon, road + mount);
        let at = geodesy::to_ecef(g);
        let ahead = geodesy::to_ecef(Geodetic::from_degrees(next_lat, next_lon, g.height)) - at;
        let right = ahead.cross(landmark::bridge::up(g)).normalize();
        let head = at + right * offset;
        let distance = lamps
            .lights
            .iter()
            .map(|l| DVec3::from(l.at).distance(head))
            .reduce(f64::min)
            .unwrap();
        // The object class includes arm and shaft. With the nominal pitch,
        // the surveyed stations are within a metre of the repeated spacing.
        assert!(
            distance < 1.,
            "lamp at {station} m misses by {distance:.2} m"
        );
    }
}

/// The delivered double deck and its trusses against Caltrans' channel
/// spans, the Coast Pilot clearances and the USCG western-channel RACON.
#[test]
fn richmond_cantilevers_clear_both_channels() {
    let lower = spans().get(24315544).unwrap();
    let upper = spans().get(393623386).unwrap();
    let record = &lower.inventory.as_ref().unwrap().record;
    assert_eq!(record.main.design_code, "10");
    assert_eq!(record.main_spans, 6);
    let geoid = source::load(
        std::path::Path::new(&std::env::var("GEOID18").unwrap()),
        source::Bounds {
            south: 37.92,
            north: 37.95,
            west: -122.48,
            east: -122.40,
        },
    )
    .unwrap()
    .unwrap();
    let above_mhw = |g: Geodetic| {
        let nad = geodesy::wgs84_to_nad83(g);
        nad.height
            - geoid
                .at(nad.lat.to_degrees(), nad.lon.to_degrees())
                .unwrap()
            - (5.189 - 3.528)
    };
    let plan = &summaries()[&lower.id];
    let channels: Vec<_> = plan
        .piers
        .windows(2)
        .filter(|p| (p[1] - p[0] - 1070. * 0.3048).abs() < 0.5)
        .collect();
    assert_eq!(channels.len(), 2, "two open 1,070 ft navigation spans");
    let truss =
        landmark::mesh::Model::decode(&fs::read("assets/landmarks/richmond_truss.0.lmk").unwrap())
            .unwrap()
            .mesh();
    let upper_plan = &summaries()[&upper.id];
    let limits = upper.truss_range.unwrap();
    assert!(
        upper_plan
            .piers
            .iter()
            .all(|s| !(limits[0]..=limits[1]).contains(&(upper_plan.deck[0] + s)))
    );
    for (i, pair) in channels.into_iter().enumerate() {
        let mid = plan.deck[0] + (pair[0] + pair[1]) / 2.;
        let (lat, lon) = on_axis(lower, mid);
        if i == 0 {
            let ways = Geodetic::from_degrees(lat, lon, 0.);
            let racon = Geodetic::from_degrees(37.9351944444, -122.4446111111, 0.);
            assert!(geodesy::to_ecef(ways).distance(geodesy::to_ecef(racon)) < 20.);
        }
        let (chart_width, chart_height) = [(1000., 185.), (970., 135.)][i];
        let mut least = f64::INFINITY;
        for x in [-0.5, 0., 0.5] {
            let (lat, lon) = on_axis(lower, mid + x * chart_width * 0.3048);
            let floor = surfaces(lower.id, lat, lon);
            assert!(!floor.is_empty());
            least = least.min(above_mhw(Geodetic::from_degrees(lat, lon, floor[0])));
        }
        // Charted clearances are whole feet. The measured surface carries
        // crossfall and the two charts specify slightly different channel widths.
        assert!(
            (least - chart_height * 0.3048).abs() < 0.5,
            "channel {i}: {least} m above MHW"
        );
        let frame = landmark::plan::Plan::at(Geodetic::from_degrees(lat, lon, 0.));
        let top = truss
            .vertices
            .iter()
            .map(|v| truss.origin + v.position.as_dvec3())
            .filter(|p| frame.of(*p).truncate().length() < 190.)
            .max_by(|a, b| frame.of(*a).z.total_cmp(&frame.of(*b).z))
            .unwrap();
        // BATA gives 325 ft for the highest steel. Caltrans specifies
        // identical trusses over channels separated in height by 50 ft.
        let h = above_mhw(geodesy::from_ecef(top));
        eprintln!("Channel {i}: span {:.2} m, clearance {least:.2} m, steel top {h:.2} m above MHW", pair[1] - pair[0]);
        assert!(
            (h - [325., 275.][i] * 0.3048).abs() < 1.0,
            "channel {i}: steel top {h} m"
        );
    }
}

#[test]
fn richmond_night_marks_both_channels_and_both_shore_approaches() {
    let set: lights::Set = serde_json::from_slice(
        &fs::read("assets/bridges/richmond.lights.json").unwrap()
    ).unwrap();
    let lamps_of = |what: &str| set.lights.iter().filter(|l| l.what == what).count();
    assert_eq!(lamps_of("channel_centre"), 4);
    assert_eq!(lamps_of("channel_pier"), 8);
    let longitudes: Vec<_> = set.lights.iter().filter(|l| l.what == "roadway")
        .map(|l| geodesy::from_ecef(DVec3::from(l.at)).lon.to_degrees()).collect();
    assert!(longitudes.iter().filter(|&&lon| lon < -122.46).count() >= 10);
    assert!(longitudes.iter().filter(|&&lon| lon > -122.42).count() >= 10);
}
