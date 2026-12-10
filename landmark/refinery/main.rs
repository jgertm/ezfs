//! An industrial site as a pilot sees it, from the map and the FAA's
//! obstacle file alone (README.md beside this file):
//!
//! - a cylinder for each mapped storage tank, as wide as its outline;
//! - a stack for each mapped chimney and for each stack or refinery
//!   structure the FAA lists, as tall as the FAA has it;
//! - the deck of a mapped pier;
//! - lamps over the mapped site and its pier, and red obstruction lights
//!   on the stacks.
//!
//! Each tank and each stack is one copy of a shared shape, placed and
//! scaled (`PlacedLevel`): the coarsest level of all the tanks is the
//! copies' places and a hexagon.
#[path = "../../surveyor/src/dof.rs"]
#[allow(dead_code)]
mod dof;

use clap::Parser;
use geodesy::Geodetic;
use glam::{DMat3, DQuat, DVec2, DVec3, Vec3};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{EMBED, Model, PlacedLevel, Placement, Ring, Sweep, Template, TemplateVertex, material},
    plan::{self, Plan},
};
use landmark_ground::Ground;
use landmark_records::osm::{Extract, Way};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Builds an industrial site's tanks, stacks, pier and lights from the map and the FAA's obstacle file")]
struct Args {
    /// What the landmarks are called: "<name> tanks", "<name> stacks".
    #[arg(long)]
    name: String,
    /// The OpenStreetMap extract (`osm_extract`).
    #[arg(long)]
    map: PathBuf,
    /// The FAA's Digital Obstacle File for the state, `06-CA.Dat`.
    #[arg(long)]
    dof: PathBuf,
    /// The site: south, west, north and east edges, degrees. A feature
    /// belongs to it when the middle of its outline is inside.
    #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
    bounds: Vec<f64>,
    /// The mapped pier drawn as a deck: an OSM way.
    #[arg(long)]
    pier: i64,
    #[arg(long)]
    terrain: Vec<PathBuf>,
    /// Where the meshes go, and where the site serves that directory.
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
    /// The landmarks' entries, a JSON list.
    #[arg(long)]
    entries: PathBuf,
    /// The site's lamps and the obstruction lights the FAA's file gives
    /// no lighting for: a `lights::Set`.
    #[arg(long)]
    lights: PathBuf,
    /// The crowns of the FAA's lit obstacles on the stacks, for
    /// `surveyor obstacles --positions`.
    #[arg(long)]
    positions: PathBuf,
    #[arg(long)]
    ownership: PathBuf,
    /// What was built, and from what: for the tests.
    #[arg(long)]
    survey: PathBuf,
}

const FOOT: f64 = 0.3048;

/// A tank's shell is built in courses of plate, commonly 8 ft wide (API
/// 650 places no limit; the width is a rule). The height of a tank the
/// map gives none for is a whole number of courses: about 5 m and an
/// eighth of the diameter, which keeps a large crude tank near 15 m and
/// a small one near 7 m. A rule, from no source.
const COURSE: f64 = 8.0 * FOOT;
const TANK_COURSES: std::ops::RangeInclusive<i32> = 3..=8;

fn tank_courses(diameter: f64, chance: f64) -> i32 {
    let rule = ((4.9 + 0.12 * diameter) / COURSE).round() as i32;
    // One course less in a quarter of the tanks and one more in a
    // quarter: tanks of one size differ in height.
    let step = if chance < 0.25 { -1 } else if chance >= 0.75 { 1 } else { 0 };
    (rule + step).clamp(*TANK_COURSES.start(), *TANK_COURSES.end())
}

/// A stack the FAA does not list is under 200 ft, the height above
/// which a structure must be notified (14 CFR 77.9(a)): 30 to 50 m. A
/// stack's diameter is 2 m and a twentieth of its height, its top four
/// fifths of its foot. Rules, from no source.
const UNLISTED_STACK: (f64, f64) = (30.0, 50.0);
fn stack_radius(height: f64) -> f64 {
    1.0 + 0.025 * height
}
const STACK_TAPER: f32 = 0.8;

/// How far a mapped chimney may be from an obstacle of the FAA's file to
/// be that obstacle, m: the file's best horizontal accuracy class is
/// 20 ft, and a mapped chimney is good to a few metres.
const SAME_STACK: f64 = 30.0;

/// The FAA's kinds of obstacle that are a stack of the site.
const STACK_KINDS: [&str; 2] = ["STACK", "REFINERY"];

/// The deck stands this high above the water drawn under it, and is
/// this thick, m. Rules: no deck height was read.
const DECK_ABOVE_WATER: f64 = 5.0;
const DECK_DEPTH: f64 = 1.2;

/// The site is cut into squares this many metres across. A square holds
/// a lamp at this chance, at a place in it that `noise` gives: no row
/// or column shows from the air. A lamp stands this high above the
/// ground or the pier's deck, and none on a tank. Each is a 15,300 lm
/// area light; a hundredth of its light goes above the level, which is
/// what an aircraft sees of it. Its lumens in the zones of
/// `ZonalRoadway`, 0-30, 30-60, 60-80, 80-90, 90-100 and 100-180
/// degrees from the nadir, and its colour. Rules: no survey of the
/// site's lamps was made, and no luminaire was measured. The light
/// above the level makes the site, seen from 5 km, about as bright as
/// the built-up city beside it (gallery scene `refinery-5km-night`).
const LAMP_CELL: f64 = 70.0;
const LAMP_CHANCE: f64 = 0.6;
const LAMP_MOUNT: f32 = 12.0;
const PIER_LAMP_MOUNT: f64 = 8.0;
const LAMP_FLUX: [f32; 6] = [2800.0, 6200.0, 3600.0, 2600.0, 60.0, 40.0];
const LAMP_KELVIN: f32 = 3_000.0;
/// The most roadway lights a landmark lights itself by: `render::landmark::MAX_LAMPS`.
const MAX_PIER_LAMPS: usize = 96;

/// The finishes: `render/shaders/materials.wgsl`.
///
/// A tank's shell is one of these pale finishes, each the share of the
/// tanks given: white, off-white, pale grey, light tan and silver-grey
/// paint. Rules, from no source. No finish shows rust streaks.
const SHELLS: [(u8, f64, &str); 5] = [
    (54, 0.35, "white"),       // White painted structural steel
    (31, 0.25, "off-white"),   // Quartz wings
    (67, 0.20, "pale grey"),   // Pale composite shell
    (66, 0.12, "tan"),         // Pale station stucco
    (53, 0.08, "silver-grey"), // Silver-grey bridge coating
];
const TANK_ROOF: u8 = 67; // Pale composite shell
/// A tank this wide or wider, m, has an open top and an external
/// floating roof: crude oil and products are kept in large tanks with
/// floating roofs (API 650 Annex C). The width is a rule. Its shell is
/// one of the first finishes, and its roof is dark steel below the rim.
const FLOATING_WIDTH: f64 = 30.0;
const FLOATING_SHELLS: usize = 3;
const FLOATING_DECK: u8 = 59; // Dark roof membrane
/// The floating roof's depth below the rim, a fraction of the tank's
/// height, and the inner radius of the rim, a fraction of the tank's.
/// Rules: a roof floats at the level of the tank's contents.
const FLOATING_DEPTH: f32 = 0.3;
const RIM: f32 = 0.97;
/// The tanks' groups, each of one shape and one finish: a fixed roof
/// in each shell finish, then a floating roof in each of the first
/// finishes.
const TANK_GROUPS: usize = SHELLS.len() + FLOATING_SHELLS;
const STACK_SHAFT: u8 = material::CONCRETE;
const STACK_CROWN: u8 = 59; // Dark roof membrane: soot at the top
const DECK: u8 = material::CONCRETE;

/// A value from 0 to 1 for a feature: the world's `INDUSTRIAL_SITE`
/// stream at the metre cell of the ellipsoid under it, and what it is for.
fn chance(at: Geodetic, purpose: u32) -> f64 {
    let foot = geodesy::to_ecef(Geodetic { height: 0.0, ..at });
    let [x, y, z] = noise::surface(foot, 1.0).map(|c| c.floor() as i64 as u32);
    f64::from(noise::xxh32(noise::INDUSTRIAL_SITE.key().0, &[x, y, z, purpose])) / 4_294_967_296.0
}

#[derive(Serialize)]
struct Tank {
    way: i64,
    lat: f64,
    lon: f64,
    diameter: f64,
    /// Ground at the middle, the shell's foot under the lowest ground
    /// about it, and its top, above the ellipsoid, m.
    ground: f64,
    foot: f64,
    top: f64,
    height: f64,
}

#[derive(Serialize)]
struct Stack {
    /// The mapped chimney, if any, and the FAA's obstacle, if any.
    osm_node: Option<i64>,
    obstacle: Option<String>,
    lighting: Option<char>,
    lat: f64,
    lon: f64,
    ground: f64,
    height: f64,
    radius: f64,
}

#[derive(Serialize)]
struct Pier {
    way: i64,
    water: f64,
    deck: f64,
    area: f64,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let [south, west, north, east]: [f64; 4] = args.bounds.clone().try_into().map_err(|_| "--bounds is south, west, north, east")?;
    let inside = |lat: f64, lon: f64| (south..=north).contains(&lat) && (west..=east).contains(&lon);
    let map = Extract::from_json(&fs::read_to_string(&args.map).map_err(|e| format!("{}: {e}", args.map.display()))?)?;
    let ground = Ground::new(&args.terrain, 13)?;
    let height = |lat: f64, lon: f64| ground.height(lat, lon).ok_or(format!("{lat}, {lon} is outside the terrain"));
    let site = Plan::at(Geodetic::from_degrees((south + north) / 2.0, (west + east) / 2.0, 0.0));
    // A way's outline in the site's plan, m, closed ways only.
    let outline = |way: &Way| -> Result<Vec<DVec2>, String> {
        let line = map.line(way).ok_or(format!("way {} is incomplete", way.id))?;
        if way.nodes.first() != way.nodes.last() || line.len() < 4 {
            return Err(format!("way {} is not a closed outline", way.id));
        }
        Ok(line[..line.len() - 1].iter().map(|&(lat, lon)| site.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0))).truncate()).collect())
    };
    // A way that leaves the extract is the site's only if a node of it
    // that is in the extract is in the site: then it must be whole.
    let outline_in_site = |way: &Way| -> Result<Option<Vec<DVec2>>, String> {
        match outline(way) {
            Ok(ring) => Ok(Some(ring)),
            Err(e) if way.nodes.iter().filter_map(|&id| map.node(id)).any(|n| inside(n.lat, n.lon)) => Err(e),
            Err(_) => Ok(None),
        }
    };
    let degrees = |p: DVec2| {
        let g = geodesy::from_ecef(site.on_ellipsoid(p, 0.0));
        (g.lat.to_degrees(), g.lon.to_degrees())
    };

    // The tanks: the middle and the area of each outline.
    let mut tanks = Vec::new();
    for way in map.ways.iter().filter(|w| w.tags.get("man_made").is_some_and(|v| v == "storage_tank")) {
        let Some(ring) = outline_in_site(way)? else { continue };
        let (area, middle) = centroid(&ring);
        let (lat, lon) = degrees(middle);
        if !inside(lat, lon) {
            continue;
        }
        let diameter = 2.0 * (area.abs() / std::f64::consts::PI).sqrt();
        if diameter < 1.0 {
            return Err(format!("tank {} has an outline {diameter:.2} m across", way.id));
        }
        let r = diameter / 2.0;
        let middle_ground = height(lat, lon)?;
        let mut lowest = middle_ground;
        for k in 0..8 {
            let (s, c) = (std::f64::consts::TAU * k as f64 / 8.0).sin_cos();
            let (lat, lon) = degrees(middle + DVec2::new(c, s) * r);
            lowest = lowest.min(height(lat, lon)?);
        }
        let courses = tank_courses(diameter, chance(Geodetic::from_degrees(lat, lon, 0.0), 0));
        let tall = f64::from(courses) * COURSE;
        tanks.push(Tank { way: way.id, lat, lon, diameter, ground: middle_ground, foot: lowest - EMBED, top: middle_ground + tall, height: tall });
    }
    tanks.sort_by_key(|t| t.way);
    laps::lap("tanks");

    // The stacks: the FAA's listed ones, on a mapped chimney where one is
    // close enough; and the mapped chimneys left.
    let text: String = fs::read(&args.dof).map_err(|e| format!("{}: {e}", args.dof.display()))?.iter().map(|&b| b as char).collect();
    let listed: Vec<dof::Obstacle> = dof::within(&text, [south, west, north, east])?.into_iter().filter(|o| STACK_KINDS.contains(&o.kind.as_str())).collect();
    let mut chimneys: Vec<(i64, f64, f64)> = map
        .nodes
        .iter()
        .filter(|n| n.tags.get("man_made").is_some_and(|v| v == "chimney") && inside(n.lat, n.lon))
        .map(|n| (n.id, n.lat, n.lon))
        .collect();
    let apart = |a: (f64, f64), b: (f64, f64)| {
        let p = |(lat, lon)| geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
        p(a).distance(p(b))
    };
    let mut stacks = Vec::new();
    for o in &listed {
        let near = chimneys
            .iter()
            .enumerate()
            .map(|(n, c)| (n, apart((c.1, c.2), (o.lat, o.lon))))
            .filter(|&(_, d)| d < SAME_STACK)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let (node, lat, lon) = match near {
            Some((n, _)) => {
                let (id, lat, lon) = chimneys.remove(n);
                (Some(id), lat, lon)
            }
            None => (None, o.lat, o.lon),
        };
        stacks.push(Stack { osm_node: node, obstacle: Some(o.number.clone()), lighting: Some(o.lighting), lat, lon, ground: height(lat, lon)?, height: o.agl, radius: stack_radius(o.agl) });
    }
    for (id, lat, lon) in chimneys {
        let tall = UNLISTED_STACK.0 + (UNLISTED_STACK.1 - UNLISTED_STACK.0) * chance(Geodetic::from_degrees(lat, lon, 0.0), 1);
        stacks.push(Stack { osm_node: Some(id), obstacle: None, lighting: None, lat, lon, ground: height(lat, lon)?, height: tall, radius: stack_radius(tall) });
    }
    laps::lap("stacks");

    // The pier: its deck above the water drawn under it.
    let pier_way = map.way(args.pier).ok_or(format!("no pier {}", args.pier))?;
    let pier_ring = outline(pier_way)?;
    let mut water: Vec<f64> = Vec::new();
    for &p in &pier_ring {
        let (lat, lon) = degrees(p);
        if ground.water(lat, lon).is_some_and(|w| w > 0.5) {
            water.push(height(lat, lon)?);
        }
    }
    if water.is_empty() {
        return Err(format!("pier {} has no water under it", args.pier));
    }
    water.sort_by(f64::total_cmp);
    let water = water[water.len() / 2];
    let pier = Pier { way: args.pier, water, deck: water + DECK_ABOVE_WATER, area: centroid(&pier_ring).0.abs() };

    fs::create_dir_all(&args.out).map_err(|e| e.to_string())?;
    let attribution = vec![map.attribution.clone()];
    let mut entries = Vec::new();

    // Tanks: in groups by roof and finish. In each kind of roof, the tanks in the order of
    // their `noise` value take the finishes by their shares.
    let mut group = vec![0; tanks.len()];
    for floating in [false, true] {
        let shells = if floating { &SHELLS[..FLOATING_SHELLS] } else { &SHELLS[..] };
        let first = if floating { SHELLS.len() } else { 0 };
        let mut kind: Vec<(f64, usize)> = (0..tanks.len())
            .filter(|&n| (tanks[n].diameter >= FLOATING_WIDTH) == floating)
            .map(|n| (chance(Geodetic::from_degrees(tanks[n].lat, tanks[n].lon, 0.0), 4), n))
            .collect();
        kind.sort_by(|a, b| a.0.total_cmp(&b.0));
        let total: f64 = shells.iter().map(|s| s.1).sum();
        for (rank, &(_, n)) in kind.iter().enumerate() {
            let at = (rank as f64 + 0.5) / kind.len() as f64 * total;
            let mut sum = 0.0;
            group[n] = first + shells.iter().position(|s| {
                sum += s.1;
                at < sum
            }).unwrap_or(shells.len() - 1);
        }
    }
    // Each group is a unit cylinder; each tank is its group's shape,
    // scaled and put in place in one mesh: one draw for all the tanks.
    let origin = tanks.iter().map(|t| geodesy::to_ecef(Geodetic::from_degrees(t.lat, t.lon, t.foot))).sum::<DVec3>() / tanks.len() as f64;
    let mut levels = Vec::new();
    for (sides, tolerance) in [(32u16, 0.25), (12, 1.5), (6, 6.0)] {
        let mut model = Model { origin, tolerance: tolerance as f32, lines: vec![], templates: vec![], sweeps: vec![] };
        let mut first = Vec::new();
        for g in 0..TANK_GROUPS {
            let floating = g >= SHELLS.len();
            let shell = SHELLS[if floating { g - SHELLS.len() } else { g }].0;
            let unit = cylinder(sides, 1.0, shell, if floating { Roof::Floating } else { Roof::Flat(TANK_ROOF) }, None);
            first.push((model.templates.len() as u16, unit.sweeps));
            model.templates.extend(unit.templates);
        }
        for (t, &g) in tanks.iter().zip(&group) {
            let at = Geodetic::from_degrees(t.lat, t.lon, t.foot);
            let plan = Plan::at(at);
            let foot = geodesy::to_ecef(at) - origin;
            let (r, h) = ((t.diameter / 2.0) as f32, (t.top - t.foot) as f32);
            let (offset, sweeps) = &first[g];
            for sweep in sweeps {
                model.sweeps.push(Sweep {
                    template: offset + sweep.template,
                    reach: sweep.reach * r.max(h),
                    rings: sweep
                        .rings
                        .iter()
                        .map(|ring| Ring {
                            anchor: (foot + plan.up() * f64::from(ring.anchor.z * h)).as_vec3(),
                            right: plan.east().as_vec3(),
                            up: plan.north().as_vec3(),
                            half: ring.half.map(|half| half * r),
                            along: ring.along * h,
                            ..ring.clone()
                        })
                        .collect(),
                });
            }
        }
        outward(&model);
        levels.push((tolerance, PlacedLevel { model, placements: vec![] }));
    }
    let largest = tanks.iter().map(|t| t.diameter).fold(0.0, f64::max);
    entries.push(level_entry(&args, &format!("{} tanks", args.name), "tanks", &attribution, &levels, largest)?);

    // Stacks: copies of a tapered cylinder with a dark crown.
    let stack_copies: Vec<(DVec3, Vec3)> = stacks
        .iter()
        .map(|s| {
            let foot = s.ground - EMBED;
            (geodesy::to_ecef(Geodetic::from_degrees(s.lat, s.lon, foot)), Vec3::new(s.radius as f32, s.radius as f32, (s.ground + s.height - foot) as f32))
        })
        .collect();
    let widest = stacks.iter().map(|s| 2.0 * s.radius).fold(0.0, f64::max);
    // The top twentieth of each stack is its dark crown.
    let levels = [(16u16, 0.1), (6, 0.8)].map(|(sides, tolerance)| (tolerance, cylinder(sides, STACK_TAPER, STACK_SHAFT, Roof::Flat(STACK_SHAFT), Some((0.95, STACK_CROWN)))));
    entries.push(placed(&args, &format!("{} stacks", args.name), "stacks", &attribution, &stack_copies, &levels, widest)?);

    // The pier's deck: its outline, top and sides.
    let deck_plan = Plan::at(Geodetic::from_degrees(degrees(pier_ring[0]).0, degrees(pier_ring[0]).1, 0.0));
    let to_deck = |p: DVec2, z: f64| {
        let (lat, lon) = degrees(p);
        geodesy::to_ecef(Geodetic::from_degrees(lat, lon, z)) - deck_plan.origin()
    };
    let mut deck = Model { origin: deck_plan.origin(), tolerance: 0.0, lines: vec![], templates: vec![], sweeps: vec![] };
    let flat: Vec<f64> = pier_ring.iter().flat_map(|p| p.to_array()).collect();
    let triangles = earcutr::earcut(&flat, &[], 2).map_err(|e| format!("triangulating the pier: {e:?}"))?;
    for t in triangles.chunks(3) {
        let mut p = [t[0], t[1], t[2]].map(|i| pier_ring[i]);
        if (p[1] - p[0]).perp_dot(p[2] - p[0]) < 0.0 {
            p.swap(1, 2);
        }
        let [a, b, c] = p.map(|p| to_deck(p, pier.deck));
        face(&mut deck, [a, b, c, c], DECK);
        let [a, b, c] = p.map(|p| to_deck(p, pier.deck - DECK_DEPTH));
        face(&mut deck, [a, c, b, b], DECK);
    }
    let ccw = centroid(&pier_ring).0 > 0.0;
    for k in 0..pier_ring.len() {
        let (mut p, mut q) = (pier_ring[k], pier_ring[(k + 1) % pier_ring.len()]);
        if !ccw {
            std::mem::swap(&mut p, &mut q);
        }
        face(&mut deck, [to_deck(p, pier.deck - DECK_DEPTH), to_deck(q, pier.deck - DECK_DEPTH), to_deck(q, pier.deck), to_deck(p, pier.deck)], DECK);
    }
    outward(&deck);
    let perimeter: f64 = (0..pier_ring.len()).map(|k| pier_ring[k].distance(pier_ring[(k + 1) % pier_ring.len()])).sum();
    let pier_name = pier_way.tags.get("name").cloned().unwrap_or(format!("{} wharf", args.name));
    entries.push(level_entry(&args, &pier_name, "pier", &attribution, &[(0.0, PlacedLevel { model: deck, placements: vec![] })], 2.0 * pier.area / perimeter)?);
    laps::lap("meshes");

    // The lights.
    let mut fixtures = Vec::new();
    let mut positions = BTreeMap::new();
    for s in &stacks {
        let obstacle = dof::Obstacle {
            number: s.obstacle.clone().unwrap_or(format!("OSM node {}", s.osm_node.unwrap_or_default())),
            verified: false,
            lat: s.lat,
            lon: s.lon,
            kind: if s.obstacle.is_some() { "STACK".into() } else { "CHIMNEY".into() },
            agl: s.height,
            lighting: 'R',
        };
        match s.lighting {
            // Lit by the region's obstacle lights: put them on the crown.
            Some(l) if !dof::lights(&dof::Obstacle { lighting: l, ..obstacle.clone() }).is_empty() => {
                positions.insert(obstacle.number.clone(), geodesy::to_ecef(Geodetic::from_degrees(s.lat, s.lon, s.ground + s.height)).to_array());
            }
            // The file says it has none.
            Some('N') => {}
            // Not known, or not listed: red, by the FAA's rules for a
            // structure of its height (surveyor/src/dof.rs).
            _ => fixtures.extend(dof::lights(&obstacle)),
        }
    }
    let obstruction = fixtures.len();
    let areas: Vec<Vec<DVec2>> = map
        .ways
        .iter()
        .filter(|w| w.tags.get("industrial").is_some_and(|v| v == "refinery"))
        .map(outline_in_site)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .filter(|ring| {
            let (lat, lon) = degrees(centroid(ring).1);
            inside(lat, lon)
        })
        .collect();
    let tank_discs: Vec<(DVec2, f64)> = tanks
        .iter()
        .map(|t| (site.of(geodesy::to_ecef(Geodetic::from_degrees(t.lat, t.lon, 0.0))).truncate(), t.diameter / 2.0 + 3.0))
        .collect();
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    let pier_outline: Vec<[f64; 2]> = pier_ring.iter().map(|q| q.to_array()).collect();
    let mut pier_lamps = Vec::new();
    for p in areas.iter().flatten().chain(&pier_ring) {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let mut y = (lo.y / LAMP_CELL).floor() * LAMP_CELL;
    while y <= hi.y {
        let mut x = (lo.x / LAMP_CELL).floor() * LAMP_CELL;
        while x <= hi.x {
            let cell = DVec2::new(x, y);
            let (lat, lon) = degrees(cell);
            let g = Geodetic::from_degrees(lat, lon, 0.0);
            x += LAMP_CELL;
            if chance(g, 5) >= LAMP_CHANCE {
                continue;
            }
            let p = cell + DVec2::new(chance(g, 2), chance(g, 3)) * LAMP_CELL;
            let on_site = areas.iter().any(|a| plan::inside(&a.iter().map(|q| q.to_array()).collect::<Vec<_>>(), p));
            let on_tank = tank_discs.iter().any(|(c, r)| c.distance(p) < *r);
            let lamp = |at: [f64; 3], ground: bool, mount: f32| lights::Light {
                what: "area lamp".into(),
                at,
                ground,
                mount,
                facing: 0.0,
                phase: 0.0,
                fixture: lights::Fixture::ZonalRoadway { flux: LAMP_FLUX, kelvin: LAMP_KELVIN },
            };
            let (lat, lon) = degrees(p);
            if plan::inside(&pier_outline, p) {
                // On the deck, where it lights the deck (`Entry::lights`).
                pier_lamps.push(lamp(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, pier.deck + PIER_LAMP_MOUNT)).to_array(), false, 0.0));
            } else if on_site && !on_tank {
                fixtures.push(lamp(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0)).to_array(), true, LAMP_MOUNT));
            }
        }
        y += LAMP_CELL;
    }
    let lamps = fixtures.len() - obstruction;
    let set = lights::Set {
        format: lights::FORMAT,
        name: args.name.clone(),
        attribution: attribution.clone(),
        sources: vec![
            format!("obstruction: the FAA's Digital Obstacle File and the mapped chimneys; red lights by the rules of FAA AC 70/7460-1N chapter 5 where the file gives no lighting (landmark/refinery)"),
            format!("area lamps: one in {LAMP_CHANCE} of the {LAMP_CELL} m squares over the mapped site, a rule (landmark/refinery)"),
        ],
        lights: fixtures,
    };
    write(&args.lights, &set)?;
    if pier_lamps.len() > MAX_PIER_LAMPS {
        return Err(format!("{} lamps on the pier; its deck is lit by {MAX_PIER_LAMPS} at the most", pier_lamps.len()));
    }
    let pier_set = lights::Set {
        format: lights::FORMAT,
        name: pier_name.clone(),
        attribution: attribution.clone(),
        sources: vec![format!("area lamps: one in {LAMP_CHANCE} of the {LAMP_CELL} m squares over the mapped pier, a rule (landmark/refinery)")],
        lights: pier_lamps,
    };
    let pier_json = format!("{}\n", serde_json::to_string(&pier_set).map_err(|e| e.to_string())?);
    fs::write(args.out.join("pier.lights.json"), &pier_json).map_err(|e| e.to_string())?;
    let pier_entry = entries.len() - 1;
    entries[pier_entry].lights = Some(index::Lights::of(&pier_set, &pier_json, format!("{}/pier.lights.json", args.path)));
    write(&args.positions, &positions)?;
    let mut owned: Vec<i64> = tanks.iter().map(|t| t.way).chain([args.pier]).collect();
    owned.sort_unstable();
    write(&args.ownership, &serde_json::json!({"osm_ways": owned, "osm_relations": []}))?;
    write(&args.entries, &entries)?;
    write(
        &args.survey,
        &serde_json::json!({
            "snapshot": map.snapshot,
            "bounds": [south, west, north, east],
            "tanks": tanks,
            "stacks": stacks,
            "pier": pier,
            "lights": {"obstruction": obstruction, "lamps": lamps, "pier_lamps": pier_set.lights.len(), "positions": positions.keys().collect::<Vec<_>>()},
        }),
    )?;
    laps::lap("lights and files");
    Ok(())
}

fn write(path: &PathBuf, value: &impl Serialize) -> Result<(), String> {
    let mut json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}

/// A ring's signed area, anticlockwise positive, and its centroid.
fn centroid(ring: &[DVec2]) -> (f64, DVec2) {
    let (mut area, mut middle) = (0.0, DVec2::ZERO);
    let o = ring[0];
    for k in 0..ring.len() {
        let (p, q) = (ring[k] - o, ring[(k + 1) % ring.len()] - o);
        let cross = p.perp_dot(q);
        area += cross;
        middle += (p + q) * cross;
    }
    if area.abs() < 1e-6 {
        // No area: a line drawn back on itself.
        return (0.0, ring.iter().sum::<DVec2>() / ring.len() as f64);
    }
    (area / 2.0, o + middle / (3.0 * area))
}

fn ring(z: f32, half: f32) -> Ring {
    Ring { anchor: Vec3::Z * z, right: Vec3::X, up: Vec3::Y, half: [half; 2], along: z, light: 1.0, shape: vec![], sky: vec![] }
}

/// A regular polygon of `sides` in the ring's plane, its normals away
/// from the axis (`radial` 1), toward it (-1), or along the sweep's
/// axis, which is down for a ring with east right and north up (`axial`
/// -1 faces up).
fn polygon(sides: u16, material: u8, radial: f32, axial: f32) -> Template {
    let vertices = (0..sides)
        .map(|k| {
            let (v, u) = (std::f32::consts::TAU * f32::from(k) / f32::from(sides)).sin_cos();
            let normal = [u * radial, v * radial, axial];
            TemplateVertex { u, v, normal, material, light: 1.0, across: u.atan2(v) }
        })
        .collect();
    Template { vertices, edges: (0..sides).map(|k| [k, (k + 1) % sides]).collect() }
}

/// The top of a cylinder: flat at the top in a finish, or a rim with
/// the tank's floating roof below it.
#[derive(Clone, Copy)]
enum Roof {
    Flat(u8),
    Floating,
}

/// A unit cylinder from 0 to 1 up, radius 1 at its foot and `taper` at
/// its top; from `band` up, the shell is another finish.
fn cylinder(sides: u16, taper: f32, shell: u8, roof: Roof, band: Option<(f32, u8)>) -> Model {
    let top = match roof {
        Roof::Flat(finish) => finish,
        Roof::Floating => shell,
    };
    let mut templates = vec![polygon(sides, shell, 1.0, 0.0), polygon(sides, top, 0.0, -1.0)];
    let radius = |z: f32| 1.0 + (taper - 1.0) * z;
    let mut sweeps = Vec::new();
    match band {
        Some((from, finish)) => {
            templates.push(polygon(sides, finish, 1.0, 0.0));
            sweeps.push(Sweep { template: 0, reach: from / 2.0, rings: vec![ring(0.0, 1.0), ring(from, radius(from))] });
            sweeps.push(Sweep { template: 2, reach: (1.0 - from) / 2.0, rings: vec![ring(from, radius(from)), ring(1.0, taper)] });
        }
        None => sweeps.push(Sweep { template: 0, reach: 0.5, rings: vec![ring(0.0, 1.0), ring(1.0, taper)] }),
    }
    match roof {
        Roof::Flat(_) => sweeps.push(Sweep { template: 1, reach: taper, rings: vec![ring(1.0, taper), ring(1.0, 0.0)] }),
        Roof::Floating => {
            // The rim, the shell's inside down to the roof, and the roof.
            let rim = taper * RIM;
            let deck = 1.0 - FLOATING_DEPTH;
            let inside = templates.len() as u16;
            templates.push(polygon(sides, shell, -1.0, 0.0));
            templates.push(polygon(sides, FLOATING_DECK, 0.0, -1.0));
            sweeps.push(Sweep { template: 1, reach: taper - rim, rings: vec![ring(1.0, taper), ring(1.0, rim)] });
            sweeps.push(Sweep { template: inside, reach: FLOATING_DEPTH / 2.0, rings: vec![ring(1.0, rim), ring(deck, rim)] });
            sweeps.push(Sweep { template: inside + 1, reach: rim, rings: vec![ring(deck, rim), ring(deck, 0.0)] });
        }
    }
    let model = Model { origin: DVec3::ZERO, tolerance: 0.0, lines: vec![], templates, sweeps };
    outward(&model);
    model
}

/// A flat face from four points, anticlockwise seen from the side it
/// faces; the fourth may repeat the third for a triangle.
fn face(model: &mut Model, [a, b, c, d]: [DVec3; 4], material: u8) {
    let right = (b - a).normalize();
    let normal = (b - a).cross(if c == d { c - a } else { d - a }).normalize();
    let template = model.templates.iter().position(|t| t.vertices[0].material == material && t.vertices.len() == 2).unwrap_or_else(|| {
        model.templates.push(Template {
            vertices: [-1.0, 1.0].into_iter().map(|u| TemplateVertex { u, v: 0.0, normal: [0.0, 1.0, 0.0], material, light: 1.0, across: u * 0.5 + 0.5 }).collect(),
            edges: vec![[0, 1]],
        });
        model.templates.len() - 1
    });
    let edge = |p: DVec3, q: DVec3, along: f32| Ring {
        anchor: ((p + q) * 0.5).as_vec3(),
        right: if p == q { right.as_vec3() } else { (q - p).normalize().as_vec3() },
        up: normal.as_vec3(),
        half: [(p.distance(q) * 0.5) as f32, 0.0],
        along,
        light: 1.0,
        shape: vec![],
        sky: vec![],
    };
    model.sweeps.push(Sweep { template: template as u16, reach: (a.distance(d).max(b.distance(c)) * 0.5) as f32, rings: vec![edge(a, b, 0.0), edge(d, c, a.distance(d) as f32)] });
}

/// Fails unless every triangle faces where its vertices' normals do:
/// what a wrong winding would make dark or invisible.
fn outward(model: &Model) {
    let mesh = model.mesh();
    for t in mesh.indices.chunks(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| &mesh.vertices[i as usize]);
        let n = (b.position - a.position).cross(c.position - a.position);
        if n.length() > 1e-9 {
            let normal = a.normal + b.normal + c.normal;
            assert!(n.dot(normal) > 0.0, "a triangle faces away from its normals: {:?} {:?}", n, normal);
        }
    }
}

/// The entry of a landmark of copies of one shape at each level, each
/// copy a place on the ellipsoid and the scale of the unit shape there.
fn placed(args: &Args, name: &str, file: &str, attribution: &[String], copies: &[(DVec3, Vec3)], levels: &[(f64, Model)], thickness: f64) -> Result<Entry, String> {
    let origin = copies.iter().map(|c| c.0).sum::<DVec3>() / copies.len() as f64;
    let placements: Vec<Placement> = copies
        .iter()
        .map(|&(at, scale)| {
            let plan = Plan::at(geodesy::from_ecef(at));
            let rotation = DQuat::from_mat3(&DMat3::from_cols(plan.east(), plan.north(), plan.up())).as_quat();
            Placement { translation: (at - origin).as_vec3(), rotation, scale }
        })
        .collect();
    let levels: Vec<(f64, PlacedLevel)> = levels
        .iter()
        .map(|(tolerance, model)| {
            let mut model = model.clone();
            model.origin = origin;
            model.tolerance = *tolerance as f32;
            (*tolerance, PlacedLevel { model, placements: placements.clone() })
        })
        .collect();
    level_entry(args, name, file, attribution, &levels, thickness)
}

/// Writes the levels, finest first, and gives their entry.
fn level_entry(args: &Args, name: &str, file: &str, attribution: &[String], levels: &[(f64, PlacedLevel)], thickness: f64) -> Result<Entry, String> {
    let first = &levels[0].1;
    let plan = Plan::at(geodesy::from_ecef(first.model.origin));
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    let mut written = Vec::new();
    for (n, (tolerance, level)) in levels.iter().enumerate() {
        let bytes = level.encode()?;
        let name = format!("{file}.{n}.lmk");
        fs::write(args.out.join(&name), &bytes).map_err(|e| e.to_string())?;
        let mesh = level.model.mesh();
        let copies = level.placements.len().max(1);
        for p in level.placements.iter().map(Some).chain(level.placements.is_empty().then_some(None)) {
            for v in &mesh.vertices {
                let at = p.map_or(v.position, |p| p.point(v.position));
                let local = plan.of(level.model.origin + at.as_dvec3());
                lo = lo.min(local);
                hi = hi.max(local);
            }
        }
        written.push(Level {
            tolerance: *tolerance,
            path: format!("{}/{name}", args.path),
            bytes: bytes.len() as u64,
            inflated: u64::from(u32::from_le_bytes(bytes[4..8].try_into().map_err(|_| "short mesh")?)),
            digest: index::digest(&bytes),
            triangles: (mesh.indices.len() / 3 * copies) as u64,
            pavement: None,
        });
    }
    let half = (hi - lo) * 0.5;
    let centre = plan.position((lo + hi) * 0.5);
    let tile = index::owner(centre, half.length());
    Ok(Entry {
        name: name.into(),
        attribution: attribution.to_vec(),
        centre: centre.to_array(),
        half: [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z].map(|v| v.to_array()),
        radius: half.length(),
        thickness,
        tile: [u32::from(tile.level), tile.x, tile.y],
        levels: written,
        lights: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_face_outward() {
        cylinder(32, 1.0, SHELLS[0].0, Roof::Flat(TANK_ROOF), None);
        cylinder(6, 1.0, SHELLS[0].0, Roof::Floating, None);
        cylinder(6, STACK_TAPER, STACK_SHAFT, Roof::Flat(STACK_SHAFT), Some((0.95, STACK_CROWN)));
        let mut m = Model { origin: DVec3::ZERO, tolerance: 0.0, lines: vec![], templates: vec![], sweeps: vec![] };
        face(&mut m, [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Y], DECK);
        face(&mut m, [DVec3::ZERO, DVec3::X, DVec3::X + DVec3::Z, DVec3::Z], DECK);
        outward(&m);
        let mesh = m.mesh();
        assert!(mesh.vertices[0].normal.z > 0.99, "a deck faces up");
    }

    #[test]
    fn tank_heights_are_whole_courses_in_range() {
        assert_eq!(tank_courses(89.0, 0.5), 6);
        assert_eq!(tank_courses(4.0, 0.0), 3);
        assert_eq!(tank_courses(200.0, 0.9), 8);
    }
}
