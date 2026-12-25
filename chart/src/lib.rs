//! The moving map of the pause menu and of the cockpits' displays: a pure
//! function from a place, a heading, a range and a size in pixels, with the
//! map's data and a style (`style`), to a display list (`draw`). It has no GPU and no page in it. `tile` is
//! the file of the map's own data; README.md says what the map shows.
//!
//! Positions go to a plane that touches the ellipsoid in the middle of
//! the map (`Plane`), which is under the aircraft until the map is moved
//! (`moved`): east and north in metres. The plane has no
//! singularity at a pole or at the antimeridian.

pub mod moved;
pub mod place;
pub mod style;
pub mod tile;

use geodesy::{Geodetic, WGS84};
use glam::DVec3;
use style::{Names, Ranges, Up};

pub use place::Rect;
pub use style::{GOLD, Palette, Placing, Style};
pub use tile::{Airspace, Class, Road, Town, Waypoint};

/// A nautical mile, m.
pub const NM: f64 = 1852.0;

/// What kind of landing place an airport is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    Land,
    Heliport,
    Seaplane,
}

/// A runway: its two ends, [lat, lon] degrees, its width, m, and what each
/// end is called, as `31`; empty where the data does not say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Runway {
    pub ends: [[f64; 2]; 2],
    pub width: f64,
    pub names: [String; 2],
}

impl Runway {
    /// Whether a place, degrees, is on it.
    pub fn holds(&self, lat: f64, lon: f64) -> bool {
        // On a plane about the place, m: a runway is short.
        let east = 111_000.0 * lat.to_radians().cos();
        let [a, b] = self.ends.map(|[y, x]| [((x - lon + 540.0).rem_euclid(360.0) - 180.0) * east, (y - lat) * 111_000.0]);
        let along = [b[0] - a[0], b[1] - a[1]];
        let length = along[0].hypot(along[1]).max(1e-9);
        let from = -(a[0] * along[0] + a[1] * along[1]) / length;
        (0.0..=length).contains(&from) && (a[0] * along[1] - a[1] * along[0]).abs() / length <= self.width / 2.0
    }
}

/// What the map shows of an airport.
#[derive(Clone, Debug, PartialEq)]
pub struct Airport {
    /// The ICAO location indicator where it has one, else the FAA's.
    pub ident: String,
    pub name: String,
    /// Degrees, WGS 84.
    pub lat: f64,
    pub lon: f64,
    /// Whether it has a control tower; None where the data does not say.
    pub towered: Option<bool>,
    /// Whether its longest runway has a hard surface; None where the data does not say.
    pub hard: Option<bool>,
    pub runways: Vec<Runway>,
    pub site: Site,
    /// Not open to the public.
    pub private: bool,
    /// Fuel is sold there.
    pub fuel: bool,
    /// It has a rotating beacon, lit from sunset to sunrise.
    pub beacon: bool,
}

impl Airport {
    /// The longest runway's length, m.
    pub fn longest(&self) -> f64 {
        self.runways.iter().map(|r| Plane::new(r.ends[0][0], r.ends[0][1]).project(r.ends[1][0], r.ends[1][1]).length()).fold(0.0, f64::max)
    }
}

/// Everything the map draws, besides the ground.
#[derive(Clone, Debug, Default)]
pub struct Data {
    pub airports: Vec<Airport>,
    pub airspace: Vec<Airspace>,
    pub roads: Vec<Road>,
    pub towns: Vec<Town>,
    pub waypoints: Vec<Waypoint>,
    pub route: Option<Route>,
    /// The heading selected on the autopilot and the track over the ground,
    /// true, radians.
    pub selected: Option<f64>,
    pub track: Option<f64>,
    /// Where the display has something else over the map, pixels: no steady
    /// name is there.
    pub taken: Vec<Rect>,
}

impl Data {
    /// The roads, airspace and airports with something within `dlat` and
    /// `dlon` degrees of a place: what a sheet there may show.
    pub fn about(&self, [lat, lon]: [f64; 2], dlat: f64, dlon: f64) -> Data {
        // The box of some points, their longitudes from the place's.
        let near = |points: &mut dyn Iterator<Item = &[f64; 2]>| {
            let mut b = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
            for p in points {
                let (y, x) = (p[0] - lat, (p[1] - lon + 540.0).rem_euclid(360.0) - 180.0);
                b = [b[0].min(y), b[1].max(y), b[2].min(x), b[3].max(x)];
            }
            b[0] <= dlat && b[1] >= -dlat && b[2] <= dlon && b[3] >= -dlon
        };
        Data {
            airports: self.airports.iter().filter(|a| near(&mut a.runways.iter().flat_map(|r| &r.ends))).cloned().collect(),
            airspace: self.airspace.iter().filter(|a| near(&mut a.rings.iter().flatten())).cloned().collect(),
            roads: self.roads.iter().filter(|r| near(&mut r.points.iter())).cloned().collect(),
            ..Data::default()
        }
    }
}

/// A route: its points, [lat, lon] degrees, and the active leg, which ends
/// at the point of this number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub points: Vec<[f64; 2]>,
    pub active: Option<usize>,
}

/// The ground at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// Height above mean sea level, m.
    pub height: f32,
    /// How much is water, 0 to 1.
    pub water: f32,
    /// How built up it is, 0 to 1 (`tile::built_at`).
    pub built: f32,
}

/// What the map is of, and how big it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The aircraft's place, degrees.
    pub lat: f64,
    pub lon: f64,
    /// The aircraft's true heading, radians.
    pub heading: f64,
    /// The place drawn where the aircraft is until the map is moved,
    /// degrees; None for the aircraft's own (`moved`).
    pub at: Option<[f64; 2]>,
    /// Nautical miles across the map's width.
    pub width_nm: f64,
    /// The map's width and height, pixels.
    pub size: [f32; 2],
    /// The cap height of the labels, pixels: the menus' one text size.
    pub text: f32,
    /// What is up, and where the aircraft, or the place the map is moved
    /// to, is drawn: the style's.
    pub placing: Placing,
}

/// A straight piece of line, pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub color: [f32; 4],
}

/// A label: its text's top left corner, pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub at: [f32; 2],
    pub color: [f32; 4],
}

/// What a map is drawn with, in the map's pixels: x right and y down
/// from its top left corner. Drawn in the order of the fields.
#[derive(Clone, Debug, Default)]
pub struct Display {
    /// The ground: triangles, three corners each, a colour at each corner.
    pub ground: Vec<[([f32; 2], [f32; 4]); 3]>,
    pub lines: Vec<Line>,
    /// Filled shapes over the lines: symbols.
    pub fills: Vec<(Vec<[f32; 2]>, [f32; 4])>,
    pub labels: Vec<Label>,
    /// Lines over the labels.
    pub over: Vec<Line>,
    /// Where each thing the labels name is, for the tests: its kind,
    /// its name and its pixel.
    pub marks: Vec<(&'static str, String, [f32; 2])>,
    /// The rectangles of the labels as placed.
    pub rects: Vec<Rect>,
}

/// Heights of the land's bands, m above sea level.
pub const BANDS: [f32; 4] = [0.0, 300.0, 900.0, 2000.0];

/// The plane that touches the ellipsoid at a point: east and north, m.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    origin: DVec3,
    east: DVec3,
    north: DVec3,
    up: DVec3,
}

impl Plane {
    /// The plane at a latitude and longitude, degrees.
    pub fn new(lat: f64, lon: f64) -> Plane {
        let g = Geodetic::from_degrees(lat, lon, 0.0);
        let (sin_lat, cos_lat) = g.lat.sin_cos();
        let (sin_lon, cos_lon) = g.lon.sin_cos();
        Plane {
            origin: WGS84.to_ecef(g),
            east: DVec3::new(-sin_lon, cos_lon, 0.0),
            north: DVec3::new(-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat),
            up: DVec3::new(cos_lat * cos_lon, cos_lat * sin_lon, sin_lat),
        }
    }

    /// A place, degrees, as east and north, m: straight down onto the
    /// plane. Within 100 km it is within 0.1 % of the distance along the ground.
    pub fn project(&self, lat: f64, lon: f64) -> glam::DVec2 {
        let d = WGS84.to_ecef(Geodetic::from_degrees(lat, lon, 0.0)) - self.origin;
        glam::DVec2::new(d.dot(self.east), d.dot(self.north))
    }

    /// How far a place, degrees, is on this side of the earth, m: below 0
    /// more than a quarter of the way round it.
    fn up_of(&self, lat: f64, lon: f64) -> f64 {
        WGS84.to_ecef(Geodetic::from_degrees(lat, lon, 0.0)).dot(self.up)
    }

    /// The place, degrees, at east and north, m, on the ellipsoid.
    pub fn unproject(&self, east: f64, north: f64) -> [f64; 2] {
        // Down from the plane to the ellipsoid, as to a sphere of the
        // normal radius: a centimetre's error at 50 km.
        let r = WGS84.a;
        let drop = (east * east + north * north) / (2.0 * r);
        let g = WGS84.from_ecef(self.origin + self.east * east + self.north * north - self.up * drop);
        [g.lat.to_degrees(), g.lon.to_degrees()]
    }
}

/// The view's transform: places to the map's pixels and back.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub plane: Plane,
    sin: f64,
    cos: f64,
    /// Pixels a metre.
    pub scale: f64,
    /// The pixel of the view's middle (`View::middle`).
    pub centre: [f64; 2],
}

impl Transform {
    pub fn new(view: &View) -> Transform {
        let own = Plane::new(view.lat, view.lon);
        let heading = if view.placing.up == Up::North { 0.0 } else { view.heading };
        let (mut sin, mut cos) = heading.sin_cos();
        let mut plane = own;
        if let Some([lat, lon]) = view.at {
            // The way the aircraft points, carried over to the middle.
            plane = Plane::new(lat, lon);
            let up = own.east * sin + own.north * cos;
            (sin, cos) = up.dot(plane.east).atan2(up.dot(plane.north)).sin_cos();
        }
        Transform {
            plane,
            sin,
            cos,
            scale: view.size[0] as f64 / (view.width_nm * NM),
            centre: [view.size[0] as f64 * view.placing.across as f64, view.size[1] as f64 * view.placing.down as f64],
        }
    }

    /// East and north, m, as a pixel: the heading up.
    pub fn of_metres(&self, e: f64, n: f64) -> [f32; 2] {
        let right = e * self.cos - n * self.sin;
        let ahead = e * self.sin + n * self.cos;
        [(self.centre[0] + right * self.scale) as f32, (self.centre[1] - ahead * self.scale) as f32]
    }

    pub fn pixel(&self, lat: f64, lon: f64) -> [f32; 2] {
        let p = self.plane.project(lat, lon);
        self.of_metres(p.x, p.y)
    }

    /// A pixel's east and north, m.
    pub fn metres(&self, [x, y]: [f32; 2]) -> [f64; 2] {
        let right = (x as f64 - self.centre[0]) / self.scale;
        let ahead = (self.centre[1] - y as f64) / self.scale;
        [right * self.cos + ahead * self.sin, -right * self.sin + ahead * self.cos]
    }

    /// A pixel's place, degrees.
    pub fn place(&self, at: [f32; 2]) -> [f64; 2] {
        let [e, n] = self.metres(at);
        self.plane.unproject(e, n)
    }

    /// A true bearing, radians, as an angle on the map from up, clockwise.
    pub fn screen_angle(&self, bearing: f64) -> f64 {
        bearing - self.sin.atan2(self.cos)
    }
}

/// A round number of nautical miles near a quarter of the width: the
/// range ring.
pub fn ring_nm(width_nm: f64) -> f64 {
    let want = width_nm / 4.0;
    [1.0, 2.0, 2.5, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0].into_iter().min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs())).unwrap()
}

fn with_alpha(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// The length, m, from which a bridge has a chart's ticks at its ends.
const BRIDGE_TICKS: f64 = 500.0;

/// How far beyond the edges of a map that joins others its lines go, eighths of
/// the text size: more than the widest is wide.
const JOINT: f32 = 4.0;

/// The map of a view: see the crate's documentation.
pub fn draw(view: &View, data: &Data, ground: &dyn Fn(f64, f64) -> Option<Ground>, style: &Style) -> Display {
    let t = Transform::new(view);
    let (palette, layers) = (&style.palette, &style.layers);
    let mut d = Display::default();
    let [w, h] = view.size;
    let u = view.text / 8.0;
    // A line past the edge of a map that joins another is half on this one.
    let past = if style.relief.joins && layers.ground { JOINT * u } else { 0.0 };
    let bounds = Rect { x: -past, y: -past, w: w + 2.0 * past, h: h + 2.0 * past };
    if layers.ground {
        relief(&mut d, &t, view, ground, style);
    }
    // Roads, the trunks first.
    let roads = if layers.roads { &data.roads[..] } else { &[] };
    let detail = view.width_nm <= style.detail_nm;
    for road in roads.iter().filter(|r| detail && !r.motorway).chain(roads.iter().filter(|r| r.motorway)) {
        let (width, color) = if road.motorway { (1.6 * u * style.weight, palette.road) } else { (1.1 * u * style.weight, palette.trunk) };
        let points: Vec<[f32; 2]> = road.points.iter().map(|p| t.pixel(p[0], p[1])).collect();
        polyline(&mut d.lines, &points, width, color, None, &bounds);
        // A long bridge as a chart draws it: short ticks out at each end.
        let long = style.bridges && road.bridge && road.points.windows(2).map(|w| t.plane.project(w[0][0], w[0][1]).distance(t.plane.project(w[1][0], w[1][1]))).sum::<f64>() > BRIDGE_TICKS;
        if long && points.len() >= 2 {
            let n = points.len();
            for (end, next) in [(points[0], points[1]), (points[n - 1], points[n - 2])] {
                let (dx, dy) = (end[0] - next[0], end[1] - next[1]);
                let l = dx.hypot(dy).max(1e-3);
                let (ax, ay) = (dx / l, dy / l);
                for side in [-1.0f32, 1.0] {
                    let (nx, ny) = (-ay * side, ax * side);
                    let a = [end[0] + nx * 1.2 * width, end[1] + ny * 1.2 * width];
                    let b = [a[0] + (ax + nx) * 2.0 * u, a[1] + (ay + ny) * 2.0 * u];
                    polyline(&mut d.lines, &[a, b], 0.8 * u, color, None, &bounds);
                }
            }
        }
    }
    if layers.airspace {
        airspace(&mut d, &t, view, data, style, &bounds);
    }
    if layers.runways {
        runways(&mut d, &t, data, palette, &bounds, u);
    }
    if layers.route && let Some(route) = &data.route {
        self::route(&mut d, &t, view, route, palette, &bounds, u);
    }
    let centre = t.pixel(view.lat, view.lon);
    let mut labels = place::Placer::new(bounds, view.text, style.letters);
    if style.ranges == Ranges::Ring {
        range_ring(&mut d, &t, view, centre, palette, &bounds);
    }
    // The aircraft and the north mark keep clear of labels.
    if layers.aircraft {
        labels.keep_mark_clear(Rect { x: centre[0] - 12.0 * u, y: centre[1] - 12.0 * u, w: 24.0 * u, h: 24.0 * u });
    }
    if layers.north {
        north(&mut d, &mut labels, &t, view, palette);
    }
    match style.ranges {
        Ranges::Ring => range_figure(&mut d, &mut labels, &t, view, centre, palette, &bounds),
        // Under the names, which pass over its figures.
        Ranges::Rose { radius } => rose(&mut d, &t, view, data, centre, radius * w, style, &bounds),
        Ranges::None => {}
    }
    if style.names == Names::Steady {
        names(&mut d, &t, view, data, style, &bounds);
    } else {
        // In order of priority, each clear of all before it: airports, the
        // checkpoints, towns, the larger first, and the airspace's limits.
        if layers.airports {
            airports(&mut d, &mut labels, &t, data, palette, &bounds, u);
        }
        if layers.checkpoints {
            waypoints(&mut d, &mut labels, &t, data, palette, &bounds, u);
        }
        if layers.towns {
            towns(&mut d, &mut labels, &t, view, data, style, &bounds, u);
        }
        if layers.limits {
            airspace_labels(&mut d, &mut labels, &t, data, palette, &bounds);
        }
    }
    if layers.aircraft && inside(&bounds, centre, -12.0 * u) {
        // Nose up on a map that has the heading up.
        let turn = if view.placing.up == Up::North { view.heading as f32 } else { 0.0 };
        match style.aircraft {
            style::Aircraft::Solid => aircraft(&mut d, centre, turn, u, palette),
            style::Aircraft::Lines => strokes(&mut d, centre, turn, u, palette),
        }
    }
    d.rects = labels.placed;
    d
}

/// The range ring's radius, pixels, and its figure.
fn ring(t: &Transform, view: &View) -> (f32, String) {
    let ring = ring_nm(view.width_nm);
    ((ring * NM * t.scale) as f32, format!("{} NM", format_nm(ring)))
}

/// The range ring, dim.
fn range_ring(d: &mut Display, t: &Transform, view: &View, centre: [f32; 2], p: &Palette, r: &Rect) {
    let u = view.text / 8.0;
    let (radius, _) = ring(t, view);
    let ring_points: Vec<[f32; 2]> = (0..=96).map(|i| {
        let a = i as f32 / 96.0 * std::f32::consts::TAU;
        [centre[0] + radius * a.sin(), centre[1] - radius * a.cos()]
    }).collect();
    let mut ring_color = p.dim;
    ring_color[3] = 0.45;
    polyline(&mut d.lines, &ring_points, u, ring_color, Some([4.0 * u, 4.0 * u]), r);
}

/// The ring's figure where the ring crosses the lower left.
fn range_figure(d: &mut Display, labels: &mut place::Placer, t: &Transform, view: &View, centre: [f32; 2], p: &Palette, r: &Rect) {
    let u = view.text / 8.0;
    let (radius, figure) = ring(t, view);
    let a = std::f32::consts::PI * 1.25;
    let at = [centre[0] + radius * a.sin(), centre[1] - radius * a.cos()];
    let at = [at[0] - labels.width(&figure) - 2.0 * u, at[1] + 2.0 * u];
    if inside(r, at, 0.0) && inside(r, [at[0] + labels.width(&figure), at[1] + view.text], 0.0) {
        labels.fixed(d, &figure, at, p.dim);
    }
}

fn format_nm(nm: f64) -> String {
    if nm.fract() == 0.0 { format!("{nm:.0}") } else { format!("{nm}") }
}

/// The ground at a corner of the mesh: its pixel, height, water,
/// built-up land and light.
#[derive(Clone, Copy)]
struct Corner {
    at: [f32; 2],
    height: f32,
    water: f32,
    built: f32,
    light: f32,
}

impl Corner {
    fn lerp(&self, o: &Corner, t: f32) -> Corner {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Corner {
            at: [l(self.at[0], o.at[0]), l(self.at[1], o.at[1])],
            height: l(self.height, o.height),
            water: l(self.water, o.water),
            built: l(self.built, o.built),
            light: l(self.light, o.light),
        }
    }
}

/// The part of a convex polygon where `f` is at least nought.
fn part(poly: &[Corner], f: &dyn Fn(&Corner) -> f32) -> Vec<Corner> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for (k, cur) in poly.iter().enumerate() {
        let prev = &poly[(k + poly.len() - 1) % poly.len()];
        let (a, b) = (f(prev), f(cur));
        if (a >= 0.0) != (b >= 0.0) {
            out.push(prev.lerp(cur, a / (a - b)));
        }
        if b >= 0.0 {
            out.push(*cur);
        }
    }
    if out.len() < 3 { Vec::new() } else { out }
}

/// Where `f` is nought across a convex polygon, if it is.
fn crossing(poly: &[Corner], f: &dyn Fn(&Corner) -> f32) -> Option<([f32; 2], [f32; 2])> {
    let mut found = Vec::with_capacity(2);
    for (k, cur) in poly.iter().enumerate() {
        let prev = &poly[(k + poly.len() - 1) % poly.len()];
        let (a, b) = (f(prev), f(cur));
        if (a >= 0.0) != (b >= 0.0) {
            found.push(prev.lerp(cur, a / (a - b)).at);
        }
    }
    (found.len() == 2).then(|| (found[0], found[1]))
}

/// A convex polygon as triangles, a colour at each corner from `color`.
fn fan(d: &mut Display, poly: &[Corner], color: &dyn Fn(&Corner) -> [f32; 3]) {
    for k in 1..poly.len().saturating_sub(1) {
        let v = |c: &Corner| (c.at, with_alpha(color(c), 1.0));
        d.ground.push([v(&poly[0]), v(&poly[k]), v(&poly[k + 1])]);
    }
}

fn lit(c: [f32; 3], light: f32, [still, by]: [f32; 2]) -> [f32; 3] {
    c.map(|v| (v * (still + by * light)).min(1.0))
}

/// The ground as a mesh on the map's own grid, so it needs no clipping
/// and turns with the heading for nothing. Each cell is cut where the
/// water, the built-up land and the bands of height change, so each
/// has a definite edge, and a line is drawn on each edge. The land is
/// lit from the map's upper left.
fn relief(d: &mut Display, t: &Transform, view: &View, ground: &dyn Fn(f64, f64) -> Option<Ground>, style: &Style) {
    let (p, how) = (&style.palette, &style.relief);
    let [w, h] = view.size;
    let u = view.text / 8.0 * style.weight;
    let cell = (view.text / how.cells).max(how.least);
    let (nx, ny) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
    let (sx, sy) = (w / nx as f32, h / ny as f32);
    let metres = (sx as f64 / t.scale) as f32;
    let reach = ((150.0 / metres).round() as usize).clamp(1, 4);
    let wide = ((300.0 / metres).round() as usize).clamp(1, 8);
    // The cells beyond each edge that the smoothing and the light of those
    // on the map need, where another map is to join there.
    let apron = if how.joins { 2 * reach.max(wide) + 1 } else { 0 };
    let (cells_x, cells_y) = (apron..apron + nx, apron..apron + ny);
    let (nx, ny) = (nx + 2 * apron, ny + 2 * apron);
    let place = |i: usize, j: usize| [(i as f32 - apron as f32) * sx, (j as f32 - apron as f32) * sy];
    let samples: Vec<Option<Ground>> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| place(i, j)))
        .map(|at| {
            let [lat, lon] = t.place(at);
            ground(lat, lon)
        })
        .collect();
    let at = |i: usize, j: usize| samples[j * (nx + 1) + i];
    let height = |i: usize, j: usize| at(i, j).map_or(0.0, |g| g.height.max(0.0));
    // The water smoothed over about 300 m, twice, so that the shore is a
    // clean line and not the steps of the tiles' grid of water.
    let mut water: Vec<f32> = samples.iter().map(|g| g.map_or(0.0, |g| g.water)).collect();
    for _ in 0..2 {
        water = box_blur(&water, nx + 1, ny + 1, reach);
    }
    // The built-up land likewise over about 600 m, half its grid's cell
    // (`tile::BUILT`), so that its edge does not show the cells' corners.
    let mut built: Vec<f32> = samples.iter().map(|g| g.map_or(0.0, |g| g.built)).collect();
    for _ in 0..2 {
        built = box_blur(&built, nx + 1, ny + 1, wide);
    }
    let light = glam::Vec3::new(-1.0, 1.0, 1.4).normalize();
    let corners: Vec<Option<Corner>> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| (i, j)))
        .map(|(i, j)| {
            let g = at(i, j)?;
            let dx = (height((i + 1).min(nx), j) - height(i.saturating_sub(1), j)) / (2.0 * metres);
            let dy = (height(i, (j + 1).min(ny)) - height(i, j.saturating_sub(1))) / (2.0 * metres);
            // y is down on the map.
            let n = glam::Vec3::new(-how.steeper * dx, how.steeper * dy, 1.0).normalize();
            let shade = (n.dot(light) / glam::Vec3::Z.dot(light)).clamp(0.25, 1.7);
            Some(Corner { at: place(i, j), height: g.height.max(0.0), water: water[j * (nx + 1) + i], built: built[j * (nx + 1) + i], light: shade })
        })
        .collect();
    let corner = |i: usize, j: usize| corners[j * (nx + 1) + i];
    let mut lines = Vec::new();
    for j in cells_y {
        for i in cells_x.clone() {
            let quad = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)];
            for tri in [[quad[0], quad[1], quad[2]], [quad[2], quad[1], quad[3]]] {
                let Some(tri) = tri.iter().map(|&(i, j)| corner(i, j)).collect::<Option<Vec<Corner>>>() else {
                    let blank: Vec<Corner> = tri.iter().map(|&(i, j)| Corner { at: place(i, j), height: 0.0, water: 0.0, built: 0.0, light: 1.0 }).collect();
                    fan(d, &blank, &|_| p.unknown);
                    continue;
                };
                let wet = |c: &Corner| c.water - 0.5;
                let built = |c: &Corner| c.built - 0.5;
                fan(d, &part(&tri, &wet), &|_| p.water);
                let land = part(&tri, &|c| -wet(c) - 1e-6);
                if land.is_empty() {
                    continue;
                }
                if let Some(s) = crossing(&tri, &wet) {
                    lines.push((s, 1.2 * u, p.shore));
                }
                fan(d, &part(&land, &built), &|c| lit(p.built, c.light, how.shade));
                let open = part(&land, &|c| -built(c) - 1e-6);
                for k in 0..BANDS.len() {
                    let low = BANDS[k];
                    let band = part(&open, &|c| c.height - low);
                    let band = match BANDS.get(k + 1) {
                        Some(&high) => part(&band, &|c| high - c.height - 1e-6),
                        None => band,
                    };
                    fan(d, &band, &|c| lit(p.land[k], c.light, how.shade));
                }
                if let Some(s) = crossing(&land, &built) {
                    lines.push((s, 0.9 * u, p.edge));
                }
                for &level in &BANDS[1..] {
                    if let Some(s) = crossing(&land, &|c| c.height - level) {
                        lines.push((s, 0.7 * u, p.contour));
                    }
                }
            }
        }
    }
    // Contours first, then the edges of towns, then the shore.
    lines.sort_by(|a, b| a.1.total_cmp(&b.1));
    for ((a, b), width, color) in lines {
        d.lines.push(Line { a, b, width, color });
    }
}

/// The mean over a square `reach` each way, along the rows, then the columns.
fn box_blur(v: &[f32], w: usize, h: usize, reach: usize) -> Vec<f32> {
    let pass = |v: &[f32], step: usize, along: usize, across: usize| -> Vec<f32> {
        let mut out = vec![0.0; v.len()];
        for k in 0..across {
            let base = if step == 1 { k * w } else { k };
            for i in 0..along {
                let (a, b) = (i.saturating_sub(reach), (i + reach).min(along - 1));
                let sum: f32 = (a..=b).map(|m| v[base + m * step]).sum();
                out[base + i * step] = sum / (b - a + 1) as f32;
            }
        }
        out
    };
    let rows = pass(v, 1, w, h);
    pass(&rows, w, h, w)
}

/// A segment clipped to a rectangle (Liang and Barsky).
pub fn clip_segment(a: [f32; 2], b: [f32; 2], r: &Rect) -> Option<([f32; 2], [f32; 2])> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-dx, a[0] - r.x), (dx, r.x + r.w - a[0]), (-dy, a[1] - r.y), (dy, r.y + r.h - a[1])] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let s = q / p;
            if p < 0.0 { t0 = t0.max(s) } else { t1 = t1.min(s) }
        }
    }
    (t0 <= t1).then(|| ([a[0] + dx * t0, a[1] + dy * t0], [a[0] + dx * t1, a[1] + dy * t1]))
}

/// A line through points, clipped to `r`; dashed `[on, off]` pixels
/// if asked, the dashes in step along the whole line.
pub fn polyline(out: &mut Vec<Line>, points: &[[f32; 2]], width: f32, color: [f32; 4], dash: Option<[f32; 2]>, r: &Rect) {
    let mut along = 0.0f32;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length < 1e-3 {
            continue;
        }
        let pieces: Vec<(f32, f32)> = match dash {
            None => vec![(0.0, 1.0)],
            Some([on, off]) => {
                let period = on + off;
                let mut pieces = Vec::new();
                let mut s = -(along % period);
                while s < length {
                    let (s0, s1) = (s.max(0.0), (s + on).min(length));
                    if s1 > s0 {
                        pieces.push((s0 / length, s1 / length));
                    }
                    s += period;
                }
                pieces
            }
        };
        along += length;
        for (s0, s1) in pieces {
            let p = |s: f32| [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
            if let Some((p0, p1)) = clip_segment(p(s0), p(s1), r) {
                out.push(Line { a: p0, b: p1, width, color });
            }
        }
    }
}

fn airspace(d: &mut Display, t: &Transform, view: &View, data: &Data, style: &Style, r: &Rect) {
    let p = &style.palette;
    let reach = view.size[0].hypot(view.size[1]) as f64 / t.scale;
    let u = view.text / 8.0 * style.weight;
    for a in &data.airspace {
        let (color, width, dash) = match a.class {
            Class::B => (p.blue, 1.25 * u, None),
            Class::C => (p.magenta, 1.25 * u, None),
            Class::D if view.width_nm > style.detail_nm => continue,
            Class::D => (p.blue, 1.0 * u, Some([4.0 * u, 3.0 * u])),
            // Class E surface areas are proposed, not drawn.
            Class::E => continue,
        };
        for ring in &a.rings {
            if !ring.iter().any(|q| t.plane.project(q[0], q[1]).length() < reach + 5.0 * NM) {
                continue;
            }
            let mut points: Vec<[f32; 2]> = ring.iter().map(|q| t.pixel(q[0], q[1])).collect();
            if points.first() != points.last()
                && let Some(&first) = points.first()
            {
                points.push(first);
            }
            polyline(&mut d.lines, &points, width, color, dash, r);
        }
    }
}

/// A point `x` right and `y` down of `c`, turned about it.
fn turned(c: [f32; 2], turn: f32, [x, y]: [f32; 2]) -> [f32; 2] {
    if turn == 0.0 {
        return [c[0] + x, c[1] + y];
    }
    let (sin, cos) = turn.sin_cos();
    [c[0] + cos * x - sin * y, c[1] + sin * x + cos * y]
}

/// The aircraft as three strokes on a pale edge.
fn strokes(d: &mut Display, c: [f32; 2], turn: f32, u: f32, p: &Palette) {
    let parts = [[[0.0, -8.0], [0.0, 8.0]], [[-9.0, -1.5], [9.0, -1.5]], [[-4.0, 7.0], [4.0, 7.0]]];
    for (more, color) in [(1.8 * u, p.halo), (0.0, p.aircraft)] {
        for part in parts {
            let [a, b] = part.map(|q: [f32; 2]| turned(c, turn, [q[0] * u, q[1] * u]));
            d.over.push(Line { a, b, width: 1.7 * u + more, color });
        }
    }
}

/// The aircraft: a small aeroplane on a dark edge.
fn aircraft(d: &mut Display, c: [f32; 2], turn: f32, u: f32, p: &Palette) {
    let shape = |k: f32| -> Vec<Vec<[f32; 2]>> {
        let s = u * k * 1.5;
        let at = |x: f32, y: f32| [c[0] + x * s, c[1] + y * s];
        vec![
            // Fuselage.
            vec![at(-0.9, -7.0), at(0.9, -7.0), at(0.9, 6.0), at(-0.9, 6.0)],
            // Wings.
            vec![at(-7.5, -1.5), at(7.5, -1.5), at(7.5, 0.5), at(-7.5, 0.5)],
            // Tail.
            vec![at(-3.0, 4.5), at(3.0, 4.5), at(3.0, 6.0), at(-3.0, 6.0)],
        ]
    };
    let spun = |part: Vec<[f32; 2]>| if turn == 0.0 { part } else { part.iter().map(|q| turned(c, turn, [q[0] - c[0], q[1] - c[1]])).collect() };
    for part in shape(1.0) {
        let grown: Vec<[f32; 2]> = {
            let cx = part.iter().map(|q| q[0]).sum::<f32>() / 4.0;
            let cy = part.iter().map(|q| q[1]).sum::<f32>() / 4.0;
            part.iter().map(|q| [q[0] + (q[0] - cx).signum() * u, q[1] + (q[1] - cy).signum() * u]).collect()
        };
        d.fills.push((spun(grown), p.halo));
    }
    for part in shape(1.0) {
        d.fills.push((spun(part), p.aircraft));
    }
}

/// North: a mark and an N on a circle about the aircraft, inside the map.
fn north(d: &mut Display, labels: &mut place::Placer, t: &Transform, view: &View, p: &Palette) {
    let u = view.text / 8.0;
    let a = t.screen_angle(0.0) as f32;
    let (sin, cos) = (a.sin(), a.cos());
    let [w, h] = view.size;
    let c = [t.centre[0] as f32, t.centre[1] as f32];
    // As far out as the map allows in that direction, less a margin.
    let margin = 14.0 * u;
    let mut reach = f32::INFINITY;
    if sin > 1e-4 { reach = reach.min((w - margin - c[0]) / sin) }
    if sin < -1e-4 { reach = reach.min((margin - c[0]) / sin) }
    if cos > 1e-4 { reach = reach.min((c[1] - margin) / cos) }
    if cos < -1e-4 { reach = reach.min((c[1] - (h - margin)) / cos) }
    let at = [c[0] + reach * sin, c[1] - reach * cos];
    let tip = [at[0] + 5.0 * u * sin, at[1] - 5.0 * u * cos];
    let side = [cos, sin];
    let base = |k: f32| [at[0] - side[0] * 3.5 * u * k, at[1] - side[1] * 3.5 * u * k];
    d.fills.push((vec![tip, base(1.0), base(-1.0)], p.ink));
    let n = "N";
    let nw = labels.width(n);
    let ln = [at[0] - nw / 2.0 - 6.0 * u * sin, at[1] - view.text / 2.0 + 6.0 * u * cos];
    labels.fixed(d, n, ln, p.ink);
    labels.keep_mark_clear(Rect { x: at[0] - 6.0 * u, y: at[1] - 6.0 * u, w: 12.0 * u, h: 12.0 * u });
}

fn circle_points(c: [f32; 2], r: f32, n: usize) -> Vec<[f32; 2]> {
    (0..=n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        [c[0] + r * a.cos(), c[1] + r * a.sin()]
    }).collect()
}

fn inside(r: &Rect, q: [f32; 2], margin: f32) -> bool {
    q[0] >= r.x + margin && q[0] <= r.x + r.w - margin && q[1] >= r.y + margin && q[1] <= r.y + r.h - margin
}

fn disc(c: [f32; 2], r: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        [c[0] + r * a.cos(), c[1] + r * a.sin()]
    }).collect()
}

/// A bar from `a` to `b`, `half` wide each side: four corners.
fn bar(a: [f32; 2], b: [f32; 2], half: f32) -> Vec<[f32; 2]> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy).max(1e-3);
    let (nx, ny) = (-dy / l * half, dx / l * half);
    vec![[a[0] + nx, a[1] + ny], [b[0] + nx, b[1] + ny], [b[0] - nx, b[1] - ny], [a[0] - nx, a[1] - ny]]
}

/// A five-pointed star, `r` to its points, one point up.
fn star(c: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    (0..10).map(|i| {
        let a = i as f32 * std::f32::consts::PI / 5.0;
        let k = if i % 2 == 0 { r } else { 0.42 * r };
        [c[0] + k * a.sin(), c[1] - k * a.cos()]
    }).collect()
}

/// The longest runway, in feet, that a chart draws inside the airport's
/// disc; a longer one is drawn to scale (FAA Chart Users' Guide,
/// effective 9 July 2026, VFR Terms and Symbols, Airports, p. 14).
const PATTERN_FT: f64 = 8069.0;

/// How many times the disc's radius a runway is long on the map from
/// where it is drawn to scale: a choice, one and a half discs.
const TO_SCALE: f32 = 3.0;

/// A chart's airport symbols (FAA Chart Users' Guide, effective 9 July
/// 2026, VFR Terms and Symbols, Airports, pp. 14 and 23):
///
/// - a hard runway to 8069 ft: a filled disc, the runways cut out of it
///   in their true directions;
/// - a longer one: the runways outlined to scale;
/// - one that the map is close enough to draw larger than its disc: the
///   same, and each end has its number;
/// - another surface: an open circle; a heliport an H in it, a seaplane
///   base an anchor, a private field an R;
/// - fuel: four ticks round the symbol; a rotating beacon: a star on top;
/// - blue with a control tower, magenta without.
///
/// The more important first; one that would cover another is left out.
fn airports(d: &mut Display, labels: &mut place::Placer, t: &Transform, data: &Data, p: &Palette, r: &Rect, u: f32) {
    let mut order: Vec<(&Airport, f64)> = data.airports.iter().map(|a| (a, a.longest())).collect();
    let rank = |a: &Airport| (a.private, a.site != Site::Land, a.towered != Some(true));
    order.sort_by(|a, b| rank(a.0).cmp(&rank(b.0)).then(b.1.total_cmp(&a.1)).then(a.0.ident.cmp(&b.0.ident)));
    let radius = 9.0 * u;
    let cut = [p.halo[0], p.halo[1], p.halo[2], 1.0];
    for (a, longest) in order {
        let c = t.pixel(a.lat, a.lon);
        if !inside(r, c, 2.0 * u) {
            continue;
        }
        let color = if a.towered == Some(true) { p.blue } else { p.magenta };
        let ends: Vec<[[f32; 2]; 2]> = a.runways.iter().map(|w| [t.pixel(w.ends[0][0], w.ends[0][1]), t.pixel(w.ends[1][0], w.ends[1][1])]).collect();
        let hard = a.site == Site::Land && !a.private && a.hard != Some(false) && !ends.is_empty();
        let scaled = (longest * t.scale) as f32;
        let long = hard && (longest > PATTERN_FT * 0.3048 || scaled > TO_SCALE * radius);
        let symbol = if long {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
            for q in ends.iter().flatten() {
                (x0, y0, x1, y1) = (x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1]));
            }
            Rect { x: x0 - 2.0 * u, y: y0 - 2.0 * u, w: x1 - x0 + 4.0 * u, h: y1 - y0 + 4.0 * u }
        } else {
            let s = radius + if a.fuel { 0.5 * radius } else { 0.0 };
            Rect { x: c[0] - s, y: c[1] - s, w: 2.0 * s, h: 2.0 * s }
        };
        if !labels.clear_of(&symbol) {
            continue;
        }
        if long {
            for (w, e) in a.runways.iter().zip(&ends) {
                let half = ((w.width * t.scale) as f32 / 2.0).max(1.2 * u);
                let outline = bar(e[0], e[1], half);
                let mut fill = color;
                fill[3] = 0.3;
                d.fills.push((outline.clone(), fill));
                let mut ring = outline;
                ring.push(ring[0]);
                polyline(&mut d.lines, &ring, 1.1 * u, color, None, r);
            }
        } else if hard {
            d.fills.push((disc(c, radius, 32), color));
            // The runways about their middle, the longest across most of the disc.
            let n = ends.len() as f32 * 2.0;
            let mid = [ends.iter().map(|e| e[0][0] + e[1][0]).sum::<f32>() / n, ends.iter().map(|e| e[0][1] + e[1][1]).sum::<f32>() / n];
            let reach = ends.iter().flatten().map(|q| (q[0] - mid[0]).hypot(q[1] - mid[1])).fold(1e-3, f32::max);
            let k = 0.72 * radius / reach;
            let at = |q: [f32; 2]| [c[0] + (q[0] - mid[0]) * k, c[1] + (q[1] - mid[1]) * k];
            for e in &ends {
                d.fills.push((bar(at(e[0]), at(e[1]), 0.12 * radius), cut));
            }
        } else {
            let ring = circle_points(c, 0.8 * radius, 32);
            polyline(&mut d.lines, &ring, 1.4 * u, color, None, r);
            let letter = match (a.site, a.private) {
                (Site::Heliport, _) => Some("H"),
                (Site::Land, true) => Some("R"),
                _ => None,
            };
            if let Some(letter) = letter {
                let size = view_text(u);
                d.labels.push(Label { text: letter.into(), at: [c[0] - 7.0 * size / 16.0, c[1] - size / 2.0], color });
            }
            if a.site == Site::Seaplane {
                // An anchor: a shank, a stock, and arms curved up.
                let s = 0.5 * radius;
                polyline(&mut d.lines, &[[c[0], c[1] - s], [c[0], c[1] + s]], 1.2 * u, color, None, r);
                polyline(&mut d.lines, &[[c[0] - 0.5 * s, c[1] - 0.55 * s], [c[0] + 0.5 * s, c[1] - 0.55 * s]], 1.2 * u, color, None, r);
                let arc: Vec<[f32; 2]> = (0..=12).map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 12.0;
                    [c[0] - 0.75 * s * a.cos(), c[1] + 0.25 * s + 0.75 * s * a.sin()]
                }).collect();
                polyline(&mut d.lines, &arc, 1.2 * u, color, None, r);
            }
        }
        if a.fuel && !long {
            for k in 0..4 {
                let ang = k as f32 * std::f32::consts::FRAC_PI_2;
                let (sn, cs) = (ang.sin(), ang.cos());
                let inner = if hard { radius } else { 0.8 * radius };
                let q0 = [c[0] + sn * (inner - 0.5 * u), c[1] - cs * (inner - 0.5 * u)];
                let q1 = [c[0] + sn * (inner + 0.4 * radius), c[1] - cs * (inner + 0.4 * radius)];
                d.fills.push((bar(q0, q1, 0.12 * radius), color));
            }
        }
        if a.beacon {
            let top = [(symbol.x + symbol.w / 2.0), symbol.y + 0.15 * radius];
            d.fills.push((star(top, 0.42 * radius), color));
        }
        if long && scaled > TO_SCALE * radius {
            // Each end's number beyond it, on the runway's line.
            for (w, [p0, p1]) in a.runways.iter().zip(&ends) {
                for (name, end, other) in [(&w.names[0], p0, p1), (&w.names[1], p1, p0)] {
                    let (dx, dy) = (end[0] - other[0], end[1] - other[1]);
                    let l = dx.hypot(dy).max(1e-3);
                    let (wide, out) = (labels.width(name), 0.5 * labels.size);
                    // From the end to the middle of the name's box.
                    let reach = out + 0.5 * (wide * (dx / l).abs() + labels.size * (dy / l).abs());
                    let at = [end[0] + dx / l * reach - 0.5 * wide, end[1] + dy / l * reach - 0.5 * labels.size];
                    if !name.is_empty() {
                        labels.fixed_if_free(d, name, at, p.ink);
                    }
                }
            }
        }
        labels.keep_clear(symbol);
        labels.place(d, &a.ident, symbol, color);
        d.marks.push(("airport", a.ident.clone(), c));
    }
}

/// The text size from the map's unit: a unit is an eighth of it.
fn view_text(u: f32) -> f32 {
    8.0 * u
}

/// Towns: a dot and the name, the larger first. At a wider range, only
/// the larger.
#[allow(clippy::too_many_arguments)]
fn towns(d: &mut Display, labels: &mut place::Placer, t: &Transform, view: &View, data: &Data, style: &Style, r: &Rect, u: f32) {
    let p = &style.palette;
    let least = (view.width_nm * style.town) as u32;
    let mut order: Vec<&Town> = data.towns.iter().filter(|town| town.population >= least).collect();
    order.sort_by(|a, b| b.population.cmp(&a.population).then(a.name.cmp(&b.name)));
    for town in order {
        let c = t.pixel(town.lat, town.lon);
        if !inside(r, c, 2.0 * u) {
            continue;
        }
        let dot = Rect { x: c[0] - 1.5 * u, y: c[1] - 1.5 * u, w: 3.0 * u, h: 3.0 * u };
        let color = if town.population >= 100_000 { p.ink } else { p.dim };
        if labels.clear_of(&dot) && labels.place(d, &town.name, dot, color) {
            labels.keep_clear(dot);
            d.fills.push((vec![[dot.x, dot.y], [dot.x + dot.w, dot.y], [dot.x + dot.w, dot.y + dot.h], [dot.x, dot.y + dot.h]], color));
            d.marks.push(("town", town.name.clone(), c));
        }
    }
}

/// Each sector's ceiling over its floor in hundreds of feet, a chart's
/// "100/40", inside the sector where there is room.
fn airspace_labels(d: &mut Display, labels: &mut place::Placer, t: &Transform, data: &Data, p: &Palette, r: &Rect) {
    for a in data.airspace.iter() {
        let color = match a.class {
            Class::B | Class::D => p.blue,
            Class::C => p.magenta,
            Class::E => continue,
        };
        let text = a.limits();
        let rings: Vec<Vec<[f32; 2]>> = a.rings.iter().map(|ring| ring.iter().map(|q| t.pixel(q[0], q[1])).collect()).collect();
        let Some(spot) = place::inside_spot(&rings, r, labels.width(&text), labels.size) else { continue };
        labels.fixed_if_free(d, &text, spot, color);
    }
}

/// The named VFR checkpoints: a chart's flag at the place and the name.
fn waypoints(d: &mut Display, labels: &mut place::Placer, t: &Transform, data: &Data, p: &Palette, r: &Rect, u: f32) {
    for w in &data.waypoints {
        let Some(name) = w.name.as_deref() else { continue };
        let c = t.pixel(w.lat, w.lon);
        if !inside(r, c, 8.0 * u) {
            continue;
        }
        let top = [c[0] + 1.2 * u, c[1] - 8.0 * u];
        let symbol = Rect { x: c[0] - 1.0 * u, y: top[1] - 0.5 * u, w: 7.5 * u, h: 9.0 * u };
        let color = p.checkpoint;
        if labels.clear_of(&symbol) && labels.place(d, name, symbol, color) {
            labels.keep_clear(symbol);
            d.fills.push((bar(c, top, 0.45 * u), color));
            d.fills.push((vec![top, [top[0] + 5.5 * u, top[1] + 1.6 * u], [top[0], top[1] + 3.2 * u]], color));
            d.marks.push(("waypoint", name.to_string(), c));
        }
    }
}

/// The hard runways to scale, dark, no narrower than reads.
fn runways(d: &mut Display, t: &Transform, data: &Data, p: &Palette, r: &Rect, u: f32) {
    for a in data.airports.iter().filter(|a| a.site == Site::Land && a.hard != Some(false)) {
        for w in &a.runways {
            let ends = w.ends.map(|e| t.pixel(e[0], e[1]));
            polyline(&mut d.lines, &ends, ((w.width * t.scale) as f32).max(1.6 * u), p.ink, None, r);
        }
    }
}

/// The longest piece of a route's leg drawn as a straight line, m: half of
/// it is 200 m off the great circle.
const PIECE: f64 = 100_000.0;

/// The route on a dark edge, the active leg over the rest.
fn route(d: &mut Display, t: &Transform, view: &View, route: &Route, p: &Palette, r: &Rect, u: f32) {
    let reach = view.size[0].hypot(view.size[1]) as f64 / t.scale;
    // Each leg in short pieces along the earth, and only those that may
    // cross the map: a plane that touches the earth here says nothing of the
    // other side of it.
    let on_earth = |q: &[f64; 2]| WGS84.to_ecef(Geodetic::from_degrees(q[0], q[1], 0.0));
    let mut legs: Vec<(usize, [[f32; 2]; 2])> = Vec::new();
    for (i, w) in route.points.windows(2).enumerate() {
        let [from, to] = [on_earth(&w[0]), on_earth(&w[1])];
        let pieces = (from.distance(to) / PIECE).ceil().max(1.0);
        let at = |k: f64| {
            let g = WGS84.from_ecef(if k == 0.0 { from } else if k == pieces { to } else { (from + (to - from) * k / pieces).normalize() * WGS84.a });
            let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
            (t.plane.up_of(lat, lon) > 0.0, t.plane.project(lat, lon))
        };
        let mut a = at(0.0);
        for k in 1..=pieces as usize {
            let b = at(k as f64);
            let along = b.1 - a.1;
            let nearest = (-a.1.dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
            if a.0 && b.0 && (a.1 + along * nearest).length() < reach {
                legs.push((i + 1, [t.of_metres(a.1.x, a.1.y), t.of_metres(b.1.x, b.1.y)]));
            }
            a = b;
        }
    }
    let edge = [0.04, 0.05, 0.07, 1.0];
    for (width, active_too, color) in [(3.4, true, edge), (1.8, false, p.route)] {
        for (end, leg) in &legs {
            if active_too || Some(*end) != route.active {
                polyline(&mut d.lines, leg, width * u, color, None, r);
            }
        }
    }
    for (_, leg) in legs.iter().filter(|(end, _)| Some(*end) == route.active) {
        polyline(&mut d.lines, leg, 2.0 * u, p.active, None, r);
        d.marks.push(("active", String::new(), leg[1]));
    }
}

/// The compass rose about the aircraft, `radius` pixels: its marks each ten
/// degrees, its figures each thirty; a ring of dots at half its range, with
/// its figure; the lubber line, the selected heading and the track.
#[allow(clippy::too_many_arguments)]
fn rose(d: &mut Display, t: &Transform, view: &View, data: &Data, c: [f32; 2], radius: f32, style: &Style, r: &Rect) {
    let (p, u, size) = (&style.palette, view.text / 8.0, view.text);
    let at = |a: f32, r: f32| [c[0] + r * a.sin(), c[1] - r * a.cos()];
    let mut text = |s: &str, middle: [f32; 2], color| {
        let wide = place::width(s, size, style.letters);
        d.labels.push(Label { text: s.into(), at: [middle[0] - wide / 2.0, middle[1] - size / 2.0], color });
    };
    for deg in (0..360).step_by(30) {
        let name = match deg {
            0 => "N".to_string(),
            90 => "E".into(),
            180 => "S".into(),
            270 => "W".into(),
            _ => (deg / 10).to_string(),
        };
        text(&name, at(t.screen_angle((deg as f64).to_radians()) as f32, radius - 10.0 * u), p.ink);
    }
    let half = (radius as f64 / t.scale / NM / 2.0 * 100.0).round() / 100.0;
    // Right of the ring, where it is level with the aircraft.
    let figure = format_nm(half);
    let wide = place::width(&figure, size, style.letters);
    text(&figure, [c[0] + radius / 2.0 + 3.0 * u + wide / 2.0, c[1]], p.ink);
    let mut marks = Vec::new();
    for deg in (0..360).step_by(10) {
        let a = t.screen_angle((deg as f64).to_radians()) as f32;
        let inner = if deg % 30 == 0 { 5.0 } else { 3.0 };
        marks.push((at(a, radius - inner * u), at(a, radius), 1.1 * u, p.ink));
    }
    for i in 0..48 {
        let a = i as f32 / 48.0 * std::f32::consts::TAU;
        marks.push((at(a, radius / 2.0), at(a + 0.02, radius / 2.0), 1.2 * u, p.ink));
    }
    // The heading's mark, outside the rose.
    let nose = view.heading;
    let tick = |bearing: f64, from: f32, to: f32| {
        let a = t.screen_angle(bearing) as f32;
        (at(a, from), at(a, to))
    };
    let (a, b) = tick(nose, radius + 1.0 * u, radius + 6.0 * u);
    marks.push((a, b, 1.8 * u, p.ink));
    if let Some(selected) = data.selected {
        // Two posts on the rose, the autopilot's heading between them.
        let a = t.screen_angle(selected) as f32;
        let beside = |k: f32, r: f32| {
            let q = at(a, r);
            [q[0] + k * a.cos(), q[1] + k * a.sin()]
        };
        for k in [-3.0 * u, 3.0 * u] {
            marks.push((beside(k, radius), beside(k, radius + 5.0 * u), 1.8 * u, p.selected));
        }
        marks.push((beside(-3.0 * u, radius), beside(3.0 * u, radius), 1.8 * u, p.selected));
    }
    if let Some(track) = data.track {
        // A diamond on the rose.
        let a = t.screen_angle(track) as f32;
        let q = at(a, radius);
        let s = 3.2 * u;
        let points = [[q[0], q[1] - s], [q[0] + s, q[1]], [q[0], q[1] + s], [q[0] - s, q[1]]];
        for k in 0..4 {
            marks.push((points[k], points[(k + 1) % 4], 1.2 * u, p.ink));
        }
    }
    for (a, b, width, color) in marks {
        if let Some((a, b)) = clip_segment(a, b, r) {
            d.lines.push(Line { a, b, width, color });
        }
    }
    d.marks.push(("ring", figure, [c[0] + radius / 2.0, c[1]]));
}

/// An airport or a town whose name stays beside it at every heading.
struct Item<'a> {
    kind: &'static str,
    name: &'a str,
    place: [f64; 2],
    /// The symbol's radius, and how far right of its middle the name
    /// goes, pixels.
    radius: f32,
    right: f32,
    color: [f32; 4],
}

/// The space between a symbol and its name, and between two of them, text
/// sizes.
const GAP: f32 = 0.25;

/// The airports and towns with a name on a map of this range (`Names::Steady`),
/// the more important first. It does not go with where the view is, nor with
/// the heading.
fn steady<'a>(scale: f64, view: &View, data: &'a Data, style: &Style) -> Vec<Item<'a>> {
    let (p, u) = (&style.palette, view.text / 8.0);
    let item = |kind, name: &'a str, lat, lon, radius: f32, color| Item { kind, name, place: [lat, lon], radius, right: radius + GAP * view.text + place::width(name, view.text, style.letters), color };
    let mut items: Vec<Item> = Vec::new();
    if style.layers.airports {
        let mut order: Vec<(&Airport, f64)> = data.airports.iter().filter(|a| a.site == Site::Land && !a.private && a.hard != Some(false)).map(|a| (a, a.longest())).collect();
        order.sort_by(|a, b| (a.0.towered != Some(true)).cmp(&(b.0.towered != Some(true))).then(b.1.total_cmp(&a.1)).then(a.0.ident.cmp(&b.0.ident)));
        items.extend(order.iter().map(|(a, _)| item("airport", &a.ident, a.lat, a.lon, 3.4 * u, if a.towered == Some(true) { p.blue } else { p.magenta })));
    }
    if style.layers.towns {
        let least = (view.width_nm * style.town) as u32;
        let mut order: Vec<&Town> = data.towns.iter().filter(|town| town.population >= least).collect();
        order.sort_by(|a, b| b.population.cmp(&a.population).then(a.name.cmp(&b.name)));
        items.extend(order.iter().map(|town| item("town", &town.name, town.lat, town.lon, 1.4 * u, p.dim)));
    }
    let gap = GAP * view.text;
    // Where each kept is, pixels from the middle of the earth.
    let mut kept: Vec<(DVec3, Item)> = Vec::new();
    for item in items {
        let at = WGS84.to_ecef(Geodetic::from_degrees(item.place[0], item.place[1], 0.0)) * scale;
        // The two boxes, each from its symbol's left to its name's end, can
        // touch at some heading only from closer than this.
        if kept.iter().all(|(other, o)| at.distance(*other) as f32 >= ((o.right + item.radius).max(item.right + o.radius) + gap).hypot(1.5 * view.text)) {
            kept.push((at, item));
        }
    }
    kept.into_iter().map(|(_, item)| item).collect()
}

/// Of the airports and towns, those that a map of steady names names within
/// `reach` m of the view: the same map from less data, for a display that
/// draws them each frame.
pub fn named(view: &View, data: &Data, style: &Style, reach: f64) -> Data {
    let t = Transform::new(view);
    let near = |place: [f64; 2]| t.plane.up_of(place[0], place[1]) > 0.0 && t.plane.project(place[0], place[1]).length() < reach;
    let kept: std::collections::HashSet<(&str, &str)> = steady(t.scale, view, data, style).iter().filter(|i| near(i.place)).map(|i| (i.kind, i.name)).collect();
    Data {
        airports: data.airports.iter().filter(|a| kept.contains(&("airport", &a.ident)) && near([a.lat, a.lon])).cloned().collect(),
        towns: data.towns.iter().filter(|town| kept.contains(&("town", &town.name)) && near([town.lat, town.lon])).cloned().collect(),
        ..Data::default()
    }
}

/// How far from what is in its place a name is whole again, text sizes. In
/// between it fades, so that none comes or goes in one frame of a turn.
const FADE: f32 = 0.6;

/// Draws them: a small ring or a dot, and the name right of it, but for a
/// name that would lie on the rose's figures, the aircraft or a display's box.
fn names(d: &mut Display, t: &Transform, view: &View, data: &Data, style: &Style, r: &Rect) {
    let (p, u) = (&style.palette, view.text / 8.0);
    let own = t.pixel(view.lat, view.lon);
    let mut taken: Vec<Rect> = d.labels.iter().map(|l| Rect { x: l.at[0], y: l.at[1], w: place::width(&l.text, view.text, style.letters), h: view.text }).collect();
    taken.push(Rect { x: own[0] - 10.0 * u, y: own[1] - 9.0 * u, w: 20.0 * u, h: 18.0 * u });
    taken.extend(&data.taken);
    for item in steady(t.scale, view, data, style) {
        if t.plane.up_of(item.place[0], item.place[1]) <= 0.0 {
            continue;
        }
        let c = t.pixel(item.place[0], item.place[1]);
        if c[0] < r.x - item.right || c[0] > r.x + r.w + item.right || c[1] < r.y - view.text || c[1] > r.y + r.h + view.text {
            continue;
        }
        if item.kind == "airport" {
            for w in circle_points(c, item.radius, 12).windows(2) {
                d.lines.push(Line { a: w[0], b: w[1], width: 1.3 * u, color: item.color });
            }
        } else {
            d.lines.push(Line { a: [c[0] - 0.1 * u, c[1]], b: [c[0] + 0.1 * u, c[1]], width: 2.0 * item.radius, color: item.color });
        }
        d.marks.push((item.kind, item.name.to_string(), c));
        let at = [c[0] + item.radius + GAP * view.text, c[1] - view.text / 2.0];
        let wide = place::width(item.name, view.text, style.letters);
        let clear = taken.iter().map(|q| {
            let past = |a: f32, wide: f32, b: f32, other: f32| (b - a - wide).max(a - b - other).max(0.0);
            past(at[0], wide, q.x, q.w).hypot(past(at[1], view.text, q.y, q.h))
        });
        // A quarter of a text size is the backing's.
        let seen = ((clear.fold(f32::INFINITY, f32::min) / view.text - 0.25) / FADE).clamp(0.0, 1.0);
        if seen > 0.0 {
            let mut color = if item.kind == "airport" { p.ink } else { item.color };
            color[3] *= seen;
            d.labels.push(Label { text: item.name.to_string(), at, color });
        }
    }
}

#[cfg(test)]
mod tests;
