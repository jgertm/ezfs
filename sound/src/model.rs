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
//!   the rotor's blades; its level is an estimate (`Compressor::level`).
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
}

/// The gas generator of a turbine engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compressor {
    /// Fractional speed difference of a second synchronized engine; zero for a single.
    pub twin_detune: f64,
    /// Blades of the first rotor.
    pub blades: u32,
    /// Speed at 100 %, rev/min.
    pub rpm: f64,
    /// A second point of the gas generator's speed against its power
    /// (`speed`): speed at this fraction of the rated power, as a
    /// fraction of 100 %.
    pub idle_speed: f64,
    pub idle_power: f64,
    /// The whine's sound pressure, rms, at 1 m and 100 %, Pa.
    pub level: f64,
}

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

/// What a listener inside hears through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cabin {
    /// The canopy's mass per unit area, kg/m^2.
    pub surface_density: f64,
    /// How far the boundary layer has run from the nose to the canopy, m.
    pub run: f64,
    /// The canopy's area, m^2.
    pub area: f64,
    /// The pressure in the cockpit over the pressure on the forward
    /// fuselage's skin just behind the disc (`COWL`; the free field's
    /// raised by the cowling's scattering), at each of the propeller's
    /// harmonics: the airframe's structure carrying the blades' near
    /// field in, and radiating it inside. An estimate, fitted to
    /// published cockpit levels (the aircraft's flight.toml says which).
    pub transfer: f64,
    /// The cockpit's broadband over the wall pressure on its canopy (the
    /// net of its patches, `voices`), heard with that pressure's own
    /// spectrum: the canopy, its frames and seals and the skin round the
    /// cockpit carrying it in. The mass law's low-pass would leave only a
    /// rumble below a few hundred hertz, where a turboprop's cabin has its
    /// broadband flat to a kilohertz (Wilby and Wilby, NASA CR-178389,
    /// Fig. 14). An estimate, fitted likewise.
    pub wall: f64,
}

/// An aircraft's sound: what of it there is, and its dimensions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aircraft {
    pub propeller: Option<Propeller>,
    pub compressor: Option<Compressor>,
    pub airframe: Airframe,
    pub cabin: Cabin,
    pub exhaust: Option<crate::exhaust::Exhaust>,
}

/// The state heard, at an instant: the simulation's, in body axes
/// (forward, right, down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inputs {
    /// The propeller's speed, rad/s.
    pub shaft_speed: f64,
    /// The propeller's thrust, N, and the torque that turns it, N m.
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
    /// zero for a camera that rides with it.
    pub listener_velocity: [f64; 3],
    /// The listener is inside the cabin.
    pub inside: bool,
    /// The air's velocity at the propeller's hub relative to it, m/s, body
    /// axes: the aircraft's motion through the air and its rotation, and
    /// the velocity the lifting surfaces induce there (their upwash).
    pub inflow: [f64; 3],
    /// The velocity the propeller induces through its disc, m/s.
    pub induced: f64,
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
/// `high` (first order each; `low` 0 for none), to `rms` Pa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Band {
    pub low: f64,
    pub high: f64,
    pub rms: f64,
}

/// The broadband sources, in this order in `Voices::bands`.
pub const VORTEX: usize = 0;
pub const WING: usize = 1;
pub const WALL: usize = 2;
pub const CORE: usize = 3;
pub const JET: usize = 4;
pub const BANDS: usize = 5;

/// What the synthesiser makes, at an instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voices {
    /// The blade-passing frequency as heard, Hz; harmonic m is at m times it.
    pub blade_passing: f64,
    pub harmonics: [Tone; HARMONICS],
    /// The compressor's tone as heard, Hz, and its amplitude, Pa.
    pub whine_frequency: f64,
    pub whine: f64,
    pub twin_detune: f64,
    pub bands: [Band; BANDS],
    /// The canopy's low-pass corner, Hz, for a listener inside; 0 outside.
    pub cabin: f64,
    /// A piston engine's firing frequency as heard, Hz, and its harmonics
    /// from the exhaust, Pa.
    pub firing: f64,
    pub exhaust: [Tone; crate::exhaust::FIRING_HARMONICS],
    /// For a listener inside, the propeller's harmonics carried in by the
    /// structure (`Cabin::transfer`): heard as they are, not through the
    /// canopy.
    pub structure: [Tone; HARMONICS],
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

/// The mass law's constant, dB: TL = 20 log10(m f) - 47.
const MASS_LAW: f64 = 47.0;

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

/// The frequency heard over the frequency made, for a source moving at
/// Mach `source` along `axis` and a listener at `position` moving at
/// `velocity` m/s relative to it, the sound arriving along the retarded
/// direction n: (1 - M_listener . n) / (1 - M_source . n), with the
/// listener's Mach number through the air M_source axis + velocity / c.
fn doppler(g: &Geometry, axis: [f64; 3], position: [f64; 3], velocity: [f64; 3], source: f64, c: f64) -> f64 {
    let across = sub(position, scale(axis, dot(position, axis)));
    let across = if g.sideline > 1e-9 { scale(across, 1.0 / g.sideline) } else { [0.0; 3] };
    let n = [
        axis[0] * g.cos + across[0] * g.sin,
        axis[1] * g.cos + across[1] * g.sin,
        axis[2] * g.cos + across[2] * g.sin,
    ];
    let source_n = source * g.cos;
    (1.0 - source_n - dot(velocity, n) / c) / (1.0 - source_n)
}

/// The mix for a listener outside, dB: the propeller's vortex noise and
/// the wing's, the hiss that reads as wind, turned down from what
/// `voices` predicts so that the engine is heard over it. The user's
/// choice by ear (2026-12-02), not a source's: `voices` stays the model.
pub const OUTSIDE_HISS: f64 = -8.0;

/// `voices` as the page plays them: with `OUTSIDE_HISS` outside.
pub fn mixed(ac: &Aircraft, s: &Inputs) -> Voices {
    let mut v = voices(ac, s);
    if !s.inside {
        let k = 10f64.powf(OUTSIDE_HISS / 20.0);
        v.bands[VORTEX].rms *= k;
        v.bands[WING].rms *= k;
    }
    v
}

/// What the aircraft sounds like to the listener.
pub fn voices(ac: &Aircraft, s: &Inputs) -> Voices {
    let mut v = Voices::default();
    let c = s.speed_of_sound.max(1.0);
    let rho = s.density.max(0.0);
    let speed = length(s.velocity);
    let along = dot(s.velocity, s.axis).max(0.0);
    let mach = (along / c).min(MACH_LIMIT);
    let g = geometry(s.listener, s.axis, mach);
    let heard = doppler(&g, s.axis, s.listener, s.listener_velocity, mach, c);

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
            *tone = Tone { cos: thickness + lc + dc, sin: ls + ds };
        }

        // The forward fuselage in the near field: carried into the
        // cockpit by the structure, or, heard outside, the skin's patch
        // radiating as a compact dipole along its normal (up): its force
        // the pressure over an area a half-wave of the harmonic's
        // pattern round the cowling by the cowling's radius long, 2 pi a /
        // (m B) by a. That radiation is an estimate, and so is its phase
        // against the propeller's own.
        let (patch, skin) = cowl(p, s, c);
        let (e1, _) = disc_axes(p, s.axis);
        let to = sub(s.listener, patch);
        let distance = length(to).max(1e-3);
        let facing = dot(to, e1) / distance;
        for (i, &(sc, ss)) in skin.iter().enumerate() {
            let m = (i + 1) as f64;
            // The pressure on the cowling's skin: the free field's raised by
            // the cowling's scattering, as a rigid cylinder of its radius's
            // (`scatter`).
            let raised = crate::scatter::cylinder(m * b * omega / c * p.nacelle);
            let (sc, ss) = (sc * raised, ss * raised);
            if s.inside {
                v.structure[i] = Tone { cos: ac.cabin.transfer * sc, sin: ac.cabin.transfer * ss };
            } else {
                let area = std::f64::consts::TAU * p.nacelle / (m * b) * p.nacelle;
                let k = m * b * omega / c;
                // -i k F cos / (4 pi r), F = p A: the far field of a force.
                let size = k * area * facing / (4.0 * std::f64::consts::PI * distance);
                let (sn, cs) = (k * distance).sin_cos();
                // (sc + i ss)(-i)(cs + i sn) size
                let (re, im) = (sc * sn + ss * cs, ss * sn - sc * cs);
                v.harmonics[i].cos += size * re;
                v.harmonics[i].sin += size * im;
            }
        }

        // Vortex noise, eq. (3): in their units, with the lift coefficient
        // the thrust asks of the blades at 0.7 radius.
        let area: f64 = b * blade_area(stations, r);
        let v07 = (0.7 * omega * r).hypot(along);
        if area > 0.0 && v07 > 1.0 && rho > 0.0 {
            let lift = s.thrust.abs() / (0.5 * rho * v07 * v07 * area);
            let (area_ft, v_ft) = (area / (FOOT * FOOT), v07 / FOOT);
            let p300 = REFERENCE_PRESSURE * (VORTEX_K * area_ft * v_ft.powi(6) / 1e-16).sqrt() * (lift / VORTEX_LIFT);
            let rms = p300 * (300.0 * FOOT) / g.distance;
            // The projected thickness h = t cos(alpha) + c sin(alpha) at
            // 0.7 radius, alpha from the lift coefficient by thin-aerofoil
            // theory (2 pi a radian).
            let st = at(0.7);
            let alpha = lift / std::f64::consts::TAU;
            let projected = st.thickness * st.chord * alpha.cos() + st.chord * alpha.sin().abs();
            let peak = VORTEX_STROUHAL * v07 / projected.max(1e-3) * heard;
            // Fig. 10a's octaves fall about 5 dB an octave above the peak
            // and are about flat in density below it: low-passed at the
            // peak and high-passed two octaves below.
            v.bands[VORTEX] = Band { low: peak / 4.0, high: peak, rms };
        }
    }

    if let Some(comp) = &ac.compressor {
        let n = comp.speed(s.core.clamp(0.0, 1.5));
        v.twin_detune = comp.twin_detune;
        v.whine_frequency = comp.blades as f64 * comp.rpm / 60.0 * n * heard;
        // The level: estimated at 100 %, and as the leading terms of
        // Heidmann's fan-tone method scale it, the temperature rise
        // squared (as the speed squared) times the mass flow (as the
        // speed): pressure as the speed to the 2.5. Spherical spreading
        // from the hub.
        v.whine = std::f64::consts::SQRT_2 * comp.level * n.powf(2.5) / g.distance.max(1.0);
    }

    if let Some(e) = &ac.exhaust {
        let speed = ac.compressor.map_or(0.0, |c| c.speed(s.core.clamp(0.0, 1.5)));
        let x = crate::exhaust::heard(e, s, speed, heard, ac.propeller.is_none().then_some(s.thrust));
        v.bands[CORE] = x.core;
        v.bands[JET] = x.jet;
        v.firing = x.firing;
        v.exhaust = x.tones;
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
            v.bands[WALL] = Band { low: 0.0, high: speed / delta, rms: ac.cabin.wall * WALL_PRESSURE * q / patches.sqrt() };
        }
        v.cabin = 10f64.powf(MASS_LAW / 20.0) / ac.cabin.surface_density.max(1e-3);
    } else {
        v.bands[WING] = wing(&ac.airframe, s, rho, c, speed);
    }
    v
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
    crate::near::harmonics(&rotor, forces, s.listener, s.listener_velocity, &mut out);
    let listener = sub(s.listener, scale(s.axis, dot(s.listener, s.axis)));
    let phi = dot(listener, e2).atan2(dot(listener, e1));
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
        crate::near::harmonics(&rotor, &crate::near::sources(p.stations[0].z), at, [0.0; 3], &mut out);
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
    let listener = sub(s.listener, scale(axis, dot(s.listener, axis)));
    let phi = dot(listener, e2).atan2(dot(listener, e1));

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
    Band { low: peak / 2.0, high: peak, rms }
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
