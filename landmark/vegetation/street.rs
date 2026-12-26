//! Survey-calibrated street infill. Work in world coordinates before partitioning
//! into streaming cells, so the same trunk cannot be generated on both sides of a seam.
//! `Obstacles` then says where another tree has room.
use super::regional::{Root, Source};
use super::unmapped;
use glam::DVec2;
use osmpbf::Element;
use road_design::{Class, Jurisdiction, Surface, rules};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

/// The box of the terrain, degrees: south, west, north, east.
const BOUNDS: [f64; 4] = [36.55, -123.05, 38.68, -120.93];
const GRID: f64 = 64.;
const SEPARATION: f64 = 6.5;
const TARGET_STEP: f64 = 5.;
const MAX_BLOCK: f64 = 120.;

#[derive(Deserialize)]
struct Density {
    // Residential and arterial, in trees per kilometre of one usable curb.
    san_francisco: [f64; 2],
    regional: [f64; 2],
    // Survey-confirmed empty stretches, in (way, latitude, longitude, radius m).
    bare: Vec<(i64, f64, f64, f64)>,
}

type Cell = (i32, i32);
/// What lies in each square of `size` metres.
struct Grid<T> {
    size: f64,
    cells: laps::ids::CellMap<Vec<T>>,
}

impl<T: Copy> Grid<T> {
    fn new() -> Self {
        Self::of(GRID)
    }

    fn of(size: f64) -> Self {
        Self {
            size,
            cells: Default::default(),
        }
    }

    fn cell(&self, p: DVec2) -> Cell {
        let ij = (p / self.size).floor().as_ivec2();
        (ij.x, ij.y)
    }

    fn insert(&mut self, lo: DVec2, hi: DVec2, value: T) {
        let (west, south) = self.cell(lo);
        let (east, north) = self.cell(hi);
        for y in south..=north {
            for x in west..=east {
                self.cells.entry((x, y)).or_default().push(value);
            }
        }
    }

    fn at(&self, p: DVec2) -> impl Iterator<Item = T> + '_ {
        self.cells.get(&self.cell(p)).into_iter().flatten().copied()
    }
}

fn cell(p: DVec2) -> Cell {
    let ij = (p / GRID).floor().as_ivec2();
    (ij.x, ij.y)
}

pub struct Projection(DVec2);

impl Projection {
    pub fn new() -> Self {
        Self(DVec2::from_array(
            road_design::dimensions::metres_per_degree(37.8),
        ))
    }

    /// Where a node of the map is, if the street trees need it: the
    /// caller gathers these in a pass over the map's nodes that it makes
    /// in any case.
    pub fn node(&self, lat: f64, lon: f64) -> Option<DVec2> {
        // Retain a halo for roads and obstacles that cross the coverage boundary.
        ((BOUNDS[0] - 0.02..=BOUNDS[2] + 0.02).contains(&lat)
            && (BOUNDS[1] - 0.02..=BOUNDS[3] + 0.02).contains(&lon))
        .then(|| self.xy(lat, lon))
    }

    pub fn xy(&self, lat: f64, lon: f64) -> DVec2 {
        DVec2::new(lon + 122., lat - 38.) * self.0
    }

    fn degrees(&self, p: DVec2) -> (f64, f64) {
        let q = p / self.0;
        (q.y + 38., q.x - 122.)
    }
}

fn within(lat: f64, lon: f64) -> bool {
    (BOUNDS[0]..=BOUNDS[2]).contains(&lat) && (BOUNDS[1]..=BOUNDS[3]).contains(&lon)
}

#[derive(Clone, Copy)]
struct Edge {
    a: DVec2,
    b: DVec2,
    left: DVec2,
    length: f64,
}

impl Edge {
    fn new(a: DVec2, b: DVec2) -> Self {
        let d = b - a;
        Self {
            a,
            b,
            left: d.normalize_or_zero().perp(),
            length: d.length(),
        }
    }

    fn nearest(self, p: DVec2) -> (f64, f64) {
        let t = ((p - self.a).dot(self.b - self.a) / self.length.powi(2)).clamp(0., 1.);
        (t * self.length, (p - self.a.lerp(self.b, t)).length())
    }

    fn index<T: Copy>(self, grid: &mut Grid<T>, margin: f64, value: T) {
        grid.insert(
            self.a.min(self.b) - margin,
            self.a.max(self.b) + margin,
            value,
        );
    }
}

struct Road {
    id: i64,
    name: String,
    width: f64,
    class: Class,
    one_way: bool,
    reverse: bool,
    density_class: Option<usize>,
    nodes: Vec<(i64, DVec2)>,
}

struct Segment {
    edge: Edge,
    road: usize,
    blocks: Vec<usize>,
}

struct Fragment {
    segment: usize,
    start: f64,
    end: f64,
    // Distance along this block at the start of its first segment fragment.
    offset: f64,
}

struct Block {
    fragments: Vec<Fragment>,
    length: f64,
    road: usize,
    ordinal: usize,
    start_clearance: f64,
    end_clearance: f64,
}

enum Feature {
    Road(Road),
    Mask(Vec<DVec2>),
    /// The two ends of a runway.
    Runway(DVec2, DVec2),
}

/// The classes of the areas that `infer` takes, beside those of the woods,
/// which are lower: no street tree stands on `BUILT`, and nothing at all on
/// `BARE`.
pub const BUILT: u8 = 10;
pub const BARE: u8 = 11;

/// The class of an area where no street tree stands.
pub fn exclusion<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<u8> {
    tags.into_iter()
        .filter_map(|(k, v)| match (k, v) {
            ("natural", "water" | "wetland" | "beach")
            | ("waterway", "riverbank")
            | ("amenity", "parking")
            | ("leisure", "pitch" | "stadium" | "swimming_pool" | "track")
            | ("industrial", "port")
            | ("aeroway", "aerodrome" | "apron" | "runway" | "taxiway" | "helipad")
            | ("highway", "traffic_island")
            | ("area:highway", _)
            | ("man_made", "pier") => Some(BARE),
            ("landuse", "cemetery" | "industrial" | "railway" | "port" | "military" | "construction") | ("amenity", "grave_yard") => Some(BUILT),
            _ => None,
        })
        .max()
}

/// `BARE` for a building that is a relation. One that is a way is a
/// `Feature::Mask`.
pub fn building<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<u8> {
    let (relation, building) = tags.fold((false, false), |(relation, building), (k, v)| (relation || (k, v) == ("type", "multipolygon"), building || (k == "building" && v != "no")));
    (relation && building).then_some(BARE)
}

/// The roads and building outlines among `nodes`, which are those
/// `Projection::node` kept, each with its number.
fn geometry(map: &mapfile::Map, mut nodes: Vec<(i64, DVec2)>) -> Result<Vec<Feature>, String> {
    // A sorted list, searched: a hash map of these millions of nodes is
    // filled on one core.
    if !nodes.is_sorted_by_key(|node| node.0) {
        laps::parallel::sort_by(&mut nodes, |a, b| a.0.cmp(&b.0));
    }
    let place = |id: i64| nodes.binary_search_by_key(&id, |node| node.0).ok().map(|n| nodes[n].1);
    laps::lap("street trees: nodes");

    map.gather(mapfile::WAYS, |e, out| {
        let Element::Way(w) = e else { return };
        if !w.refs().any(|id| place(id).is_some()) {
            return;
        }
        let building = w
            .tags()
            .any(|(k, v)| matches!(k, "building" | "building:part") && v != "no");
        let tags: Vec<_> = w.tags().collect();
        let tag = |key: &str| tags.iter().find(|&&(k, _)| k == key).map(|&(_, v)| v);
        let road = rules::describe(&tag, Jurisdiction::UsCa).ok().flatten();
        let closed = w.refs().next() == w.refs().last();
        let plaza = closed && tag("area") == Some("yes") && tag("highway").is_some();
        if (building || plaza)
            && closed
            && let Some(points) = w
                .refs()
                .map(place)
                .collect::<Option<Vec<_>>>()
        {
            out.push(Feature::Mask(points));
        }
        if tag("aeroway") == Some("runway")
            && !closed
            && let (Some(a), Some(b)) = (w.refs().next().and_then(place), w.refs().last().and_then(place))
        {
            out.push(Feature::Runway(a, b));
        }
        if let Some(d) = road {
            let eligible = d.surface != Surface::Unpaved
                && !matches!(tag("access"), Some("private" | "no"))
                && !matches!(tag("junction"), Some("roundabout" | "circular"))
                && !matches!(tag("layer"), Some(v) if v.parse::<i8>().is_ok_and(|n| n != 0));
            let density_class = match tag("highway") {
                Some("residential" | "living_street") if eligible => Some(0),
                Some("primary" | "secondary" | "tertiary" | "unclassified") if eligible => Some(1),
                _ => None,
            };
            // Preserve runs with all their nodes. A missing node breaks the
            // centerline, and never creates a straight link across missing map.
            let mut points = Vec::new();
            let mut push = |points: &mut Vec<_>| {
                if points.len() >= 2 {
                    out.push(Feature::Road(Road {
                        id: w.id(),
                        name: tag("name").unwrap_or_default().into(),
                        class: d.class,
                        width: d.width / 2.,
                        one_way: d.one_way,
                        reverse: d.reversed,
                        density_class,
                        nodes: std::mem::take(points),
                    }));
                }
                points.clear();
            };
            for id in w.refs() {
                match place(id) {
                    Some(p) => points.push((id, p)),
                    None => push(&mut points),
                }
            }
            push(&mut points);
        }
    })
}

fn footprint_bounds(points: &[DVec2]) -> (DVec2, DVec2) {
    let (lo, hi) = points.iter().copied().fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    (lo - 0.8, hi + 0.8)
}

struct AreaMask {
    class: u8,
    first_row: i32,
    strips: Vec<Vec<[DVec2; 2]>>,
    lo: DVec2,
    hi: DVec2,
}

impl AreaMask {
    fn new(area: &map_areas::Area, projection: &Projection) -> Self {
        let [s, w, n, e] = area.bounds;
        let lo = projection.xy(s.max(BOUNDS[0]), w.max(BOUNDS[1]));
        let hi = projection.xy(n.min(BOUNDS[2]), e.min(BOUNDS[3]));
        let first_row = cell(lo).1;
        let last_row = cell(hi).1;
        let mut strips = vec![Vec::new(); (last_row - first_row + 1) as usize];
        // Water, park and forest outlines can cross entire towns. A ray
        // can only meet edges that cross its latitude strip.
        for edge in area.lines.iter().flat_map(|line| line.windows(2)) {
            let a = projection.xy(edge[0].0, edge[0].1);
            let b = projection.xy(edge[1].0, edge[1].1);
            let lower = cell(a.min(b)).1.max(first_row);
            let upper = cell(a.max(b)).1.min(last_row);
            for row in lower..=upper {
                strips[(row - first_row) as usize].push([a, b]);
            }
        }
        Self {
            class: area.class,
            first_row,
            strips,
            lo,
            hi,
        }
    }

    fn contains(&self, p: DVec2) -> bool {
        if !p.cmpge(self.lo).all() || !p.cmple(self.hi).all() {
            return false;
        }
        self.strips[(cell(p).1 - self.first_row) as usize]
            .iter()
            .fold(false, |inside, &[a, b]| {
                inside
                    ^ ((a.y > p.y) != (b.y > p.y)
                        && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y))
            })
    }
}

fn footprint_contains(line: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    for ab in line.windows(2) {
        let (a, b) = (ab[0], ab[1]);
        inside ^= (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
        let edge = Edge::new(a, b);
        if edge.length > 0. && edge.nearest(p).1 < 0.8 {
            return true;
        }
    }
    inside
}

/// The segments near each point: those whose pavement, or whose median
/// beside a road the other way, can reach it.
fn pavement(roads: &[Road], segments: &[Segment]) -> Grid<usize> {
    let mut nearby = Grid::new();
    for (s, segment) in segments.iter().enumerate() {
        let road = &roads[segment.road];
        segment.edge.index(
            &mut nearby,
            (road.width + 17.).max(if road.one_way { 36. } else { 22. }),
            s,
        );
    }
    nearby
}

/// The residential segments within 160 m of each point, and more.
fn residential(roads: &[Road], segments: &[Segment]) -> Grid<usize> {
    // Each segment goes in with 160 m about it: in squares of twice that
    // it lies in four or so, in the 64 m squares in forty.
    let mut residential = Grid::of(320.);
    for (s, segment) in segments.iter().enumerate() {
        if roads[segment.road].density_class == Some(0) {
            segment.edge.index(&mut residential, 160., s);
        }
    }
    residential
}

fn split_roads(roads: &[Road]) -> (Vec<Segment>, Vec<Block>) {
    let mut nodes = laps::ids::IdMap::<(usize, f64)>::default();
    for road in roads
        .iter()
        .filter(|r| !matches!(r.class, Class::Footway | Class::Path | Class::Cycleway))
    {
        for (id, _) in &road.nodes {
            let (count, radius) = nodes.entry(*id).or_default();
            *count += 1;
            *radius = radius.max(road.width);
        }
    }

    let mut segments = Vec::new();
    let mut runs = Vec::new();
    for (r, road) in roads.iter().enumerate() {
        let mut ordinal = 0;
        let mut run = Block {
            road: r,
            ordinal,
            start_clearance: 5.,
            end_clearance: 0.,
            fragments: Vec::new(),
            length: 0.,
        };
        for pair in road.nodes.windows(2) {
            let [(a, pa), (b, pb)] = [pair[0], pair[1]];
            let edge = Edge::new(pa, pb);
            if edge.length < 0.001 {
                continue;
            }
            let s = segments.len();
            let mut segment = Segment {
                road: r,
                edge,
                blocks: Vec::new(),
            };
            if road.density_class.is_some() {
                if run.fragments.is_empty() && nodes.get(&a).is_some_and(|&(n, _)| n > 1) {
                    run.start_clearance = nodes[&a].1 + 3.;
                }
                let mut start = 0.;
                while start < edge.length {
                    let end = (start + MAX_BLOCK - run.length).min(edge.length);
                    let length = end - start;
                    run.fragments.push(Fragment {
                        segment: s,
                        start,
                        end,
                        offset: run.length,
                    });
                    segment.blocks.push(runs.len());
                    run.length += length;
                    let split = end < edge.length || run.length >= MAX_BLOCK - 1e-6;
                    let junction = end == edge.length && nodes.get(&b).is_some_and(|&(n, _)| n > 1);
                    if split || junction {
                        let clearance = if junction { nodes[&b].1 + 3. } else { 0. };
                        run.end_clearance = clearance;
                        ordinal += 1;
                        let next = Block {
                            road: r,
                            ordinal,
                            start_clearance: clearance,
                            end_clearance: 0.,
                            fragments: Vec::new(),
                            length: 0.,
                        };
                        runs.push(std::mem::replace(&mut run, next));
                    }
                    start = end;
                }
            }
            segments.push(segment);
        }
        if !run.fragments.is_empty() {
            run.end_clearance = 5.;
            runs.push(run);
        }
    }
    (segments, runs)
}

fn unit(seed: u32) -> f64 {
    f64::from(seed) / 4294967296.
}

fn hash(words: &[u32]) -> u32 {
    noise::xxh32(noise::VEGETATION.key().0 ^ 0x6572_7563, words)
}

/// What keeps a tree from a place, over the whole region.
pub struct Obstacles {
    projection: Projection,
    roads: Vec<Road>,
    segments: Vec<Segment>,
    pavement: Grid<usize>,
    masks: Vec<Vec<DVec2>>,
    footprint_bounds: Vec<(DVec2, DVec2)>,
    footprints: Grid<usize>,
    areas: Vec<AreaMask>,
    exclusions: Grid<usize>,
    /// The trees that are there.
    occupied: Grid<DVec2>,
    /// The two ends of each runway.
    pub runways: Vec<(DVec2, DVec2)>,
}

impl Obstacles {
    pub fn xy(&self, lat: f64, lon: f64) -> DVec2 {
        self.projection.xy(lat, lon)
    }

    pub fn degrees(&self, p: DVec2) -> (f64, f64) {
        self.projection.degrees(p)
    }

    /// Whether a tree has room at a place: `open`, and not at another tree's
    /// trunk.
    pub fn free(&self, p: DVec2, radius: f64) -> bool {
        self.open(p, radius + 2.2) && !self.occupied.at(p).any(|q| q.distance_squared(p) < SEPARATION * SEPARATION)
    }

    /// Whether a place is off the roads by some of a crown's `radius`, m, and
    /// outside the buildings, the water and the other bare ground.
    pub fn open(&self, p: DVec2, radius: f64) -> bool {
        !self.exclusions.at(p).any(|k| self.areas[k].class == BARE && self.areas[k].contains(p))
            && !self.pavement.at(p).any(|s| self.segments[s].edge.nearest(p).1 < self.roads[self.segments[s].road].width + 0.45 * radius)
            && !self.built(p)
    }

    fn built(&self, p: DVec2) -> bool {
        self.footprints.at(p).any(|k| {
            let (lo, hi) = self.footprint_bounds[k];
            p.cmpge(lo).all() && p.cmple(hi).all() && footprint_contains(&self.masks[k], p)
        })
    }

    /// The class of the map's wood at a place.
    pub fn wood(&self, p: DVec2) -> Option<u8> {
        self.exclusions.at(p).filter(|&k| self.areas[k].class < BUILT && self.areas[k].contains(p)).map(|k| self.areas[k].class).max()
    }
}

pub fn infer(
    map: &mapfile::Map,
    density_path: &Path,
    areas: &[map_areas::Area],
    nodes: Vec<(i64, DVec2)>,
    unmapped: &[unmapped::Ring],
    roots: &mut Vec<Root>,
) -> Result<Obstacles, String> {
    let density: Density =
        serde_json::from_slice(&std::fs::read(density_path).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{}: {e}", density_path.display()))?;
    let projection = Projection::new();
    laps::lap("street trees: begin");
    let (mut roads, mut runways) = (Vec::new(), Vec::new());
    let mut masks: Vec<Vec<DVec2>> = unmapped.iter().map(|ring| ring.iter().map(|&[lat, lon]| projection.xy(lat, lon)).collect()).collect();
    for feature in geometry(map, nodes)? {
        match feature {
            Feature::Road(road) => roads.push(road),
            Feature::Mask(points) => masks.push(points),
            Feature::Runway(a, b) => runways.push((a, b)),
        }
    }
    laps::lap("street trees: read roads and building footprints");
    Ok(Obstacles { runways, ..place(density, projection, roads, masks, areas, roots) })
}

fn place(
    density: Density,
    projection: Projection,
    mut roads: Vec<Road>,
    masks: Vec<Vec<DVec2>>,
    areas: &[map_areas::Area],
    roots: &mut Vec<Root>,
) -> Obstacles {
    roads.sort_by_key(|road| road.id);
    let footprint_bounds: Vec<_> = masks.iter().map(|line| footprint_bounds(line)).collect();
    let near: Vec<_> = areas
        .iter()
        .filter(|a| a.reaches(BOUNDS[0], BOUNDS[1], BOUNDS[2], BOUNDS[3]))
        .collect();
    laps::lap("street trees: roads in order");
    let areas = laps::parallel::map(&near, |_, area| AreaMask::new(area, &projection));
    laps::lap("street trees: exclusions in strips");
    // The indices do not need one another: each is filled on one core,
    // so each has its own.
    let (segments, runs, pavement, residential, footprints, exclusions) = std::thread::scope(|scope| {
        let footprints = scope.spawn(|| {
            let mut footprints = Grid::new();
            for (i, &(lo, hi)) in footprint_bounds.iter().enumerate() {
                footprints.insert(lo, hi, i);
            }
            footprints
        });
        let exclusions = scope.spawn(|| {
            let mut exclusions = Grid::new();
            for (i, area) in areas.iter().enumerate() {
                exclusions.insert(area.lo, area.hi, i);
            }
            exclusions
        });
        let join = "an index's thread ended";
        let (segments, runs) = split_roads(&roads);
        laps::lap("street trees: blocks");
        let (nearby, residential) = std::thread::scope(|scope| {
            let nearby = scope.spawn(|| pavement(&roads, &segments));
            let residential = residential(&roads, &segments);
            (nearby.join().expect(join), residential)
        });
        (segments, runs, nearby, residential, footprints.join().expect(join), exclusions.join().expect(join))
    });

    laps::lap("street trees: index curbs and exclusions");
    let mut occupied = Grid::new();
    let mut existing = vec![[0usize; 2]; runs.len()];
    for &Root { lat, lon, .. } in roots.iter().filter(|root| within(root.lat, root.lon)) {
        let p = projection.xy(lat, lon);
        occupied.insert(p - SEPARATION, p + SEPARATION, p);
        let closest = pavement
            .at(p)
            .filter_map(|s| {
                let segment = &segments[s];
                let road = &roads[segment.road];
                let (along, distance) = segment.edge.nearest(p);
                let side = usize::from((p - segment.edge.a).dot(segment.edge.left) > 0.);
                let curb = (distance - road.width).abs();
                (curb < 12. && along > 0. && along < segment.edge.length)
                    .then_some((curb, s, along, side))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, s, along, side)) = closest {
            for &r in &segments[s].blocks {
                if runs[r]
                    .fragments
                    .iter()
                    .any(|f| f.segment == s && (f.start..f.end).contains(&along))
                {
                    existing[r][side] += 1;
                    break;
                }
            }
        }
    }

    let mut bare = HashMap::<i64, Vec<(DVec2, f64)>>::new();
    for (id, lat, lon, radius) in density.bare {
        bare.entry(id)
            .or_default()
            .push((projection.xy(lat, lon), radius));
    }

    laps::lap("street trees: deduct existing coverage");
    let candidates = laps::parallel::map(&runs, |i, run| {
        let road = &roads[run.road];
        let mut batch = Vec::new();
        let salt = [road.id as u32, (road.id >> 32) as u32, run.ordinal as u32];
        let count = (run.length / TARGET_STEP).ceil() as usize;
        let step = run.length / count as f64;
        let middle = segments[run.fragments[0].segment].edge.a;
        let (lat, lon) = projection.degrees(middle);
        let in_san_francisco = (37.708..37.815).contains(&lat) && lon < -122.365;
        let rates = if in_san_francisco {
            density.san_francisco
        } else {
            density.regional
        };
        let density_class = road.density_class.unwrap();

        for (side, &seen) in existing[i].iter().enumerate() {
            let sign = if side == 1 { 1. } else { -1. };
            let seed = hash(&[salt[0], salt[1], salt[2], side as u32]);
            let mut possible = Vec::new();
            let mut curb_samples = 0;
            let mut fragment = 0;
            for j in 0..count {
                let position = (j as f64 + unit(hash(&[seed, j as u32, 0]))) * step;
                if position < run.start_clearance || position > run.length - run.end_clearance {
                    continue;
                }
                while fragment + 1 < run.fragments.len()
                    && run.fragments[fragment + 1].offset <= position
                {
                    fragment += 1;
                }
                let f = &run.fragments[fragment];
                let edge = segments[f.segment].edge;
                let center = edge
                    .a
                    .lerp(edge.b, (f.start + position - f.offset) / edge.length);
                if density_class == 1
                    && !in_san_francisco
                    && !residential
                        .at(center)
                        .any(|s| segments[s].edge.nearest(center).1 < 160.)
                {
                    continue;
                }
                let offset = 1.3 + 3.5 * unit(hash(&[seed, j as u32, 1]));
                let p = center + sign * edge.left * (road.width + offset);
                let (lat, lon) = projection.degrees(p);
                if !within(lat, lon)
                    || exclusions.at(p).any(|k| areas[k].contains(p))
                    || bare.get(&road.id).is_some_and(|spans| {
                        spans.iter().any(|&(q, r)| q.distance_squared(p) < r * r)
                    })
                {
                    continue;
                }
                let mut paved = false;
                let inner_median = pavement.at(p).any(|s| {
                    let segment = &segments[s];
                    let other = &roads[segment.road];
                    let (along, distance) = segment.edge.nearest(p);
                    let facing = (segment.edge.a - center).dot(edge.left) * sign;
                    let direction = edge.left.dot(segment.edge.left)
                        * if road.reverse == other.reverse {
                            1.
                        } else {
                            -1.
                        };
                    paved |= distance < other.width + 0.9;
                    other.id != road.id
                        && road.one_way
                        && other.one_way
                        && road.class == other.class
                        && direction < -0.8
                        && (road.name.is_empty()
                            || other.name.is_empty()
                            || road.name == other.name)
                        && (0.0..33.0).contains(&facing)
                        && along > 0.
                        && along < segment.edge.length
                });
                if inner_median {
                    continue;
                }
                // A driveway or building can disqualify a point while the
                // rest of the block still has curb available for planting.
                curb_samples += 1;
                if paved
                    || footprints.at(p).any(|k| {
                        let (lo, hi) = footprint_bounds[k];
                        p.cmpge(lo).all() && p.cmple(hi).all() && footprint_contains(&masks[k], p)
                    })
                {
                    continue;
                }
                possible.push((hash(&[seed, j as u32, 2]), p));
            }
            let variation = 0.65 + 0.70 * unit(hash(&[seed, 3]));
            let desired = rates[density_class] * variation * step * f64::from(curb_samples) / 1000.;
            let missing = ((desired + unit(hash(&[seed, 4]))) as usize).saturating_sub(seen);
            possible.sort_unstable_by_key(|&(rank, _)| rank);
            batch.push((missing, possible));
        }
        batch
    });
    laps::lap("street trees: evaluate planting sites");
    let start = roots.len();
    for (missing, possible) in candidates.into_iter().flatten() {
        let mut placed = 0;
        for (_, p) in possible {
            if placed == missing {
                break;
            }
            if occupied
                .at(p)
                .any(|q| q.distance_squared(p) < SEPARATION * SEPARATION)
            {
                continue;
            }
            occupied.insert(p - SEPARATION, p + SEPARATION, p);
            let (lat, lon) = projection.degrees(p);
            roots.push(Root { lat, lon, source: Source::Street });
            placed += 1;
        }
    }
    laps::lap("street trees: accept planting sites");
    eprintln!("Street tree density: {} roots before terrain clipping", roots.len() - start);
    Obstacles { projection, roads, segments, pavement, masks, footprint_bounds, footprints, areas, exclusions, occupied, runways: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_keep_divided_road_clear_and_place_once_across_cell_boundary() {
        let projection = Projection::new();
        let seam = -122.25; // 1/32 degree streaming cell boundary
        let origin = projection.xy(37.8, seam);
        let xy = |x, y| origin + DVec2::new(x, y);
        let mapped = projection.degrees(xy(80., 6.));
        let vacant = projection.degrees(xy(40., 7.));
        let surveyed = Root { lat: mapped.0, lon: mapped.1, source: Source::Mapped(None) };
        let way = |id, y, reverse, class, target| Road {
            id,
            name: "Test Street".into(),
            width: 5.,
            class,
            one_way: true,
            reverse,
            density_class: target,
            nodes: vec![(id * 10, xy(-110., y)), (id * 10 + 1, xy(110., y))],
        };
        let scenario = |reverse_input| {
            let density = Density {
                san_francisco: [85., 85.],
                regional: [85., 85.],
                bare: vec![(2, vacant.0, vacant.1, 12.)],
            };
            let mut roads = vec![
                way(1, -90., false, Class::Street, Some(0)),
                way(2, 0., false, Class::Secondary, Some(1)),
                way(3, -19., true, Class::Secondary, Some(1)),
            ];
            if reverse_input {
                roads.reverse();
            }
            let mut roots = vec![surveyed];
            let obstacles = place(density, Projection::new(), roads, Vec::new(), &[], &mut roots);
            // A redwood has no room on the road, beside its edge or at a tree.
            assert!(!obstacles.free(xy(0., 3.), 4.) && !obstacles.free(xy(0., -7.5), 4.) && obstacles.free(xy(0., 40.), 4.));
            assert!(!obstacles.free(xy(80., 7.), 1.));
            roots
        };
        let roots = scenario(false);
        assert_eq!(roots, scenario(true));
        assert_eq!(&roots[0], &surveyed);
        assert!(roots.len() > 35);
        let points: Vec<_> = roots
            .iter()
            .map(|r| projection.xy(r.lat, r.lon) - origin)
            .collect();
        assert!(points.iter().filter(|p| p.y > 0.).any(|p| p.x < 0.));
        assert!(points.iter().filter(|p| p.y > 0.).any(|p| p.x > 0.));
        for (i, p) in points.iter().enumerate().skip(1) {
            assert!(p.y > 6. || p.y < -25.);
            assert!((p.y - 7.).hypot(p.x - 40.) >= 12.);
            for q in &points[..i] {
                assert!(p.distance(*q) >= SEPARATION - 1e-7);
            }
        }
    }
}
