//! Ground observer shot placement, tracking and cuts. The observer stands
//! outside of what stands there (`sight`), where the aircraft can be seen.

use glam::{DMat3, DQuat, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, Earth};

use crate::flight::Flight;
use crate::sight;

const EYE_HEIGHT: f64 = 1.7;
const MIN_TRACK_SPEED: f64 = 5.0;
const SHORT_HOLD: f64 = 4.5;
const RECESSION_HOLD: f64 = 1.6;
const MAX_HOLD: f64 = 22.0;
/// How long the aircraft is hidden behind something before the observer
/// looks for another place, and looks again, s.
const HIDDEN: f64 = 1.0;
/// How long before the earliest cut the next place is known (`stands`), s.
const NOTICE: f64 = 2.0;

/// Where the observer looks for a free place: these distances round the
/// planned one, m, each in eight directions. A block of a city is some 100 m.
const ROUND: [f64; 4] = [25.0, 50.0, 80.0, 120.0];
/// Where a pass sounds as if heard from, in spans: near enough to stand out
/// over the chase camera, and far enough that the loudest aircraft (the F4U)
/// leaves the limiter alone in cruise (sound/tests/synth.rs).
const HEARD_FROM: f64 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shot {
    #[default]
    Crossing,
    Broadside,
    Approach,
}

impl Shot {
    fn next(self) -> Self {
        match self {
            Self::Crossing => Self::Broadside,
            Self::Broadside => Self::Approach,
            Self::Approach => Self::Crossing,
        }
    }

    /// Lead time (s) and lateral stand-off (m) from the horizontal track.
    fn placement(self, speed: f64, agl: f64) -> (f64, f64) {
        match self {
            Self::Crossing => (3.0, (speed * 0.55).max(28.0).max((agl * 0.20).min(800.0))),
            Self::Broadside => (2.3, (160.0 + speed * 1.45).max((agl * 2.4).min(3000.0))),
            Self::Approach => (7.0, (speed * 0.55).max(52.0).max((agl * 0.34).min(1400.0))),
        }
    }

    fn lens(self, span: f64, pass_range: f64) -> f32 {
        match self {
            Self::Crossing => (6.0 * span / pass_range).atan().to_degrees().clamp(1.8, 55.0),
            Self::Broadside => 38.0,
            Self::Approach => (3.5 * span / pass_range).atan().to_degrees().clamp(1.3, 39.0),
        }.to_radians() as f32
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Closest {
    range: f64,
    time: f64,
}

fn default_lens() -> f32 {
    20f32.to_radians()
}

/// A shot holds an ECEF anchor and a lens until its cut. The extra
/// fields default when reading a snapshot from the original observer.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Observer {
    pub eye: [f64; 3],
    pub since: f64,
    #[serde(default)]
    pub shot: Shot,
    #[serde(default)]
    left: bool,
    #[serde(default = "default_lens")]
    fov_y: f32,
    /// How near the aircraft should pass, m: the lens and the sound's
    /// level are set for it. 0 in an older snapshot.
    #[serde(default)]
    pass_range: f64,
    #[serde(default)]
    closest: Option<Closest>,
    #[serde(default)]
    image_right: Option<[f64; 3]>,
    /// How long something has been between it and the aircraft, s.
    #[serde(default)]
    hidden: f64,
}

/// How good a place is, the worst first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sees {
    /// It is inside something.
    Nothing,
    /// Something hides the aircraft.
    Surroundings,
    /// Something hides where the aircraft passes.
    Aircraft,
    Pass,
}

impl Observer {
    pub fn start(ac: &Aircraft, earth: &Earth, flight: &Flight) -> Self {
        Self::place(ac, earth, flight, Shot::Crossing, false).0
    }

    /// The planned place if it is free, or else the first free one round it;
    /// where none is, the first of the best.
    fn place(ac: &Aircraft, earth: &Earth, flight: &Flight, shot: Shot, left: bool) -> (Self, Sees) {
        let pos = flight.state.pos;
        let pass = pos + flight.state.vel * shot.placement(0.0, 0.0).0;
        let sees = |eye: DVec3| match earth.stands {
            [] => Sees::Pass,
            stands if sight::within(stands, eye) => Sees::Nothing,
            stands if !sight::is_free(stands, eye, pos) => Sees::Surroundings,
            stands if !sight::is_free(stands, eye, pass) => Sees::Aircraft,
            _ => Sees::Pass,
        };
        let round = ROUND.iter().flat_map(|&far| (0..8).map(move |n| DVec2::from_angle(n as f64 * std::f64::consts::FRAC_PI_4) * far));
        let mut best: Option<(Self, Sees)> = None;
        for off in std::iter::once(DVec2::ZERO).chain(round) {
            let there = Self::placed(ac, earth, flight, shot, left, off);
            let sees = sees(DVec3::from_array(there.eye));
            if best.is_none_or(|(_, b)| sees > b) {
                best = Some((there, sees));
            }
            if sees == Sees::Pass {
                break;
            }
        }
        best.expect("the planned place at least")
    }

    /// The places whose surroundings must be known: where the observer
    /// stands, and where the next shot is planned when a cut is near.
    pub fn stands(self, ac: &Aircraft, earth: &Earth, flight: &Flight) -> Vec<DVec3> {
        let age = flight.state.time - self.since;
        let leaves = self.closest.is_some_and(|c| c.time < flight.state.time) || self.hidden > 0.0 || age >= MAX_HOLD - NOTICE;
        let next = (leaves && age >= SHORT_HOLD - NOTICE).then(|| Self::placed(ac, earth, flight, self.shot.next(), !self.left, DVec2::ZERO).eye);
        std::iter::once(self.eye).chain(next).map(DVec3::from_array).collect()
    }

    /// `off`: how far from the planned place, along the track and to the
    /// right of it, m.
    fn placed(ac: &Aircraft, earth: &Earth, flight: &Flight, shot: Shot, left: bool, off: DVec2) -> Self {
        let state = &flight.state;
        let local = geodesy::local(state.pos);
        let velocity = local.frame.conjugate() * state.vel;
        let speed = velocity.x.hypot(velocity.y);
        let heading = if speed >= MIN_TRACK_SPEED { velocity.y.atan2(velocity.x) } else { flight.chase_heading };
        let forward = DVec3::new(heading.cos(), heading.sin(), 0.0);
        let right = DVec3::new(-heading.sin(), heading.cos(), 0.0);
        let agl = (local.geodetic.height - (earth.ground)(local.geodetic.lat, local.geodetic.lon)).max(0.0);
        let (lead, stand_off) = shot.placement(speed, agl);
        let side = (if left { -stand_off } else { stand_off }) + off.y;
        let place = local.offset(forward * ((lead * speed).max(32.0) + off.x) + right * side);
        let height = (earth.ground)(place.lat, place.lon) + EYE_HEIGHT;
        let eye = geodesy::to_ecef(Geodetic { height, ..place });
        let pass_range = side.abs().hypot(local.geodetic.height - height);
        Self {
            eye: eye.to_array(),
            since: state.time,
            shot,
            left,
            fov_y: shot.lens(ac.wing_span, pass_range),
            pass_range,
            closest: None,
            image_right: None,
            hidden: 0.0,
        }
    }

    /// The gain of the shot's sound with the aircraft at `distance`, m: a
    /// recordist's level, set before the pass so that at its closest the
    /// aircraft is as loud as from `HEARD_FROM` away. It holds through
    /// the shot, so that the aircraft is heard to come and go; one that
    /// comes nearer than was planned for is turned down. The ground at the
    /// observer's feet returns as much again, which the level allows for.
    pub fn gain(self, ac: &Aircraft, distance: f64) -> f64 {
        (self.pass_range.min(distance) / (HEARD_FROM * ac.wing_span)).max(1.0) / std::f64::consts::SQRT_2
    }

    pub(crate) fn advance(mut self, ac: &Aircraft, earth: &Earth, flight: &Flight, dt: f64) -> Self {
        let state = &flight.state;
        let (eye, forward, up, north) = self.sight_line(earth, state.pos);
        let offset = (state.pos - eye).cross(up);
        let velocity = state.vel.cross(up);
        let range = offset.length();
        let speed = velocity.length();
        let radial_speed = offset.normalize_or_zero().dot(velocity);
        let now = state.time;
        let closest = self.closest.filter(|closest| closest.range <= range)
            .unwrap_or(Closest { range, time: now });
        let age = now - self.since;
        // A turn can miss the original pass point. Measure recession from
        // the actual closest point, in the ground plane, so altitude changes
        // and a missed crossing plane cannot pin the shot.
        let receded = now - closest.time >= RECESSION_HOLD
            && range - closest.range >= (speed * 1.5).max(25.0).max(closest.range * 0.12)
            && radial_speed > 0.0;
        // An orbit can stay at nearly constant range. Give it a new
        // viewpoint eventually, without cutting on an inbound leg.
        let stalled = age >= MAX_HOLD && radial_speed >= -1.0;
        if speed >= MIN_TRACK_SPEED && ((age >= SHORT_HOLD && receded) || stalled) {
            return Self::place(ac, earth, flight, self.shot.next(), !self.left).0;
        }
        // What stands there can come after the shot began.
        if sight::within(earth.stands, eye) {
            let (there, sees) = Self::place(ac, earth, flight, self.shot, self.left);
            if sees > Sees::Nothing {
                return there;
            }
        }
        self.hidden = if sight::is_free(earth.stands, eye, state.pos) { 0.0 } else { self.hidden + dt };
        if self.hidden >= HIDDEN {
            let (there, sees) = Self::place(ac, earth, flight, self.shot.next(), !self.left);
            if sees > Sees::Surroundings {
                return there;
            }
            self.hidden = 0.0;
        }
        self.closest = Some(closest);
        let horizon_right = forward.cross(up);
        let right = self.right(forward, horizon_right, north);
        // Carry the image's right axis through the zenith, where the
        // horizon is undefined. Ease it back to level after the pass.
        let right = if horizon_right.length_squared() > 0.04 {
            let level = horizon_right.normalize();
            let roll = forward.dot(right.cross(level)).atan2(right.dot(level));
            let correction = roll.clamp(-1.75 * dt, 1.75 * dt);
            DQuat::from_axis_angle(forward, correction) * right
        } else {
            right
        };
        self.image_right = Some(right.to_array());
        self
    }

    fn sight_line(self, earth: &Earth, target: DVec3) -> (DVec3, DVec3, DVec3, DVec3) {
        let local = geodesy::local(DVec3::from_array(self.eye));
        let up = local.frame * DVec3::NEG_Z;
        let north = local.frame * DVec3::X;
        // Keep the same site if finer elevation data arrives after the cut.
        let place = local.geodetic;
        let eye = geodesy::to_ecef(Geodetic {
            height: (earth.ground)(place.lat, place.lon) + EYE_HEIGHT,
            ..place
        });
        let direction = (target - eye).try_normalize().unwrap_or(north);
        let forward = if self.shot == Shot::Broadside {
            // Put the aircraft above centre to leave room for foreground.
            // The offset eases away when the sight line is nearly vertical.
            let image_up = up - direction * up.dot(direction);
            (direction - image_up * (f64::from(self.fov_y) * 0.32).tan()).normalize()
        } else {
            direction
        };
        (eye, forward, up, north)
    }

    fn right(self, forward: DVec3, horizon_right: DVec3, north: DVec3) -> DVec3 {
        let projected = self.image_right.map(DVec3::from_array).and_then(|right| {
            (right - forward * right.dot(forward)).try_normalize()
        });
        projected.or_else(|| horizon_right.try_normalize())
            .unwrap_or_else(|| forward.cross(north).normalize())
    }

    pub fn view(self, earth: &Earth, target: DVec3) -> (DVec3, DQuat, f32) {
        let (eye, forward, up, north) = self.sight_line(earth, target);
        let right = self.right(forward, forward.cross(up), north);
        let rotation = DQuat::from_mat3(&DMat3::from_cols(right, right.cross(forward), -forward));
        (eye, rotation, self.fov_y)
    }
}
