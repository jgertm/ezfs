//! The moving map of the pause menu: a pure function from a place, a
//! heading, a range and a size in pixels, with the map's data, to a
//! display list (`draw`). It has no GPU and no page in it. `tile` is
//! the file of the map's own data; README.md says what the map shows.
//!
//! Positions go to a plane that touches the ellipsoid under the
//! aircraft (`Plane`): east and north in metres. The plane has no
//! singularity at a pole or at the antimeridian.

pub mod place;
pub mod tile;

use geodesy::{Geodetic, WGS84};
use glam::DVec3;

pub use place::Rect;
pub use tile::{Airspace, Class, Road, Town, Waypoint};

/// A nautical mile, m.
pub const NM: f64 = 1852.0;

/// What the map shows of an airport.
#[derive(Clone, Debug, PartialEq)]
pub struct Airport {
    pub ident: String,
    pub name: String,
    /// Degrees, WGS 84.
    pub lat: f64,
    pub lon: f64,
    /// Whether it has a control tower; None where the data does not say.
    pub towered: Option<bool>,
    /// Whether its longest runway has a hard surface; None where the data does not say.
    pub hard: Option<bool>,
    /// Each runway's two ends, [lat, lon] degrees.
    pub runways: Vec<[[f64; 2]; 2]>,
}

impl Airport {
    /// The longest runway's length, m.
    pub fn longest(&self) -> f64 {
        self.runways.iter().map(|[a, b]| Plane::new(a[0], a[1]).project(b[0], b[1]).length()).fold(0.0, f64::max)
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
    pub built: Vec<tile::Built>,
}

/// The ground at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// Height above mean sea level, m.
    pub height: f32,
    /// How much is water, 0 to 1.
    pub water: f32,
}

/// What the map is of, and how big it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The aircraft's place, degrees.
    pub lat: f64,
    pub lon: f64,
    /// True heading, radians: it points up on the map.
    pub heading: f64,
    /// Nautical miles across the map's width.
    pub width_nm: f64,
    /// The map's width and height, pixels.
    pub size: [f32; 2],
    /// The cap height of the labels, pixels: the menus' one text size.
    pub text: f32,
}

/// Where the aircraft is drawn: across the middle, this far down.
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
    pub name: &'static str,
    /// Land from the lowest to the highest band (`BANDS`).
    pub land: [[f32; 3]; 4],
    pub water: [f32; 3],
    pub built: [f32; 3],
    /// How much the built-up tint covers the land, 0 to 1.
    pub built_share: f32,
    /// Class B and D, and C and E: a chart's blue and magenta.
    pub blue: [f32; 4],
    pub magenta: [f32; 4],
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
    /// The menus' colours: the chart's blue a cold cyan, its magenta
    /// the menus' amber.
    pub const AMBER: Palette = Palette {
        name: "amber",
        land: [[0.075, 0.098, 0.106], [0.106, 0.122, 0.114], [0.149, 0.145, 0.125], [0.20, 0.19, 0.17]],
        water: [0.024, 0.055, 0.094],
        built: [0.24, 0.20, 0.12],
        built_share: 0.45,
        blue: [0.45, 0.78, 1.0, 1.0],
        magenta: [1.0, 0.73, 0.34, 1.0],
        road: [0.80, 0.80, 0.74, 0.85],
        trunk: [0.62, 0.62, 0.58, 0.75],
        ink: [0.91, 0.94, 0.97, 1.0],
        dim: [0.58, 0.67, 0.75, 1.0],
        aircraft: GOLD,
        halo: [0.02, 0.03, 0.045, 0.9],
    };
    /// A chart's own blue and magenta, darkened to the menus' panels.
    pub const CHART: Palette = Palette {
        name: "chart",
        land: [[0.082, 0.106, 0.098], [0.11, 0.13, 0.11], [0.15, 0.145, 0.12], [0.20, 0.185, 0.16]],
        water: [0.035, 0.075, 0.13],
        built: [0.27, 0.24, 0.10],
        built_share: 0.5,
        blue: [0.38, 0.62, 1.0, 1.0],
        magenta: [0.93, 0.38, 0.78, 1.0],
        road: [0.85, 0.85, 0.80, 0.85],
        trunk: [0.65, 0.65, 0.60, 0.75],
        ink: [0.91, 0.94, 0.97, 1.0],
        dim: [0.58, 0.67, 0.75, 1.0],
        aircraft: GOLD,
        halo: [0.02, 0.03, 0.045, 0.9],
    };
    /// Ink on night: everything a shade of the menus' ink, the airspace
    /// cyan, the aircraft amber.
    pub const NIGHT: Palette = Palette {
        name: "night",
        land: [[0.055, 0.067, 0.08], [0.078, 0.09, 0.10], [0.11, 0.12, 0.125], [0.15, 0.155, 0.16]],
        water: [0.012, 0.02, 0.035],
        built: [0.16, 0.16, 0.15],
        built_share: 0.6,
        blue: [0.50, 0.85, 0.95, 1.0],
        magenta: [0.50, 0.85, 0.95, 1.0],
        road: [0.70, 0.74, 0.78, 0.8],
        trunk: [0.50, 0.54, 0.58, 0.7],
        ink: [0.91, 0.94, 0.97, 1.0],
        dim: [0.58, 0.67, 0.75, 1.0],
        aircraft: GOLD,
        halo: [0.0, 0.0, 0.0, 0.9],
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
    /// The aircraft's pixel.
    pub centre: [f64; 2],
}

impl Transform {
    pub fn new(view: &View) -> Transform {
        let (sin, cos) = view.heading.sin_cos();
        Transform {
            plane: Plane::new(view.lat, view.lon),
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

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The land's colour at a height, m above sea level.
fn land(p: &Palette, h: f32) -> [f32; 3] {
    let h = h.max(0.0);
    let i = BANDS.iter().rposition(|&b| h >= b).unwrap_or(0);
    if i + 1 >= BANDS.len() {
        return p.land[BANDS.len() - 1];
    }
    // Bands with soft steps between them, as a chart's tints.
    let t = ((h - BANDS[i]) / (BANDS[i + 1] - BANDS[i])).clamp(0.0, 1.0);
    let t = ((t - 0.85) / 0.15).clamp(0.0, 1.0);
    mix(p.land[i], p.land[i + 1], t)
}

/// The map of a view: see the crate's documentation.
pub fn draw(view: &View, data: &Data, ground: &dyn Fn(f64, f64) -> Option<Ground>, palette: &Palette) -> Display {
    let t = Transform::new(view);
    let mut d = Display::default();
    let [w, h] = view.size;
    let u = view.text / 8.0;
    let bounds = Rect { x: 0.0, y: 0.0, w, h };
    relief(&mut d, &t, view, data, ground, palette);
    built(&mut d, &t, view, data, palette);
    // Roads, the trunks first.
    for road in data.roads.iter().filter(|r| !r.motorway).chain(data.roads.iter().filter(|r| r.motorway)) {
        let (width, color) = if road.motorway { (1.6 * u, palette.road) } else { (1.1 * u, palette.trunk) };
        let points: Vec<[f32; 2]> = road.points.iter().map(|p| t.pixel(p[0], p[1])).collect();
        polyline(&mut d.lines, &points, width, color, None, &bounds);
    }
    airspace(&mut d, &t, view, data, palette, &bounds);
    // The range ring, dim, and its figure.
    let ring = ring_nm(view.width_nm);
    let radius = (ring * NM * t.scale) as f32;
    let centre = [t.centre[0] as f32, t.centre[1] as f32];
    let ring_points: Vec<[f32; 2]> = (0..=96).map(|i| {
        let a = i as f32 / 96.0 * std::f32::consts::TAU;
        [centre[0] + radius * a.sin(), centre[1] - radius * a.cos()]
    }).collect();
    let mut ring_color = palette.dim;
    ring_color[3] = 0.45;
    polyline(&mut d.lines, &ring_points, u, ring_color, Some([4.0 * u, 4.0 * u]), &bounds);
    let mut labels = place::Placer::new(bounds, view.text);
    // The aircraft and the north mark keep clear of labels.
    labels.keep_clear(Rect { x: centre[0] - 10.0 * u, y: centre[1] - 10.0 * u, w: 20.0 * u, h: 22.0 * u });
    north(&mut d, &mut labels, &t, view, palette);
    let figure = format!("{} NM", format_nm(ring));
    // The ring's figure where the ring crosses the lower left.
    let a = std::f32::consts::PI * 1.25;
    let at = [centre[0] + radius * a.sin(), centre[1] - radius * a.cos()];
    labels.fixed(&mut d, &figure, [at[0] - labels.width(&figure) - 2.0 * u, at[1] + 2.0 * u], palette.dim);
    // Airports, the larger first; then towns, the larger first; then
    // the airspace's limits; then the VFR waypoints.
    airports(&mut d, &mut labels, &t, data, palette, &bounds, u);
    towns(&mut d, &mut labels, &t, view, data, palette, &bounds, u);
    airspace_labels(&mut d, &mut labels, &t, data, palette, &bounds);
    waypoints(&mut d, &mut labels, &t, data, palette, &bounds, u);
    aircraft(&mut d, centre, u, palette);
    d.rects = labels.placed;
    d
}

fn format_nm(nm: f64) -> String {
    if nm.fract() == 0.0 { format!("{nm:.0}") } else { format!("{nm}") }
}

/// The ground as a mesh on the map's own grid, so it needs no clipping
/// and turns with the heading for nothing: its colour at each corner,
/// the land's band, water or built-up land, lit from the map's upper
/// left.
fn relief(d: &mut Display, t: &Transform, view: &View, _data: &Data, ground: &dyn Fn(f64, f64) -> Option<Ground>, p: &Palette) {
    let [w, h] = view.size;
    let cell = (view.text / 2.0).max(4.0);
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
    let colors: Vec<[f32; 4]> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| (i, j)))
        .map(|(i, j)| {
            let Some(g) = at(i, j) else { return [0.03, 0.04, 0.05, 1.0] };
            // The slope across two cells, the relief exaggerated twice.
            let dx = (height((i + 1).min(nx), j) - height(i.saturating_sub(1), j)) / (2.0 * metres);
            let dy = (height(i, (j + 1).min(ny)) - height(i, j.saturating_sub(1))) / (2.0 * metres);
            let n = glam::Vec3::new(-2.0 * dx, 2.0 * dy, 1.0).normalize();
            // Light from the upper left, 45 degrees up; y is down.
            let light = glam::Vec3::new(-1.0, 1.0, 1.4).normalize();
            let shade = (n.dot(light) / glam::Vec3::Z.dot(light)).clamp(0.4, 1.6);
            let lit = land(p, g.height).map(|c| (c * (0.35 + 0.65 * shade)).min(1.0));
            let c = mix(lit, p.water, (g.water * 1.6 - 0.3).clamp(0.0, 1.0));
            with_alpha(c, 1.0)
        })
        .collect();
    let corner = |i: usize, j: usize| ([i as f32 * sx, j as f32 * sy], colors[j * (nx + 1) + i]);
    for j in 0..ny {
        for i in 0..nx {
            let (a, b, c, e) = (corner(i, j), corner(i + 1, j), corner(i, j + 1), corner(i + 1, j + 1));
            d.ground.push([a, b, c]);
            d.ground.push([c, b, e]);
        }
    }
}

/// Built-up land, a chart's yellow: its outlines filled over the ground.
fn built(d: &mut Display, t: &Transform, view: &View, data: &Data, p: &Palette) {
    let reach = view.size[0].hypot(view.size[1]) as f64 / t.scale;
    let color = with_alpha(p.built, p.built_share);
    for area in &data.built {
        let corners: Vec<[f32; 2]> = area.ring.iter().map(|q| t.pixel(q[0], q[1])).collect();
        let near = area.ring.first().map(|q| t.plane.project(q[0], q[1]).length() < reach + 20_000.0).unwrap_or(false);
        if near && corners.len() >= 3 {
            let clipped = clip_polygon(&corners, &Rect { x: 0.0, y: 0.0, w: view.size[0], h: view.size[1] });
            if clipped.len() >= 3 {
                d.fills.push((clipped, color));
            }
        }
    }
}

/// A polygon clipped to a rectangle (Sutherland and Hodgman).
pub fn clip_polygon(points: &[[f32; 2]], r: &Rect) -> Vec<[f32; 2]> {
    let mut out = points.to_vec();
    let edges: [(usize, f32, bool); 4] = [(0, r.x, true), (0, r.x + r.w, false), (1, r.y, true), (1, r.y + r.h, false)];
    for (axis, at, low) in edges {
        let inside = |p: &[f32; 2]| if low { p[axis] >= at } else { p[axis] <= at };
        let input = std::mem::take(&mut out);
        for (k, cur) in input.iter().enumerate() {
            let prev = input[(k + input.len() - 1) % input.len()];
            let cross = |a: [f32; 2], b: [f32; 2]| {
                let s = (at - a[axis]) / (b[axis] - a[axis]);
                [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]
            };
            match (inside(&prev), inside(cur)) {
                (true, true) => out.push(*cur),
                (true, false) => out.push(cross(prev, *cur)),
                (false, true) => {
                    out.push(cross(prev, *cur));
                    out.push(*cur);
                }
                (false, false) => {}
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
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
            Class::B => (p.blue, 1.6 * u, None),
            Class::C => (p.magenta, 1.6 * u, None),
            Class::D => (p.blue, 1.1 * u, Some([4.0 * u, 3.0 * u])),
            Class::E => (p.magenta, 1.1 * u, Some([4.0 * u, 3.0 * u])),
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
        let s = u * k;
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
    labels.keep_clear(Rect { x: at[0] - 6.0 * u, y: at[1] - 6.0 * u, w: 12.0 * u, h: 12.0 * u });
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

/// A chart's airport symbols: a hard-surfaced field's runways inside a
/// circle, a long one's runways alone, a soft field an open circle;
/// blue with a tower, magenta without.
fn airports(d: &mut Display, labels: &mut place::Placer, t: &Transform, data: &Data, p: &Palette, r: &Rect, u: f32) {
    let mut order: Vec<(&Airport, f64)> = data.airports.iter().map(|a| (a, a.longest())).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.ident.cmp(&b.0.ident)));
    for (a, longest) in order {
        let c = t.pixel(a.lat, a.lon);
        if !inside(r, c, 2.0 * u) {
            continue;
        }
        let color = if a.towered == Some(true) { p.blue } else { p.magenta };
        let radius = 6.0 * u;
        let long = longest > 8069.0 * 0.3048;
        let hard = a.hard != Some(false);
        let mut lines = Vec::new();
        if hard {
            for [e0, e1] in &a.runways {
                let (p0, p1) = (t.pixel(e0[0], e0[1]), t.pixel(e1[0], e1[1]));
                // At least the symbol's size, so a runway's direction shows.
                let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
                let length = dx.hypot(dy).max(1e-3);
                let want = if long { length.max(2.0 * radius) } else { 1.4 * radius };
                let (mx, my) = ((p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0);
                let (hx, hy) = (dx / length * want / 2.0, dy / length * want / 2.0);
                lines.push(([mx - hx, my - hy], [mx + hx, my + hy]));
            }
        }
        if !long {
            let ring = circle_points(c, radius, 24);
            if hard {
                polyline(&mut d.lines, &ring, 1.6 * u, color, None, r);
            } else {
                polyline(&mut d.lines, &ring, 1.2 * u, color, None, r);
            }
        }
        for (a0, a1) in lines {
            polyline(&mut d.lines, &[a0, a1], if long { 2.2 * u } else { 1.6 * u }, color, None, r);
        }
        let symbol = Rect { x: c[0] - radius, y: c[1] - radius, w: 2.0 * radius, h: 2.0 * radius };
        labels.keep_clear(symbol);
        labels.place(d, &a.ident, symbol, color);
        d.marks.push(("airport", a.ident.clone(), c));
    }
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
        if labels.place(d, &town.name, dot, color) {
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
            Class::C | Class::E => p.magenta,
        };
        let text = a.limits();
        let rings: Vec<Vec<[f32; 2]>> = a.rings.iter().map(|ring| ring.iter().map(|q| t.pixel(q[0], q[1])).collect()).collect();
        let Some(spot) = place::inside_spot(&rings, r, labels.width(&text), labels.size) else { continue };
        labels.fixed_if_free(d, &text, spot, color);
    }
}

fn waypoints(d: &mut Display, labels: &mut place::Placer, t: &Transform, data: &Data, p: &Palette, r: &Rect, u: f32) {
    for w in &data.waypoints {
        let c = t.pixel(w.lat, w.lon);
        if !inside(r, c, 4.0 * u) {
            continue;
        }
        let s = 3.0 * u;
        let symbol = Rect { x: c[0] - s, y: c[1] - s, w: 2.0 * s, h: 2.0 * s };
        let name = w.name.as_deref().unwrap_or(&w.ident);
        if labels.place(d, name, symbol, p.magenta) {
            // A four-pointed star.
            let star = vec![[c[0], c[1] - s], [c[0] + 0.3 * s, c[1] - 0.3 * s], [c[0] + s, c[1]], [c[0] + 0.3 * s, c[1] + 0.3 * s],
                [c[0], c[1] + s], [c[0] - 0.3 * s, c[1] + 0.3 * s], [c[0] - s, c[1]], [c[0] - 0.3 * s, c[1] - 0.3 * s]];
            d.fills.push((star, p.magenta));
            d.marks.push(("waypoint", name.to_string(), c));
        }
    }
}

#[cfg(test)]
mod tests;
