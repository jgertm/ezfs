//! How a shot comes from a gun to the listener: the blast at the muzzle,
//! the shock wave that the round draws behind it while it is faster than
//! sound, which a listener ahead of the gun hears first, and both off the
//! ground. Metres, seconds, pascals; the air is at rest.
//!
//! From afar three more things make the sound. The air takes the top of
//! it, more steeply than one filter does. Turbulence, and the guns'
//! places in the wing, make each shot unlike the last. And hills, trees
//! and the ground itself scatter it: long after the last shot it rolls on.
//!
//! The pressures are the ears' (`borne`), not the air's: beside a gun a
//! blast is a hundred times what the output can carry.

use crate::blasts::{AFTER, Guns, Hits, SHOTS, TAILS, Wave};
use crate::spectrum::absorption;

/// A gun and its round, whatever its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gun {
    /// m.
    pub calibre: f64,
    /// Of the round at the muzzle, J.
    pub energy: f64,
    /// Out of the muzzle, m/s.
    pub speed: f64,
    /// How far the round flies while it loses 63 % of its speed, m.
    pub slows: f64,
    /// What the gun pushes back with each shot, N s.
    pub impulse: f64,
    /// Between two of its shots, s.
    pub every: f64,
    /// How far the guns are from their middle, rms, m, how far ahead they
    /// all point at one place, m, and how far a round strays, rad.
    pub across: f64,
    pub converge: f64,
    pub strays: f64,
}

/// Where a shot is fired and heard, in any axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The listener from the muzzle, and the listener's velocity.
    pub listener: [f64; 3],
    pub moves: [f64; 3],
    /// The gun's own velocity, and the way it points.
    pub velocity: [f64; 3],
    pub bore: [f64; 3],
    /// Up, and the heights of the muzzle and the listener above the ground.
    pub up: [f64; 3],
    pub heights: [f64; 2],
    pub speed_of_sound: f64,
}

/// A muzzle blast at 1 m beside the bore, Pa, and its T, s, at a muzzle
/// energy, J: about 160 dB for a 7.62 mm rifle. Estimated. A larger
/// charge is louder and longer by the cube root of its energy
/// (Hopkinson's scaling, as in W. E. Baker, "Explosions in Air", 1973).
const RIFLE: (f64, f64, f64) = (2000.0, 0.45e-3, 3400.0);

/// How much louder a blast is ahead of the muzzle than beside it, and
/// quieter behind, in tens of dB: R. C. Maher, "Acoustical
/// Characterization of Gunshots", 2007, has up to 20 dB from the front
/// to the back. Estimated within that.
const AHEAD: f64 = 0.35;

/// What the ground gives back of a blast, and how much longer. Estimated
/// for grass.
const GROUND: (f64, f64) = (0.5, 1.5);

/// A round's length over its calibre.
const SLENDER: f64 = 4.5;

/// From where on a shot sounds as from beside the gun, m, and from where
/// on as from afar.
const NEAR: (f64, f64) = (40.0, 160.0);

/// What of a sound's energy the land scatters, times 4. Waves that spread
/// from a gun over scattered hills, trees and houses, and from these to a
/// listener, both by the square of the distance, leave this much over
/// (R + c t)^2 to come t after the sound itself, which has 1 over R^2: the
/// scatterers of a time lie on an ellipse about both. Fitted to the fall
/// from 0.1 to 3 s after the last shot of an A-10's strafes, heard near the
/// target (README.md, "The guns"): they have 0.05 to 0.2, and the aircraft
/// itself is in them.
const SCATTERS: f64 = 0.2;

/// The turbulence near the ground: the variance of the index of
/// refraction, and how large its eddies are, m. G. A. Daigle, J. E.
/// Piercy and T. F. W. Embleton, "Line-of-sight propagation through
/// atmospheric turbulence near the ground", J. Acoust. Soc. Am. 74, 1983.
const EDDIES: (f64, f64) = (5e-6, 1.1);

/// Grass's resistance to the air's flow, cgs rayl: K. Attenborough, "Ground
/// parameter information for propagation modeling", J. Acoust. Soc. Am. 92,
/// 1992. And how much of the wave off it keeps step with the direct one
/// through the turbulence. Estimated.
const GRASS: (f64, f64) = (200.0, 0.7);

/// Pa: sea level.
const PRESSURE: f64 = 101_325.0;

/// Up to where a pressure is heard as it is, Pa, and the power by which
/// more of it is heard: what the ear's own reflex, a helmet and a camera
/// do. Estimated, for the engine to be heard under the guns.
const BORNE: (f64, f64) = (20.0, 0.45);

pub fn borne(p: f64) -> f64 {
    let (most, power) = BORNE;
    if p <= most { p } else { most * (p / most).powf(power) }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn along(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + k * b[i])
}

/// How long sound takes to a listener at `to` who moves at `moves`; None
/// if it never comes.
pub fn delay(to: [f64; 3], moves: [f64; 3], speed_of_sound: f64) -> Option<f64> {
    let left = speed_of_sound * speed_of_sound - dot(moves, moves);
    let with = dot(to, moves);
    (left > 0.0).then(|| (with + (with * with + left * dot(to, to)).sqrt()) / left)
}

/// A blast of `energy` J, `far` away: the wave grows longer on its way,
/// and the air takes the top of it.
pub fn blast(energy: f64, far: f64, delay: f64) -> Wave {
    let (peak, time, of) = RIFLE;
    let size = (energy / of).cbrt();
    let far = far.max(1.0);
    Wave { delay, peak: borne(peak * size / far), time: time * size * (1.0 + 0.2 * far.ln()), corner: corner(far), roll: 1.0, ..Wave::default() }
}

/// How much a sound is one from afar, 0 to 1.
fn from_afar(far: f64) -> f64 {
    let x = ((far / NEAR.0).ln() / (NEAR.1 / NEAR.0).ln()).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Where the air has taken `loss` dB over a way: `spectrum::absorption`.
fn taken(far: f64, loss: f64) -> f64 {
    let (mut low, mut high) = (20.0f64, 20_000.0f64);
    for _ in 0..12 {
        let middle = (low * high).sqrt();
        if absorption(middle) * far > loss { high = middle } else { low = middle }
    }
    low
}

/// The corners of a wave's low-passes over a way: of the first, and of
/// each of the three others. The first has the air's 3 dB, and the others
/// what is then wanting of its 15 dB.
fn air(far: f64) -> [f64; 2] {
    let (first, high) = (taken(far, 3.0), taken(far, 15.0));
    let wants = 15.0 - 10.0 * (1.0 + (high / first).powi(2)).log10();
    [first, high / (10f64.powf(wants.max(0.5) / 30.0) - 1.0).sqrt()]
}

/// The frequency at which a pulse of a T has the most, Hz.
fn note(time: f64) -> f64 {
    1.0 / (std::f64::consts::TAU * time.max(1e-5))
}

/// How much turbulence changes a sound's level over a way, dB rms: the
/// log-amplitude's variance is that of Daigle et al., as far as a sound
/// broken up altogether has it (5.6 dB).
fn unsteady(f: f64, far: f64, speed_of_sound: f64) -> f64 {
    let k = std::f64::consts::TAU * f / speed_of_sound;
    let variance = 0.5 * std::f64::consts::PI.sqrt() * EDDIES.0 * k * k * far * EDDIES.1;
    8.686 * (variance / (1.0 + variance / 0.41)).sqrt()
}

/// What comes back from grass of a wave of frequency `f` that comes in at
/// an angle with this sine: M. E. Delany and E. N. Bazley's impedance, in
/// C. I. Chessell's form, J. Acoust. Soc. Am. 62, 1977.
fn off_grass(f: f64, sine: f64) -> f64 {
    let x = f / GRASS.0;
    let admits = 1.0 / (1.0 + 9.08 * x.powf(-0.75)).hypot(11.9 * x.powf(-0.73));
    GRASS.1 * (sine - admits) / (sine + admits)
}

/// The rms at first of what goes on after a sound, by `blasts::TAILS`, from
/// the energy, Pa^2 s, that is still to come a time after it.
fn tail(left: impl Fn(f64) -> f64) -> [f64; TAILS] {
    std::array::from_fn(|i| {
        let (lasts, from) = AFTER[i];
        let to = AFTER.get(i + 1).map_or(0.0, |next| left(next.1));
        borne((2.0 * (left(from) - to).max(0.0) / lasts).sqrt())
    })
}

/// What the air leaves of a tail's parts, which have come from farther: the
/// corner of each of two low-passes, for the air's 9 dB.
fn darker(far: f64, speed_of_sound: f64) -> [f64; TAILS] {
    AFTER.map(|(lasts, from)| taken(far + speed_of_sound * (from + 0.5 * lasts), 9.0) / 1.348)
}

/// `wave`, whose blast is `peak` Pa at 1 m to all sides, as the land
/// scatters it after a way of `far` m.
fn scattered(wave: Wave, peak: f64, far: f64, speed_of_sound: f64, afar: f64) -> Wave {
    // The energy of `Wave`'s pulse: a quarter of its peak's square times T.
    let energy = 0.25 * peak * peak * wave.time;
    let rolls = tail(|t| SCATTERS * energy / (far + speed_of_sound * t).powi(2));
    Wave { tail: rolls.map(|a| a * afar), dark: darker(far, speed_of_sound), roll: 1.0 - afar, ..wave }
}

/// Between `a` near and `b` afar.
fn mix(a: f64, b: f64, afar: f64) -> f64 {
    a + (b - a) * afar
}

fn mixed_corner(near: f64, far: f64, afar: f64) -> f64 {
    if afar <= 0.0 { near } else { near.powf(1.0 - afar) * far.powf(afar) }
}

/// The other three of the air's low-passes, 0 for none.
fn others(corner: f64, afar: f64) -> f64 {
    if afar <= 0.0 { 0.0 } else { corner / afar }
}

/// Where the air's own absorption is 3 dB over a way, Hz: it goes about
/// as the frequency's 1.4th power, 0.02 dB a metre at 4 kHz (ISO 9613-1,
/// `spectrum::absorption`).
fn corner(far: f64) -> f64 {
    (4000.0 * (150.0 / far).powf(1.0 / 1.4)).min(20_000.0)
}

/// The four ways a shot is heard: from the muzzle, off the ground, the
/// round's crack, and that off the ground. A way it does not come has no
/// peak.
pub fn ways(gun: &Gun, place: &Place) -> [Wave; 4] {
    let c = place.speed_of_sound;
    let afar = from_afar(dot(place.listener, place.listener).sqrt());
    let loudest = RIFLE.0 * (gun.energy / RIFLE.2).cbrt();
    let came = |to: [f64; 3]| {
        let delay = delay(to, place.moves, c)?;
        Some((along(to, place.moves, delay), delay))
    };
    let muzzle = came(place.listener).map_or(Wave::default(), |(to, delay)| {
        let far = dot(to, to).sqrt();
        let loud = 10f64.powf(AHEAD * dot(to, place.bore) / far.max(0.1));
        let wave = blast(gun.energy, far, delay);
        let [first, rest] = air(far);
        // The guns stand side by side: from the side one is nearer.
        let ahead = dot(to, place.bore) / far.max(0.1);
        Wave {
            peak: borne(loudest / far.max(1.0) * loud),
            corner: mixed_corner(wave.corner, first, afar),
            others: others(rest, afar),
            uneven: afar * unsteady(note(wave.time), far, c),
            apart: afar * gun.across * (1.0 - ahead * ahead).max(0.0).sqrt() / c,
            ..wave
        }
    });
    // Off the ground: as from the muzzle's image under it.
    let [from, ear] = place.heights.map(|h| h.max(0.0));
    let level = along(place.listener, place.up, -dot(place.listener, place.up));
    let ground = came(along(level, place.up, from + ear)).map_or(Wave::default(), |(to, delay)| {
        let far = dot(to, to).sqrt();
        let wave = blast(gun.energy, far, delay);
        let [first, rest] = air(far);
        let back = off_grass(note(wave.time), (from + ear) / far.max(1.0));
        let wave = Wave {
            peak: mix(GROUND.0, back, afar) * wave.peak,
            time: mix(GROUND.1, 1.0, afar) * wave.time,
            corner: mixed_corner(0.5 * wave.corner, first, afar),
            others: others(rest, afar),
            uneven: muzzle.uneven,
            apart: muzzle.apart,
            ..wave
        };
        scattered(wave, loudest, far, c, afar)
    });
    let under = along(place.listener, place.up, -2.0 * ear);
    let [crack, bounced] = [place.listener, under].map(|to| crack(gun, place, to, afar).unwrap_or_default());
    // The land scatters it once: what the ground gives back begins that.
    let sine = |far: f64| (2.0 * ear / far.max(1.0)).min(1.0);
    let bounced = Wave { peak: afar * off_grass(note(bounced.time), sine(dot(under, under).sqrt())) * bounced.peak, ..bounced };
    [muzzle, ground, Wave { tail: [0.0; TAILS], ..crack }, bounced]
}

/// What a gun's blow is in the cockpit through the airframe, Pa for each
/// N s, and its own metal's over it. Estimated: no recording of guns in a
/// fighter's cockpit was found.
const BLOW: f64 = 0.6;
const METAL: f64 = 0.35;

/// The guns as the synthesiser is told them, `now` by the round's clock:
/// `fired` shots so far, the last of them at `recent`, the newest last.
pub fn guns(gun: &Gun, place: &Place, now: f64, fired: u32, recent: &[f64]) -> Guns {
    let blow = borne(BLOW * gun.impulse);
    let at = |i: usize| recent.iter().rev().nth(i).copied().unwrap_or(f64::NEG_INFINITY);
    let at: [f64; SHOTS] = std::array::from_fn(at);
    Guns { now, fired: f64::from(fired), at, ways: ways(gun, place), blow, metal: METAL * blow, every: gun.every }
}

/// A round that bursts with `energy` J where it hits, as heard at `to`
/// from there by a listener who moves at `moves`.
pub fn hit(energy: f64, to: [f64; 3], moves: [f64; 3], speed_of_sound: f64) -> Wave {
    match delay(to, moves, speed_of_sound) {
        Some(delay) if energy > 0.0 => {
            let far = dot(to, to).sqrt();
            let (wave, afar, [first, rest]) = (blast(energy, far, delay), from_afar(far), air(far));
            let wave = Wave { corner: mixed_corner(wave.corner, first, afar), others: others(rest, afar), ..wave };
            scattered(wave, RIFLE.0 * (energy / RIFLE.2).cbrt(), far, speed_of_sound, afar)
        }
        _ => Wave::default(),
    }
}

/// The rounds that hit as the synthesiser is told them: `count` so far, and
/// the last of them, the newest first, each with the time of the hit.
pub fn hits(count: u32, struck: &[(f64, Wave)]) -> Hits {
    let hit = |i: usize| struck.get(i).copied().unwrap_or_default();
    Hits { count: f64::from(count), heard: std::array::from_fn(|i| hit(i).0 + hit(i).1.delay), peaks: std::array::from_fn(|i| hit(i).1.peak), wave: hit(0).1 }
}

/// The round's shock wave, an N of pressure, where it passes: G. B.
/// Whitham, "The flow pattern of a supersonic projectile", 1952, as R. C.
/// Maher gives it for bullets. It leaves the round's path at Mach's angle.
/// It is heard at `listener`, and what the land scatters of it after that.
fn crack(gun: &Gun, place: &Place, listener: [f64; 3], afar: f64) -> Option<Wave> {
    let c = place.speed_of_sound;
    let flight = along(place.velocity, place.bore, gun.speed);
    let speed = dot(flight, flight).sqrt();
    let way = flight.map(|v| v / speed);
    let ahead = dot(listener, way);
    let off = along(listener, way, -ahead);
    let past = dot(off, off).sqrt().max(1.0);
    // Where on its path the round was, and its Mach number there.
    let mach = |x: f64| speed * (-x / gun.slows).exp() / c;
    let mut from = ahead;
    for _ in 0..8 {
        let m = mach(from);
        if from <= 0.0 || m <= 1.05 {
            return None;
        }
        from = ahead - past / (m * m - 1.0).sqrt();
    }
    let m = mach(from);
    if from <= 0.0 || m <= 1.05 {
        return None;
    }
    let steep = m * m - 1.0;
    let length = SLENDER * gun.calibre;
    let peak_at = |past: f64| 0.53 * PRESSURE * steep.powf(0.125) / past.powf(0.75) * gun.calibre / length.powf(0.25);
    let time_at = |past: f64| 1.82 * gun.calibre * m * past.powf(0.25) / (c * steep.powf(0.375) * length.powf(0.25));
    let (peak, time) = (peak_at(past), time_at(past));
    let flown = gun.slows / speed * ((from / gun.slows).exp() - 1.0);
    let far = past * m / steep.sqrt();
    let delay = flown + far / c;
    // The whole path sounds, and the land about it scatters each metre's
    // wave: from ever nearer the gun, until the muzzle's blast. An N of a
    // peak p has p^2 T / 3; a metre of path has as much as a point with
    // half of what is 1 m from it.
    let each = 0.5 * peak_at(1.0).powi(2) * time_at(1.0) / 3.0;
    let recedes = 1.0 / (1.0 / c - flown / from).max(1e-4);
    let left = |t: f64| SCATTERS * each * (1.0 / (past + recedes * t) - 1.0 / (past + from)).max(0.0);
    let [first, rest] = air(far);
    let corner = mixed_corner(corner(far), first, afar);
    // Each gun's line of fire is somewhere else, and each round strays.
    let beside = (gun.across * (1.0 - ahead / gun.converge.max(1.0))).hypot(gun.strays * ahead);
    let turned = unsteady(note(time), far, c);
    Some(Wave {
        delay,
        peak: borne(peak),
        time,
        corner,
        others: others(rest, afar),
        uneven: afar * turned.hypot(8.686 * 0.75 * (beside / past).min(1.0)),
        apart: afar * beside / c,
        tail: tail(left).map(|a| a * afar),
        dark: darker(far, c),
        roll: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 0.50-inch gun of the F4U-1D.
    const GUN: Gun = Gun { calibre: 0.0127, energy: 16_090.0, speed: 875.0, slows: 1700.0, impulse: 55.0, every: 0.075, across: 3.0, converge: 300.0, strays: 0.0015 };

    fn place(listener: [f64; 3], velocity: f64, moves: f64) -> Place {
        Place { listener, moves: [moves, 0.0, 0.0], velocity: [velocity, 0.0, 0.0], bore: [1.0, 0.0, 0.0], up: [0.0, 0.0, -1.0], heights: [300.0, 300.0 - listener[2]], speed_of_sound: 340.0 }
    }

    /// Ahead of the guns the round's crack comes first and the muzzle's
    /// blast after it by the distance; behind them there is no crack.
    #[test]
    fn the_crack_comes_before_the_blast_and_only_ahead() {
        let [muzzle, _, crack, _] = ways(&GUN, &place([600.0, 10.0, 0.0], 0.0, 0.0));
        // 600 m in about 0.85 s, against 1.76 s of sound.
        assert!((muzzle.delay - 600.0 / 340.0).abs() < 1e-3 && (0.7..1.0).contains(&crack.delay), "{} {}", muzzle.delay, crack.delay);
        assert!(crack.peak > 2.0 * muzzle.peak, "{} {}", crack.peak, muzzle.peak);
        // Maher measures N waves of some 0.2 ms for rifles; a larger round's is longer.
        assert!((0.2e-3..0.6e-3).contains(&crack.time), "{}", crack.time);
        let [muzzle, ground, crack, _] = ways(&GUN, &place([-11.0, 0.0, -3.5], 120.0, 120.0));
        assert_eq!(crack.peak, 0.0);
        // The chase camera flies into the sound.
        assert!((0.02..0.04).contains(&muzzle.delay) && ground.delay > 1.5 && ground.peak < 0.2 * muzzle.peak, "{muzzle:?} {ground:?}");
    }

    /// The four low-passes take of a sound what ISO 9613-1's air does, as
    /// far as it is heard: to 20 dB, within 3 dB.
    #[test]
    fn the_air_takes_what_iso_9613_says() {
        for far in [200.0, 600.0, 2000.0, 5000.0] {
            let [first, rest] = air(far);
            for f in [125.0f64, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0] {
                let (air, ours) = (absorption(f) * far, 10.0 * (1.0 + (f / first).powi(2)).log10() + 30.0 * (1.0 + (f / rest).powi(2)).log10());
                assert!(air > 20.0 && ours > 17.0 || (air - ours).abs() < 3.0, "{f} Hz after {far} m: {air} dB, ours {ours}");
            }
        }
    }

    /// The roll: as much energy to come after a time as the land scatters,
    /// so that it lasts the longer the farther the gun is.
    #[test]
    fn a_far_gun_rolls_on_for_longer() {
        let left = |far: f64, after: f64| {
            let [_, ground, ..] = ways(&GUN, &Place { heights: [2.0, 2.0], ..place([0.0, far, 0.0], 0.0, 0.0) });
            AFTER.iter().zip(ground.tail).map(|((lasts, _), a)| 0.5 * a * a * lasts * (-2.0 * after / lasts).exp()).sum::<f64>()
        };
        let falls = |far: f64| 10.0 * (left(far, 1.0) / left(far, 0.0)).log10();
        let law = |far: f64| -20.0 * (1.0 + 340.0 / far).log10();
        for far in [300.0, 1000.0, 3000.0] {
            println!("{far} m: {:.1} dB in a second, the law {:.1}", falls(far), law(far));
            assert!((falls(far) - law(far)).abs() < 5.0, "{far} m: {} dB in a second, the law {}", falls(far), law(far));
        }
        assert!(falls(300.0) < falls(1000.0) && falls(1000.0) < falls(3000.0));
        // Beside the gun, in the cockpit and behind the aircraft there is none.
        let [_, ground, ..] = ways(&GUN, &place([-11.0, 0.0, -3.5], 120.0, 120.0));
        assert!(ground.tail == [0.0; TAILS] && ground.others == 0.0 && ground.uneven == 0.0 && ground.roll == 1.0);
    }

    #[test]
    fn a_larger_gun_is_louder_and_longer() {
        let cannon = Gun { energy: 45_500.0, ..GUN };
        let at = place([-11.0, 0.0, -3.5], 120.0, 120.0);
        let ([small, ..], [large, ..]) = (ways(&GUN, &at), ways(&cannon, &at));
        assert!(large.peak > small.peak && (large.time / small.time - (45_500.0f64 / 16_090.0).cbrt()).abs() < 1e-9);
        assert!(borne(20.0) == 20.0 && borne(500.0) < 89.0);
    }
}
