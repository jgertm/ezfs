//! Where the keyboard's pull and push stop: a key is all or nothing, and at
//! speed its full force is more than a wing bears. The stop is just short of
//! the limit loads of `sim::structure`, for the aircraft's weight, its roll
//! and its flaps as they are. A stick has no such stop: the hand on it feels
//! how far it goes.

use sim::structure::strain;
use sim::{Aircraft, Controls, Earth, State, step};

/// How much of the limit load the keys reach.
const SHARE: f64 = 0.95;

/// How far ahead the load is looked at, s, and in what steps: as far as the
/// lift lags the stick, which is longer in a large aircraft: at least, and for
/// each metre of the chord. It is looked at again in each frame.
const AHEAD: (f64, f64) = (0.3, 0.12);
const STEP: f64 = 0.02;

/// No wing here gives a larger coefficient of lift, flaps and all.
const MOST_LIFT: f64 = 2.5;

/// The least that the full force adds to the load, where it is looked for.
const LEAST: f64 = 0.5;

/// How much of what it bears the airframe bears at a load factor.
fn borne(ac: &Aircraft, s: &State, load: f64) -> f64 {
    let strain = strain(ac, s, load, 0.0, 0.0);
    strain.wings[0].max(strain.wings[1]).max(strain.flaps)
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
    // On the line through that and a little less.
    let less = controls.pitch * 0.9;
    let slope = ((most - ahead(less)) / (controls.pitch - less).abs()).max(LEAST);
    let pitch = (controls.pitch.abs() - (most - SHARE) / slope).max(0.0);
    Controls { pitch: pitch.copysign(controls.pitch), ..controls }
}
