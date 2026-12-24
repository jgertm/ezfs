//! How a shot comes from a gun to the listener: the blast at the muzzle,
//! the same off the ground, and the shock wave that the round draws
//! behind it while it is faster than sound, which a listener ahead of the
//! gun hears first. Metres, seconds, pascals; the air is at rest.
//!
//! The pressures are the ears' (`borne`), not the air's: beside a gun a
//! blast is a hundred times what the output can carry.

use crate::blasts::{Guns, SHOTS, Wave};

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
    Wave { delay, peak: borne(peak * size / far), time: time * size * (1.0 + 0.2 * far.ln()), corner: corner(far) }
}

/// Where the air's own absorption is 3 dB over a way, Hz: it goes about
/// as the frequency's 1.4th power, 0.02 dB a metre at 4 kHz (ISO 9613-1,
/// `spectrum::absorption`).
fn corner(far: f64) -> f64 {
    (4000.0 * (150.0 / far).powf(1.0 / 1.4)).min(20_000.0)
}

/// The three ways a shot is heard; a way it does not come has no peak.
pub fn ways(gun: &Gun, place: &Place) -> [Wave; 3] {
    let c = place.speed_of_sound;
    let came = |to: [f64; 3]| {
        let delay = delay(to, place.moves, c)?;
        Some((along(to, place.moves, delay), delay))
    };
    let muzzle = came(place.listener).map_or(Wave::default(), |(to, delay)| {
        let far = dot(to, to).sqrt();
        let loud = 10f64.powf(AHEAD * dot(to, place.bore) / far.max(0.1));
        let wave = blast(gun.energy, far, delay);
        let (peak, _, of) = RIFLE;
        Wave { peak: borne(peak * (gun.energy / of).cbrt() / far.max(1.0) * loud), ..wave }
    });
    // Off the ground: as from the muzzle's image under it.
    let [from, ear] = place.heights.map(|h| h.max(0.0));
    let level = along(place.listener, place.up, -dot(place.listener, place.up));
    let ground = came(along(level, place.up, from + ear)).map_or(Wave::default(), |(to, delay)| {
        let wave = blast(gun.energy, dot(to, to).sqrt(), delay);
        Wave { peak: GROUND.0 * wave.peak, time: GROUND.1 * wave.time, corner: 0.5 * wave.corner, ..wave }
    });
    [muzzle, ground, crack(gun, place).unwrap_or_default()]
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
        Some(delay) if energy > 0.0 => blast(energy, dot(to, to).sqrt(), delay),
        _ => Wave::default(),
    }
}

/// The round's shock wave, an N of pressure, where it passes: G. B.
/// Whitham, "The flow pattern of a supersonic projectile", 1952, as R. C.
/// Maher gives it for bullets. It leaves the round's path at Mach's angle.
fn crack(gun: &Gun, place: &Place) -> Option<Wave> {
    let c = place.speed_of_sound;
    let flight = along(place.velocity, place.bore, gun.speed);
    let speed = dot(flight, flight).sqrt();
    let way = flight.map(|v| v / speed);
    let ahead = dot(place.listener, way);
    let off = along(place.listener, way, -ahead);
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
    let peak = 0.53 * PRESSURE * steep.powf(0.125) / past.powf(0.75) * gun.calibre / length.powf(0.25);
    let time = 1.82 * gun.calibre * m * past.powf(0.25) / (c * steep.powf(0.375) * length.powf(0.25));
    let flown = gun.slows / speed * ((from / gun.slows).exp() - 1.0);
    let far = past * m / steep.sqrt();
    Some(Wave { delay: flown + far / c, peak: borne(peak), time, corner: corner(far) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 0.50-inch gun of the F4U-1D.
    const GUN: Gun = Gun { calibre: 0.0127, energy: 16_090.0, speed: 875.0, slows: 1700.0, impulse: 55.0, every: 0.075 };

    fn place(listener: [f64; 3], velocity: f64, moves: f64) -> Place {
        Place { listener, moves: [moves, 0.0, 0.0], velocity: [velocity, 0.0, 0.0], bore: [1.0, 0.0, 0.0], up: [0.0, 0.0, -1.0], heights: [300.0, 300.0 - listener[2]], speed_of_sound: 340.0 }
    }

    /// Ahead of the guns the round's crack comes first and the muzzle's
    /// blast after it by the distance; behind them there is no crack.
    #[test]
    fn the_crack_comes_before_the_blast_and_only_ahead() {
        let [muzzle, _, crack] = ways(&GUN, &place([600.0, 10.0, 0.0], 0.0, 0.0));
        // 600 m in about 0.85 s, against 1.76 s of sound.
        assert!((muzzle.delay - 600.0 / 340.0).abs() < 1e-3 && (0.7..1.0).contains(&crack.delay), "{} {}", muzzle.delay, crack.delay);
        assert!(crack.peak > 2.0 * muzzle.peak, "{} {}", crack.peak, muzzle.peak);
        // Maher measures N waves of some 0.2 ms for rifles; a larger round's is longer.
        assert!((0.2e-3..0.6e-3).contains(&crack.time), "{}", crack.time);
        let [muzzle, ground, crack] = ways(&GUN, &place([-11.0, 0.0, -3.5], 120.0, 120.0));
        assert_eq!(crack.peak, 0.0);
        // The chase camera flies into the sound.
        assert!((0.02..0.04).contains(&muzzle.delay) && ground.delay > 1.5 && ground.peak < 0.2 * muzzle.peak, "{muzzle:?} {ground:?}");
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
