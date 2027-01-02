//! Holds the buildings as built to the real world: San Francisco's
//! skyline to its published heights, Microsoft's heights to the map's
//! where both have one, the buildings of a few cities to the census's
//! count of their homes, nothing in the bay or on a runway, the
//! landmarks standing once, and the tree the page reads to its digests
//! and its budget. README, "Buildings".

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use building::record::{Footprint, decode_buildings, decode_footprints};
use building::shape::{self, Plane};
use building::tile::{LookFrom, Part, Root, Tile};
use building::{Basis, Building, Source};
use terrain::TileId;

const WORK: &str = "assets/buildings/bay_area_work";
/// The blocks whose buildings the tests read: San Francisco's two, the
/// peninsula's three, and Oakland's.
const BLOCKS: [&str; 6] = ["10_327_726", "10_327_727", "10_328_724", "10_329_724", "10_329_725", "10_328_727"];

fn buildings() -> &'static Vec<Building> {
    static ALL: OnceLock<Vec<Building>> = OnceLock::new();
    ALL.get_or_init(|| {
        BLOCKS
            .iter()
            .flat_map(|b| {
                let path = format!("{WORK}/{b}.buildings");
                decode_buildings(&fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
            })
            .collect()
    })
}

fn middle(rings: &[Vec<[f64; 2]>]) -> [f64; 2] {
    let plane = Plane::new(rings[0][0]);
    plane.from_plane(shape::centroid(&rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect::<Vec<_>>()))
}

/// Metres between two points, degrees.
fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    Plane::new(a).to_plane(b).iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// The tallest building standing on a point, or whose middle is within
/// 25 m of it.
fn tallest_at(p: [f64; 2]) -> Option<&'static Building> {
    buildings()
        .iter()
        .filter(|b| (b.rings[0][0][0] - p[0]).abs() < 0.003 && (b.rings[0][0][1] - p[1]).abs() < 0.003)
        .filter(|b| shape::contains(&b.rings, p) || apart(middle(&b.rings), p) < 25.0)
        .max_by(|a, b| a.top().total_cmp(&b.top()))
}

/// The twenty tallest buildings of San Francisco but the Salesforce
/// Tower (a landmark of its own): their heights as "List of tallest
/// buildings in San Francisco", Wikipedia, read 2026-11-28, gives them
/// (to the architectural top, spires included, antennas not), and a
/// point in each, from its outline in the map.
const SKYLINE: [(&str, f64, f64, f64); 20] = [
    ("Transamerica Pyramid", 37.79517, -122.40260, 260.0),
    ("181 Fremont", 37.78979, -122.39536, 246.9),
    ("555 California Street", 37.79209, -122.40378, 237.4),
    ("345 California Center", 37.79262, -122.40045, 211.8),
    ("Millennium Tower", 37.79048, -122.39622, 196.6),
    ("The Avery", 37.78777, -122.39453, 188.4),
    ("Park Tower at Transbay", 37.79043, -122.39426, 184.5),
    ("One Rincon Hill", 37.78576, -122.39219, 184.4),
    ("101 California Street", 37.79287, -122.39786, 183.0),
    ("Salesforce West", 37.79051, -122.39724, 183.0),
    ("575 Market Street", 37.78957, -122.40046, 174.7),
    ("Four Embarcadero Center", 37.79532, -122.39617, 173.7),
    ("One Embarcadero Center", 37.79449, -122.39962, 173.4),
    ("44 Montgomery Street", 37.78969, -122.40184, 172.3),
    ("Spear Tower", 37.79324, -122.39452, 172.0),
    ("One Sansome Street", 37.79046, -122.40121, 168.0),
    ("The Harrison", 37.78640, -122.39202, 165.0),
    ("One Front Street", 37.79168, -122.39875, 164.0),
    ("McKesson Plaza", 37.78878, -122.40266, 161.2),
    ("First Market Tower", 37.79039, -122.39924, 161.2),
];

#[test]
fn the_skyline_stands_at_its_published_heights() {
    let index = landmark::index::Index::from_json(
        &fs::read_to_string("assets/landmarks/landmarks.json").unwrap(),
    ).unwrap();
    let district = index.landmarks.iter().find(|e| e.name == "San Francisco Financial District").unwrap();
    let towers = landmark::mesh::Model::decode(&fs::read(&district.levels[0].path).unwrap()).unwrap().mesh();
    let mut report = String::new();
    let mut worst: f64 = 0.0;
    for (name, lat, lon, published) in SKYLINE {
        let (height, basis) = if let Some(entry) = index.landmarks.iter().find(|e| e.name == name) {
            let plane = landmark::plan::Plan::at(geodesy::Geodetic::from_degrees(lat, lon, 0.));
            assert!(plane.of(entry.centre()).truncate().length() < 25., "{name}: wrong site");
            let model = fs::read(&entry.levels[0].path).unwrap();
            let mesh = landmark::mesh::Model::decode(&model).unwrap().mesh();
            let (low, high) = mesh.vertices.iter().map(|v| {
                plane.of(mesh.origin + v.position.as_dvec3()).z
            }).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
            (high - low, String::from("landmark survey"))
        } else if let Some(height) = {
            // Only this shaft of the shared district mesh. The next tower
            // is at least 60 m from each published test point.
            let site = landmark::plan::Plan::at(geodesy::Geodetic::from_degrees(lat, lon, 0.));
            let (lo, hi) = towers.vertices.iter()
                .map(|v| site.of(towers.origin + v.position.as_dvec3()))
                .filter(|p| p.truncate().length() < 34.)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
            (hi > lo).then_some(hi - lo)
        } {
            assert!(tallest_at([lat, lon]).is_none_or(|b| b.top() < 100.), "{name}: duplicate tower");
            (height, String::from("district survey"))
        } else {
            let b = tallest_at([lat, lon]).unwrap_or_else(|| panic!("{name}: missing"));
            (b.top(), format!("{:?}", b.basis))
        };
        let off = (height - published) / published;
        report += &format!("{name}: {height:.1} m by {basis}, published {published} m, {:+.1}%\n", 100.0 * off);
        worst = worst.max(off.abs());
    }
    eprintln!("{report}");
    assert!(worst < 0.06, "a tower more than 6% from its published height:\n{report}");
}

/// The twelve tallest buildings of Oakland, none of them a landmark,
/// with heights in the map for none: as "List of tallest buildings in
/// Oakland, California", Wikipedia (revision 1364513472, read
/// 2026-11-29), gives their heights ("standard height measurement",
/// spires and architectural details included, antennas not) and
/// places.
const OAKLAND: [(&str, f64, f64, f64); 12] = [
    ("Ordway Building", 37.809977, -122.264117, 123.1),
    ("Atlas", 37.80345, -122.26992, 122.9),
    ("1900 Broadway", 37.808251, -122.268393, 120.4),
    ("Kaiser Center", 37.80878, -122.26401, 118.7),
    ("17th and Broadway", 37.806333, -122.269464, 114.3),
    ("Lake Merritt Plaza", 37.807652, -122.265104, 113.1),
    ("1111 Broadway", 37.802854, -122.272893, 109.7),
    ("Kaiser Engineering Building", 37.805987, -122.265263, 102.4),
    ("Clorox Building", 37.803475, -122.272322, 100.6),
    ("Ronald V. Dellums Federal Building North", 37.805193, -122.274635, 100.0),
    ("Ronald V. Dellums Federal Building South", 37.804604, -122.275005, 100.0),
    ("Elihu M. Harris State Office Building", 37.806449, -122.273506, 100.0),
];

/// Oakland's towers at their published heights. The map has a height
/// for each of these (USGS's point cloud of the county, `@usgs_ept`,
/// settles the buildings about them it has none for); ten are within
/// 1.5% of the list. The two towers of the Dellums Federal Building are
/// 81.7 m in the map, 96.5 m in the point cloud and 100 m in the list:
/// the build overrides the map with the point cloud's
/// (`overrides.json`), 3.5% under the list.
#[test]
fn oakland_stands_at_its_published_heights() {
    let mut report = String::new();
    let mut worst: f64 = 0.0;
    for (name, lat, lon, published) in OAKLAND {
        let b = tallest_at([lat, lon]).unwrap_or_else(|| panic!("{name}: missing"));
        let off = (b.top() - published) / published;
        report += &format!("{name}: {:.1} m by {:?}, published {published} m, {:+.1}%\n", b.top(), b.basis, 100.0 * off);
        worst = worst.max(off.abs());
    }
    eprintln!("{report}");
    assert!(worst < 0.05, "an Oakland tower more than 5% from its published height:\n{report}");
}

#[test]
fn the_district_replaces_every_selected_way_and_part() {
    #[derive(serde::Deserialize)]
    struct Ownership {
        osm_ways: std::collections::HashSet<i64>,
    }
    let survey: Ownership = serde_json::from_slice(
        &fs::read("assets/landmarks/financial.survey.json").unwrap(),
    ).unwrap();
    assert!(survey.osm_ways.len() >= 38);
    for b in buildings() {
        if let Source::Way(id) = b.source {
            assert!(!survey.osm_ways.contains(&id), "district way {id} stands twice");
        }
    }
}

#[test]
fn the_salesforce_tower_stands_once() {
    // 415 Mission Street: the landmark's, and no ordinary building's.
    let at = [37.78978, -122.39696];
    assert!(tallest_at(at).is_none_or(|b| b.top() < 30.0), "an ordinary building at the Salesforce Tower: {:?}", tallest_at(at).map(|b| (b.source, b.top())));
    let index = fs::read_to_string("assets/landmarks/landmarks.json").unwrap();
    assert!(index.contains("\"Salesforce Tower\""));
    // Its way, and the Cow Palace's, are not among the buildings.
    for id in [431972186, 29397734] {
        assert!(buildings().iter().all(|b| b.source != Source::Way(id)), "way {id} is a landmark's");
    }
}

/// The map draws these outlines in part only: the ground their parts
/// leave is a building, and no building stands on another's ground.
#[test]
fn an_outline_stands_where_its_parts_leave_it_open() {
    // Its source, the least ground its parts leave, m², a point there,
    // and a point in one of its parts.
    let places = [
        // The San Francisco Centre: the old Emporium, and its tower.
        (Source::Way(332627424), 20_000.0, [37.78410, -122.40638], [37.78352, -122.40688]),
    ];
    for (source, least, open, part) in places {
        let left: Vec<&Building> = buildings().iter().filter(|b| b.source == source).collect();
        let ground: f64 = left
            .iter()
            .map(|b| {
                let plane = Plane::new(b.rings[0][0]);
                shape::area(&b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect::<Vec<_>>())
            })
            .sum();
        assert!(ground > least, "{source:?}: {ground:.0} m² of its parts' open ground is built");
        for (p, name) in [(open, "the open ground"), (part, "a part")] {
            let on: Vec<Source> = buildings().iter().filter(|b| shape::contains(&b.rings, p)).map(|b| b.source).collect();
            assert_eq!(on.len(), 1, "{source:?}, {name}: {on:?}");
            assert_eq!(on[0] == source, name == "the open ground", "{source:?}, {name}: {on:?}");
        }
    }
}

/// The roofs that the lidar shows to slope from their walls, as they are
/// drawn at the two finest levels: over the whole of each building, once,
/// and no higher than they were measured. Stanford's campus has most.
#[test]
fn hipped_roofs_cover_their_buildings() {
    let list: Vec<&Building> = buildings().iter().filter(|b| b.roof == building::Roof::Hipped && b.basis == Basis::Lidar && b.kind != building::Kind::House).collect();
    let campus = list.iter().filter(|b| (37.419..37.444).contains(&b.rings[0][0][0]) && (-122.186..-122.152).contains(&b.rings[0][0][1])).count();
    assert!(campus > 150, "{campus} pitched roofs on the campus");
    let (mut triangles, mut flat, mut slowest) = (0, Vec::new(), (std::time::Duration::ZERO, list[0].source));
    for level in [16, 15] {
        for b in &list {
            let origin = building::look::foot_of(&b.rings, b.base);
            let (part, _) = building::lod::individuals(level, &[*b], origin).remove(0);
            let clock = std::time::Instant::now();
            let mesh = building::mesh::mesh(&part, origin);
            slowest = slowest.max((clock.elapsed(), b.source));
            let up = building::mesh::axes(origin)[2].as_vec3();
            let at = |i: u32| mesh.vertices[i as usize].position - part.anchor;
            let (mut ground, mut level_roof) = (0.0, true);
            for t in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
                ground += (b - a).cross(c - a).dot(up) / 2.0;
                let high = [a, b, c].map(|p| p.dot(up));
                level_roof &= high.iter().all(|h| (h - high[0]).abs() < 0.01) || (b - a).cross(c - a).normalize_or_zero().dot(up) < 0.1;
                assert!(high.iter().all(|&h| h < part.height + part.rise + 0.1), "{:?}: a roof over its top", mesh.vertices.len());
            }
            let outline = shape::area(&part.rings.iter().map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect::<Vec<_>>());
            assert!((ground as f64 - outline).abs() < 0.01 * outline, "{:?}: a roof of {ground:.0} m² over {outline:.0}", b.source);
            triangles += mesh.indices.len() / 3;
            if level_roof {
                flat.push((level, b.source, part.rings.iter().map(|r| r.len()).sum::<usize>()));
            }
        }
    }
    eprintln!("{} pitched roofs, {campus} on the campus; {triangles} triangles at two levels; slowest {slowest:?}; drawn flat {flat:?}", list.len());
    assert!(flat.len() * 50 < list.len() * 2, "more than one in fifty is drawn flat: {flat:?}");
}

fn footprints(name: &str) -> Vec<Footprint> {
    let path = format!("{WORK}/{name}.footprints");
    decode_footprints(&fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// Microsoft's heights against the map's in San Francisco, whose came
/// from the city's lidar: the median of Microsoft's less the map's, by
/// the map's height. What `building::rules::TRUSTED` rests on; a new
/// release of Microsoft's that changes it is noticed here.
#[test]
fn microsoft_s_heights_are_low_the_taller_the_building() {
    let map: Vec<Footprint> = footprints("10_327_726").into_iter().filter(|f| f.height.is_some() && !f.part).collect();
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (n, f) in map.iter().enumerate() {
        let m = middle(&f.rings);
        cells.entry(((m[0] / 0.0005).floor() as i64, (m[1] / 0.0005).floor() as i64)).or_default().push(n);
    }
    let mut by: [Vec<f64>; 4] = Default::default();
    // San Francisco's two blocks' share of each of Microsoft's files.
    let files = (0..).take_while(|n| PathBuf::from(format!("{WORK}/microsoft_{n}")).is_dir());
    for (n, block) in files.flat_map(|n| ["10_327_726", "10_327_727"].map(|b| (n, b))) {
        for m in footprints(&format!("microsoft_{n}/{block}")) {
            let Some(h) = m.height else { continue };
            let c = middle(&m.rings);
            if !(37.70..37.83).contains(&c[0]) || !(-122.52..-122.35).contains(&c[1]) {
                continue;
            }
            let key = ((c[0] / 0.0005).floor() as i64, (c[1] / 0.0005).floor() as i64);
            let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (key.0 + i, key.1 + j))).flat_map(|k| cells.get(&k).into_iter().flatten());
            for &o in near {
                if apart(middle(&map[o].rings), c) < 4.0 {
                    let theirs = map[o].height.unwrap() as f64;
                    let class = match theirs {
                        t if t < 10.0 => 0,
                        t if t < 20.0 => 1,
                        t if t < 40.0 => 2,
                        _ => 3,
                    };
                    by[class].push(h as f64 - theirs);
                    break;
                }
            }
        }
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let found: Vec<(usize, f64)> = by.iter_mut().map(|v| (v.len(), median(v))).collect();
    eprintln!("Microsoft less the map, by the map's height (under 10 m, 10 to 20, 20 to 40, over 40): {found:?}");
    assert!(found[0].0 > 10_000 && (-2.0..0.5).contains(&found[0].1), "{found:?}");
    assert!(found[1].0 > 1_000 && (-6.0..-2.0).contains(&found[1].1), "{found:?}");
    assert!(found[2].1 < -5.0 && found[3].1 < -20.0, "{found:?}");
}

#[derive(serde::Deserialize)]
struct Place {
    name: String,
    outlines: Vec<Vec<[f64; 2]>>,
}

#[derive(serde::Deserialize)]
struct Runway {
    line: Vec<[f64; 2]>,
    width: f64,
}

/// The homes of four cities as the American Community Survey counts
/// them, 2020-2024 five-year estimates, table B25024 "Units in
/// Structure" (as Census Reporter serves it, read 2026-11-28): units in
/// detached houses, each a building of its own, and every unit.
const CENSUS: [(&str, u32, u32); 4] = [("Palo Alto", 16_814, 29_241), ("Cupertino", 12_765, 22_158), ("Daly City", 17_711, 35_922), ("Mountain View", 10_584, 39_458)];

#[test]
fn cities_have_at_least_a_building_for_every_house() {
    let places: Vec<Place> = serde_json::from_str(&fs::read_to_string(format!("{WORK}/places.json")).unwrap()).unwrap();
    for (name, detached, units) in CENSUS {
        let place = places.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("{name}: no bounds"));
        let (lo, hi) = place.outlines.iter().flatten().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
        let outlines: Vec<Vec<[f64; 2]>> = place.outlines.clone();
        let count = buildings()
            .iter()
            .filter(|b| {
                let m = middle(&b.rings);
                m[0] > lo[0] && m[0] < hi[0] && m[1] > lo[1] && m[1] < hi[1] && outlines.iter().any(|o| shape::contains(std::slice::from_ref(o), m))
            })
            .count() as u32;
        eprintln!("{name}: {count} buildings, {detached} detached houses, {units} homes");
        // Every detached house is a building; with sheds, garages, flats
        // and the rest no more than twice as many as homes plus houses.
        assert!(count >= detached, "{name}: {count} buildings for {detached} detached houses");
        assert!(count <= 2 * (units + detached), "{name}: {count} buildings for {units} homes");
    }
}

/// The terrain set's block directories, as the page draws them.
fn ground() -> &'static landmark_ground::Ground {
    static GROUND: OnceLock<landmark_ground::Ground> = OnceLock::new();
    GROUND.get_or_init(|| {
        let dirs: Vec<PathBuf> = fs::read_dir("assets/terrain").unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir() && p.file_name().unwrap().to_string_lossy().starts_with("bay_area_8_")).collect();
        landmark_ground::Ground::new(&dirs, 13).unwrap()
    })
}

#[test]
fn nothing_stands_in_the_bay_or_on_a_runway() {
    let runways: Vec<Runway> = serde_json::from_str(&fs::read_to_string(format!("{WORK}/runways.json")).unwrap()).unwrap();
    assert!(runways.len() >= 4, "the runways of San Francisco's and Palo Alto's airports at least");
    // Each runway's box, a kilometre beyond its line every way: far wider
    // than any runway, so a building outside it is off that runway.
    let boxes: Vec<[f64; 4]> = runways
        .iter()
        .map(|r| {
            let (lo, hi) = r.line.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
            [lo[0] - 0.01, lo[1] - 0.013, hi[0] + 0.01, hi[1] + 0.013]
        })
        .collect();
    let all = buildings();
    // On the test's threads (its tag's eight), a share each.
    std::thread::scope(|scope| {
        for share in all.chunks(all.len().div_ceil(8)) {
            let (runways, boxes) = (&runways, &boxes);
            scope.spawn(move || {
                for b in share {
                    let m = middle(&b.rings);
                    let water = ground().water(m[0], m[1]).expect("terrain under every building");
                    assert!(water <= 0.5, "{:?} stands in water at {m:?}", b.source);
                    for (r, bx) in runways.iter().zip(boxes) {
                        if m[0] < bx[0] || m[0] > bx[2] || m[1] < bx[1] || m[1] > bx[3] {
                            continue;
                        }
                        let plane = Plane::new(m);
                        let line: Vec<[f64; 2]> = r.line.iter().map(|&q| plane.to_plane(q)).collect();
                        for w in line.windows(2) {
                            let (a, d) = (w[0], [w[1][0] - w[0][0], w[1][1] - w[0][1]]);
                            let t = ((-a[0] * d[0] - a[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
                            assert!((a[0] + t * d[0]).hypot(a[1] + t * d[1]) >= r.width / 2.0, "{:?} stands on a runway at {m:?}", b.source);
                        }
                    }
                    // And on the ground: its foot is the terrain's under it.
                    let ground = ground().height(m[0], m[1]).unwrap();
                    assert!(ground - b.base > -0.01 && ground - b.base < 60.0, "{:?}: foot {} under ground {ground}", b.source, b.base);
                }
            });
        }
    });
}

#[test]
fn every_height_says_where_it_came_from() {
    let mut by: HashMap<Basis, usize> = HashMap::new();
    for b in buildings() {
        *by.entry(b.basis).or_default() += 1;
        assert!(b.height > 0.0 && b.height < 400.0 && b.rise >= 0.0, "{:?}: {} m", b.source, b.height);
    }
    eprintln!("these blocks: {by:?}");
    // Over the region, from every block's report: the map's own
    // heights, Microsoft's, or the lidar for most, the rule for no more
    // than a fifth.
    let (mut rule, mut all) = (0, 0);
    for report in reports("heights") {
        for (basis, count) in report["basis"].as_array().unwrap().iter().map(|b| (b[0].as_str().unwrap().to_string(), b[1].as_u64().unwrap())) {
            all += count;
            if basis == "Rule" {
                rule += count;
            }
        }
    }
    eprintln!("the region: {rule} of {all} by the rule");
    assert!(rule * 5 < all, "{rule} of {all} by the rule");
}

/// Every block's report of a kind, `heights` or `tiles`.
fn reports(kind: &str) -> Vec<serde_json::Value> {
    let mut found: Vec<serde_json::Value> = fs::read_dir(WORK)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(&format!(".{kind}.json")))
        .map(|p| serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap())
        .collect();
    assert!(found.len() > 100, "{} reports of {kind}", found.len());
    found.sort_by_key(|r| r["block"].to_string());
    found
}

/// The tree as the page reads it, walked once for the tests that need
/// it: the tiles in the blocks' tars, by path, and what the walk from
/// the roots saw of them.
struct Walked {
    /// The tiles in the tars that no tile names.
    unnamed: usize,
    files: usize,
    named: usize,
    bytes: u64,
    largest: u64,
    /// Each tile's lit windows' light at night: its `window_scale` times
    /// what its parts send out at their kinds' luminances, lm
    /// (`building::rules::part_window_lumens`); and the parts' alone,
    /// what one scale for the whole block, as before, made of it.
    light: HashMap<TileId, (f64, f64)>,
    /// For each level, the buildings and blocks that stand alone in the
    /// level above, and how many of them have there other walls or
    /// another roof, another shade, and none of these the same.
    alone: [[usize; 4]; 17],
    /// Of a sample of the buildings of level 15: how many, and how many
    /// are further than the tolerance from their block in level 14.
    away: [usize; 2],
}

fn walked() -> &'static Walked {
    static WALKED: OnceLock<Walked> = OnceLock::new();
    WALKED.get_or_init(walk)
}

fn walk() -> Walked {
    let root = Root::from_json(&fs::read_to_string("assets/buildings/buildings.json").unwrap()).unwrap();
    // Every tile, by its path, from the blocks' tars, read on the
    // test's threads (its tag's eight).
    const THREADS: usize = 8;
    let tars: Vec<PathBuf> = fs::read_dir(&root.dir).unwrap().map(|e| e.unwrap().path()).collect();
    for path in &tars {
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("tar"), "{}: not a block's tar", path.display());
    }
    let read: Vec<Vec<(String, Vec<u8>)>> = std::thread::scope(|scope| {
        let shares: Vec<_> = tars
            .chunks(tars.len().div_ceil(THREADS))
            .map(|share| {
                scope.spawn(move || {
                    let mut out = Vec::new();
                    for path in share {
                        let mut archive = tar::Archive::new(fs::File::open(path).unwrap());
                        for file in archive.entries().unwrap() {
                            let mut file = file.unwrap();
                            let name = file.path().unwrap().to_string_lossy().into_owned();
                            let mut bytes = Vec::new();
                            std::io::Read::read_to_end(&mut file, &mut bytes).unwrap();
                            out.push((name, bytes));
                        }
                    }
                    out
                })
            })
            .collect();
        shares.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut tiles: HashMap<String, Vec<u8>> = HashMap::new();
    for (name, bytes) in read.into_iter().flatten() {
        assert!(tiles.insert(name.clone(), bytes).is_none(), "{name} twice");
    }
    // A root for every block with a building.
    assert_eq!(root.roots.len(), reports("tiles").iter().filter(|r| r["buildings"].as_u64().unwrap() > 0).count());
    // Each tile read with its parent, as the page reads it: each root's
    // tree on a thread, the roots shared out.
    let next = std::sync::atomic::AtomicUsize::new(0);
    #[allow(clippy::type_complexity)]
    let walked: Vec<(Vec<String>, u64, u64, Vec<(TileId, (f64, f64))>, [[usize; 4]; 17], [usize; 2])> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(|| {
                    let (mut seen, mut bytes, mut largest, mut light) = (Vec::new(), 0u64, 0u64, Vec::new());
                    let (mut alone, mut away) = ([[0; 4]; 17], [0; 2]);
                    loop {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(first) = root.roots.get(n) else { break };
                        let mut stack: Vec<(landmark::bridges::Node, Option<std::rc::Rc<Tile>>)> = vec![(first.clone(), None)];
                        while let Some((node, parent)) = stack.pop() {
                            let path = root.path(node.id());
                            let file = tiles.get(&path).unwrap_or_else(|| panic!("{path}: in no block's tar"));
                            assert_eq!(landmark::index::digest(file), node.digest, "{path}");
                            let tile = std::rc::Rc::new(Tile::decode(file, node.id(), parent.as_deref()).unwrap_or_else(|e| panic!("{path}: {e}")));
                            assert_eq!(tile.id, node.id());
                            let parts: f64 = tile.parts.iter().map(building::rules::part_window_lumens).sum();
                            light.push((tile.id, (tile.window_scale as f64 * parts, parts)));
                            if let Some(parent) = &parent {
                                changed(&tile, parent, &mut alone[tile.id.level as usize]);
                                // One tile in 32: the distances are slow.
                                if tile.id.level == 15 && (tile.id.x + 5 * tile.id.y) % 32 == 0 {
                                    from_blocks(&tile, parent, &mut away);
                                }
                            }
                            bytes += file.len() as u64;
                            largest = largest.max(file.len() as u64);
                            stack.extend(tile.children.iter().map(|c| (c.clone(), Some(tile.clone()))));
                            seen.push(path);
                        }
                    }
                    (seen, bytes, largest, light, alone, away)
                })
            })
            .collect();
        workers.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let (mut files, mut bytes, mut largest) = (0, 0u64, 0u64);
    let mut named = std::collections::HashSet::new();
    let mut light = HashMap::new();
    let (mut alone, mut away) = ([[0; 4]; 17], [0; 2]);
    for (seen, b, l, lit, a, w) in walked {
        away = [away[0] + w[0], away[1] + w[1]];
        alone.iter_mut().flatten().zip(a.iter().flatten()).for_each(|(sum, n)| *sum += n);
        files += seen.len();
        bytes += b;
        largest = largest.max(l);
        named.extend(seen);
        light.extend(lit);
    }
    tiles.retain(|path, _| !named.contains(path));
    Walked { unnamed: tiles.len(), files, named: named.len(), bytes, largest, light, alone, away }
}

/// Counts the parts of a tile, and those further than the tolerance of
/// its parent from the parent's part that stands for them (`Walked::away`).
fn from_blocks(tile: &Tile, parent: &Tile, count: &mut [usize; 2]) {
    let plan = |p: &Part, origin: glam::DVec3, about: glam::DVec3| -> Vec<Vec<[f64; 2]>> {
        let at = origin + p.anchor.as_dvec3();
        let ([east, north, _], [e, n, _]) = (building::mesh::axes(at), building::mesh::axes(about));
        let moved = |c: &[f32; 2]| {
            let d = at + east * f64::from(c[0]) + north * f64::from(c[1]) - about;
            [d.dot(e), d.dot(n)]
        };
        p.rings.iter().map(|r| r.iter().map(moved).collect()).collect()
    };
    for (p, from) in tile.parts.iter().zip(&tile.look_from) {
        let (LookFrom::Parent(k) | LookFrom::Rule(Some(k)) | LookFrom::Held(Some(k))) = *from else { continue };
        let block = &parent.parts[k as usize];
        let about = parent.origin + block.anchor.as_dvec3();
        count[0] += 1;
        count[1] += usize::from(shape::distance(&plan(p, tile.origin, about), &plan(block, parent.origin, about)) > f64::from(parent.tolerance));
    }
}

/// No house appears from nothing as the pilot comes nearer: each is in
/// the block that stands for it from further off, or within the
/// tolerance of it, but for one in a thousand.
#[test]
fn every_building_is_in_a_block_from_further_off() {
    let [all, away] = walked().away;
    eprintln!("{away} of {all} buildings are not in their block");
    assert!(all > 50_000, "{all} buildings looked at");
    assert!(away * 1000 < all, "{away} of {all} buildings are not in their block");
}

/// Counts the parts of a tile that are also a part of its parent alone,
/// with a middle and a footprint as good as the same, and those of them
/// that look otherwise there (`Walked::alone`). One merged in a block
/// knows the block's look (`Part::far`), which one of the parent's has.
fn changed(tile: &Tile, parent: &Tile, count: &mut [usize; 4]) {
    let area = |p: &building::tile::Part| shape::area(&p.rings.iter().map(|r| r.iter().map(|c| c.map(f64::from)).collect()).collect::<Vec<_>>());
    let cell = |at: glam::DVec3| (at / 2.0).floor().as_i64vec3();
    let mut near: HashMap<glam::I64Vec3, Vec<usize>> = HashMap::new();
    for (k, p) in parent.parts.iter().enumerate() {
        near.entry(cell(parent.origin + p.anchor.as_dvec3())).or_default().push(k);
    }
    let looks: std::collections::HashSet<(u8, u8, u32)> = parent.parts.iter().map(|q| (q.wall, q.roofing, q.look.to_bits())).collect();
    for p in &tile.parts {
        let at = tile.origin + p.anchor.as_dvec3();
        let around = (-1..2).flat_map(|x| (-1..2).flat_map(move |y| (-1..2).map(move |z| glam::I64Vec3::new(x, y, z))));
        let same = around.filter_map(|d| near.get(&(cell(at) + d))).flatten().map(|&k| &parent.parts[k]).filter(|q| (parent.origin + q.anchor.as_dvec3()).distance(at) < 1.0 && (area(q) / area(p) - 1.0).abs() < 0.1);
        if let Some(far) = p.far {
            assert!(looks.contains(&(far.wall, far.roofing, far.look.to_bits())), "{:?}: a block's look that no block has", tile.id);
            continue;
        }
        // Of several over one footprint, the nearest to its own.
        let unlike = |q: &building::tile::Part| ((q.wall, q.roofing) != (p.wall, p.roofing), q.look != p.look);
        if let Some((made, shade)) = same.map(unlike).min() {
            count[0] += 1;
            count[1] += usize::from(made);
            count[2] += usize::from(shade);
            count[3] += usize::from(made && shade);
        }
    }
}

/// A building looks the same from far off and from near: the page swaps
/// a tile for its children as it comes nearer, and what stands alone in
/// both keeps its walls, its roof, its shade and its lit windows. But for
/// level 11: level 10 is made of the blocks' quarters after their tiles
/// are written, and is drawn 11 km off.
#[test]
fn a_building_looks_the_same_at_every_level() {
    let alone = &walked().alone;
    for (level, [all, made, shade, both]) in alone.iter().enumerate().skip(11) {
        eprintln!("level {level}: {all} stand alone in the level above; {made} are made of something else there, {shade} have another shade, {both} both");
    }
    // Fewer than one in 50,000: two buildings can stand over one footprint.
    for (level, [all, made, shade, _]) in alone.iter().enumerate().skip(12) {
        assert!(made.max(shade) * 50_000 <= *all, "level {level}: {made} and {shade} of {all}");
    }
}

/// How far the light of a tile's lit windows may differ from its
/// children's, as a share: the page swaps a tile for its children as it
/// comes nearer, and a city's light must not jump as it does.
const LIGHT_KEPT: f64 = 0.01;

/// The light of a city's lit windows is the same at every level of its
/// tiles (modeller/src/buildings.rs, `scale_for`): each tile's against
/// its children's, and each district's, the level-12 tile under a
/// point, summed at every level from 10 to 16, against its buildings'.
/// Downtown San Francisco, downtown Oakland and Cupertino's houses.
#[test]
fn a_city_s_light_is_the_same_at_every_level() {
    let light = &walked().light;
    let districts = [("downtown San Francisco", 37.790, -122.400), ("downtown Oakland", 37.805, -122.272), ("Cupertino's houses", 37.315, -122.035)];
    for (name, lat, lon) in districts {
        let district = TileId::containing(12, lat, lon);
        let under = |id: &TileId, level: u8| if id.level >= level { id.ancestor(level) == district } else { district.ancestor(id.level) == *id };
        // Each tile under the district, or over it, against its children.
        let mut worst = (0.0, None);
        for (id, &(own, _)) in light.iter().filter(|(id, _)| id.level < building::lod::LEAF_LEVEL && under(id, 12)) {
            let children: f64 = id.children().iter().filter_map(|c| light.get(c)).map(|l| l.0).sum();
            let off = (own - children).abs() / own.max(children).max(1.0);
            if off > worst.0 {
                worst = (off, Some((*id, own, children)));
            }
        }
        // The district's whole at each level, from its own tile's at 12
        // to the leaves'; the tiles over it are held by the check above.
        let sum = |level: u8, which: fn(&(f64, f64)) -> f64| light.iter().filter(|(id, _)| id.level == level && id.ancestor(12) == district).map(|(_, l)| which(l)).sum::<f64>();
        let totals: Vec<(u8, f64)> = (12..=building::lod::LEAF_LEVEL).map(|level| (level, sum(level, |l| l.0))).collect();
        let finest = totals.last().unwrap().1;
        let before = sum(building::lod::LEAF_LEVEL, |l| l.1);
        let shares = |which: fn(&(f64, f64)) -> f64, of: f64| (12..=building::lod::LEAF_LEVEL).map(|level| format!("{level} {:+.2}%", 100.0 * (sum(level, which) / of - 1.0))).collect::<Vec<_>>().join(", ");
        eprintln!("{name}: {} lm at the leaves; by level {}; with one scale for the block, as before: {}; the worst tile {:.4}% off its children: {:?}", finest.round(), shares(|l| l.0, finest), shares(|l| l.1, before), 100.0 * worst.0, worst.1);
        assert!(finest > 0.0, "{name}: no light");
        for (level, total) in &totals {
            assert!((total / finest - 1.0).abs() < LIGHT_KEPT, "{name}: {total} lm at level {level}, {finest} at the leaves");
        }
        assert!(worst.0 < LIGHT_KEPT, "{name}: a tile's light against its children's: {worst:?}");
    }
}

/// Ordinary buildings in the commercial comparison views, exercised
/// through the same packaged tiles and mesh builder the simulator uses.
#[test]
fn mapped_commercial_profiles_reach_the_renderer() {
    let root = Root::from_json(&fs::read_to_string("assets/buildings/buildings.json").unwrap()).unwrap();
    let tars: Vec<_> = fs::read_dir(&root.dir).unwrap().map(|p| p.unwrap().path()).collect();
    for way in [260291408, 151980461, 376427454] {
        let building = buildings().iter().find(|b| b.source == Source::Way(way)).unwrap();
        assert!(building.commercial, "way {way}");
        let [lat, lon] = middle(&building.rings);
        let foot = building::look::foot_of(&building.rings, building.base);
        let leaf = TileId::containing(root.leaf_level, lat, lon);
        let mut parent = None;
        for level in root.root_level..=root.leaf_level {
            let id = leaf.ancestor(level);
            let path = root.path(id);
            let group = building::tile::block_dir(id.ancestor(root.block_level));
            let bytes = tars.iter().filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(&group))
                .find_map(|tar| {
                    let mut archive = tar::Archive::new(fs::File::open(tar).unwrap());
                    let mut entry = archive.entries().unwrap().map(Result::unwrap)
                        .find(|entry| entry.path().unwrap().as_ref() == std::path::Path::new(&path))?;
                    let mut bytes = Vec::new();
                    std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
                    Some(bytes)
                }).unwrap_or_else(|| panic!("missing {path}"));
            let tile = Tile::decode(&bytes, id, parent.as_ref()).unwrap();
            if level > building::lod::BLOCKS {
                let part = tile.parts.iter().find(|p| p.commercial
                    && (tile.origin + p.anchor.as_dvec3() - foot).length() < 0.5
                    && (p.height as f64 - building.height).abs() < 0.06)
                    .unwrap_or_else(|| panic!("missing way {way} at level {level}"));
                let plain = building::tile::Part { commercial: false, ..part.clone() };
                let mesh = building::mesh::mesh(part, tile.origin);
                let reference = building::mesh::mesh(&plain, tile.origin);
                assert_eq!(mesh.indices.len(), reference.indices.len() + 16 * 3, "way {way} at level {level}");
                assert_eq!(mesh, building::mesh::mesh(part, tile.origin));
                eprintln!("way {way}, level {level}, wall {}, {:.1} m, {} triangles", part.wall, part.height, mesh.indices.len() / 3);
            } else {
                assert!(tile.parts.iter().all(|p| !p.commercial));
            }
            parent = Some(tile);
        }
    }
}

/// The tree as the page reads it: every tile its parent names, under
/// the digest named, within the budget of a tile, and the set within
/// that of a region.
#[test]
fn the_tree_is_whole_and_within_its_budget() {
    let Walked { unnamed, files, named, bytes, largest, .. } = walked();
    let (files, bytes, largest) = (*files, *bytes, *largest);
    assert_eq!(*named, files, "a tile named twice");
    eprintln!("{files} tiles, {bytes} bytes, the largest {largest}");
    assert!(*unnamed == 0, "{unnamed} tiles in the tars that no tile names");
    assert!(largest < 300_000, "a tile of {largest} bytes");
    // The region's 3.7 million buildings within 215 MB.
    assert!(bytes < 215_000_000, "{bytes} bytes for the region");
    let _ = TileId { level: 0, x: 0, y: 0 };
}
