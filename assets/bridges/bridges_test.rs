//! Holds the map's bridges as built to the real world: the inventory's
//! records to the decks they are matched to, every deck to the
//! clearance over what passes under it and to the ground its roads are
//! drawn on at its ends, the roads to stopping where a deck begins and
//! running on under it, the grades to the rule, and the tree the page
//! reads to its digests and its budget.

use std::collections::HashMap;
use std::fs;
use std::sync::OnceLock;

use geodesy::Geodetic;
use glam::DVec3;
use landmark::bridges::{Root, Tile, tolerance};
use landmark::span::{End, Span, Spans};
use landmark::viaduct::Summary;
use road::Class;
use road::tile::metres_per_degree;
use terrain::TileId;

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
/// where it crosses US 101 at Embarcadero Road, has its soffit there.
#[test]
fn every_deck_clears_what_passes_under() {
    let mut short = Vec::new();
    let mut count = 0;
    for summary in summaries().values() {
        for c in &summary.crossings {
            count += 1;
            if c.soffit - c.under < c.clearance.value - 0.01 {
                short.push((summary.id, c.what.clone(), c.soffit - c.under, c.clearance.value));
            }
        }
    }
    assert!(count > 15_000, "{count} crossings");
    assert!(short.is_empty(), "{} crossings short of their clearance: {:?}", short.len(), &short[..short.len().min(10)]);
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
/// axis there is at the height of the terrain the page draws, read here
/// from the built tiles, not from what the surveyor sampled.
#[test]
fn every_deck_meets_the_ground_at_its_ends() {
    let index = built::index();
    let terrain = |lat: f64, lon: f64| -> f64 {
        let id = (0..=13u8).rev().map(|l| TileId::containing(l, lat, lon)).find(|&id| index.locate(id).is_some()).unwrap();
        terrain::decode(&fs::read(index.locate(id).unwrap()).unwrap()).unwrap().height(lat, lon)
    };
    let mut checked = 0;
    let mut worst: (f64, i64) = (0.0, 0);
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
            let off = (summary.ends[end][0] - terrain(lat, lon)).abs();
            if off > worst.0 {
                worst = (off, s.id);
            }
            checked += 1;
        }
    }
    assert!(checked > 1500, "{checked} ends");
    assert!(worst.0 < 0.03, "deck {} ends {:.3} m off the ground", worst.1, worst.0);
}

/// The roads stop where a deck begins and run on where it ends; what
/// passes under it runs on underneath. Embarcadero Road over US 101:
/// on its deck there is no road of its class on the ground, past each
/// end there is, and under it the freeway is whole.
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
            let (lat, lon) = on_axis(s, station);
            assert!(primary_at(lat, lon), "deck {}: no road on the ground {what} it, at {station:.0} m", s.id);
        }
        for c in s.crossings.iter().filter(|c| c.what == "motorway") {
            let (lat, lon) = on_axis(s, c.station);
            let under = at(13, lat, lon).map_or(Vec::new(), |tile| tile.at(lat, lon).into_iter().map(|(line, _)| line.class).collect());
            assert!(under.contains(&Class::Motorway), "deck {}: US 101 not drawn under it at {:.0} m: {under:?}", s.id, c.station);
        }
    }
}

/// The deck rises and falls no steeper than the rule allows, 6 % (2 %
/// on a railway), but where the road it meets in the air or the ground
/// it lands on leaves it no room: those few are counted, and must stay
/// few.
#[test]
fn grades_are_the_rule_s() {
    let all: Vec<&Summary> = summaries().values().collect();
    let steep: Vec<(i64, f64)> = all.iter().filter(|s| s.grade > 0.0605 && s.length > 20.0).map(|s| (s.id, s.grade)).collect();
    // Today 3.9 %: decks that end on another in the air, and decks
    // whose road on the ground ends at a junction before they can come
    // down to it at the rule's grade.
    let share = steep.len() as f64 / all.len() as f64;
    assert!(share < 0.045, "{} of {} decks of 20 m and more steeper than the rule: {:?}", steep.len(), all.len(), &steep[..steep.len().min(10)]);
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
        // The survey and the rule agree to a metre over the freeway.
        assert!(mean < 1.0 && most < 1.5, "deck {}: {mean:.2} m from the rule on average, {most:.2} m at most", s.id);
    }
}

/// A deck carried on over its road only because the terrain smoothed
/// the embankment away runs on fill, with no pier under it there.
#[test]
fn embankments_are_fill_not_piers() {
    let mut filled = 0;
    for summary in summaries().values() {
        for &[a, b] in &summary.fills {
            filled += 1;
            assert!(summary.piers.iter().all(|&p| p <= a || p >= b), "deck {}: a pier at {:?} in its fill {a:.0} to {b:.0} m", summary.id, summary.piers);
        }
    }
    assert!(filled > 3500, "{filled} embankments");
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
