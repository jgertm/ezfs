//! The moving map of the pause menu: a pure function from a place, a
//! heading, a range and a size in pixels, with the map's data, to a
//! display list (`draw`). It has no GPU and no page in it. `tile` is
//! the file of the map's own data; README.md says what the map shows.
//!
//! Positions go to a plane that touches the ellipsoid in the middle of
//! the map (`Plane`), which is under the aircraft until the map is moved
//! (`moved`): east and north in metres. The plane has no
//! singularity at a pole or at the antimeridian.

pub mod moved;
pub mod place;
pub mod tile;

use geodesy::{Geodetic, WGS84};
use glam::DVec3;

pub use place::Rect;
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
    /// The aircraft's true heading, radians: it points up on the map.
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
}

/// Where the aircraft, or the place the map is moved to, is drawn: across
/// the middle, this far down.
pub const AIRCRAFT_DOWN: f32 = 0.62;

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
    /// Where each thing the labels name is, for the tests: its kind,
    /// its name and its pixel.
    pub marks: Vec<(&'static str, String, [f32; 2])>,
    /// The rectangles of the labels as placed.
    pub rects: Vec<Rect>,
}

/// The colours of the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Land from the lowest to the highest band (`BANDS`).
    pub land: [[f32; 3]; 4],
    pub water: [f32; 3],
    pub built: [f32; 3],
    /// The lines between the bands, round the built-up land, and along the shore.
    pub contour: [f32; 4],
    pub edge: [f32; 4],
    pub shore: [f32; 4],
    /// Class B and D, and C and E: a chart's blue and magenta.
    pub blue: [f32; 4],
    pub magenta: [f32; 4],
    /// The checkpoints: quieter than the airports and the airspace.
    pub checkpoint: [f32; 4],
    pub road: [f32; 4],
    pub trunk: [f32; 4],
    pub ink: [f32; 4],
    pub dim: [f32; 4],
    pub aircraft: [f32; 4],
    pub halo: [f32; 4],
}

/// Heights of the land's bands, m above sea level.
pub const BANDS: [f32; 4] = [0.0, 300.0, 900.0, 2000.0];

pub const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];

impl Palette {
    /// A chart's own colours, darkened to the menus' panels.
    pub const CHART: Palette = Palette {
        land: [[0.115, 0.145, 0.115], [0.165, 0.175, 0.13], [0.225, 0.205, 0.155], [0.30, 0.27, 0.22]],
        water: [0.03, 0.075, 0.14],
        built: [0.33, 0.29, 0.10],
        contour: [0.02, 0.03, 0.02, 0.55],
        edge: [0.62, 0.55, 0.20, 0.9],
        shore: [0.30, 0.50, 0.78, 0.9],
        blue: [0.40, 0.64, 1.0, 0.9],
        magenta: [0.93, 0.42, 0.80, 0.9],
        checkpoint: [0.72, 0.46, 0.66, 0.8],
        road: [0.85, 0.85, 0.80, 0.85],
        trunk: [0.65, 0.65, 0.60, 0.75],
        ink: [0.91, 0.94, 0.97, 1.0],
        dim: [0.58, 0.67, 0.75, 1.0],
        aircraft: GOLD,
        halo: [0.02, 0.03, 0.045, 0.9],
    };
}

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
        let (mut sin, mut cos) = view.heading.sin_cos();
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
            centre: [view.size[0] as f64 / 2.0, view.size[1] as f64 * AIRCRAFT_DOWN as f64],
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

/// The map of a view: see the crate's documentation.
pub fn draw(view: &View, data: &Data, ground: &dyn Fn(f64, f64) -> Option<Ground>, palette: &Palette) -> Display {
    let t = Transform::new(view);
    let mut d = Display::default();
    let [w, h] = view.size;
    let u = view.text / 8.0;
    let bounds = Rect { x: 0.0, y: 0.0, w, h };
    relief(&mut d, &t, view, ground, palette);
    // Roads, the trunks first.
    for road in data.roads.iter().filter(|r| !r.motorway).chain(data.roads.iter().filter(|r| r.motorway)) {
        let (width, color) = if road.motorway { (1.6 * u, palette.road) } else { (1.1 * u, palette.trunk) };
        let points: Vec<[f32; 2]> = road.points.iter().map(|p| t.pixel(p[0], p[1])).collect();
        polyline(&mut d.lines, &points, width, color, None, &bounds);
        // A long bridge as a chart draws it: short ticks out at each end.
        let long = road.bridge && road.points.windows(2).map(|w| t.plane.project(w[0][0], w[0][1]).distance(t.plane.project(w[1][0], w[1][1]))).sum::<f64>() > BRIDGE_TICKS;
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
    airspace(&mut d, &t, view, data, palette, &bounds);
    // The range ring, dim, and its figure.
    let ring = ring_nm(view.width_nm);
    let radius = (ring * NM * t.scale) as f32;
    let centre = t.pixel(view.lat, view.lon);
    let ring_points: Vec<[f32; 2]> = (0..=96).map(|i| {
        let a = i as f32 / 96.0 * std::f32::consts::TAU;
        [centre[0] + radius * a.sin(), centre[1] - radius * a.cos()]
    }).collect();
    let mut ring_color = palette.dim;
    ring_color[3] = 0.45;
    polyline(&mut d.lines, &ring_points, u, ring_color, Some([4.0 * u, 4.0 * u]), &bounds);
    let mut labels = place::Placer::new(bounds, view.text);
    // The aircraft and the north mark keep clear of labels.
    labels.keep_mark_clear(Rect { x: centre[0] - 12.0 * u, y: centre[1] - 12.0 * u, w: 24.0 * u, h: 24.0 * u });
    north(&mut d, &mut labels, &t, view, palette);
    let figure = format!("{} NM", format_nm(ring));
    // The ring's figure where the ring crosses the lower left.
    let a = std::f32::consts::PI * 1.25;
    let at = [centre[0] + radius * a.sin(), centre[1] - radius * a.cos()];
    let at = [at[0] - labels.width(&figure) - 2.0 * u, at[1] + 2.0 * u];
    if inside(&bounds, at, 0.0) && inside(&bounds, [at[0] + labels.width(&figure), at[1] + view.text], 0.0) {
        labels.fixed(&mut d, &figure, at, palette.dim);
    }
    // In order of priority, each clear of all before it: airports, the
    // checkpoints, towns, the larger first, and the airspace's limits.
    airports(&mut d, &mut labels, &t, data, palette, &bounds, u);
    waypoints(&mut d, &mut labels, &t, data, palette, &bounds, u);
    towns(&mut d, &mut labels, &t, view, data, palette, &bounds, u);
    airspace_labels(&mut d, &mut labels, &t, data, palette, &bounds);
    if inside(&bounds, centre, -12.0 * u) {
        aircraft(&mut d, centre, u, palette);
    }
    d.rects = labels.placed;
    d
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

fn lit(c: [f32; 3], light: f32) -> [f32; 3] {
    c.map(|v| (v * (0.3 + 0.7 * light)).min(1.0))
}

/// The ground as a mesh on the map's own grid, so it needs no clipping
/// and turns with the heading for nothing. Each cell is cut where the
/// water, the built-up land and the bands of height change, so each
/// has a definite edge, and a line is drawn on each edge. The land is
/// lit from the map's upper left.
fn relief(d: &mut Display, t: &Transform, view: &View, ground: &dyn Fn(f64, f64) -> Option<Ground>, p: &Palette) {
    let [w, h] = view.size;
    let u = view.text / 8.0;
    let cell = (view.text / 3.0).max(4.0);
    let (nx, ny) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
    let (sx, sy) = (w / nx as f32, h / ny as f32);
    let samples: Vec<Option<Ground>> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| [i as f32 * sx, j as f32 * sy]))
        .map(|at| {
            let [lat, lon] = t.place(at);
            ground(lat, lon)
        })
        .collect();
    let at = |i: usize, j: usize| samples[j * (nx + 1) + i];
    let height = |i: usize, j: usize| at(i, j).map_or(0.0, |g| g.height.max(0.0));
    let metres = (sx as f64 / t.scale) as f32;
    // The water smoothed over about 300 m, twice, so that the shore is a
    // clean line and not the steps of the tiles' grid of water.
    let reach = ((150.0 / metres).round() as usize).clamp(1, 4);
    let mut water: Vec<f32> = samples.iter().map(|g| g.map_or(0.0, |g| g.water)).collect();
    for _ in 0..2 {
        water = box_blur(&water, nx + 1, ny + 1, reach);
    }
    // The built-up land likewise over about 600 m, half its grid's cell
    // (`tile::BUILT`), so that its edge does not show the cells' corners.
    let wide = ((300.0 / metres).round() as usize).clamp(1, 8);
    let mut built: Vec<f32> = samples.iter().map(|g| g.map_or(0.0, |g| g.built)).collect();
    for _ in 0..2 {
        built = box_blur(&built, nx + 1, ny + 1, wide);
    }
    // The relief three times as steep as it is, so that it reads.
    const STEEPER: f32 = 3.0;
    let light = glam::Vec3::new(-1.0, 1.0, 1.4).normalize();
    let corners: Vec<Option<Corner>> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| (i, j)))
        .map(|(i, j)| {
            let g = at(i, j)?;
            let dx = (height((i + 1).min(nx), j) - height(i.saturating_sub(1), j)) / (2.0 * metres);
            let dy = (height(i, (j + 1).min(ny)) - height(i, j.saturating_sub(1))) / (2.0 * metres);
            // y is down on the map.
            let n = glam::Vec3::new(-STEEPER * dx, STEEPER * dy, 1.0).normalize();
            let shade = (n.dot(light) / glam::Vec3::Z.dot(light)).clamp(0.25, 1.7);
            Some(Corner { at: [i as f32 * sx, j as f32 * sy], height: g.height.max(0.0), water: water[j * (nx + 1) + i], built: built[j * (nx + 1) + i], light: shade })
        })
        .collect();
    let corner = |i: usize, j: usize| corners[j * (nx + 1) + i];
    let none = [0.03, 0.04, 0.05];
    let mut lines = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let quad = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)];
            for tri in [[quad[0], quad[1], quad[2]], [quad[2], quad[1], quad[3]]] {
                let Some(tri) = tri.iter().map(|&(i, j)| corner(i, j)).collect::<Option<Vec<Corner>>>() else {
                    let blank: Vec<Corner> = tri.iter().map(|&(i, j)| Corner { at: [i as f32 * sx, j as f32 * sy], height: 0.0, water: 0.0, built: 0.0, light: 1.0 }).collect();
                    fan(d, &blank, &|_| none);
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
                fan(d, &part(&land, &built), &|c| lit(p.built, c.light));
                let open = part(&land, &|c| -built(c) - 1e-6);
                for k in 0..BANDS.len() {
                    let low = BANDS[k];
                    let band = part(&open, &|c| c.height - low);
                    let band = match BANDS.get(k + 1) {
                        Some(&high) => part(&band, &|c| high - c.height - 1e-6),
                        None => band,
                    };
                    fan(d, &band, &|c| lit(p.land[k], c.light));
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

fn airspace(d: &mut Display, t: &Transform, view: &View, data: &Data, p: &Palette, r: &Rect) {
    let reach = view.size[0].hypot(view.size[1]) as f64 / t.scale;
    let u = view.text / 8.0;
    for a in &data.airspace {
        let (color, width, dash) = match a.class {
            Class::B => (p.blue, 1.25 * u, None),
            Class::C => (p.magenta, 1.25 * u, None),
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

/// The aircraft: a small amber aeroplane, nose up, on a dark edge.
fn aircraft(d: &mut Display, c: [f32; 2], u: f32, p: &Palette) {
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
    for part in shape(1.0) {
        let grown: Vec<[f32; 2]> = {
            let cx = part.iter().map(|q| q[0]).sum::<f32>() / 4.0;
            let cy = part.iter().map(|q| q[1]).sum::<f32>() / 4.0;
            part.iter().map(|q| [q[0] + (q[0] - cx).signum() * u, q[1] + (q[1] - cy).signum() * u]).collect()
        };
        d.fills.push((grown, p.halo));
    }
    for part in shape(1.0) {
        d.fills.push((part, p.aircraft));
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
fn towns(d: &mut Display, labels: &mut place::Placer, t: &Transform, view: &View, data: &Data, p: &Palette, r: &Rect, u: f32) {
    let least = (view.width_nm * 600.0) as u32;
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

#[cfg(test)]
mod tests;
