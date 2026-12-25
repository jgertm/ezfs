//! The pause menu's map in the page: its tiles as they come, and the
//! map drawn into the menu's frame. `chart` makes the map; this module
//! gives it the place, the ground and the tiles.
//!
//! The tiles of the place are asked for once the flight is ready to fly,
//! so a start waits for none of them, and the menu need not wait for the
//! rest of the scenery: the index, then the tiles within `REACH` of the
//! flight, as it flies. A still asks for them once it is complete. The pause menu draws
//! with the tiles that have come. Where none is, the map has the ground
//! and the airports of the airports' index, if the page has it.
//!
//! A map takes the Steam Deck about 100 ms. Where there are threads
//! (`assets::elsewhere`), one of those makes it, and the menu has the
//! last map until it is done, moved and scaled to where it is now where the
//! player has moved or zoomed it (`roam`). While tiles come, a new map is
//! begun at most once in `AGAIN`; in the page, which has one thread, that
//! of another view once the view has been at rest for `RESTED`.
//!
//! A map that has been moved asks for the chart's tiles and the ground
//! there (`ground`). The runways' numbers are the airports' index's.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use chart::tile::{ChartTile, LEVEL};
use render::ui::{Frame, Moved};
use terrain::Surface;

use crate::{App, assets, platform};

/// The tiles' index, and the directory of the tiles.
pub const INDEX: &str = "assets/chart/tiles/index.json";
const TILES: &str = "assets/chart/tiles/";

/// How far from the flight the tiles are wanted, m: the map's corners
/// at its widest range, with the airspace beyond them.
pub const REACH: f64 = 40_000.0;

/// Nautical miles across the map.
pub const WIDTH_NM: f64 = 20.0;
/// How long after a map was begun the next is, ms, where only what has
/// come since is different: a choice.
const AGAIN: f64 = 1000.0;
/// How long a view is at rest before the page makes its map, ms: a choice.
const RESTED: f64 = 120.0;
/// The widest map that asks for its runways' numbers, nautical miles: at a
/// wider one no runway is drawn to scale but the longest.
const NUMBERED_NM: f64 = 30.0;
/// How far from a runway's end in the chart's data the index's is, m, at
/// the most.
const SAME_END: f64 = 150.0;

#[derive(Default)]
pub(crate) struct Map {
    /// Each tile's label, by its file name; None until the index has come.
    index: Option<BTreeMap<String, String>>,
    asked_index: bool,
    tiles: HashMap<(u32, u32), Arc<ChartTile>>,
    asked: BTreeSet<(u32, u32)>,
    come: Rc<RefCell<Vec<((u32, u32), Result<Vec<u8>, String>)>>>,
    /// The files that could not be fetched or read, and why: none is
    /// asked for again (`data-map-failed`).
    pub(crate) failed: Vec<String>,
    /// The last map put in a frame, cut to its rectangle, and its key
    /// and corner there: a menu at rest draws it again without a cut.
    framed: RefCell<Option<Framed>>,
    /// The map a thread has made, or why it could not.
    made: Rc<RefCell<Option<Result<Framed, String>>>>,
    /// Whether a thread makes one, and when the last was begun, ms.
    making: Cell<bool>,
    begun: Cell<f64>,
    /// The view last drawn, and since when, ms.
    seen: Cell<Option<([i64; 9], f64)>>,
}

/// A map's key and corner, what it is of, and its triangles.
type Framed = ((Key, [u32; 2]), chart::View, render::ui::Part);

/// What a map depends on: a change of any part draws it again.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    view: [i64; 9],
    /// The airports' index has come, whose numbers the runways have.
    numbered: bool,
    tiles: usize,
    /// Which tiles of the ground are under it (`Tiles::print_about`), and
    /// how many of the geoid's have come.
    terrain: u64,
    sea: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl Map {
    /// Whether every tile asked for has come or failed: for tests.
    pub(crate) fn whole(&self) -> bool {
        self.index.is_some() && self.tiles.len() + self.failed.len() >= self.asked.len()
    }
}

fn name(x: u32, y: u32) -> String {
    format!("{x}_{y}.chart")
}

/// `reach` m as degrees of latitude and of longitude at a latitude.
fn degrees(reach: f64, lat: f64) -> (f64, f64) {
    (reach / 111_000.0, reach / (111_000.0 * lat.to_radians().cos().max(0.01)))
}

/// The tiles of the chart's level within `reach` m of a place, degrees.
pub(crate) fn about(lat: f64, lon: f64, reach: f64) -> Vec<(u32, u32)> {
    let size = 180.0 / (1u64 << LEVEL) as f64;
    let (dlat, dlon) = degrees(reach, lat);
    let columns = 2u32 << LEVEL;
    let (y0, y1) = (((lat - dlat + 90.0) / size).floor().max(0.0) as u32, ((lat + dlat + 90.0) / size).floor().min((1 << LEVEL) as f64 - 1.0) as u32);
    let (x0, x1) = (((lon - dlon + 180.0) / size).floor() as i64, ((lon + dlon + 180.0) / size).floor() as i64);
    (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x.rem_euclid(columns as i64) as u32, y))).collect()
}

/// Asks for the index once the flight is ready, and for the tiles
/// about the flight that the index has; takes those that have come.
pub(crate) fn want(app: &mut App) {
    if !(app.completed || app.ready && !app.still) {
        return;
    }
    let moved = moved(app).map(|v| (v, reach(&v)));
    let about_flight = REACH.max(crate::cockpit_map::reach(app));
    let map = &mut app.map;
    if map.index.is_none() {
        if !map.asked_index {
            map.asked_index = true;
            let weak = app.this.clone();
            platform::spawn(async move {
                let index = assets::load_text(&assets::labelled(INDEX)).await.map_err(|e| crate::said(&e)).and_then(|text| {
                    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                    Ok(v["tiles"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default())
                });
                if let Some(shared) = weak.upgrade() {
                    match index {
                        Ok(index) => shared.borrow_mut().map.index = Some(index),
                        // No map data: the map has the ground alone.
                        Err(e) => {
                            let mut app = shared.borrow_mut();
                            app.map.failed.push(format!("{INDEX}: {e}"));
                            app.map.index = Some(BTreeMap::new());
                        }
                    }
                }
            });
        }
        return;
    }
    let come: Vec<_> = map.come.borrow_mut().drain(..).collect();
    for (at, file) in come {
        match file.and_then(|bytes| ChartTile::decode(&bytes)) {
            Ok(tile) => {
                map.tiles.insert(at, Arc::new(tile));
            }
            Err(e) => map.failed.push(format!("{}: {e}", name(at.0, at.1))),
        }
    }
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let index = map.index.as_ref().unwrap();
    let moved = moved.map(|(v, reach)| about(v.middle()[0], v.middle()[1], reach)).unwrap_or_default();
    for at in about(g.lat.to_degrees(), g.lon.to_degrees(), about_flight).into_iter().chain(moved) {
        let Some(label) = index.get(&name(at.0, at.1)) else { continue };
        if map.asked.insert(at) {
            let (come, path) = (map.come.clone(), format!("{TILES}{}?v={label}", name(at.0, at.1)));
            platform::spawn(async move {
                let file = assets::load_bytes(&path).await.map_err(|e| crate::said(&e));
                come.borrow_mut().push((at, file));
            });
        }
    }
}

/// Whether the ground at a place, degrees, is water, as the terrain's tiles
/// say it is and no runway does, which can stand on piles.
pub(crate) fn is_water(map: &Map, runway: &session::airport::Site, tiles: &terrain::Tiles, lat: f64, lon: f64) -> bool {
    tiles.water(lat, lon).is_some_and(|w| w > 0.5) && !runway.holds(sim::Geodetic::from_degrees(lat, lon, 0.0)) && !is_runway(map, lat, lon)
}

/// Whether a paved runway of the map's tiles that have come is at a place,
/// degrees.
fn is_runway(map: &Map, lat: f64, lon: f64) -> bool {
    about(lat, lon, REACH).iter().filter_map(|at| map.tiles.get(at)).flat_map(|t| &t.airports).filter(|a| a.hard != Some(false)).flat_map(|a| &a.runways).any(|r| r.holds(lat, lon))
}

/// The flow resistivity of the ground at a place, rad, as the terrain's
/// tiles, the runway in use and the map's tiles that have come say it is.
pub(crate) fn resistivity(map: &Map, runway: &session::airport::Site, tiles: &terrain::Tiles, lat: f64, lon: f64) -> f64 {
    use sound::ground::{GRASS, PAVED, WATER};
    let (at, lat, lon) = (sim::Geodetic { lat, lon, height: 0.0 }, lat.to_degrees(), lon.to_degrees());
    let in_use = runway.holds(at);
    if is_water(map, runway, tiles, lat, lon) {
        WATER
    } else if in_use || tiles.cover(lat, lon).is_some_and(|c| c >= 0.5) || is_runway(map, lat, lon) {
        PAVED
    } else {
        GRASS
    }
}

/// Which of the chart's tiles about a place have come.
pub(crate) fn come(app: &App, [lat, lon]: [f64; 2], reach: f64) -> Vec<(u32, u32)> {
    about(lat, lon, reach).into_iter().filter(|at| app.map.tiles.contains_key(at)).collect()
}

/// The chart's tiles about a place that have come.
pub(crate) fn near(app: &App, [lat, lon]: [f64; 2], reach: f64) -> Vec<Arc<ChartTile>> {
    about(lat, lon, reach).iter().filter_map(|at| app.map.tiles.get(at).cloned()).collect()
}

/// The map's data where no tile has come: the airports' index's.
pub(crate) fn indexed(app: &App, [lat, lon]: [f64; 2], reach: f64) -> chart::Data {
    let mut data = chart::tile::merge(std::iter::empty());
    if let Some(index) = &app.index {
        let here = sim::Geodetic::from_degrees(lat, lon, 0.0);
        data.airports = index
            .within_radius_nm(here, reach / chart::NM)
            .into_iter()
            .map(|(e, _)| {
                let runways: Vec<chart::Runway> = e.runways.iter().map(|r| chart::Runway { ends: [[r.ends[0].lat, r.ends[0].lon], [r.ends[1].lat, r.ends[1].lon]], width: r.width, ..Default::default() }).collect();
                let n = runways.len().max(1) as f64;
                let lat = runways.iter().map(|r| r.ends[0][0] + r.ends[1][0]).sum::<f64>() / (2.0 * n);
                let lon = runways.iter().map(|r| r.ends[0][1] + r.ends[1][1]).sum::<f64>() / (2.0 * n);
                chart::Airport {
                    ident: e.icao.clone(),
                    name: e.name.clone(),
                    lat,
                    lon,
                    towered: None,
                    hard: None,
                    runways,
                    site: chart::Site::Land,
                    private: false,
                    fuel: false,
                    beacon: false,
                }
            })
            .collect();
    }
    data
}

/// The flight's true heading, radians, as the instruments' HDG has it
/// (`sim::telemetry`).
pub(crate) fn heading(app: &App) -> f64 {
    let local = sim::geodesy::local(app.flight.state.pos);
    let (yaw, _, _) = (local.frame.conjugate() * app.flight.state.att).to_euler(glam::EulerRot::ZYX);
    yaw.rem_euclid(std::f64::consts::TAU)
}

/// The map of the paused flight at `size` pixels, with the menus' text
/// size, where the player has moved it.
pub(crate) fn view(app: &App, size: [f32; 2], text: f32) -> chart::View {
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let (at, width_nm) = crate::pause::roamed(app);
    chart::View { lat: g.lat.to_degrees(), lon: g.lon.to_degrees(), heading: heading(app), at, width_nm, size, text, placing: chart::Style::MENU.placing }
}

/// The map that the menu shows, if the player has moved or zoomed it.
fn moved(app: &App) -> Option<chart::View> {
    let rect = crate::pause::map_place(app, app.pause.as_ref()?)?;
    let view = view(app, [rect[2], rect[3]], crate::pause::text_size(app));
    (view.at.is_some() || view.width_nm != WIDTH_NM).then_some(view)
}

/// How far the map's farthest corner is from its middle, m.
pub(crate) fn corner(view: &chart::View) -> f64 {
    let t = chart::Transform::new(view);
    let [w, h] = view.size;
    [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]].map(|at| { let [e, n] = t.metres(at); e.hypot(n) }).into_iter().fold(0.0, f64::max)
}

/// How far from its middle a map wants the chart's tiles, m.
fn reach(view: &chart::View) -> f64 {
    corner(view).max(REACH)
}

/// How far the ground is asked for, degrees: to the farthest corner, and
/// a little more.
pub(crate) fn ground_reach(view: &chart::View) -> (f64, f64) {
    let lat = view.middle()[0].abs();
    let (dlat, dlon) = degrees(1.02 * corner(view), lat + 0.5);
    // Over a pole there is ground of every longitude.
    (dlat, if lat + dlat >= 89.0 { 180.0 } else { dlon })
}

/// How many places across a moved map, and down it, its ground is asked for.
const GROUND: usize = 5;

/// The tiles of the ground that a moved map wants, the coarsest first: to
/// the level whose tiles are half its size, so that the ground is as fine as
/// the map's own grid (`chart`'s `relief`) and a few tiles cover it; and all
/// there are where a flight may be taken. And those of the cockpit's map.
pub(crate) fn ground(app: &App, tiles: &terrain::Tiles) -> Vec<terrain::TileId> {
    let marked = crate::pause::marked(app);
    let mut wanted: Vec<terrain::TileId> = marked.into_iter().flat_map(|[lat, lon]| tiles.candidates(lat, lon)).collect();
    if let Some(view) = moved(app) {
        // To the level whose tiles are half its size.
        let half = 0.5 * f64::from(view.size[0].max(view.size[1])) / chart::Transform::new(&view).scale;
        wanted.extend(under(&view, (180.0 * 111_000.0 / half).log2().floor().max(0.0) as u8, tiles));
    }
    wanted.extend(crate::cockpit_map::ground(app, tiles));
    wanted.sort_by_key(|id| (id.level, id.x, id.y));
    wanted.dedup();
    wanted
}

/// The tiles of the ground under a view, to a level.
pub(crate) fn under(view: &chart::View, level: u8, tiles: &terrain::Tiles) -> Vec<terrain::TileId> {
    let t = chart::Transform::new(view);
    let [w, h] = view.size;
    let on = |i: usize, most: f32| most * i as f32 / (GROUND - 1) as f32;
    let places = (0..GROUND * GROUND).map(|k| t.place([on(k % GROUND, w), on(k / GROUND, h)]));
    let mut wanted: Vec<terrain::TileId> = places.flat_map(|[lat, lon]| tiles.candidates(lat, lon)).filter(|id| id.level <= level).collect();
    wanted.sort_by_key(|id| (id.level, id.x, id.y));
    wanted.dedup();
    wanted
}

/// A view as numbers that are the same for the same map: to 0.1 m at the
/// closest, a tenth of a pixel.
fn print(v: &chart::View) -> [i64; 9] {
    let [lat, lon] = v.middle();
    [
        (v.lat * 1e6) as i64,
        (v.lon * 1e6) as i64,
        (v.heading * 1e4) as i64,
        v.size[0] as i64,
        v.size[1] as i64,
        (v.text * 8.0) as i64,
        (lat * 1e6) as i64,
        (lon * 1e6) as i64,
        (v.width_nm * 1e4) as i64,
    ]
}

/// What a map depends on.
fn key(app: &App, v: &chart::View) -> Key {
    let (dlat, dlon) = ground_reach(v);
    let [lat, lon] = v.middle();
    Key {
        view: print(v),
        numbered: app.index.is_some(),
        tiles: app.map.tiles.len(),
        terrain: app.terrain.borrow().tiles.print_about(lat, lon, dlat, dlon),
        sea: app.geoid.tiles(),
    }
}

/// An airport's indicator, and its runways' ends, degrees, with their
/// numbers.
type Ends = (String, Vec<([f64; 2], String)>);

/// Those of the airports on a map that is close enough.
fn numbers(app: &App, view: &chart::View) -> Vec<Ends> {
    let Some(index) = app.index.as_ref().filter(|_| view.width_nm <= NUMBERED_NM) else { return Vec::new() };
    let [lat, lon] = view.middle();
    let ends = |e: &session::index::Entry| e.runways.iter().flat_map(|r| &r.ends).map(|e| ([e.lat, e.lon], e.id.clone())).collect();
    index.within_radius_nm(sim::Geodetic::from_degrees(lat, lon, 0.0), corner(view) / chart::NM + 1.0).into_iter().map(|(e, _)| (e.icao.clone(), ends(e))).collect()
}

/// What a map is made of, as it is at one moment: a thread makes it.
struct Made {
    view: chart::View,
    near: Vec<Arc<ChartTile>>,
    /// Without the chart's tiles.
    indexed: Option<chart::Data>,
    /// The runways' ends of each airport on the map, by its indicator.
    numbers: Vec<Ends>,
    ground: terrain::Patch,
    geoid: Arc<terrain::Geoid>,
}

impl Made {
    fn of(app: &App, view: chart::View) -> Made {
        let (dlat, dlon) = ground_reach(&view);
        let (middle, reach) = (view.middle(), reach(&view));
        let near = near(app, middle, reach);
        let indexed = near.is_empty().then(|| indexed(app, middle, reach));
        let ground = app.terrain.borrow().tiles.about(middle[0], middle[1], dlat, dlon);
        Made { near, indexed, numbers: numbers(app, &view), ground, geoid: app.geoid.clone(), view }
    }

    /// The map's data, the runways numbered.
    fn data(&self) -> chart::Data {
        let mut data = self.indexed.clone().unwrap_or_else(|| chart::tile::merge(self.near.iter().map(|t| &**t)));
        for airport in &mut data.airports {
            let Some((_, ends)) = self.numbers.iter().find(|(icao, _)| *icao == airport.ident) else { continue };
            for runway in &mut airport.runways {
                runway.names = runway.ends.map(|[lat, lon]| {
                    let plane = chart::Plane::new(lat, lon);
                    let off = |end: &([f64; 2], String)| plane.project(end.0[0], end.0[1]).length();
                    ends.iter().filter(|end| off(end) < SAME_END).min_by(|a, b| off(a).total_cmp(&off(b))).map(|end| end.1.clone()).unwrap_or_default()
                });
            }
        }
        data
    }

    fn display(&self) -> chart::Display {
        chart::draw(&self.view, &self.data(), &sample(&self.ground, &self.geoid, &self.near), &chart::Style::MENU)
    }
}

/// The ground at a place, degrees, as the terrain's, the geoid's and the
/// chart's tiles say it is.
pub(crate) fn sample<'a>(ground: &'a terrain::Patch, geoid: &'a terrain::Geoid, near: &'a [Arc<ChartTile>]) -> impl Fn(f64, f64) -> Option<chart::Ground> + 'a {
    |lat, lon| {
        let tile = ground.finest_loaded(lat, lon)?;
        let sea = geoid.height_if_there(lat, lon)?;
        Some(chart::Ground { height: (tile.height(lat, lon) - sea) as f32, water: tile.water(lat, lon) as f32, built: chart::tile::built_at(near, lat, lon) })
    }
}

/// Draws the map into `frame` at `rect` (x, y, width, height), pixels.
pub(crate) fn draw(app: &App, frame: &mut Frame, rect: [f32; 4], text: f32) {
    let [x, y, w, h] = rect;
    let map = &app.map;
    match map.made.borrow_mut().take() {
        Some(Ok(framed)) => *map.framed.borrow_mut() = Some(framed),
        Some(Err(e)) => panic!("the menu's map: {e}"),
        None => {}
    }
    let view = view(app, [w, h], text);
    let framed = (key(app, &view), [x.to_bits(), y.to_bits()]);
    let now = platform::now();
    let since = match map.seen.get() {
        Some((seen, since)) if seen == framed.0.view => since,
        _ => now,
    };
    map.seen.set(Some((framed.0.view, since)));
    // The same map at the same place: its triangles as last cut. Where
    // only what has come since is different, they are drawn until the
    // next is done, and moved with a view that is; of another flight's
    // place or size, none is.
    let last = map.framed.borrow().as_ref().filter(|((k, at), _, part)| k.view[..6] == framed.0.view[..6] && *at == framed.1 && part.fits(frame)).cloned();
    // A picture asked for has its map at once, and so has a test.
    let waits = !app.still && !app.driven && (cfg!(target_arch = "wasm32") || assets::elsewhere());
    if let Some((k, was, part)) = &last {
        let same = k.0.view == framed.0.view;
        let soon = if same { now - map.begun.get() < AGAIN } else { !assets::elsewhere() && now - since < RESTED };
        if *k == framed {
            frame.put(part);
            return;
        }
        if waits && (assets::elsewhere() || soon) {
            if same { frame.put(part) } else { frame.put_moved(part, shift(was, &view, rect)) };
            if soon {
                return;
            }
        }
    }
    if waits && assets::elsewhere() {
        if map.making.replace(true) {
            return;
        }
        map.begun.set(now);
        let (made, size, come, weak) = (Made::of(app, view), frame.size, map.made.clone(), app.this.clone());
        platform::spawn(async move {
            let made = assets::aside(move || {
                let mut frame = Frame::new(size, true);
                cut(&mut frame, &made.display(), rect, text);
                (framed, view, frame.part(0))
            });
            *come.borrow_mut() = Some(made.await);
            if let Some(shared) = weak.upgrade() {
                shared.borrow().map.making.set(false);
            }
        });
        return;
    }
    map.begun.set(now);
    let mark = frame.mark();
    cut(frame, &Made::of(app, view).display(), rect, text);
    *map.framed.borrow_mut() = Some((framed, view, frame.part(mark)));
}

/// Where the map of the view `was` goes to stand for that of `is`, both in
/// `rect`: its middle where that place is now, at the scale of now.
fn shift(was: &chart::View, is: &chart::View, rect: [f32; 4]) -> Moved {
    let (from, to) = (chart::Transform::new(was), chart::Transform::new(is));
    let scale = (to.scale / from.scale) as f32;
    let middle = was.middle();
    let at = to.pixel(middle[0], middle[1]);
    let on = |i: usize| rect[i] + at[i] - (rect[i] + from.centre[i] as f32) * scale;
    Moved { scale, by: [on(0), on(1)], within: rect }
}

/// Adds the map to `frame` at `rect`, cut to it, in the menus' lettering.
fn cut(frame: &mut Frame, d: &chart::Display, rect: [f32; 4], text: f32) {
    let u = text / 8.0;
    put(frame, d, rect, &|frame, label, [lx, ly]| {
        // A dark halo all round, so that a label reads over the lines.
        let k = 1.5 * u;
        for (dx, dy) in [(-k, 0.0), (k, 0.0), (0.0, -k), (0.0, k), (-u, -u), (u, -u), (-u, u), (u, u)] {
            frame.text(lx + dx, ly + dy, text, &label.text, [0.02, 0.03, 0.045, 1.0]);
        }
        frame.text(lx, ly, text, &label.text, label.color);
    });
}

/// Adds a map to `frame` at `rect`, cut to it; `letter` draws a label at
/// its place.
pub(crate) fn put(frame: &mut Frame, d: &chart::Display, rect: [f32; 4], letter: &dyn Fn(&mut Frame, &chart::Label, [f32; 2])) {
    let [x, y, ..] = rect;
    let at = |p: [f32; 2]| [x + p[0], y + p[1]];
    let mark = frame.mark();
    frame.mesh(d.ground.iter().flat_map(|t| t.iter().map(|&(p, c)| (at(p), c))));
    for l in &d.lines {
        frame.smooth_line(at(l.a), at(l.b), l.width, l.color);
    }
    for (corners, color) in &d.fills {
        let corners: Vec<[f32; 2]> = corners.iter().map(|&p| at(p)).collect();
        frame.polygon(&corners, *color);
    }
    for label in &d.labels {
        letter(frame, label, at(label.at));
    }
    for l in &d.over {
        frame.smooth_line(at(l.a), at(l.b), l.width, l.color);
    }
    // Nothing of the map goes past its frame: a symbol, a line or a
    // label at the edge is cut there.
    frame.clip(mark, rect);
}

#[cfg(not(target_arch = "wasm32"))]
/// What the map shows, for tests: where it is drawn, the tiles it has,
/// each thing its labels name with its kind and pixel, the labels, and
/// the files that failed. Null where the menu draws no map.
pub(crate) fn shown(app: &App) -> serde_json::Value {
    let Some(p) = &app.pause else { return serde_json::Value::Null };
    let Some(rect) = crate::pause::map_place(app, p) else { return serde_json::Value::Null };
    let (view, text) = (view(app, [rect[2], rect[3]], crate::pause::text_size(app)), crate::pause::text_size(app));
    let framed = (key(app, &view), [rect[0].to_bits(), rect[1].to_bits()]);
    let made = Made::of(app, view);
    let (d, data) = (made.display(), made.data());
    // Whether the menu has the map of what has come, and the same one as
    // made here.
    let current = app.map.framed.borrow().as_ref().filter(|(k, ..)| *k == framed).map(|(.., part)| {
        let mut frame = Frame::new(app.renderer.size(), true);
        cut(&mut frame, &d, rect, text);
        frame.part(0).same(part)
    });
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    serde_json::json!({
        "rect": rect,
        "current": current,
        "tiles": app.map.tiles.len(),
        // The tiles asked for: all have come when `tiles` and the
        // failed ones add up to this.
        "asked": app.map.asked.len(),
        "marks": d.marks.iter().map(|(kind, name, at)| {
            // An airport's place, for tests of the map's scale.
            let place = (*kind == "airport").then(|| data.airports.iter().find(|a| &a.ident == name).map(|a| [a.lat, a.lon])).flatten();
            serde_json::json!({"kind": kind, "name": name, "at": at, "place": place})
        }).collect::<Vec<_>>(),
        "labels": d.labels.iter().map(|l| l.text.clone()).collect::<Vec<_>>(),
        "rects": d.rects.iter().map(|r| [r.x, r.y, r.w, r.h]).collect::<Vec<_>>(),
        "lines": d.lines.len(),
        "built": built_here(app),
        "water": water_here(app),
        // What returns the aircraft's sound there, for tests.
        "resistivity": resistivity(&app.map, &app.site, &app.terrain.borrow().tiles, g.lat, g.lon),
        "road": road_here(&data, g.lat.to_degrees(), g.lon.to_degrees()),
        "failed": app.map.failed,
    })
}

#[cfg(not(target_arch = "wasm32"))]
/// How far the nearest motorway or trunk road is from a place, m: for tests.
fn road_here(data: &chart::Data, lat: f64, lon: f64) -> f64 {
    let plane = chart::Plane::new(lat, lon);
    let mut best = f64::INFINITY;
    for road in &data.roads {
        for w in road.points.windows(2) {
            let (a, b) = (plane.project(w[0][0], w[0][1]), plane.project(w[1][0], w[1][1]));
            let d = b - a;
            let t = (-a.dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
            best = best.min((a + d * t).length());
        }
    }
    best
}

#[cfg(not(target_arch = "wasm32"))]
/// The water under the aircraft, 0 to 1, and the level of the terrain
/// tile that says so: for tests.
fn water_here(app: &App) -> serde_json::Value {
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
    let cache = app.terrain.borrow();
    let tile = cache.tiles.finest_loaded(lat, lon);
    serde_json::json!([cache.tiles.water(lat, lon), tile.map(|t| t.id.level)])
}

#[cfg(not(target_arch = "wasm32"))]
/// How built up the land is under the aircraft, 0 to 1, and the cells
/// each tile about it has: for tests.
fn built_here(app: &App) -> serde_json::Value {
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
    let near = near(app, [lat, lon], REACH);
    let sizes: Vec<usize> = near.iter().map(|t| t.built.len()).collect();
    serde_json::json!([chart::tile::built_at(&near, lat, lon), sizes])
}
