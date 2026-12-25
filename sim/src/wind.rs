//! The mean wind with height, from the wind the weather reports.
//!
//! The weather has one wind, as an aerodrome reports it: 10 m above open
//! ground (WMO-No. 8, 2018, volume I, chapter 5). Friction slows the air
//! below that, and above it the wind grows and turns towards the wind
//! aloft, the geostrophic wind, over the depth of the boundary layer:
//!
//! - **Speed**: Gryning, Batchvarova, Brümmer, Jørgensen and Larsen, "On
//!   the extension of the wind profile over homogeneous terrain beyond
//!   the surface boundary layer", Boundary-Layer Meteorology 124, 251
//!   (2007), as the same authors give it in "The urban wind profile",
//!   11th Conference on Harmonisation, 295 (2007): equations 7 and 18 for
//!   neutral air, with their depth of 0.1 u*/f.
//! - **Direction**: the geostrophic drag law, sin α = B u* / (κ G), with
//!   B = 4.5 (Zilitinkevich, "Velocity profiles, the resistance law and
//!   the dissipation rate of mean flow kinetic energy in a neutrally and
//!   stably stratified planetary boundary layer", Boundary-Layer
//!   Meteorology 46, 367, 1989). Higher up the wind has turned to the
//!   right in the northern hemisphere, to the left in the southern.
//! - **Water**: the wind aloft is the same over land and sea. The sea is
//!   smoother, so the wind near it is stronger than the one reported.
//!
//! About the mean wind the air is turbulent (`gusts`): from the wind over
//! the ground, from the sun's heat (`convection`) and inside cumulus
//! clouds, or as the weather asks for it. A calm without cumulus is still.
//!
//! Hills push the wind up on the side it comes from and let it down on the
//! other (`Relief`), and behind a steep crest it parts from the ground: the
//! air there is slow and rough, a rotor (`Lee`).
//!
//! Under and in each cumulus that is drawn the air rises, a thermal, and
//! between them it sinks (`convection::updraft`).
//!
//! What changes slowly about an aircraft (`Slow`) takes many samples of
//! the ground. A flight works it out ten times a second and carries it in
//! its state (`Around`). It is also all that the air takes from the
//! terrain: which of its tiles are loaded is not the same twice, so a
//! session record holds it, and a replay flies through the same air.

use std::f64::consts::TAU;

use clouds::Kind;
use clouds::field::{Setup, column, layer_extinction};
use geodesy::Local;
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::atmosphere::{Turbulence, Weather};
use crate::convection::{self, Convection, in_cumulus};
use crate::earth::Earth;
use crate::gusts::mil::{self, Severity};
use crate::gusts::{self, Gust, Scale};

/// The height a wind is reported at, m.
pub const REPORTED: f64 = 10.0;
/// Von Kármán's constant.
pub const KARMAN: f64 = 0.4;
/// The roughness lengths of open country and of open sea, m: classes 3
/// and 1 of Davenport's (WMO-No. 8, volume I, chapter 5, annex).
pub const LAND: f64 = 0.03;
pub const SEA: f64 = 0.0002;
/// B of the geostrophic drag law.
const TURNING: f64 = 4.5;
/// The earth's angular velocity, rad/s (WGS 84).
const EARTH_RATE: f64 = 7.292_115e-5;
/// The balance of pressure and the earth's rotation that makes the wind
/// aloft fails near the equator: nearer than this, rad, the boundary layer
/// is as deep as here.
const TROPIC: f64 = 15.0 * std::f64::consts::PI / 180.0;

/// The Coriolis parameter's size at a latitude, 1/s.
fn coriolis(lat: f64) -> f64 {
    2.0 * EARTH_RATE * lat.abs().max(TROPIC).sin()
}

/// The boundary layer over one kind of surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// The friction velocity, m/s.
    pub friction: f64,
    /// The roughness length, m.
    pub roughness: f64,
    /// How deep the layer is, m, and its length scale (L_MBL).
    pub depth: f64,
    scale: f64,
}

impl Layer {
    fn new(friction: f64, roughness: f64, f: f64) -> Layer {
        let rossby = friction / (f * roughness);
        Layer { friction, roughness, depth: 0.1 * friction / f, scale: friction / (f * (55.0 - 2.0 * rossby.ln()).max(1.0)) }
    }

    /// The layer under which the wind 10 m above `roughness` is `speed`.
    pub fn reported(speed: f64, roughness: f64, lat: f64) -> Layer {
        let f = coriolis(lat);
        let start = KARMAN * speed / (REPORTED / roughness).ln();
        (0..3).fold(Layer::new(start, roughness, f), |l, _| Layer::new(l.friction * speed / l.speed(REPORTED), roughness, f))
    }

    /// The layer over `roughness` under the same wind aloft.
    pub fn over(&self, roughness: f64, lat: f64) -> Layer {
        let f = coriolis(lat);
        let aloft = self.speed(self.depth);
        (0..4).fold(Layer::new(self.friction, roughness, f), |l, _| Layer::new(l.friction * aloft / l.speed(l.depth), roughness, f))
    }

    /// The mean speed `height` m above the ground, m/s.
    pub fn speed(&self, height: f64) -> f64 {
        let z = height.clamp(self.roughness, self.depth.max(self.roughness));
        self.friction / KARMAN * ((z / self.roughness).ln() + z / self.scale * (1.0 - 0.5 * z / self.depth))
    }

    /// How far the wind at `height` has turned from the wind at the
    /// ground, rad: all of it at the layer's top, and no faster there.
    fn turned(&self, height: f64) -> f64 {
        let t = (height / self.depth).clamp(0.0, 1.0);
        let whole = (TURNING * self.friction / (KARMAN * self.speed(self.depth))).min(1.0).asin();
        whole * t * (2.0 - t)
    }
}

/// The layer over open country in this weather; None in a calm.
pub fn country(weather: &Weather, lat: f64) -> Option<Layer> {
    let speed = weather.wind.truncate().length();
    (speed > 0.0).then(|| Layer::reported(speed, LAND, lat))
}

/// The mean wind `height` m above the ground at latitude `lat`, over a
/// surface that is `land` land and the rest sea: north, east and down,
/// m/s. Exactly the reported wind 10 m above the land.
pub fn mean(weather: &Weather, lat: f64, height: f64, land: f64) -> DVec3 {
    let Some(country) = country(weather, lat) else { return weather.wind };
    let reported = weather.wind.truncate().length();
    let over = |layer: &Layer| {
        let angle = (layer.turned(height) - layer.turned(REPORTED)) * (lat / TROPIC).clamp(-1.0, 1.0);
        let (sin, cos) = angle.sin_cos();
        let w = weather.wind;
        DVec3::new(w.x * cos - w.y * sin, w.x * sin + w.y * cos, 0.0) * (layer.speed(height) / reported)
    };
    let ashore = if land > 0.0 { over(&country) * land } else { DVec3::ZERO };
    let afloat = if land < 1.0 { over(&country.over(SEA, lat)) * (1.0 - land) } else { DVec3::ZERO };
    ashore + afloat + DVec3::Z * weather.wind.z
}

/// The surface no higher than this above the sea is water, m. The ground
/// of an earth is the terrain, or the sea's surface over water.
const SHORE: f64 = 0.5;

/// The rings the ground about a place is sampled on, in heights above the
/// ground, and the samples on each.
pub(crate) const RINGS: [f64; 3] = [0.66, 1.3, 4.04];
pub(crate) const SPOKES: usize = 6;
/// The rings that say how the ground pushes the wind up, in heights, and
/// the weight of each: `RINGS` and one far out. The weights are fitted
/// for waves of ground of every length, whose slope is felt as exp(-kz) of
/// itself: to 0.06 of it, and exact for a plane.
const PUSH: [(f64, f64); 4] = [(RINGS[0], 0.056), (RINGS[1], 0.646), (RINGS[2], 0.171), (12.0, 0.036)];
/// The least height the rings are drawn for, m.
const LOWEST: f64 = 30.0;

/// What of the air changes slowly from place to place about an aircraft.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slow {
    /// How much of the surface about it is land, 0 to 1.
    pub land: f64,
    /// The sun's stirring of the air: `Convection`'s velocity and depth.
    pub stirring: f64,
    pub mixed: f64,
    /// The turbulence of the cumulus cloud it is in, m/s.
    pub cloud: f64,
    /// The ground under it, m above the ellipsoid.
    pub ground: f64,
    /// How steeply the hills make the mean wind rise there.
    pub rise: f64,
    /// How fully it is in the wake of a crest, 0 to 1, and how high the
    /// crest is, m.
    pub wake: f64,
    pub crest: f64,
    /// How fast the air rises in a thermal under a cumulus, or sinks
    /// between them, m/s.
    pub lift: f64,
    /// How hard it rains there, mm/h: the ground is then wet.
    pub rain: f64,
}

/// The extinction inside a cloud's edge from which the air is as rough as
/// in the cloud's middle, 1/m.
const CLOUDY: f64 = 0.01;
/// The length of the eddies in a cumulus, m: a fraction of its width; a
/// choice.
const CLOUD_EDDIES: f64 = 300.0;

/// What the ground about a place does to the air there, from samples of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Relief {
    /// How much of the surface is land.
    land: f64,
    /// How far the ground rises to the north and to the east, as the air at
    /// the place's height feels it.
    slope: DVec2,
}

impl Relief {
    /// Wind that hills push up without friction or a change of density is
    /// a potential flow: over the ground h it rises at U · ∇(P_z * h),
    /// where P_z is Poisson's kernel for the height z above the ground. A
    /// hill much shorter than z is not felt there; a long slope is felt
    /// high up. The integral is a sum over the rings by `PUSH`.
    fn about(earth: &Earth, local: &Local) -> Relief {
        let g = local.geodetic;
        let sea = (earth.sea_level)(g.lat, g.lon);
        let size = (g.height - (earth.ground)(g.lat, g.lon)).max(LOWEST);
        let mut about = Relief::default();
        for (ring, (radius, push)) in PUSH.into_iter().enumerate() {
            for spoke in 0..SPOKES {
                let (sin, cos) = (TAU * (spoke as f64 + ring as f64 / 3.0) / SPOKES as f64).sin_cos();
                let p = local.offset(DVec3::new(cos, sin, 0.0) * (size * radius));
                let ground = (earth.ground)(p.lat, p.lon);
                about.slope += DVec2::new(cos, sin) * (push / SPOKES as f64 * (ground - sea) / size);
                if ring < RINGS.len() && ground > sea + SHORE {
                    about.land += 1.0 / (RINGS.len() * SPOKES) as f64;
                }
            }
        }
        let Relief { land, slope } = about;
        // The flow leaves a steep slope: it rises no steeper than 45°.
        Relief { land, slope: slope / (1.0 + slope.length_squared()).sqrt() }
    }
}

/// The air behind a crest that the wind has parted from: how fully it is
/// in the wake there, 0 to 1, and the crest's height above the ground, m.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lee {
    wake: f64,
    crest: f64,
}

/// How far upwind crests are looked for, m: each half as far again.
const UPWIND: [f64; 10] = [60.0, 90.0, 135.0, 200.0, 300.0, 450.0, 680.0, 1000.0, 1500.0, 2300.0];
/// The wind parts from a lee slope steeper than about 0.3 (Kaimal and
/// Finnigan, "Atmospheric Boundary Layer Flows", 1994, chapter 5): from
/// the first of these to the second.
const PARTS: (f64, f64) = (0.2, 0.4);
/// The wake's top falls from the crest by one in this many, so that the
/// wind is back at the ground ten heights downwind, as behind a step.
const FALLS: f64 = 10.0;

fn smooth(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Lee {
    /// `upwind` is where the wind comes from, a unit vector, north and
    /// east. The upwind samples are as Winstral, Elder and Davis looked for
    /// shelter from the wind ("Spatial Snow Modeling of Wind-Redistributed
    /// Snow Using Terrain-Based Parameters", Journal of Hydrometeorology 3,
    /// 524, 2002).
    fn behind(earth: &Earth, local: &Local, upwind: DVec2) -> Lee {
        let g = local.geodetic;
        let here = (earth.ground)(g.lat, g.lon);
        let height = |d: f64| {
            let p = local.offset(DVec3::new(upwind.x, upwind.y, 0.0) * d);
            (earth.ground)(p.lat, p.lon)
        };
        let (mut near, mut steep, mut worst) = ((0.0, here), 0.0, Lee::default());
        for d in UPWIND {
            let crest = height(d);
            // Behind a steep slope the ground may go on up to the crest.
            let kept = if crest > near.1 { steep } else { 0.0 };
            steep = smooth(PARTS.0, PARTS.1, (crest - near.1) / (d - near.0)).max(kept);
            let rise = crest - here;
            if steep > 0.0 && rise > 0.0 {
                // How far the place is under the wake's top.
                let under = crest - d / FALLS - g.height;
                let wake = steep * smooth(-0.1 * rise, 0.2 * rise, under);
                // Of the crests it is as deep behind, the highest.
                if wake > 0.0 && wake >= worst.wake {
                    worst = Lee { wake, crest: rise };
                }
            }
            near = (d, crest);
        }
        worst
    }
}

impl Slow {
    /// Worked out at a place.
    pub fn at(earth: &Earth, local: &Local) -> Slow {
        let g = local.geodetic;
        let sea = (earth.sea_level)(g.lat, g.lon);
        let ground = (earth.ground)(g.lat, g.lon);
        let Relief { land, slope } = Relief::about(earth, local);
        // The mean wind's direction there. North and east.
        let along = mean(&earth.weather, g.lat, g.height - ground, land).truncate().normalize_or_zero();
        let lee = if along == DVec2::ZERO { Lee::default() } else { Lee::behind(earth, local, -along) };
        let weather = &earth.weather;
        let stirred = match (weather.turbulence, earth.utc) {
            (Turbulence::Auto, Some(utc)) => Convection::at(utc, g, ground - sea, land, &weather.clouds, weather.wind.truncate().length()),
            _ => Convection::default(),
        };
        let Clouded { rough, lift, rain } = earth.utc.map_or(Clouded::default(), |utc| Clouded::at(weather, utc, local, g.height - sea, g.height - ground, stirred.velocity));
        let found = [land, stirred.velocity, stirred.depth, rough, ground, along.dot(slope), lee.wake, lee.crest, lift, rain];
        Slow::from(std::array::from_fn(|i| (found[i] * FINE[i]).round() / FINE[i]))
    }

    fn towards(self, to: Slow, t: f64) -> Slow {
        let (a, b) = (self.numbers(), to.numbers());
        Slow::from(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
    }
}

/// What the clouds do at a place: the turbulence in the cumulus, 0 outside,
/// and how fast the air rises, both m/s; and how hard it rains, mm/h.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Clouded {
    rough: f64,
    lift: f64,
    rain: f64,
}

impl Clouded {
    /// At a place `altitude` m above the sea and `height` above the ground,
    /// where the sun stirs the air at `stirring` m/s.
    fn at(weather: &Weather, utc: f64, local: &Local, altitude: f64, height: f64, stirring: f64) -> Clouded {
        let near = |l: &clouds::Layer| weather.turbulence == Turbulence::Auto && l.kind == Kind::Cumulus && altitude < l.top;
        if !weather.clouds.layers().any(|l| near(l) || clouds::rain::may(l)) {
            return Clouded::default();
        }
        let pos = geodesy::to_ecef(local.geodetic);
        let setup = Setup::new(&weather.clouds, weather.wind, utc, pos, 0.0);
        let rain = clouds::rain::rate(&setup, DVec3::ZERO, altitude);
        setup.layers.iter().flatten().filter(|l| near(&l.layer)).fold(Clouded { rain, ..Clouded::default() }, |so_far, l| {
            let above = altitude - l.layer.base;
            let inside = if above >= 0.0 { (layer_extinction(&setup, l, DVec3::ZERO, altitude) / CLOUDY).min(1.0) } else { 0.0 };
            let (strength, share) = column(&setup, l, above, convection::UPDRAFTS);
            let rises = convection::updraft(stirring, height / (height + l.layer.top - altitude), strength, share);
            Clouded { rough: so_far.rough.max(inside * in_cumulus(above)), lift: so_far.lift + rises, ..so_far }
        })
    }
}

/// How often what changes slowly is worked out, s.
pub const RENEWED: f64 = 0.1;

/// What changes slowly about a flight, carried in its state: from what it
/// was at the last renewal to what it was found to be then, over the time
/// to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Around {
    from: Slow,
    to: Slow,
    /// `State::time` of the last renewal; None before the first.
    since: Option<f64>,
    /// The air it comes from, for some seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    eased: Option<Eased>,
}

/// How long the air takes to change to another that a start or the pilot's
/// choice of weather puts an aircraft in, s: long enough to throw nobody.
const EASE: f64 = 4.0;

/// The air a flight comes from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Eased {
    /// `State::time` when it began to change.
    since: f64,
    /// The weather it was, how much later its clock was, s, and what was
    /// about the flight; None for the same air without its gusts.
    #[serde(default)]
    from: Option<(Weather, f64, Slow)>,
}

impl Around {
    /// `slow` and nothing else, from `time`.
    pub fn of(slow: Slow, time: f64) -> Around {
        Around { from: slow, to: slow, since: Some(time), ..Around::default() }
    }

    /// A flight's at its start, at `time`: the gusts come in over some
    /// seconds.
    pub fn starting(time: f64) -> Around {
        Around { eased: Some(Eased { since: time, from: None }), ..Around::default() }
    }

    /// At `time`; None before the first renewal.
    pub fn at(&self, time: f64) -> Option<Slow> {
        self.since.map(|since| self.from.towards(self.to, ((time - since) / RENEWED).clamp(0.0, 1.0)))
    }

    /// As it goes on from `time` at a place, renewed if that is due. Who
    /// steps an aircraft in the living air calls it each frame, or every
    /// step works the air out from nothing.
    pub fn after(self, earth: &Earth, time: f64, local: &Local) -> Around {
        let around = Around { eased: self.eased.filter(|e| time - e.since < EASE), ..self };
        let due = self.since.is_none_or(|since| time - since >= RENEWED - 1e-9);
        if !due || !earth.stirs() {
            return around;
        }
        around.renewed(Slow::at(earth, local), time)
    }

    /// As it goes on from `time` in other weather than `weather`, on a
    /// clock `later` s behind the one before: the air changes over some
    /// seconds. A flight that has not begun has none to come from.
    pub fn changed(self, weather: &Weather, later: f64, time: f64) -> Around {
        match self.at(time) {
            Some(slow) => Around { eased: Some(Eased { since: time, from: Some((*weather, later, slow)) }), ..self },
            None => self,
        }
    }

    /// As it goes on from `time` towards `to`.
    pub fn renewed(self, to: Slow, time: f64) -> Around {
        let begins = || self.since.is_none().then_some(Eased { since: time, from: None });
        Around { from: self.at(time).unwrap_or(to), to, since: Some(time), eased: self.eased.or_else(begins) }
    }

    /// How hard it rains at `time`, mm/h.
    pub fn rain(&self, time: f64) -> f64 {
        self.at(time).map_or(0.0, |slow| slow.rain)
    }

    /// What it was last found to be, and when.
    pub fn found(&self) -> Option<(f64, Slow)> {
        self.since.map(|since| (since, self.to))
    }
}

/// How many numbers a `Slow` is.
pub const NUMBERS: usize = 10;
/// How finely each is kept, in parts of its unit: finer than can be felt,
/// exact in the f32s of a record, and short there.
const FINE: [f64; NUMBERS] = [256.0, 256.0, 1.0, 256.0, 32.0, 4096.0, 256.0, 1.0, 64.0, 64.0];

impl From<[f64; NUMBERS]> for Slow {
    fn from([land, stirring, mixed, cloud, ground, rise, wake, crest, lift, rain]: [f64; NUMBERS]) -> Slow {
        Slow { land, stirring, mixed, cloud, ground, rise, wake, crest, lift, rain }
    }
}

impl Slow {
    /// All of it, for a record: the same `Slow` from the same numbers.
    pub fn numbers(&self) -> [f64; NUMBERS] {
        [self.land, self.stirring, self.mixed, self.cloud, self.ground, self.rise, self.wake, self.crest, self.lift, self.rain]
    }

    /// None where the numbers are another build's.
    pub fn from_numbers(numbers: &[f64]) -> Option<Slow> {
        <[f64; NUMBERS]>::try_from(numbers).ok().map(Slow::from)
    }
}

/// How much of the mean wind is left in the middle of a wake, and how
/// strong the turbulence is there, of the wind over the crest: as behind a
/// step, where the backflow and the gusts are each about a fifth of it
/// (Eaton and Johnston, "A Review of Research on Subsonic Turbulent Flow
/// Reattachment", AIAA Journal 19, 1093, 1981).
const SHELTERED: f64 = 0.4;
const WAKE: f64 = 0.2;

/// The mean wind there with what the hills do to it, and the thermals:
/// north, east, down.
fn mean_at(weather: &Weather, lat: f64, height: f64, slow: &Slow) -> DVec3 {
    let wind = mean(weather, lat, height, slow.land) * (1.0 - (1.0 - SHELTERED) * slow.wake);
    wind - DVec3::Z * (wind.truncate().length() * slow.rise + slow.lift)
}

/// The turbulence `height` m above the ground and `altitude` m above the
/// sea: of the wind, of the sun, of a cloud and behind a crest.
fn turbulence(weather: &Weather, lat: f64, height: f64, altitude: f64, slow: &Slow) -> [Scale; 4] {
    let asked = |level: Severity| [level.scale(height, altitude), Scale::default(), Scale::default(), Scale::default()];
    match weather.turbulence {
        Turbulence::Off => Default::default(),
        Turbulence::Light => asked(Severity::Light),
        Turbulence::Moderate => asked(Severity::Moderate),
        Turbulence::Severe => asked(Severity::Severe),
        Turbulence::Auto => {
            // The specification's tenth of the wind 20 feet up, as far as
            // the layer goes that the ground slows, weakening upwards as
            // Nieuwstadt measured ("The Turbulent Structure of the Stable,
            // Nocturnal Boundary Layer", Journal of the Atmospheric
            // Sciences 41, 2202, 1984).
            let wind = country(weather, lat).map_or(Scale::default(), |country| {
                let over = |layer: &Layer| 0.1 * layer.speed(TWENTY_FEET) * (1.0 - height / layer.depth).clamp(0.0, 1.0).powf(0.75);
                let afloat = if slow.land < 1.0 { over(&country.over(SEA, lat)) } else { 0.0 };
                let level = over(&country) * slow.land + afloat * (1.0 - slow.land);
                mil::scale(height, level, level)
            });
            let sun = Convection { velocity: slow.stirring, depth: slow.mixed }.scale(height);
            let cloud = Scale { level: slow.cloud, level_length: CLOUD_EDDIES, vertical: slow.cloud, vertical_length: CLOUD_EDDIES };
            // The rotor behind a crest.
            let rotor = match country(weather, lat) {
                Some(layer) if slow.wake > 0.0 => WAKE * slow.wake * layer.speed(slow.crest),
                _ => 0.0,
            };
            let size = slow.crest.clamp(10.0, 1000.0);
            [wind, sun, cloud, Scale { level: rotor, level_length: size, vertical: rotor, vertical_length: size }]
        }
    }
}

/// Twenty feet, m.
const TWENTY_FEET: f64 = 20.0 * 0.3048;

/// How the air moves over the ground where `local` is, ECEF: the mean
/// wind and the gust, with what changes slowly there as `around` has it at
/// `time`, or worked out here. `span` is that of the aircraft that meets
/// it, m.
pub fn at(earth: &Earth, around: &Around, time: f64, local: &Local, span: f64) -> Gust {
    let slow = || around.at(time).unwrap_or_else(|| Slow::at(earth, local));
    let (mean, gust) = air(earth, slow, local, span);
    let (mean, gust) = match around.eased {
        Some(eased) if time < eased.since + EASE => {
            let t = smooth(0.0, EASE, time - eased.since);
            match eased.from {
                Some((weather, later, slow)) => {
                    let (before, stirred) = air(&Earth { weather, utc: earth.utc.map(|utc| utc + later), ..*earth }, || slow, local, span);
                    let mixed = Gust { velocity: stirred.velocity.lerp(gust.velocity, t), gradient: stirred.gradient * (1.0 - t) + gust.gradient * t };
                    (before.lerp(mean, t), mixed)
                }
                None => (mean, Gust { velocity: gust.velocity * t, gradient: gust.gradient * t }),
            }
        }
        _ => (mean, gust),
    };
    Gust { velocity: mean + gust.velocity, ..gust }
}

/// The mean wind, ECEF, and the gust in it, with what changes slowly.
fn air(earth: &Earth, slow: impl FnOnce() -> Slow, local: &Local, span: f64) -> (DVec3, Gust) {
    let (Some(utc), true) = (earth.utc, earth.stirs()) else {
        return (local.frame * earth.weather.wind, Gust::NONE);
    };
    let slow = slow();
    let g = local.geodetic;
    let height = g.height - slow.ground;
    let mean = local.frame * mean_at(&earth.weather, g.lat, height, &slow);
    let scales = turbulence(&earth.weather, g.lat, height, g.height - (earth.sea_level)(g.lat, g.lon), &slow);
    (mean, gusts::at(&scales, geodesy::to_ecef(g), local.frame * DVec3::NEG_Z, local.frame * earth.weather.wind, utc, span))
}

impl<'a> Earth<'a> {
    /// Whether the air's motion differs from place to place: not on an
    /// earth without a time, nor in a dry calm that nothing stirs.
    pub(crate) fn stirs(&self) -> bool {
        let w = &self.weather;
        let rough = match w.turbulence {
            Turbulence::Off => false,
            Turbulence::Auto => w.clouds.layers().any(|l| l.kind == Kind::Cumulus),
            Turbulence::Light | Turbulence::Moderate | Turbulence::Severe => true,
        };
        self.utc.is_some() && (rough || w.wind != DVec3::ZERO || w.clouds.layers().any(clouds::rain::may))
    }

    /// The same earth with the mean wind at `pos` everywhere, steady: to
    /// solve a trim or a rest in.
    pub fn steady(&self, pos: DVec3) -> Earth<'a> {
        let wind = geodesy::local(pos).frame.conjugate() * self.wind(pos);
        Earth { weather: Weather { wind, ..self.weather }, utc: None, ..*self }
    }

    /// The mean wind at a place, ECEF, m/s.
    pub fn wind(&self, pos: DVec3) -> DVec3 {
        self.wind_near(&Around::default(), 0.0, pos)
    }

    /// The mean wind at a place near an aircraft, whose surroundings it
    /// has: what carries its bullets, or its smoke. It samples no ground.
    pub fn wind_near(&self, around: &Around, time: f64, pos: DVec3) -> DVec3 {
        if self.weather.wind == DVec3::ZERO {
            return DVec3::ZERO;
        }
        let local = geodesy::local(pos);
        if self.utc.is_none() {
            return local.frame * self.weather.wind;
        }
        let slow = around.at(time).unwrap_or_else(|| Slow::at(self, &local));
        let g = local.geodetic;
        local.frame * mean_at(&self.weather, g.lat, g.height - slow.ground, &slow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: f64 = 37.46 * std::f64::consts::PI / 180.0;

    fn weather(from: f64, speed: f64) -> Weather {
        Weather { wind: Weather::wind_from(from.to_radians(), speed), ..Weather::STANDARD }
    }

    /// Where a wind blows from, degrees.
    fn from(w: DVec3) -> f64 {
        (-w.y).atan2(-w.x).to_degrees().rem_euclid(360.0)
    }

    #[test]
    fn ten_metres_up_it_is_the_wind_reported() {
        for speed in [0.5, 2.57, 8.0, 25.0] {
            let w = weather(300.0, speed);
            let there = mean(&w, PLACE, 10.0, 1.0);
            assert!((there - w.wind).length() < 1e-3 * speed, "{speed} m/s: {there}");
        }
        assert_eq!(mean(&Weather::STANDARD, PLACE, 500.0, 0.3), DVec3::ZERO);
    }

    /// Høvsøre's neutral profile (Gryning et al. 2007, figure 2): 16.6 of
    /// the friction velocity at 10 m and 24.8 at 160 m, read off the figure.
    #[test]
    fn the_profile_is_the_one_measured_at_hovsore() {
        // Its easterly sector: grass and crops, 0.013 m, in a wind of about
        // 10 m/s at 10 m, at 56.4° N.
        let layer = Layer::reported(10.0, 0.013, 56.4f64.to_radians());
        for (height, measured) in [(10.0, 16.6), (40.0, 20.1), (100.0, 23.2), (160.0, 24.8)] {
            let got = layer.speed(height) / layer.friction;
            assert!((got / measured - 1.0).abs() < 0.04, "{height} m: {got:.1} against {measured}");
        }
    }

    /// The drag law's G/u*, with Zilitinkevich's A of 1.7, against the speed
    /// at the profile's top, from the smoothest to the roughest surface.
    #[test]
    fn the_top_of_the_layer_is_the_geostrophic_wind() {
        for roughness in [SEA, LAND, 0.1, 0.5] {
            for speed in [3.0, 10.0, 20.0] {
                let l = Layer::reported(speed, roughness, PLACE);
                let rossby = l.friction / (coriolis(PLACE) * roughness);
                let law = (rossby.ln() - 1.7).hypot(TURNING) / KARMAN;
                let got = l.speed(l.depth) / l.friction;
                assert!((got / law - 1.0).abs() < 0.08, "{roughness} m, {speed} m/s: {got:.1} against {law:.1}");
            }
        }
    }

    #[test]
    fn it_grows_and_turns_with_height() {
        let w = weather(300.0, 5.0);
        let aloft = mean(&w, PLACE, 3000.0, 1.0);
        assert!((1.5..2.2).contains(&(aloft.length() / 5.0)), "{} m/s aloft", aloft.length());
        // Veered in the north, backed as much in the south.
        assert!((315.0..330.0).contains(&from(aloft)), "from {}", from(aloft));
        let south = mean(&w, -PLACE, 3000.0, 1.0);
        assert!((from(south) + from(aloft) - 600.0).abs() < 1e-6, "from {}", from(south));
        // No way back on the way up, and no step: each metre adds no more
        // than the logarithm that it starts as.
        let friction = country(&w, PLACE).unwrap().friction;
        let mut before = mean(&w, PLACE, 1.0, 1.0);
        for i in 2..3000 {
            let now = mean(&w, PLACE, i as f64, 1.0);
            let most = 1.5 * friction / KARMAN / (i as f64 - 1.0) + 0.02;
            assert!(now.length() >= before.length() && (now - before).length() < most, "{i} m");
            before = now;
        }
    }

    #[test]
    fn it_is_stronger_near_the_sea_and_the_same_aloft() {
        let w = weather(270.0, 8.0);
        let (land, sea) = (mean(&w, PLACE, 10.0, 1.0), mean(&w, PLACE, 10.0, 0.0));
        assert!((1.15..1.5).contains(&(sea.length() / land.length())), "{} m/s at sea", sea.length());
        let (land, sea) = (mean(&w, PLACE, 5000.0, 1.0), mean(&w, PLACE, 5000.0, 0.0));
        assert!((sea.length() / land.length() - 1.0).abs() < 1e-3);
    }

    /// The air over `ground`, m, as a function of m to the north of here.
    fn over(ground: impl Fn(f64) -> f64, north: f64, height: f64, speed: f64) -> (DVec3, Slow) {
        let start = geodesy::Geodetic { lat: PLACE, lon: 0.4, height: 0.0 };
        let base = geodesy::local(geodesy::to_ecef(start));
        let shape = |lat: f64, _: f64| ground((lat - PLACE) * geodesy::meridian_radius(PLACE));
        let earth = Earth { ground: &shape, weather: weather(180.0, speed), utc: Some(0.0), ..Earth::SMOOTH };
        let place = base.offset(DVec3::X * north);
        let local = geodesy::local(geodesy::to_ecef(geodesy::Geodetic { height: ground(north) + height, ..place }));
        let slow = Slow::at(&earth, &local);
        (mean_at(&earth.weather, PLACE, height, &slow), slow)
    }

    #[test]
    fn along_a_plane_it_blows_along_the_plane() {
        let (w, _) = over(|x| 100.0 + 0.1 * x, 0.0, 200.0, 10.0);
        assert!((-w.z / w.truncate().length() / 0.0995 - 1.0).abs() < 0.03, "{w}");
        assert!(over(|_| 100.0, 0.0, 200.0, 10.0).0.z.abs() < 1e-9);
    }

    /// Over waves of ground a cos(kx) the flow of a fluid without friction
    /// rises at U a k exp(-kz) sin(kx) (Lamb, "Hydrodynamics", section 246).
    #[test]
    fn over_waves_it_rises_as_a_potential_flow_does() {
        let (a, length) = (50.0, 4000.0);
        let k = TAU / length;
        for height in [100.0, 300.0, 600.0] {
            let (w, _) = over(|x| 200.0 - a * (k * x).cos(), length / 4.0, height, 10.0);
            let law = w.truncate().length() * a * k * (-k * height).exp();
            // Within a tenth of the rise at the ground.
            assert!((-w.z - law).abs() < 0.1 * w.truncate().length() * a * k, "{height} m: {} against {law}", -w.z);
            let (lee, _) = over(|x| 200.0 - a * (k * x).cos(), 3.0 * length / 4.0, height, 10.0);
            assert!((lee.z + w.z).abs() < 0.1 * lee.z, "{} up, {} down", -w.z, lee.z);
        }
    }

    /// A ridge 300 m high with slopes of one in two: lift before it, a
    /// rotor behind it, and neither well above nor far behind.
    #[test]
    fn behind_a_steep_crest_there_is_a_rotor() {
        let ridge = |x: f64| 100.0 + (300.0 - 0.5 * x.abs()).max(0.0);
        let at = |x: f64, height: f64| over(ridge, x, height, 10.0);
        let (before, behind) = (at(-300.0, 100.0), at(600.0, 60.0));
        assert!(-before.0.z > 2.0 && before.1.wake == 0.0, "{before:?}");
        assert!(behind.1.wake > 0.9 && behind.0.truncate().length() < 6.0, "{behind:?}");
        assert!((250.0..310.0).contains(&behind.1.crest), "{behind:?}");
        let rough = |s: &(DVec3, Slow), height: f64| turbulence(&weather(180.0, 10.0), PLACE, height, height, &s.1)[3].vertical;
        assert!((2.0..4.0).contains(&rough(&behind, 60.0)), "{} m/s", rough(&behind, 60.0));
        assert_eq!(rough(&at(600.0, 500.0), 500.0), 0.0);
        assert!(at(5000.0, 60.0).1.wake < 0.05, "{:?}", at(5000.0, 60.0));
        // Behind a gentle hill of the same height the wind keeps to the ground.
        assert_eq!(over(|x| 100.0 + (300.0 - 0.1 * x.abs()).max(0.0), 1000.0, 60.0, 10.0).1.wake, 0.0);
    }

    /// The air changes over some seconds when the weather does, from a
    /// calm too and to one, and when a flight starts; then it is as it is.
    #[test]
    fn the_air_never_jumps() {
        let local = geodesy::local(geodesy::to_ecef(geodesy::Geodetic { lat: PLACE, lon: 0.4, height: 300.0 }));
        let earth = |w: Weather, time: f64| Earth { weather: w, utc: Some(1_776_718_800.0 + time), ..Earth::SMOOTH };
        let severe = Weather { turbulence: Turbulence::Severe, ..weather(200.0, 12.0) };
        let calm = weather(0.0, 0.0);
        let kinds = [severe, calm, weather(90.0, 6.0), calm, severe];
        let mut around = Around::default();
        let (mut last, mut jump) = (None, 0f64);
        for n in 0..kinds.len() * 1000 {
            let (time, now) = (n as f64 * 0.01, kinds[n / 1000]);
            if n > 0 && n % 1000 == 0 {
                around = around.changed(&kinds[n / 1000 - 1], 0.0, time);
            }
            around = around.after(&earth(now, time), time, &local);
            let v = at(&earth(now, time), &around, time, &local, 0.0).velocity;
            let settled = local.frame * mean_at(&now, PLACE, 300.0, &around.at(time).unwrap_or_default());
            if n == 0 {
                assert!((v - settled).length() < 1e-9, "a start in a gust of {} m/s", (v - settled).length());
            }
            jump = jump.max(last.map_or(0.0, |last: DVec3| (v - last).length()));
            last = Some(v);
        }
        // 12 m/s of wind goes in 4 s at no more than 6 m/s², and a severe
        // gust adds as much.
        assert!(jump < 0.15, "{jump} m/s in 10 ms");
        assert_eq!(around.eased, None);
    }

    #[test]
    fn the_equator_and_the_poles_have_a_wind() {
        let w = weather(90.0, 6.0);
        for lat in [-90.0f64, -15.0, -1.0, 0.0, 1.0, 15.0, 90.0] {
            for height in [0.0, 10.0, 300.0, 20_000.0] {
                let there = mean(&w, lat.to_radians(), height, 0.5);
                assert!(there.is_finite() && there.length() < 14.0, "{lat}°, {height} m: {there}");
            }
        }
        // It turns neither way on the equator.
        assert!((from(mean(&w, 0.0, 5000.0, 1.0)) - 90.0).abs() < 1e-9);
    }
}
