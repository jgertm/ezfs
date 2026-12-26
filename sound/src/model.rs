//! What is heard of an aircraft: its parameters and its state in, the
//! frequencies and sound pressures of what it sounds like at a listener
//! out. A pure function (`voices`); the synthesiser (`synth`) makes
//! samples of what it returns.
//!
//! Every level is a sound pressure at the listener, Pa, so that sources
//! and aircraft add as pressures do.
//!
//! The sources, each from its published model:
//!
//! - **The propeller's tones** at the blade-passing frequency and its
//!   harmonics: Hanson's frequency-domain far-field formulas as given in
//!   Magliozzi, Hanson and Amiet, "Propeller and Propfan Noise", chapter 1
//!   of Aeroacoustics of Flight Vehicles, NASA RP-1258 vol. 1 (1991): the
//!   thickness (volume) noise by their eq. (8) integrated along the blade
//!   with the parabolic section of eqs. (15)–(16); the steady loading
//!   (thrust and torque) by Farassat's Formulation 1A in the time domain,
//!   near field included (`near`), which far off is their eq. (20); and the
//!   loading's once-a-turn change in inflow at an angle by their eq. (26)
//!   (`distortion`).
//! - **The propeller's broadband (vortex) noise**: Schlegel, King and
//!   Mull (1966) as given in Marte and Kurtz, "A Review of Aerodynamic
//!   Noise From Propellers, Rotors, and Lift Fans", JPL TR 32-1462 (1970),
//!   eq. (3), its peak at the Strouhal number 0.28 of the projected blade
//!   thickness at 0.7 radius and its octave spectrum, Fig. 10a.
//! - **The airframe outside**: the clean wing's trailing-edge noise by
//!   Fink, "Airframe Noise Prediction Method", FAA-RD-77-29 (1977), as
//!   given in Rawls and Yeager, HSRNOISE User's and Theoretical Manual,
//!   NASA/CR-2004-213014, section 3.11, eqs. (1)–(11).
//! - **The wind on the canopy**, for a listener inside: the attached
//!   turbulent boundary layer's pressure under it, p_rms = 0.006 q
//!   (Lowson, "Prediction of in-flight fluctuating pressures", Wyle
//!   Laboratories report for NASA, December 1965, N66-19532, "the typical
//!   level at subsonic speeds"), with its spectrum white below and falling
//!   6 dB an octave above (ibid., the shape of its Figure 6), and its
//!   correlation radius, the boundary layer's thickness (ibid.), which
//!   leaves the canopy to feel the net force of many independent patches.
//! - **The gas generator's whine**: its compressor's first rotor's
//!   blade-passing tone. Its frequency is the gas generator's speed times
//!   the rotor's blades; its level is an estimate (`Compressor::level`),
//!   and so are the other rotors' tones and the compressor's broadband hiss.
//! - **The rain** (`rain`): drops on the canopy and on the ground, by the
//!   force of their impacts as Guigou-Carter, Villot and Horlaville,
//!   "Study of simulated rainfall noise on roofs and glazings", Forum
//!   Acusticum, Sevilla 2002, have it.
//! - **The cabin**: a listener inside hears all of it through the canopy
//!   by the field-incidence mass law, TL = 20 log10(m f) - 47 dB (Beranek
//!   and Vér, Noise and Vibration Control Engineering, 1992, ch. 9), which
//!   is a first-order low-pass at f = 10^(47/20) / m.
//!
//! What is left out is listed in the README (World, "What is still
//! simplified").

use crate::bessel;

/// Harmonics of the blade-passing frequency synthesised.
pub const HARMONICS: usize = 16;
/// Blade stations a propeller may be given.
pub const STATIONS: usize = 8;

/// A section of a propeller blade.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Station {
    /// Radius over the tip radius.
    pub z: f64,
    /// Chord, m.
    pub chord: f64,
    /// Thickness over chord.
    pub thickness: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Propeller {
    pub blades: u32,
    /// Tip radius, m.
    pub radius: f64,
    /// From the root to the tip, in order of radius; `count` of them.
    pub stations: [Station; STATIONS],
    pub count: usize,
    /// 1 turning clockwise seen from behind (right-handed about the
    /// shaft forward), -1 the other way.
    pub direction: f64,
    /// The radius of the body just behind the disc (spinner and cowling)
    /// at the propeller's station, m: the cylinder the inflow across the
    /// disc is pushed round.
    pub nacelle: f64,
    /// The blades' sections' lift slope, per radian.
    pub lift_slope: f64,
    /// A propeller drawing its air from rest takes in the turbulence and the
    /// vortices over the ground, stretched so long that each blade cuts them
    /// in turn: its thrust then varies at every harmonic of the blade
    /// passing. The variation over the thrust, at the low harmonics, at
    /// rest. In flight the propeller meets the air as it is, and this is
    /// nothing.
    pub ingestion: f64,
}

/// The gas generator of a turbine engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compressor {
    /// Blades of the first rotor.
    pub blades: u32,
    /// Speed at 100 %, rev/min.
    pub rpm: f64,
    /// A second point of the gas generator's speed against its power
    /// (`speed`): speed at this fraction of the rated power, as a
    /// fraction of 100 %.
    pub idle_speed: f64,
    pub idle_power: f64,
    /// The speed, over that at 100 %, from which on the hiss rises no more and
    /// the tones fade (`FADE`): in recordings of the T-38 the whine of the taxiing
    /// aircraft fades as the engine speeds up (m-s4qlg29C4, 5 to 9 s), and at
    /// full power there is none (DX12tBlFxPg, SZpUVjXAx4w).
    pub loudest: f64,
    /// The whine's sound pressure, rms, at 1 m at that speed, Pa: ahead of the
    /// engine and behind it, as the two below. Of each engine, as the rest.
    pub level: [f64; 2],
    /// The tones after the whine.
    pub tones: [Rotor; ROTORS],
    /// How far apart the speeds of two jets are, over their mean: no two are
    /// set quite alike.
    pub uneven: f64,
    /// The haze about the first two tones (`HAZE_Q`): its rms over the tone's.
    pub haze: f64,
    pub gearbox: Gearbox,
    /// The noise of the blades in the air's turbulence, about the whine's
    /// frequency (`HISS_LOW`).
    pub hiss: [f64; 2],
    /// The gas generator's shaft's tone (`SHAFT_ORDER`), likewise, and in
    /// the cockpit, where the structure brings it, Pa rms at 100 %.
    pub shaft_level: f64,
    pub shaft_inside: f64,
}

/// A tone of the compressor beside its whine: how many times a turn, and its
/// level as `Compressor::level`. A later rotor's blades, or two rotors' together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rotor {
    pub blades: f64,
    pub level: [f64; 2],
}

/// The most of these.
pub const ROTORS: usize = 3;

/// What an engine drives through a gearbox that changes gear, as a T-38's its
/// generator and its pump: tones at so many times a turn of the engine below
/// the speed `shift`, over that at 100 %, and at `ratio` times as many above it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gearbox {
    pub shift: f64,
    pub ratio: f64,
    pub tones: [Rotor; GEARS],
}

pub const GEARS: usize = 2;

/// All the tones of an engine: the whine, the other rotors' and the gearbox's.
pub const TONES: usize = 1 + ROTORS + GEARS;

/// The jets with tones of their own: the others are as the first two.
pub const SPOOLS: usize = 2;
pub const WHINES: usize = SPOOLS * TONES;
/// The tones with a haze: the first two, over all engines together.
pub const HAZES: usize = 2;

/// A rotor's blades cut the long eddies that the intake draws in many times
/// each, and none alike: this leaves noise about the tone. Its sharpness: in
/// the T-38's cockpit at idle the haze is 200 Hz wide at 4.2 kHz, and moves with the
/// engine's speed (m-s4qlg29C4, 0 to 7 s).
pub const HAZE_Q: f64 = 21.0;

/// A band of an engine's noise that stands out and does not follow its speed:
/// Hz, its sharpness, and its rms over the core noise's, ahead of the engine
/// and behind it. As a resonance of the burner or the tail pipe would be; what
/// makes it is not known.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Roar {
    pub frequency: f64,
    pub q: f64,
    pub level: [f64; 2],
}

/// The most of these.
pub const ROARS: usize = 2;

/// Noise through a band-pass, as heard: its middle, Hz, its sharpness, and its
/// rms, Pa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ring {
    pub frequency: f64,
    pub q: f64,
    pub level: f64,
}

/// The haze's, then the roars'.
pub const RINGS: usize = HAZES + ROARS;

/// A steady tone as heard: Hz, and its amplitude, Pa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Whine {
    pub frequency: f64,
    pub level: f64,
}

/// The gas generator's shaft is heard at twice its speed, and at that
/// tone's harmonics: in recordings from the PC-21's cockpit at 702 Hz at
/// ground idle and at 1,216 Hz at take-off, 56 and 97 % of 37,468 rev/min
/// (//sound:compare). What makes the tone is not known.
pub const SHAFT_ORDER: f64 = 2.0;

/// That tone rises with the speed to this power: fitted to one recording from
/// the cockpit at ground idle and at take-off (HW9tHEIUWrA). Outside, behind
/// the aircraft, it is not heard at idle (TRVp3RrUolo, 80 s): there it would
/// be a buzz.
const SHAFT_POWER: f64 = 5.5;

impl Compressor {
    /// Gas generator speed as a fraction of 100 %, from its power as a
    /// fraction of the rated power: a power law through 100 % at the
    /// rating and the idle point. Speed rises with power along a turbine
    /// engine's operating line; that it is a power law between the two
    /// points is an estimate.
    pub fn speed(&self, power: f64) -> f64 {
        if power <= 0.0 {
            return 0.0;
        }
        let exponent = self.idle_power.ln() / self.idle_speed.ln();
        power.powf(1.0 / exponent)
    }
}

/// What the airframe outside sounds like with: Fink's clean wing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Airframe {
    /// Wing area, m^2, and span, m.
    pub wing_area: f64,
    pub wing_span: f64,
    /// Where the wing's noise comes from relative to the propeller's hub,
    /// body axes (forward, right, down), m: the centre of gravity.
    pub wing: [f64; 3],
}

/// The most resonances a cabin may have.
pub const RESONANCES: usize = 5;

/// What a listener inside hears through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cabin {
    /// The canopy's mass per unit area, kg/m^2.
    pub surface_density: f64,
    /// How far the boundary layer has run from the nose to the canopy, m.
    pub run: f64,
    /// The canopy's area, m^2.
    pub area: f64,
    /// The first propeller harmonic's pressure in the cockpit over the
    /// propeller's thrust per unit area of its disc: the blades' wakes in
    /// the slipstream strike the airframe, whose structure carries the
    /// blows in (`BLOWS`). Fitted to published cockpit levels and to
    /// recordings (the aircraft's flight.toml says which). The same of a
    /// helicopter's main rotor in the hover (`rotor::wash`).
    pub transfer: f64,
    /// The cockpit's broadband over the wall pressure on its canopy (the
    /// net of its patches, `voices`), heard with that pressure's own
    /// spectrum: the canopy, its frames and seals and the skin round the
    /// cockpit carrying it in. The mass law's low-pass would leave only a
    /// rumble below a few hundred hertz, where a turboprop's cabin has its
    /// broadband flat to a kilohertz (Wilby and Wilby, NASA CR-178389,
    /// Fig. 14). An estimate, fitted likewise.
    pub wall: f64,
    /// The engine's sound carried in by its mounts and the airframe, over
    /// its sound in the open at the same place, at every frequency: what
    /// the canopy lets through adds to it. Fitted to recordings.
    pub engine: f64,
    /// The cabin's air and its instruments' fans in an aircraft with jets, while
    /// an engine runs: Pa rms.
    pub air: f64,
    /// What the cockpit makes stronger or weaker of all that is heard in it:
    /// each a frequency, Hz, a level, dB, and a sharpness Q; 0 for none.
    pub resonances: [[f64; 3]; RESONANCES],
}

/// An aircraft's sound: what of it there is, and its dimensions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aircraft {
    pub propeller: Option<Propeller>,
    pub compressor: Option<Compressor>,
    pub fan: Option<crate::fan::Fan>,
    pub airframe: Airframe,
    pub cabin: Cabin,
    pub exhaust: Option<crate::exhaust::Exhaust>,
    /// Of an aircraft with jets.
    pub roars: [Roar; ROARS],
    /// Of a helicopter.
    pub rotors: [crate::rotor::Blades; crate::rotor::ROTORS],
    /// The horn in its cockpit when the rotor is slow, Pa rms.
    pub horn: f64,
}

/// The state heard, at an instant: the simulation's, in body axes
/// (forward, right, down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inputs {
    /// The propeller's speed, rad/s, or the engine's of a helicopter.
    pub shaft_speed: f64,
    /// The propeller's thrust, N, and the torque that turns it, N m, or the
    /// engine's of a helicopter.
    pub thrust: f64,
    pub torque: f64,
    /// A turbine's gas generator power, as a fraction of the rated power.
    pub core: f64,
    /// The aircraft's velocity through the air, m/s, body axes.
    pub velocity: [f64; 3],
    /// The propeller's shaft, a unit vector forward, body axes.
    pub axis: [f64; 3],
    /// The air: kg/m^3, m/s, Pa s.
    pub density: f64,
    pub speed_of_sound: f64,
    pub viscosity: f64,
    /// The listener relative to the propeller's hub, m, body axes.
    pub listener: [f64; 3],
    /// The listener's velocity relative to the aircraft, m/s, body axes:
    /// zero for a camera that rides with it. It changes the frequencies.
    pub listener_velocity: [f64; 3],
    /// The listener is inside the cabin.
    pub inside: bool,
    /// The air's velocity at the propeller's hub relative to it, m/s, body
    /// axes: the aircraft's motion through the air and its rotation, and
    /// the velocity the lifting surfaces induce there (their upwash).
    pub inflow: [f64; 3],
    /// The velocity the propeller induces through its disc, m/s.
    pub induced: f64,
    /// Its guns, and explosions near it.
    pub blasts: crate::Blasts,
    /// The turbojets, in the order of the aircraft's.
    pub jets: [crate::exhaust::Jet; crate::exhaust::JETS],
    /// The ground that returns its sound to a listener outside.
    pub ground: crate::ground::Below,
    /// How hard it rains at the listener, mm/h.
    pub rain: f64,
    /// A helicopter's rotors, and whether the horn sounds.
    pub rotors: [crate::rotor::Spin; crate::rotor::ROTORS],
    pub horn: bool,
}

/// A tone, as p(t) = cos_part cos(phase) + sin_part sin(phase), Pa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tone {
    pub cos: f64,
    pub sin: f64,
}

impl Tone {
    /// Its amplitude, Pa.
    pub fn amplitude(&self) -> f64 {
        self.cos.hypot(self.sin)
    }
}

/// Noise of a band: white noise high-passed at `low` and low-passed at
/// `high` and again at `end` (first order each; `low` and `end` 0 for none),
/// to `rms` Pa. Through one low-pass alone white noise's octaves fall by only
/// 3 dB an octave, which is a hiss: the published spectra fall faster.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Band {
    pub low: f64,
    pub high: f64,
    pub end: f64,
    pub rms: f64,
}

/// The broadband sources, in this order in `Voices::bands`.
pub const VORTEX: usize = 0;
pub const WING: usize = 1;
pub const WALL: usize = 2;
pub const CORE: usize = 3;
pub const JET: usize = 4;
/// The compressor's (`Compressor::hiss`).
pub const HISS: usize = 5;
/// The shocks in the sound of a supersonic jet (`exhaust::turbojets`).
pub const SHOCK: usize = 6;
/// The rain on the canopy, or about a listener outside.
pub const RAIN: usize = 7;
pub const BANDS: usize = 8;

/// What the synthesiser makes, at an instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voices {
    /// The blade-passing frequency as heard, Hz; harmonic m is at m times it.
    pub blade_passing: f64,
    pub harmonics: [Tone; HARMONICS],
    /// How far they waver, 0 to 1: at rest the propeller draws turbulence in.
    pub gusty: f64,
    /// The compressors' tones as heard: the whine first, then its engine's
    /// other tones (`TONES`), then the second engine's.
    pub whines: [Whine; WHINES],
    /// The haze about the engines' first two tones, and their roars.
    pub rings: [Ring; RINGS],
    /// Of the fans whose tips are past the speed of sound.
    pub buzz: crate::fan::Buzz,
    pub bands: [Band; BANDS],
    /// The gas generator's shaft's tone as heard, Hz, and its amplitude
    /// where the listener is, Pa.
    pub shaft_frequency: f64,
    pub shaft: f64,
    /// The canopy's low-pass corner, Hz, for a listener inside; 0 outside.
    pub cabin: f64,
    /// For a listener inside, the cabin's resonances (`Cabin::resonances`).
    pub resonances: [[f64; 3]; RESONANCES],
    /// For a listener inside, the engine's part that the structure carries
    /// in (`Cabin::engine`).
    pub engine: f64,
    /// A piston engine's cycles a second as heard, its orders from the
    /// exhaust, Pa, its pulses in a cycle and their roughness.
    pub cycle: f64,
    pub exhaust: crate::exhaust::Orders,
    pub cylinders: f64,
    pub roughness: f64,
    /// Its valves' clatter, Pa rms: two strikes a cylinder and cycle.
    pub clatter: f64,
    /// How far its noise swells and sinks with its orders' flow, over that's
    /// rms, and with each order besides, over its mean.
    pub pulsing: f64,
    pub swells: [Tone; crate::exhaust::SWELLS],
    /// 1 for orders that wander as a real engine's do, 0 for steady ones.
    pub unsteady: f64,
    /// For a listener inside, the propeller's harmonics carried in by the
    /// structure (`Cabin::transfer`): heard as they are, not through the
    /// canopy.
    pub structure: [Tone; HARMONICS],
    /// Guns and explosions, outside the cabin.
    pub blasts: crate::Blasts,
    /// Outside, what the ground returns of all but the blasts.
    pub ground: crate::ground::Echo,
    /// A helicopter's rotors, and its horn, Pa rms.
    pub rotors: [crate::rotor::Beat; crate::rotor::ROTORS],
    pub horn: f64,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Thickness's chordwise source transform for a parabolic section,
/// RP-1258 eqs. (15)–(16); its Taylor series where the closed form loses
/// its digits.
fn psi_v(k: f64) -> f64 {
    if k.abs() < 1e-2 {
        2.0 / 3.0 - k * k / 60.0
    } else {
        8.0 / (k * k) * (2.0 / k * (k / 2.0).sin() - (k / 2.0).cos())
    }
}

/// Loading's, uniform chordwise, eqs. (18), (23): sin X / X.
fn psi_l(x: f64) -> f64 {
    if x.abs() < 1e-6 { 1.0 } else { x.sin() / x }
}

/// The effective radius of the loading, RP-1258 below eq. (20):
/// "experience shows can be taken as 0.8".
pub const EFFECTIVE_RADIUS: f64 = 0.8;

/// Schlegel, King and Mull's constant, eq. (3) of JPL TR 32-1462, for
/// blade area in ft^2 and speed in ft/s, at 300 ft; their Strouhal
/// number of the peak, and their reference lift coefficient.
const VORTEX_K: f64 = 6.1e-27;
const VORTEX_STROUHAL: f64 = 0.28;
const VORTEX_LIFT: f64 = 0.4;
const FOOT: f64 = 0.3048;
const REFERENCE_PRESSURE: f64 = 20e-6;

/// Fink's clean wing, NASA/CR-2004-213014 eq. (5).
const FINK_CLEAN_WING: f64 = 4.464e-5;

/// Lowson's typical wall-pressure fluctuation under an attached
/// turbulent boundary layer, over the dynamic pressure.
const WALL_PRESSURE: f64 = 0.006;

/// Where the cockpit's broadband falls off once more, Hz: an estimate, fitted
/// to recordings from the PC-21's and the 172's cockpits at take-off.
const WALL_END: f64 = 2500.0;

/// The corner of the noise of the cabin's air, Hz: a recording from the
/// 737-800's cockpit at idle (66IPmmyPmmc, 2 s) falls from there.
const CABIN_AIR: f64 = 250.0;

/// The mass law's constant, dB: TL = 20 log10(m f) - 47.
const MASS_LAW: f64 = 47.0;

/// The propeller's harmonic m in the cockpit is m to this power of the
/// first: in recordings from the PC-21's and the 172's cockpits in flight
/// harmonics 2 to 4 are on average 9, 17 and 21 dB down (8T_5iff_ako,
/// N9LNpX_ibdg, Vuerma_zIHQ, FWDYH8Xz-Xo, NC4jxgwbbcU, y7jP0nXmlTI). A wake
/// has a width: past the harmonic `WIDTH` its blows are weaker still, as
/// recordings from the 172's and the F4U's cockpits at idle have them.
const BLOWS: f64 = -1.6;
const WIDTH: f64 = 5.0;

/// Where a cabin's panels stop being held by their stiffness and the mass
/// law begins, Hz: below it they let less through, 12 dB an octave. An
/// estimate, fitted to recordings from the cockpits of the 172 and the F4U
/// at idle, which have next to none of the propeller's 20 to 60 Hz.
const STIFFNESS: f64 = 130.0;

/// The same for a piston engine's tones, which its mounts carry in as well:
/// with the panels' corner the F4U's order 14 would lead its order 7 at idle
/// and its note be an octave up, which the recording's is not (an estimate).
const MOUNTS: f64 = 60.0;

/// The blades' load at rest whatever their thrust, over the dynamic pressure
/// at their tips: at the fine pitch a turboprop idles at, a twisted blade
/// pulls at its root and pushes at its tip, and the wakes of both strike the
/// airframe though their sum is small. An estimate, fitted to a recording
/// from the PC-21's cockpit (HW9tHEIUWrA, 3 s).
const FINE: f64 = 0.018;

/// The whine of the compressor's intake, heard behind the engine over ahead
/// of it, dB, for an engine that has no figure of its own: an estimate. A recording of the PC-21 from behind at idle
/// (TRVp3RrUolo, 80 s) has none.
pub const WHINE_BEHIND: f64 = -30.0;

/// The whine falls with the speed to this power above `Compressor::loudest`:
/// an estimate.
const FADE: f64 = 4.0;

/// The corners of the compressor's hiss over the whine's frequency
/// (`Band`): in recordings of the T-38 at idle the A-weighted third octaves
/// are about level from 1 to 8 kHz, with the whine at 4 kHz (RtKuFjLUrzM,
/// 65 s; ccb0BnjNaXo, 115 s).
const HISS_LOW: f64 = 0.25;
const HISS_HIGH: f64 = 1.0;
const HISS_END: f64 = 2.0;

/// `Propeller::ingestion` for an aircraft that has no figure of its own: an
/// estimate. Its fall with the harmonics is that of a recording of the PC-21 on
/// the ground (TRVp3RrUolo, 80 s), whose first four are about level and whose
/// fifth is 12 dB down.
pub const INGESTION: f64 = 0.01;

/// In flight as well a blade's thrust varies as it passes the cowling and the
/// wing behind it, over the thrust: an estimate, fitted to a recording of the
/// PC-21 leaving (__eLNYw6tMU, 35 s), whose first two harmonics are alike and
/// whose third is 8 dB down. It is what is heard of the propeller's upper
/// harmonics behind it, where its steady loading's are weak. The first there
/// is `distortion`'s, and this leaves it alone.
const INSTALLED: f64 = 0.012;

/// A Mach number the formulas are kept below: they have the Doppler
/// factor 1 - M cos(theta) in a denominator. No propeller flies so fast.
const MACH_LIMIT: f64 = 0.95;

/// The geometry of a listener about the propeller: the retarded angle
/// from the shaft forward, and the sideline distance from the shaft.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    cos: f64,
    sin: f64,
    sideline: f64,
    /// The listener's distance from the hub now, m.
    distance: f64,
}

/// The retarded radiation angle from where the listener is now: RP-1258
/// eq. (12), cos(theta) = cos(theta1) sqrt(1 - M^2 sin^2(theta1)) + M sin^2(theta1).
fn geometry(listener: [f64; 3], axis: [f64; 3], mach: f64) -> Geometry {
    let distance = length(listener).max(1e-6);
    let along = dot(listener, axis);
    let sideline = length(sub(listener, scale(axis, along)));
    let (c1, s1) = (along / distance, sideline / distance);
    let cos = (c1 * (1.0 - mach * mach * s1 * s1).max(0.0).sqrt() + mach * s1 * s1).clamp(-1.0, 1.0);
    Geometry { cos, sin: (1.0 - cos * cos).max(0.0).sqrt(), sideline, distance }
}

/// The direction the sound left in for a listener at `position`: the
/// retarded one, a unit vector.
fn arrival(g: &Geometry, axis: [f64; 3], position: [f64; 3]) -> [f64; 3] {
    let across = sub(position, scale(axis, dot(position, axis)));
    let across = if g.sideline > 1e-9 { scale(across, 1.0 / g.sideline) } else { [0.0; 3] };
    std::array::from_fn(|i| axis[i] * g.cos + across[i] * g.sin)
}

/// The listener's azimuth about the shaft from e1, in the sense of rotation.
fn azimuth(listener: [f64; 3], axis: [f64; 3], e1: [f64; 3], e2: [f64; 3]) -> f64 {
    let across = sub(listener, scale(axis, dot(listener, axis)));
    dot(across, e2).atan2(dot(across, e1))
}

/// The frequency heard over the frequency made, for a source moving at
/// Mach `source` along `axis` and a listener at `position` moving at
/// `velocity` m/s relative to it, the sound arriving along the retarded
/// direction n: (1 - M_listener . n) / (1 - M_source . n), with the
/// listener's Mach number through the air M_source axis + velocity / c.
fn doppler(g: &Geometry, axis: [f64; 3], position: [f64; 3], velocity: [f64; 3], source: f64, c: f64) -> f64 {
    let n = arrival(g, axis, position);
    let source_n = source * g.cos;
    (1.0 - source_n - dot(velocity, n) / c) / (1.0 - source_n)
}

/// Exterior mix adjustment in decibels. It reduces propeller and wing vortex noise relative to the engine without changing the source model in `voices`.
pub const OUTSIDE_HISS: f64 = -8.0;

/// The turbine's exhaust noise is turned down outside by this, dB: at the
/// methods' levels it hides the propeller, which recordings of the PC-21
/// have far above it.
pub const TURBINE_ROAR: f64 = -10.0;

/// All the sound of an aircraft with turbojets is turned down outside by
/// this, dB: an afterburner at the chase camera is louder than the output's
/// full scale (`synth::FULL_SCALE`). What is loud and what is quiet of it
/// stays so.
pub const JET_ROAR: f64 = -20.0;

/// `voices` as the page plays them: with `OUTSIDE_HISS`, `TURBINE_ROAR` and
/// `JET_ROAR` outside.
pub fn mixed(ac: &Aircraft, s: &Inputs) -> Voices {
    let mut v = voices(ac, s);
    if !s.inside {
        let k = 10f64.powf(OUTSIDE_HISS / 20.0);
        v.bands[VORTEX].rms *= k;
        v.bands[WING].rms *= k;
        if ac.exhaust.is_some_and(|e| e.turbine.is_some()) {
            let k = 10f64.powf(TURBINE_ROAR / 20.0);
            v.bands[CORE].rms *= k;
            v.bands[JET].rms *= k;
        }
        if s.jets.iter().any(|j| j.speed > 0.0) {
            let k = 10f64.powf(JET_ROAR / 20.0);
            v.bands[..RAIN].iter_mut().for_each(|b| b.rms *= k);
            v.whines.iter_mut().for_each(|t| t.level *= k);
            v.rings.iter_mut().for_each(|r| r.level *= k);
            v.buzz.levels.iter_mut().flatten().for_each(|l| *l *= k);
        }
    }
    v
}

/// The rain's sound under a pane of glass 10 mm thick in rain of 40 mm/h that
/// falls at 7 m/s, Pa rms: the sum of the bands of the paper's Figure 3,
/// 55 dB. Read from the figure. The glass is 25 kg/m².
const RAIN_GLASS: f64 = 20e-6 * 562.0;
const RAIN_PANE: f64 = 25.0;
const RAIN_HEAVY: f64 = 40.0;
const RAIN_FALL: f64 = 7.0;
/// Faster than this, m/s, the drops break up in the air ahead of the canopy
/// and are no louder. A choice.
const RAIN_FASTEST: f64 = 100.0;
/// The rain on the ground and the leaves about a listener outside, over that
/// under the glass. A choice.
const RAIN_OUTSIDE: f64 = 1.5;

/// The rain's noise. A drop strikes with a force in proportion to its
/// momentum: as energy, the square of its speed, and as many more drops
/// strike as the canopy flies faster into them. Natural rain has larger drops
/// as it is harder: its force's energy goes as the rate to the power 1.2
/// (their Figure 2, 4 mm/h to 40). A plate's radiation goes as its thickness
/// to the power -3 (their equations 8 and 9).
fn rain(ac: &Aircraft, s: &Inputs, speed: f64) -> Band {
    let hard = RAIN_GLASS * (s.rain.max(0.0) / RAIN_HEAVY).powf(0.6);
    let rms = if s.inside {
        let strikes = speed.hypot(RAIN_FALL).min(RAIN_FASTEST) / RAIN_FALL;
        hard * strikes.powf(1.5) * (RAIN_PANE / ac.cabin.surface_density.max(1.0)).powf(1.5)
    } else {
        hard * RAIN_OUTSIDE
    };
    // The force is strongest from some 500 Hz to 2 kHz, and the pane
    // radiates it best above 1 kHz (their Figures 2 and 3).
    Band { low: 900.0, high: 3000.0, end: 7000.0, rms }
}

/// What the aircraft sounds like to the listener.
pub fn voices(ac: &Aircraft, s: &Inputs) -> Voices {
    let mut v = Voices { blasts: s.blasts, ..Voices::default() };
    let c = s.speed_of_sound.max(1.0);
    let rho = s.density.max(0.0);
    let speed = length(s.velocity);
    let along = dot(s.velocity, s.axis).max(0.0);
    let mach = (along / c).min(MACH_LIMIT);
    let g = geometry(s.listener, s.axis, mach);
    let heard = doppler(&g, s.axis, s.listener, s.listener_velocity, mach, c);
    if !s.inside {
        // From the running jets' nozzles, or the propeller.
        let thrust: f64 = s.jets.iter().map(|j| j.thrust.max(0.0)).sum();
        let source = std::array::from_fn(|i| s.jets.iter().map(|j| j.nozzle[i] * j.thrust.max(0.0)).sum::<f64>() / thrust.max(1.0));
        let slow = (MACH_LIMIT * c / speed.max(1e-9)).min(1.0) / c;
        v.ground = s.ground.echo(source, s.listener, scale(s.velocity, slow), c);
    }

    if let Some(p) = &ac.propeller {
        let b = p.blades as f64;
        let r = p.radius;
        let d = 2.0 * r;
        let omega = s.shaft_speed.max(0.0);
        let tip = omega * r / c;
        let doppler_factor = 1.0 - mach * g.cos;
        v.blade_passing = b * omega / std::f64::consts::TAU * heard;
        // sin(theta) / y = 1 / (retarded distance); on the shaft every
        // harmonic's Bessel function is zero.
        let over_y = if g.sideline > 1e-6 { g.sin / g.sideline } else { 0.0 };
        let stations = &p.stations[..p.count];
        let at = |z: f64| -> Station { interpolate(stations, z) };
        // The steady loading by Formulation 1A, near field and all.
        let near = steady_loading(p, s, &g, c, &crate::near::sources(p.stations[0].z));
        // How far the propeller draws its air in faster than it meets it (an
        // estimate): 1 at rest, 0 in flight.
        let drawn = if s.induced > 0.0 { ((s.induced - speed) / (s.induced + speed)).max(0.0) } else { 0.0 };
        v.gusty = drawn;
        for (i, tone) in v.harmonics.iter_mut().enumerate() {
            let m = (i + 1) as f64;
            let order = (m * b) as u32;
            let mb = m * b;
            // Thickness, eq. (8) doubled for the one-sided amplitude, by
            // Simpson's rule from the root station to the tip.
            let (z0, z1) = (stations[0].z, 1.0);
            const STEPS: usize = 8;
            let h = (z1 - z0) / STEPS as f64;
            let mut integral = 0.0;
            for k in 0..=STEPS {
                let z = z0 + h * k as f64;
                let st = at(z);
                let mrz = (mach * mach + z * z * tip * tip).sqrt().max(1e-9);
                let kx = 2.0 * mb * (st.chord / d) * tip / (mrz * doppler_factor);
                let jz = bessel::j(order, mb * z * tip * g.sin / doppler_factor);
                let f = mrz * mrz * jz * kx * kx * st.thickness * psi_v(kx);
                let w = if k == 0 || k == STEPS { 1.0 } else if k % 2 == 1 { 4.0 } else { 2.0 };
                integral += w * f;
            }
            integral *= h / 3.0;
            let thickness = -rho * c * c * b * d * over_y / (4.0 * std::f64::consts::PI * doppler_factor) * integral;
            let (dc, ds) = distortion(p, s, &g, m, tip, mach, rho, c, over_y);
            let (lc, ls) = near[i];
            // The varying thrust, a force along the shaft (as `cowl`'s). Its
            // phase is not known: a quarter turn from the steady loading's, it
            // adds to that as powers do.
            let installed = if i == 0 { 0.0 } else { INSTALLED };
            let force = s.thrust.abs() * (p.ingestion * drawn / (1.0 + (m / 3.0).powi(4)) + installed * (1.0 - drawn) / (1.0 + (m / 1.8).powi(4)));
            let taken = mb * omega / c * force * g.cos.abs() / (4.0 * std::f64::consts::PI * g.distance);
            *tone = Tone { cos: thickness + lc + dc - taken, sin: ls + ds };
        }

        if s.inside {
            let standing = if ac.compressor.is_some() { (1.0 - along / (0.1 * omega * r).max(1e-6)).max(0.0) } else { 0.0 };
            let load = (s.thrust.abs() / (std::f64::consts::PI * r * r)).max(FINE * standing * 0.5 * rho * (omega * r).powi(2));
            let blow = ac.cabin.transfer * load;
            for (i, tone) in v.structure.iter_mut().enumerate() {
                let m = (i + 1) as f64;
                // Phases that do not all peak at once.
                let (sn, cs) = (m * m).sin_cos();
                let size = blow * m.powf(BLOWS) / (1.0 + (m / WIDTH).powi(2));
                *tone = Tone { cos: size * cs, sin: size * sn };
            }
        } else {
            // The forward fuselage in the near field: the skin's patch
            // radiating as a compact dipole along its normal (up): its force
            // the pressure over an area a half-wave of the harmonic's
            // pattern round the cowling by the cowling's radius long, 2 pi a /
            // (m B) by a. That radiation is an estimate, and so is its phase
            // against the propeller's own.
            let (patch, skin) = cowl(p, s, c);
            let (e1, e2) = disc_axes(p, s.axis);
            let to = sub(s.listener, patch);
            let distance = length(to).max(1e-3);
            let facing = dot(to, e1) / distance;
            // For a listener who is passed the phase must stay put while the
            // distance changes, or it would be another Doppler shift: it is
            // taken in the frame of Hanson's terms (`steady_loading`), in
            // which the way from the patch is shorter than the hub's by this.
            // One who rides along keeps the estimate the levels there were judged by.
            let rides = length(s.listener_velocity) == 0.0;
            let nearer = dot(patch, arrival(&g, s.axis, s.listener));
            let turned = azimuth(s.listener, s.axis, e1, e2) - std::f64::consts::FRAC_PI_2;
            for (i, &(sc, ss)) in skin.iter().enumerate() {
                let m = (i + 1) as f64;
                // The pressure on the cowling's skin: the free field's raised by
                // the cowling's scattering, as a rigid cylinder of its radius's
                // (`scatter`).
                let raised = crate::scatter::cylinder(m * b * omega / c * p.nacelle);
                let (sc, ss) = (sc * raised, ss * raised);
                let area = std::f64::consts::TAU * p.nacelle / (m * b) * p.nacelle;
                let k = m * b * omega / c;
                // -i k F cos / (4 pi r), F = p A: the far field of a force.
                let size = k * area * facing / (4.0 * std::f64::consts::PI * distance);
                let (sn, cs) = if rides { k * distance } else { -k * nearer - m * b * turned }.sin_cos();
                // (sc + i ss)(-i)(cs + i sn) size
                let (re, im) = (sc * sn + ss * cs, ss * sn - sc * cs);
                v.harmonics[i].cos += size * re;
                v.harmonics[i].sin += size * im;
            }
        }

        // In their units, with the blades at 0.7 radius.
        let area: f64 = b * blade_area(stations, r);
        let v07 = (0.7 * omega * r).hypot(along);
        if area > 0.0 && v07 > 1.0 && rho > 0.0 {
            let st = at(0.7);
            v.bands[VORTEX] = vortex(area, v07, s.thrust, [st.chord, st.thickness], rho, g.distance, heard);
        }
    }

    for ((beat, blades), spin) in v.rotors.iter_mut().zip(&ac.rotors).zip(&s.rotors) {
        *beat = crate::rotor::heard(blades, spin, s);
    }
    if s.inside && s.horn {
        v.horn = ac.horn;
    }

    // From the level ahead to that behind evenly in decibels.
    let towards = |[ahead, behind]: [f64; 2]| if ahead > 0.0 { ahead * (behind / ahead).powf((1.0 - g.cos) / 2.0) } else { 0.0 };
    if let Some(comp) = &ac.compressor {
        let running = s.jets.iter().filter(|j| j.speed > 0.0).count();
        // A jet each, and none of them: the gas generator.
        let n = s.jets.iter().map(|j| j.speed).fold(comp.speed(s.core.clamp(0.0, 1.5)), f64::max);
        let spools: [f64; SPOOLS] = if running == 0 {
            std::array::from_fn(|i| if i == 0 { n } else { 0.0 })
        } else {
            std::array::from_fn(|i| s.jets[i].speed * (1.0 + comp.uneven * (0.5 - i as f64)))
        };
        // The level: estimated at one speed, and up to it as the leading terms of
        // Heidmann's fan-tone method scale it, the temperature rise
        // squared (as the speed squared) times the mass flow (as the
        // speed): pressure as the speed to the 2.5. Spherical spreading
        // from the hub.
        let spread = |n: f64| std::f64::consts::SQRT_2 * (n / comp.loudest).min(1.0).powf(2.5) / g.distance.max(1.0);
        for (n, tones) in spools.into_iter().zip(v.whines.chunks_exact_mut(TONES)) {
            if n <= 0.0 {
                continue;
            }
            // Each of the first jets stands for its share of all.
            let fade = (n / comp.loudest).max(1.0).powf(-FADE) * (running.max(SPOOLS) as f64 / SPOOLS as f64).sqrt();
            let whine = Rotor { blades: comp.blades as f64, level: comp.level };
            let gear = if n > comp.gearbox.shift { comp.gearbox.ratio } else { 1.0 };
            let driven = comp.gearbox.tones.map(|t| Rotor { blades: t.blades * gear, ..t });
            for (tone, r) in tones.iter_mut().zip(std::iter::once(&whine).chain(&comp.tones).chain(&driven)) {
                *tone = Whine { frequency: r.blades * comp.rpm / 60.0 * n * heard, level: towards(r.level) * spread(n) * fade };
            }
        }
        for (i, haze) in v.rings.iter_mut().take(HAZES).enumerate() {
            let of = |f: fn(&Whine) -> f64| v.whines.iter().skip(i).step_by(TONES).map(f).sum::<f64>();
            let power = of(|t| t.level * t.level / 2.0);
            if comp.haze > 0.0 && power > 0.0 {
                *haze = Ring { frequency: of(|t| t.frequency * t.level) / of(|t| t.level), q: HAZE_Q, level: comp.haze * power.sqrt() };
            }
        }
        let f = comp.blades as f64 * comp.rpm / 60.0 * n * heard;
        if comp.hiss[0] > 0.0 {
            v.bands[HISS] = Band { low: HISS_LOW * f, high: HISS_HIGH * f, end: HISS_END * f, rms: towards(comp.hiss) * spread(n) / std::f64::consts::SQRT_2 };
        }
        v.shaft_frequency = SHAFT_ORDER * comp.rpm / 60.0 * n * heard;
        let shaft = std::f64::consts::SQRT_2 * n.powf(SHAFT_POWER);
        v.shaft = shaft * if s.inside { comp.shaft_inside } else { comp.shaft_level / g.distance.max(1.0) };
    }

    if let Some(fan) = &ac.fan {
        let (whines, hazes, hiss, buzz) = crate::fan::heard(fan, s, heard);
        (v.whines, v.bands[HISS], v.buzz) = (whines, hiss, buzz);
        v.rings[..HAZES].copy_from_slice(&hazes);
    }

    if let Some(e) = &ac.exhaust {
        let speed = ac.compressor.map_or(0.0, |c| c.speed(s.core.clamp(0.0, 1.5)));
        let x = crate::exhaust::heard(e, s, speed, heard);
        v.bands[CORE] = x.core;
        v.bands[JET] = x.jet;
        v.cycle = x.cycle;
        v.exhaust = x.tones;
        v.cylinders = x.cylinders;
        v.roughness = x.roughness;
        v.clatter = x.clatter;
        v.pulsing = x.pulsing;
        v.swells = x.swells;
        v.unsteady = x.unsteady;
        if s.inside {
            v.bands[VORTEX].rms *= x.propeller;
            for tone in v.harmonics.iter_mut().chain(v.structure.iter_mut()) {
                *tone = Tone { cos: tone.cos * x.propeller, sin: tone.sin * x.propeller };
            }
        }
    }

    if s.jets.iter().any(|j| j.speed > 0.0) {
        [v.bands[CORE], v.bands[JET], v.bands[SHOCK]] = crate::exhaust::turbojets(s, heard);
        for (ring, r) in v.rings.iter_mut().skip(HAZES).zip(&ac.roars) {
            *ring = Ring { frequency: r.frequency * heard, q: r.q, level: towards(r.level) * v.bands[CORE].rms };
        }
    }

    if s.rain > 0.0 {
        v.bands[RAIN] = rain(ac, s, speed);
    }

    if s.inside {
        // The wall pressure on the canopy under its boundary layer.
        let q = 0.5 * rho * speed * speed;
        let reynolds = rho * speed * ac.cabin.run / s.viscosity.max(1e-9);
        if reynolds > 1.0 {
            // Prandtl's turbulent flat plate, delta = 0.37 x Re^-0.2, and
            // the knee where f delta / U = 1 (an estimate within Lowson's
            // Figure 6's range of the typical frequency).
            let delta = 0.37 * ac.cabin.run * reynolds.powf(-0.2);
            // The wall pressure is correlated over a radius of about the
            // boundary layer's thickness (Lowson, ibid.: "a correlation
            // radius equal to the boundary layer thickness"): the canopy
            // feels the sum of area / (pi delta^2) patches pushing
            // independently, whose net force has that many times less
            // mean square than the same pressure over all of it.
            let patches = (ac.cabin.area / (std::f64::consts::PI * delta * delta)).max(1.0);
            v.bands[WALL] = Band { low: 0.0, high: speed / delta, end: WALL_END, rms: ac.cabin.wall * WALL_PRESSURE * q / patches.sqrt() };
        }
        if ac.cabin.air > 0.0 && s.jets.iter().any(|j| j.fan_rise > 0.0) {
            let (wall, air) = (v.bands[WALL], ac.cabin.air * ac.cabin.air);
            let all = wall.rms * wall.rms + air;
            let high = ((wall.rms * wall.rms * wall.high.max(1.0).ln() + air * CABIN_AIR.ln()) / all).exp();
            v.bands[WALL] = Band { low: 0.0, high, end: WALL_END, rms: all.sqrt() };
        }
        v.cabin = 10f64.powf(MASS_LAW / 20.0) / ac.cabin.surface_density.max(1e-3);
        v.engine = ac.cabin.engine;
        v.resonances = ac.cabin.resonances;
        let hold = |tone: &mut Tone, f: f64, corner: f64| {
            let x = (f / corner).powi(2);
            let k = x / (1.0 + x);
            *tone = Tone { cos: tone.cos * k, sin: tone.sin * k };
        };
        for (i, (tone, inside)) in v.harmonics.iter_mut().zip(v.structure.iter_mut()).enumerate() {
            hold(tone, (i + 1) as f64 * v.blade_passing, STIFFNESS);
            hold(inside, (i + 1) as f64 * v.blade_passing, STIFFNESS);
        }
        for (beat, blades) in v.rotors.iter_mut().zip(&ac.rotors) {
            beat.inside = blades.inside;
            for (i, tone) in beat.harmonics.iter_mut().enumerate() {
                let open = *tone;
                hold(tone, (i + 1) as f64 * beat.passing, STIFFNESS);
                (tone.cos, tone.sin) = (tone.cos + blades.inside * (open.cos - tone.cos), tone.sin + blades.inside * (open.sin - tone.sin));
            }
        }
        // The main rotor's wake beats on the cabin under it as each blade goes
        // over the nose.
        let wash = ac.cabin.transfer * crate::rotor::wash(&ac.rotors[0], &s.rotors[0], s);
        for (i, tone) in v.rotors[0].harmonics.iter_mut().enumerate() {
            tone.cos += wash * ((i + 1) as f64).powf(crate::rotor::WASHES);
        }
        for (i, tone) in v.exhaust.0.iter_mut().enumerate() {
            hold(tone, (i + 1) as f64 * v.cycle, MOUNTS);
        }
    } else {
        v.bands[WING] = wing(&ac.airframe, s, rho, c, speed);
    }
    v
}

/// Vortex noise, eq. (3): of blades of an `area`, m^2, at a speed at 0.7
/// radius, with the lift coefficient that the thrust asks of them there, and
/// the chord, m, and the thickness of the section.
pub(crate) fn vortex(area: f64, v07: f64, thrust: f64, [chord, thickness]: [f64; 2], rho: f64, distance: f64, heard: f64) -> Band {
    let lift = thrust.abs() / (0.5 * rho * v07 * v07 * area);
    let (area_ft, v_ft) = (area / (FOOT * FOOT), v07 / FOOT);
    let p300 = REFERENCE_PRESSURE * (VORTEX_K * area_ft * v_ft.powi(6) / 1e-16).sqrt() * (lift / VORTEX_LIFT);
    let rms = p300 * (300.0 * FOOT) / distance;
    // The projected thickness h = t cos(alpha) + c sin(alpha) at
    // 0.7 radius, alpha from the lift coefficient by thin-aerofoil
    // theory (2 pi a radian).
    let alpha = lift / std::f64::consts::TAU;
    let projected = thickness * chord * alpha.cos() + chord * alpha.sin().abs();
    let peak = VORTEX_STROUHAL * v07 / projected.max(1e-3) * heard;
    // Fig. 10a's octaves fall about 5 dB an octave above the peak
    // and are about flat in density below it: low-passed at the
    // peak and at three times it, and high-passed two octaves below.
    Band { low: peak / 4.0, high: peak, end: 3.0 * peak, rms }
}

/// The disc's axes: e1 the body's up across the shaft, e2 a quarter turn
/// on in the sense of rotation.
fn disc_axes(p: &Propeller, axis: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let up = sub([0.0, 0.0, -1.0], scale(axis, -axis[2]));
    let e1 = scale(up, 1.0 / length(up).max(1e-12));
    (e1, scale(cross(axis, e1), p.direction.signum()))
}

/// The steady loading's harmonics at the listener by Formulation 1A
/// (`near`), near field included, in the frame of Hanson's terms: their
/// common factor exp(i m B (phi - pi/2) + i m B Omega r / c) taken out
/// (phi the listener's azimuth from e1 in the sense of rotation, r the
/// retarded distance), so that they add to the thickness and distortion
/// terms as eq. (20)'s did.
fn steady_loading(p: &Propeller, s: &Inputs, g: &Geometry, c: f64, forces: &[crate::near::Source]) -> [(f64, f64); HARMONICS] {
    let mut out = [(0.0, 0.0); HARMONICS];
    let omega = s.shaft_speed;
    if omega * p.radius / c < 1e-4 {
        return out;
    }
    let (e1, e2) = disc_axes(p, s.axis);
    let rotor = crate::near::Rotor {
        blades: p.blades,
        radius: p.radius,
        speed: omega,
        thrust: s.thrust,
        torque: s.torque,
        axis: s.axis,
        e1,
        e2,
        velocity: s.velocity,
        speed_of_sound: c,
    };
    crate::near::harmonics(&rotor, forces, s.listener, &mut out);
    let phi = azimuth(s.listener, s.axis, e1, e2);
    let r = if g.sin > 1e-9 { g.sideline / g.sin } else { g.distance };
    let b = p.blades as f64;
    for (i, o) in out.iter_mut().enumerate() {
        let mb = (i + 1) as f64 * b;
        let angle = -mb * (phi - std::f64::consts::FRAC_PI_2) - mb * omega * r / c;
        let (sn, cs) = angle.sin_cos();
        *o = (o.0 * cs - o.1 * sn, o.0 * sn + o.1 * cs);
    }
    out
}

/// Where the forward fuselage's skin feels the blades' near field: on top
/// of the cowling's front just behind the spinner, this far behind the
/// disc in tip radii, at the cowling's radius (`Propeller::nacelle`): the
/// skin nearest the tips' path. Further aft the blades' rotating field
/// is cut off and falls some 50 dB a harmonic. An estimate of the patch
/// that matters.
pub const COWL: f64 = 0.1;

/// The steady loading's harmonics at the patch of cowling `COWL` names,
/// Pa, by Formulation 1A, as complex amplitudes in `near`'s frame.
fn cowl(p: &Propeller, s: &Inputs, c: f64) -> ([f64; 3], [(f64, f64); HARMONICS]) {
    let (e1, e2) = disc_axes(p, s.axis);
    let at = sub(scale(e1, p.nacelle), scale(s.axis, COWL * p.radius));
    let mut out = [(0.0, 0.0); HARMONICS];
    if s.shaft_speed * p.radius / c > 1e-4 {
        let rotor = crate::near::Rotor {
            blades: p.blades,
            radius: p.radius,
            speed: s.shaft_speed,
            thrust: s.thrust,
            torque: s.torque,
            axis: s.axis,
            e1,
            e2,
            velocity: s.velocity,
            speed_of_sound: c,
        };
        crate::near::harmonics(&rotor, &crate::near::sources(p.stations[0].z), at, &mut out);
    }
    (at, out)
}

/// The steady loading's harmonics as `voices` adds them (cos and sin
/// parts, Pa), with the point forces given: for tests.
pub fn loading_tones(p: &Propeller, s: &Inputs, forces: &[crate::near::Source]) -> [(f64, f64); HARMONICS] {
    let c = s.speed_of_sound.max(1.0);
    let mach = (dot(s.velocity, s.axis).max(0.0) / c).min(MACH_LIMIT);
    steady_loading(p, s, &geometry(s.listener, s.axis, mach), c, forces)
}

/// The tones of harmonic m from the blades' loading changing once a turn,
/// as each meets the inflow across the disc: Hanson's radiation formula
/// for a fixed distortion, RP-1258 eq. (26) with eqs. (31)–(33), loading
/// harmonics k = +1 and -1 (modes n = mB - k), at the effective radius,
/// added to eq. (20)'s steady term as the cos and sin parts of `Tone`.
///
/// The inflow: the air across the disc at the hub (the aircraft's angle
/// of attack and sideslip against the canted shaft, its rotation, the
/// wing's upwash: `Inputs::inflow`), pushed round the nacelle as round a
/// circular cylinder in potential flow, which at radius r makes its
/// component along the blade's path (1 + a^2 / r^2) times as large and
/// adds no other harmonic. The blade's loading answers it quasi-
/// steadily: at a section turning at z Omega R through an axial inflow
/// Va, an in-plane velocity u along its path changes its lift per span by
/// (rho / 2) b u (2 z Omega R C_l + a0 Va) (the dynamic pressure's change
/// and the angle of attack's), reduced by Liepmann's approximation to
/// the Sears function, |S|^2 = 1 / (1 + 2 pi k) at the reduced frequency
/// k = Omega b / (2 W) (Blake, Mechanics of Flow-Induced Sound and
/// Vibration, 1986, vol. II ch. 11). C_l is the mean the thrust asks of
/// the blades between their root and tip. Eq. (26)'s distance factor is
/// taken as eq. (8)'s, sin(theta) / y, which its k = 0 term must equal.
#[allow(clippy::too_many_arguments)]
fn distortion(p: &Propeller, s: &Inputs, g: &Geometry, m: f64, tip: f64, mach: f64, rho: f64, c: f64, over_y: f64) -> (f64, f64) {
    let omega = s.shaft_speed.max(0.0);
    if tip <= 1e-6 || over_y == 0.0 || rho <= 0.0 {
        return (0.0, 0.0);
    }
    let axis = s.axis;
    let (e1, e2) = disc_axes(p, axis);
    let across = sub(s.inflow, scale(axis, dot(s.inflow, axis)));
    let speed_across = length(across);
    if speed_across < 1e-6 {
        return (0.0, 0.0);
    }
    let psi_c = dot(across, e2).atan2(dot(across, e1));
    let phi = azimuth(s.listener, axis, e1, e2);

    let (b, r, d) = (p.blades as f64, p.radius, 2.0 * p.radius);
    let ze = EFFECTIVE_RADIUS;
    let st = interpolate(&p.stations[..p.count], ze);
    let span = 1.0 - p.stations[0].z;
    let mr = (mach * mach + ze * ze * tip * tip).sqrt();
    let bd = st.chord / d;
    // The mean lift coefficient over the span, from the thrust:
    // T = B (rho / 2) c^2 M_r^2 b R span C_l cos(phi), cos(phi) = z M_t / M_r.
    let lift = s.thrust / (b * 0.5 * rho * c * c * mr * ze * tip * st.chord * r * span);
    let section = ze * omega * r;
    let axial = -dot(s.inflow, axis) + s.induced;
    let w = section.hypot(axial);
    let u = speed_across * (1.0 + (p.nacelle / (ze * r)).powi(2));
    let reduced = omega * st.chord / (2.0 * w.max(1e-6));
    let sears = (1.0 + std::f64::consts::TAU * reduced).powf(-0.5);
    // The loading harmonic's size in Hanson's normalisation, by (rho/2)
    // c^2 M_r^2 b, over the span: the amplitude of the sin(psi - psi_c)
    // in the lift coefficient, times the span.
    let amplitude = sears * u * (2.0 * section * lift + p.lift_slope * axial) / (c * c * mr * mr) * span;
    let doppler = 1.0 - mach * g.cos;
    let x = m * b * ze * tip * g.sin / doppler;
    // 2 rho c^2 B D sin(theta) / (8 pi y (1 - M cos theta)): eq. (26)'s
    // factor, doubled for the one-sided amplitude.
    let factor = 2.0 * rho * c * c * b * d * over_y / (8.0 * std::f64::consts::PI * doppler);
    let (mut re, mut im) = (0.0, 0.0);
    for k in [1.0f64, -1.0] {
        let n = m * b - k;
        let kx = 2.0 * tip / mr * (m * b / doppler - k) * bd;
        let ky = -2.0 / (ze * mr) * (m * b * (mr * mr * g.cos - mach) / doppler + k * mach) * bd;
        let order = n.abs() as u32;
        let jn = bessel::j(order, x) * if n < 0.0 && order % 2 == 1 { -1.0 } else { 1.0 };
        // C_Lk S: +i/2 A e^{i psi_c} for k = 1, -i/2 A e^{-i psi_c} for k = -1
        // (sin(psi - psi_c) in harmonics of e^{-i k Omega t}).
        let (cl_re, cl_im) = {
            let (sn, cs) = (k * psi_c).sin_cos();
            // k i/2 A (cos + i sin) = A/2 (-k sin + i k cos)
            (-k * 0.5 * amplitude * sn, k * 0.5 * amplitude * cs)
        };
        // eq. (26): -i factor/2 M_r^2 J_n k_y (C_Lk/2) Psi_L, times the
        // mode's phase relative to the steady term's, e^{-i k (phi - pi/2)}.
        let scalar = -factor * mr * mr * jn * ky * 0.5 * psi_l(kx / 2.0);
        let (pa, pb) = {
            let angle = -k * (phi - std::f64::consts::FRAC_PI_2);
            let (sn, cs) = angle.sin_cos();
            // (cl) * e^{i angle}
            (cl_re * cs - cl_im * sn, cl_re * sn + cl_im * cs)
        };
        // times i: (pa + i pb) i = -pb + i pa
        re += scalar * -pb;
        im += scalar * pa;
    }
    (re, im)
}

/// Fink's clean wing, NASA/CR-2004-213014 eqs. (1)–(11).
fn wing(a: &Airframe, s: &Inputs, rho: f64, c: f64, speed: f64) -> Band {
    let mach = (speed / c).min(MACH_LIMIT);
    if mach < 1e-4 || a.wing_span <= 0.0 {
        return Band::default();
    }
    let reynolds = rho * mach * c * a.wing_area / (s.viscosity.max(1e-9) * a.wing_span);
    let delta = 0.37 * a.wing_area / (a.wing_span * a.wing_span) * reynolds.powf(-0.2);
    let power = FINK_CLEAN_WING * mach.powi(5) * delta;
    let to = sub(s.listener, a.wing);
    let r = length(to).max(1e-3);
    let ahead = scale(s.velocity, 1.0 / speed);
    let cos_theta = dot(to, ahead) / r;
    // phi: from below (the lift's direction, body down) about the flight path.
    let across = sub(to, scale(ahead, dot(to, ahead)));
    let down = [0.0, 0.0, 1.0];
    let down_across = sub(down, scale(ahead, dot(down, ahead)));
    let cos_phi = if length(across) > 1e-9 && length(down_across) > 1e-9 {
        dot(across, down_across) / (length(across) * length(down_across))
    } else {
        1.0
    };
    let half = (0.5 * (1.0 + cos_theta)).max(0.0); // cos^2(theta/2)
    let directivity = 4.0 * cos_phi * cos_phi * half;
    let r_star = r / a.wing_span;
    let mean_square = power * directivity * fink_spectrum_sum() / (4.0 * std::f64::consts::PI * r_star * r_star);
    let rms = mean_square.sqrt() * rho * c * c;
    // The spectrum's peak, 10 St = 1, St = f delta b / (M c) (1 - M cos theta).
    let peak = 0.1 * mach * c / (delta * a.wing_span * (1.0 - mach * cos_theta));
    // Two and three octaves above it eq. (10) is 6 and 12 dB down: so is this.
    Band { low: peak / 2.0, high: peak, end: 4.0 * peak, rms }
}

/// The sum of Fink's spectrum function, eq. (10), over the third-octave
/// bands: how much of the acoustic power it accounts for.
fn fink_spectrum_sum() -> f64 {
    (-60..=60)
        .map(|k| {
            let x = 2f64.powf(k as f64 / 3.0); // 10 St at band k
            0.485 * x.powi(4) * (x.powf(1.5) + 0.5).powi(-4)
        })
        .sum()
}

/// A blade's planform area, m^2, from root to tip by the trapezoidal rule.
fn blade_area(stations: &[Station], radius: f64) -> f64 {
    stations.windows(2).map(|w| 0.5 * (w[0].chord + w[1].chord) * (w[1].z - w[0].z) * radius).sum()
}

/// A blade's section at `z`, linearly between stations and held beyond
/// the last ones.
fn interpolate(stations: &[Station], z: f64) -> Station {
    let first = stations[0];
    let last = stations[stations.len() - 1];
    if z <= first.z {
        return first;
    }
    if z >= last.z {
        return last;
    }
    for w in stations.windows(2) {
        if z <= w[1].z {
            let t = (z - w[0].z) / (w[1].z - w[0].z);
            return Station {
                z,
                chord: w[0].chord + t * (w[1].chord - w[0].chord),
                thickness: w[0].thickness + t * (w[1].thickness - w[0].thickness),
            };
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_have_their_limits() {
        assert!((psi_v(1e-3) - 2.0 / 3.0).abs() < 1e-6);
        assert!((psi_v(0.02) - psi_v(0.0099999)).abs() < 1e-5);
        assert_eq!(psi_l(0.0), 1.0);
    }

    #[test]
    fn retarded_angle_is_the_visual_one_at_rest() {
        let g = geometry([3.0, 4.0, 0.0], [1.0, 0.0, 0.0], 0.0);
        assert!((g.cos - 0.6).abs() < 1e-12 && (g.sideline - 4.0).abs() < 1e-12);
        // Flying, the sound heard abeam left from behind (theta > 90).
        let g = geometry([0.0, 4.0, 0.0], [1.0, 0.0, 0.0], 0.5);
        assert!((g.cos - 0.5).abs() < 1e-12);
    }
}
