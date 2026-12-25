//! What each kind of light sends in each direction: its luminous
//! intensity, cd, as linear sRGB (`colour`), from the standard the
//! light is built to.
//!
//! A direction is given in the light's own axes (`Toward`): along its
//! axis, to the left of it, and up. A light on the ground has a level
//! axis pointing where it faces; an aircraft's lights have the
//! aircraft's axes. Azimuth is counted from the axis, positive to the
//! left (anticlockwise seen from above), elevation from the level.
//!
//! The standards give minimum intensities over rectangles and ellipses
//! of directions, and say nothing between and beyond them. Between
//! nested regions the logarithm of the intensity is interpolated by
//! where the direction lies between their edges (`Nested`); beyond the
//! outermost, it falls to nothing over as far again. Where a standard
//! gives a minimum, that minimum is what is sent: a real fixture sends
//! more, by how much its maker chose.
//!
//! **Flashing lights.** A flash of a discharge lamp lasts about a
//! millisecond, far less than a frame. What a flash is worth to the eye
//! is its effective intensity, by Blondel and Rey's law,
//! Ie = ∫I dt / (0.2 + t2 - t1), which is how the standards specify
//! flashing lights (FAA AC 150/5345-51B paragraph 3.4.1, AC
//! 150/5345-43J, 14 CFR 23.1401(e)). A flash is drawn as a steady light
//! for `SHOWN` seconds, six frames at 60 a second, at the intensity
//! whose effective intensity by the same law is the standard's:
//! Ie (0.2 + D) / D. So a flash is seen at every frame rate, a
//! recording at any rate has it, and it is as conspicuous as the
//! standard means it to be. A flash that really lasts longer is drawn
//! for as long as it lasts.

use std::f64::consts::PI;

use glam::Vec3;
pub use light_records::{Farm, Fixture, Flash, Side};

use crate::colour::{Colour, INCANDESCENT, XENON};

/// A direction in a light's own axes, unit length: along its axis, to
/// its left, up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Toward {
    pub axis: f64,
    pub left: f64,
    pub up: f64,
}

impl Toward {
    /// From an azimuth left of the axis and an elevation, degrees.
    pub fn from_degrees(azimuth: f64, elevation: f64) -> Toward {
        let (a, e) = (azimuth.to_radians(), elevation.to_radians());
        Toward { axis: e.cos() * a.cos(), left: e.cos() * a.sin(), up: e.sin() }
    }

    /// Azimuth, degrees left of the axis, -180 to 180.
    pub fn azimuth(&self) -> f64 {
        self.left.atan2(self.axis).to_degrees()
    }

    /// Elevation, degrees above level.
    pub fn elevation(&self) -> f64 {
        self.up.clamp(-1.0, 1.0).asin().to_degrees()
    }
}

/// How long a flash is drawn for at the least, s: the module's notes.
pub const SHOWN: f64 = 0.1;

/// The constant of Blondel and Rey's law, s.
const BLONDEL_REY: f64 = 0.2;

/// The intensity a flash of effective intensity `effective` that lasts
/// `duration` seconds is drawn at, and for how long.
pub fn shown(effective: f64, duration: f64) -> (f64, f64) {
    let d = duration.max(SHOWN);
    (effective * (BLONDEL_REY + d) / d, d)
}

/// Whether a flash is being shown at `utc` (s since 1970) for a
/// light whose cycle is `phase` (0 to 1) of a period on from
/// others': the drawn flash, `SHOWN` long at the least.
fn showing(flash: Flash, utc: f64, phase: f64) -> bool {
    let t = (utc / flash.period + phase).rem_euclid(1.0) * flash.period;
    t < flash.duration.max(SHOWN)
}

/// Whether a wind turbine's light on `farm`'s controller shows a flash
/// at `utc`, its own clock `phase` (`Farm`): in the farm's scattered
/// part on that clock, one L-864 flash each `Farm::own_period`, cut at
/// the part's end; in its together part all the time, one long flash;
/// and in its dark part and its rest never.
fn farm_showing(farm: Farm, utc: f64, phase: f64) -> bool {
    let flash = Flash::per_minute(farm.rate.into(), L864_FLASH.duration);
    let cycle = farm.cycle();
    if cycle <= 0.0 {
        return showing(flash, utc, phase);
    }
    let t = (utc + f64::from(farm.start)).rem_euclid(cycle);
    let (scattered, dark, together) = (f64::from(farm.scattered), f64::from(farm.dark), f64::from(farm.together));
    if t < scattered {
        let own = Flash { period: farm.own_period(phase as f32), duration: L864_FLASH.duration };
        showing(own, utc, phase)
    } else {
        (scattered + dark..scattered + dark + together).contains(&t)
    }
}

/// What a light sends towards a direction in each of the modes its
/// control may put it in, cd, linear sRGB: by day, in twilight and at
/// night. A light that is off in a mode sends nothing in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modes {
    pub day: Vec3,
    pub twilight: Vec3,
    pub night: Vec3,
}

impl Modes {
    fn night_only(night: Vec3) -> Modes {
        Modes { night, ..Modes::default() }
    }

    fn twilight_and_night(both: Vec3) -> Modes {
        Modes { twilight: both, night: both, ..Modes::default() }
    }

    fn always(all: Vec3) -> Modes {
        Modes { day: all, twilight: all, night: all }
    }

    /// The brightest mode's greatest channel: whether there is anything
    /// to draw.
    pub fn most(&self) -> f32 {
        [self.day, self.twilight, self.night].iter().map(|c| c.max_element()).fold(0.0, f32::max)
    }
}

/// A foot-candle, lx.
pub const FOOT_CANDLE: f64 = 10.763_910_4;

/// The illuminance, lx, on a vertical surface facing the northern sky
/// at which a control changes a light's mode: from day to twilight,
/// and from twilight to night. Photocells switch at one level going
/// down and a higher one going up, so as not to switch back and forth;
/// a light here, which keeps no state, switches at the middle of the
/// two. AC 150/5345-43J paragraph 3.4.4: white obstruction lights from
/// day to twilight between 60 and 35 foot-candles and back between 35
/// and 60, from twilight to night between 5 and 2 and back between 2
/// and 5; red obstruction lights on between 35 and 60.
pub const OBSTRUCTION_SWITCH: [f64; 2] = [47.5 * FOOT_CANDLE, 3.5 * FOOT_CANDLE];
/// AC 150/5345-28H paragraph 3.3.6: a PAPI to its day mode between 50
/// and 60 foot-candles, and to its night mode between 25 and 35.
pub const PAPI_SWITCH: [f64; 2] = [42.5 * FOOT_CANDLE, 42.5 * FOOT_CANDLE];
/// Airport lights lit from sunset to sunrise, taken as lit below the
/// red obstruction lights' switch: a rule.
pub const AIRPORT_SWITCH: [f64; 2] = [47.5 * FOOT_CANDLE, 47.5 * FOOT_CANDLE];
/// Street lights: a photocontrol on each head turns it on as the light
/// fails and off at dawn. 1.5 foot-candles is a rule: no standard for
/// the level was read. Mirrored in roads.wgsl.
pub const ROADWAY_SWITCH: [f64; 2] = [1.5 * FOOT_CANDLE, 1.5 * FOOT_CANDLE];

// Representative 0.1 s sweep of a 1920s airway beacon. The observed
// time between passes on Mount Diablo is approximately ten seconds.
// https://www.elivermore.com/photos/diablo_beacon01.htm
const MEMORIAL_FLASH: Flash = Flash { period: 10., duration: 0.1 };

/// The flash it shows in each mode, day, twilight and night, if it
/// flashes: how often, and for how long the light is in it.
fn flashes(fixture: &Fixture) -> [Option<Flash>; 3] {
    let all = |f: Flash| [Some(f); 3];
    match *fixture {
        Fixture::MemorialAirway => all(MEMORIAL_FLASH),
        Fixture::Reil => all(REIL_FLASH),
        Fixture::Dcb24 { flash, .. } => all(flash),
        // A beam sweeps past twice a turn, white and green: each its
        // own flash, once a turn (`mean` takes both).
        Fixture::Beacon => all(Flash { period: BEACON_TURN, duration: BEACON_FLASH }),
        Fixture::L810Flashing | Fixture::L864 => all(L864_FLASH),
        Fixture::TurbineL864 { farm } => all(Flash::per_minute(farm.rate.into(), L864_FLASH.duration)),
        Fixture::L865 => [Some(L865_DAY_FLASH), Some(L865_DAY_FLASH), Some(L865_FLASH)],
        Fixture::L864L865 => [Some(L865_DAY_FLASH), Some(L865_DAY_FLASH), Some(L864_FLASH)],
        Fixture::L856 => [Some(L865_DAY_FLASH), Some(L865_DAY_FLASH), Some(L856_NIGHT_FLASH)],
        Fixture::L856L864 => [Some(L865_DAY_FLASH), Some(L865_DAY_FLASH), Some(L864_FLASH)],
        Fixture::Anticollision { white, rate } => all(Flash::per_minute(rate as f64, if white { 0.0005 } else { 0.15 })),
        _ => [None; 3],
    }
}

/// Whether a fixture flashes. One that does not sends at every moment
/// what it sends on average.
pub(crate) fn flashing(fixture: &Fixture) -> bool {
    flashes(fixture).iter().any(Option::is_some)
}

/// What a mapped fixture sends towards an observer.
pub trait Photometry {
    /// The illuminance at which its control changes its mode, lx: see
    /// `OBSTRUCTION_SWITCH`. A light that is always on never switches.
    fn switch(&self) -> [f64; 2];

    /// What share of the intensity it is drawn at counts for the glare
    /// about it, in each mode: a flash is drawn brighter than its
    /// effective intensity, so that its short display is as conspicuous
    /// as the flash (`shown`), but what scatters in the eye over the
    /// flash is the effective intensity's light. The share is
    /// D / (0.2 + D) for the time D a flash is shown, which takes the
    /// intensity drawn back to the effective; 1 for a steady light, and
    /// for a flashing L-810, which is drawn at what it sends.
    fn glare(&self) -> [f32; 3];

    /// What it sends towards `toward` while it shows: at a moment its
    /// flash is drawn (for the beacon its white beam's, the brighter), and
    /// for a steady light what it always sends.
    fn lit(&self, toward: Toward) -> Modes;

    /// What it sends towards `toward` on average over its flashes, in
    /// each mode: what it is drawn at while it shows, for the share of
    /// each period it shows. The eye adapts to that, whatever the moment
    /// (render/shaders/meter.wgsl); for a steady light it is what it
    /// sends.
    fn mean(&self, toward: Toward) -> Modes;

    /// Downward lumens and colour for the deck surface shader.
    fn roadway_downlight(&self) -> Option<(f32, f32)>;

    /// The radius of what shines, m: how large it is seen from close by.
    fn radius(&self) -> f32;

    /// What it sends towards `toward` at `utc` (s since 1970), its
    /// cycle `phase` (0 to 1) of a period on from others of its kind.
    fn intensity(&self, toward: Toward, utc: f64, phase: f64) -> Modes;
}

impl Photometry for Fixture {
    fn switch(&self) -> [f64; 2] {
        match self {
            Fixture::RunwayEdge { .. } | Fixture::Threshold | Fixture::TaxiwayEdge | Fixture::HeliportPerimeter | Fixture::Reil | Fixture::Beacon | Fixture::MemorialAirway | Fixture::Dcb24 { .. } => AIRPORT_SWITCH,
            Fixture::Papi { .. } => PAPI_SWITCH,
            Fixture::L810 | Fixture::L810Flashing | Fixture::L864 | Fixture::TurbineL864 { .. } | Fixture::L865 | Fixture::L864L865 | Fixture::L856 | Fixture::L856L864 => OBSTRUCTION_SWITCH,
            Fixture::Roadway { .. } | Fixture::Floodlight { .. } | Fixture::ZonalRoadway { .. } | Fixture::Channel { .. } => ROADWAY_SWITCH,
            Fixture::Position { .. } | Fixture::Anticollision { .. } | Fixture::Beam { .. } => [1e9, 1e9],
        }
    }

    fn glare(&self) -> [f32; 3] {
        if matches!(self, Fixture::L810Flashing) {
            return [1.0; 3];
        }
        flashes(self).map(|flash| match flash {
            Some(flash) => {
                let d = flash.duration.max(SHOWN);
                (d / (BLONDEL_REY + d)) as f32
            }
            None => 1.0,
        })
    }

    fn lit(&self, toward: Toward) -> Modes {
        match self {
            // The middle of the white beam's pass, at phase 0: az / 360
            // of a turn taken back.
            Fixture::Beacon => self.intensity(toward, 0.5 * BEACON_FLASH - toward.azimuth() / 360.0 * BEACON_TURN, 0.0),
            Fixture::MemorialAirway => self.intensity(toward, (0.5 * MEMORIAL_FLASH.duration - toward.azimuth() / 360. * MEMORIAL_FLASH.period).rem_euclid(MEMORIAL_FLASH.period), 0.),
            // A farm's light is an L-864: lit as one, whatever its cycle.
            Fixture::TurbineL864 { .. } => Fixture::L864.intensity(toward, 0.0, 0.0),
            // Every `Flash` shows from the start of its period.
            _ => self.intensity(toward, 0.0, 0.0),
        }
    }

    fn mean(&self, toward: Toward) -> Modes {
        let lit = self.lit(toward);
        let [day, twilight, night] = flashes(self).map(|flash| flash.map_or(1.0, |f| (f.duration.max(SHOWN) / f.period) as f32));
        // A farm with a cycle flashes for its scattered part, is dark,
        // and is lit for its together part. Its lights' own periods are
        // even from `period - spread` to `period + spread`: the mean of
        // one over the period is ln((p + s) / (p - s)) / 2s.
        let [day, twilight, night] = match self {
            Fixture::TurbineL864 { farm } if farm.cycle() > 0.0 => {
                let (p, s) = (f64::from(farm.period), f64::from(farm.spread));
                let rate = if s > 0.0 { ((p + s) / (p - s)).ln() / (2.0 * s) } else { 1.0 / p };
                let duty = L864_FLASH.duration.max(SHOWN) * rate;
                let lit = ((duty * f64::from(farm.scattered) + f64::from(farm.together)) / farm.cycle()) as f32;
                [lit; 3]
            }
            _ => [day, twilight, night],
        };
        // The beacon's green beam, 0.15 of the white, passes too.
        let both = if matches!(self, Fixture::Beacon) { 1.15 } else { 1.0 };
        Modes { day: lit.day * day * both, twilight: lit.twilight * twilight * both, night: lit.night * night * both }
    }

    fn roadway_downlight(&self) -> Option<(f32, f32)> {
        match *self {
            Self::Roadway { lumens, kelvin } => Some((lumens, kelvin)),
            Self::ZonalRoadway { flux, kelvin } => Some((flux[..4].iter().sum(), kelvin)),
            _ => None,
        }
    }

    fn radius(&self) -> f32 {
        match self {
            Fixture::RunwayEdge { .. } | Fixture::Threshold | Fixture::TaxiwayEdge | Fixture::HeliportPerimeter => 0.06,
            Fixture::Reil => 0.1,
            Fixture::Papi { .. } => 0.2,
            Fixture::Beacon | Fixture::MemorialAirway | Fixture::Dcb24 { .. } => 0.3,
            Fixture::L810 | Fixture::L810Flashing => 0.08,
            Fixture::L864 | Fixture::TurbineL864 { .. } | Fixture::L865 | Fixture::L864L865 => 0.2,
            Fixture::L856 | Fixture::L856L864 => 0.4,
            Fixture::Roadway { .. } | Fixture::ZonalRoadway { .. } => 0.25,
            Fixture::Floodlight { .. } => 0.5,
            Fixture::Channel { .. } => 0.1,
            Fixture::Position { .. } | Fixture::Anticollision { .. } => 0.03,
            Fixture::Beam { .. } => 0.08,
        }
    }

    fn intensity(&self, toward: Toward, utc: f64, phase: f64) -> Modes {
        // Each is an arc function, and few fixtures need both.
        let az = || toward.azimuth();
        let el = || toward.elevation();
        match *self {
            Fixture::RunwayEdge { yellow_ahead } => {
                let (colour, average) = if yellow_ahead && az().abs() < 90.0 { (Colour::AviationYellow, 67.0) } else { (INCANDESCENT, 125.0) };
                Modes::night_only(colour.rgb() * (MIRL_NIGHT * average * l861_vertical(el())) as f32)
            }
            Fixture::Threshold => {
                let (az, el) = (az(), el());
                if az.abs() < 90.0 {
                    // Table 3-2's nested rectangles about the approach,
                    // within table 3-3's 46 cd of green over the half.
                    let beam = Nested::rectangles(&[(1.5, 3.5, 5.5, 300.0), (3.0, 1.5, 7.5, 180.0), (5.0, 0.0, 9.0, 90.0)]).at(az, el);
                    let all_round = 46.0 * l861_vertical(el);
                    Modes::night_only(Colour::AviationGreen.rgb() * (MIRL_NIGHT * beam.max(all_round)) as f32)
                } else {
                    let back = 180.0 - az.abs();
                    let beam = Nested::rectangles(&[(5.0, 0.0, 9.0, 10.0)]).at(back, el);
                    Modes::night_only(Colour::AviationRed.rgb() * (MIRL_NIGHT * beam.max(5.0 * l861_vertical(el))) as f32)
                }
            }
            Fixture::TaxiwayEdge => {
                // Table 3-3: 2 cd from 0 to 6 degrees, "visible from 15
                // to 90"; the rest is a rule.
                let i = interpolate(el(), &[(-5.0, 0.0), (0.0, 2.0), (6.0, 2.0), (15.0, 0.5), (90.0, 0.2)]);
                Modes::night_only(Colour::AviationBlue.rgb() * (MIRL_NIGHT * i) as f32)
            }
            Fixture::HeliportPerimeter => {
                // AC 150/5390-2D table G-2: a minimum average of 15 cd
                // from 0 to 15 degrees and 5 cd from 16 to 90, the same
                // in every azimuth (G.1.1). Below the level is a rule.
                // The perimeter lights have no intensity steps.
                let i = interpolate(el(), &[(-5.0, 0.0), (0.0, 15.0), (15.0, 15.0), (16.0, 5.0), (90.0, 5.0)]);
                Modes::night_only(Colour::AviationGreen.rgb() * i as f32)
            }
            Fixture::Reil => {
                // Style E at its low step by night: 300 cd effective
                // over 10 by 30 degrees (AC 150/5345-51B table 1 and
                // paragraph 3.4.1), its axis aimed 10 degrees up.
                let beam = Nested::rectangles(&[(15.0, -5.0, 5.0, 300.0)]).at(az(), el() - 10.0);
                let on = showing(REIL_FLASH, utc, phase);
                let (drawn, _) = shown(beam, REIL_FLASH.duration);
                Modes::night_only(XENON.rgb() * if on { drawn as f32 } else { 0.0 })
            }
            Fixture::Papi { aim } => {
                // Figure 3-1 of AC 150/5345-28H, fitted as an ellipse:
                // 30,000 cd of white in the middle, 5,000 at 10 degrees
                // to either side and at 4 above and below the beam's
                // middle; red half the white everywhere. The change
                // from red to white is 3 minutes of arc wide
                // (paragraph 3.2.1), here a straight mix.
                let az = az();
                if az.abs() >= PAPI_EDGE {
                    return Modes::default();
                }
                let v = el() - aim as f64;
                let white = 30_000.0 * (-((az / 7.47).powi(2) + (v / 2.99).powi(2))).exp() * smooth_edge(az.abs(), 10.0, PAPI_EDGE);
                let w = (v / (3.0 / 60.0) + 0.5).clamp(0.0, 1.0) as f32;
                let colour = Colour::AviationRed.rgb() * 0.5 * (1.0 - w) + INCANDESCENT.rgb() * w;
                let full = colour * white as f32;
                Modes { day: full, twilight: full * PAPI_NIGHT, night: full * PAPI_NIGHT }
            }
            Fixture::Beacon => {
                // Two lamps, white and green, half a turn apart, turning
                // 12 times a minute: 24 flashes a minute (22 to 26),
                // each 150 ms (75 to 300) as a beam sweeps past
                // (paragraphs 3.3.1 and 3.3.2). When a beam passes
                // depends on where it is seen from.
                let turn = (utc / BEACON_TURN + phase + az() / 360.0).rem_euclid(1.0);
                let width = BEACON_FLASH / BEACON_TURN;
                // Table 1: 25,000 cd effective at 1 and 2 degrees,
                // 50,000 at 3 to 7, 25,000 at 8 to 10; beyond, rules.
                let effective = interpolate(el(), &[(-3.0, 0.0), (0.0, 12_500.0), (1.5, 25_000.0), (3.0, 50_000.0), (7.0, 50_000.0), (9.0, 25_000.0), (15.0, 5_000.0), (40.0, 500.0), (90.0, 0.0)]);
                let (drawn, _) = shown(effective, BEACON_FLASH);
                let white = if turn < width { INCANDESCENT.rgb() * drawn as f32 } else { Vec3::ZERO };
                // Green 0.15 of the white (the note under table 1).
                let green = if (turn - 0.5).rem_euclid(1.0) < width { Colour::AviationGreen.rgb() * (0.15 * drawn) as f32 } else { Vec3::ZERO };
                Modes::night_only(white + green)
            }
            Fixture::MemorialAirway => {
                // California State Parks, Mount Diablo brochure: 10 million
                // candlepower. The 1928 AIEE description of an airway beacon
                // gives six revolutions/min and a two-degree upward aim.
                // Approximate the pencil beam by a Gaussian in elevation.
                let v = 0.5_f64.powf(((el()-2.) / 2.).powi(2));
                let on = showing(MEMORIAL_FLASH, utc, phase + az() / 360.);
                Modes::night_only(INCANDESCENT.rgb() * if on { (1.0e7*v) as f32 } else { 0. })
            }
            Fixture::Dcb24 { range_nm, flash } => {
                // IALA R0202, Allard's law: the nighttime threshold is
                // 0.2 microlux, with 5% transmission over the visibility distance.
                let miles = f64::from(range_nm);
                let effective = 2e-7 * (1852. * miles).powi(2) / 0.05_f64.powf(miles / 10.);
                // USCG Aids to Navigation Manual – Technical, M16500.3A,
                // table 6-13. Continue the log slope of the measured outer
                // beam beyond its 15% point. Off-axis light falls rapidly.
                let elevation = el().abs();
                let vertical = if elevation <= 2.3 {
                    0.5_f64.powf((elevation / 2.3).powi(2))
                } else {
                    0.5 * 0.3_f64.powf((elevation - 2.3) / 0.6)
                };
                let peak = shown(effective * vertical, flash.duration).0;
                Modes::night_only(INCANDESCENT.rgb() * if showing(flash, utc, phase) { peak as f32 } else { 0. })
            }
            Fixture::L810 => Modes::twilight_and_night(Colour::AviationRed.rgb() * (32.5 * l810_vertical(el())) as f32),
            Fixture::L810Flashing => {
                let on = showing(L864_FLASH, utc, phase);
                Modes::twilight_and_night(Colour::AviationRed.rgb() * if on { (32.5 * l810_vertical(el())) as f32 } else { 0.0 })
            }
            Fixture::L864 | Fixture::TurbineL864 { .. } => {
                let on = match *self {
                    Fixture::TurbineL864 { farm } => farm_showing(farm, utc, phase),
                    _ => showing(L864_FLASH, utc, phase),
                };
                let (drawn, _) = shown(2000.0 * medium_vertical(el()), L864_FLASH.duration);
                Modes::twilight_and_night(Colour::AviationRed.rgb() * if on { drawn as f32 } else { 0.0 })
            }
            Fixture::L865 => l865(el(), utc, phase, true),
            Fixture::L864L865 => {
                let white = l865(el(), utc, phase, false);
                let red = Fixture::L864.intensity(toward, utc, phase);
                Modes { day: white.day, twilight: white.twilight, night: red.night }
            }
            Fixture::L856 => {
                // Table 3-2: 270,000, 20,000 and 2,000 cd effective by
                // day, twilight and night, at 40 a minute.
                let profile = medium_vertical(el());
                let at = |effective: f64, flash: Flash| {
                    if showing(flash, utc, phase) { XENON.rgb() * shown(effective * profile, flash.duration).0 as f32 } else { Vec3::ZERO }
                };
                Modes { day: at(270_000.0, L865_DAY_FLASH), twilight: at(20_000.0, L865_DAY_FLASH), night: at(2_000.0, L856_NIGHT_FLASH) }
            }
            Fixture::L856L864 => {
                let white = Fixture::L856.intensity(toward, utc, phase);
                let red = Fixture::L864.intensity(toward, utc, phase);
                Modes { day: white.day, twilight: white.twilight, night: red.night }
            }
            Fixture::Roadway { lumens, kelvin } | Fixture::Floodlight { lumens, kelvin } => {
                let gamma = (-toward.up).clamp(-1.0, 1.0).acos();
                Modes::night_only(Colour::White { kelvin }.rgb() * roadway(lumens as f64, gamma) as f32)
            }
            Fixture::ZonalRoadway { flux, kelvin } => {
                // A zone's mean candela is its measured lumens divided by
                // its solid angle, 2 pi times the change in cos(nadir).
                const COS: [f64; 7] = [1., 0.8660254037844386, 0.5, 0.1736481776669304, 0., -0.1736481776669303, -1.];
                let zone = COS[1..].partition_point(|&edge| -toward.up < edge).min(5);
                let cd = f64::from(flux[zone]) / (2. * PI * (COS[zone] - COS[zone + 1]));
                Modes::night_only(Colour::White { kelvin }.rgb() * cd as f32)
            }
            Fixture::Channel { green } => {
                // 33 CFR 118.60 asks only that a bridge's lights be seen
                // at 2,000 yards on nine nights in ten. 33 CFR 84 Annex
                // I, 8, gives the intensity a light needs to be seen at
                // D nautical miles, I = 3.43e6 T D² K^-D, with T = 2e-7
                // lx and K = 0.8: 0.83 cd at 2,000 yards. That, all
                // round in azimuth and within 20 degrees of the level,
                // is a rule.
                let d = 2000.0 * 0.9144 / 1852.0;
                let i = 3.43e6 * 2e-7 * d * d * 0.8f64.powf(-d) * interpolate(el().abs(), &[(20.0, 1.0), (40.0, 0.1), (90.0, 0.0)]);
                let (colour, shows) = if green { (Colour::AviationGreen, true) } else { (Colour::AviationRed, az().abs() <= 90.0) };
                Modes::night_only(colour.rgb() * if shows { i as f32 } else { 0.0 })
            }
            Fixture::Position { side } => Modes::always(position(side, az(), el())),
            Fixture::Anticollision { white, rate } => {
                // 14 CFR 23.1401(f): effective intensity by the angle
                // above or below the aircraft's horizontal plane.
                let effective = step(el().abs(), &[(5.0, 400.0), (10.0, 240.0), (20.0, 80.0), (30.0, 40.0), (75.0, 20.0)]).unwrap_or(0.0);
                let flash = Flash::per_minute(rate as f64, if white { 0.0005 } else { 0.15 });
                let on = showing(flash, utc, phase);
                let (drawn, _) = shown(effective, flash.duration);
                let colour = if white { XENON } else { Colour::AviationRed };
                Modes::always(colour.rgb() * if on { drawn as f32 } else { 0.0 })
            }
            Fixture::Beam { peak, half } => {
                let off = toward.axis.clamp(-1.0, 1.0).acos().to_degrees();
                // Gaussian, half at `half`.
                let i = peak as f64 * (-(off / half as f64).powi(2) * std::f64::consts::LN_2).exp();
                Modes::always(Colour::White { kelvin: 5000.0 }.rgb() * i as f32)
            }
        }
    }
}

/// The step runway and taxiway edge lights are run at by night: step 2
/// of the three of a medium intensity system, 30% (AC 150/5340-30J,
/// paragraph 2.6.4.2). Which step is set is the tower's or the pilot's
/// choice; step 2 is a rule.
pub const MIRL_NIGHT: f64 = 0.3;
/// A PAPI's night mode: 5% or 20% of the day's, as the airport chooses
/// (AC 150/5345-28H paragraph 3.3.8); 20% for an airport in a city, a
/// rule.
const PAPI_NIGHT: f32 = 0.2;
/// How far to either side a PAPI sends anything, degrees: a rule.
const PAPI_EDGE: f64 = 12.0;

/// L-849: 120 flashes a minute (style E, AC 150/5345-51B paragraph
/// 3.4.2), each a xenon discharge of about a millisecond.
pub const REIL_FLASH: Flash = Flash::per_minute(120.0, 0.001);
/// The beacon turns once in this many seconds, and a beam takes this
/// long to sweep past.
const BEACON_TURN: f64 = 5.0;
const BEACON_FLASH: f64 = 0.15;
/// L-864 and flashing L-810: 30 a minute, each 0.5 s (100 to 1,333 ms
/// for a source other than incandescent): AC 150/5345-43J table 3-5.
pub const L864_FLASH: Flash = Flash::per_minute(30.0, 0.5);
/// L-865 and L-856: 40 a minute; at night 100 ms to 1 s (L-865) or 100
/// to 250 ms (L-856), by day and twilight under 100 ms. Each mode's flash
/// is shown for as long as `shown` draws it, so that what the eye takes
/// in over a flash is its effective intensity's.
pub const L865_FLASH: Flash = Flash::per_minute(40.0, 0.25);
const L865_DAY_FLASH: Flash = Flash::per_minute(40.0, 0.05);
const L856_NIGHT_FLASH: Flash = Flash::per_minute(40.0, 0.2);

/// L-865: table 3-4, 20,000 cd effective by day and twilight, 2,000 at
/// night.
fn l865(el: f64, utc: f64, phase: f64, white_at_night: bool) -> Modes {
    let profile = medium_vertical(el);
    let at = |effective: f64, flash: Flash| {
        if showing(flash, utc, phase) { XENON.rgb() * shown(effective * profile, flash.duration).0 as f32 } else { Vec3::ZERO }
    };
    Modes {
        day: at(20_000.0, L865_DAY_FLASH),
        twilight: at(20_000.0, L865_DAY_FLASH),
        night: if white_at_night { at(2_000.0, L865_FLASH) } else { Vec3::ZERO },
    }
}

/// How the intensity of an L-861 falls off with elevation, as a share
/// of its average from 2 to 10 degrees: table 3-3 of AC 150/5345-46F
/// gives 40 cd of 125 from 10 to 15 degrees. Below 2 degrees, where the
/// table says nothing, half at the level and nothing 5 degrees under
/// it; above 15, falling to a tenth at 30: rules.
fn l861_vertical(el: f64) -> f64 {
    interpolate(el, &[(-5.0, 0.0), (0.0, 0.5), (2.0, 1.0), (10.0, 1.0), (15.0, 0.32), (30.0, 0.1), (90.0, 0.02)])
}

/// L-810: 32.5 cd over at least 10 degrees with its middle between 4
/// and 20 degrees up (AC 150/5345-43J paragraph 3.4.1.2); taken from
/// the level to 15 degrees, and a tenth beyond: rules.
fn l810_vertical(el: f64) -> f64 {
    interpolate(el, &[(-20.0, 0.0), (-5.0, 0.1), (0.0, 1.0), (15.0, 1.0), (25.0, 0.1), (90.0, 0.05)])
}

/// A medium or high intensity obstruction light's vertical beam, as a
/// share of its peak: the peak at the level, at least 750 of 2,000 cd
/// over 3 degrees (L-864, AC 150/5345-43J paragraph 3.4.1.5), as a
/// Gaussian of that spread, over stray light of 3% of the peak, which is
/// what may reach 10 degrees below (paragraph 3.4.1.6, note 2), out to
/// 30 degrees either way.
fn medium_vertical(el: f64) -> f64 {
    let sigma = 1.5 / (2.0 * (2000.0f64 / 750.0).ln()).sqrt();
    0.97 * (-(el * el) / (2.0 * sigma * sigma)).exp() + 0.03 * smooth_edge(el.abs(), 30.0, 40.0)
}

/// 1 below `start`, 0 beyond `end`, smooth between.
fn smooth_edge(x: f64, start: f64, end: f64) -> f64 {
    let t = ((x - start) / (end - start)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// Straight lines between points (x, y), x rising; level beyond them.
fn interpolate(x: f64, points: &[(f64, f64)]) -> f64 {
    if x <= points[0].0 {
        return points[0].1;
    }
    for w in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    points[points.len() - 1].1
}

/// The value of the first band (upper limit, value) that `x` is within.
fn step(x: f64, bands: &[(f64, f64)]) -> Option<f64> {
    bands.iter().find(|(limit, _)| x <= *limit).map(|(_, v)| *v)
}

/// Nested regions of directions with the least intensity in each, the
/// innermost first: rectangles of half-width `h` in azimuth from `v0`
/// to `v1` in elevation, degrees, and their intensity, cd.
struct Nested {
    regions: Vec<(f64, f64, f64, f64)>,
}

impl Nested {
    fn rectangles(regions: &[(f64, f64, f64, f64)]) -> Nested {
        Nested { regions: regions.to_vec() }
    }

    /// How far out of a region a direction is: under 1 inside, 1 on
    /// its edge.
    fn reach(region: (f64, f64, f64, f64), az: f64, el: f64) -> f64 {
        let (h, v0, v1, _) = region;
        let mid = 0.5 * (v0 + v1);
        let half = 0.5 * (v1 - v0);
        (az.abs() / h).max((el - mid).abs() / half)
    }

    /// The intensity at a direction, cd: the module's notes.
    fn at(&self, az: f64, el: f64) -> f64 {
        let first = self.regions[0];
        if Self::reach(first, az, el) <= 1.0 {
            return first.3;
        }
        for pair in self.regions.windows(2) {
            let (inner, outer) = (pair[0], pair[1]);
            let r_out = Self::reach(outer, az, el);
            if r_out <= 1.0 {
                // Where it is between the two edges, as if the two were
                // one shape scaled about one middle: at a distance s
                // along a ray their edges are at s / r_in and s / r_out.
                let r_in = Self::reach(inner, az, el);
                let t = ((1.0 - 1.0 / r_in) / (1.0 / r_out.max(1e-9) - 1.0 / r_in)).clamp(0.0, 1.0);
                return (inner.3.ln() * (1.0 - t) + outer.3.ln() * t).exp();
            }
        }
        // Beyond the outermost: down to nothing by twice as far out.
        let last = self.regions[self.regions.len() - 1];
        let r = Self::reach(last, az, el);
        last.3 * (2.0 - r).clamp(0.0, 1.0)
    }
}

/// A full cutoff roadway luminaire's intensity at `gamma` radians from
/// the nadir, cd, for `lumens` sent below the level: a rule, the shape
/// of a medium distribution reduced to its vertical profile, which is
/// all the shader's pools of light use: even out to 60 degrees from the
/// nadir, then falling as the square of a cosine to nothing at the
/// level, and nothing above it (full cutoff, as the IES classifies it:
/// no light above 90 degrees). Mirrored in roads.wgsl, `roadway`.
pub fn roadway(lumens: f64, gamma: f64) -> f64 {
    lumens * roadway_shape(gamma) / roadway_flux()
}

fn roadway_shape(gamma: f64) -> f64 {
    let knee = 60f64.to_radians();
    if gamma <= knee {
        1.0
    } else if gamma < PI / 2.0 {
        let t = (gamma - knee) / (PI / 2.0 - knee);
        (t * PI / 2.0).cos().powi(2)
    } else {
        0.0
    }
}

/// The lumens `roadway_shape` sends, per cd of its peak: its integral
/// over the lower hemisphere, 2π ∫ shape(γ) sin γ dγ. Worked out once:
/// every roadway light divides by it twice a frame, and worked out each
/// time it was 36 ms a frame for the bay area's 591 (2026-11-28).
pub fn roadway_flux() -> f64 {
    static FLUX: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *FLUX.get_or_init(|| {
        let n = 2000;
        let d = (PI / 2.0) / n as f64;
        (0..n).map(|i| (i as f64 + 0.5) * d).map(|g| 2.0 * PI * roadway_shape(g) * g.sin() * d).sum()
    })
}

/// An aircraft's position light, at an azimuth `az` left of dead ahead
/// and an elevation `el`, cd: the least 14 CFR 23.1391 (in the
/// horizontal plane) and 23.1393 (above and below it) allow, within its
/// dihedral angle (23.1387), and past it, into the next, the most
/// 23.1395 allows: 10 cd (5 for the white) within 10 to 20 degrees of
/// the boundary (area A) and 1 cd beyond (area B), here falling from
/// the one to the other and to nothing at 30.
fn position(side: Side, az: f64, el: f64) -> Vec3 {
    let vertical = step(el.abs(), &[(0.0, 1.0), (5.0, 0.9), (10.0, 0.8), (15.0, 0.7), (20.0, 0.5), (30.0, 0.3), (40.0, 0.1), (90.0, 0.05)]).unwrap_or(0.0);
    let (colour, horizontal) = match side {
        Side::Left | Side::Right => {
            // Degrees from dead ahead, positive into the light's side.
            let a = if side == Side::Left { az } else { -az };
            let i = if a >= 0.0 { step(a, &[(10.0, 40.0), (20.0, 30.0), (110.0, 5.0)]).unwrap_or_else(|| overlap(a - 110.0, 10.0)) } else { overlap(-a, 10.0) };
            (if side == Side::Left { Colour::AviationRed } else { Colour::AviationGreen }, i)
        }
        Side::Aft => {
            let from_aft = 180.0 - az.abs();
            let i = if from_aft <= 70.0 { 20.0 } else { overlap(from_aft - 70.0, 5.0) };
            (INCANDESCENT, i)
        }
    };
    colour.rgb() * (horizontal * vertical) as f32
}

/// Light `past` degrees beyond the edge of a dihedral angle: `area_a`
/// cd to 20 degrees, falling to 1 cd (area B's most) by 25, and to
/// nothing by 30.
fn overlap(past: f64, area_a: f64) -> f64 {
    interpolate(past, &[(0.0, area_a), (20.0, area_a), (25.0, 1.0), (30.0, 0.0)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The glare of a flash is its effective intensity's, in every mode:
    /// what it is drawn at, times its glare share.
    #[test]
    fn glare_takes_a_flash_back_to_its_effective_intensity() {
        let level = Toward::from_degrees(0.0, 0.0);
        let profile = medium_vertical(0.0);
        let cases: [(Fixture, [f64; 3]); 6] = [
            (Fixture::Anticollision { white: true, rate: 50.0 }, [400.0; 3]),
            (Fixture::Anticollision { white: false, rate: 45.0 }, [400.0; 3]),
            (Fixture::L865, [20_000.0 * profile, 20_000.0 * profile, 2_000.0 * profile]),
            (Fixture::L856, [270_000.0 * profile, 20_000.0 * profile, 2_000.0 * profile]),
            (Fixture::L864, [0.0, 2_000.0 * profile, 2_000.0 * profile]),
            (Fixture::L864L865, [20_000.0 * profile, 20_000.0 * profile, 2_000.0 * profile]),
        ];
        for (fixture, effective) in cases {
            let lit = fixture.lit(level);
            let glare = fixture.glare();
            for (mode, (drawn, want)) in [lit.day, lit.twilight, lit.night].into_iter().zip(effective).enumerate() {
                let got = luminance(drawn) * glare[mode] as f64;
                assert!((got - want).abs() < 1e-3 * want + 1e-6, "{fixture:?} mode {mode}: {got} against {want}");
            }
        }
    }

    /// A fixture that is dark by day (`crate::dark_by_day`) has a day's
    /// mode, and sends nothing in it in any direction at any time.
    #[test]
    fn a_fixture_dark_by_day_sends_nothing_in_its_day_s_mode() {
        let fixtures = [
            Fixture::RunwayEdge { yellow_ahead: false },
            Fixture::RunwayEdge { yellow_ahead: true },
            Fixture::Threshold,
            Fixture::TaxiwayEdge,
            Fixture::HeliportPerimeter,
            Fixture::Reil,
            Fixture::Beacon,
            Fixture::MemorialAirway,
            Fixture::Dcb24 { range_nm: 24.0, flash: Flash::per_minute(12.0, 0.2) },
            Fixture::L810,
            Fixture::L810Flashing,
            Fixture::L864,
            Fixture::TurbineL864 { farm: Farm::synchronised(30) },
            Fixture::Roadway { lumens: 10_000.0, kelvin: 3000.0 },
            Fixture::Floodlight { lumens: 200_000.0, kelvin: 4000.0 },
            Fixture::ZonalRoadway { flux: [2000.0, 3000.0, 2000.0, 1000.0, 100.0, 50.0], kelvin: 4000.0 },
            Fixture::Channel { green: true },
            Fixture::Channel { green: false },
        ];
        for fixture in fixtures {
            assert!(crate::dark_by_day(&fixture), "{fixture:?}");
            // The shader takes the day's mode above the first level.
            assert!(fixture.switch()[0] < 1e8, "{fixture:?} is always on");
            for azimuth in (-180..=180).step_by(15) {
                for elevation in (-90..=90).step_by(5) {
                    let toward = Toward::from_degrees(azimuth as f64, elevation as f64);
                    assert_eq!(fixture.mean(toward).day, Vec3::ZERO, "{fixture:?}");
                    for k in 0..200 {
                        assert_eq!(fixture.intensity(toward, k as f64 * 0.037, 0.3).day, Vec3::ZERO, "{fixture:?}");
                    }
                }
            }
        }
    }

    /// A light's mean is what it is drawn at, averaged over its flashes,
    /// in every mode and direction; a steady light's is what it sends.
    #[test]
    fn mean_is_the_average_of_the_flashes() {
        let fixtures = [
            Fixture::Reil,
            Fixture::Beacon,
            Fixture::L810Flashing,
            Fixture::L864,
            Fixture::L865,
            Fixture::L864L865,
            Fixture::L856,
            Fixture::L856L864,
            Fixture::Anticollision { white: true, rate: 50.0 },
            Fixture::Anticollision { white: false, rate: 45.0 },
            Fixture::RunwayEdge { yellow_ahead: false },
            Fixture::Position { side: Side::Left },
        ];
        for fixture in fixtures {
            for (az, el) in [(0.0, 3.0), (5.0, 12.0), (90.0, 5.0), (-150.0, 1.0)] {
                let toward = Toward::from_degrees(az, el);
                let mean = fixture.mean(toward);
                // 60 s in steps of a millisecond.
                let n = 60_000;
                let sum = (0..n).map(|k| fixture.intensity(toward, k as f64 / 1000.0, 0.3)).fold(Modes::default(), |a, b| Modes {
                    day: a.day + b.day,
                    twilight: a.twilight + b.twilight,
                    night: a.night + b.night,
                });
                for (mode, (got, total)) in [(mean.day, sum.day), (mean.twilight, sum.twilight), (mean.night, sum.night)].into_iter().enumerate() {
                    let want = luminance(total) / n as f64;
                    assert!((luminance(got) - want).abs() < 0.02 * want + 1e-6, "{fixture:?} at {az}, {el}, mode {mode}: mean {} against {want}", luminance(got));
                }
            }
        }
    }

    /// A farm with a cycle: its lights flash each on its own slow clock,
    /// a few at a time, then all are dark, then all are lit together,
    /// one long flash, then all are dark again. No flash of its own
    /// clock reaches into a dark part: each is dark all its length.
    #[test]
    fn a_farm_scatters_pauses_and_flashes_together() {
        let farm = Farm { rate: 30, scattered: 10.0, dark: 3.0, together: 2.0, rest: 3.0, start: 7.0, period: 5.0, spread: 1.0 };
        let fixture = Fixture::TurbineL864 { farm };
        let toward = Toward::from_degrees(0.0, 2.0);
        let on = |utc: f64, phase: f64| fixture.intensity(toward, utc, phase).night.max_element() > 0.0;
        let phases: Vec<f64> = (0..40).map(|k| (k as f64 + 0.37) / 40.0).collect();
        // The own periods are from 4 s to 6 s and differ.
        let periods: Vec<f64> = phases.iter().map(|&p| farm.own_period(p as f32)).collect();
        assert!(periods.iter().all(|p| (4.0..=6.0).contains(p)), "{periods:?}");
        assert!(periods.iter().any(|&p| p < 4.6) && periods.iter().any(|&p| p > 5.4), "{periods:?}");
        // A start of the cycle.
        let base = 1_800_000_000.0 - (1_800_000_000.0f64 + 7.0).rem_euclid(18.0);
        assert_eq!(farm.cycle(), 18.0);
        for cycle in [0.0, 18.0, 360.0] {
            let at = |t: f64| base + cycle + t;
            // Scattered: a few lit at a time, each light lit once in a
            // window of 6 s, and no more than three flashes in 10 s.
            for k in 0..100 {
                let t = 0.1 * k as f64;
                assert!(phases.iter().filter(|&&p| on(at(t), p)).count() <= phases.len() / 4, "many lit at {t}");
            }
            for &p in &phases {
                assert!((0..120).any(|k| on(at(2.0 + 0.05 * k as f64), p)), "{p} never lit");
                let rises = (1..1000).filter(|&k| on(at(0.01 * k as f64), p) && !on(at(0.01 * (k - 1) as f64), p)).count();
                assert!(rises <= 3, "{p} flashed {rises} times");
            }
            // Dark all 3 s, then all lit, all the time, then dark all
            // 3 s, every hundredth of a second; then scattered again.
            for k in 0..300 {
                let t = 10.001 + 0.01 * k as f64;
                assert!(phases.iter().all(|&p| !on(at(t), p)), "lit at {t}");
                assert!(phases.iter().all(|&p| !on(at(t + 5.0), p)), "lit at {}", t + 5.0);
            }
            for k in 0..200 {
                let t = 13.001 + 0.01 * k as f64;
                assert!(phases.iter().all(|&p| on(at(t), p)), "dark at {t}");
            }
            assert!((0..600).any(|k| phases.iter().any(|&p| on(at(18.001 + 0.01 * k as f64), p))));
        }
        let mean = fixture.mean(toward).night.max_element();
        let steady = Fixture::L864.mean(toward).night.max_element();
        let duty = 0.5 / 2.0;
        let scattered = 0.5 * (6.0f64 / 4.0).ln() / 2.0;
        assert!((f64::from(mean / steady) - (scattered * 10.0 + 2.0) / 18.0 / duty).abs() < 1e-5);
    }

    fn luminance(c: Vec3) -> f64 {
        c.dot(crate::colour::LUMINANCE) as f64
    }

    /// The edge light's average from 2 to 10 degrees, all round, is
    /// table 3-3's 125 cd at full intensity.
    #[test]
    fn runway_edge_light_meets_table_3_3() {
        let edge = Fixture::RunwayEdge { yellow_ahead: false };
        for az in [0.0, 45.0, 135.0, -170.0] {
            for el in [2.0, 5.0, 10.0] {
                let i = luminance(edge.intensity(Toward::from_degrees(az, el), 0.0, 0.0).night) / MIRL_NIGHT;
                assert!((i - 125.0).abs() < 0.1, "{az} {el}: {i}");
            }
            let i = luminance(edge.intensity(Toward::from_degrees(az, 12.5), 0.0, 0.0).night) / MIRL_NIGHT;
            assert!(i >= 40.0, "{i}");
        }
        assert_eq!(edge.intensity(Toward::from_degrees(0.0, 5.0), 0.0, 0.0).day, Vec3::ZERO);
    }

    /// Green towards the approach, red towards the runway.
    #[test]
    fn threshold_light_is_green_out_and_red_in() {
        let out = Fixture::Threshold.intensity(Toward::from_degrees(0.0, 4.5), 0.0, 0.0).night;
        assert!(out.y > out.x && (luminance(out) / MIRL_NIGHT - 300.0).abs() < 1.0);
        let back = Fixture::Threshold.intensity(Toward::from_degrees(180.0, 4.5), 0.0, 0.0).night;
        assert!(back.x > back.y && (luminance(back) / MIRL_NIGHT - 10.0).abs() < 0.1);
        let between = luminance(Fixture::Threshold.intensity(Toward::from_degrees(2.0, 4.5), 0.0, 0.0).night) / MIRL_NIGHT;
        assert!(between < 300.0 && between > 180.0, "{between}");
    }

    /// White above the aim, red below, and 30,000 cd of white in the
    /// middle by day.
    #[test]
    fn papi_shows_white_above_and_red_below() {
        let papi = Fixture::Papi { aim: 3.0 };
        let above = papi.intensity(Toward::from_degrees(0.0, 3.1), 0.0, 0.0).day;
        let below = papi.intensity(Toward::from_degrees(0.0, 2.9), 0.0, 0.0).day;
        assert!(above.y > 0.3 * above.x, "white: {above}");
        assert!(below.x > 10.0 * below.z, "red: {below}");
        assert!((luminance(above) - 30_000.0).abs() < 300.0);
        assert!((luminance(below) - 15_000.0).abs() < 300.0);
        let side = luminance(papi.intensity(Toward::from_degrees(10.0, 3.1), 0.0, 0.0).day);
        assert!((side - 5_000.0).abs() < 600.0, "{side}");
        let night = luminance(papi.intensity(Toward::from_degrees(0.0, 3.1), 0.0, 0.0).night);
        assert!((night - 6_000.0).abs() < 100.0);
    }

    /// A REIL flashes 120 times a minute, each flash drawn a tenth of a
    /// second at the intensity whose effective intensity is 300 cd.
    #[test]
    fn reil_flashes_twice_a_second() {
        let toward = Toward::from_degrees(0.0, 10.0);
        let on = (0..6000).filter(|n| luminance(Fixture::Reil.intensity(toward, *n as f64 / 600.0, 0.0).night) > 0.0).count();
        assert!((on as f64 / 6000.0 - 0.2).abs() < 0.01, "{on}");
        let peak = (0..600).map(|n| luminance(Fixture::Reil.intensity(toward, n as f64 / 60.0, 0.0).night)).fold(0.0, f64::max);
        assert!((peak * SHOWN / (0.2 + SHOWN) - 300.0).abs() < 1.0, "{peak}");
    }

    /// The beacon: 24 flashes a minute, alternately white and green.
    #[test]
    fn beacon_turns_white_and_green() {
        let toward = Toward::from_degrees(0.0, 5.0);
        let (mut white, mut green) = (0, 0);
        let mut was = Vec3::ZERO;
        for n in 0..60 * 600 {
            let c = Fixture::Beacon.intensity(toward, n as f64 / 600.0, 0.0).night;
            if c != Vec3::ZERO && was == Vec3::ZERO {
                if c.y > c.x { green += 1 } else { white += 1 }
            }
            was = c;
        }
        assert_eq!((white, green), (12, 12));
    }

    /// 14 CFR 23.1391 and 23.1393 in the horizontal plane and above it.
    #[test]
    fn position_lights_meet_the_minima() {
        let red = |az: f64, el: f64| luminance(Fixture::Position { side: Side::Left }.intensity(Toward::from_degrees(az, el), 0.0, 0.0).night);
        assert!((red(5.0, 0.0) - 40.0).abs() < 0.05);
        assert!((red(15.0, 0.0) - 30.0).abs() < 0.05);
        assert!((red(90.0, 0.0) - 5.0).abs() < 0.05);
        assert!((red(5.0, 12.0) - 40.0 * 0.7).abs() < 0.05);
        // Not more than 23.1395 allows across into dihedral angle R.
        assert!(red(-15.0, 0.0) <= 10.0 && red(-25.0, 0.0) <= 1.0);
        let white = |az: f64| luminance(Fixture::Position { side: Side::Aft }.intensity(Toward::from_degrees(az, 0.0), 0.0, 0.0).night);
        assert!((white(180.0) - 20.0).abs() < 0.05 && (white(115.0) - 20.0).abs() < 0.05);
    }

    /// An anticollision light flashes `rate` times a minute, and its
    /// flash is worth 400 cd near the horizontal plane.
    #[test]
    fn anticollision_light_meets_23_1401() {
        let light = Fixture::Anticollision { white: true, rate: 50.0 };
        let toward = Toward::from_degrees(30.0, 2.0);
        let peak = (0..6000).map(|n| luminance(light.intensity(toward, n as f64 / 100.0, 0.0).day)).fold(0.0, f64::max);
        assert!((peak * SHOWN / (0.2 + SHOWN) - 400.0).abs() < 1.0);
        let mut flashes = 0;
        let mut was = false;
        for n in 0..6000 {
            let on = luminance(light.intensity(toward, n as f64 / 100.0, 0.0).day) > 0.0;
            flashes += (on && !was) as usize;
            was = on;
        }
        assert_eq!(flashes, 50);
    }

    /// The shaders that light ground and decks with roadway heads have
    /// the same flux for the shape.
    #[test]
    fn the_shaders_have_the_roadway_flux() {
        let flux = roadway_flux();
        for (name, shader, constant) in [
            ("roads.wgsl", include_str!("../../render/shaders/roads.wgsl"), "const ROADWAY_FLUX = "),
            ("landmark.wgsl", include_str!("../../render/shaders/landmark.wgsl"), "const LANDMARK_FLUX = "),
        ] {
            let at = shader.find(constant).unwrap_or_else(|| panic!("{name} has no {constant}")) + constant.len();
            let value: f64 = shader[at..].split(';').next().unwrap().trim().parse().unwrap();
            assert!((value - flux).abs() < 1e-4, "{name}: {value} against {flux}");
        }
    }

    /// A roadway head sends its lumens below the level and nothing above.
    #[test]
    fn roadway_luminaire_sends_its_lumens_down() {
        let n = 4000;
        let d = PI / n as f64;
        let total: f64 = (0..n).map(|i| (i as f64 + 0.5) * d).map(|g| 2.0 * PI * roadway(10_000.0, g) * g.sin() * d).sum();
        assert!((total - 10_000.0).abs() < 20.0, "{total}");
        assert_eq!(roadway(10_000.0, 1.6), 0.0);
    }

    /// A dual obstruction light is white by day and twilight and red at
    /// night, at the standard's intensities.
    #[test]
    fn dual_obstruction_light_changes_colour_at_night() {
        let level = Toward::from_degrees(0.0, 0.0);
        let at = |utc: f64| Fixture::L864L865.intensity(level, utc, 0.0);
        let first = |pick: &dyn Fn(&Modes) -> Vec3| (0..300).map(|n| n as f64 * 0.01).find(|&t| pick(&at(t)) != Vec3::ZERO).expect("a flash");
        let red = at(first(&|m| m.night)).night;
        assert!(red.x > 5.0 * red.y);
        let red_effective = luminance(red) * 0.5 / (0.2 + 0.5);
        assert!((red_effective - 2000.0).abs() < 1.0, "{red_effective}");
        let white = at(first(&|m| m.day)).day;
        let white_effective = luminance(white) * SHOWN / (0.2 + SHOWN);
        assert!((white_effective - 20_000.0).abs() < 10.0, "{white_effective}");
    }
}
