//! Lights drawn as points, in the browser: the landmarks' and the
//! region's sets of lights, each fetched as it comes within `FARTHEST`
//! (the region's are cut into tiles for that: `landmark::index::cut`),
//! and the aircraft's own. Each frame the lights near enough to be seen are
//! found with the scene's traversal, through groups of them filed in the
//! loose quadtree the landmarks are (`landmark::index::cells_of`), and
//! each is asked what it sends towards the camera (`lights::seen`); the
//! renderer draws it (`render::Lamp`, shaders/lights.wgsl).
//!
//! A light that stands on the ground (an airport's) is put on the
//! ground the page draws. In a flight that is the finest terrain loaded
//! under it, as the wheels are. In a still it is the terrain drawn
//! (`terrain_view::Drawn`). The landing and taxi lights also light what they shine
//! on (`render::Spot`).

use lights::Photometry as _;
use std::cell::RefCell;
use std::rc::Rc;

use glam::{DQuat, DVec3};
use landmark::index::{self, Index};
use render::{Lamp, Spot};
use sim::geodesy;
use crate::platform::Error;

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
    /// Its set's number among `sets`, and its own in the set: lights are
    /// drawn in this order, whatever order the sets arrive in.
    order: (u32, u32),
}

/// A set of lights the list of landmarks names: whose it is, and where.
struct Known {
    /// The landmark's, by its finest level's path: in the paged list its
    /// number is known only once its page has come.
    landmark: Option<String>,
    file: index::Lights,
    asked: bool,
}

#[derive(Default)]
pub struct Lights {
    placed: Vec<Placed>,
    /// The lights in groups, one to a tile of `GROUP_LEVEL`: what each
    /// holds of `placed`, and where; and the cells of the groups.
    groups: Vec<Vec<u32>>,
    filed: Vec<index::Filed>,
    cells: Vec<index::Cell>,
    /// Every set there is, and the cells they are filed in.
    sets: Vec<Known>,
    set_filed: Vec<index::Filed>,
    set_cells: Vec<index::Cell>,
    /// Sets on their way.
    in_flight: usize,
    /// Where each light of `placed` is drawn, put on the ground as it was
    /// when the terrain's tiles had made `grounded_at` changes
    /// (`terrain::Tiles::changes`): the same until they make another.
    drawn: Vec<DVec3>,
    grounded_at: Option<u64>,
    /// The first of `drawn` not put on that ground yet: a flight puts
    /// `GROUNDED_A_FRAME` of them there a frame.
    grounded: usize,
    /// What each steady light of `placed` sent when it was last worked
    /// out, and from where (`Kept`).
    kept: Vec<Option<Kept>>,
    /// The lights near enough, in the order they are drawn in, and what
    /// they were chosen from: the groups in reach, `day`, and how many
    /// lights there were.
    near: Vec<u32>,
    near_of: Option<(Vec<usize>, bool, usize)>,
    /// Where the eye last was, and what it had in view (`lamps`).
    seen_from: Option<(DVec3, render::glare::Field)>,
    /// How many lamps the last frame had: room for this one's.
    lamps: usize,
    /// The roadway lights of landmarks that have arrived and are not yet
    /// in the renderer, by the landmark's number in the list: they light
    /// its deck.
    pub decks: Vec<(String, render::landmark::Lamps)>,
    /// The floodlit aprons that have arrived and are not yet in the
    /// renderer.
    pub aprons: Vec<render::floodlight::Apron>,
}

/// What a steady light sent towards the eye when the eye was at `eye`.
/// It is what the light sends for as long as the eye is within `reach`
/// of there, m: the direction from the light has then turned less than
/// `TURN`.
struct Kept {
    eye: DVec3,
    reach: f64,
    seen: Option<lights::Seen>,
}

/// How far the direction from a steady light to the eye may turn before
/// what the light sends that way is worked out again, rad: 3.4 minutes
/// of arc, a seventeenth of a degree. So a kept light sends exactly what
/// its fixture sends in a direction at most that far from the eye's. It
/// is no bound on how much that differs from what it would send now:
/// what most fixtures send changes over degrees, but where a beam has an
/// edge (a runway edge light's change from yellow to white) or falls to
/// nothing, that is seen this much late. A light a
/// kilometre away is worked out again when the eye has moved a metre, a
/// frame of a flight at 60 m/s.
const TURN: f64 = 1e-3;

/// Whether a fixture sends the same at every moment: it has no flash.
/// `Photometry::glare` is 1 in every mode for a fixture without a flash
/// and for the flashing L-810, which does have one.
/// The PAPI is not taken for steady: its change from red to white is the
/// one thing a fixture sends that `TURN` would be a visible share of.
fn steady(fixture: &lights::Fixture) -> bool {
    use lights::Photometry;
    fixture.glare() == [1.0; 3] && !matches!(fixture, lights::Fixture::L810Flashing | lights::Fixture::Papi { .. })
}

pub type Shared = Rc<RefCell<Lights>>;

/// Lights farther than this are not drawn, m: the most a light can be
/// seen across the earth's curve from the heights flown.
const FARTHEST: f64 = 400_000.0;

/// The level of the tiles lights are grouped in: 0.35 degrees, 39 km
/// from south to north, a tenth of `FARTHEST`.
const GROUP_LEVEL: u8 = 9;

use index::RELIEF;

/// The most lights a frame of a flight puts on ground that has changed:
/// all of the bay area's took the Steam Deck 4 ms.
const GROUNDED_A_FRAME: usize = 512;

/// A light that sends less than this to the eye, lx, is not drawn: a
/// fortieth of a star of the sixth magnitude, which the renderer could
/// not show.
const FAINTEST: f64 = 2e-10;

impl Lights {
    pub fn is_idle(&self) -> bool {
        self.in_flight == 0
    }

    fn add(&mut self, number: usize, set: lights::Set) {
        let first = self.placed.len();
        for (n, light) in set.lights.into_iter().enumerate() {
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
                order: (number as u32, n as u32),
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
    /// above the ellipsoid, m), which has been the same since the
    /// terrain's tiles made `changes` changes. Each light that stands on
    /// the ground is put on it again only when that has changed, or it
    /// has just arrived: the bay area's 2,562 took 1.5 ms a frame on the
    /// bench worker otherwise (2026-11-28). A flight does so over some
    /// frames, all others `at_once`. `laps` times the steps.
    ///
    /// With `day`, every light's control has it in its day's mode
    /// (`render::Renderer::day`): the fixtures that send nothing in it
    /// are left out before anything is worked out for them. Most lights
    /// are roadway lights, which are among them. So are those that show
    /// nowhere in the picture (`field`).
    pub fn lamps(&mut self, ground: &dyn Fn(f64, f64) -> f64, changes: u64, at_once: bool, day: bool, eye: DVec3, field: render::glare::Field, utc: f64, out: &mut Vec<Lamp>, laps: &mut render::Laps) {
        let count = self.placed.len();
        if self.grounded_at.is_none() || self.drawn.len() != count || (at_once && (self.grounded_at != Some(changes) || self.grounded < count)) {
            // The lights have moved with the ground, or more have come.
            self.drawn.resize(count, DVec3::ZERO);
            self.kept.resize_with(count, || None);
            self.grounded_at = Some(changes);
            self.grounded = 0;
            self.put_on(ground, count);
        } else {
            // Ground that changes again meanwhile waits for the next round,
            // so that each round reaches the last light.
            if self.grounded == count && self.grounded_at != Some(changes) {
                self.grounded_at = Some(changes);
                self.grounded = 0;
            }
            self.put_on(ground, GROUNDED_A_FRAME);
        }
        laps.lap("lamps: grounded");
        // The groups that may hold a light near enough, and their lights
        // in the order they arrived in.
        let view = scene::View { cull: scene::Cull::Ball { centre: eye, reach: FARTHEST }, horizon: None, ground: None, eye, focal: 1.0 };
        let filing = index::Filing { cells: &self.cells, filed: &self.filed };
        let chosen = scene::traverse(&filing, &view, scene::FLAT_ENOUGH, scene::Limits::default());
        laps.lap("lamps: traverse");
        // The same lights in the same order for as long as the same
        // groups are in reach.
        if !self.near_of.as_ref().is_some_and(|(draws, of_day, lights)| *draws == chosen.draws && *of_day == day && *lights == self.placed.len()) {
            let mut near: Vec<u32> = chosen.draws.iter().flat_map(|&g| self.groups[g].iter().copied()).filter(|&n| !(day && lights::dark_by_day(&self.placed[n as usize].fixture))).collect();
            near.sort_unstable_by_key(|&n| self.placed[n as usize].order);
            self.near = near;
            self.near_of = Some((chosen.draws, day, self.placed.len()));
        }
        laps.lap("lamps: sorted");
        out.reserve(self.lamps);
        for &n in &self.near {
            let position = self.drawn[n as usize];
            if !field.holds(position - eye) {
                continue;
            }
            let light = &self.placed[n as usize];
            if (light.at - eye).length_squared() > FARTHEST * FARTHEST {
                continue;
            }
            if !steady(&light.fixture) {
                push(out, &light.fixture, position, light.axes, light.phase, eye, utc);
                continue;
            }
            // A steady light: what it sends is worked out again only
            // once the eye has moved enough to tell (`TURN`); where it
            // is from the eye, every frame.
            let kept = &mut self.kept[n as usize];
            if !kept.as_ref().is_some_and(|kept| (eye - kept.eye).length_squared() <= kept.reach * kept.reach) {
                *kept = Some(Kept { eye, reach: TURN * (eye - position).length(), seen: lights::seen(&light.fixture, position, light.axes, light.phase, eye, utc) });
            }
            if let Some(seen) = kept.as_ref().and_then(|kept| kept.seen) {
                push_seen(out, lights::Seen { offset: (position - eye).as_vec3(), ..seen });
            }
        }
        self.seen_from = Some((eye, field));
        self.lamps = out.len();
        laps.lap("lamps: seen");
    }

    /// Puts the next `most` lights on the ground.
    fn put_on(&mut self, ground: &dyn Fn(f64, f64) -> f64, most: usize) {
        let from = self.grounded;
        self.grounded = (from + most).min(self.placed.len());
        for (n, light) in self.placed.iter().enumerate().take(self.grounded).skip(from) {
            self.drawn[n] = if light.ground {
                geodesy::to_ecef(geodesy::Geodetic { lat: light.lat, lon: light.lon, height: ground(light.lat, light.lon) + light.mount })
            } else {
                light.at
            };
            self.kept[n] = None;
        }
    }

    /// Works every light out again: a new scene keeps nothing that a light
    /// sent towards the eye of the one before it.
    pub fn look_again(&mut self) {
        self.grounded_at = None;
    }

    /// For a test: where the lights near enough are drawn, in order.
    pub fn at(&self) -> Vec<DVec3> {
        self.near.iter().map(|&n| self.drawn[n as usize]).collect()
    }

    /// For a test: the steady lights that the last frame had in view.
    pub fn kept(&self) -> KeptLights {
        let mut lights = KeptLights::default();
        let Some((eye, field)) = &self.seen_from else { return lights };
        for &n in &self.near {
            let light = &self.placed[n as usize];
            let Some(kept) = self.kept.get(n as usize).and_then(Option::as_ref).filter(|_| steady(&light.fixture)) else { continue };
            let position = self.drawn[n as usize];
            if !field.holds(position - *eye) {
                continue;
            }
            lights.all += 1;
            lights.held += usize::from(kept.eye != *eye);
            lights.turned = lights.turned.max((kept.eye - position).angle_between(*eye - position));
            lights.other += usize::from(kept.seen != lights::seen(&light.fixture, position, light.axes, light.phase, kept.eye, 0.0));
        }
        lights
    }
}

/// What `TURN` promises of the steady lights, for a test.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeptLights {
    /// How many there are, and how many were not worked out again in the
    /// last frame.
    pub all: usize,
    pub held: usize,
    /// The most the direction from a light, where it now stands, to the
    /// eye has turned since what it sends was worked out, rad.
    pub turned: f64,
    /// How many send something else than their fixture does from where
    /// they now stand towards where the eye was then.
    pub other: usize,
}

/// A light as the renderer takes it, if it sends enough to be seen.
fn push(out: &mut Vec<Lamp>, fixture: &lights::Fixture, position: DVec3, axes: [DVec3; 3], phase: f32, eye: DVec3, utc: f64) {
    if matches!(fixture, lights::Fixture::MemorialAirway) && !diablo_memorial_night(utc) {
        return;
    }
    let Some(seen) = lights::seen(fixture, position, axes, phase, eye, utc) else { return };
    push_seen(out, seen);
}

/// What a light sends towards the eye as the renderer takes it, if it
/// is enough to be seen.
fn push_seen(out: &mut Vec<Lamp>, seen: lights::Seen) {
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

/// The sets of lights the list of landmarks names, none fetched yet.
pub fn open(index: &Index) -> Shared {
    let sets: Vec<Known> = index
        .landmarks
        .iter()
        .filter_map(|e| e.lights.clone().map(|l| (e.levels.first().map(|l| l.path.clone()), l)))
        .chain(index.lights.iter().cloned().map(|l| (l.landmark.clone(), l)))
        .map(|(landmark, file)| Known { landmark, file, asked: false })
        .collect();
    let set_filed: Vec<index::Filed> = sets
        .iter()
        .map(|known| {
            let centre = DVec3::from_array(known.file.centre);
            index::Filed { tile: index::owner(centre, known.file.radius), centre, radius: known.file.radius, thickness: f64::INFINITY }
        })
        .collect();
    let set_cells = index::cells_of(&set_filed);
    Rc::new(RefCell::new(Lights { sets, set_filed, set_cells, ..Lights::default() }))
}

/// Starts fetching the sets of lights within `FARTHEST` of `eye` that
/// have not been asked for: until they have arrived, or could not be
/// had, the lights are not idle.
pub fn request(shared: &Shared, eye: DVec3) {
    let wanted: Vec<usize> = {
        let lights = shared.borrow();
        let view = scene::View { cull: scene::Cull::Ball { centre: eye, reach: FARTHEST }, horizon: None, ground: None, eye, focal: 1.0 };
        let filing = index::Filing { cells: &lights.set_cells, filed: &lights.set_filed };
        let mut wanted = scene::traverse(&filing, &view, scene::FLAT_ENOUGH, scene::Limits::default()).draws;
        // In the order of the list: the landmarks' first.
        wanted.sort_unstable();
        wanted.retain(|&n| !lights.sets[n].asked);
        wanted
    };
    for number in wanted {
        let (landmark, file) = {
            let mut lights = shared.borrow_mut();
            lights.in_flight += 1;
            let known = &mut lights.sets[number];
            known.asked = true;
            (known.landmark.clone(), known.file.clone())
        };
        let shared = shared.clone();
        crate::platform::spawn(async move {
            let address = format!("{}?v={}", file.path, file.digest);
            let set = assets::load_text(&address)
                .await
                .and_then(|json| lights::Set::from_json(&json).map_err(|e| Error::from(&format!("{address}: {e}"))));
            let mut lights = shared.borrow_mut();
            lights.in_flight -= 1;
            // A set that cannot be had is not drawn, and does not hold
            // the picture back.
            if let Ok(set) = set {
                if let Some(lights::apron::Apron { corner, across, along, up, size, height, colour, cells }) = lights::apron::Apron::of(&set) {
                    lights.aprons.push(render::floodlight::Apron { corner, across, along, up, size, height, colour, cells });
                }
                if let Some(n) = landmark {
                    let mut lamps = render::landmark::Lamps::default();
                    for light in &set.lights {
                        if let Some((lumens, kelvin)) = light.fixture.roadway_downlight() {
                            lamps.heads.push((DVec3::from_array(light.at), lumens));
                            lamps.colour = lights::Colour::White { kelvin }.rgb();
                        }
                    }
                    if !lamps.heads.is_empty() {
                        lights.decks.push((n, lamps));
                    }
                }
                lights.add(number, set);
            }
        });
    }
}

/// The least distance from an aircraft in flight to someone who looks at
/// it from outside, m: 500 ft. Nearer than that is a near midair collision
/// (FAA Aeronautical Information Manual, paragraph 7-7-3).
///
/// Glare is light scattered in an eye, and grows as the inverse square of
/// the distance. A camera is some 5 to 50 m from the aircraft's own lights:
/// at that distance the glare of a strobe is a white disc that covers a
/// large part of the picture at each flash.
const OBSERVER: f64 = 500.0 * 0.3048;

/// The aircraft's own lights that its switches have on: drawn as
/// points, and the landing and taxi lights as spots that light what
/// they shine on. `origin` and `axes` place the model's frame in ECEF.
///
/// Each light has the glare that it has from `OBSERVER`, if the camera is
/// nearer than that. For a camera outside, no eye is there. For the pilot's,
/// it is a choice. The light itself keeps its intensity.
pub fn aircraft<'a>(
    lights: impl Iterator<Item = &'a model::Light>,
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
        let first = lamps.len();
        push(lamps, &light.fixture, position, frame, phase, eye, utc);
        for lamp in &mut lamps[first..] {
            let near = (lamp.offset.as_dvec3().length_squared() / (OBSERVER * OBSERVER)).min(1.0) as f32;
            lamp.glare = lamp.glare.map(|share| share * near);
        }
        if let lights::Fixture::Beam { peak, half } = light.fixture {
            if spots.len() < 2 {
                spots.push(Spot {
                    offset: (position - eye).as_vec3(),
                    axis: axis.as_vec3(),
                    peak: lights::Colour::White { kelvin: 5000.0 }.rgb() * peak,
                    half,
                    // Until the ground drawn says otherwise (`lib.rs`).
                    ground: true,
                });
            }
        }
    }
}

/// Save Mount Diablo operates the restored beacon from dusk Dec 7 until
/// dawn Dec 8. Noon PST (20:00 UTC) divides lighting nights in December.
/// The fixture's dusk control chooses the lit portion of this window.
/// https://savemountdiablo.org/experience/events-outings/beacon-lighting/
fn diablo_memorial_night(utc: f64) -> bool {
    let days = ((utc - 20. * 3600.) / 86_400.).floor() as i64;
    matches!(sky::time::civil_from_days(days), (_, 12, 7))
}
