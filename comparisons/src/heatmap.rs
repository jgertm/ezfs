//! A heat map in a report: how fast the Steam Deck draws each cell of the
//! region (time_cells.rs), of main and of the change, and where it changed.
//!
//! Below the region are the spots, views that no cell has, whose numbers are
//! on the map where they look from; and the aircraft, each alone against the sky, from the
//! chase camera and from the cockpit.
//!
//! The colour is the time of a frame, which goes with the work; what is
//! written is the frame rate. Both maps have one scale.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::{Value, json};

use crate::{Amount, Outcome, escape, section, selector};

/// How a name of a heat map ends.
pub const NAME: &str = ".heatmap.json";

/// The part by which the times of two maps may differ and be the same:
/// the mean of all cells, and one cell alone (README.md, "The frame rates
/// of the region").
const MEAN: f64 = 0.01;
const CELL: f64 = 0.15;

/// The ways to look at two maps, by the values that report.css knows.
const MODES: [(&str, &str); 4] = [("change", "Difference"), ("side", "Side by side"), ("slider", "Slider"), ("blink", "Blink")];

/// The time of a frame, one hue from light to dark, and its change, blue
/// for faster, grey for none, red for slower: those of //costmap.
const HEAT: [[u8; 3]; 7] = [[0xfd, 0xea, 0xdf], [0xfb, 0xc9, 0xa8], [0xf7, 0xa2, 0x71], [0xf4, 0x72, 0x30], [0xd4, 0x56, 0x1a], [0xa8, 0x40, 0x0f], [0x6f, 0x28, 0x07]];
const CHANGE: [[u8; 3]; 3] = [[0x1b, 0x64, 0xbe], [0xef, 0xef, 0xef], [0xdc, 0x3c, 0x3d]];

/// The least change that has the full colour: noise alone stays pale.
const FULL: f64 = 0.2;

/// The width of a map, and the most cells and towns that are named.
const WIDE: f64 = 1000.0;
const ROWS: usize = 12;
const TOWNS: usize = 30;

/// The most passes that the pointer names, and the least time of one, ms.
const PASSES: usize = 3;
const PASS: f64 = 0.1;

struct Cell {
    /// Frame, GPU and the simulator's thread, ms.
    frame: f64,
    gpu: f64,
    cpu: f64,
    /// The GPU's time in each pass, ms, in the order they run.
    passes: Vec<(String, f64)>,
    query: String,
    /// `1` where there is water, in rows from the north.
    water: Vec<u8>,
    /// Main, if one build timed both in turn.
    main: Option<Box<Cell>>,
}

impl Cell {
    fn read(v: &Value) -> Option<Cell> {
        let n = |key: &str| v[key].as_f64();
        Some(Cell {
            frame: n("frame_ms").filter(|ms| *ms > 0.0)?,
            gpu: n("gpu_ms").unwrap_or(f64::NAN),
            cpu: n("cpu_ms")?,
            passes: v["passes"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.into(), p[1].as_f64()?))).collect(),
            query: v["query"].as_str().unwrap_or("").into(),
            water: v["water"].as_str().unwrap_or("").into(),
            main: Cell::read(&v["main"]).map(Box::new),
        })
    }

    /// The cell of main, which a build of the change timed: they had the same
    /// clocks.
    fn of_main(&self) -> Option<Cell> {
        let main = self.main.as_ref()?;
        Some(Cell { frame: main.frame, gpu: main.gpu, cpu: main.cpu, passes: main.passes.clone(), query: self.query.clone(), water: self.water.clone(), main: None })
    }
}

/// A cell by its western tile: level, x from 180 W and y from 90 S, in the
/// terrain's quadtree.
type Tile = (u32, u32, u32);

/// What a box below the region has.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Look {
    /// A place, by its name.
    Spot(String),
    /// An aircraft's id, and the camera that sees it.
    Aircraft(String, String),
}

impl Look {
    fn read(v: &Value) -> Option<Look> {
        let text = |key: &str| Some(v[key].as_str()?.to_string());
        text("spot").map(Look::Spot).or_else(|| Some(Look::Aircraft(text("aircraft")?, text("camera")?)))
    }

    fn name(&self) -> String {
        match self {
            Look::Spot(name) => name.clone(),
            Look::Aircraft(id, camera) => format!("{id} {camera}"),
        }
    }

    /// The name where nothing near it says what it is.
    fn title(&self) -> String {
        match self {
            Look::Spot(name) => name.clone(),
            Look::Aircraft(id, camera) => format!("{id} alone, {camera}"),
        }
    }
}

struct Map {
    gpu: String,
    looks: BTreeMap<Look, Cell>,
    /// None if the change can make no place slower (ci.py).
    cells: BTreeMap<Tile, Cell>,
    /// Of how many cells one is timed.
    every: u64,
    roads: Vec<Vec<[f64; 2]>>,
    /// The largest first: name, latitude, longitude.
    towns: Vec<(String, f64, f64)>,
}

impl Map {
    fn read(file: &[u8]) -> Result<Map, String> {
        let file: Value = serde_json::from_slice(file).map_err(|e| e.to_string())?;
        let tile = |v: &Value| {
            let at = |k: usize| v["tile"][k].as_u64().and_then(|n| u32::try_from(n).ok());
            Some(((at(0)?, at(1)?, at(2)?), Cell::read(v)?))
        };
        let look = |v: &Value| Some((Look::read(v)?, Cell::read(v)?));
        let cells: BTreeMap<Tile, Cell> = file["cells"].as_array().into_iter().flatten().map(|v| tile(v).ok_or_else(|| format!("not a cell: {v}"))).collect::<Result<_, _>>()?;
        let looks: BTreeMap<Look, Cell> = ["spots", "aircraft"].iter().flat_map(|key| file[*key].as_array()).flatten().map(|v| look(v).ok_or_else(|| format!("not a spot or an aircraft: {v}"))).collect::<Result<_, _>>()?;
        if cells.is_empty() && looks.is_empty() {
            return Err("a heat map without cells".into());
        }
        let point = |p: &Value| Some([p[0].as_f64()?, p[1].as_f64()?]);
        Ok(Map {
            gpu: file["gpu"].as_str().unwrap_or("").into(),
            cells,
            looks,
            every: file["every"].as_u64().unwrap_or(1),
            roads: file["roads"].as_array().into_iter().flatten().map(|road| road.as_array().into_iter().flatten().filter_map(point).collect()).collect(),
            towns: file["towns"].as_array().into_iter().flatten().filter_map(|t| Some((t[0].as_str()?.into(), t[1].as_f64()?, t[2].as_f64()?))).collect(),
        })
    }

    /// The number and name of a look, for its box: the spots have numbers.
    fn label(&self, look: &Look) -> String {
        match self.looks.keys().position(|l| l == look) {
            Some(n) if matches!(look, Look::Spot(_)) => format!("{} {}", n + 1, look.name()),
            _ => look.name(),
        }
    }

    /// The time of a frame at a quantile of the cells, ms.
    fn frame(&self, at: f64) -> f64 {
        crate::flight::quantile(&self.cells.values().map(|c| c.frame).collect::<Vec<_>>(), at)
    }

    fn mean(&self) -> f64 {
        self.cells.values().map(|c| c.frame).sum::<f64>() / self.cells.len() as f64
    }

    /// The GPU's time in each pass, the mean of all cells, ms.
    fn passes(&self) -> Vec<(&str, f64)> {
        let mut passes: Vec<(&str, f64)> = Vec::new();
        for (name, ms) in self.cells.values().flat_map(|c| &c.passes) {
            let part = ms / self.cells.len() as f64;
            match passes.iter_mut().find(|(other, _)| other == name) {
                Some((_, sum)) => *sum += part,
                None => passes.push((name, part)),
            }
        }
        passes
    }

    /// The nearest of the larger towns to a place.
    fn near(&self, (lat, lon): (f64, f64)) -> String {
        const POINTS: [&str; 8] = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"];
        let km = |t: &&(String, f64, f64)| ((lat - t.1) * 111.32, (lon - t.2) * 111.32 * lat.to_radians().cos());
        let far = |t: &&(String, f64, f64)| km(t).0.hypot(km(t).1);
        let Some(town) = self.towns.iter().take(4 * TOWNS).min_by(|a, b| far(a).total_cmp(&far(b))) else { return format!("{lat:.2}, {lon:.2}") };
        let (north, east) = km(&town);
        match north.hypot(east) {
            near if near < 3.0 => town.0.clone(),
            away => format!("{away:.0} km {} of {}", POINTS[((east.atan2(north).to_degrees() + 382.5) / 45.0) as usize % 8], town.0),
        }
    }
}

/// The box of a cell, degrees: south, west, and its height. It is twice as
/// wide.
fn place((level, x, y): Tile) -> (f64, f64, f64) {
    let side = 180.0 / f64::from(1u32 << level);
    (f64::from(y) * side - 90.0, f64::from(x) * side - 180.0, side)
}

fn middle(tile: Tile) -> (f64, f64) {
    let (south, west, side) = place(tile);
    (south + side / 2.0, west + side)
}

/// Where the maps are on the page.
struct Frame {
    north: f64,
    west: f64,
    /// Pixels in a degree of longitude and of latitude.
    x: f64,
    y: f64,
    high: f64,
}

impl Frame {
    fn new(maps: &[&Map]) -> Frame {
        let tiles = || maps.iter().flat_map(|m| m.cells.keys()).map(|t| place(*t));
        if tiles().next().is_none() {
            return Frame { north: 0.0, west: 0.0, x: 0.0, y: 0.0, high: 0.0 };
        }
        let least = |of: &dyn Fn((f64, f64, f64)) -> f64| tiles().map(of).fold(f64::INFINITY, f64::min);
        let (south, west) = (least(&|t| t.0), least(&|t| t.1));
        let (north, east) = (-least(&|t| -t.0 - t.2), -least(&|t| -t.1 - 2.0 * t.2));
        let x = WIDE / (east - west);
        let y = x / ((south + north) / 2.0).to_radians().cos();
        Frame { north, west, x, y, high: (north - south) * y }
    }

    fn at(&self, lat: f64, lon: f64) -> (f64, f64) {
        ((lon - self.west) * self.x, (self.north - lat) * self.y)
    }
}

fn ramp(colors: &[[u8; 3]], at: f64) -> String {
    let at = at.clamp(0.0, 1.0) * (colors.len() - 1) as f64;
    let n = (at as usize).min(colors.len() - 2);
    let mix = |k: usize| (f64::from(colors[n][k]) + (f64::from(colors[n + 1][k]) - f64::from(colors[n][k])) * (at - n as f64)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", mix(0), mix(1), mix(2))
}

/// Where a view looks from, and its heading, degrees: the last of each in its
/// address, as the simulator reads it.
fn from(query: &str) -> Option<(f64, f64, f64)> {
    let last = |key: &str| query.split(['?', '&']).filter_map(|pair| pair.strip_prefix(key)?.strip_prefix('=')).next_back()?.parse().ok();
    Some((last("lat")?, last("lon")?, last("heading")?))
}

/// The numbers of the spots, each in a circle with a tip to its heading.
fn spots(map: &Map, frame: &Frame) -> String {
    let at = |(n, (look, cell)): (usize, (&Look, &Cell))| {
        let ((lat, lon, heading), Look::Spot(_)) = (from(&cell.query)?, look) else { return None };
        let (x, y) = frame.at(lat, lon);
        Some(format!(r#"<g class="spot" transform="translate({x:.1} {y:.1})"><path d="M-5 -6L0 -14L5 -6" transform="rotate({heading})"/><circle r="8"/><text y="4">{}</text></g>"#, n + 1))
    };
    map.looks.iter().enumerate().filter_map(at).collect()
}

/// The shores, motorways and towns, which are over the colours of each map.
fn ground(map: &Map, frame: &Frame) -> String {
    if map.cells.is_empty() {
        return String::new();
    }
    let mut shore = String::new();
    for (&tile, cell) in &map.cells {
        let n = (cell.water.len() / 2).isqrt();
        let (south, west, side) = place(tile);
        let (left, top) = frame.at(south + side, west);
        let step = (side * frame.x / n as f64, side * frame.y / n as f64);
        let sample = |row: usize, column: usize| cell.water[row * 2 * n + column];
        // A point unlike all those beside it is a pond, which is no landmark:
        // it takes their value.
        let wet = |row: usize, column: usize| {
            let beside = [(row.wrapping_sub(1), column), (row + 1, column), (row, column.wrapping_sub(1)), (row, column + 1)];
            let alone = beside.iter().filter(|(r, c)| *r < n && *c < 2 * n).all(|(r, c)| sample(*r, *c) != sample(row, column));
            (sample(row, column) == b'1') != alone
        };
        // The shore is where a point and the next one differ. Those of two
        // cells are not compared: the gap is less than the line is wide.
        for (row, column) in (0..2 * n * n).map(|k| (k / (2 * n), k % (2 * n))) {
            let (x, y) = (left + column as f64 * step.0, top + row as f64 * step.1);
            if column + 1 < 2 * n && wet(row, column) != wet(row, column + 1) {
                let _ = write!(shore, "M{:.1} {y:.1}v{:.1}", x + step.0, step.1);
            }
            if row + 1 < n && wet(row, column) != wet(row + 1, column) {
                let _ = write!(shore, "M{x:.1} {:.1}h{:.1}", y + step.1, step.0);
            }
        }
    }
    let mut roads = String::new();
    for road in &map.roads {
        for (n, p) in road.iter().enumerate() {
            let (x, y) = frame.at(p[0], p[1]);
            let _ = write!(roads, "{}{x:.1} {y:.1}", if n == 0 { 'M' } else { 'L' });
        }
    }
    let marks: Vec<(f64, f64)> = map.looks.iter().filter(|(look, _)| matches!(look, Look::Spot(_))).filter_map(|(_, cell)| from(&cell.query)).map(|(lat, lon, _)| frame.at(lat, lon)).collect();
    // A name that would be over a larger town's is left out.
    let mut taken: Vec<(f64, f64, f64)> = Vec::new();
    let mut towns = String::new();
    for (name, lat, lon) in &map.towns {
        let ((x, y), wide) = (frame.at(*lat, *lon), 7.0 * name.chars().count() as f64 + 10.0);
        let inside = x > 4.0 && x + wide < WIDE && y > 12.0 && y < frame.high - 4.0;
        if taken.len() == TOWNS || !inside || taken.iter().any(|(tx, ty, tw)| (y - ty).abs() < 16.0 && x < tx + tw && *tx < x + wide) {
            continue;
        }
        // The number of a spot takes the place to the right.
        let (class, at) = if marks.iter().any(|(sx, sy)| (sy - y).abs() < 10.0 && (x - 4.0..x + 20.0).contains(sx)) { (r#" class="left""#, x - 5.0) } else { ("", x + 5.0) };
        let _ = write!(towns, r#"<circle cx="{x:.1}" cy="{y:.1}" r="2.5"/><text{class} x="{at:.1}" y="{:.1}">{}</text>"#, y + 4.0, escape(name));
        taken.push((x, y, wide));
    }
    format!(r#"<path class="road" d="{roads}"/><path class="shore" d="{shore}"/>{towns}{}"#, spots(map, frame))
}

/// The boxes in a row of the drawing, and how high and far apart the
/// boxes are, pixels.
const ACROSS: usize = 6;
const BOX: f64 = 52.0;
const GAP: f64 = 6.0;

/// A box: its name, its colour, what it says under the pointer, and what is
/// written in it.
type Boxed = (String, String, String, String);

/// The boxes of the looks, below the region at `top`. The aircraft start a
/// row. And how much higher they make the drawing.
fn boxes(top: f64, [spots, aircraft]: &[Vec<Boxed>; 2]) -> (String, f64) {
    let wide = (WIDE + GAP) / ACROSS as f64;
    let rows = spots.len().div_ceil(ACROSS);
    let boxes = spots
        .iter()
        .enumerate()
        .chain(aircraft.iter().enumerate().map(|(n, one)| (rows * ACROSS + n, one)))
        .map(|(n, (name, color, says, written))| {
            let (x, y) = ((n % ACROSS) as f64 * wide, top + GAP + (n / ACROSS) as f64 * (BOX + GAP));
            format!(
                r#"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{BOX}" fill="{color}" data-says="{}"/><g class="box"><text x="{:.1}" y="{:.1}">{}</text><text x="{2:.1}" y="{:.1}">{written}</text></g>"#,
                wide - GAP,
                escape(says),
                x + 8.0,
                y + 21.0,
                escape(name),
                y + 40.0,
            )
        })
        .collect();
    (boxes, (rows + aircraft.len().div_ceil(ACROSS)) as f64 * (BOX + GAP))
}

/// A map: the colour of each cell, and what it says under the pointer.
fn draw(frame: &Frame, ground: &str, name: &str, cells: impl Iterator<Item = (Tile, String, String)>, looks: &[Vec<Boxed>; 2]) -> String {
    let cells: String = cells
        .map(|(tile, color, says)| {
            let (south, west, side) = place(tile);
            let (x, y) = frame.at(south + side, west);
            format!(r#"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" fill="{color}" data-says="{}"/>"#, 2.0 * side * frame.x, side * frame.y, escape(&says))
        })
        .collect();
    let (boxes, more) = boxes(frame.high, looks);
    format!(r#"<svg viewBox="0 0 {WIDE} {:.0}" role="img" aria-label="{name}">{cells}<g>{ground}</g>{boxes}</svg>"#, frame.high + more)
}

fn fps(ms: f64) -> f64 {
    1000.0 / ms
}

fn signed(part: f64) -> String {
    format!("{:+.1} %", part * 100.0)
}

/// The change of the frame rate.
fn faster(a: f64, b: f64) -> f64 {
    a / b - 1.0
}

/// A scale of colours with what its ends and its middle say.
fn legend(class: &str, colors: &[[u8; 3]], says: [String; 3]) -> String {
    let stops: Vec<String> = colors.iter().map(|c| ramp(&[*c, *c], 0.0)).collect();
    let says: String = says.iter().map(|s| format!("<span>{s}</span>")).collect();
    format!(r#"<div class="scale {class}"><i style="background: linear-gradient(to right, {})"></i>{says}</div>"#, stops.join(", "))
}

fn what(cell: &Cell) -> String {
    let mut passes: Vec<_> = cell.passes.iter().collect();
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let most: String = passes.iter().take(PASSES).map(|(name, ms)| format!("; {name} {ms:.1} ms")).collect();
    format!("{:.1} fps ({:.1} ms; GPU {:.1} ms, simulator's thread {:.1} ms{most})", fps(cell.frame), cell.frame, cell.gpu, cell.cpu)
}

/// The cells in both maps, with how much longer a frame takes: 0.1 is 10 %.
fn both<'a, K: Ord + Clone>(a: &'a BTreeMap<K, Cell>, b: &'a BTreeMap<K, Cell>) -> Vec<(K, &'a Cell, &'a Cell, f64)> {
    b.iter().filter_map(|(key, y)| a.get(key).map(|x| (key.clone(), x, y, y.frame / x.frame - 1.0))).collect()
}

/// How a cell changed, for the pointer.
fn change(x: &Cell, y: &Cell) -> String {
    let [a, b] = [x, y].map(|cell| cell.passes.iter().map(|(name, ms)| (name.as_str(), *ms)).collect::<Vec<_>>());
    let mut passes = if a.is_empty() || b.is_empty() { Vec::new() } else { side_by_side(&[a, b]) };
    passes.retain(|(_, ms)| (ms[1] - ms[0]).abs() >= PASS);
    passes.sort_by(|a, b| (b.1[1] - b.1[0]).abs().total_cmp(&(a.1[1] - a.1[0]).abs()));
    let most: String = passes.iter().take(PASSES).map(|(name, ms)| format!("; {name} {:+.1} ms", ms[1] - ms[0])).collect();
    format!("{:.1} fps on main, now {:.1} ({}); GPU {:.1} ms, now {:.1}{most}", fps(x.frame), fps(y.frame), signed(faster(x.frame, y.frame)), x.gpu, y.gpu)
}

/// The passes of all, by name in the order they run, with the time in each,
/// ms: none where it does not run.
fn side_by_side<'a>(all: &[Vec<(&'a str, f64)>]) -> Vec<(&'a str, Vec<f64>)> {
    let mut names: Vec<&str> = Vec::new();
    for (name, _) in all.iter().rev().flatten() {
        if !names.contains(name) {
            names.push(name);
        }
    }
    names.into_iter().map(|name| (name, all.iter().map(|passes| passes.iter().find(|p| p.0 == name).map_or(0.0, |p| p.1)).collect())).collect()
}

/// A table of the GPU's time in each pass, the mean of all cells: nothing
/// if a map has no such times.
fn passes(all: &[&Map], names: &str) -> String {
    let each: Vec<_> = all.iter().map(|m| m.passes()).collect();
    if each.iter().any(Vec::is_empty) {
        return String::new();
    }
    let rows: String = side_by_side(&each)
        .into_iter()
        .filter(|(_, ms)| ms.iter().any(|ms| *ms >= PASS))
        .map(|(name, ms)| {
            let times: String = ms.iter().map(|ms| format!("<td>{ms:.2} ms</td>")).collect();
            let change = if let [a, b] = ms[..] { format!("<td>{:+.2} ms</td>", b - a) } else { String::new() };
            format!("<tr><th>{}</th>{times}{change}</tr>", escape(name))
        })
        .collect();
    let difference = if all.len() > 1 { "<th>Difference</th>" } else { "" };
    format!(r#"<details><summary>The GPU's time in each pass, the mean of all cells</summary><table class="numbers"><tr><td></td>{names}{difference}</tr>{rows}</table></details>"#)
}

/// The boxes of the spots, and those of the aircraft.
fn split<'a>(boxes: impl Iterator<Item = (&'a Look, Boxed)>) -> [Vec<Boxed>; 2] {
    let (spots, aircraft): (Vec<_>, Vec<_>) = boxes.partition(|(look, _)| matches!(look, Look::Spot(_)));
    [spots, aircraft].map(|some| some.into_iter().map(|(_, one)| one).collect())
}

fn show(maps: &[(&str, &Map)]) -> String {
    let all: Vec<&Map> = maps.iter().map(|(_, m)| *m).collect();
    let last = all[all.len() - 1];
    let frame = Frame::new(&all);
    let ground = ground(last, &frame);
    let frames = || all.iter().flat_map(|m| m.cells.values().chain(m.looks.values())).map(|c| c.frame);
    let least = frames().fold(f64::INFINITY, f64::min);
    let most = frames().fold(0.0, f64::max).max(least + 0.1);
    let heat = |cell: &Cell| ramp(&HEAT, (cell.frame - least) / (most - least));
    let mut figures = String::new();
    for ((name, map), class) in maps.iter().zip(["before", "after"]) {
        let cells = map.cells.iter().map(|(tile, cell)| (*tile, heat(cell), format!("{}: {}", map.near(middle(*tile)), what(cell))));
        let looks = split(map.looks.iter().map(|(look, cell)| (look, (last.label(look), heat(cell), format!("{}: {}", look.name(), what(cell)), format!("{:.0} fps", fps(cell.frame))))));
        let _ = write!(figures, r#"<figure class="{class}"><figcaption>{name}</figcaption>{}</figure>"#, draw(&frame, &ground, name, cells, &looks));
    }
    let row = |name: &str, of: &dyn Fn(&Map) -> f64| {
        let values: Vec<f64> = all.iter().map(|m| of(m)).collect();
        let cells: String = values.iter().map(|ms| format!("<td>{:.1} fps</td>", fps(*ms))).collect();
        let change = if let [a, b] = values[..] { format!("<td>{}</td>", signed(faster(a, b))) } else { String::new() };
        format!("<tr><th>{name}</th>{cells}{change}</tr>")
    };
    let names: String = maps.iter().map(|(name, _)| format!("<th>{name}</th>")).collect();
    let mut rows = String::new();
    if all.iter().all(|m| !m.cells.is_empty()) {
        rows += &[row("Frame rate, all cells", &Map::mean), row("95 % of the cells are above", &|m| m.frame(0.95)), row("Slowest cell", &|m| m.frame(1.0))].concat();
    }
    for look in last.looks.keys() {
        if all.iter().all(|m| m.looks.contains_key(look)) {
            rows += &row(&escape(&look.title()), &|m| m.looks[look].frame);
        }
    }
    let heat = legend("heat", &HEAT, [format!("{:.0} fps", fps(least)), format!("{:.0} fps", fps((least + most) / 2.0)), format!("{:.0} fps", fps(most))]);

    let (mut modes, mut line, mut scale, mut difference) = (String::new(), "", String::new(), "");
    let mut listed: Vec<(Tile, Vec<f64>, &str)> = Vec::new();
    if let [a, b] = all[..] {
        let (both, looks) = (both(&a.cells, &b.cells), both(&a.looks, &b.looks));
        let full = both.iter().map(|c| c.3.abs()).chain(looks.iter().map(|c| c.3.abs())).fold(FULL, f64::max);
        let color = |longer: f64| ramp(&CHANGE, 0.5 + longer / full / 2.0);
        let looks = split(looks.iter().map(|(look, x, y, longer)| (look, (b.label(look), color(*longer), format!("{}: {}", look.name(), change(x, y)), signed(faster(x.frame, y.frame))))));
        let cells = both.iter().map(|(tile, x, y, longer)| {
            (*tile, color(*longer), format!("{}: {}", b.near(middle(*tile)), change(x, y)))
        });
        let _ = write!(figures, r#"<figure class="change">{}</figure>"#, draw(&frame, &ground, "Difference", cells, &looks));
        scale = legend("change", &CHANGE, [format!("{:.0} % less time", full * 100.0), "the same".into(), format!("{:.0} % more", full * 100.0)]);
        modes = format!(r#"<div class="modes">{}</div>"#, selector(&MODES));
        line = r#"<input class="line" type="range" min="0" max="100" step="0.1" value="50" aria-label="main on the left, this change on the right" oninput="this.parentNode.style.setProperty('--x', this.value + '%')">"#;
        difference = "<th>Difference</th>";
        listed = both.iter().filter(|c| c.3.abs() > CELL).map(|(tile, x, y, _)| (*tile, vec![x.frame, y.frame], y.query.as_str())).collect();
        listed.sort_by(|a, b| (b.1[1] / b.1[0]).ln().abs().total_cmp(&(a.1[1] / a.1[0]).ln().abs()));
    }
    let sample = match last.every {
        _ if last.cells.is_empty() => "The region is not timed, because the change is only in an aircraft.".into(),
        1 => String::new(),
        every => format!("One cell in {every} is timed, and all spots. A place that is slower between them does not show."),
    };
    let title = if listed.is_empty() { "The slowest cells" } else { "The cells that changed the most" };
    if listed.is_empty() {
        listed = last.cells.iter().map(|(tile, c)| (*tile, all.iter().filter_map(|m| m.cells.get(tile)).map(|c| c.frame).collect(), c.query.as_str())).collect();
        listed.retain(|(_, frames, _)| frames.len() == all.len());
        listed.sort_by(|a, b| b.1[b.1.len() - 1].total_cmp(&a.1[a.1.len() - 1]));
    }
    let places: String = listed
        .iter()
        .take(ROWS)
        .map(|(tile, frames, query)| {
            let rates: String = frames.iter().map(|ms| format!("<td>{:.1} fps</td>", fps(*ms))).collect();
            let change = if let [a, b] = frames[..] { format!("<td>{}</td>", signed(faster(a, b))) } else { String::new() };
            format!("<tr><th>{}</th>{rates}{change}<td><code>{}</code></td></tr>", escape(&last.near(middle(*tile))), escape(query))
        })
        .collect();
    let places = if listed.is_empty() { String::new() } else { format!(r#"<details><summary>{title}</summary><table class="numbers"><tr><td></td>{names}{difference}<th>Address</th></tr>{places}</table></details>"#) };
    format!(
        r#"<form class="{}heatmap" autocomplete="off" onpointerover="this.querySelector('output').textContent = event.target.dataset.says ?? ''">{modes}<div class="pair">{figures}{line}</div><div class="under">{heat}{scale}<output></output></div><p>{sample}</p><table class="numbers"><tr><td></td>{names}{difference}</tr>{rows}</table>{places}{}<p><small>{}</small></p></form>"#,
        if all.len() > 1 { "diff " } else { "" },
        passes(&all, &names),
        escape(&last.gpu),
    )
}

/// A heat map that only one side has.
pub fn whole(file: &[u8]) -> Result<String, String> {
    Ok(show(&[("Frame rate", &Map::read(file)?)]))
}

pub fn changed(name: &str, before: &[u8], after: &[u8]) -> Result<Outcome, String> {
    let [mut a, b] = [Map::read(before)?, Map::read(after)?];
    // Main's times of what a build of the change timed in turn are there, and
    // main's own file has none of the region.
    if b.cells.values().any(|cell| cell.main.is_some()) {
        a.cells = b.cells.iter().filter_map(|(tile, cell)| Some((*tile, cell.of_main()?))).collect();
    }
    a.looks.extend(b.looks.iter().filter_map(|(look, cell)| Some((look.clone(), cell.of_main()?))));
    let (both, mut looks) = (both(&a.cells, &b.cells), both(&a.looks, &b.looks));
    let other = a.cells.len() + b.cells.len() - 2 * both.len() + a.looks.len() + b.looks.len() - 2 * looks.len();
    let all = both.len() + looks.len() + other;
    let away: f64 = both.iter().map(|c| c.3.abs()).chain(looks.iter().map(|c| c.3.abs())).map(|c| c.min(1.0)).sum();
    let far = both.iter().filter(|c| c.3.abs() > CELL).count();
    looks.retain(|c| c.3.abs() > CELL);
    // Of the cells in both: a cell that is new makes no other one slower.
    let mean = |of: fn(&(Tile, &Cell, &Cell, f64)) -> f64| both.iter().map(of).sum::<f64>() / both.len().max(1) as f64;
    let (x, y) = if both.is_empty() { (a.mean(), b.mean()) } else { (mean(|c| c.1.frame), mean(|c| c.2.frame)) };
    let region = !a.cells.is_empty() && !b.cells.is_empty();
    if other + far + looks.len() == 0 && (!region || (y / x - 1.0).abs() <= MEAN) {
        return Ok(Outcome::Same);
    }
    let amount = Amount { part: (far + looks.len() + other) as f64 / all as f64, difference: (away + other as f64) / all as f64 };
    let slower = both.iter().filter(|c| c.3 > CELL).count();
    let mut says = Vec::new();
    if region {
        says.push(format!("{:.1} fps on main, now {:.1} ({})", fps(x), fps(y), signed(faster(x, y))));
        says.push(format!("{slower} of {} cells are slower, {} faster", both.len(), far - slower));
    }
    says.extend(looks.iter().map(|(look, x, y, _)| format!("{} {}", look.name(), signed(faster(x.frame, y.frame)))));
    let what = says.join("; ");
    let mut rate = json!({"looks": looks.iter().map(|(look, x, y, _)| json!([look.title(), fps(x.frame), fps(y.frame)])).collect::<Vec<_>>()});
    if region {
        for (key, value) in [("before", json!(fps(x))), ("after", json!(fps(y))), ("slow_before", json!(a.frame(0.99))), ("slow_after", json!(b.frame(0.99))), ("of", json!("cells"))] {
            rate[key] = value;
        }
    }
    Ok(Outcome::Changed { amount, html: section(name, &what, &show(&[("main", &a), ("This change", &b)])), flight: Some(rate) })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A map of 3 by 3 cells, whose frames take `ms`.
    pub fn map(ms: [f64; 9]) -> Vec<u8> {
        let cells: Vec<Value> = ms
            .iter()
            .enumerate()
            .map(|(n, ms)| json!({"tile": [11, 654 + 2 * (n % 3), 1454 + n / 3], "query": format!("?lat={n}&a"), "frame_ms": ms, "gpu_ms": ms - 1.0, "cpu_ms": 5.0, "water": if n == 4 { "01100110" } else { "00000000" }}))
            .collect();
        json!({"gpu": "a GPU", "size": [1280, 800], "cells": cells, "roads": [[[37.85, -122.4], [37.9, -122.1]]], "towns": [["Middle <Town>", 37.93, -122.255]]}).to_string().into_bytes()
    }

    #[test]
    fn a_spot_has_a_box_and_its_number_on_the_map() {
        let with = |ms: f64| {
            let mut file: Value = serde_json::from_slice(&map(MAIN)).unwrap();
            file["spots"] = ["Low <Pass>", "Again"].iter().map(|name| json!({"spot": name, "query": "?lat=0&lat=37.95&lon=-122.2&heading=90&a", "frame_ms": if *name == "Again" { 5.0 } else { ms }, "gpu_ms": 3.0, "cpu_ms": 1.0})).collect();
            file.to_string().into_bytes()
        };
        assert_eq!(changed("a", &with(5.0), &with(5.2)).unwrap(), Outcome::Same);
        let Outcome::Changed { html, flight: Some(rate), .. } = changed("a", &with(5.0), &with(8.0)).unwrap() else { panic!("a change") };
        assert_eq!(rate["looks"], json!([["Low <Pass>", 200.0, 125.0]]));
        assert!(html.contains(">2 Low &lt;Pass&gt;</text>") && html.contains("Low &lt;Pass&gt;: 200.0 fps on main, now 125.0"));
        // Both, on each of the three drawings.
        assert_eq!((html.matches(r#"class="spot""#).count(), html.matches("rotate(90)").count()), (6, 6));
        assert_eq!(from("?lat=0&lat=37.95&lon=-122.2&heading=90&a"), Some((37.95, -122.2, 90.0)));
    }

    #[test]
    fn an_aircraft_that_is_slower_is_a_change() {
        let with = |ms: f64| {
            let mut file: Value = serde_json::from_slice(&map(MAIN)).unwrap();
            file["aircraft"] = ["chase", "cockpit"].iter().map(|camera| json!({"aircraft": "pc21", "camera": camera, "query": "?a", "frame_ms": if *camera == "chase" { ms } else { 4.0 }, "gpu_ms": 3.0, "cpu_ms": 1.0})).collect();
            file.to_string().into_bytes()
        };
        assert_eq!(changed("a", &with(5.0), &with(5.2)).unwrap(), Outcome::Same);
        let Outcome::Changed { amount, html, flight: Some(rate) } = changed("a", &with(5.0), &with(8.0)).unwrap() else { panic!("a change") };
        assert_eq!(amount.part, 1.0 / 11.0);
        assert!(html.contains("0 of 9 cells are slower, 0 faster; pc21 chase -37.5 %"), "{}", &html[..300]);
        assert!(html.contains("pc21 chase: 200.0 fps on main, now 125.0 (-37.5 %)") && html.contains("<th>pc21 alone, cockpit</th><td>250.0 fps</td>"));
        assert_eq!((&rate["before"], &rate["looks"]), (&rate["after"], &json!([["pc21 alone, chase", 200.0, 125.0]])));
        // An aircraft that main has not is new.
        assert!(matches!(changed("a", &map(MAIN), &with(5.0)).unwrap(), Outcome::Changed { .. }));
    }

    const MAIN: [f64; 9] = [10.0, 20.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0];

    fn with(n: usize, ms: f64) -> [f64; 9] {
        let mut all = MAIN;
        all[n] = ms;
        all
    }

    #[test]
    fn a_map_is_the_same_within_the_noise() {
        assert_eq!(changed("a", &map(MAIN), &map(with(0, 10.9))).unwrap(), Outcome::Same);
        assert_eq!(changed("a", &map(MAIN), &map(MAIN.map(|ms| ms * 1.008))).unwrap(), Outcome::Same);
        // All cells by a little is a change, and so is one by much.
        assert!(matches!(changed("a", &map(MAIN), &map(MAIN.map(|ms| ms * 1.015))).unwrap(), Outcome::Changed { amount: Amount { part: 0.0, .. }, .. }));
        let Outcome::Changed { amount, html, flight: Some(rate) } = changed("a", &map(MAIN), &map(with(4, 12.5))).unwrap() else { panic!("a slower cell is a change") };
        assert_eq!(amount.part, 1.0 / 9.0);
        assert!((amount.difference - 0.25 / 9.0).abs() < 1e-9);
        assert_eq!(rate["of"], "cells");
        assert!(html.contains("90.0 fps on main, now 87.8 (-2.4 %); 1 of 9 cells are slower, 0 faster"), "{}", &html[..300]);
        // The place, by its town, and how it changed.
        assert!(html.contains("Middle &lt;Town&gt;: 100.0 fps on main, now 80.0 (-20.0 %); GPU 9.0 ms, now 11.5"));
        assert!(html.contains("<summary>The cells that changed the most</summary>"));
        // Full red, and grey.
        assert_eq!((html.matches(r##"fill="#dc3c3d""##).count(), html.matches(r##"fill="#efefef""##).count()), (1, 8));
    }

    #[test]
    fn main_has_the_times_of_the_build_that_timed_both() {
        // The Deck was faster when a build of main timed it.
        let mut file: Value = serde_json::from_slice(&map(MAIN)).unwrap();
        for cell in file["cells"].as_array_mut().unwrap() {
            cell["main"] = json!({"frame_ms": cell["frame_ms"], "gpu_ms": 4.0, "cpu_ms": 5.0, "passes": []});
        }
        assert_eq!(changed("a", &map(MAIN.map(|ms| ms * 0.93)), file.to_string().as_bytes()).unwrap(), Outcome::Same);
        let cells = file["cells"].as_array_mut().unwrap();
        cells.truncate(5);
        file["spots"] = json!([{"spot": "The Bay", "query": "?a", "frame_ms": 4.0, "cpu_ms": 1.0, "main": {"frame_ms": 4.0, "cpu_ms": 1.0}}]);
        file["every"] = json!(3);
        // Main's own file has only its aircraft.
        let aircraft = json!([{"aircraft": "pc21", "camera": "chase", "query": "?a", "frame_ms": 5.0, "cpu_ms": 1.0}]);
        file["aircraft"] = aircraft.clone();
        let main = json!({"gpu": "a GPU", "cells": [], "aircraft": aircraft}).to_string().into_bytes();
        assert_eq!(changed("a", &main, file.to_string().as_bytes()).unwrap(), Outcome::Same);
        file["cells"][4]["main"]["frame_ms"] = json!(5.0);
        let Outcome::Changed { html, .. } = changed("a", &main, file.to_string().as_bytes()).unwrap() else { panic!("a slower cell is a change") };
        assert!(html.contains("200.0 fps on main, now 100.0 (-50.0 %); GPU 4.0 ms, now 9.0"));
        assert!(html.contains("One cell in 3 is timed"));
    }

    #[test]
    fn a_change_of_an_aircraft_has_no_region() {
        let file = |ms: f64| json!({"gpu": "a GPU", "cells": [], "aircraft": [{"aircraft": "pc21", "camera": "chase", "query": "?a", "frame_ms": ms, "gpu_ms": 3.0, "cpu_ms": 1.0}]}).to_string().into_bytes();
        assert_eq!(changed("a", &file(5.0), &file(5.2)).unwrap(), Outcome::Same);
        let Outcome::Changed { html, flight, .. } = changed("a", &file(5.0), &file(8.0)).unwrap() else { panic!("a slower aircraft is a change") };
        assert_eq!(flight, Some(json!({"looks": [["pc21 alone, chase", 200.0, 125.0]]})));
        assert!(html.contains("pc21 chase -37.5 %") && html.contains("The region is not timed"), "{html}");
        assert!(!html.contains("NaN") && !html.contains("inf"), "{html}");
    }

    #[test]
    fn both_maps_have_one_scale() {
        let Outcome::Changed { html, .. } = changed("a", &map(MAIN), &map(with(1, 40.0))).unwrap() else { panic!("a change") };
        // The darkest is the slowest of both, and only it.
        assert_eq!(html.matches(r##"fill="#6f2807""##).count(), 1);
        assert_eq!(html.matches(r##"fill="#fdeadf""##).count(), 16);
        assert!(html.contains("<span>100 fps</span>") && html.contains("<span>25 fps</span>"));
    }

    #[test]
    fn a_new_cell_is_a_change_but_makes_no_other_slower() {
        let mut wider: Value = serde_json::from_slice(&map(MAIN)).unwrap();
        let mut cell = wider["cells"][1].clone();
        cell["tile"] = json!([11, 660, 1454]);
        wider["cells"].as_array_mut().unwrap().push(cell);
        let Outcome::Changed { flight: Some(rate), .. } = changed("a", &map(MAIN), wider.to_string().as_bytes()).unwrap() else { panic!("a change") };
        assert_eq!(rate["before"], rate["after"]);
    }

    #[test]
    fn a_map_has_the_times_of_its_passes() {
        let with = |thin: f64| {
            let mut file: Value = serde_json::from_slice(&map(MAIN)).unwrap();
            for cell in file["cells"].as_array_mut().unwrap() {
                cell["passes"] = json!([["sky", 0.5], ["scene thin", thin], ["meter", 0.01]]);
            }
            file.to_string().into_bytes()
        };
        let html = whole(&with(4.0)).unwrap();
        assert!(html.contains("simulator's thread 5.0 ms; scene thin 4.0 ms; sky 0.5 ms") && html.contains("<tr><th>scene thin</th><td>4.00 ms</td></tr>"));
        let html = show(&[("main", &Map::read(&with(4.0)).unwrap()), ("This change", &Map::read(&with(3.0)).unwrap())]);
        assert!(html.contains("GPU 9.0 ms, now 9.0; scene thin -1.0 ms\""));
        assert!(html.contains("<th>scene thin</th><td>4.00 ms</td><td>3.00 ms</td><td>-1.00 ms</td>") && !html.contains("<th>meter</th>"));
        // The map of a commit that did not time them.
        let html = show(&[("main", &Map::read(&map(MAIN)).unwrap()), ("This change", &Map::read(&with(3.0)).unwrap())]);
        assert!(!html.contains("scene thin -") && !html.contains("in each pass"));
    }

    #[test]
    fn a_map_alone_has_its_slowest_cells() {
        let html = whole(&map(MAIN)).unwrap();
        assert!(html.contains("The slowest cells") && !html.contains(r#"class="modes""#) && !html.contains("Difference"));
        assert!(whole(b"{}").is_err());
    }
}
