//! The camera's exposure, set from what the light meter reads
//! (`Stats::metered`), the way an eye adapts.
//!
//! The eye adapts to the luminance it sees: the picture's log-average
//! (Reinhard et al., "Photographic Tone Reproduction for Digital Images",
//! SIGGRAPH 2002), which the meter reads (shaders/meter.wgsl). But a
//! picture that is mostly darkness, black space behind the earth's limb
//! or a night sky over dark ground, does not make the eye that sees it
//! adapt as if the world were dark: it is adapted to the light the world
//! is lit by. So the meter also reads the illuminance E where the camera
//! is, as an incident-light meter would, and the luminance adapted to is
//! never less than the middle grey that reading gives by ISO 2720 (1974,
//! "General purpose photographic exposure meters (photoelectric type)"),
//! L = E K / C, with the calibration constants of a reflected-light meter,
//! K = 12.5, and of a flat incident-light one, C = 250: one twentieth of
//! the illuminance. Looking into a sunset, the picture is the brighter;
//! looking at a sunlit runway, the two agree; looking at the earth from
//! space, or at a night sky, the light is the brighter.
//!
//! By day the luminance adapted to is exposed to the tone curve's middle
//! grey, 0.26 before the curve and 0.18 after it (tonemap.wgsl).
//!
//! An eye does not see a night scene as a dim day one. Below daylight its
//! sensitivity stops keeping up with the light, and below starlight it
//! stops growing at all. How far it keeps up is the threshold-versus-
//! intensity curves of the rods and the cones in Ferwerda, Pattanaik,
//! Shirley and Greenberg, "A Model of Visual Adaptation for Realistic
//! Image Synthesis" (SIGGRAPH 1996, equations 1 and 2): the smallest
//! difference in luminance the adapted eye sees, t(L). Shown to an eye
//! adapted to a display, a scene adapted to L is to be scaled by the
//! ratio of thresholds, so the exposure goes as 1 / t(L) rather than
//! 1 / L. In daylight t is proportional to L (Weber's law) and the two
//! agree; at night t falls more slowly than L, and so the picture
//! darkens: by about 3 stops against day for a full-moon night, 9 for a
//! moonless one.
//!
//! On a display of 100 cd/m² that leaves a moonless night entirely
//! below what it shows. So the exposure takes three quarters of the
//! model's darkening, in stops: a choice, not Ferwerda's, the most that
//! leaves the airglow and the stars of a moonless night in sight with the
//! tone curve's toe (tonemap.wgsl). Less would put a moonless sky above a
//! moonlit one: its airglow is many times brighter than its starlit
//! ground, which is most of what the eye adapts to.
//!
//! Adaptation takes time: from one reading to the next the exposure goes
//! a fraction 1 - exp(-dt / τ) of the way to the new one, τ being 0.1 s
//! for cones and 0.4 s for rods, mixed by the rods' share of vision as
//! the tone curve's night vision mixes them (Krawczyk, Myszkowski and
//! Seidel, "Perceptual Effects in Real-time Tone Mapping", SCCG 2005).
//! That is the eye's quick adaptation; its slow dark adaptation, over
//! tens of minutes, is not modelled. A picture that must not change,
//! `still`, jumps to it.
//!
//! A reading is of the light as exposed (meter.wgsl), and holds less the
//! further the exposure it was drawn with is from right: a moonless
//! night drawn at the day's exposure is mostly below what the scene's
//! 16-bit floats hold. So a reading speaks only for the exposure it was
//! drawn with (`Metered::ev100`), and the exposure has settled when the
//! meter, reading a frame drawn at an exposure, asks for that exposure
//! again. A `still` picture goes from the default exposure through what
//! each reading asks for until one does, and then stays there: the
//! exposure it settles at follows from the scene and nothing else, not
//! from how many frames the readings took to come back.

use crate::Metered;

/// The exposed value middle grey is given, before the tone curve.
const KEY: f64 = 0.26;

/// ISO 2720's calibration constants: K for reflected-light meters, C for
/// flat incident-light ones.
const K: f64 = 12.5;
const C: f64 = 250.0;

/// A daylight luminance, cd/m², that the exposure is made to agree with
/// the eye's at: middle grey on a sunny day, the sunny-16 rule's
/// 3,900 cd/m².
const DAY_LUMINANCE: f64 = 3900.0;

/// The share of the model's darkening at night that is taken.
const NIGHT_DARKENING: f64 = 0.75;

/// The most the brightest 2% of a picture are exposed to in twilight, on
/// average (the meter's `highlight`), before the tone curve: 1.0, which
/// the curve takes to 0.62 of white. Those are the sky over the sunset.
const TWILIGHT_HIGHLIGHT: f64 = 1.0;

/// The same at night, where they are lit towns: 0.5, a choice, by which
/// a town is dark ground with lights on it, and not a bright surface.
/// Towns are 3,000 K and warmer, their red half as much again as their
/// luminance: at 2.0 the red of 2% of `bay-area-night` clipped and its
/// towns turned an even yellow.
const NIGHT_HIGHLIGHT: f64 = 0.5;

/// Between which elevations of the sun the one goes to the other,
/// degrees: from 8 below the horizon, a choice, where the glow of the
/// sunset is still the brightest of the picture, to the end of nautical
/// twilight.
const TWILIGHT: (f64, f64) = (-8.0, -12.0);

/// The most the brightest 2% are exposed to with the sun at an
/// elevation, in proportion by its logarithm between the two.
fn highlight_exposed(sun: f64) -> f64 {
    let night = ((sun - TWILIGHT.0) / (TWILIGHT.1 - TWILIGHT.0)).clamp(0.0, 1.0);
    TWILIGHT_HIGHLIGHT * (NIGHT_HIGHLIGHT / TWILIGHT_HIGHLIGHT).powf(night)
}

/// The luminance the eye adapts to for a reading of the meter, cd/m²:
/// the picture's log-average, and no less than ISO 2720's middle grey
/// for the light where the camera is, with the luminance the lights add
/// where the eye looks: their veils at the fixation point (CIE 146's
/// disability glare, which is weighted by each light's angle from it)
/// and the ground the aircraft's own lights light. An eye near bright
/// lights adapts to them however dark the rest of the picture is, but
/// by the veil where it looks, not by the light's whole flux spread over
/// the field.
pub fn adapting_luminance(reading: Metered) -> f64 {
    reading.picture.exp2().max(reading.incident.exp2() * K / C + reading.lights.exp2())
}

/// log10 of the rods' threshold at a luminance, cd/m²: Ferwerda et al.
/// (1996), equation 2.
fn rod_threshold(log_l: f64) -> f64 {
    if log_l <= -3.94 {
        -2.86
    } else if log_l >= -1.44 {
        log_l - 0.395
    } else {
        (0.405 * log_l + 1.6).powf(2.18) - 2.86
    }
}

/// log10 of the cones' threshold: Ferwerda et al. (1996), equation 1.
fn cone_threshold(log_l: f64) -> f64 {
    if log_l <= -2.6 {
        -0.72
    } else if log_l >= 1.9 {
        log_l - 1.255
    } else {
        (0.249 * log_l + 0.65).powf(2.7) - 0.72
    }
}

/// log10 of the eye's threshold: whichever of rods and cones sees the
/// smaller difference.
fn threshold(luminance: f64) -> f64 {
    let log_l = luminance.max(1e-12).log10();
    rod_threshold(log_l).min(cone_threshold(log_l))
}

/// How many stops darker than a day scene a scene adapted to
/// `luminance` looks, by Ferwerda's model: 0 in daylight.
pub fn darkening(luminance: f64) -> f64 {
    // The exposure going as 1 / L against going as 1 / t, relative to
    // where they agree.
    let full = (DAY_LUMINANCE / luminance).log2();
    let thresholds = (threshold(DAY_LUMINANCE) - threshold(luminance)) * 10f64.log2();
    (full - thresholds).max(0.0)
}

/// The exposure value at ISO 100 for a reading of the meter.
///
/// At night a picture with lights in it is mostly dark, and the eye
/// adapted to its darkness would see a lit city as white: the global
/// exposure has nothing of the local adaptation with which an eye looks
/// from the dark bay to the bright town. So, at night, the exposure is
/// also held to keep the brightest 2% of the picture at no more than
/// `highlight_exposed` on average: the darker of the two, by as much of the second
/// as the eye is in its night (a stop's darkening or more takes all of
/// it, day none). By day nothing changes: the sun's disc and its
/// glitter are the highlights there, and the curve's shoulder is for
/// them.
pub fn target(reading: Metered) -> f32 {
    let luminance = adapting_luminance(reading);
    let dark = darkening(luminance);
    // render::exposure is 1 / (1.2 * 2^ev); exposed, middle grey is to
    // be the key, less the darkening of night.
    let ev = (luminance / (1.2 * KEY)).log2() + NIGHT_DARKENING * dark;
    let highlights = reading.highlight - (1.2 * highlight_exposed(reading.sun)).log2();
    let night = dark.clamp(0.0, 1.0);
    ev.max(ev + (highlights - ev).max(0.0) * night) as f32
}

/// The rods' share of vision at a luminance, cd/m²: see tonemap.wgsl.
fn rods(luminance: f64) -> f64 {
    0.04 / (0.04 + luminance)
}

/// How the exposure stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exposure {
    pub ev100: f32,
    /// Whether a reading has been taken yet.
    pub metered: bool,
    /// Whether the last reading asked for the exposure there is: the
    /// picture will not get brighter or darker by itself.
    pub settled: bool,
    /// A still's exposure before its last step: where a reading asking
    /// to go back to it ends the way (`update`).
    pub left: f32,
    /// A still's steps since it was last settled, or since its first
    /// reading: one that takes more than `STILL_STEPS` will not settle.
    pub steps: u32,
}

/// Maximum exposure steps for a still image.
/// A scene can oscillate when exposure changes the light that the meter measures.
/// The page reports the failure if the exposure does not settle.
pub const STILL_STEPS: u32 = 12;

impl Default for Exposure {
    /// Before any reading, set for daylight.
    fn default() -> Exposure {
        Exposure {
            ev100: 13.6,
            metered: false,
            settled: false,
            left: f32::NAN,
            steps: 0,
        }
    }
}

/// How far from what the meter asks for an exposure may be and count as
/// settled, EV, in flight.
const SETTLED: f32 = 0.02;

/// The same for a `still` picture, as fine as the meter reads: each of
/// its readings is in steps of 48 / 65,025 of a stop (meter.wgsl,
/// `bytes`), and what it reads of the scene is exposed light in 16-bit
/// floats, good to about a thousandth: so the same scene drawn at two
/// exposures a hair apart reads as much apart, and asks for exposures as
/// far apart as that (3.5e-4 EV at night, where the lights' veil, read
/// apart, flipped between two such readings). Within this a reading
/// agrees with the exposure it was drawn at.
const FIXED: f32 = 0.004;

/// The exposure after a reading, `dt` seconds after the last. The first
/// reading is taken at once. In flight the exposure then follows what
/// the meter asks for as an eye adapts, and has settled while the
/// reading of a frame agrees with the exposure it was drawn at, within
/// `SETTLED`: lights that flash count at their mean over their flashes
/// (meter.wgsl), so a live picture settles with them flashing.
///
/// A `still` picture goes by steps: from each reading of a frame drawn
/// at the exposure it has (others are of an exposure it has left, and
/// are passed over) to what that reading asks for, until one asks for
/// the exposure it was drawn at, within `FIXED`, or for the exposure of
/// the step before, which the meter's own steps can make it do for ever;
/// then it stays. The way from the first reading is the same each time
/// for the same scene, and so is where it ends.
pub fn update(exposure: Exposure, reading: Metered, dt: f64, still: bool) -> Exposure {
    let wanted = target(reading);
    if still && exposure.metered {
        if reading.ev100 != exposure.ev100 {
            return exposure;
        }
        if (wanted - reading.ev100).abs() < FIXED || wanted == exposure.left {
            return Exposure { settled: true, steps: 0, ..exposure };
        }
        return Exposure { ev100: wanted, metered: true, settled: false, left: exposure.ev100, steps: exposure.steps + 1 };
    }
    // Whether the frame read asks for the exposure it was drawn with.
    let tolerance = if still { FIXED } else { SETTLED };
    let agrees = (wanted - reading.ev100).abs() < tolerance;
    let ev100 = if still || !exposure.metered {
        wanted
    } else {
        let share = rods(adapting_luminance(reading));
        let tau = share * 0.4 + (1.0 - share) * 0.1;
        exposure.ev100 + (wanted - exposure.ev100) * (1.0 - (-dt / tau).exp()) as f32
    };
    Exposure {
        ev100,
        metered: true,
        // And the exposure from now on is that one, near enough.
        settled: agrees && (ev100 - reading.ev100).abs() < tolerance,
        left: exposure.ev100,
        steps: if still { exposure.steps + 1 } else { 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reading of a picture as dark as can be, under an illuminance
    /// of `e` lx.
    fn lx(e: f64) -> Metered {
        Metered {
            picture: -24.0,
            incident: e.log2(),
            highlight: -24.0,
            lights: -24.0,
            ev100: 0.0,
            sun: -90.0,
            frame: 0,
        }
    }

    /// Ferwerda's curves join where his pieces meet.
    #[test]
    fn the_thresholds_are_continuous() {
        for (f, joins) in [(rod_threshold as fn(f64) -> f64, [-3.94, -1.44]), (cone_threshold, [-2.6, 1.9])] {
            for x in joins {
                assert!((f(x - 1e-9) - f(x + 1e-9)).abs() < 0.015, "{x}: {} {}", f(x - 1e-9), f(x + 1e-9));
            }
        }
    }

    /// A sunny day is exposed by ISO 2720 for its light: 78 klx, the
    /// illuminance that makes middle grey the sunny-16 rule's
    /// 3,900 cd/m², gives EV 13.6.
    #[test]
    fn day_is_exposed_for_its_light() {
        assert!((target(lx(78_000.0)) - 13.6).abs() < 0.05, "{}", target(lx(78_000.0)));
        // Looking into a bright sky, the picture sets it.
        let sunset = Metered { picture: 3900f64.log2(), incident: 2000f64.log2(), highlight: 1e6f64.log2(), lights: -24.0, ev100: 0.0, sun: -90.0, frame: 0 };
        assert!((target(sunset) - 13.6).abs() < 0.05);
        assert_eq!(darkening(3900.0), 0.0);
        assert!(darkening(200.0) < 0.1);
    }

    /// Night is darker than day, and a moonless night darker than a
    /// moonlit one, by Ferwerda's thresholds halved.
    #[test]
    fn night_is_darker_and_starlight_darker_still() {
        // Full moon high: about 0.25 lx; starlight and airglow about
        // 0.001 lx.
        let exposed = |e: f64| {
            // What middle grey comes to, before the tone curve.
            let ev = target(lx(e)) as f64;
            adapting_luminance(lx(e)) / (1.2 * ev.exp2())
        };
        let (day, moon, stars) = (exposed(80_000.0), exposed(0.25), exposed(0.001));
        assert!((day - KEY).abs() < 0.01);
        assert!(day > 4.0 * moon && moon > 4.0 * stars, "{day} {moon} {stars}");
        // The model's own darkening: 3.2 stops for the moon, 9 for stars.
        let moonlit = darkening(adapting_luminance(lx(0.25)));
        let starlit = darkening(adapting_luminance(lx(0.001)));
        assert!((moonlit - 3.2).abs() < 0.2 && (starlit - 9.0).abs() < 0.5, "{moonlit} {starlit}");
        // Still within what a display shows: middle grey above the tone
        // curve's black.
        assert!(stars > 0.001, "{stars}");
    }

    /// A meter whose picture holds only what the exposure `ev100` it is
    /// drawn with lets through, as the scene's 16-bit floats do: light
    /// more than `range` stops below middle grey is lost, and reads as
    /// the darkest the meter reads.
    fn meter(e: f64, scene: f64, range: f64, ev100: f32) -> Metered {
        let floor = (1.2 * (ev100 as f64).exp2() * KEY).log2() - range;
        let picture = if scene.log2() < floor { -24.0 } else { scene.log2() };
        Metered { picture, incident: e.log2(), highlight: -24.0, lights: -24.0, ev100, sun: -90.0, frame: 0 }
    }

    #[test]
    fn still_pictures_settle_at_once_and_others_adapt() {
        let night = lx(0.25);
        let first = update(Exposure::default(), night, 0.016, true);
        assert!(!first.settled);
        let second = update(first, Metered { ev100: first.ev100, ..night }, 0.016, true);
        assert!(second.settled && second.ev100 == first.ev100);
        // Flying, a change of scene is followed over a fraction of a
        // second.
        let day = update(Exposure::default(), lx(80_000.0), 0.016, false);
        let later = update(day, night, 0.1, false);
        assert!(later.ev100 < day.ev100 && later.ev100 > target(night));
    }

    /// A still picture settles where the meter, reading a frame drawn at
    /// an exposure, asks for that exposure: not on a second reading of a
    /// frame drawn before the exposure moved, which comes back as often
    /// as not, and asks again for what the first did.
    #[test]
    fn a_still_picture_settles_where_its_reading_agrees_with_its_exposure() {
        // A moonless night whose sky, 1e-3 cd/m², is brighter than the
        // light on the ground gives, read through a scene that holds 12
        // stops below middle grey.
        let read = |ev100: f32| meter(0.001, 1e-3, 12.0, ev100);
        // Readings of the frames as drawn, each some frames late, and
        // with each arriving frame drawn before the exposure moves.
        let settle = |lag: usize| {
            let mut exposure = Exposure::default();
            let mut drawn = vec![exposure.ev100; lag + 1];
            for _ in 0..100 {
                exposure = update(exposure, read(drawn[0]), 0.016, true);
                if exposure.settled {
                    return exposure.ev100;
                }
                drawn.remove(0);
                drawn.push(exposure.ev100);
            }
            panic!("not settled: {exposure:?}");
        };
        let settled = settle(0);
        // Where the meter, drawn at it, asks for it.
        assert!((target(read(settled)) - settled).abs() < SETTLED, "{settled}");
        // Read at the day's exposure the sky is lost, and the light on
        // the ground alone asks for another exposure.
        assert!((target(read(Exposure::default().ev100)) - settled).abs() > 0.5);
        for lag in 1..4 {
            assert_eq!(settle(lag), settled, "{lag} frames late");
        }
    }

    /// A still picture whose meter reads a hair differently at two
    /// exposures a hair apart, each asking for the other, as the lights'
    /// veil read at night did, settles: it does not go back and forth.
    #[test]
    fn a_still_picture_that_would_go_back_and_forth_settles() {
        let (a, b) = (-1.209658f32, -1.210010f32);
        // Each frame drawn at one asks for the other, a little further
        // apart than the meter reads.
        let read = |ev100: f32| {
            let other = if ev100 == a { b } else { a };
            let base = Metered { picture: -5.6, incident: -1.86, highlight: -2.73, lights: -6.0, ev100, sun: -90.0, frame: 0 };
            let shift = other - target(base);
            Metered { picture: base.picture + shift as f64, ..base }
        };
        let mut exposure = update(Exposure::default(), read(13.6), 0.016, true);
        let mut seen = Vec::new();
        for _ in 0..10 {
            seen.push(exposure.ev100);
            exposure = update(exposure, read(exposure.ev100), 0.016, true);
            if exposure.settled {
                break;
            }
        }
        assert!(exposure.settled, "{seen:?}");
    }

    /// A still picture whose meter reads more than the step it makes
    /// counts its steps past `STILL_STEPS`.
    #[test]
    fn a_still_picture_that_cannot_settle_counts_its_steps() {
        // Each reading asks for the next of three exposures, round and
        // round, as kpao-short-final-night's went round six.
        let way = [0.2942f32, 0.3524, 0.3074];
        let read = |ev100: f32| {
            let next = way.iter().position(|&w| (w - ev100).abs() < 1e-4).map_or(way[0], |k| way[(k + 1) % way.len()]);
            // The picture whose reading asks for it, found by halving.
            let at = |picture: f64| Metered { picture, incident: -1.86, highlight: -24.0, lights: -24.0, ev100, sun: -90.0, frame: 0 };
            let (mut lo, mut hi) = (-30.0, 30.0);
            for _ in 0..80 {
                let mid = 0.5 * (lo + hi);
                if target(at(mid)) < next { lo = mid } else { hi = mid }
            }
            at(0.5 * (lo + hi))
        };
        let mut exposure = Exposure { ev100: way[0], metered: true, ..Exposure::default() };
        for _ in 0..=STILL_STEPS + 1 {
            exposure = update(exposure, read(exposure.ev100), 0.016, true);
        }
        assert!(!exposure.settled && exposure.steps > STILL_STEPS, "{exposure:?}");
    }

    /// A still picture settles within what the meter reads of one point
    /// from wherever its way there starts, and on the same exposure, to
    /// the bit, from the same start however late its readings come back:
    /// a page starts every still from the default exposure (a new page,
    /// `rescene`), so its way, and where it ends, is the scene's.
    #[test]
    fn a_still_picture_settles_at_one_point() {
        let read = |ev100: f32| Metered { picture: -2.8 + 0.0013 * (ev100 as f64 - 1.0), incident: -0.17, highlight: 1.03, lights: -24.0, ev100, sun: -90.0, frame: 0 };
        let settle = |start: f32, lag: usize| {
            let mut exposure = Exposure { ev100: start, ..Exposure::default() };
            let mut drawn = vec![start; lag + 1];
            for _ in 0..100 {
                exposure = update(exposure, read(drawn[0]), 0.016, true);
                if exposure.settled {
                    return exposure.ev100;
                }
                drawn.remove(0);
                drawn.push(exposure.ev100);
            }
            panic!("not settled: {exposure:?}");
        };
        let settled = settle(13.6, 0);
        for start in [-5.0, 0.0, 1.03, 2.0, 15.0] {
            assert!((settle(start, 0) - settled).abs() < FIXED, "from {start}");
        }
        for lag in 1..4 {
            assert_eq!(settle(13.6, lag), settled, "{lag} frames late");
        }
    }
 /// Lights in view, however dark the rest of the picture, darken the
    /// exposure as an eye near them adapts: their mean light is added to
    /// the floor the light where the camera is sets.
    #[test]
    fn lights_in_view_are_adapted_to() {
        let dark = Metered { picture: 1e-4f64.log2(), incident: 1e-3f64.log2(), highlight: -24.0, lights: -24.0, ev100: 0.0, sun: -90.0, frame: 0 };
        let lit = Metered { lights: 0.1f64.log2(), ..dark };
        assert!(adapting_luminance(lit) > 10.0 * adapting_luminance(dark));
        assert!(target(lit) > target(dark) + 1.0, "{} against {}", target(lit), target(dark));
        // By day the picture rules, and a light adds nothing it has not.
        let day = Metered { picture: 1000f64.log2(), incident: 50_000f64.log2(), highlight: -24.0, lights: 0.1f64.log2(), ev100: 0.0, sun: -90.0, frame: 0 };
        assert!((adapting_luminance(day) / adapting_luminance(Metered { lights: -24.0, ..day }) - 1.0).abs() < 1e-3);
    }

    /// A night picture with a bright town in it is exposed so that the
    /// town is not white; a day picture with the sun in it is not
    /// darkened for the sun.
    #[test]
    fn night_keeps_its_highlights_off_white() {
        let town = Metered { picture: 1e-3f64.log2(), incident: 0.01f64.log2(), highlight: 0.5f64.log2(), lights: -24.0, ev100: 0.0, sun: -90.0, frame: 0 };
        let exposure = crate::exposure(target(town)) as f64;
        assert!(0.5 * exposure <= NIGHT_HIGHLIGHT + 1e-6, "{}", 0.5 * exposure);
        let dark = Metered { highlight: 1e-4f64.log2(), ..town };
        assert!(target(dark) < target(town));
        let sunny = Metered { highlight: 1e9f64.log2(), ..lx(78_000.0) };
        assert_eq!(target(sunny), target(lx(78_000.0)));
    }

    /// The sky over a sunset is not darkened as a town at night is; the
    /// one goes to the other without a step.
    #[test]
    fn twilight_keeps_its_sky() {
        let at = |sun: f64| target(Metered { picture: 0.02f64.log2(), incident: 0.1f64.log2(), highlight: 0.5f64.log2(), lights: -24.0, ev100: 0.0, sun, frame: 0 });
        assert_eq!(at(-4.0), at(-8.0));
        assert_eq!(at(-12.0), at(-40.0));
        assert!((at(-12.0) - at(-8.0) - 1.0).abs() < 1e-3, "{} against {}", at(-12.0), at(-8.0));
        for tenth in 80..120 {
            let step = at(-0.1 * (tenth + 1) as f64) - at(-0.1 * tenth as f64);
            assert!((0.0..0.05).contains(&step), "{step} at {tenth}");
        }
    }

}
