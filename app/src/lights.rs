//! Lights drawn as points, in the browser: the landmarks' and the
//! region's sets of lights, fetched as the page starts, and the
//! aircraft's own. Each frame the lights near enough to be seen are
//! found with the scene's traversal, through groups of them filed in the
//! loose quadtree the landmarks are (`landmark::index::cells_of`), and
//! each is asked what it sends towards the camera (`lights::seen`); the
//! renderer draws it (`render::Lamp`, shaders/lights.wgsl).
//!
//! A light that stands on the ground (an airport's) is put on the
//! ground the page draws: the finest terrain loaded under it, as the
//! wheels are. The landing and taxi lights also light what they shine
//! on (`render::Spot`).

use std::cell::RefCell;
use std::rc::Rc;

use glam::{DQuat, DVec3};
use landmark::index::{self, Index};
use render::{Lamp, Spot};
use sim::geodesy;
use wasm_bindgen::JsValue;

use crate::assets;

/// A light of a set, placed.
struct Placed {
    fixture: lights::Fixture,
    /// ECEF: the light, or with `ground` the point of the ellipsoid
    /// under it.
    at: DVec3,
    ground: bool,
    mount: f64,
    /// Latitude and longitude, rad, for the ground's height.
    lat: f64,
    lon: f64,
    axes: [DVec3; 3],
    phase: f32,
}

#[derive(Default)]
pub struct Lights {
    placed: Vec<Placed>,
    /// The lights in groups, one to a tile of `GROUP_LEVEL`: what each
    /// holds of `placed`, and where; and the cells of the groups.
    groups: Vec<Vec<u32>>,
    filed: Vec<index::Filed>,
    cells: Vec<index::Cell>,
    /// Sets on their way.
    in_flight: usize,
    /// The roadway lights of landmarks that have arrived and are not yet
    /// in the renderer, by the landmark's number in the list: they light
    /// its deck.
    pub decks: Vec<(usize, render::landmark::Lamps)>,
}

pub type Shared = Rc<RefCell<Lights>>;

/// Lights farther than this are not drawn, m: the most a light can be
/// seen across the earth's curve from the heights flown.
const FARTHEST: f64 = 400_000.0;

/// The level of the tiles lights are grouped in: 0.35 degrees, 39 km
/// from south to north, a tenth of `FARTHEST`.
const GROUP_LEVEL: u8 = 9;

/// How far a light on the ground may be from the ellipsoid, m, before it
/// is put on the ground the page draws: as `terrain_view::RELIEF`.
const RELIEF: f64 = 9000.0;

/// A light that sends less than this to the eye, lx, is not drawn: a
/// fortieth of a star of the sixth magnitude, which the renderer could
/// not show.
const FAINTEST: f64 = 2e-10;

impl Lights {
    pub fn is_idle(&self) -> bool {
        self.in_flight == 0
    }

    fn add(&mut self, set: lights::Set) {
        let first = self.placed.len();
        for light in set.lights {
            let at = DVec3::from_array(light.at);
            let g = geodesy::from_ecef(at);
            self.placed.push(Placed {
                fixture: light.fixture,
                at,
                ground: light.ground,
                mount: light.mount as f64,
                lat: g.lat,
                lon: g.lon,
                axes: lights::ground_axes(at, light.facing as f64),
                phase: light.phase,
            });
        }
        if self.placed.len() > first {
            self.group();
        }
    }

    /// Files the lights in groups, and the groups in cells.
    fn group(&mut self) {
        let mut tiles: std::collections::BTreeMap<terrain::TileId, Vec<u32>> = Default::default();
        for (n, light) in self.placed.iter().enumerate() {
            tiles.entry(terrain::TileId::containing(GROUP_LEVEL, light.lat.to_degrees(), light.lon.to_degrees())).or_default().push(n as u32);
        }
        self.groups.clear();
        self.filed.clear();
        for (tile, lights) in tiles {
            let (centre, radius) = scene::Volume::union_sphere(lights.iter().map(|&n| {
                let light = &self.placed[n as usize];
                (light.at, if light.ground { RELIEF + light.mount } else { 0.0 })
            }));
            self.filed.push(index::Filed { tile, centre, radius, thickness: f64::INFINITY });
            self.groups.push(lights);
        }
        self.cells = index::cells_of(&self.filed);
    }

    /// The lights in sight from `eye` at `utc`, on the ground `ground`
    /// gives the height of (latitude and longitude, rad, to height
    /// above the ellipsoid, m).
    pub fn lamps(&self, ground: &dyn Fn(f64, f64) -> f64, eye: DVec3, utc: f64, out: &mut Vec<Lamp>) {
        // The groups that may hold a light near enough, and their lights
        // in the order they arrived in.
        let view = scene::View { cull: scene::Cull::Ball { centre: eye, reach: FARTHEST }, horizon: None, eye, focal: 1.0 };
        let filing = index::Filing { cells: &self.cells, filed: &self.filed };
        let chosen = scene::traverse(&filing, &view, scene::FLAT_ENOUGH, scene::Limits::default());
        let mut near: Vec<u32> = chosen.draws.iter().flat_map(|&g| self.groups[g].iter().copied()).collect();
        near.sort_unstable();
        for light in near.into_iter().map(|n| &self.placed[n as usize]) {
            if (light.at - eye).length_squared() > FARTHEST * FARTHEST {
                continue;
            }
            let position = if light.ground {
                let g = geodesy::from_ecef(light.at);
                geodesy::to_ecef(geodesy::Geodetic { height: ground(light.lat, light.lon) + light.mount, ..g })
            } else {
                light.at
            };
            push(out, &light.fixture, position, light.axes, light.phase, eye, utc);
        }
    }
}

/// A light as the renderer takes it, if it sends enough to be seen.
fn push(out: &mut Vec<Lamp>, fixture: &lights::Fixture, position: DVec3, axes: [DVec3; 3], phase: f32, eye: DVec3, utc: f64) {
    let Some(seen) = lights::seen(fixture, position, axes, phase, eye, utc) else { return };
    let d2 = seen.offset.length_squared() as f64;
    let mean = seen.mean.iter().fold(0.0f32, |a, &b| a.max(b));
    if ((seen.modes.most().max(mean)) as f64) < FAINTEST * d2 {
        return;
    }
    out.push(Lamp {
        offset: seen.offset,
        radius: seen.radius,
        glare: seen.glare,
        mean: seen.mean,
        day: seen.modes.day,
        twilight: seen.modes.twilight,
        night: seen.modes.night,
        switch: seen.switch,
    });
}

/// Fetches the sets of lights the list of landmarks names.
pub fn open(index: &Index) -> Shared {
    let shared: Shared = Rc::new(RefCell::new(Lights::default()));
    let sets = index
        .landmarks
        .iter()
        .enumerate()
        .filter_map(|(n, e)| e.lights.clone().map(|l| (Some(n), l)))
        .chain(index.lights.iter().cloned().map(|l| (None, l)));
    for (landmark, file) in sets {
        shared.borrow_mut().in_flight += 1;
        let shared = shared.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let address = format!("{}?v={}", file.path, file.digest);
            let set = assets::load_text(&address)
                .await
                .and_then(|json| lights::Set::from_json(&json).map_err(|e| JsValue::from_str(&format!("{address}: {e}"))));
            let mut lights = shared.borrow_mut();
            lights.in_flight -= 1;
            // A set that cannot be had is not drawn, and does not hold
            // the picture back.
            if let Ok(set) = set {
                if let Some(n) = landmark {
                    let mut lamps = render::landmark::Lamps::default();
                    for light in &set.lights {
                        if let lights::Fixture::Roadway { lumens, kelvin } = light.fixture {
                            lamps.heads.push((DVec3::from_array(light.at), lumens));
                            lamps.colour = lights::Colour::White { kelvin }.rgb();
                        }
                    }
                    if !lamps.heads.is_empty() {
                        lights.decks.push((n, lamps));
                    }
                }
                lights.add(set);
            }
        });
    }
    shared
}

/// The aircraft's own lights that its switches have on: drawn as
/// points, and the landing and taxi lights as spots that light what
/// they shine on. `origin` and `axes` place the model's frame in ECEF.
pub fn aircraft(
    lights: &[model::Light],
    switches: session::flight::Switches,
    origin: DVec3,
    axes: DQuat,
    eye: DVec3,
    utc: f64,
    lamps: &mut Vec<Lamp>,
    spots: &mut Vec<Spot>,
) {
    let up = axes * DVec3::Y;
    for light in lights {
        let on = match light.switch.as_str() {
            "exterior" => switches.exterior,
            "landing" => switches.landing,
            _ => false,
        };
        if !on {
            continue;
        }
        let position = origin + axes * light.position.as_dvec3();
        let axis = (axes * light.axis.as_dvec3()).normalize();
        // The light's own up: the aircraft's, square to its axis.
        let own_up = (up - axis * up.dot(axis)).normalize_or(up);
        let frame = [axis, own_up.cross(axis), own_up];
        // The strobes flash together; the beacon half a period apart.
        let phase = match light.fixture {
            lights::Fixture::Anticollision { white: false, .. } => 0.5,
            _ => 0.0,
        };
        push(lamps, &light.fixture, position, frame, phase, eye, utc);
        if let lights::Fixture::Beam { peak, half } = light.fixture {
            if spots.len() < 2 {
                spots.push(Spot {
                    offset: (position - eye).as_vec3(),
                    axis: axis.as_vec3(),
                    peak: lights::Colour::White { kelvin: 5000.0 }.rgb() * peak,
                    half,
                });
            }
        }
    }
}
