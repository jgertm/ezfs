//! The land under the roads and the light it sends up at night: which
//! land is built up (so its roads are lit), and each tile's grid of the
//! land's light (`road::tile`, "the light of the land").
//!
//! From OpenStreetMap, ways drawn as closed outlines: buildings
//! (`building=*` but `no`), car parks (`amenity=parking`), and
//! commercial, retail and industrial land (`landuse=*`). Outlines that
//! are relations of several ways are left out; in the bay area they are
//! a few large buildings and campuses.
//!
//! **Built-up.** Each cell of the finest level's grids (`road::tile::GLOW`
//! a tile's side, 38 m at level 13) has the share of its ground that
//! buildings cover, each building counted in the cell of its middle.
//! Land is built up where that share, averaged over the cell and its
//! eight neighbours (115 m square), is at least `BUILT_UP`. A way is lit
//! where at least half of it runs over built-up land and its class is
//! lit (`road::lighting`), unless the way itself specifies `lit`. The threshold is a rule: a suburb of houses
//! on lots of a sixth of an acre has buildings over 15 to 30% of its
//! ground, farmland and parks under 2%.
//!
//! **Light.** Each source is weighted by what it is (`weight`, rules:
//! a shop's or an office's floor sends up more than a house's, a lit car
//! park more than a house's roof), and the weights are scaled so that
//! each road contributes to buildings and land in its own neighbourhood at
//! `road::lighting::OTHER_TO_STREETS` times what its street lights
//! send up (Kyba et al. 2021): the lumens its heads shed,
//! times `road::lighting::GROUND_REFLECTANCE`.
//!
//! A tile's grid also holds the street lights of classes too fine to be
//! in the tile (`road::rules::min_level`): their lumens spread over the
//! cells their roads cross, so that a coarse tile's land is as bright as
//! its finer tiles' together.

use std::collections::{BTreeMap, HashMap};

use road::lighting::{GROUND_REFLECTANCE, OTHER_TO_STREETS, lighting};
use road::tile::{GLOW, glow_byte, metres_per_degree};
use road::{Jurisdiction, RoadTile};
use terrain::TileId;

use crate::network::Region;
use crate::osm::{Outline, Way};

/// The share of the ground buildings cover above which land is built
/// up: the module's notes.
pub const BUILT_UP: f32 = 0.05;

/// How far from built-up land a road is still urban, m, and the step it
/// is judged at (`Land::urban`): half a mile (chosen; the Census urban
/// areas themselves are not read).
pub const URBAN_REACH: f64 = 804.672;
pub const URBAN_STEP: f64 = 100.0;

/// What a source of light is.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Building(f32, bool),
    Parking,
    Land,
}

/// How much light a square metre of each kind sends up, relative to
/// the floor of a shop: rules. Most of a city's light other than its
/// streets' comes from where it does business, and little from homes:
/// a lit car park is the brightest ground there is, a house's roof
/// sends up what leaks from its windows and its porch. The land of a
/// business district counts for little by itself: its buildings and its
/// car parks are sources of their own, and what is between them is
/// yards, tracks and planting, dark in photographs from the air.
fn weight(source: Source) -> f32 {
    match source {
        Source::Building(w, _) => w,
        Source::Parking => 1.0,
        Source::Land => 0.05,
    }
}

/// A building's weight by its `building` tag: rules. `yes`, which says
/// nothing of what a building is, is most of the map's buildings, and
/// most of those are homes. A home's weight is set by the check against
/// VIIRS (`//assets/roads:roads_test`, "the land is as bright from space
/// as VIIRS sees cities"): with Kyba et al.'s share for the city as a
/// whole, suburbs of houses come out at the brightness the satellite
/// sees over suburbs only if little of that share is theirs, which is
/// what Kyba et al. found too, the rest of Tucson's light being its
/// businesses'.
fn building(kind: &str) -> f32 {
    match kind {
        "commercial" | "retail" | "office" | "supermarket" | "hotel" | "hospital" => 1.0,
        "industrial" | "warehouse" | "manufacture" => 0.6,
        "school" | "university" | "college" | "public" | "civic" | "government" | "train_station" | "transportation" => 0.3,
        "apartments" => 0.1,
        "garage" | "garages" | "shed" | "roof" | "carport" | "hut" | "greenhouse" | "barn" | "farm_auxiliary" | "hangar" => 0.01,
        "house" | "detached" | "residential" | "semidetached_house" | "terrace" | "bungalow" => 0.03,
        _ => 0.05,
    }
}

/// The region's grids at the finest level: for each tile with anything
/// in it, each cell's weighted area of light, m², in the tiles' order
/// (so that sums over it are the same from run to run); and for each
/// tile with built-up land near it, whether each cell is built up.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Land {
    pub leaf: u8,
    #[serde(with = "crate::work::grid")]
    light: BTreeMap<TileId, Vec<f32>>,
    /// Of `light`, what buildings' outlines add.
    #[serde(with = "crate::work::grid")]
    buildings: BTreeMap<TileId, Vec<f32>>,
    #[serde(with = "crate::work::grid")]
    up: BTreeMap<TileId, Vec<bool>>,
    #[serde(with = "crate::work::grid")]
    residential: BTreeMap<TileId, Vec<f32>>,
}

fn cell_of(level: u8, lat: f64, lon: f64) -> (TileId, usize) {
    let id = TileId::containing(level, lat, lon);
    let i = (((lon - id.west()) / id.size() * GLOW as f64) as usize).min(GLOW - 1);
    let j = (((lat - id.south()) / id.size() * GLOW as f64) as usize).min(GLOW - 1);
    (id, j * GLOW + i)
}

/// A cell's area at a latitude, m².
fn cell_area(id: TileId, lat: f64) -> f64 {
    let m = metres_per_degree(lat);
    let side = id.size() / GLOW as f64;
    side * m[0] * side * m[1]
}

/// The area of an outline and its middle, in metres about its first
/// point and degrees.
fn measure(points: &[(f64, f64)]) -> (f64, (f64, f64)) {
    let m = metres_per_degree(points[0].0);
    let xy: Vec<(f64, f64)> = points.iter().map(|&(lat, lon)| ((lon - points[0].1) * m[0], (lat - points[0].0) * m[1])).collect();
    let mut area = 0.0;
    for pair in xy.windows(2) {
        area += pair[0].0 * pair[1].1 - pair[1].0 * pair[0].1;
    }
    let area = (area / 2.0).abs();
    (area, middle(points))
}

pub fn middle(points: &[(f64, f64)]) -> (f64, f64) {
    let n = points.len().max(1) as f64;
    points.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n))
}

fn inside(points: &[(f64, f64)], lat: f64, lon: f64) -> bool {
    let mut odd = false;
    for pair in points.windows(2) {
        let ((y0, x0), (y1, x1)) = (pair[0], pair[1]);
        if (y0 > lat) != (y1 > lat) && lon < x0 + (lat - y0) / (y1 - y0) * (x1 - x0) {
            odd = !odd;
        }
    }
    odd
}

/// What a way's tags say it is as a source of light, if it is one.
pub fn source<'a>(tag: &impl Fn(&str) -> Option<&'a str>) -> Option<Source> {
    if let Some(kind) = tag("building").filter(|k| *k != "no") {
        Some(Source::Building(building(kind), matches!(kind, "yes" | "house" | "detached" | "residential" | "semidetached_house" | "terrace" | "bungalow" | "cabin" | "static_caravan" | "houseboat" | "farm" | "apartments" | "dormitory")))
    } else if tag("amenity") == Some("parking") {
        Some(Source::Parking)
    } else if matches!(tag("landuse"), Some("commercial" | "retail" | "industrial")) {
        Some(Source::Land)
    } else {
        None
    }
}

/// What an outline adds to a cell: weighted light, and ground under a
/// building, m².
struct Put {
    id: TileId,
    cell: usize,
    light: f32,
    built: f32,
    residential: bool,
}

/// Lays the land's outlines (`osm::ways`) on the finest level's grids,
/// on every core, and adds them up in the outlines' order.
pub fn lay(outlines: &[Outline], region: &Region, leaf: u8) -> Land {
    let puts: Vec<Vec<Put>> = laps::parallel::map(outlines, |_, outline| {
        let points = &outline.points;
        let (size, middle) = measure(points);
        if !region.in_blocks(middle) || size <= 0.0 {
            return Vec::new();
        }
        let w = weight(outline.source);
        let building = matches!(outline.source, Source::Building(..));
        let residential = matches!(outline.source, Source::Building(_, true));
        let (id, cell) = cell_of(leaf, middle.0, middle.1);
        let small = size.sqrt() < 0.5 * (id.size() / GLOW as f64) * metres_per_degree(middle.0)[1];
        if small {
            return vec![Put { id, cell, light: (w as f64 * size) as f32, built: if building { size as f32 } else { 0.0 }, residential }];
        }
        // A large outline: sampled every 10 m inside it.
        let m = metres_per_degree(middle.0);
        let (south, north) = points.iter().fold((90f64, -90f64), |b, p| (b.0.min(p.0), b.1.max(p.0)));
        let (west, east) = points.iter().fold((180f64, -180f64), |b, p| (b.0.min(p.1), b.1.max(p.1)));
        let (dlat, dlon) = (10.0 / m[1], 10.0 / m[0]);
        let mut puts = Vec::new();
        let mut lat = south + dlat / 2.0;
        while lat < north {
            let mut lon = west + dlon / 2.0;
            while lon < east {
                if inside(points, lat, lon) {
                    let (id, cell) = cell_of(leaf, lat, lon);
                    puts.push(Put { id, cell, light: w * 100.0, built: if building { 100.0 } else { 0.0 }, residential });
                }
                lon += dlon;
            }
            lat += dlat;
        }
        puts
    });
    let mut light: HashMap<TileId, Vec<f32>> = HashMap::new();
    let mut lit_buildings: HashMap<TileId, Vec<f32>> = HashMap::new();
    let mut built: HashMap<TileId, Vec<f32>> = HashMap::new();
    let mut residential: HashMap<TileId, Vec<f32>> = HashMap::new();
    for put in puts.into_iter().flatten() {
        light.entry(put.id).or_insert_with(|| vec![0.0; GLOW * GLOW])[put.cell] += put.light;
        if put.residential {
            residential.entry(put.id).or_insert_with(|| vec![0.0; GLOW * GLOW])[put.cell] += put.light;
        }
        if put.built > 0.0 {
            built.entry(put.id).or_insert_with(|| vec![0.0; GLOW * GLOW])[put.cell] += put.built;
            lit_buildings.entry(put.id).or_insert_with(|| vec![0.0; GLOW * GLOW])[put.cell] += put.light;
        }
    }
    let light: BTreeMap<TileId, Vec<f32>> = light.into_iter().collect();
    let buildings: BTreeMap<TileId, Vec<f32>> = lit_buildings.into_iter().collect();
    // Areas to shares of each cell, on every core, a cell's area worked
    // out once for each row.
    let built: Vec<(TileId, Vec<f32>)> = built.into_iter().collect();
    let built: HashMap<TileId, Vec<f32>> = laps::parallel::map(&built, |_, (id, cells)| {
        let areas: Vec<f32> = (0..GLOW).map(|row| cell_area(*id, id.south() + (row as f64 + 0.5) / GLOW as f64 * id.size()) as f32).collect();
        (*id, cells.iter().enumerate().map(|(n, v)| v / areas[n / GLOW]).collect())
    })
    .into_iter()
    .collect();
    // Which cells are built up: the share averaged over each cell and
    // the eight about it, for every tile with a building in it or next
    // to it, on every core.
    let mut near: Vec<TileId> = built
        .keys()
        .flat_map(|id| {
            let (lat, lon) = (id.south() + id.size() / 2.0, id.west() + id.size() / 2.0);
            (-1..=1).flat_map(move |dj| (-1..=1).map(move |di| TileId::containing(id.level, lat + dj as f64 * id.size(), lon + di as f64 * id.size())))
        })
        .collect();
    near.sort_unstable_by_key(|id| (id.x, id.y));
    near.dedup();
    let up: Vec<Vec<bool>> = laps::parallel::map(&near, |_, id| {
        // The tile and the eight about it, south-west first.
        let (lat, lon) = (id.south() + id.size() / 2.0, id.west() + id.size() / 2.0);
        let tiles: Vec<Option<&Vec<f32>>> = (-1..=1)
            .flat_map(|dj| (-1..=1).map(move |di| (dj, di)))
            .map(|(dj, di)| built.get(&TileId::containing(leaf, lat + dj as f64 * id.size(), lon + di as f64 * id.size())))
            .collect();
        let g = GLOW as isize;
        (0..GLOW * GLOW)
            .map(|n| {
                let (i, j) = ((n % GLOW) as isize, (n / GLOW) as isize);
                let mut sum = 0.0;
                for dj in -1..=1 {
                    for di in -1..=1 {
                        let (ii, jj) = (i + di, j + dj);
                        let tile = (jj.div_euclid(g) + 1) * 3 + ii.div_euclid(g) + 1;
                        sum += tiles[tile as usize].map_or(0.0, |cells| cells[(jj.rem_euclid(g) * g + ii.rem_euclid(g)) as usize]);
                    }
                }
                sum / 9.0 >= BUILT_UP
            })
            .collect()
    });
    let up = near.into_iter().zip(up).filter(|(_, cells)| cells.iter().any(|&b| b)).collect();
    Land { leaf, light, buildings, up, residential: residential.into_iter().collect() }
}

impl Land {
    /// Whether the land at a point is built up: the share of ground
    /// under buildings, averaged over its cell and the eight about it,
    /// is at least `BUILT_UP`.
    fn built_up(&self, lat: f64, lon: f64) -> bool {
        let (id, cell) = cell_of(self.leaf, lat, lon);
        self.up.get(&id).is_some_and(|cells| cells[cell])
    }

    /// Whether a way runs through built-up land for at least half its
    /// length, judged every 20 m.
    pub fn lit(&self, way: &Way) -> bool {
        if let Some(lit) = way.mapped_lit { return lit; }
        self.built(way)
    }

    /// Whether a way is urban, what its traffic is by (`routes`): for
    /// at least half its length, judged every `URBAN_STEP`, built-up
    /// land is within `URBAN_REACH`. FHWA's urban roads are those in a
    /// Census urban area, which takes in the open ground between built
    /// places: a freeway across a marsh in a city is urban.
    pub fn urban(&self, way: &Way) -> bool {
        let (mut on, mut all) = (0usize, 0usize);
        for pair in way.points.windows(2) {
            let m = metres_per_degree(pair[0].0);
            let length = ((pair[1].1 - pair[0].1) * m[0]).hypot((pair[1].0 - pair[0].0) * m[1]);
            let steps = (length / URBAN_STEP).ceil().max(1.0) as usize;
            for s in 0..steps {
                let t = (s as f64 + 0.5) / steps as f64;
                let (lat, lon) = (pair[0].0 + (pair[1].0 - pair[0].0) * t, pair[0].1 + (pair[1].1 - pair[0].1) * t);
                on += self.built_up_within(lat, lon, URBAN_REACH) as usize;
                all += 1;
            }
        }
        all > 0 && 2 * on >= all
    }

    /// Whether built-up land is within `reach` metres of a point, judged
    /// on a grid of `URBAN_STEP`, nearest first.
    fn built_up_within(&self, lat: f64, lon: f64, reach: f64) -> bool {
        let m = metres_per_degree(lat);
        let n = (reach / URBAN_STEP) as i32;
        let mut offsets: Vec<(i32, i32)> = (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))).filter(|&(i, j)| i * i + j * j <= n * n).collect();
        offsets.sort_by_key(|&(i, j)| i * i + j * j);
        offsets.into_iter().any(|(i, j)| self.built_up(lat + j as f64 * URBAN_STEP / m[1], lon + i as f64 * URBAN_STEP / m[0]))
    }

    /// Whether a way runs through built-up land for at least half its
    /// length, whatever its tags say.
    pub fn built(&self, way: &Way) -> bool {
        let (mut on, mut all) = (0usize, 0usize);
        for pair in way.points.windows(2) {
            let m = metres_per_degree(pair[0].0);
            let length = ((pair[1].1 - pair[0].1) * m[0]).hypot((pair[1].0 - pair[0].0) * m[1]);
            let steps = (length / 20.0).ceil().max(1.0) as usize;
            for s in 0..steps {
                let t = (s as f64 + 0.5) / steps as f64;
                let (lat, lon) = (pair[0].0 + (pair[1].0 - pair[0].0) * t, pair[0].1 + (pair[1].1 - pair[0].1) * t);
                on += self.built_up(lat, lon) as usize;
                all += 1;
            }
        }
        all > 0 && 2 * on >= all
    }
}

/// Estimate the non-street light attributable to each mapped road from its
/// own length and fixture schedule, before any modelled deck clips it. A
/// road contributes only to its own neighbourhood. Allocate the flux to
/// mapped emitters in the same finest tile and the eight next to it, with
/// a separable tent (1,2,1). This finite support and smooth overlap are
/// modelling choices. Summing the allocations conserves the estimated
/// lumens even beside water or the edge of a survey.
impl Land {
    pub fn illuminate(&mut self, ways: &[Way], bridges: &[Way], flags: &[bool], jurisdiction: Jurisdiction) -> BTreeMap<TileId, f64> {
        assert_eq!(flags.len(), ways.len() + bridges.len());
        let mut energy = BTreeMap::<TileId, f64>::new();
        for (way, &lit) in ways.iter().chain(bridges).zip(flags) {
            let Some(head) = lighting(way.described.class, jurisdiction) else { continue };
            if !lit {
                continue;
            }
            for segment in way.points.windows(2) {
                let m = metres_per_degree((segment[0].0 + segment[1].0) * 0.5);
                let delta = (segment[1].0 - segment[0].0, segment[1].1 - segment[0].1);
                let length = (delta.0 * m[1]).hypot(delta.1 * m[0]);
                // Sample at most a quarter leaf cell apart in either axis.
                let count = (4. * delta.0.abs().max(delta.1.abs()) / TileId::size_at(self.leaf)).ceil().max(1.) as usize;
                let flux = length * head.lumens_per_metre() as f64 * GROUND_REFLECTANCE as f64 * OTHER_TO_STREETS as f64 / count as f64;
                for i in 0..count {
                    let t = (i as f64 + 0.5) / count as f64;
                    let id = TileId::containing(self.leaf, segment[0].0 + t * delta.0, segment[0].1 + t * delta.1);
                    *energy.entry(id).or_default() += flux;
                }
            }
        }
        let weights: BTreeMap<_, f64> = self.light.iter().map(|(&id, cells)| (id, cells.iter().map(|&w| f64::from(w)).sum())).collect();
        let mut rates = BTreeMap::<TileId, f64>::new();
        for (id, flux) in energy {
            let mut neighbours = Vec::with_capacity(9);
            let mut total = 0.;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let Some(y) = id.y.checked_add_signed(dy).filter(|&y| y < (1u32 << id.level)) else {
                        continue;
                    };
                    let x = (i64::from(id.x) + i64::from(dx)).rem_euclid(2i64 << id.level) as u32;
                    let target = TileId { level: id.level, x, y };
                    if let Some(&w) = weights.get(&target) {
                        let k = f64::from((2 - dx.abs()) * (2 - dy.abs()));
                        total += w * k;
                        neighbours.push((target, k));
                    }
                }
            }
            if total > 0. {
                for (target, k) in neighbours {
                    *rates.entry(target).or_default() += flux * k / total;
                }
            }
        }
        for grid in [&mut self.light, &mut self.buildings, &mut self.residential] {
            for (id, cells) in grid.iter_mut() {
                let rate = rates.get(id).copied().unwrap_or(0.);
                for w in cells {
                    *w = (f64::from(*w) * rate) as f32;
                }
            }
        }
        rates
    }
}

/// What the light of the land came to, for the report.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Totals {
    /// Lumens the lit roads' heads shed on the ground, and what of it
    /// the ground sends up.
    pub street_lumens: f64,
    pub street_up: f64,
    /// Estimated upward lumens allocated to mapped emitters near the roads.
    pub other_up: f64,
    pub lit_ways: usize,
}

/// Gives each tile its grid of the land's light. `ways` are every way
/// drawn, their `lit` set.
pub fn glow(land: &Land, ways: &[Way], jurisdiction: Jurisdiction, tiles: &mut std::collections::BTreeMap<TileId, RoadTile>) -> Totals {
    let mut totals = Totals::default();
    // The street lights' lumens for the report and, for each level,
    // those of the classes too fine for it.
    let levels: Vec<u8> = {
        let mut l: Vec<u8> = tiles.keys().map(|id| id.level).collect();
        l.sort_unstable();
        l.dedup();
        l
    };
    let lit: Vec<(&Way, f64)> = ways.iter().filter(|w| w.lit).filter_map(|way| Some((way, lighting(way.described.class, jurisdiction)?.lumens_per_metre() as f64))).collect();
    let length = |pair: &[(f64, f64)]| {
        let m = metres_per_degree(pair[0].0);
        ((pair[1].1 - pair[0].1) * m[0]).hypot((pair[1].0 - pair[0].0) * m[1])
    };
    for &(way, per_metre) in &lit {
        totals.lit_ways += 1;
        for pair in way.points.windows(2) {
            if tiles.contains_key(&TileId::containing(land.leaf, pair[0].0, pair[0].1)) {
                totals.street_lumens += per_metre * length(pair);
            }
        }
    }
    // Each level's tiles are its own: a level on each thread, its ways
    // added in their order.
    let by_level: Vec<HashMap<TileId, Vec<f32>>> = laps::parallel::map(&levels, |_, &level| {
        let mut streets: HashMap<TileId, Vec<f32>> = HashMap::new();
        for &(way, per_metre) in lit.iter().filter(|(way, _)| level < way.described.min_level) {
            for pair in way.points.windows(2) {
                let m = metres_per_degree(pair[0].0);
                let length = length(pair);
                let id = TileId::containing(level, pair[0].0, pair[0].1);
                let cell = id.size() / GLOW as f64 * m[1];
                let steps = (length / (0.25 * cell)).ceil().max(1.0) as usize;
                for s in 0..steps {
                    let t = (s as f64 + 0.5) / steps as f64;
                    let (lat, lon) = (pair[0].0 + (pair[1].0 - pair[0].0) * t, pair[0].1 + (pair[1].1 - pair[0].1) * t);
                    let (id, n) = cell_of(level, lat, lon);
                    if !tiles.contains_key(&id) {
                        continue;
                    }
                    let lux = per_metre * length / steps as f64 / cell_area(id, lat);
                    streets.entry(id).or_insert_with(|| vec![0.0; GLOW * GLOW])[n] += lux as f32;
                }
            }
        }
        streets
    });
    let streets: HashMap<TileId, Vec<f32>> = by_level.into_iter().flatten().collect();
    totals.street_up = totals.street_lumens * GROUND_REFLECTANCE as f64;
    totals.other_up = land.light.values().flatten().map(|&lm|f64::from(lm)).sum();

    // The other light: exitance at the finest level, then each level
    // above the mean of the four below.
    // On every core, a cell's area worked out once for each row.
    // Both the whole of it and the buildings' share of it.
    let exitance = |weights: &BTreeMap<TileId, Vec<f32>>| -> HashMap<TileId, Vec<f32>> {
        let finest: Vec<(&TileId, &Vec<f32>)> = weights.iter().collect();
        let exitances = laps::parallel::map(&finest, |_, &(id, cells)| {
            let areas: Vec<f64> = (0..GLOW).map(|row| cell_area(*id, id.south() + (row as f64 + 0.5) / GLOW as f64 * id.size())).collect();
            cells.iter().enumerate().map(|(n, w)| (*w as f64 / areas[n / GLOW]) as f32).collect::<Vec<f32>>()
        });
        let mut other: HashMap<TileId, Vec<f32>> = finest.iter().map(|(id, _)| **id).zip(exitances).collect();
        for level in (levels[0]..land.leaf).rev() {
            let mut above: HashMap<TileId, Vec<f32>> = HashMap::new();
            for (id, cells) in other.iter().filter(|(id, _)| id.level == level + 1) {
                let parent = id.ancestor(level);
                let (ox, oy) = ((id.x - 2 * parent.x) as usize * GLOW / 2, (id.y - 2 * parent.y) as usize * GLOW / 2);
                let target = above.entry(parent).or_insert_with(|| vec![0.0; GLOW * GLOW]);
                for (n, v) in cells.iter().enumerate() {
                    let (i, j) = (n % GLOW, n / GLOW);
                    target[(oy + j / 2) * GLOW + ox + i / 2] += v / 4.0;
                }
            }
            other.extend(above);
        }
        other
    };
    let other = exitance(&land.light);
    let of_buildings = exitance(&land.buildings);
    let of_residential = exitance(&land.residential);
    for (id, tile) in tiles.iter_mut() {
        let street = streets.get(id);
        let light = other.get(id);
        let buildings = of_buildings.get(id);
        let residential = of_residential.get(id);
        if street.is_none() && light.is_none() {
            continue;
        }
        let grid: Vec<[u8; 4]> = (0..GLOW * GLOW)
            .map(|n| [glow_byte(street.map_or(0.0, |s| s[n]), 0), glow_byte(light.map_or(0.0, |l| l[n]), 1), glow_byte(buildings.map_or(0.0, |l| l[n]), 2), glow_byte(residential.map_or(0.0, |l| l[n]), 3)])
            .collect();
        if grid.iter().any(|b| *b != [0, 0, 0, 0]) {
            tile.glow = Some(grid);
        }
    }
    totals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homes_are_separate_from_other_emitters() {
        for kind in ["house", "apartments", "yes", "cabin"] {
            assert!(matches!(source(&|key| (key == "building").then_some(kind)), Some(Source::Building(_, true))));
        }
        for kind in ["office", "school", "industrial", "garage"] {
            assert!(matches!(source(&|key| (key == "building").then_some(kind)), Some(Source::Building(_, false))));
        }
        assert_eq!(source(&|key| (key == "amenity").then_some("parking")), Some(Source::Parking));
    }

    #[test]
    fn a_road_only_funds_nearby_emitters() {
        let near = TileId::containing(13, 37.4, -122.1);
        let far = TileId { x: near.x + 12, ..near };
        let fixture = |id: TileId, way_id| {
            let (lat, lon) = (id.south() + id.size() * 0.5, id.west() + id.size() * 0.5);
            let described = road::rules::describe(&|key| (key == "highway").then_some("residential"), Jurisdiction::UsCa)
                .unwrap()
                .unwrap();
            Way {
                id: way_id,
                described,
                nodes: vec![way_id, way_id + 1],
                points: vec![(lat, lon), (lat, lon + 0.001)],
                chain: 0,
                lit: true,
                mapped_lit: Some(true),
                tags: Default::default(),
                route: None,
            }
        };
        let measure = |ways: &[Way]| {
            let grid = BTreeMap::from([(near, vec![10.]), (far, vec![10.])]);
            let mut land = Land {
                leaf: 13,
                light: grid.clone(),
                residential: grid.clone(),
                buildings: grid,
                up: BTreeMap::new(),
            };
            assert!(land.lit(&ways[0]));
            let mut unlit = ways[0].clone();
            unlit.mapped_lit = Some(false);
            assert!(!land.lit(&unlit));
            let rates = land.illuminate(ways, &[], &vec![true; ways.len()], Jurisdiction::UsCa);
            assert_eq!(land.light, land.buildings);
            rates
        };
        let near_way = fixture(near, 1);
        let expected = crate::osm::length(&near_way.points)
            * f64::from(lighting(road::Class::Street, Jurisdiction::UsCa).unwrap().lumens_per_metre())
            * f64::from(GROUND_REFLECTANCE)
            * f64::from(OTHER_TO_STREETS);
        let one = measure(std::slice::from_ref(&near_way));
        assert!((one[&near] * 10. - expected).abs() < 1e-6);
        assert!(!one.contains_key(&far));
        let both = measure(&[near_way, fixture(far, 3)]);
        assert_eq!(one[&near], both[&near]);
        assert!(both[&far] > 0.);
    }

    #[test]
    fn an_outline_has_its_area() {
        let m = metres_per_degree(37.0);
        let square = [(37.0, -122.0), (37.0, -122.0 + 20.0 / m[0]), (37.0 + 10.0 / m[1], -122.0 + 20.0 / m[0]), (37.0 + 10.0 / m[1], -122.0), (37.0, -122.0)];
        let (area, _) = measure(&square);
        assert!((area - 200.0).abs() < 0.5, "{area}");
        assert!(inside(&square, 37.0 + 5.0 / m[1], -122.0 + 10.0 / m[0]));
        assert!(!inside(&square, 37.0 + 15.0 / m[1], -122.0 + 10.0 / m[0]));
    }
}
