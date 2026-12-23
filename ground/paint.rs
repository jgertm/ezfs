//! Works out what covers the ground at every sample of a block of
//! terrain tiles, from what the map says (`map`) and the buildings.
//!
//! The finest level first (`finest`): the ground about each sample is
//! looked at on a lattice `FINE` times as fine as the samples. A place is
//! what the smallest area of the map there says; where that is only how
//! the land is used, or nothing, it is the use's own mix, as far as the
//! buildings about it say it is built up. Streets and the pavements
//! beside them are laid on that. Then each coarser level from the finer
//! (`Levels`), each sample the 1, 2, 1 blend of the 3 by 3 about it, as
//! the heights are (tiler/src/raster.rs): of the mixes, not of places on
//! the scale, so that a district keeps its mean colour at every level.
//!
//! A sample is a pure function of where it is and of the map and the
//! buildings near it: the tiles and the blocks that share it have it
//! alike.

use building::{Building, Kind, look};
use ground_ramp::{Mix, mix_of, place_of, roof, step_of};
use terrain::{GROUND_STEPS, GRID, TileId, metres_per_degree};

use crate::map::{Bounds, COVERS, Cover, Ground, Map, Piece, Point, reach};
use crate::styles::{Region, region_of};

const CELLS: i64 = (GRID - 1) as i64;

/// Places looked at along a sample's side.
const FINE: i64 = 4;

/// How wide the pavement beside a street is with its kerb, m. ESTIMATE:
/// San Francisco's Better Streets Plan (2010), table of sidewalk widths,
/// has 3.7 m as the least recommended on residential streets; towns'
/// newer streets have narrower.
const WALK: f64 = 3.0;

/// How far around a sample the buildings say how built up it is, m: a
/// street and the houses on both sides of it.
const ABOUT: f64 = 45.0;

/// The share of the land about a sample under roofs from which it begins
/// to be built up, and from which it is. A town's homes cover a fifth of
/// it and more (LBNL-51448, table 2), a farm's yard under a twentieth.
const BUILT: [f32; 2] = [0.03, 0.12];

/// How far beyond a block its coarsest sample reaches, in samples of the
/// finest level: the sum of the blends' reach over five levels, 31, and
/// one more.
const EDGE: i64 = 32;

/// Samples to a side of what is worked out at once.
const PIECE: i64 = 256;

/// How much a sample keeps of the one cover drawn for it, against its
/// use's mean, among homes and elsewhere: gardens are about as large as a
/// sample, and a car park or a yard is much the same all over.
const DRAWN: [f32; 2] = [0.35, 0.12];

/// How wide the parts of a town are that are greener than others or less
/// green, in samples.
const QUARTER: i64 = 32;

/// How far beyond a block's edge what is on the ground matters to it,
/// degrees.
pub fn pad(leaf: u8, lat: f64) -> f64 {
    EDGE as f64 * spacing(leaf) + 4.0 * ABOUT / metres_per_degree(lat).1
}

/// Degrees between samples.
fn spacing(level: u8) -> f64 {
    TileId::size_at(level) / CELLS as f64
}

fn smoothstep([from, to]: [f32; 2], v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A building as the ground needs it.
pub struct Plan {
    rings: Vec<Vec<Point>>,
    bounds: Bounds,
    home: bool,
    works: bool,
    /// The share of concrete in a mix as light as its roof.
    light: f32,
}

impl Plan {
    pub fn new(b: &Building) -> Plan {
        let plane = building::shape::Plane::new(b.rings[0][0]);
        let flat: Vec<Vec<[f64; 2]>> = b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
        let area = building::shape::area(&flat);
        let region = look::region_of(look::foot_of(&b.rings, b.base));
        // Closed, as an area's rings are.
        let rings: Vec<Vec<Point>> = b.rings.iter().map(|r| r.iter().chain(r.first()).map(|p| (p[0], p[1])).collect()).collect();
        let bounds = rings.iter().flatten().fold([90f64, 180f64, -90f64, -180f64], |[s, w, n, e], &(lat, lon)| {
            [s.min(lat), w.min(lon), n.max(lat), e.max(lon)]
        });
        Plan {
            rings,
            bounds,
            home: look::house_like(region, b.kind, b.height, area) || matches!(b.kind, Kind::Flats | Kind::Shed),
            works: b.kind == Kind::Industrial,
            light: roof(look::ROOFS[look::of(b, area).1 as usize].color)[3],
        }
    }
}

impl Plan {
    pub fn reaches(&self, within: Bounds) -> bool {
        reach(self.bounds, within)
    }
}

/// A rectangle of samples of a level: `x`, `y` count from 180 degrees
/// west and the south pole.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Window {
    level: u8,
    x: i64,
    y: i64,
    wide: i64,
    high: i64,
}

impl Window {
    fn at(&self, x: i64, y: i64) -> usize {
        ((y - self.y) * self.wide + x - self.x) as usize
    }
    fn cells(&self) -> usize {
        (self.wide * self.high) as usize
    }
    /// The window with `east` and `north` more samples on each side.
    fn wider(&self, east: i64, north: i64) -> Window {
        Window { x: self.x - east, y: self.y - north, wide: self.wide + 2 * east, high: self.high + 2 * north, ..*self }
    }
    fn bounds(&self) -> Bounds {
        let step = spacing(self.level);
        let (lat, lon) = (|y: i64| y as f64 * step - 90.0, |x: i64| x as f64 * step - 180.0);
        [lat(self.y - 1), lon(self.x - 1), lat(self.y + self.high), lon(self.x + self.wide)]
    }
}

/// The fine lattice over a window: place `i` of its row is at the middle
/// of the `i`th `FINE`th of the samples' own squares.
struct Lattice {
    window: Window,
    wide: usize,
    high: usize,
}

impl Lattice {
    fn new(window: Window) -> Lattice {
        Lattice { window, wide: (window.wide * FINE) as usize, high: (window.high * FINE) as usize }
    }

    /// Where a point is on the lattice, in places east and north.
    fn place(&self, (lat, lon): Point) -> (f64, f64) {
        let along = |degrees: f64, first: i64| (degrees / spacing(self.window.level) - first as f64) * FINE as f64 + 0.5 * (FINE - 1) as f64;
        (along(lon + 180.0, self.window.x), along(lat + 90.0, self.window.y))
    }

    /// Calls `paint` with each run of places inside the rings, by the
    /// even-odd rule.
    fn fill(&self, rings: &[Vec<Point>], bounds: Bounds, mut paint: impl FnMut(std::ops::Range<usize>)) {
        let (_, low) = self.place((bounds[0], bounds[1]));
        let (_, high) = self.place((bounds[2], bounds[3]));
        let first = |v: f64, most: usize| v.ceil().clamp(0.0, most as f64) as usize;
        let (from, to) = (first(low, self.high), first(high, self.high));
        let mut rows: Vec<Vec<f64>> = vec![Vec::new(); to.saturating_sub(from)];
        for edge in rings.iter().flat_map(|ring| ring.windows(2)) {
            let ((x0, y0), (x1, y1)) = (self.place(edge[0]), self.place(edge[1]));
            for row in first(y0.min(y1), self.high).max(from)..first(y0.max(y1), self.high).min(to) {
                rows[row - from].push(x0 + (row as f64 - y0) * (x1 - x0) / (y1 - y0));
            }
        }
        for (n, mut crossings) in rows.into_iter().enumerate() {
            crossings.sort_unstable_by(f64::total_cmp);
            for pair in crossings.chunks_exact(2) {
                let (a, b) = (first(pair[0], self.wide), first(pair[1], self.wide));
                if a < b {
                    let row = (from + n) * self.wide;
                    paint(row + a..row + b);
                }
            }
        }
    }

    /// Calls `paint` with each place within `half` metres of a piece of
    /// road.
    fn stroke(&self, road: &Piece, half: f64, mut paint: impl FnMut(usize)) {
        let (north, east) = metres_per_degree(road.ends[0].0);
        let step = spacing(self.window.level) / FINE as f64;
        let (mx, my) = (east * step, north * step);
        let [(ax, ay), (bx, by)] = road.ends.map(|p| self.place(p));
        let reach = |a: f64, b: f64, metres: f64, most: usize| {
            let least = (a.min(b) - half / metres).ceil().clamp(0.0, most as f64) as usize;
            least..((a.max(b) + half / metres).floor() + 1.0).clamp(least as f64, most as f64) as usize
        };
        let (dx, dy) = ((bx - ax) * mx, (by - ay) * my);
        let long = (dx * dx + dy * dy).max(1e-9);
        for y in reach(ay, by, my, self.high) {
            for x in reach(ax, bx, mx, self.wide) {
                let (px, py) = ((x as f64 - ax) * mx, (y as f64 - ay) * my);
                let t = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                let (ox, oy) = (px - t * dx, py - t * dy);
                if ox * ox + oy * oy < half * half {
                    paint(y * self.wide + x);
                }
            }
        }
    }
}

/// The mean of a box of `2 * reach + 1` about each value along a line of
/// `wide`, twice.
fn blur(values: &mut [f32], wide: usize, reach: [usize; 2]) {
    let high = values.len() / wide;
    let mut line = Vec::new();
    for _ in 0..2 {
        for (lines, step, long, reach) in [(high, 1, wide, reach[0]), (wide, wide, high, reach[1])] {
            for n in 0..lines {
                let start = if step == 1 { n * wide } else { n };
                line.clear();
                line.extend((0..long).map(|k| values[start + k * step]));
                let mut sum: f64 = line[..reach.min(long)].iter().map(|&v| v as f64).sum();
                for k in 0..long {
                    if k + reach < long {
                        sum += line[k + reach] as f64;
                    }
                    if k > reach {
                        sum -= line[k - reach - 1] as f64;
                    }
                    values[start + k * step] = (sum / (2 * reach + 1) as f64) as f32;
                }
            }
        }
    }
}

/// The finest level of a window: the ground's mix as a place on the
/// scale, the share under roofs, and how light those are, in bytes.
#[derive(Clone)]
pub struct Finest {
    window: Window,
    samples: Vec<[u8; 3]>,
}

fn chance(x: i64, y: i64, k: u32) -> f32 {
    let h = noise::xxh32(noise::GROUND_COVER.key().0, &[x as u32, y as u32, k]);
    (h >> 8) as f32 / 16_777_216.0
}

/// How green a part of a town is, from 0 to 1, smooth over `QUARTER`.
fn green(x: i64, y: i64) -> f32 {
    let (cx, cy) = (x.div_euclid(QUARTER), y.div_euclid(QUARTER));
    let smooth = |v: i64| smoothstep([0.0, 1.0], v.rem_euclid(QUARTER) as f32 / QUARTER as f32);
    let (u, v) = (smooth(x), smooth(y));
    let row = |dy: i64| chance(cx, cy + dy, 1) * (1.0 - u) + chance(cx + 1, cy + dy, 1) * u;
    row(0) * (1.0 - v) + row(1) * v
}

fn blend(a: Mix, b: Mix, t: f32) -> Mix {
    std::array::from_fn(|n| a[n] + (b[n] - a[n]) * t)
}

const LAND: Mix = [1.0, 0.0, 0.0, 0.0];

/// A sample's own cover among those of a use: one of them, drawn by its
/// share, part of the way from their mean.
fn drawn(mean: Mix, homes: f32, x: i64, y: i64) -> Mix {
    // Trees and lawns go by the quarter: half as many to half as many
    // again, the rest less or more for it.
    let garden = (mean[1] * (0.5 + green(x, y))).min(1.0);
    let rest = (1.0 - garden) / (1.0 - mean[1]).max(1e-6);
    let mean: Mix = std::array::from_fn(|n| if n == 1 { garden } else { mean[n] * rest });
    // The land's own share is the same everywhere. A patch of it on
    // asphalt would have a garden's ring about it, which lies between
    // the two on the scale.
    let people = 1.0 - mean[0];
    if people <= 0.0 {
        return mean;
    }
    let c = chance(x, y, 0) * people;
    let mut below = 0.0;
    let one = (1..3)
        .find(|&n| {
            below += mean[n];
            c < below
        })
        .unwrap_or(3);
    let keep = DRAWN[1] + (DRAWN[0] - DRAWN[1]) * homes;
    let mut drawn = mean.map(|share| share * (1.0 - keep));
    drawn[0] = mean[0];
    drawn[one] += people * keep;
    drawn
}

/// The covers areas have whatever is about them. ESTIMATE: a lawn's worn
/// and bare part, a car park's trees and kerbs.
fn fixed(cover: Cover) -> Option<Mix> {
    match cover {
        Cover::Land => Some(LAND),
        Cover::Lawn => Some([0.1, 0.9, 0.0, 0.0]),
        Cover::Park => Some([0.5, 0.5, 0.0, 0.0]),
        Cover::Parking => Some([0.0, 0.08, 0.85, 0.07]),
        Cover::Plaza => Some([0.0, 0.08, 0.22, 0.7]),
        Cover::Unsaid | Cover::Homes | Cover::Shops | Cover::Works | Cover::Campus => None,
    }
}

/// How built up an area says it is, at the least.
fn said(cover: Cover) -> f32 {
    match cover {
        // Homes' areas hold whole hillsides beside the houses.
        Cover::Homes => 0.3,
        Cover::Shops | Cover::Works | Cover::Campus => 0.9,
        _ => 0.0,
    }
}

const STREET: u8 = 1;
const WALKED: u8 = 2;

/// Everything about a block that its ground is painted from.
pub struct Sources<'a> {
    areas: &'a [Ground],
    /// Each with its box, the pavements beside it in it.
    roads: Vec<(Bounds, &'a Piece)>,
    plans: &'a [Plan],
    styles: &'a [Region],
}

impl<'a> Sources<'a> {
    pub fn new(map: &'a Map, plans: &'a [Plan], styles: &'a [Region]) -> Sources<'a> {
        let roads = map.roads.iter().map(|road| (road.bounds(WALK), road)).collect();
        Sources { areas: &map.areas, roads, plans, styles }
    }
}

/// Part of the finest level, from what of the sources reaches it.
fn piece(window: Window, sources: &Sources) -> Option<Vec<[u8; 3]>> {
    let step = spacing(window.level);
    // Of the whole square, though a block's edge cuts it short: a sample
    // of two blocks is worked out alike in both.
    let lat = (window.y + PIECE / 2) as f64 * step - 90.0;
    let (north, east) = metres_per_degree(lat);
    // Two boxes of a third of the way each fall off over `ABOUT`.
    let boxes = [east, north].map(|metres| ((ABOUT / 2.0 / (metres * step)).round() as usize).clamp(1, PIECE as usize));
    let lattice = Lattice::new(window.wider(2 * boxes[0] as i64, 2 * boxes[1] as i64));
    let within = lattice.window.bounds();
    let mut areas: Vec<&Ground> = sources.areas.iter().filter(|a| reach(a.bounds, within)).collect();
    let roads: Vec<&Piece> = sources.roads.iter().filter(|(bounds, _)| reach(*bounds, within)).map(|r| r.1).collect();
    let plans: Vec<&Plan> = sources.plans.iter().filter(|p| reach(p.bounds, within)).collect();
    if areas.iter().all(|a| a.cover == Cover::Land) && plans.is_empty() {
        return None;
    }

    let places = lattice.wide * lattice.high;
    // A smaller area lies on a larger. Two of a size, by their corners:
    // the same in every piece.
    areas.sort_by(|a, b| b.size.total_cmp(&a.size).then_with(|| (a.cover as u8).cmp(&(b.cover as u8))));
    let mut cover = vec![Cover::Unsaid; places];
    for area in areas {
        lattice.fill(&area.rings, area.bounds, |run| cover[run].fill(area.cover));
    }
    let mut street = vec![0u8; places];
    for road in roads.iter().filter(|r| r.walks) {
        lattice.stroke(road, road.half + WALK, |n| street[n] = WALKED);
    }
    for road in &roads {
        lattice.stroke(road, road.half, |n| street[n] = STREET);
    }
    // A roof's lightness and one, or 0 where there is none.
    let mut roofs = vec![0u8; places];
    let wide = lattice.window.wide as usize;
    let mut covered = [0, 1, 2].map(|_| vec![0f32; lattice.window.cells()]);
    let each = 1.0 / (FINE * FINE) as f32;
    for plan in &plans {
        let light = 1 + (plan.light * 254.0).round() as u8;
        lattice.fill(&plan.rings, plan.bounds, |run| {
            for n in run {
                let sample = n / lattice.wide / FINE as usize * wide + n % lattice.wide / FINE as usize;
                if roofs[n] == 0 {
                    covered[0][sample] += each;
                    covered[1][sample] += if plan.home { each } else { 0.0 };
                    covered[2][sample] += if plan.works { each } else { 0.0 };
                }
                roofs[n] = light;
            }
        });
    }
    covered.iter_mut().for_each(|share| blur(share, wide, boxes));

    let mut out = Vec::with_capacity(window.cells());
    for y in window.y..window.y + window.high {
        for x in window.x..window.x + window.wide {
            let sample = lattice.window.at(x, y);
            let [all, homes, works] = [0, 1, 2].map(|n| covered[n][sample]);
            let built = smoothstep(BUILT, all);
            let region = region_of(sources.styles, y as f64 * step - 90.0, x as f64 * step - 180.0);
            // Among buildings alone, their uses by what they cover.
            let share = |part: f32| if all > 0.0 { (part / all).clamp(0.0, 1.0) } else { 0.0 };
            let (homes, works) = (share(homes), share(works));
            let among: Mix = std::array::from_fn(|n| {
                region.homes[n] * homes + region.works[n] * works + region.shops[n] * (1.0 - homes - works).max(0.0)
            });
            let among = drawn(among, homes, x, y);
            let of_use = |cover: Cover| match cover {
                Cover::Homes => drawn(region.homes, 1.0, x, y),
                Cover::Shops => drawn(region.shops, 0.0, x, y),
                Cover::Works => drawn(region.works, 0.0, x, y),
                Cover::Campus => drawn(region.campus, 1.0, x, y),
                _ => among,
            };
            let mut ground = [0f32; 4];
            let (mut open, mut roofed, mut light) = (0u32, 0u32, 0u32);
            let mut held: [Option<(Mix, f32)>; COVERS.len()] = [None; COVERS.len()];
            let first = ((y - lattice.window.y) * FINE) as usize * lattice.wide + ((x - lattice.window.x) * FINE) as usize;
            for n in (0..FINE as usize).flat_map(|j| (0..FINE as usize).map(move |i| (i, j))).map(|(i, j)| first + j * lattice.wide + i) {
                if roofs[n] > 0 {
                    roofed += 1;
                    light += roofs[n] as u32 - 1;
                    continue;
                }
                open += 1;
                let of = cover[n];
                let (mix, town) = *held[of as usize].get_or_insert_with(|| match fixed(of) {
                    Some(mix) => (mix, if of == Cover::Land { 0.0 } else { built.max(0.5) }),
                    None => {
                        let town = built.max(said(of));
                        (blend(LAND, of_use(of), town), town)
                    }
                });
                // A street out of town is the roads' own to draw.
                let mix = match street[n] {
                    STREET => blend(mix, [0.0, 0.0, 1.0, 0.0], town),
                    WALKED => blend(mix, [0.0, 0.2, 0.15, 0.65], town),
                    _ => mix,
                };
                (0..4).for_each(|c| ground[c] += mix[c]);
            }
            let ground = if open > 0 { ground.map(|v| v / open as f32) } else { blend(LAND, among, built) };
            out.push([
                (place_of(ground) * 255.0).round() as u8,
                (roofed * 255 / (FINE * FINE) as u32) as u8,
                if roofed > 0 { (light / roofed) as u8 } else { 0 },
            ]);
        }
    }
    Some(out)
}

/// The finest level of a block, `EDGE` samples more on each side.
pub fn finest(block: TileId, leaf: u8, sources: &Sources) -> Finest {
    let side = CELLS << (leaf - block.level);
    let window = Window { level: leaf, x: block.x as i64 * side, y: block.y as i64 * side, wide: side + 1, high: side + 1 }.wider(EDGE, EDGE);
    let pieces: Vec<Window> = (0..window.high)
        .step_by(PIECE as usize)
        .flat_map(|j| (0..window.wide).step_by(PIECE as usize).map(move |i| (i, j)))
        .map(|(i, j)| Window { x: window.x + i, y: window.y + j, wide: PIECE.min(window.wide - i), high: PIECE.min(window.high - j), ..window })
        .collect();
    let painted = laps::parallel::map_singly(&pieces, |_, &of| piece(of, sources));
    laps::lap("ground: the finest level");
    let mut samples = vec![[0u8; 3]; window.cells()];
    for (of, painted) in pieces.iter().zip(painted) {
        for (n, row) in painted.iter().flat_map(|p| p.chunks_exact(of.wide as usize)).enumerate() {
            let at = window.at(of.x, of.y + n as i64);
            samples[at..at + row.len()].copy_from_slice(row);
        }
    }
    Finest { window, samples }
}

/// A sample of a level in full: the ground's mix times the share of it,
/// the share under roofs, and that times the concrete in the roofs.
type Full = [f32; 6];

fn full([place, roofed, light]: [u8; 3]) -> Full {
    let mix = mix_of(place as f32 / 255.0);
    let roofed = roofed as f32 / 255.0;
    [mix[0], mix[1], mix[2], mix[3], roofed, roofed * light as f32 / 254.0]
}

/// How much of the roofs counts as ground at a level: none where the
/// buildings themselves are drawn, all where they no longer are. Tiles
/// two levels above a set's finest are drawn from some 5 km away on.
fn roofs_at(level: u8, leaf: u8) -> f32 {
    match leaf.saturating_sub(level) {
        0 | 1 => 0.0,
        2 => 0.5,
        _ => 1.0,
    }
}

/// A level of a block in the steps its tiles hold.
pub struct Level {
    window: Window,
    steps: Vec<u8>,
}

impl Level {
    fn new(window: Window, leaf: u8, at: impl Fn(usize) -> Full + Sync) -> Level {
        let share = roofs_at(window.level, leaf);
        let rows: Vec<usize> = (0..window.high as usize).collect();
        let steps = laps::parallel::map(&rows, |_, &j| {
            (0..window.wide as usize)
                .map(|i| {
                    let [land, garden, asphalt, concrete, roofed, light] = at(j * window.wide as usize + i);
                    let ground = [land, garden, asphalt, concrete];
                    let light = if roofed > 0.0 { light / roofed } else { 0.0 };
                    step_of(blend(ground, [0.0, 0.0, 1.0 - light, light], roofed * share))
                })
                .collect::<Vec<u8>>()
        });
        Level { window, steps: steps.concat() }
    }

    pub fn holds(&self, level: u8) -> bool {
        self.window.level == level
    }

    /// The covers of a tile of the level or finer, those between
    /// samples blended from the four about them.
    pub fn tile(&self, id: TileId) -> Vec<u8> {
        let finer = (id.level - self.window.level) as u32;
        let (x0, y0) = (id.x as i64 * CELLS, id.y as i64 * CELLS);
        let one = 1i64 << finer;
        (0..GRID * GRID)
            .map(|n| {
                let (x, y) = (x0 + (n % GRID) as i64, y0 + (n / GRID) as i64);
                let (cx, cy) = (x.div_euclid(one), y.div_euclid(one));
                let (u, v) = (x.rem_euclid(one), y.rem_euclid(one));
                if u == 0 && v == 0 {
                    return self.steps[self.window.at(cx, cy)];
                }
                let at = |dx: i64, dy: i64| self.steps[self.window.at(cx + dx, cy + dy)] as i64;
                let sum = (at(0, 0) * (one - u) + at(1, 0) * u) * (one - v) + (at(0, 1) * (one - u) + at(1, 1) * u) * v;
                ((sum + one * one / 2) / (one * one)).min(GROUND_STEPS as i64) as u8
            })
            .collect()
    }
}

/// Every level of a block, the finest first, down to the block's own.
pub fn levels(finest: Finest, block: TileId) -> Vec<Level> {
    let leaf = finest.window.level;
    let mut made = vec![Level::new(finest.window, leaf, |n| full(finest.samples[n]))];
    let mut finer: Option<(Window, Vec<Full>)> = None;
    for level in (block.level..leaf).rev() {
        let from = finer.as_ref().map_or(finest.window, |f| f.0);
        // The samples whose nine finer ones are all there.
        let first = |v: i64| (v + 1).div_euclid(2) + (v.rem_euclid(2) == 0) as i64;
        let last = |v: i64| (v - 2).div_euclid(2);
        let (x, y) = (first(from.x), first(from.y));
        let window = Window { level, x, y, wide: last(from.x + from.wide) - x + 1, high: last(from.y + from.high) - y + 1 };
        let get = |n: usize| finer.as_ref().map_or_else(|| full(finest.samples[n]), |f| f.1[n]);
        let rows: Vec<i64> = (window.y..window.y + window.high).collect();
        let blended = laps::parallel::map(&rows, |_, &y| {
            (window.x..window.x + window.wide)
                .map(|x| {
                    let mut sum = [0f32; 6];
                    for (dy, wy) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                        for (dx, wx) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                            let finer = get(from.at(2 * x + dx, 2 * y + dy));
                            (0..6).for_each(|c| sum[c] += finer[c] * wx * wy / 16.0);
                        }
                    }
                    sum
                })
                .collect::<Vec<Full>>()
        })
        .concat();
        made.push(Level::new(window, leaf, |n| blended[n]));
        finer = Some((window, blended));
    }
    laps::lap("ground: the levels above");
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAF: u8 = 13;

    fn ring(south: f64, west: f64, north: f64, east: f64) -> Vec<Point> {
        vec![(south, west), (south, east), (north, east), (north, west), (south, west)]
    }

    fn area(cover: Cover, [s, w, n, e]: Bounds) -> Map {
        let mut map = Map::decode(&[0u8; 8]).unwrap();
        map.areas.push(Ground { cover, rings: vec![ring(s, w, n, e)], bounds: [s, w, n, e], size: (n - s) * (e - w) });
        map
    }

    fn styles() -> Vec<Region> {
        crate::styles::parse(include_str!("../assets/ground/styles.json")).unwrap()
    }

    /// A small block, four levels above the finest.
    fn block(x: u32, y: u32) -> TileId {
        TileId { level: LEAF - 2, x, y }
    }

    #[test]
    fn a_car_park_is_asphalt_and_the_land_about_it_is_left() {
        let block = block(655, 1450);
        let (s, w, d) = (block.south(), block.west(), block.size());
        let map = area(Cover::Parking, [s + 0.4 * d, w + 0.4 * d, s + 0.6 * d, w + 0.6 * d]);
        let styles = styles();
        let made = levels(finest(block, LEAF, &Sources::new(&map, &[], &styles)), block);
        assert_eq!(made.iter().map(|l| l.window.level).collect::<Vec<_>>(), [13, 12, 11]);
        for level in &made {
            let step = |lat: f64, lon: f64| {
                let id = TileId::containing(level.window.level, lat, lon);
                let at = |v: f64, from: f64| ((v - from) / spacing(id.level)).round() as usize;
                level.tile(id)[at(lat, id.south()) * GRID + at(lon, id.west())]
            };
            let middle = step(s + 0.5 * d, w + 0.5 * d) as f32 / GROUND_STEPS as f32 * 3.0;
            assert!((1.8..2.2).contains(&middle), "level {}: {middle}", level.window.level);
            assert_eq!(step(s + 0.2 * d, w + 0.5 * d), 0);
        }
    }

    #[test]
    fn blocks_that_meet_agree_on_the_samples_they_share() {
        let (one, two) = (block(655, 1450), block(656, 1450));
        let (s, w, d) = (one.south(), one.west(), one.size());
        // Homes over the edge between them, with a street through.
        let mut map = area(Cover::Homes, [s + 0.1 * d, w + 0.5 * d, s + 0.8 * d, w + 1.5 * d]);
        map.roads.push(Piece { half: 6.0, walks: true, ends: [(s + 0.2 * d, w + 0.9 * d), (s + 0.7 * d, w + 1.2 * d)] });
        let styles = styles();
        let [a, b] = [one, two].map(|of| levels(finest(of, LEAF, &Sources::new(&map, &[], &styles)), of));
        let mut covered = 0;
        for (a, b) in a.iter().zip(&b) {
            let level = a.window.level;
            let tiles = 1u32 << (level - one.level);
            for n in 0..tiles {
                let y = one.y * tiles + n;
                let west = a.tile(TileId { level, x: two.x * tiles - 1, y });
                let east = b.tile(TileId { level, x: two.x * tiles, y });
                for j in 0..GRID {
                    assert_eq!(west[j * GRID + GRID - 1], east[j * GRID], "level {level}, row {j}");
                    covered += (east[j * GRID] > 0) as usize;
                }
            }
        }
        assert!(covered > 500, "{covered}");
    }

    #[test]
    fn a_blur_keeps_the_sum() {
        let mut values = vec![0f32; 41 * 31];
        values[15 * 41 + 20] = 1.0;
        blur(&mut values, 41, [4, 3]);
        assert!((values.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        assert!(values[15 * 41 + 20] > values[15 * 41 + 24] && values[15 * 41 + 29] == 0.0);
    }

    #[test]
    fn covers_are_drawn_by_their_shares() {
        let mean = [0.25, 0.48, 0.13, 0.14];
        let n = 512;
        let sum = (0..n * n).map(|k| drawn(mean, 1.0, k % n, k / n)).fold([0f32; 4], |a, b| std::array::from_fn(|c| a[c] + b[c]));
        for c in 0..4 {
            let share = sum[c] / (n * n) as f32;
            assert!((share - mean[c]).abs() < 0.03, "{c}: {share}");
        }
    }
}
