//! Where a pull and a push stop: at speed the full force is more than a wing
//! bears. The stop is just short of the limit loads of `sim::structure`, for
//! the aircraft's weight, its roll and its flaps as they are. A key is all or
//! nothing, and has no more than that (`stopped`). A stick, a pad's or a
//! mouse's, has no more up to `SOFT` of its travel, and its full force at the
//! end (`softened`): a pilot feels 40 pounds in the hand, and a player's thumb
//! feels nothing.

use sim::structure::strain;
use sim::{Aircraft, Controls, Earth, State, step};

/// How much of the limit load a stopped pull reaches.
const SHARE: f64 = 0.92;

/// The share of a stick's travel that keeps within the stop: a choice.
pub const SOFT: f64 = 0.9;

/// How far ahead the load is looked at, s, and in what steps: as far as the
/// lift lags the stick, which is longer in a large aircraft: at least, and for
/// each metre of the chord. It is looked at again in each frame.
const AHEAD: (f64, f64) = (0.5, 0.2);
const STEP: f64 = 0.04;

/// No wing here gives a larger coefficient of lift, flaps and all.
const MOST_LIFT: f64 = 2.5;

/// How many forces between none and all are tried.
const LOOKS: usize = 2;

/// How much of what it bears the airframe bears at a load factor.
fn borne(ac: &Aircraft, s: &State, load: f64) -> f64 {
    let strain = strain(ac, s, load, 0.0, 0.0);
    strain.wings[0].max(strain.wings[1]).max(strain.flaps)
}

/// `controls`, whose pitch a stick gave: up to `SOFT` of its travel with no
/// more of it than the airframe bears, and from there on to its full force.
pub fn softened(ac: &Aircraft, earth: &Earth, s: &State, controls: Controls) -> Controls {
    if controls.pitch.abs() >= 1.0 {
        return controls;
    }
    let past = ((controls.pitch.abs() - SOFT) / (1.0 - SOFT)).max(0.0);
    let within = stopped(ac, earth, s, controls);
    Controls { pitch: within.pitch + (controls.pitch - within.pitch) * past, ..controls }
}

/// `controls`, whose pitch the keys gave, with no more of it than the
/// airframe bears. In a flight in which no load breaks it, as they are.
pub fn stopped(ac: &Aircraft, earth: &Earth, s: &State, controls: Controls) -> Controls {
    if !earth.loads_break || s.crashed || controls.pitch == 0.0 {
        return controls;
    }
    // At most speeds the wing stalls first.
    let local = sim::geodesy::local(s.pos);
    let at = local.geodetic;
    let air = earth.weather.air(earth.altitude(at.lat, at.lon, at.height));
    let lift = 0.5 * air.density * (s.vel - earth.wind(s.pos)).length_squared() * ac.wing_area * MOST_LIFT;
    let load = lift / (sim::mass::properties(ac, s).mass * sim::atmosphere::G0);
    if borne(ac, s, load * controls.pitch.signum()) < SHARE {
        return controls;
    }
    let earth = &Earth { loads_break: false, solids: &[], ..*earth };
    let ahead = |pitch: f64| {
        let held = Controls { pitch, ..controls };
        let path = std::iter::successors(Some(*s), |s| Some(step(ac, earth, s, &held, STEP)));
        path.skip(1).take((AHEAD.0.max(AHEAD.1 * ac.chord) / STEP).round() as usize).map(|s| borne(ac, &s, s.load_factor)).fold(0.0, f64::max)
    };
    let most = ahead(controls.pitch);
    if most <= SHARE {
        return controls;
    }
    // Between that and no force, on the line through the two, and again on
    // the shorter line with what is found: the load is no straight line where
    // the wing stalls or the speed is near that of sound.
    let bracket = (0..LOOKS).fold([(0.0, ahead(0.0)), (controls.pitch, most)], |[under, over], _| {
        let pitch = between(under, over);
        let at = (pitch, ahead(pitch));
        if at.1 > SHARE { [under, at] } else { [at, over] }
    });
    Controls { pitch: between(bracket[0], bracket[1]), ..controls }
}

/// The force on the line through two and their loads that gives `SHARE`; the
/// first where it already bears more.
fn between((under, less): (f64, f64), (over, more): (f64, f64)) -> f64 {
    if less >= SHARE { under } else { under + (over - under) * (SHARE - less) / (more - less) }
}
