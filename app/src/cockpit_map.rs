//! The moving map on a cockpit's display. `chart` makes it, in the
//! display's style (`style`); this module keeps it and turns it.
//!
//! What lies on the ground is a sheet, north up, in square blocks. A block
//! is made once, on a thread where there are threads and in a frame's turn
//! where there are none (`turn`). The GPU keeps its triangles. Each frame
//! only says where the blocks lie, so the map turns and moves at the
//! picture's own rate and makes nothing. A block is made again when more of
//! the scenery under it has come, and the old one stays until then. The
//! rose, the route and the names are drawn each frame, upright.
//!
//! A change of range begins another sheet. The last one stays, at the new
//! scale, until the new one covers the display. A display that the picture
//! does not show has none of this done.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use chart::tile::ChartTile;
use render::ui::{Frame, Part, Turned};

use crate::instruments::{Page, PanelKind};
use crate::{App, assets, map, platform, turn};

/// A block's side, panel pixels: a whole number of the ground's cells.
const BLOCK: f32 = 72.0;
/// The ground's lettering's height, panel pixels: three of the ground's cells.
const GROUND_TEXT: f32 = 8.0;
/// The names' and the rose's: a little over the least that the panel has.
const TEXT: f32 = 9.0;
const LETTERS: render::ui::Font = render::ui::Font::Display;
/// How far past the display's corners blocks are made, panel pixels.
const BEYOND: f32 = 24.0;
/// How far from its origin a sheet is used, m: its plane is true there.
const FAR: f64 = 60_000.0;
/// How many frames there are from one look at a block's scenery to the next's.
const LOOK: u64 = 4;
/// How many blocks the threads make at once.
const AT_ONCE: usize = 4;
/// How far from the flight the chart's tiles are wanted at the most, m; the
/// airports beyond come from their index.
const MOST: f64 = 160_000.0;
/// How far a route's drawn legs may be from the path, m.
const ROUTE_WITHIN: f64 = 150.0;
/// The sheet's brightness by night, of the day's: so that a bright chart
/// does not dazzle. A choice.
const NIGHT: f32 = 0.28;
/// How many frames after the display was last in the picture its scenery is
/// still wanted: a glance out of the side.
const GLANCE: u64 = 600;

/// The style of the map on the flown aircraft's panel, if it has one.
pub(crate) fn style(app: &App) -> Option<&'static chart::Style> {
    match app.entries[app.entry].panel.as_ref()?.kind {
        PanelKind::Glass => Some(&chart::Style::PC21),
        PanelKind::SixPack | PanelKind::FighterSixPack | PanelKind::Jet | PanelKind::Transport | PanelKind::LightGlass => None,
    }
}

/// The chart's data about the flight.
struct Data {
    key: Key,
    near: Vec<((u32, u32), Arc<ChartTile>)>,
    all: chart::Data,
    /// The airports and towns that the map names.
    named: chart::Data,
}

/// What it depends on: the range, about where it is, which tiles have come,
/// and whether the airports' index has.
#[derive(Clone, PartialEq)]
struct Key {
    range: u64,
    cell: [i32; 2],
    tiles: Vec<(u32, u32)>,
    indexed: bool,
}

type At = (i32, i32);

/// A square of the sheet.
struct Block {
    /// What scenery it was made of.
    print: u64,
    part: Part,
}

/// The ground, north up, on the plane that touches the earth at an origin.
struct Sheet {
    id: u64,
    origin: [f64; 2],
    range: f64,
    blocks: HashMap<At, Block>,
}

enum Made {
    Data(Data),
    Block(u64, At, Block),
}

/// The route in few legs: each point's time and place.
type Legs = Vec<(f64, [f64; 2])>;

#[derive(Default)]
struct State {
    data: Option<Arc<Data>>,
    /// The key of the data on its way.
    reading: Option<Key>,
    now: Option<Sheet>,
    last: Option<Sheet>,
    making: HashSet<(u64, At)>,
    begun: u64,
    /// Which block is looked at next for scenery that has come since.
    look: usize,
    route: Option<(Rc<flightpath::Path>, Legs)>,
}

#[derive(Default)]
pub(crate) struct Display {
    state: RefCell<State>,
    come: Rc<RefCell<Vec<Result<Made, String>>>>,
    /// How many pieces have come: a still picture with another number is
    /// another picture.
    count: Cell<u64>,
    /// The frame in which the display was last in the picture.
    seen: Cell<Option<u64>>,
    /// The tiles of the ground it wants, and the frame that said so.
    ground: RefCell<Option<(u64, u64, Vec<terrain::TileId>)>>,
}

impl Display {
    pub(crate) fn print(&self) -> u64 {
        self.count.get()
    }
}

/// The blocks' and the picture's work is done at once: a still, and a
/// flight stepped by a tool.
fn at_once(app: &App) -> bool {
    app.still || app.driven
}

/// A view of the sheet's plane, north up, `size` pixels, the place given in
/// its middle.
fn view(at: [f64; 2], range: f64, size: f32, style: &chart::Style) -> chart::View {
    let screen = crate::instruments::MAP_WIDTH;
    chart::View {
        lat: at[0],
        lon: at[1],
        heading: 0.0,
        at: None,
        width_nm: style.width_nm(range) * f64::from(size / screen),
        size: [size; 2],
        text: GROUND_TEXT,
        placing: chart::Placing { up: chart::style::Up::North, across: 0.5, down: 0.5 },
    }
}

/// The view of a sheet's block.
fn block_view(origin: [f64; 2], range: f64, (i, j): At, style: &chart::Style) -> chart::View {
    chart::View { placing: chart::Placing { up: chart::style::Up::North, across: -i as f32, down: -j as f32 }, ..view(origin, range, BLOCK, style) }
}

/// The level of the ground whose samples are no farther apart than the
/// map's cells.
fn level(range: f64, style: &chart::Style) -> u8 {
    let v = view([0.0, 0.0], range, BLOCK, style);
    let cell = f64::from(GROUND_TEXT / style.relief.cells) / chart::Transform::new(&v).scale;
    (180.0 * 111_000.0 / (terrain::GRID - 1) as f64 / cell).log2().ceil().max(0.0) as u8
}

/// How far the display shows from the aircraft, m, whatever is up, with the
/// blocks beyond.
fn radius(app: &App, style: &chart::Style) -> Option<f64> {
    let screen = app.entries[app.entry].panel.as_ref()?.map()?;
    let v = view([0.0, 0.0], session::actions::map_range(&app.flight), BLOCK, style);
    Some(f64::from(corner(screen, style) + BEYOND + BLOCK) / chart::Transform::new(&v).scale)
}

/// The aircraft's pixel on a display, and how far the farthest corner is.
fn centre([x, y, w, h]: [f32; 4], style: &chart::Style) -> [f32; 2] {
    [x + w * style.placing.across, y + h * style.placing.down]
}

fn corner(rect: [f32; 4], style: &chart::Style) -> f32 {
    let [_, _, w, h] = rect;
    let (across, down) = (style.placing.across, style.placing.down);
    (w * across.max(1.0 - across)).hypot(h * down.max(1.0 - down))
}

fn wanted(app: &App) -> Option<&'static chart::Style> {
    let seen = app.cockpit_map.seen.get()?;
    style(app).filter(|_| app.frame.wrapping_sub(seen) < GLANCE)
}

/// How far from the flight its map wants the chart's tiles, m.
pub(crate) fn reach(app: &App) -> f64 {
    wanted(app).and_then(|style| radius(app, style)).map_or(0.0, |r| r.min(MOST))
}

/// The tiles of the ground under it: coarse ones, and few.
pub(crate) fn ground(app: &App, tiles: &terrain::Tiles) -> Vec<terrain::TileId> {
    let Some((style, radius)) = wanted(app).and_then(|s| Some((s, radius(app, s)?))) else { return Vec::new() };
    let range = session::actions::map_range(&app.flight);
    let mut kept = app.cockpit_map.ground.borrow_mut();
    // Asked for now and then: a frame moves the map by a fraction of a pixel.
    if let Some((when, of, ids)) = &*kept
        && *of == range.to_bits()
        && app.frame.wrapping_sub(*when) < 30
        && !at_once(app)
    {
        return ids.clone();
    }
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let mut v = view([g.lat.to_degrees(), g.lon.to_degrees()], range, BLOCK, style);
    v.width_nm = 2.0 * radius / chart::NM;
    let ids = map::under(&v, level(range, style), tiles);
    *kept = Some((app.frame, range.to_bits(), ids.clone()));
    ids
}

/// Does a piece of work aside, or in a turn of the frame's, or now.
fn work(app: &App, make: impl FnOnce() -> Made + Send + 'static) {
    let come = app.cockpit_map.come.clone();
    if at_once(app) {
        come.borrow_mut().push(Ok(make()));
        return;
    }
    platform::spawn(async move {
        if !assets::elsewhere() {
            turn::heavy().await;
        }
        let made = assets::aside(make).await;
        come.borrow_mut().push(made);
    });
}

/// Asks for the chart's data about the flight where what is there is of
/// something else.
fn read(app: &App, state: &mut State, own: [f64; 2], range: f64, style: &'static chart::Style, radius: f64) {
    let cell = own.map(|x| (x * 4.0).round() as i32);
    let reach = radius + 40_000.0;
    let key = Key { range: range.to_bits(), cell, tiles: map::come(app, own, reach.min(MOST)), indexed: app.index.is_some() };
    if state.data.as_ref().is_some_and(|d| d.key == key) || state.reading.is_some() {
        return;
    }
    state.reading = Some(key.clone());
    let near: Vec<((u32, u32), Arc<ChartTile>)> = key.tiles.iter().copied().zip(map::near(app, own, reach.min(MOST))).collect();
    let indexed = map::indexed(app, own, reach);
    let mut wide = view(own, range, crate::instruments::MAP_WIDTH, style);
    (wide.placing, wide.text) = (style.placing, TEXT);
    work(app, move || {
        let mut all = chart::tile::merge(near.iter().map(|(_, t)| &**t));
        let there: HashSet<String> = all.airports.iter().map(|a| a.ident.clone()).collect();
        all.airports.extend(indexed.airports.into_iter().filter(|a| !there.contains(&a.ident)));
        let named = chart::named(&wide, &all, &style.over(false), reach);
        Made::Data(Data { key, near, all, named })
    });
}

/// Takes what has come.
fn take(app: &App, state: &mut State) {
    for made in app.cockpit_map.come.borrow_mut().drain(..) {
        app.cockpit_map.count.set(app.cockpit_map.count.get() + 1);
        match made {
            Ok(Made::Data(data)) => {
                state.reading = None;
                state.data = Some(Arc::new(data));
            }
            Ok(Made::Block(id, at, block)) => {
                state.making.remove(&(id, at));
                if let Some(sheet) = state.now.as_mut().filter(|s| s.id == id) {
                    sheet.blocks.insert(at, block);
                }
            }
            Err(e) => panic!("the cockpit's map: {e}"),
        }
    }
}

/// Where a block is, how far round it the scenery matters, degrees, and what
/// of that has come: with another print it is another picture.
struct Under {
    middle: [f64; 2],
    reach: (f64, f64),
    near: Vec<Arc<ChartTile>>,
    print: u64,
}

fn under(app: &App, sheet: &Sheet, at: At, data: &Data, style: &chart::Style) -> Under {
    use std::hash::{Hash, Hasher};
    let t = chart::Transform::new(&block_view(sheet.origin, sheet.range, at, style));
    let middle = t.place([BLOCK / 2.0; 2]);
    // The block and what its edges are smoothed with.
    let round = view(middle, sheet.range, 1.6 * BLOCK, style);
    let reach = map::ground_reach(&round);
    let wanted: HashSet<(u32, u32)> = map::about(middle[0], middle[1], map::corner(&round)).into_iter().collect();
    let near: Vec<&((u32, u32), Arc<ChartTile>)> = data.near.iter().filter(|(at, _)| wanted.contains(at)).collect();
    let mut print = std::collections::hash_map::DefaultHasher::new();
    app.terrain.borrow().tiles.print_about_to(level(sheet.range, style), middle[0], middle[1], reach.0, reach.1).hash(&mut print);
    for k in 0..9 {
        let [lat, lon] = t.place([(k % 3) as f32 * BLOCK / 2.0, (k / 3) as f32 * BLOCK / 2.0]);
        app.geoid.height_if_there(lat, lon).is_some().hash(&mut print);
    }
    near.iter().for_each(|(at, _)| at.hash(&mut print));
    data.key.indexed.hash(&mut print);
    Under { middle, reach, near: near.into_iter().map(|(_, t)| t.clone()).collect(), print: print.finish() }
}

/// Has a block made.
fn make(app: &App, state: &mut State, at: At, under: Under, style: &'static chart::Style) {
    let (Some(sheet), Some(data)) = (&state.now, state.data.clone()) else { return };
    let (id, print, view) = (sheet.id, under.print, block_view(sheet.origin, sheet.range, at, style));
    state.making.insert((id, at));
    let ground = app.terrain.borrow().tiles.about_to(level(sheet.range, style), under.middle[0], under.middle[1], under.reach.0, under.reach.1);
    let geoid = app.geoid.clone();
    work(app, move || {
        let about = data.all.about(under.middle, under.reach.0, under.reach.1);
        let d = chart::draw(&view, &about, &map::sample(&ground, &geoid, &under.near), &style.sheet());
        let mut frame = Frame::new((BLOCK as u32, BLOCK as u32), false);
        map::put(&mut frame, &d, [0.0, 0.0, BLOCK, BLOCK], &|_, _, _| {});
        Made::Block(id, at, Block { print, part: frame.part(0) })
    });
}

/// How a sheet lies under the aircraft: its pixel there, how the way up on
/// the display is turned from the sheet's, and its scale.
struct Lie {
    own: [f32; 2],
    angle: f32,
    scale: f32,
}

fn lie(sheet: &Sheet, own: [f64; 2], heading: f64, scale: f64, style: &chart::Style) -> Lie {
    let t = chart::Transform::new(&block_view(sheet.origin, sheet.range, (0, 0), style));
    // A kilometre to the north here, on the sheet.
    let [lat, lon] = chart::Plane::new(own[0], own[1]).unproject(0.0, 1000.0);
    let (at, north) = (t.plane.project(own[0], own[1]), t.plane.project(lat, lon));
    let up = north - at;
    Lie { own: t.of_metres(at.x, at.y), angle: (-heading - up.x.atan2(up.y)) as f32, scale: (1000.0 * scale / (up.length() * t.scale)) as f32 }
}

/// The blocks within `most` pixels of the aircraft, the nearest first.
fn blocks([x, y]: [f32; 2], most: f32) -> Vec<At> {
    let (i, j) = ((x / BLOCK).floor() as i32, (y / BLOCK).floor() as i32);
    let n = (most / BLOCK).ceil() as i32;
    let off = |(i, j): At| {
        let past = |k: i32, at: f32| (k as f32 * BLOCK - at).max(at - (k + 1) as f32 * BLOCK).max(0.0);
        past(i, x).hypot(past(j, y))
    };
    let mut all: Vec<At> = (i - n..=i + n).flat_map(|i| (j - n..=j + n).map(move |j| (i, j))).filter(|&at| off(at) <= most).collect();
    all.sort_by(|a, b| off(*a).total_cmp(&off(*b)).then(a.cmp(b)));
    all
}

/// Has the sheet's blocks made, those missing first; drops those left behind.
fn keep(app: &App, state: &mut State, own: [f32; 2], most: f32, style: &'static chart::Style) {
    let Some(data) = state.data.clone() else { return };
    let now = at_once(app);
    let near = blocks(own, most);
    let Some(sheet) = &mut state.now else { return };
    let id = sheet.id;
    if sheet.blocks.len() > 2 * near.len() {
        let near: HashSet<At> = near.iter().copied().collect();
        sheet.blocks.retain(|at, _| near.contains(at));
    }
    let missing: Vec<At> = near.iter().copied().filter(|&at| !sheet.blocks.contains_key(&at) && !state.making.contains(&(id, at))).collect();
    let most = if now { usize::MAX } else if assets::elsewhere() { AT_ONCE } else { 1 };
    let whole = missing.is_empty();
    for at in missing {
        if state.making.len() >= most {
            return;
        }
        let under = under(app, state.now.as_ref().unwrap(), at, &data, style);
        make(app, state, at, under, style);
    }
    if !whole || state.making.len() >= most {
        return;
    }
    // One block is looked at, each few frames, for what has come since it was made.
    if !now && !app.frame.is_multiple_of(LOOK) {
        return;
    }
    for _ in 0..if now { near.len() } else { 1 } {
        state.look = (state.look + 1) % near.len();
        let (at, sheet) = (near[state.look], state.now.as_ref().unwrap());
        let under = under(app, sheet, at, &data, style);
        if sheet.blocks.get(&at).is_some_and(|b| b.print != under.print) {
            make(app, state, at, under, style);
        }
    }
}

/// Puts the blocks of a sheet that the display shows on it.
fn lay(frame: &mut Frame, sheet: &Sheet, lie: &Lie, rect: [f32; 4], light: f32, style: &chart::Style) {
    let [x, y, w, h] = rect;
    let [cx, cy] = centre(rect, style);
    let (sin, cos) = lie.angle.sin_cos();
    let half = 0.5 * BLOCK * std::f32::consts::SQRT_2 * lie.scale;
    let mut shown: Vec<(&At, &Block, [f32; 2])> = sheet.blocks.iter().map(|(at, block)| {
        let (dx, dy) = (((at.0 as f32 + 0.5) * BLOCK - lie.own[0]) * lie.scale, ((at.1 as f32 + 0.5) * BLOCK - lie.own[1]) * lie.scale);
        (at, block, [cx + cos * dx - sin * dy, cy + sin * dx + cos * dy])
    }).filter(|(_, _, [mx, my])| *mx > x - half && *mx < x + w + half && *my > y - half && *my < y + h + half).collect();
    shown.sort_by_key(|(at, ..)| **at);
    // Each a hair larger, so that no gap shows between two.
    for (_, block, at) in &shown {
        frame.put_sheet(&block.part, Turned { pivot: [BLOCK / 2.0; 2], angle: lie.angle, scale: 1.002 * lie.scale, at: *at, within: rect, light });
    }
}

/// A path in few legs, none farther than `ROUTE_WITHIN` from it (Douglas and
/// Peucker, "Algorithms for the reduction of the number of points required to
/// represent a digitized line or its caricature", Cartographica 10(2), 1973).
fn legs(path: &flightpath::Path) -> Legs {
    let points = path.points();
    let on: Vec<glam::DVec3> = points.iter().map(|p| sim::geodesy::to_ecef(sim::Geodetic { lat: p.lat, lon: p.lon, height: 0.0 })).collect();
    let mut keep = vec![false; points.len()];
    let mut open = vec![(0, points.len() - 1)];
    while let Some((a, b)) = open.pop() {
        (keep[a], keep[b]) = (true, true);
        let along = on[b] - on[a];
        let off = |i: usize| {
            let k = ((on[i] - on[a]).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
            on[i].distance(on[a] + along * k)
        };
        if let Some((i, far)) = (a + 1..b).map(|i| (i, off(i))).max_by(|p, q| p.1.total_cmp(&q.1))
            && far > ROUTE_WITHIN
        {
            open.extend([(a, i), (i, b)]);
        }
    }
    points.iter().zip(keep).filter(|(_, keep)| *keep).map(|(p, _)| (p.utc, [p.lat.to_degrees(), p.lon.to_degrees()])).collect()
}

/// The route to draw, and how far the end of its active leg is, m and s.
fn route(app: &App, state: &mut State) -> Option<(chart::Route, (f64, f64))> {
    let path = app.start.path.as_ref().filter(|_| app.flight.fms.available)?;
    if !state.route.as_ref().is_some_and(|(of, _)| Rc::ptr_eq(of, path)) {
        state.route = Some((path.clone(), legs(path)));
    }
    let legs = &state.route.as_ref()?.1;
    let along = app.flight.fms.along;
    let active = legs.partition_point(|(utc, _)| *utc <= along).clamp(1, legs.len() - 1);
    let (utc, [lat, lon]) = legs[active];
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let far = sim::geodesy::to_ecef(sim::Geodetic { height: 0.0, ..g }).distance(sim::geodesy::to_ecef(sim::Geodetic::from_degrees(lat, lon, 0.0)));
    Some((chart::Route { points: legs.iter().map(|(_, at)| *at).collect(), active: Some(active) }, (far, utc - along)))
}

/// How bright the sheet is: by day as it is, by night `NIGHT`, and between
/// them through the twilight.
fn light(sun: glam::Vec3, pos: glam::DVec3) -> f32 {
    let k = ((sun.dot(pos.normalize().as_vec3()) + 0.1) / 0.2).clamp(0.0, 1.0);
    NIGHT + (1.0 - NIGHT) * k * k * (3.0 - 2.0 * k)
}

/// The lines, the names and the rose over the sheet, and what goes beside
/// the map.
fn over(app: &App, state: &mut State, [w, h]: [f32; 2], [lat, lon]: [f64; 2], heading: f64, night: bool, style: &chart::Style) -> (chart::Display, Page) {
    let range = session::actions::map_range(&app.flight);
    let route = route(app, state);
    let velocity = sim::geodesy::local(app.flight.state.pos).frame.conjugate() * app.flight.state.vel;
    let track = (velocity.truncate().length() > 1.0).then(|| velocity.y.atan2(velocity.x).rem_euclid(std::f64::consts::TAU));
    let mut data = state.data.as_ref().map(|d| d.named.clone()).unwrap_or_default();
    data.route = route.as_ref().map(|(r, _)| r.clone());
    data.track = track;
    let boxes = crate::instruments::MAP_BOXES.iter().take(if data.route.is_some() { usize::MAX } else { crate::instruments::MAP_BOXES.len() - 2 });
    data.taken = boxes.map(|&[x, y, w, h]| chart::Rect { x, y, w, h }).collect();
    data.selected = app.flight.autopilot.heading.filter(|_| app.flight.autopilot.engaged);
    let view = chart::View { lat, lon, heading, at: None, width_nm: style.width_nm(range), size: [w, h], text: TEXT, placing: style.placing };
    let ranges = &session::actions::MAP_RANGES;
    let page = Page { range, longer: range < ranges[ranges.len() - 1], shorter: range > ranges[0], track, next: route.map(|(_, next)| next) };
    (chart::draw(&view, &data, &|_, _| None, &style.over(night)), page)
}

/// Draws the map on `rect` of a panel, where the aircraft's has one.
pub(crate) fn draw(app: &App, frame: &mut Frame, rect: [f32; 4], t: &sim::Telemetry, sun: glam::Vec3) -> Option<Page> {
    let (style, radius) = style(app).and_then(|s| Some((s, radius(app, s)?)))?;
    let display = &app.cockpit_map;
    display.seen.set(Some(app.frame));
    let mut state = display.state.borrow_mut();
    let state = &mut *state;
    let (own, range) = ([t.lat.to_degrees(), t.lon.to_degrees()], session::actions::map_range(&app.flight));
    let scale = f64::from(rect[2]) / (style.width_nm(range) * chart::NM);
    take(app, state);
    read(app, state, own, range, style, radius);
    let old = |s: &Sheet| s.range != range || chart::Plane::new(s.origin[0], s.origin[1]).project(own[0], own[1]).length() > FAR;
    if state.now.as_ref().is_none_or(old) {
        // Of two sheets left behind, the one that was whole stays.
        let left = state.now.take();
        if state.last.is_none() {
            state.last = left;
        }
        state.begun += 1;
        state.now = Some(Sheet { id: state.begun, origin: own, range, blocks: HashMap::new() });
        state.making.clear();
    }
    let lies = |s: &Sheet| lie(s, own, t.heading, scale, style);
    let here = lies(state.now.as_ref()?);
    let far = corner(rect, style);
    if at_once(app) {
        take(app, state);
    }
    keep(app, state, here.own, far + BEYOND, style);
    if at_once(app) {
        take(app, state);
    }
    let now = state.now.as_ref()?;
    if blocks(here.own, far).iter().all(|at| now.blocks.contains_key(at)) {
        state.last = None;
    }
    let light = light(sun, app.flight.state.pos);
    let lit = |[r, g, b, a]: [f32; 4]| [r * light, g * light, b * light, a];
    let [x, y, w, h] = rect;
    let [r, g, b] = style.palette.unknown;
    frame.rect(x, y, w, h, lit([r, g, b, 1.0]));
    let sheet = state.last.as_ref().unwrap_or(state.now.as_ref()?);
    lay(frame, sheet, &lies(sheet), rect, light, style);
    let night = light < 0.5 * (1.0 + NIGHT);
    let (d, page) = over(app, state, [w, h], own, t.heading, night, style);
    let backing = if night { style.night } else { style.palette }.halo;
    map::put(frame, &d, rect, &|frame, label, [x, y]| {
        let backing = [backing[0], backing[1], backing[2], backing[3] * label.color[3]];
        frame.rect(x - 1.5, y - 1.5, LETTERS.width(&label.text, TEXT) + 3.0, TEXT + 3.0, backing);
        LETTERS.draw(frame, x, y, TEXT, &label.text, label.color);
    });
    Some(page)
}

#[cfg(not(target_arch = "wasm32"))]
/// Whether the display is covered by blocks made of all that has come.
fn whole(app: &App, state: &State, style: &chart::Style, far: f32) -> bool {
    let (Some(sheet), Some(data), None) = (&state.now, &state.data, &state.last) else { return false };
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let own = chart::Transform::new(&block_view(sheet.origin, sheet.range, (0, 0), style)).pixel(g.lat.to_degrees(), g.lon.to_degrees());
    let made = |at: At| sheet.blocks.get(&at).is_some_and(|b| b.print == under(app, sheet, at, data, style).print);
    sheet.range == session::actions::map_range(&app.flight) && state.making.is_empty() && state.reading.is_none() && blocks(own, far).into_iter().all(made)
}

#[cfg(not(target_arch = "wasm32"))]
/// What the map shows, for tests: its range, each thing named with its kind
/// and its pixel on the display, the labels, the page's figures, and how many
/// of the sheet's blocks are there. Null where the aircraft has none.
pub(crate) fn shown(app: &App) -> serde_json::Value {
    let Some((style, rect)) = style(app).and_then(|s| Some((s, app.entries[app.entry].panel.as_ref()?.map()?))) else { return serde_json::Value::Null };
    let mut state = app.cockpit_map.state.borrow_mut();
    let g = sim::geodesy::from_ecef(app.flight.state.pos);
    let (d, page) = over(app, &mut state, [rect[2], rect[3]], [g.lat.to_degrees(), g.lon.to_degrees()], map::heading(app), false, style);
    serde_json::json!({
        "seen": app.cockpit_map.seen.get(),
        "range": page.range,
        "track": page.track,
        "next": page.next,
        "marks": d.marks.iter().map(|(kind, name, at)| serde_json::json!({"kind": kind, "name": name, "at": at})).collect::<Vec<_>>(),
        "labels": d.labels.iter().map(|l| (l.text.clone(), l.at)).collect::<Vec<_>>(),
        "blocks": state.now.as_ref().map_or(0, |s| s.blocks.len()),
        "made": app.cockpit_map.print(),
        "whole": app.map.whole() && whole(app, &state, style, corner(rect, style)),
    })
}
