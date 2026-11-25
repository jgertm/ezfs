//! The camera's exposure, set from what the scene's light meter reads
//! (`Stats::metered`), the way an eye adapts.
//!
//! The meter gives the scene's log-average luminance L. By day that is
//! exposed to the tone curve's middle grey, 0.26 before the curve, 0.18
//! after it (`tonemap.wgsl`), as Reinhard et al. (2002) expose their key.
//! An eye does not see a night scene as a dim day one, though: the darker
//! it is, the darker it looks. So the key falls with L, as the square
//! root of the automatic key value of Krawczyk, Myszkowski and Seidel
//! ("Perceptual Effects in Real-time Tone Mapping", SCCG 2005, equation
//! 11), a(L) = 1.03 - 2 / (2 + log10(L + 1)), relative to its value for a
//! day lit for the sunny-16 rule, 3,900 cd/m², which a camera set to EV
//! 13.6 shows as middle grey (ISO 12232's standard output sensitivity:
//! an exposure of 10 / S lx s, at f/16 and 1/100 s). The square root is a
//! choice, not theirs: their key darkens a moonlit night by 4.5 stops
//! against day, which on a display leaves the ground black; this
//! darkens it by 2.2, and the tone curve's night vision makes it look
//! like night.
//!
//! Adaptation takes time: from one reading to the next the exposure goes
//! a fraction 1 - exp(-dt / τ) of the way to the new one, τ being 0.1 s
//! for cones and 0.4 s for rods, mixed by the rods' share of vision as
//! the tone curve's night vision mixes them (Krawczyk et al. 2005). That
//! is the eye's quick adaptation; its slow dark adaptation, over tens of
//! minutes, is not modelled. A picture that must not change, `still`,
//! jumps to it.

/// The exposed value the log-average luminance is given by day, before
/// the tone curve: its middle grey.
const DAY_KEY: f64 = 0.26;

/// The daylight luminance the key is relative to, cd/m².
const DAY_LUMINANCE: f64 = 3900.0;

/// Krawczyk's automatic key value.
fn key_value(luminance: f64) -> f64 {
    1.03 - 2.0 / (2.0 + (luminance + 1.0).log10())
}

/// The exposure value at ISO 100 for a scene of log-average luminance
/// `2^log2_luminance` cd/m²: the one that gives it the key.
pub fn target(log2_luminance: f64) -> f32 {
    let luminance = log2_luminance.exp2();
    let key = DAY_KEY * (key_value(luminance) / key_value(DAY_LUMINANCE)).sqrt();
    // render::exposure is 1 / (1.2 * 2^ev); exposed, L is to be the key.
    (luminance / (1.2 * key)).log2() as f32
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
}

impl Default for Exposure {
    /// Before any reading, set for daylight.
    fn default() -> Exposure {
        Exposure {
            ev100: 13.6,
            metered: false,
            settled: false,
        }
    }
}

/// How far from what the meter asks for an exposure may be and count as
/// settled, EV.
const SETTLED: f32 = 0.02;

/// The exposure after a reading, `dt` seconds after the last. The first
/// reading, and every one in a `still` picture, is taken at once.
pub fn update(exposure: Exposure, log2_luminance: f64, dt: f64, still: bool) -> Exposure {
    let wanted = target(log2_luminance);
    let ev100 = if still || !exposure.metered {
        wanted
    } else {
        let share = rods(log2_luminance.exp2());
        let tau = share * 0.4 + (1.0 - share) * 0.1;
        exposure.ev100 + (wanted - exposure.ev100) * (1.0 - (-dt / tau).exp()) as f32
    };
    Exposure {
        ev100,
        metered: true,
        settled: (wanted - exposure.ev100).abs() < SETTLED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sunny day is exposed as the sunny-16 rule has it, and night
    /// darker than a day scaled down.
    #[test]
    fn day_is_exposed_by_the_sunny_16_rule_and_night_darker() {
        assert!((target(DAY_LUMINANCE.log2()) - 13.6).abs() < 0.05, "{}", target(DAY_LUMINANCE.log2()));
        // Full moonlight on the ground is about 0.01 cd/m²: 18.6 stops
        // darker than day, and it is exposed for about two stops less
        // light than that would give.
        let moonlit = target(0.01f64.log2());
        let scaled = 13.6 - (DAY_LUMINANCE / 0.01).log2() as f32;
        assert!((moonlit - scaled - 2.2).abs() < 0.3, "{moonlit} {scaled}");
    }

    #[test]
    fn still_pictures_settle_at_once_and_others_adapt() {
        let night = 0.01f64.log2();
        let first = update(Exposure::default(), night, 0.016, true);
        assert!(!first.settled);
        let second = update(first, night, 0.016, true);
        assert!(second.settled && second.ev100 == first.ev100);
        // Flying, a change of scene is followed over a fraction of a
        // second.
        let day = update(Exposure::default(), DAY_LUMINANCE.log2(), 0.016, false);
        let later = update(day, night, 0.1, false);
        assert!(later.ev100 < day.ev100 && later.ev100 > target(night));
    }
}
