//! The synthesiser rendered for stated conditions and analysed with a
//! Fourier transform: what it makes is where, and as loud as, the models
//! of `sound::model` say; it changes without clicks; the same voices make
//! the same samples. And the PC-21 at the levels it is heard at, against
//! a published certification level of a comparable aircraft.

use sound::model::{BANDS, RAIN, SHOCK, VORTEX, WALL, WING, mixed};
use sound::spectrum::{level_a, power};
use sound::{Aircraft, Inputs, Synth, Volume, voices};

const RATE: f64 = 48_000.0;
const N: usize = 1 << 16; // 1.37 s

fn pc21() -> (sim::Aircraft, Aircraft) {
    of("PC21")
}

/// The aircraft of the flight model file that a variable names.
fn of(variable: &str) -> (sim::Aircraft, Aircraft) {
    let path = std::env::var(variable).expect(variable);
    let text = std::fs::read_to_string(&path).unwrap();
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let table = session::sound::table(&text).unwrap().expect("its [sound]");
    let sound = session::sound::aircraft(&ac, &table);
    (ac, sound)
}

/// Sea-level standard air, and a listener in the propeller's plane 20 m
/// to the right: where its tones are loudest.
fn inputs(rpm: f64, thrust: f64, torque: f64) -> Inputs {
    Inputs {
        shaft_speed: rpm * std::f64::consts::TAU / 60.0,
        thrust,
        torque,
        core: 0.0,
        velocity: [0.0; 3],
        axis: [1.0, 0.0, 0.0],
        density: 1.225,
        speed_of_sound: 340.294,
        viscosity: 1.7894e-5,
        listener: [0.0, 20.0, 0.0],
        listener_velocity: [0.0; 3],
        inside: false,
        inflow: [0.0; 3],
        induced: 0.0,
        blasts: Default::default(),
        jets: Default::default(),
        ground: Default::default(),
        rain: 0.0,
        rotors: Default::default(),
        horn: false,
    }
}

/// `N` samples, Pa, after the voices have settled.
fn render(ac: &Aircraft, s: &Inputs) -> Vec<f32> {
    render_voices(&voices(ac, s))
}

fn render_voices(v: &sound::Voices) -> Vec<f32> {
    let mut synth = Synth::new(RATE);
    let mut settle = vec![0.0f32; (0.3 * RATE) as usize];
    synth.render(v, &mut settle);
    let mut out = vec![0.0f32; N];
    synth.render(v, &mut out);
    out
}

fn bin(f: f64) -> usize {
    (f * N as f64 / RATE).round() as usize
}

/// The mean square within 3 bins of `f` (a Hann window's main lobe),
/// less the noise there: the mean of the bins 10 to 30 away either side.
fn tone_power(p: &[f64], f: f64) -> f64 {
    let k = bin(f);
    let around: Vec<f64> = (10..30).flat_map(|d| [p[k - d], p[k + d]]).collect();
    let floor = around.iter().sum::<f64>() / around.len() as f64;
    p[k - 3..=k + 3].iter().sum::<f64>() - 7.0 * floor
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

/// Take-off power on the PC-21's propeller, static: 805 kW at 1995
/// rev/min, and a thrust of about 13 kN (the flight model's).
const TAKEOFF: (f64, f64, f64) = (1995.0, 13_000.0, 805_000.0 / (1995.0 * std::f64::consts::TAU / 60.0));

#[test]
fn the_tones_are_at_the_blade_passing_harmonics_and_move_with_the_propeller() {
    let (_, ac) = pc21();
    for rpm in [1995.0, 1700.0] {
        let s = inputs(rpm, TAKEOFF.1, TAKEOFF.2);
        // The tones alone, and then with the noise, which must not hide them.
        let mut tones = voices(&ac, &s);
        tones.bands = Default::default();
        let p = power(&render_voices(&tones));
        let with_noise = power(&render(&ac, &s));
        let bpf = 5.0 * rpm / 60.0;
        let floor = {
            let mut sorted = with_noise[bin(50.0)..bin(4000.0)].to_vec();
            sorted.sort_by(f64::total_cmp);
            sorted[sorted.len() / 2]
        };
        for m in 1..=4 {
            let f = m as f64 * bpf;
            let k = bin(f);
            let peak = (k - 3..=k + 3).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap();
            assert!((peak as f64 - f * N as f64 / RATE).abs() <= 1.0, "harmonic {m} of {bpf} Hz peaks at bin {peak}, not {k}");
            // The first two stand well clear of the noise; the higher ones
            // fall into it at the lower speed, as the model has them.
            assert!(m > 2 || with_noise[peak] > 100.0 * floor, "harmonic {m} at {f} Hz stands {:.0} dB over the noise", 10.0 * (with_noise[peak] / floor).log10());
            // And its level is the model's.
            let want = voices(&ac, &s).harmonics[m - 1].amplitude().powi(2) / 2.0;
            let got = tone_power(&p, f);
            assert!((10.0 * (got / want).log10()).abs() < 0.3, "harmonic {m}: {got} Pa^2, the model {want}");
        }
        // Nothing between the first two harmonics but noise.
        assert!(tone_power(&p, 1.5 * bpf) < 1e-3 * tone_power(&p, bpf));
    }
}

/// The steady loading's tones, by Formulation 1A with one point force a
/// blade at 0.8 of the radius, far from the propeller, against Hanson's
/// eq. (20) for a compact blade (Psi_L = 1), at rest and in flight at
/// Mach 0.25: in amplitude to 0.1 dB and in phase to 6 degrees (its
/// loading part is the sin part). In the disc's plane in flight eq. (20)
/// is also Garrick and Watkins's far field, NACA TN 3018 (Report 1198)
/// eqs. (31)–(32), which reduce to it there: the third reference. At rest eq. (20) is Gutin's formula (RP-1258 p. 22).
#[test]
fn the_loading_far_off_is_hansons_eq_20() {
    let (_, ac) = pc21();
    let p = ac.propeller.unwrap();
    let one = [sound::near::Source { z: 0.8, thrust: 1.0, torque: 1.0 }];
    let (rpm, t, q) = TAKEOFF;
    for flying in [0.0, 85.0] {
        for listener in [[0.0, 300.0, 0.0], [-200.0, 200.0, 50.0], [150.0, 100.0, 0.0], [-400.0, 0.0, 150.0]] {
            let s = Inputs { listener, velocity: [flying, 0.0, 0.0], ..inputs(rpm, t, q) };
            let tones = sound::model::loading_tones(&p, &s, &one);
            let (b, omega, c, r_t) = (5.0, s.shaft_speed, s.speed_of_sound, p.radius);
            let (mt, mx) = (omega * r_t / c, flying / c);
            let dist = (listener[0].powi(2) + listener[1].powi(2) + listener[2].powi(2)).sqrt();
            let y = (listener[1].powi(2) + listener[2].powi(2)).sqrt();
            let (c1, s1) = (listener[0] / dist, y / dist);
            let cos = c1 * (1.0 - mx * mx * s1 * s1).sqrt() + mx * s1 * s1;
            let sin = (1.0 - cos * cos).sqrt();
            let dop = 1.0 - mx * cos;
            for m in 1..=6 {
                let mb = m as f64 * b;
                let hanson = mb * mt * sin / (std::f64::consts::TAU * y * r_t * dop)
                    * (cos / dop * t - q / (0.64 * mt * r_t))
                    * sound::bessel::j(mb as u32, mb * 0.8 * mt * sin / dop);
                let (lc, ls) = tones[m - 1];
                let size = lc.hypot(ls);
                // To 0.1 dB, down to 1e-12 Pa (-200 dB), below which
                // rounding is all.
                assert!((size < 1e-12 && hanson.abs() < 1e-12) || (size / hanson.abs() - 1.0).abs() < 0.012, "harmonic {m} at {listener:?}, {flying} m/s: {size} Pa, eq. (20) {hanson}");
                // In phase within 6 degrees, where there is a tone to hear
                // (a millionth of a pascal is -120 dB).
                assert!(size < 1e-4 || (lc.abs() < 0.1 * size && ls * hanson > 0.0), "harmonic {m} at {listener:?}, {flying} m/s: ({lc}, {ls}), eq. (20) (0, {hanson})");
            }
        }
    }
}

/// Near the propeller: the Commander 695A of Wilby and Wilby, "Analysis
/// of In-Flight Acoustic Data for a Twin-Engined Turboprop Airplane",
/// NASA CR-178389 (1988): three blades, 2.69 m, 1,591 rev/min, 80 % of
/// its 610 kW, at 4,600 m, a microphone flush on the fuselage in the
/// propeller's plane 0.36 m outside the tip's path, about the spinner's
/// height. Measured (their Fig. A5): the first harmonic 128 (starboard) to
/// 131 dB (port), the second 127 to 130, the fifth 116 to 120. The
/// cruise speed (144 m/s) and thrust (85 % of the power over it) are
/// estimates; the blades are the PC-21's planform scaled to 1.345 m;
/// A flush microphone on the fuselage hears the pressure arriving
/// raised by the fuselage's scattering: doubled for a wave short against
/// the fuselage, less for a long one (RP-1258, "Fuselage Scattering"),
/// here a rigid cylinder of the Commander's fuselage's radius, about
/// 0.7 m (its cabin is 1.27 m wide), lit at right angles
/// (`sound::scatter::cylinder`). Printed: the model in the free field and
/// on the fuselage, and its thickness and loading parts. On the fuselage
/// the model is 2 to 5 dB above the measured range: what the fuselage's
/// boundary layer turns away is not modelled (RP-1258, "Propagation
/// Through a Fuselage Boundary Layer"), the Commander's cruise thrust is
/// an estimate, and the point forces concentrate its blades' loading
/// near the tip's path, which the microphone is near. Held within 6 dB.
#[test]
fn the_near_field_on_a_fuselage() {
    let (_, mut ac) = pc21();
    ac.compressor = None;
    let p = ac.propeller.as_mut().unwrap();
    let scale = 1.345 / p.radius;
    p.radius = 1.345;
    p.blades = 3;
    for st in p.stations.iter_mut() {
        st.chord *= scale;
    }
    let air = (0.7768, 321.9); // 4,600 m in the standard atmosphere: kg/m^3, m/s
    let (rpm, power, speed) = (1591.0, 0.8 * 610_000.0, 144.0);
    let omega = rpm * std::f64::consts::TAU / 60.0;
    let s = Inputs {
        shaft_speed: omega,
        thrust: 0.85 * power / speed,
        torque: power / omega,
        velocity: [speed, 0.0, 0.0],
        inflow: [-speed, 0.0, 0.0],
        density: air.0,
        speed_of_sound: air.1,
        listener: [0.0, 1.345 + 0.36, -0.05],
        ..inputs(rpm, 0.0, 0.0)
    };
    let v = voices(&ac, &s);
    let mut far = s;
    far.listener = [0.0, 100.0, 0.0];
    let scale_far = 100.0 / 1.705;
    let v_far = voices(&ac, &far);
    let thin = {
        let mut a = ac;
        for st in a.propeller.as_mut().unwrap().stations.iter_mut() {
            st.thickness = 0.0;
        }
        voices(&a, &s)
    };
    let unloaded = voices(&ac, &Inputs { thrust: 0.0, torque: 0.0, ..s });
    let mut errors = Vec::new();
    for (m, measured) in [(1, (128.0, 131.0)), (2, (127.0, 130.0)), (5, (116.0, 120.0))] {
        let ka = m as f64 * 3.0 * omega / air.1 * 0.7;
        let gain = 20.0 * sound::scatter::cylinder(ka).log10();
        let level = spl(v.harmonics[m - 1].amplitude() / std::f64::consts::SQRT_2);
        let far_level = spl(v_far.harmonics[m - 1].amplitude() * scale_far / std::f64::consts::SQRT_2);
        let loading = spl(thin.harmonics[m - 1].amplitude() / std::f64::consts::SQRT_2);
        let thickness = spl(unloaded.harmonics[m - 1].amplitude() / std::f64::consts::SQRT_2);
        println!(
            "harmonic {m}: {level:.1} dB free field, {:.1} on the fuselage (k a {ka:.2}, {gain:+.1} dB) (loading {loading:.1}, thickness {thickness:.1}; {far_level:.1} had it the far field's spreading); measured {measured:?}",
            level + gain
        );
        errors.push((level + gain - measured.1).max(measured.0 - level - gain).max(0.0));
    }
    println!("outside the measured range by {errors:?} dB");
    assert!(errors.iter().all(|e| *e < 6.0), "{errors:?}");
}

/// The tones rise with tip speed and with power as the model has them:
/// steeply, the higher harmonics more steeply.
#[test]
fn the_tones_rise_with_tip_speed_and_power() {
    let (_, ac) = pc21();
    let at = |rpm: f64, power: f64| {
        let q = power / (rpm * std::f64::consts::TAU / 60.0);
        voices(&ac, &inputs(rpm, 13_000.0 * power / 805_000.0, q))
    };
    let (slow, fast) = (at(1600.0, 600_000.0), at(2000.0, 600_000.0));
    for m in 0..4 {
        let rise = db(fast.harmonics[m].amplitude() / slow.harmonics[m].amplitude());
        assert!(rise > 3.0 * (m + 1) as f64, "harmonic {}: {rise:.1} dB from 1600 to 2000 rev/min", m + 1);
    }
    let (low, high) = (at(1995.0, 100_000.0), at(1995.0, 800_000.0));
    let rise = db(high.harmonics[0].amplitude() / low.harmonics[0].amplitude());
    assert!(rise > 6.0, "the first harmonic rises {rise:.1} dB from 100 to 800 kW");
}

/// The whine is the compressor's first rotor's blades at the gas
/// generator's speed, which rises with its power.
#[test]
fn the_whine_tracks_the_gas_generator() {
    let (_, ac) = pc21();
    let c = ac.compressor.unwrap();
    let mut last = 0.0;
    for core in [c.idle_power, 0.2, 0.67] {
        let s = Inputs { core, ..inputs(1995.0, 0.0, 0.0) };
        let v = voices(&ac, &s);
        let want = c.blades as f64 * c.rpm / 60.0 * c.speed(core);
        assert!((v.whines[0].frequency - want).abs() < 1e-9);
        assert!(v.whines[0].frequency > last);
        last = v.whines[0].frequency;
        let p = power(&render(&ac, &s));
        let peak = (bin(want) - 5..=bin(want) + 5).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap();
        assert!((peak as f64 - want * N as f64 / RATE).abs() <= 1.0, "the whine at bin {peak}, not {want} Hz");
        let got = tone_power(&p, want);
        assert!((10.0 * (got / (v.whines[0].level.powi(2) / 2.0)).log10()).abs() < 0.3);
    }
    assert!((c.speed(c.idle_power) - c.idle_speed).abs() < 1e-12 && (c.speed(1.0) - 1.0).abs() < 1e-12);
}

/// Broadband noise: each band at the rms the model asks for, and the
/// levels rising with airspeed by their laws: Fink's wing as M^5 delta*
/// in power (delta* as Re^-0.2: pressure as V^2.4), Schlegel's vortex
/// noise as V^3 at a fixed lift coefficient, the wall pressure's net as
/// q delta.
#[test]
fn the_broadband_levels_rise_with_airspeed_by_their_laws() {
    let (_, mut ac) = pc21();
    // It has none of its own.
    ac.compressor.as_mut().unwrap().hiss = [1.0; 2];
    let flying = |v: f64, inside: bool| {
        // A propeller at a fixed lift coefficient: thrust as V^2 with the
        // tip turning in proportion.
        let rpm = 1995.0 * v / 100.0;
        Inputs {
            velocity: [v, 0.0, 0.0],
            inside,
            listener: [-12.0, 0.0, -4.0],
            ..inputs(rpm, 8_000.0 * (v / 100.0).powi(2), 0.0)
        }
    };
    let (a, b) = (voices(&ac, &flying(60.0, false)), voices(&ac, &flying(120.0, false)));
    let wing = db(b.bands[WING].rms / a.bands[WING].rms);
    assert!((wing - 20.0 * 2f64.powf(2.4).log10()).abs() < 0.3, "the wing rises {wing:.2} dB");
    let vortex = db(b.bands[VORTEX].rms / a.bands[VORTEX].rms);
    assert!((vortex - 18.06).abs() < 0.1, "vortex noise rises {vortex:.2} dB");
    let (a, b) = (voices(&ac, &flying(60.0, true)), voices(&ac, &flying(120.0, true)));
    // The wall pressure as q, over the square root of the patches of
    // the canopy, as delta^-1, delta as Re^-0.2: as V^1.8.
    let wall = db(b.bands[WALL].rms / a.bands[WALL].rms);
    assert!((wall - 20.0 * 2f64.powf(1.8).log10()).abs() < 0.01, "the wall pressure rises {wall:.2} dB");

    // The rain: more of it, and faster into it, is louder; none is silent.
    let rain = |v: f64, inside: bool, rain: f64| voices(&ac, &Inputs { rain, ..flying(v, inside) }).bands[RAIN].rms;
    assert_eq!(rain(60.0, true, 0.0), 0.0);
    assert!(rain(1.0, true, 1.0) < rain(1.0, true, 4.0) && rain(1.0, true, 4.0) < rain(60.0, true, 4.0));
    // Heavy rain on the 10 mm glass it was worked out for, 55 dB.
    let mut pane = ac;
    pane.cabin.surface_density = 25.0;
    let glass = voices(&pane, &Inputs { rain: 40.0, ..flying(0.0, true) }).bands[RAIN].rms;
    assert!((db(glass / 20e-6) - 55.0).abs() < 0.1);

    // Each band as synthesised, alone; the exhaust's with the engine at
    // three quarters of its power.
    for band in 0..BANDS {
        let mut v = voices(&ac, &Inputs { core: 0.75, rain: if band == RAIN { 4.0 } else { 0.0 }, ..flying(100.0, band == WALL || band == RAIN) });
        v.harmonics = Default::default();
        v.structure = Default::default();
        v.exhaust = Default::default();
        v.cycle = 0.0;
        v.shaft = 0.0;
        v.engine = 0.0;
        v.whines = Default::default();
        v.cabin = 0.0;
        for (i, other) in v.bands.iter_mut().enumerate() {
            if i != band {
                other.rms = 0.0;
            }
        }
        let want = v.bands[band].rms;
        if band == SHOCK {
            // A propeller aircraft has none.
            assert_eq!(want, 0.0);
            continue;
        }
        let mut synth = Synth::new(RATE);
        let mut settle = vec![0.0f32; (0.3 * RATE) as usize];
        synth.render(&v, &mut settle);
        let mut out = vec![0.0f32; 4 * N];
        synth.render(&v, &mut out);
        let got = rms(&out);
        assert!(db(got / want).abs() < 0.5, "band {band} ({:?}): {got} Pa, the model {want}", v.bands[band]);
    }
}

/// The F4U's exhaust is heard at the orders of its engine's cycle, two turns
/// of a crankshaft that turns twice as fast as the propeller. At full power
/// orders 7, 14 and 21, a harmonic series, stand out and make its note; at
/// idle orders 7 and 11 lead, as in the recordings it is fitted to.
#[test]
fn the_radials_orders() {
    let text = std::fs::read_to_string(std::env::var("F4U").unwrap()).unwrap();
    let sim_ac = sim::Aircraft::from_json(&text).unwrap();
    let ac = session::sound::aircraft(&sim_ac, &session::sound::table(&text).unwrap().unwrap());
    for (rpm, torque) in [(500.0, 0.0), (1350.0, 10_500.0)] {
        let s = Inputs { listener: [-15.0, 0.0, -5.0], ..inputs(rpm, 0.0, torque) };
        let v = voices(&ac, &s);
        let cycle = rpm * 2.0 / 60.0 / 2.0;
        assert!((v.cycle - cycle).abs() < 1e-9, "{} cycles a second at {rpm} rev/min", v.cycle);
        let level = |order: usize| spl(v.exhaust.0[order - 1].amplitude());
        println!("{rpm} rev/min: orders 7, 14, 21, 12 and 28 at {:.0}, {:.0}, {:.0}, {:.0}, {:.0} dB", level(7), level(14), level(21), level(12), level(28));
        if torque > 0.0 {
            // The note: these stand out, and the orders between them do not.
            assert!(level(7) > level(12) + 15.0 && level(14) > level(12) + 15.0 && level(21) > level(28) + 6.0);
        } else {
            assert!((1..=24).filter(|o| ![7, 11].contains(o)).all(|o| level(7) > level(o) && level(11) > level(o)));
        }
        // As synthesised, without what is not the exhaust's tones.
        let mut tones = v;
        tones.harmonics = Default::default();
        tones.bands = Default::default();
        tones.roughness = 0.0;
        tones.unsteady = 0.0;
        let p = power(&render_voices(&tones));
        // (`tone_power`'s floor would take in the orders beside it.)
        let k = bin(7.0 * cycle);
        let got: f64 = p[k - 3..=k + 3].iter().sum();
        assert!((10.0 * (got / (v.exhaust.0[6].amplitude().powi(2) / 2.0)).log10()).abs() < 0.3);
        // The roughness moves power from the tones to either side of them.
        tones.roughness = v.roughness;
        let rough = power(&render_voices(&tones));
        let between = |p: &[f64]| p[bin(7.4 * cycle)..bin(7.6 * cycle)].iter().sum::<f64>();
        assert!(between(&rough) > 10.0 * between(&p), "{} against {}", between(&rough), between(&p));
    }
}

/// The F4U's idle has a rhythm: each cycle of the engine is like the last.
/// Of the sound from order 4 to order 24, the correlation of one cycle with
/// the next is 0.95 in the recording outside (2ZkLQw3Rrg4). In the cockpit
/// (pnaWdO4lsyQ) a rumble hides it.
#[test]
fn the_radials_idle_repeats() {
    let text = std::fs::read_to_string(std::env::var("F4U").unwrap()).unwrap();
    let sim_ac = sim::Aircraft::from_json(&text).unwrap();
    let ac = session::sound::aircraft(&sim_ac, &session::sound::table(&text).unwrap().unwrap());
    let idle = |rpm, inside| mixed(&ac, &Inputs { listener: [-15.0, 0.0, -5.0], inside, ..inputs(rpm, 0.0, 0.0) });
    let order = |k: usize, v: &sound::Voices| k as f64 * RATE / N as f64 / v.cycle;

    let v = idle(500.0, false);
    let p = power(&render_voices(&v));
    let (alike, all) = (bin(3.5 * v.cycle)..bin(24.5 * v.cycle))
        .fold((0.0, 0.0), |(a, b), k| (a + p[k] * (std::f64::consts::TAU * order(k, &v)).cos(), b + p[k]));
    println!("one cycle with the next: {:.2}", alike / all);
    assert!(alike / all > 0.75);

    // In the cockpit most of the lowest sound is a rumble, not tones: the
    // recording has 0.6 of the power from 50 to 100 Hz beside the orders.
    let v = idle(418.0, true);
    let mut synth = Synth::new(RATE);
    let mut out = vec![0.0f32; 7 * N];
    synth.render(&v, &mut out);
    let (mut beside, mut all) = (0.0, 0.0);
    for p in out.chunks_exact(N).skip(1).map(power) {
        for k in bin(50.0)..bin(100.0) {
            // Three fifths of the bins lie so far from an order.
            beside += if (order(k, &v) - order(k, &v).round()).abs() > 0.2 { p[k] / 0.6 } else { 0.0 };
            all += p[k];
        }
    }
    println!("beside the orders: {:.2}", beside / all);
    assert!((0.45..0.8).contains(&(beside / all)));
}

/// A radial at full power is neither an organ nor a buzzer: its strong
/// orders' levels wander, and its hiss does not pulse with the firing.
/// Recordings from the F4U's cockpit (AEMvXnJsKV8, pnaWdO4lsyQ) have 1 to
/// 3 dB, and 0.05 of the mean.
#[test]
fn the_radial_is_not_steady() {
    let text = std::fs::read_to_string(std::env::var("F4U").unwrap()).unwrap();
    let sim_ac = sim::Aircraft::from_json(&text).unwrap();
    let ac = session::sound::aircraft(&sim_ac, &session::sound::table(&text).unwrap().unwrap());
    let v = voices(&ac, &Inputs { listener: [-15.0, 0.0, -5.0], ..inputs(1350.0, 0.0, 10_500.0) });
    let mut synth = Synth::new(RATE);
    // Six seconds, in the page's blocks of a frame.
    let mut out = vec![0.0f32; 360 * 800];
    out.chunks_mut(800).for_each(|block| synth.render(&v, block));
    let out = &out[24_000..];
    // The part of `x` at `f`, over its samples.
    let at = |x: &[f64], f: f64| {
        let (c, s) = x.iter().enumerate().fold((0.0, 0.0), |(c, s), (n, x)| {
            let (sn, cs) = (std::f64::consts::TAU * f * n as f64 / RATE).sin_cos();
            (c + x * cs, s + x * sn)
        });
        2.0 * c.hypot(s) / x.len() as f64
    };
    let samples: Vec<f64> = out.iter().map(|x| *x as f64).collect();
    let four = (4.0 / v.cycle * RATE) as usize;
    let levels: Vec<f64> = samples.chunks_exact(four).map(|x| spl(at(x, 7.0 * v.cycle))).collect();
    let mean = levels.iter().sum::<f64>() / levels.len() as f64;
    let wander = (levels.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / levels.len() as f64).sqrt();
    // The hiss: the samples' third difference leaves the kilohertz.
    let hiss: Vec<f64> = samples.windows(4).map(|w| (w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).powi(2)).collect();
    let pulsing = at(&hiss, 18.0 * v.cycle) / (hiss.iter().sum::<f64>() / hiss.len() as f64);
    println!("order 7 wanders by {wander:.1} dB; the hiss pulses with the firing by {pulsing:.2}");
    assert!((1.0..4.0).contains(&wander) && pulsing < 0.1);
}

/// The radial's valves clatter: at the level asked for, at whole orders of
/// the cycle past the last of the exhaust's (recordings from the F4U's
/// cockpit have them 2 to 4 dB over what is between them at orders 56 to
/// 103), and less at idle.
#[test]
fn the_radials_valves_clatter() {
    let text = std::fs::read_to_string(std::env::var("F4U").unwrap()).unwrap();
    let sim_ac = sim::Aircraft::from_json(&text).unwrap();
    let ac = session::sound::aircraft(&sim_ac, &session::sound::table(&text).unwrap().unwrap());
    let at = |rpm| voices(&ac, &Inputs { listener: [-15.0, 0.0, -5.0], ..inputs(rpm, 0.0, 10_500.0) });
    let v = at(1350.0);
    assert!(at(500.0).clatter < 0.3 * v.clatter);
    let alone = render_voices(&sound::Voices { clatter: v.clatter, cycle: v.cycle, cylinders: v.cylinders, exhaust: v.exhaust, ..Default::default() });
    let without = render_voices(&sound::Voices { cycle: v.cycle, cylinders: v.cylinders, exhaust: v.exhaust, ..Default::default() });
    let strikes: Vec<f32> = alone.iter().zip(&without).map(|(a, b)| a - b).collect();
    let level = db(rms(&strikes) / v.clatter);
    let p = power(&strikes);
    let around = |x: f64| (56..104).map(|order| p[bin((order as f64 + x) * v.cycle) - 3..][..7].iter().sum::<f64>()).sum::<f64>();
    let whole = 10.0 * (around(0.0) / around(0.5)).log10();
    println!("the clatter is {level:.1} dB from its level, its whole orders {whole:.1} dB over the halves");
    assert!(level.abs() < 1.5 && whole > 4.0);
}

/// A step in every parameter at once makes no jump bigger than the
/// steady sound's own between samples.
#[test]
fn no_clicks_when_the_state_steps() {
    let (_, ac) = pc21();
    let idle = Inputs { core: 0.02, ..inputs(1000.0, 500.0, 300.0) };
    let full = Inputs { core: 0.9, velocity: [80.0, 0.0, 0.0], ..inputs(1995.0, 13_000.0, TAKEOFF.2) };
    let jump = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let mut synth = Synth::new(RATE);
    let mut a = vec![0.0f32; RATE as usize];
    synth.render(&voices(&ac, &idle), &mut a);
    let mut b = vec![0.0f32; RATE as usize];
    synth.render(&voices(&ac, &full), &mut b);
    let mut c = vec![0.0f32; RATE as usize];
    synth.render(&voices(&ac, &full), &mut c);
    // Across the step, and in the first moments after it, against the
    // settled full-power sound.
    let across = jump(&[&a[a.len() - 10..], &b[..2000]].concat());
    let steady = jump(&c);
    assert!(across <= 1.05 * steady, "a jump of {across} Pa at the step; {steady} at most in steady sound");
    // Into the cabin and out.
    let mut d = vec![0.0f32; 2000];
    synth.render(&voices(&ac, &Inputs { inside: true, ..full }), &mut d);
    assert!(jump(&[&c[c.len() - 10..], &d[..]].concat()) <= 1.05 * steady);
}

/// Output is finite and within full scale whatever the pressure, and the
/// same voices make the same samples.
#[test]
fn bounded_and_deterministic() {
    let (_, ac) = pc21();
    let near = Inputs { listener: [0.0, 1.3, 0.0], core: 1.0, ..inputs(2000.0, 15_000.0, TAKEOFF.2 * 1.5) };
    let a = render(&ac, &near);
    let b = render(&ac, &near);
    assert_eq!(a, b);
    let mut out = a.clone();
    let mut volume = Volume::new(RATE);
    volume.apply(&mut out, 4.0);
    assert!(out.iter().all(|x| x.is_finite() && x.abs() < 1.0));
    assert!(a.iter().any(|x| x.abs() as f64 > sound::synth::FULL_SCALE), "the test should drive the limiter");
}

fn spl(p_rms: f64) -> f64 {
    20.0 * (p_rms / 20e-6).log10()
}

/// The independent reference: the Pilatus PC-12/47E, a single PT6A
/// turboprop with a five-bladed Hartzell propeller like the PC-21's,
/// certificated to ICAO Annex 16 Vol. I Chapter 10 at 77.0 dB(A) on
/// take-off (EASA TCDSN EASA.A.089, issue 8, 2019). Chapter 10's take-off
/// level is the highest A-weighted level under the climb-out 2,500 m
/// from the start of the roll, 1.2 m over grass. The PC-12/47E's take-off
/// power is 895 kW at 1,700 rev/min on a 2.67 m propeller (PT6A-67P,
/// HC-E5A-3A); its height there and its thrust are estimates (about
/// 300 m, from its 50 ft point at about 700 m and a climb gradient near
/// 17 %; 12.5 kN, 80 % of its power at 57 m/s), and its blades are taken
/// as the PC-21's planform scaled to its radius. The grass under the
/// microphone adds about 3 dB to the free field (energy, reflection
/// incoherent on average); the air takes off less than a decibel at
/// these frequencies over 300 m, which is left out. The steady-loading
/// model has no inflow distortion or installation effects, which add to
/// a real propeller's tones, so it should come out low; it should not
/// come out higher.
#[test]
fn the_pc12s_take_off_level() {
    let (_, pc21) = pc21();
    let mut ac = pc21;
    let p = ac.propeller.as_mut().unwrap();
    let scale = 1.335 / p.radius;
    p.radius = 1.335;
    for st in p.stations.iter_mut() {
        st.chord *= scale;
    }
    let (rpm, power, speed, height) = (1700.0, 895_000.0, 57.0, 300.0);
    let omega = rpm * std::f64::consts::TAU / 60.0;
    let base = Inputs {
        shaft_speed: omega,
        thrust: 12_500.0,
        torque: power / omega,
        velocity: [speed, 0.0, 0.0],
        inflow: [-speed, 0.0, 0.0],
        // Its PT6A-67P at its take-off rating, its gas generator and
        // exhaust taken as the PC-21's PT6A-68B's.
        core: 1.0,
        ..inputs(rpm, 0.0, 0.0)
    };
    // The aircraft flying over: the microphone `height` below the shaft,
    // from 2 heights ahead of it to 4 behind.
    let loudest = |ac: &Aircraft| {
        (-200..=400)
            .map(|k| {
                let behind = k as f64 * height / 100.0;
                level_a(&voices(ac, &Inputs { listener: [-behind, 0.0, height], ..base }))
            })
            .fold(f64::MIN, f64::max)
            + 3.0
    };
    let quiet = Aircraft { exhaust: None, compressor: None, ..ac };
    let (without, loudest) = (loudest(&quiet), loudest(&ac));
    println!("the PC-12/47E's take-off level by the model: {loudest:.1} dB(A), {without:.1} without its engine's exhaust and whine; certificated 77.0");
    assert!(loudest < 77.0 + 3.0 && loudest > 77.0 - 15.0, "{loudest:.1} dB(A)");
}

/// The PC-21 as the page hears it, at its levels: printed, for the
/// README, and held to their order: idle well below take-off, by tens of
/// decibels, in the cockpit and outside.
#[test]
fn the_pc21s_levels() {
    let (ac, sound) = pc21();
    let _ = ac;
    let chase = [-12.8, 0.0, -4.1];
    let cases = [
        ("ground idle", inputs(1100.0, 300.0, 15_000.0 / (1100.0 * std::f64::consts::TAU / 60.0)), 0.0126),
        ("take-off", inputs(TAKEOFF.0, TAKEOFF.1, TAKEOFF.2), 0.674),
    ];
    let mut levels = Vec::new();
    for (name, s, core) in cases {
        for (place, listener, inside) in [("chase", chase, false), ("cockpit", [-3.6, 0.0, -0.9], true)] {
            let v = voices(&sound, &Inputs { core, listener, inside, ..s });
            let out = render(&sound, &Inputs { core, listener, inside, ..s });
            let l = spl(rms(&out));
            println!("{name}, {place}: {l:.1} dB, {:.1} dB(A)", level_a(&v));
            levels.push(l);
        }
    }
    assert!(levels[2] - levels[0] > 20.0 && levels[3] - levels[1] > 20.0, "{levels:?}");
}

/// The independent reference: a J85 with a conical nozzle and an ejector on
/// a stand, at 122 m to its side, without a wind (NASA TP-3053, 1991, figure
/// 21, the dashed curve, its conditions in table 1; read to about 0.5 dB).
/// Its forward quarter also has the engine's internal noise and the shocks
/// of the jet, which the model lacks: it may be low there.
#[test]
fn the_j85s_levels() {
    let measured = [(40.0f64, 91.0), (60.0, 94.7), (80.0, 97.0), (90.0, 97.6), (100.0, 98.9), (120.0, 103.2), (130.0, 106.3), (140.0, 108.0), (150.0, 106.5), (160.0, 103.0)];
    // The wind tunnel is at 1,100 m. The burner's and the compressor's
    // figures are of the J85's cycle (sim/src/jet.rs).
    let (density, speed_of_sound) = (1.10, 336.0);
    let jet = sound::exhaust::Jet {
        speed: 0.98,
        thrust: 11_336.0,
        velocity: 545.0,
        temperature: 895.0,
        flow: 20.0,
        delivery_pressure: 6.6,
        delivery_temperature: 540.0,
        rise: 650.0,
        ..Default::default()
    };
    let (_, mut ac) = of("T38A");
    ac.compressor = None;
    for (angle, measured) in measured {
        let r = 122.0 / angle.to_radians().sin();
        let s = Inputs {
            density,
            speed_of_sound,
            listener: [r * angle.to_radians().cos(), 122.0, 0.0],
            jets: [jet, Default::default(), Default::default(), Default::default()],
            ..inputs(0.0, 0.0, 0.0)
        };
        let v = voices(&ac, &s);
        let level = spl(v.bands.iter().map(|b| b.rms * b.rms).sum::<f64>().sqrt());
        println!("{angle}\u{b0} from the intake: {level:.1} dB, measured {measured:.1}");
        let low = if angle < 90.0 { -7.0 } else { -3.0 };
        assert!((low..3.0).contains(&(level - measured)), "{angle}\u{b0}: {level:.1} dB, measured {measured:.1}");
    }
}

/// The T-38A's chase camera and its front pilot's eye from the centre of
/// gravity, body axes, m.
const T38_CHASE: glam::DVec3 = glam::DVec3::new(-18.0, 0.0, -5.5);
const T38_EYE: glam::DVec3 = glam::DVec3::new(3.9, 0.0, -0.8);

/// The T-38A as the page hears it from the chase camera and the cockpit: the
/// afterburner is loudest and does not meet the limiter, and a jet that has
/// stopped is silent.
#[test]
fn the_t38s_levels() {
    let (ac, sound) = of("T38A");
    let levels = flightlab::Day::STANDARD.earth(|earth| {
        let site = flightlab::site();
        [("idle", 0.0), ("military", 0.8), ("maximum", 1.0)].map(|(name, throttle)| {
            let set = sim::Controls { throttle, brake: 1.0, ..Default::default() };
            let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
            [("chase", T38_CHASE, false), ("cockpit", T38_EYE, true)].map(|(place, at, inside)| {
                let heard = mixed(&sound, &session::sound::inputs(&ac, earth, &s, s.pos + s.att * at, inside));
                let out = render_voices(&heard);
                let peak = out.iter().fold(0.0f32, |a, x| a.max(x.abs())) as f64 / sound::synth::FULL_SCALE;
                println!("{name}, {place}: {:.1} dB, {:.1} dB(A), peak {peak:.2} of full scale, whine at {:.0} Hz", spl(rms(&out)), level_a(&heard), heard.whines[0].frequency);
                // From 0.7 on the limiter begins (`sound::synth::limit`).
                assert!(peak < 0.7, "{name}, {place}: {peak:.2} of full scale");
                spl(rms(&out))
            })
        })
    });
    for place in 0..2 {
        assert!(levels[1][place] > levels[0][place] + 10.0 && levels[2][place] > levels[1][place] + 1.0, "{levels:?}");
    }
}

/// The 737's chase camera and its left pilot's eye from the centre of
/// gravity, body axes, m.
const B738_CHASE: glam::DVec3 = glam::DVec3::new(-50.0, 0.0, -14.0);
const B738_EYE: glam::DVec3 = glam::DVec3::new(15.4, -0.5, -1.5);
/// Those of the CRJ-700.
const CRJ7_CHASE: glam::DVec3 = glam::DVec3::new(-41.0, 0.0, -11.5);
const CRJ7_EYE: glam::DVec3 = glam::DVec3::new(13.2, -0.5, -1.1);

/// A transport as the page hears it: louder with thrust, and never as far as
/// the limiter. The cold stream of its fan is as loud as the core's.
fn transport_levels(name: &str, chase: glam::DVec3, eye: glam::DVec3) {
    let (ac, sound) = of(name);
    let levels = flightlab::Day::STANDARD.earth(|earth| {
        let site = flightlab::site();
        [("idle", 0.0), ("part", 0.6), ("take-off", 1.0)].map(|(name, throttle)| {
            let set = sim::Controls { throttle, brake: 1.0, ..Default::default() };
            let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
            [("chase", chase, false), ("cockpit", eye, true), ("450 m to the side", glam::DVec3::new(0.0, 450.0, 0.0), false)].map(|(place, at, inside)| {
                let heard = mixed(&sound, &session::sound::inputs(&ac, earth, &s, s.pos + s.att * at, inside));
                let out = render_voices(&heard);
                let peak = out.iter().fold(0.0f32, |a, x| a.max(x.abs())) as f64 / sound::synth::FULL_SCALE;
                println!("{name}, {place}: {:.1} dB, {:.1} dB(A), peak {peak:.2} of full scale, fan at {:.0} Hz", spl(rms(&out)), level_a(&heard), heard.whines[0].frequency);
                assert!(peak < 0.7, "{name}, {place}: {peak:.2} of full scale");
                spl(rms(&out))
            })
        })
    });
    for place in 0..3 {
        assert!(levels[1][place] > levels[0][place] + 5.0 && levels[2][place] > levels[1][place] + 3.0, "{levels:?}");
    }
}

#[test]
fn the_737s_levels() {
    transport_levels("B738", B738_CHASE, B738_EYE);
}

#[test]
fn the_crj700s_levels() {
    transport_levels("CRJ7", CRJ7_CHASE, CRJ7_EYE);
}

/// A weight, kg, a speed, kt, the flap lever's place, and the certified noise, EPNdB.
type Certified = (f64, f64, f64, f64);

/// The certified noise beside the take-off and under the approach. The
/// measuring points are those of ICAO Annex 16, volume I,
/// 3.3.1: 450 m to the side, and 120 m below. The effective level is taken as
/// the greatest level in dB(A), 13 dB more for the perceived noise, and the
/// time within 10 dB of it over 10 s, halved for its triangle.
fn certified_noise(name: &str, take_off: Certified, approach: Certified) {
    let (ac, sound) = of(name);
    let pass = |kg: f64, knots: f64, climb: Option<f64>, flap: f64, listener: [f64; 2]| {
        flightlab::Day::STANDARD.earth(|earth| {
            let ac = ac.loaded(kg, 0.0);
            let v = knots * 1852.0 / 3600.0;
            let p = match climb {
                Some(throttle) => flightlab::trim::Problem::at_throttle(300.0, v, throttle),
                None => {
                    let p = flightlab::trim::Problem::level(300.0, v);
                    flightlab::trim::Problem { start: flightlab::trim::Steady { gamma: -3f64.to_radians(), ..p.start }, ..p }
                }
            };
            let t = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem { flap, ..p });
            assert!(t.converged);
            // The listener goes by along the path of the flight.
            let step = 0.25;
            let levels: Vec<f64> = (-80..160).map(|i| {
                let along = t.state.vel * (-step * i as f64);
                let level = sim::geodesy::ned_frame(37.4585f64.to_radians(), -122.1120f64.to_radians());
                let at = t.state.pos + along + level * glam::DVec3::new(0.0, listener[0], listener[1]);
                let heard = voices(&sound, &session::sound::inputs(&ac, earth, &t.state, at, false));
                level_a(&heard)
            }).collect();
            let most = levels.iter().copied().fold(f64::MIN, f64::max);
            let long = levels.iter().filter(|l| **l > most - 10.0).count() as f64 * step;
            (most, long, most + 13.0 + 10.0 * (0.5 * long / 10.0).log10())
        })
    };
    // The sound beside the take-off is greatest when the aircraft is about 300 m up.
    let beside = pass(take_off.0, take_off.1, Some(1.0), take_off.2, [450.0, 300.0]);
    let below = pass(approach.0, approach.1, None, approach.2, [0.0, 120.0]);
    for (what, (most, long, level), certified) in [("beside the take-off", beside, take_off.3), ("below the approach", below, approach.3)] {
        println!("{what}: {most:.1} dB(A), {long:.1} s, {level:.1} EPNdB, certified {certified}");
    }
    for (what, (_, _, level), certified) in [("beside the take-off", beside, take_off.3), ("below the approach", below, approach.3)] {
        assert!((level - certified).abs() < 6.0, "{what}: {level:.1} against {certified}");
    }
}

/// With CFM56-7B26 engines: EASA TCDSN EASA.IM.A.120.4, issue 32, record A1723.
#[test]
fn the_737s_certified_noise() {
    certified_noise("B738", (79_015.0, 165.0, 0.125, 93.8), (66_360.0, 152.0, 0.75, 96.5));
}

/// EASA TCDSN IM.A.673 for the CL-600-2C10.
#[test]
fn the_crj700s_certified_noise() {
    certified_noise("CRJ7", (34_020.0, 160.0, 0.1778, 89.4), (30_391.0, 145.0, 1.0, 92.6));
}

/// A turbofan at full power has its blades' tone and the double of it, and the
/// buzz: tones at the multiples of its shaft's speed. At idle and at the
/// approach's power the tips are below the speed of sound: there is no buzz.
#[test]
fn a_fan_buzzes_past_the_speed_of_sound() {
    for (name, blades) in [("B738", 24.0), ("CRJ7", 28.0)] {
        let (ac, sound) = of(name);
        assert_eq!(Aircraft::from_words(&sound.words()), sound);
        // At idle the shaft's multiples are too near each other to measure.
        let [_, clips @ ..] = [0.0, 0.5, 1.0].map(|throttle| {
            flightlab::Day::STANDARD.earth(|earth| {
                let site = flightlab::site();
                let set = sim::Controls { throttle, brake: 1.0, ..Default::default() };
                let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
                let heard = mixed(&sound, &session::sound::inputs(&ac, earth, &s, s.pos + s.att * glam::DVec3::new(20.0, 30.0, 0.0), false));
                assert_eq!(heard.buzz.levels.iter().flatten().any(|l| *l > 1e-3), throttle == 1.0, "{name} at {throttle}");
                (heard.whines[0].frequency / blades, render_voices(&heard))
            })
        });
        // How far the multiples of the shaft's speed stand out, on average, dB.
        let buzz = clips.each_ref().map(|(turns, x)| {
            let orders = 4..blades as usize - 2;
            orders.clone().map(|n| sound::spectrum::prominence(x, RATE, n as f64 * turns, 0.2 * turns)).sum::<f64>() / orders.len() as f64
        });
        let (turns, x) = &clips[1];
        let tones = [1.0, 2.0].map(|k| sound::spectrum::prominence(x, RATE, k * blades * turns, 0.5 * turns));
        println!("{name}: buzz {buzz:.1?} dB at {:.0?} turns a second, the blades' tones {tones:.1?} dB", clips.each_ref().map(|c| c.0));
        assert!(buzz[0].abs() < 1.5 && buzz[1] > 6.0, "{name}: {buzz:.1?}");
        assert!(tones.iter().all(|t| *t > 5.0), "{name}: {tones:.1?}");
    }
}

/// The T-38A on its brakes at a throttle, heard from a place: the voices, the
/// samples and the turns a second of its first engine.
fn t38(throttle: f64, at: glam::DVec3, inside: bool) -> (sound::Voices, Vec<f32>, f64) {
    let (ac, sound) = of("T38A");
    flightlab::Day::STANDARD.earth(|earth| {
        let site = flightlab::site();
        let set = sim::Controls { throttle, brake: 1.0, ..Default::default() };
        let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
        let heard = mixed(&sound, &session::sound::inputs(&ac, earth, &s, s.pos + s.att * at, inside));
        let turns = heard.whines[0].frequency / 31.0;
        (heard, render_voices(&heard), turns)
    })
}

/// The bands that stand out in recordings of the T-38 (assets/aircraft/t38a/recordings.toml)
/// stand out here, at the frequencies that their causes give at another
/// throttle too. The least of each is what the recordings have less 4 dB.
#[test]
fn the_t38s_bands() {
    let (_, sound) = of("T38A");
    assert_eq!(Aircraft::from_words(&sound.words()), sound);
    let stands = |what: &str, x: &[f32], at: f64, width: f64, least: f64| {
        let out = sound::spectrum::prominence(x, RATE, at, width);
        println!("{what}: {at:.0} Hz stands out by {out:.1} dB");
        assert!(out > least, "{what}: {at:.0} Hz, {out:.1} dB, wanted {least}");
    };
    // Behind it at idle and a little above: the rotors' tones go with the
    // engine's turns, and its roars stay.
    let mut turns = Vec::new();
    for throttle in [0.0, 0.1] {
        let (_, x, n) = t38(throttle, T38_CHASE, false);
        for (blades, width, least) in [(31.0, 200.0, 2.3), (60.0, 300.0, 4.1), (87.0, 420.0, 2.7), (120.0, 600.0, 2.6)] {
            // The middle of the two engines'.
            stands("behind", &x, blades * n * 0.99, width, least);
        }
        stands("behind", &x, 160.0, 70.0, 3.4);
        stands("behind", &x, 1800.0, 350.0, 3.1);
        turns.push(n);
    }
    assert!((turns[0] - 132.0).abs() < 3.0 && turns[1] > turns[0] * 1.03, "{turns:?}");

    // In the cockpit: the gearboxes' tones, below and above their shift.
    let mut shifted = Vec::new();
    for throttle in [0.0, 0.1, 0.35] {
        let (v, x, n) = t38(throttle, T38_EYE, true);
        let above = n / 275.0 > 0.7;
        let order = 2.91 * if above { 0.63 } else { 1.0 };
        assert!((v.whines[5].frequency - order * n).abs() < 1.0, "{} at {n} turns a second", v.whines[5].frequency);
        shifted.push(above);
        if throttle == 0.0 {
            stands("cockpit", &x, order * n * 0.99, 36.0, 6.9);
            stands("cockpit", &x, 31.0 * n * 0.99, 300.0, 5.8);
            stands("cockpit", &x, 60.0 * n * 0.99, 700.0, 2.6);
        }
    }
    assert_eq!(shifted, [false, false, true]);

    // The cockpit's own bands, at idle and at full power, which hides the tones.
    for throttle in [0.0, 1.0] {
        let (_, x, _) = t38(throttle, T38_EYE, true);
        for (at, width, least) in [(40.0, 14.0, 1.8), (134.0, 30.0, 2.5), (1840.0, 130.0, 1.8), (3830.0, 130.0, 1.1), (5285.0, 250.0, 1.0)] {
            // At idle a rotor's tone is beside this one.
            if throttle == 1.0 || at != 3830.0 {
                stands("cockpit", &x, at, width, least);
            }
        }
    }
    for (at, inside) in [(T38_CHASE, false), (T38_EYE, true)] {
        let (_, x, n) = t38(1.0, at, inside);
        for blades in [31.0, 60.0] {
            let out = sound::spectrum::prominence(&x, RATE, blades * n, 200.0);
            assert!(out < 2.0, "at full power {blades} times a turn stands out by {out:.1} dB");
        }
    }
}

/// Behind an afterburner, less what the ground and the air do, the recording of a
/// T-38 that flies away (RtKuFjLUrzM, 111 to 117 s) has a strong low band, and above
/// 1 kHz a slope of 5.3 dB an octave. At its side there is less of both.
#[test]
fn the_waves_of_an_afterburner_are_heard_behind_it() {
    let densities = |at: glam::DVec3| {
        let p = power(&t38(1.0, at, false).1);
        [270.0, 1000.0, 2000.0, 8000.0].map(|f: f64| {
            let range = bin(f / 1.12)..bin(f * 1.12);
            10.0 * (p[range.clone()].iter().sum::<f64>() / range.len() as f64).log10()
        })
    };
    let (behind, beside) = (densities(glam::DVec3::new(-60.0, 0.0, -5.0)), densities(glam::DVec3::new(-5.0, 60.0, 0.0)));
    let slope = |d: [f64; 4]| (d[2] - d[3]) / 2.0;
    println!("270 to 1000 Hz falls by {:.1} dB behind, {:.1} dB beside; an octave from 2 to 8 kHz by {:.1} and {:.1}", behind[0] - behind[1], beside[0] - beside[1], slope(behind), slope(beside));
    assert!((6.0..12.0).contains(&(behind[0] - behind[1])) && beside[0] - beside[1] < behind[0] - behind[1] - 3.0);
    assert!((3.5..7.0).contains(&slope(behind)) && slope(beside) > slope(behind) + 2.0);
}

/// A complex number, for the tests' own transcription of eq. (26).
#[derive(Clone, Copy)]
struct C(f64, f64);
impl C {
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn exp_i(a: f64) -> C {
        C(a.cos(), a.sin())
    }
}

/// The PC-21 climbing at 85 m/s, its disc meeting the air `alpha` below
/// and `beta` beside its shaft (the shaft along the body's x axis here),
/// heard at `listener`, its blades thin.
fn climbing(alpha: f64, beta: f64, listener: [f64; 3]) -> (Aircraft, Inputs) {
    let (_, mut ac) = pc21();
    for st in ac.propeller.as_mut().unwrap().stations.iter_mut() {
        st.thickness = 0.0;
    }
    let v = 85.0;
    let velocity = [v * alpha.cos() * beta.cos(), v * beta.sin(), v * alpha.sin() * beta.cos()];
    let s = Inputs {
        velocity,
        inflow: [-velocity[0], -velocity[1], -velocity[2]],
        induced: 8.0,
        listener,
        ..inputs(1995.0, 9_000.0, 0.0)
    };
    (ac, s)
}

/// The tones of a propeller in inflow at an angle, against a direct
/// transcription of RP-1258 eq. (26) for a fixed distortion (loading
/// harmonics k = -1 and 1, modes n = mB - k, wave numbers eqs. 32–33, the
/// effective radius 0.8), with the loading harmonics the model's
/// quasi-steady answer to the inflow gives (written out again here):
/// what the model adds to the steady tones is that formula.
#[test]
fn the_distortion_tones_are_hansons_eq_26() {
    for listener in [[-12.8, 0.0, -4.1], [0.0, 20.0, 3.0], [15.0, -6.0, 2.0], [-3.6, 0.3, -0.9]] {
        let (ac, s) = climbing(0.09, 0.05, listener);
        // What the inflow across the disc adds: the voices with it, less
        // those with only its part along the shaft.
        let v = voices(&ac, &s);
        let along = voices(&ac, &Inputs { inflow: [s.inflow[0], 0.0, 0.0], ..s });
        let p = ac.propeller.unwrap();
        let (b, r, c, rho) = (5.0f64, p.radius, s.speed_of_sound, s.density);
        let d = 2.0 * r;
        let omega = s.shaft_speed;
        let (mt, mx) = (omega * r / c, s.velocity[0] / c);
        let ze = 0.8;
        let mr = (mx * mx + ze * ze * mt * mt).sqrt();
        let chord = {
            let st = &p.stations[..p.count];
            let i = st.iter().position(|q| q.z >= ze).unwrap();
            let t = (ze - st[i - 1].z) / (st[i].z - st[i - 1].z);
            st[i - 1].chord + t * (st[i].chord - st[i - 1].chord)
        };
        let bd = chord / d;
        let span = 1.0 - p.stations[0].z;
        // The listener's retarded angle (eq. 12) and sideline distance.
        let dist = (listener[0].powi(2) + listener[1].powi(2) + listener[2].powi(2)).sqrt();
        let y = (listener[1].powi(2) + listener[2].powi(2)).sqrt();
        let (c1, s1) = (listener[0] / dist, y / dist);
        let cos = c1 * (1.0 - mx * mx * s1 * s1).sqrt() + mx * s1 * s1;
        let sin = (1.0 - cos * cos).sqrt();
        let dop = 1.0 - mx * cos;
        // Azimuths from the body's up, clockwise seen from behind
        // (direction 1): up is -z, a quarter turn on is +y.
        let phi = listener[1].atan2(-listener[2]);
        let across = [s.inflow[1], s.inflow[2]];
        let psi = across[0].atan2(-across[1]);
        let vc = across[0].hypot(across[1]);
        // The loading: steady C_L S from the thrust, and the once-a-turn part.
        let cl_s = s.thrust / (b * 0.5 * rho * c * c * mr * ze * mt * chord * r);
        let section = ze * omega * r;
        let axial = -s.inflow[0] + s.induced;
        let w = section.hypot(axial);
        let u = vc * (1.0 + (p.nacelle / (ze * r)).powi(2));
        let sears = (1.0 + std::f64::consts::TAU * omega * chord / (2.0 * w)).powf(-0.5);
        let a = sears * u * (2.0 * section * cl_s / span + p.lift_slope * axial) / (c * c * mr * mr) * span;
        for m in 1..=4 {
            let mb = m as f64 * b;
            let x = mb * ze * mt * sin / dop;
            let mut total = C(0.0, 0.0);
            for k in [-1i32, 1] {
                let kf = k as f64;
                let n = mb - kf;
                let kx = 2.0 * mt / mr * (mb / dop - kf) * bd;
                let ky = -2.0 / (ze * mr) * (mb * (mr * mr * cos - mx) / dop + kf * mx) * bd;
                let psi_l = if kx == 0.0 { 1.0 } else { 2.0 / kx * (kx / 2.0).sin() };
                let clk = match k {
                    1 => C(0.0, 0.5 * a).mul(C::exp_i(psi)),
                    _ => C(0.0, -0.5 * a).mul(C::exp_i(-psi)),
                };
                let jn = sound::bessel::j(n as u32, x);
                // -i rho c^2 B sin(theta) / (8 pi (y/D) (1 - M cos)), doubled;
                // the modes' phases relative to the steady one's.
                let factor = 2.0 * rho * c * c * b * sin / (8.0 * std::f64::consts::PI * (y / d) * dop);
                let term = C(0.0, -factor * mr * mr * jn * ky * 0.5 * psi_l).mul(clk).mul(C::exp_i(-kf * (phi - std::f64::consts::FRAC_PI_2)));
                total = total.add(term);
            }
            let want = total.0.hypot(total.1);
            let (with, without) = (v.harmonics[m - 1], along.harmonics[m - 1]);
            let got = (with.cos - without.cos).hypot(with.sin - without.sin);
            // To a part in a million, or to the rounding of the tones it is
            // the difference of.
            assert!((got - want).abs() < 1e-6 * want + 1e-15, "harmonic {m} at {listener:?}: {got} Pa, eq. (26) {want}");
        }
    }
}

fn harmonic_db(alpha: f64, beta: f64, listener: [f64; 3], m: usize, distorted: bool) -> f64 {
    let (ac, mut s) = climbing(alpha, beta, listener);
    if !distorted {
        s.inflow = [-85.0, 0.0, 0.0];
        s.velocity = [85.0, 0.0, 0.0];
    }
    spl(voices(&ac, &s).harmonics[m - 1].amplitude() / std::f64::consts::SQRT_2)
}

/// Inflow at an angle adds to the tones behind the disc: from the chase
/// camera's place the first harmonic rises over the steady tone; in the
/// plane of the disc, where the steady tone is strong, it changes by
/// little; and behind it follows the attitude.
#[test]
fn the_drone_behind_the_disc() {
    let places = [("ahead", [20.0, 0.0, -5.0]), ("in the plane", [0.0, 20.0, 0.0]), ("behind", [-12.8, 0.0, -4.1])];
    for (name, at) in places {
        let (steady, angled) = (harmonic_db(0.0, 0.0, at, 1, false), harmonic_db(0.1, 0.06, at, 1, true));
        println!("{name}: the first harmonic {steady:.1} dB steady, {angled:.1} dB at 6 degrees of attack and 3.4 of sideslip");
        match name {
            "behind" => assert!(angled - steady > 3.0),
            "in the plane" => assert!((angled - steady).abs() < 6.0),
            _ => {}
        }
    }
    let behind = [-12.8, 0.0, -4.1];
    let (low, high) = (harmonic_db(0.04, 0.0, behind, 1, true), harmonic_db(0.14, 0.0, behind, 1, true));
    println!("behind, 2 and 8 degrees of attack: {low:.1} and {high:.1} dB");
    // The cowling's front, radiating its near field outside (`voices`),
    // adds a steady part there that the attitude does not change.
    assert!(high > low + 2.0);
}

/// A propeller turning the other way in the mirror image of the flow,
/// heard from the mirror image of a place, sounds the same.
#[test]
fn the_other_way_round_is_the_mirror_image() {
    let (ac, s) = climbing(0.08, 0.05, [-10.0, 3.0, -4.0]);
    let mut other = ac;
    other.propeller.as_mut().unwrap().direction = -1.0;
    let mirror = |v: [f64; 3]| [v[0], -v[1], v[2]];
    let t = Inputs { velocity: mirror(s.velocity), inflow: mirror(s.inflow), listener: mirror(s.listener), ..s };
    let (a, b) = (voices(&ac, &s), voices(&other, &t));
    for m in 0..6 {
        let (x, y) = (a.harmonics[m].amplitude(), b.harmonics[m].amplitude());
        assert!((x / y - 1.0).abs() < 1e-9, "harmonic {}: {x} and {y}", m + 1);
    }
}

/// The pilot's eye from the centre of gravity, body axes, from the
/// PC-21's model: app/src/scene.rs's placing.
fn pilot_eye(ac: &sim::Aircraft) -> glam::DVec3 {
    let glb = std::fs::read(std::env::var("PC21_MODEL").expect("PC21_MODEL")).unwrap();
    let model = model::load(&glb).unwrap();
    let a = &model.aircraft;
    let cg = a.reference_cg + glam::Vec3::new(ac.cg.y as f32, -ac.cg.z as f32, -ac.cg.x as f32);
    let to_body = glam::DQuat::from_mat3(&glam::DMat3::from_cols(glam::DVec3::Y, glam::DVec3::NEG_Z, glam::DVec3::NEG_X));
    to_body * (a.pilot_eye - cg).as_dvec3()
}

/// The cockpit's level, dB(A), and the blade-passing tone over the
/// rest of its third octave there, dB, in a steady flight the flight
/// model trims to.
fn cockpit(ac: &sim::Aircraft, heard: &Aircraft, problem: flightlab::trim::Problem) -> (f64, f64, sound::Voices) {
    flightlab::Day::STANDARD.earth(|earth| {
        let t = flightlab::trim::trim(ac, earth, &problem);
        assert!(t.converged);
        let eye = t.state.pos + t.state.att * pilot_eye(ac);
        let s = session::sound::inputs(ac, earth, &t.state, eye, true);
        let v = sound::mixed(heard, &s);
        let samples = render_voices(&v);
        let p = power(&samples);
        let f = v.blade_passing;
        let bin = |f: f64| f * N as f64 / RATE;
        let k = bin(f).round() as usize;
        let tone: f64 = p[k - 3..=k + 3].iter().sum();
        let (lo, hi) = (bin(f * 2f64.powf(-1.0 / 6.0)).floor() as usize, bin(f * 2f64.powf(1.0 / 6.0)).ceil() as usize);
        let band: f64 = p[lo..=hi].iter().sum();
        let rest = (band - tone).max(1e-30) * (hi - lo + 1) as f64 / (hi - lo + 1 - 7) as f64;
        (level_a(&v), 10.0 * (tone / rest).log10(), v)
    })
}

/// The cockpit against published levels. The USAF's survey of cockpit
/// noise found mean A-weighted levels in single-turboprop aircraft of
/// 90.5 dB in low cruise and 99.7 dB on take-off (Gasaway, "Noise levels
/// in aircraft during takeoff, climb and cruise", USAF report, 1976,
/// DTIC ADA023407, as its abstract gives them). In recordings from the
/// PC-21's own cockpit in flight the blade-passing tone stands 5 to 11 dB
/// over the rest of its third octave, 7.4 dB on average (8T_5iff_ako at 20
/// and 100 s, N9LNpX_ibdg at 20 and 120 s, Vuerma_zIHQ at 5 s: YouTube).
/// (The untreated cabin of a twin, its propellers beside it, has 25 dB:
/// NASA CR-178389, Fig. 14.) The two estimates of the cockpit's
/// paths in flight.toml, the structure's transfer of the forward
/// fuselage's pressure and the factor on the canopy's broadband, are
/// fitted to those in a low cruise at 1,500 m and 100 m/s: the test
/// prints the two that meet them and holds the table's to them within a
/// decibel. The take-off, the climb at full power at 65 m/s, is the
/// check: printed and held to within 6 dB.
#[test]
fn the_cockpit_against_published_levels() {
    const TONE: f64 = 7.4;
    let (ac, heard) = pc21();
    let cruise = flightlab::trim::Problem::level(1500.0, 100.0);
    let (level, tone, v) = cockpit(&ac, &heard, cruise);
    // The parts, each alone, at the table's factors.
    let f = v.blade_passing;
    let band = |b: &sound::model::Band| {
        // The wall band's mean square in the tone's third octave: its
        // filter's shape integrated there.
        let (lo, hi) = (f * 2f64.powf(-1.0 / 6.0), f * 2f64.powf(1.0 / 6.0));
        let shape = |x: f64| 1.0 / (1.0 + (x / b.high).powi(2)) / (1.0 + (x / b.end).powi(2));
        let total: f64 = (0..2000).map(|k| shape(k as f64 * 10.0) * 10.0).sum();
        let within: f64 = (0..200).map(|k| shape(lo + (hi - lo) * (k as f64 + 0.5) / 200.0) * (hi - lo) / 200.0).sum();
        b.rms * b.rms * within / total
    };
    let wall_in_band = band(&v.bands[WALL]);
    let structure_tone = v.structure[0].amplitude().powi(2) / 2.0;
    let only = |keep_structure: bool, keep_wall: bool| {
        let mut w = v;
        if !keep_structure {
            w.structure = Default::default();
        }
        if !keep_wall {
            w.bands[WALL].rms = 0.0;
        }
        10f64.powf(level_a(&w) / 10.0) * 4e-10
    };
    let (neither, with_structure, with_wall) = (only(false, false), only(true, false), only(false, true));
    let (a_structure, a_wall) = (with_structure - neither, with_wall - neither);
    // Scale the structure by s^2 and the wall by w^2 so that the tone is
    // `TONE` over the wall's band and the whole is 90.5 dB(A).
    let ratio = 10f64.powf(TONE / 10.0);
    let target = 10f64.powf(9.05) * 4e-10 - neither;
    // s^2 T = ratio w^2 W; s^2 A_s + w^2 A_w = target.
    let w2 = target / (ratio * wall_in_band / structure_tone * a_structure + a_wall);
    let s2 = ratio * w2 * wall_in_band / structure_tone;
    println!(
        "low cruise: {level:.1} dB(A) in the cockpit, the blade-passing tone {tone:+.1} dB over its third octave; \
         fitted: structure_transfer = {:.5}, wall_transfer = {:.4}",
        heard.cabin.transfer * s2.sqrt(),
        heard.cabin.wall * w2.sqrt()
    );
    // The ladder: the structure's harmonics in the cockpit, against the
    // first's.
    let ladder: Vec<String> = v.structure.iter().take(6).map(|t| format!("{:+.0}", 20.0 * (t.amplitude() / v.structure[0].amplitude()).log10())).collect();
    println!("low cruise: the drone's harmonics 1 to 6 against the first, dB: {}", ladder.join(" "));
    let climb = flightlab::trim::Problem::at_throttle(300.0, 65.0, 1.0);
    let (takeoff, tone_takeoff, _) = cockpit(&ac, &heard, climb);
    println!("take-off climb: {takeoff:.1} dB(A), the tone {tone_takeoff:+.1} dB; the survey's 99.7");
    assert!((level - 90.5).abs() < 1.0, "low cruise {level:.1} dB(A)");
    assert!((tone - TONE).abs() < 3.0, "low cruise: the tone {tone:+.1} dB");
    assert!((takeoff - 99.7).abs() < 6.0, "take-off {takeoff:.1} dB(A)");
}

/// What working out the voices costs, natively, in this test's build:
/// printed, for the README.
#[test]
fn what_the_voices_cost() {
    let (_, ac) = pc21();
    let s = Inputs { inside: true, listener: [-3.6, 0.0, -0.9], velocity: [100.0, 0.0, 0.0], inflow: [-100.0, 0.0, 3.0], ..inputs(1995.0, 6_000.0, 2_500.0) };
    let started = std::time::Instant::now();
    let n = 200;
    let mut sink = 0.0;
    for i in 0..n {
        sink += voices(&ac, &Inputs { shaft_speed: s.shaft_speed * (1.0 + 1e-6 * i as f64), ..s }).harmonics[0].cos;
    }
    let each = started.elapsed().as_secs_f64() / n as f64;
    let p = ac.propeller.unwrap();
    let started = std::time::Instant::now();
    for _ in 0..n {
        sink += sound::model::loading_tones(&p, &s, &sound::near::sources(p.stations[0].z))[0].0;
    }
    let near = started.elapsed().as_secs_f64() / n as f64;
    let started = std::time::Instant::now();
    for i in 0..n * 300 {
        sink += sound::bessel::j(40, 30.0 + 1e-6 * i as f64);
    }
    let bessel = started.elapsed().as_secs_f64() / n as f64;
    let started = std::time::Instant::now();
    for i in 0..n * 16 {
        sink += sound::scatter::cylinder(0.9 + 1e-6 * i as f64);
    }
    let scatter = started.elapsed().as_secs_f64() / n as f64;
    println!("of which the near field at one place {:.3} ms; 300 Bessel functions {:.3} ms; 16 cylinders {:.3} ms", near * 1e3, bessel * 1e3, scatter * 1e3);
    let over = |height: f64| sound::ground::Below { up: [0.0, 0.0, -1.0], height, resistivity: 2e5 }.echo([0.0; 3], [0.0, 20.0, 5.0], [0.3, 0.0, 0.0], 340.0);
    let mut synth = Synth::new(RATE);
    let v = voices(&ac, &s);
    let mut out = vec![0.0f32; RATE as usize];
    let started = std::time::Instant::now();
    synth.render(&v, &mut out);
    let render = started.elapsed().as_secs_f64();
    let on = sound::Voices { ground: over_ground(sound::ground::GRASS, 10.0, 20.0, 5.0).ground, ..v };
    let started = std::time::Instant::now();
    synth.render(&on, &mut out);
    let returned = started.elapsed().as_secs_f64();
    let started = std::time::Instant::now();
    for i in 0..n {
        sink += over(10.0 + 1e-3 * i as f64).gains[0];
    }
    let echo = started.elapsed().as_secs_f64() / n as f64;
    println!("the ground's return: {:.3} ms an instant, rendering {:.1} ms a second more", echo * 1e3, (returned - render) * 1e3);
    println!("the voices: {:.3} ms each, {:.1} ms a second at 60 a second; rendering: {:.1} ms a second ({sink:.1e})", each * 1e3, each * 60e3, render * 1e3);
}

/// The 172S flying over the Chapter 10 microphone, as the PC-12 above:
/// certificated at 78.2 dB(A) on take-off (UK CAA noise data sheet
/// UK.TC.A.00061, IO-360-L2A, McCauley 1A170E/JHA7660). Its take-off
/// power 134 kW at 2,700 rev/min, its climb at 38 m/s, its height over
/// the microphone (about 210 m, from its 50 ft point near 500 m and a
/// gradient near 10 %) and its thrust (75 % of the power over the speed)
/// estimates. Printed with and without its exhaust, which is an estimate
/// (`sound::exhaust::Piston`); held within 6 dB.
#[test]
fn the_172s_take_off_level() {
    let text = std::fs::read_to_string(std::env::var("C172").unwrap()).unwrap();
    let sim_ac = sim::Aircraft::from_json(&text).unwrap();
    let ac = session::sound::aircraft(&sim_ac, &session::sound::table(&text).unwrap().unwrap());
    let (rpm, power, speed, height) = (2700.0, 134_000.0, 38.0, 210.0);
    let omega = rpm * std::f64::consts::TAU / 60.0;
    let base = Inputs {
        shaft_speed: omega,
        thrust: 0.75 * power / speed,
        torque: power / omega,
        velocity: [speed, 0.0, 0.0],
        inflow: [-speed, 0.0, 0.0],
        ..inputs(rpm, 0.0, 0.0)
    };
    let loudest = |ac: &Aircraft| {
        (-200..=400)
            .map(|k| level_a(&voices(ac, &Inputs { listener: [-(k as f64) * height / 100.0, 0.0, height], ..base })))
            .fold(f64::MIN, f64::max)
            + 3.0
    };
    let (with, without) = (loudest(&ac), loudest(&Aircraft { exhaust: None, ..ac }));
    println!("the 172S's take-off level by the model: {with:.1} dB(A), {without:.1} without its exhaust; certificated 78.2");
    assert!((with - 78.2).abs() < 6.0, "{with:.1} dB(A)");
}


/// The ground observer hears the aircraft pass, as the page plays it: each
/// shot of low and high passes at its closest over the chase camera's level
/// and short of the limiter, and going after it; and the propeller's tone lower after the
/// pass than before by the ratio a listener standing still hears,
/// (c - V cos) / (c + V cos), where the sound left from.
#[test]
fn the_ground_observer_hears_the_pass() {
    use session::flight::{Camera, Flight, tick};
    const FRAME: usize = 800;
    for (name, speed, height) in [("PC21", 105.0, 130.0), ("PC21", 105.0, 1500.0), ("C172", 50.0, 130.0), ("F4U", 120.0, 300.0), ("F4U", 120.0, 30.0)] {
        let text = std::fs::read_to_string(std::env::var(name).unwrap()).unwrap();
        let ac = sim::Aircraft::from_json(&text).unwrap();
        let heard = session::sound::aircraft(&ac, &session::sound::table(&text).unwrap().unwrap());
        flightlab::Day::STANDARD.earth(|earth| {
            let trimmed = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::level(height, speed));
            assert!(trimmed.converged);
            let at = sim::geodesy::from_ecef(trimmed.state.pos);
            let mut flight = Flight {
                state: trimmed.state,
                controls: trimmed.controls,
                camera: Camera::Observer,
                carried: true,
                ..Flight::parked(&ac, earth, at.lat, at.lon, 0.0)
            };
            let (keys, pads) = (input::Keys::new(), input::Tracking::default());
            let hands = input::Inputs::new(&keys, &pads);
            // The chase camera, one and a half spans behind.
            let play = |frames: &[(Inputs, f64)]| {
                let (mut synth, mut volume) = (Synth::new(RATE), Volume::new(RATE));
                let mut out = vec![0.0f32; frames.len() * FRAME];
                for ((s, gain), block) in frames.iter().zip(out.chunks_mut(FRAME)) {
                    synth.render(&mixed(&heard, s), block);
                    volume.apply(block, *gain);
                }
                out
            };
            let behind = flight.state.pos + flight.state.att * glam::DVec3::new(-1.5 * ac.wing_span, 0.0, -0.3 * ac.wing_span);
            let chase = Flight { camera: Camera::Chase, ..flight };
            let chase = db(rms(&play(&[session::sound::at_camera(&ac, earth, &chase, behind, &|_, _| sound::ground::GRASS); 60])[24_000..]));

            flight = tick(&ac, earth, &flight, &hands, 1.0 / 60.0);
            for _ in 0..3 {
                let shot = flight.observer.unwrap().shot;
                let mut frames = Vec::new();
                while flight.observer.unwrap().shot == shot {
                    let (eye, _, _) = flight.observer.unwrap().view(earth, flight.state.pos);
                    frames.push(session::sound::at_camera(&ac, earth, &flight, eye, &|_, _| sound::ground::GRASS));
                    flight = tick(&ac, earth, &flight, &hands, 1.0 / 60.0);
                    assert!(frames.len() < 3000, "{shot:?}: no cut");
                }
                let out = play(&frames);
                let levels: Vec<f64> = out.chunks(6 * FRAME).map(|c| db(rms(c))).collect();
                let peak = levels[1..].iter().copied().fold(f64::MIN, f64::max);
                let most = out.iter().fold(0.0f32, |a, x| a.max(x.abs()));
                let tone = |(s, _): &(Inputs, f64)| mixed(&heard, s).blade_passing;
                let (first, last) = (tone(&frames[0]), tone(frames.last().unwrap()));
                println!(
                    "{name} at {height} m, {shot:?}: starts {:.1}, peaks {peak:.1}, ends {:.1} dBFS (sample peak {most:.2}); chase {chase:.1}; the tone {first:.1} to {last:.1} Hz",
                    levels[1], levels[levels.len() - 2]
                );
                assert!(peak > chase + 3.0 && peak < chase + 30.0, "{name} {shot:?}: {peak:.1} dBFS, the chase camera {chase:.1}");
                assert!(most < 0.9, "{name} {shot:?}: limited, {most:.2}");
                assert!(levels[levels.len() - 2] < peak - 1.0, "{name} {shot:?}: it does not go");
                // The tone, from where the sound left: |d + V r / c| = r.
                let ratio = |(s, _): &(Inputs, f64)| {
                    let (d, v) = (glam::DVec3::from(s.listener), glam::DVec3::from(s.velocity));
                    let mut r = d.length();
                    for _ in 0..100 {
                        r = (d + v * r / s.speed_of_sound).length();
                    }
                    let n = (d + v * r / s.speed_of_sound) / r;
                    1.0 / (1.0 - v.dot(n) / s.speed_of_sound)
                };
                let want = ratio(frames.last().unwrap()) / ratio(&frames[0]);
                assert!(want < 0.95 && (last / first / want - 1.0).abs() < 0.01, "{name} {shot:?}: the tone falls to {:.3}, not {want:.3}", last / first);
            }
        });
    }
}

/// Every aircraft can be heard with the output set for the loudest, the F4U:
/// as the game plays them they are about as loud at full power, no more than
/// 8 dB weaker than it at idle and in cruise, and short of the limiter. The
/// jet is the exception, outside in cruise: its noise falls by 31 dB from
/// full power with the afterburner, and it has one level for both.
#[test]
fn no_aircraft_is_lost_beside_another() {
    // The climb's and the cruise's speeds, m/s.
    let levels = [("F4U", 70.0, 110.0), ("PC21", 85.0, 120.0), ("C172", 38.0, 50.0), ("PA28", 40.0, 53.0), ("SR22", 52.0, 80.0), ("T38A", 200.0, 200.0), ("B738", 110.0, 130.0), ("CRJ7", 100.0, 130.0), ("R22", 27.0, 43.0), ("BF109", 70.0, 110.0)].map(|(name, climb, cruise)| {
        let text = std::fs::read_to_string(std::env::var(name).unwrap()).unwrap();
        let ac = sim::Aircraft::from_json(&text).unwrap();
        let table = session::sound::table(&text).unwrap().unwrap();
        let heard = session::sound::aircraft(&ac, &table);
        flightlab::Day::STANDARD.earth(|earth| {
            let trimmed = |p| {
                let t = flightlab::trim::trim(&ac, earth, &p);
                assert!(t.converged, "{name}");
                (t.state, t.controls)
            };
            let site = flightlab::site();
            let brake = sim::Controls { brake: 1.0, ..Default::default() };
            let rest = (sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &brake), brake);
            let states = if ac.helicopter.is_some() {
                let steady = |height, speed, climb| flightlab::hover::power(&ac, earth, height, speed, climb).map(|(_, s, c)| (s, c)).expect(name);
                [rest, steady(300.0, climb, 5.0), steady(1000.0, cruise, 0.0)]
            } else {
                [rest, trimmed(flightlab::trim::Problem::at_throttle(300.0, climb, 1.0)), trimmed(flightlab::trim::Problem::level(1000.0, cruise))]
            };
            states.map(|(s, c)| {
                [false, true].map(|inside| {
                    let span = ac.wing_span;
                    let at = match (name, inside) {
                        // A jet is long for its span, and its pilot is far ahead.
                        ("T38A", true) => T38_EYE,
                        ("T38A", false) => T38_CHASE,
                        ("B738", true) => B738_EYE,
                        ("B738", false) => B738_CHASE,
                        ("CRJ7", true) => CRJ7_EYE,
                        ("CRJ7", false) => CRJ7_CHASE,
                        ("R22", true) => glam::DVec3::new(0.56, 0.27, -0.17),
                        (_, true) => glam::DVec3::new(-0.3, -0.2, -0.8),
                        (_, false) => glam::DVec3::new(-1.5 * span, 0.0, -0.5 * span),
                    };
                    let v = mixed(&heard, &session::sound::flown(&ac, earth, &s, &c, s.pos + s.att * at, inside));
                    let gain = table.gains()[inside as usize];
                    let mut out = render_voices(&v);
                    Volume::new(RATE).apply(&mut out, gain);
                    let most = out.iter().fold(0.0f32, |a, x| a.max(x.abs()));
                    let level = level_a(&v) + db(gain);
                    println!("{name} inside {inside}: {level:.0} dB(A) as played, {:.1} dBFS, peak {most:.2}", db(rms(&out[24_000..])));
                    assert!(most < 0.7, "{name} inside {inside}: limited, {most:.2}");
                    level
                })
            })
        })
    });
    for (n, other) in levels.iter().enumerate().skip(1) {
        for place in 0..2 {
            assert!((other[1][place] - levels[0][1][place]).abs() < 3.0, "full power: {levels:.0?}");
            let weaker = |state| if (n, state, place) == (5, 2, 0) { 24.0 } else { 8.0 };
            assert!((0..3).all(|state| other[state][place] > levels[0][state][place] - weaker(state)), "{levels:.0?}");
        }
    }
}

/// White noise from the hub, `height` m over a ground, to a listener `distance` m
/// off along it and `ear` m over it.
fn over_ground(resistivity: f64, height: f64, distance: f64, ear: f64) -> sound::Voices {
    let ground = sound::ground::Below { up: [0.0, 0.0, -1.0], height, resistivity };
    let s = Inputs { listener: [0.0, distance, height - ear], ground, ..inputs(0.0, 0.0, 0.0) };
    let mut v = sound::Voices { ground: sound::mixed(&Aircraft { propeller: None, exhaust: None, compressor: None, ..pc21().1 }, &s).ground, ..Default::default() };
    v.bands[VORTEX] = sound::model::Band { low: 0.0, high: 20_000.0, end: 0.0, rms: 1.0 };
    v
}

/// What the ground adds to each bin of a noise, as a ratio of powers over
/// `half` bins to each side.
fn added(v: &sound::Voices, half: usize) -> Vec<f64> {
    let [with, without] = [*v, sound::Voices { ground: Default::default(), ..*v }].map(|v| sound::spectrum::power(&render_voices(&v)));
    let near = |p: &[f64], i: usize| p[i.saturating_sub(half)..(i + half + 1).min(p.len())].iter().sum::<f64>();
    (0..with.len()).map(|i| near(&with, i) / near(&without, i)).collect()
}

/// Water, an almost perfect mirror: the sound and its image cancel where their
/// ways differ by an odd number of half waves, f = (2 n + 1) c / 2 (r' - r),
/// and add where they differ by whole ones.
#[test]
fn a_hard_ground_makes_the_dips_of_the_mirror_image() {
    for (height, distance, ear) in [(3.0, 20.0, 1.7), (10.0, 60.0, 1.7), (12.0, 25.0, 6.0), (2.0, 15.0, 5.0)] {
        let added = added(&over_ground(sound::ground::WATER, height, distance, ear), 8);
        let more = f64::hypot(distance, height + ear) - f64::hypot(distance, height - ear);
        for n in 0..3 {
            let dip = (n as f64 + 0.5) * 340.294 / more;
            // Not below the hearing, nor where water is no longer hard.
            if !(50.0..4000.0).contains(&dip) {
                continue;
            }
            let about = bin(dip * (1.0 - 0.4 / (n as f64 + 0.5)))..bin(dip * (1.0 + 0.4 / (n as f64 + 0.5)));
            let lowest = about.min_by(|a, b| added[*a].total_cmp(&added[*b])).unwrap();
            let (found, top) = (lowest as f64 * RATE / N as f64, added[bin(2.0 * dip * (n as f64 + 1.0) / (2.0 * n as f64 + 1.0))]);
            println!("{height} m high, {distance} m off, ear at {ear} m: a dip at {found:.0} Hz of {:.1} dB, by the image at {dip:.0}; {:.1} dB above it", db(added[lowest]) / 2.0, db(top) / 2.0);
            assert!((found / dip - 1.0).abs() < 0.03, "{found} Hz, not {dip}");
            assert!(added[lowest] < 0.15 && top > 2.0);
        }
    }
}

/// The independent reference for grass: ISO 9613-2 (1996), table 3, for a porous
/// ground, whose octave levels come from measurements in a light wind to the listener.
/// It is a mean over places and weathers, with neither the lobes of one way nor its
/// dips: the octave that loses most is its, and each is within 7 dB.
#[test]
fn grass_takes_the_octaves_that_iso_9613_says() {
    let (height, ear) = (3.0f64, 1.7f64);
    for d in [50.0f64, 100.0] {
        let added = added(&over_ground(sound::ground::GRASS, height, d, ear), 0);
        let mut lost = Vec::new();
        let end = |h: f64| {
            let near = 1.0 - (-d / 50.0).exp();
            let a = 1.5 + 3.0 * (-0.12 * (h - 5.0).powi(2)).exp() * near + 5.7 * (-0.09 * h * h).exp() * (1.0 - (-2.8e-6 * d * d).exp());
            let of = |k: f64, q: f64| 1.5 + k * (-q * h * h).exp() * near;
            [0.0, a, of(8.6, 0.09), of(14.0, 0.46), of(5.0, 0.9), 1.5].map(|x| x - 1.5)
        };
        for (i, f) in [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0f64].into_iter().enumerate() {
            let octave = &added[bin(f / 2f64.sqrt())..bin(f * 2f64.sqrt())];
            let got = -db(octave.iter().sum::<f64>() / octave.len() as f64) / 2.0;
            let want = end(height)[i] + end(ear)[i];
            println!("grass, {d} m: {f} Hz loses {got:.1} dB, by ISO 9613-2 {want:.1}");
            assert!((got - want).abs() < 7.0, "{d} m, {f} Hz: {got:.1} dB, not {want:.1}");
            lost.push(got);
        }
        let most = (0..lost.len()).max_by(|a, b| lost[*a].total_cmp(&lost[*b])).unwrap();
        assert!((2..=3).contains(&most), "{lost:.1?}");
    }
}

/// The return comes by the shortest way off the ground, wherever on the earth and
/// whatever its slope: against a search of the ground for that way, which knows
/// of no mirror. And from where a moving aircraft was, as heard.
#[test]
fn the_return_comes_by_the_shortest_way() {
    use session::flight::{Camera, Flight};
    use sim::geodesy::{self, Geodetic};
    let (ac, heard) = pc21();
    // Latitude, longitude, the ground's height and its rise north and east.
    for (lat, lon, base, north, east) in [(37.4, -122.1, -30.0, 0.0, 0.0), (29.7, 91.1, 3600.0, 0.15, -0.1), (-17.7, 179.9999, 60.0, -0.05, 0.2), (-77.9, 166.7, 5.0, 0.02, 0.03)] {
        let site = Geodetic::from_degrees(lat, lon, 0.0);
        let ground = move |a: f64, o: f64| {
            let o = (o - site.lon + 3.0 * std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            base + (a - site.lat) * geodesy::meridian_radius(site.lat) * north + o * geodesy::normal_radius(site.lat) * site.lat.cos() * east
        };
        let earth = sim::Earth { ground: &ground, ..sim::Earth::SMOOTH };
        let place = |n: f64, e: f64, up: Option<f64>| {
            let on = geodesy::local(geodesy::to_ecef(site)).offset(glam::DVec3::new(n, e, 0.0));
            geodesy::to_ecef(Geodetic { height: ground(on.lat, on.lon) + up.unwrap_or(0.0), ..on })
        };
        for (aircraft, camera) in [([0.0, 0.0, 12.0], [-15.0, 3.0, 9.0]), ([0.0, 0.0, 60.0], [400.0, 250.0, 1.7]), ([0.0, 0.0, 700.0], [2500.0, -900.0, 1.7])] {
            let at = |[n, e, up]: [f64; 3]| place(n, e, Some(up));
            let flight = Flight { camera: Camera::Chase, ..Flight::parked(&ac, &earth, site.lat, site.lon, 0.0) };
            let state = sim::State { pos: at(aircraft), vel: glam::DVec3::ZERO, ..flight.state };
            let (hub, eye) = (state.pos + state.att * ac.rotor.hub, at(camera));
            let (s, _) = session::sound::at_camera(&ac, &earth, &Flight { state, ..flight }, eye, &|_, _| sound::ground::PAVED);
            let echo = mixed(&heard, &s).ground;
            // Nearer by thirds, from all about the two.
            let (mut n, mut e, mut step) = (camera[0] / 2.0, camera[1] / 2.0, 3000.0f64);
            let long = |n: f64, e: f64| { let p = place(n, e, None); p.distance(hub) + p.distance(eye) };
            while step > 0.01 {
                let best = (-3..=3).flat_map(|i| (-3..=3).map(move |j| (i, j))).map(|(i, j)| (n + i as f64 * step / 3.0, e + j as f64 * step / 3.0)).min_by(|a, b| long(a.0, a.1).total_cmp(&long(b.0, b.1))).unwrap();
                (n, e) = best;
                step /= 1.5;
            }
            let want = (long(n, e) - hub.distance(eye)) / s.speed_of_sound;
            println!("{lat}, {lon}, {:?} m from {:?} m: {:.3} ms later, by the search {:.3}", camera, aircraft, echo.delay * 1e3, want * 1e3);
            assert!((echo.delay - want).abs() < 0.02e-3 + 0.01 * want, "{} ms, not {}", echo.delay * 1e3, want * 1e3);
        }
    }
    // Going up at Mach 0.5 past a listener on the ground, 100 m off: the times of
    // arrival, step by step.
    let (c, mach, height, off, ear) = (340.294, [0.4, 0.0, -0.3], 80.0, 100.0, 2.0);
    let ground = sound::ground::Below { up: [0.0, 0.0, -1.0], height, resistivity: sound::ground::PAVED };
    let echo = ground.echo([0.0; 3], [0.0, off, height - ear], mach, c);
    let arrives = |ear: f64| {
        let mut r = 0.0;
        for _ in 0..200 {
            r = (0.4 * r as f64).hypot(off).hypot(height - 0.3 * r - ear);
        }
        r / c
    };
    let want = arrives(-ear) - arrives(ear);
    assert!((echo.delay / want - 1.0).abs() < 1e-6, "{} s, not {want}", echo.delay);
}

/// The camera cuts, its height changes at once, and it goes in and out: the
/// return neither clicks nor bends a tone. High up, inside and without a ground
/// there is none, to the bit; and the blocks' lengths change nothing.
#[test]
fn the_return_comes_and_goes_without_a_click() {
    let at = |resistivity: f64, height: f64, ear: f64| over_ground(resistivity, height, 20.0, ear).ground;
    let mut v = sound::Voices { ground: at(sound::ground::PAVED, 3.0, 2.0), ..Default::default() };
    v.whines[0] = sound::model::Whine { frequency: 500.0, level: 1.0 };
    let (low, high, grass) = (v.ground, at(sound::ground::PAVED, 40.0, 38.0), at(sound::ground::GRASS, 3.0, 2.0));
    let mut synth = Synth::new(RATE);
    let mut block = |ground, seconds: f64| {
        let mut out = vec![0.0f32; (seconds * RATE) as usize];
        out.chunks_mut(128).for_each(|b| synth.render(&sound::Voices { ground, ..v }, b));
        out
    };
    block(low, 0.5);
    let none = sound::ground::Echo::default();
    let mut all = Vec::new();
    for ground in [low, high, low, grass, none, low, high, none, high] {
        all.extend(block(ground, 0.3));
    }
    // A steady tone's bend is its amplitude times (2 pi f / rate)^2: at most
    // twice the direct one's, and a click's is many times that.
    let bend = all.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs() as f64).fold(0.0, f64::max);
    let steady = (std::f64::consts::TAU * 500.0 / RATE).powi(2);
    println!("the sharpest bend is {:.2} of the tone's", bend / steady);
    assert!(bend < 2.1 * steady, "{}", bend / steady);

    let noise = over_ground(sound::ground::GRASS, 20.0, 30.0, 10.0);
    let play = |v: &sound::Voices, block: usize| {
        let mut synth = Synth::new(RATE);
        let mut out = vec![0.0f32; 12_288];
        out.chunks_mut(block).for_each(|b| synth.render(v, b));
        out
    };
    assert!(play(&noise, 128) == play(&noise, 512));
    let bare = sound::Voices { ground: none, ..noise };
    assert!(play(&bare, 128) != play(&noise, 128));
    let far = over_ground(sound::ground::GRASS, 500.0, 15.0, 505.0);
    assert!(far.ground == none && play(&far, 128) == play(&bare, 128));
    let s = Inputs { ground: sound::ground::Below { up: [0.0, 0.0, -1.0], height: 3.0, resistivity: 2e5 }, inside: true, ..inputs(0.0, 0.0, 0.0) };
    assert!(mixed(&pc21().1, &s).ground == none);
    // Weaker with the height, without a step.
    let level = |h: f64| at(sound::ground::WATER, h, h + 5.0).gains.iter().sum::<f64>();
    let levels: Vec<f64> = (2..80).map(|h| level(h as f64)).collect();
    println!("from 2 m up: {levels:.2?}");
    assert!(levels.windows(2).all(|w| w[1] <= w[0] && w[1] > w[0] - 0.1) && *levels.last().unwrap() == 0.0);
}

/// A wreck is heard less and less as it slides and its engines stop, and is
/// silent where it lies.
#[test]
fn a_wreck_that_lies_still_is_silent() {
    for name in ["T38A", "PC21", "C172"] {
        let (ac, sound) = of(name);
        flightlab::Day::STANDARD.earth(|earth| {
            let site = flightlab::site();
            let set = sim::Controls { throttle: 1.0, brake: 1.0, ..Default::default() };
            let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
            let flown = sim::State { vel: s.att * glam::DVec3::new(100.0, 0.0, 0.0), ..s };
            for inside in [false, true] {
                let level = |s: &sim::State| rms(&render(&sound, &session::sound::inputs(&ac, earth, s, s.pos + s.att * glam::DVec3::new(-20.0, 20.0, 0.0), inside)));
                let mut wreck = sim::State { crashed: true, ..flown };
                for _ in 0..(90.0 / sim::DT) as usize {
                    wreck = sim::step(&ac, earth, &wreck, &set, sim::DT);
                }
                assert!(wreck.vel == glam::DVec3::ZERO, "{name} still slides");
                let (before, after) = (level(&flown), level(&wreck));
                assert!(before > 0.01 && after < 1e-4 * before, "{name}, inside {inside}: {before:.3} Pa before, {after:.5} Pa after");
            }
        });
    }
}

/// A change of view, as the page and the native program play it: the
/// recording's level steps down as the pressure steps up, or up as it
/// steps down. No ten milliseconds of it are much louder than the louder
/// of the two views.
#[test]
fn a_change_of_view_does_not_thump() {
    let (ac, sound) = of("T38A");
    let text = std::fs::read_to_string(std::env::var("T38A").unwrap()).unwrap();
    let gains = session::sound::table(&text).unwrap().unwrap().gains();
    flightlab::Day::STANDARD.earth(|earth| {
        let site = flightlab::site();
        let set = sim::Controls { throttle: 1.0, brake: 1.0, ..Default::default() };
        let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
        // The voices and the volume, quiet enough for the limiter to leave alone.
        let view = |at: glam::DVec3, inside: bool, gain: f64| (mixed(&sound, &session::sound::inputs(&ac, earth, &s, s.pos + s.att * at, inside)), 0.02 * gain * gains[inside as usize]);
        let cockpit = view(glam::DVec3::new(3.0, 0.0, -1.0), true, 1.0);
        let chase = view(glam::DVec3::new(-15.0, 0.0, -5.0), false, 1.0);
        let observer = view(glam::DVec3::new(-250.0, 280.0, 0.0), false, 12.0);
        for (name, from, to) in [("cockpit to chase", &cockpit, &chase), ("chase to cockpit", &chase, &cockpit), ("observer to chase", &observer, &chase)] {
            let (mut synth, mut volume) = (Synth::new(RATE), Volume::new(RATE));
            let mut play = |(voices, level): &(sound::Voices, f64), seconds: f64| {
                let mut out = vec![0.0f32; (seconds * RATE) as usize / 128 * 128];
                for block in out.chunks_mut(128) {
                    synth.render(voices, block);
                    volume.apply(block, *level);
                }
                out
            };
            let loudest = |x: &[f32]| x.chunks_exact(480).map(rms).fold(0.0, f64::max);
            let before = loudest(&play(from, 1.0)[24_000..]);
            let change = play(to, 1.0);
            let over = db(loudest(&change[..9_600]) / before.max(loudest(&change[24_000..])));
            println!("{name}: {over:+.1} dB");
            assert!(over < 1.5, "{name}: {over:+.1} dB over the louder view");
        }
    });
}

/// The low hit of a crash is as loud in every aircraft and view, comes once,
/// and the world goes under it.
#[test]
fn the_low_hit_of_a_crash_is_the_same_in_every_aircraft() {
    let mut peaks = vec![];
    for name in ["T38A", "PC21", "C172"] {
        let (ac, sound) = of(name);
        let text = std::fs::read_to_string(std::env::var(name).unwrap()).unwrap();
        let gains = session::sound::table(&text).unwrap().unwrap().gains();
        flightlab::Day::STANDARD.earth(|earth| {
            let site = flightlab::site();
            let set = sim::Controls { throttle: 1.0, ..Default::default() };
            let s = sim::State::at_rest(&ac, earth, site.lat, site.lon, 0.0, &set);
            for inside in [false, true] {
                let gain = gains[inside as usize];
                let plain = session::sound::inputs(&ac, earth, &s, s.pos + s.att * glam::DVec3::new(-20.0, 20.0, 0.0), inside);
                let voices = |knells: f64, hush: f64| mixed(&sound, &Inputs { blasts: sound::Blasts { knells, hush, ..plain.blasts }, ..plain }.at_gain(gain));
                // Each voices for some seconds, by one synthesiser: the last's.
                let play = |all: &[(sound::Voices, f64)]| {
                    let (mut synth, mut volume) = (Synth::new(RATE), Volume::new(RATE));
                    all.iter().fold(vec![], |_, (voices, seconds)| {
                        let mut out = vec![0.0f32; (seconds * RATE) as usize / 128 * 128];
                        for block in out.chunks_mut(128) {
                            synth.render(voices, block);
                            volume.apply(block, 0.02 * gain);
                        }
                        out
                    })
                };
                // The same second of the engine, whole and faded.
                let [before, faded] = [0.0, 0.92].map(|hush| rms(&play(&[(voices(0.0, hush), 2.0)])[48_000..]));
                // The loudest crests of a cockpit just touch the ceiling.
                assert!((db(faded / before) + 21.9).abs() < 0.3, "{name}, inside {inside}: {:.1} dB", db(faded / before));
                // Nor is a bang then heard as if nothing were faded.
                let bang = Inputs { blasts: sound::Blasts { hush: 0.92, bursts: 1.0, burst: sound::Blast { peak: 1e6, time: 0.03 }, ..plain.blasts }, ..plain };
                let loudest = play(&[(voices(0.0, 0.92), 1.0), (mixed(&sound, &bang.at_gain(gain)), 0.5)]).iter().fold(0.0f32, |m, x| m.max(x.abs()));
                // (The high-pass doubles a clipped bang at most.)
                assert!(loudest < 0.02 * 0.2, "{name}, inside {inside}: a bang of {loudest}");
                let hit = play(&[(voices(0.0, 1.0), 1.0), (voices(1.0, 1.0), 4.0)]);
                let peak = hit.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                println!("{name}, inside {inside}: {:.1} dB fainter, the hit {peak:.5}", -db(faded / before));
                assert!(rms(&hit[144_000..]) < 0.03 * peak as f64, "{name}: it does not die away");
                peaks.push(peak);
            }
        });
    }
    let (least, most) = peaks.iter().fold((f32::MAX, 0.0f32), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(least > 0.0 && most / least < 1.1, "{peaks:?}");
}

/// The R22 in steady flight at a height, m, a speed and a climb, m/s, heard
/// from a place beside it.
fn r22(height: f64, speed: f64, climb: f64, at: glam::DVec3, inside: bool) -> (Aircraft, Inputs) {
    let (ac, heard) = of("R22");
    flightlab::Day::STANDARD.earth(|earth| {
        let (_, s, c) = flightlab::hover::power(&ac, earth, height, speed, climb).expect("steady flight");
        (heard, session::sound::flown(&ac, earth, &s, &c, s.pos + s.att * at, inside))
    })
}

/// Its tones are at the blade passings of its two rotors and at the firing of
/// its engine: 2652 rev/min, geared by the published ratios, 5 to the main
/// rotor and 0.78 to the tail rotor (handbook, p. 7-6).
#[test]
fn a_helicopters_tones_are_its_rotors_and_its_engines() {
    let (ac, s) = r22(10.0, 0.0, 0.0, glam::DVec3::new(-10.0, 10.0, 0.0), false);
    let p = power(&render(&ac, &s));
    let engine = 2652.0 / 60.0;
    for (name, f) in [("main", 2.0 * engine / 5.004), ("tail", 2.0 * engine * 1.2816), ("firing", 2.0 * engine)] {
        let around = |f: f64| (bin(f) - 1..=bin(f) + 1).map(|k| p[k]).sum::<f64>();
        let beside = around(f * 0.86).max(around(f * 1.14));
        println!("{name} {f:.1} Hz: {:.1} dB over its sides", 10.0 * (around(f) / beside).log10());
        assert!(around(f) > 10.0 * beside, "{name} at {f:.1} Hz");
    }
}

/// The blades slap in a shallow descent, where they meet the vortices of each
/// other, and not in a climb or in the hover.
#[test]
fn the_blades_slap_in_a_descent() {
    let loud = |speed: f64, climb: f64| {
        let (ac, s) = r22(300.0, speed, climb, glam::DVec3::new(30.0, 0.0, 15.0), false);
        let beat = voices(&ac, &s).rotors[0];
        // The harmonics from 200 Hz on, which make a bang of a thud.
        10.0 * (beat.harmonics[11..].iter().map(|t| t.amplitude().powi(2) / 2.0).sum::<f64>() / 4e-10).log10()
    };
    let [hover, climb, descent] = [loud(0.0, 0.0), loud(30.0, 4.0), loud(30.0, -2.5)];
    println!("above 200 Hz: hover {hover:.0} dB, climb {climb:.0}, descent {descent:.0}");
    assert!(descent > climb + 6.0 && descent > hover + 6.0);
}

/// The horn sounds in the cockpit when the rotor is slow with the collective
/// up, and not with it down.
#[test]
fn the_horn_warns_of_a_slow_rotor() {
    let (ac, heard) = of("R22");
    flightlab::Day::STANDARD.earth(|earth| {
        let (_, mut s, c) = flightlab::hover::power(&ac, earth, 100.0, 0.0, 0.0).expect("a hover");
        let horn = |s: &sim::State, c: &sim::Controls, inside: bool| mixed(&heard, &session::sound::flown(&ac, earth, s, c, s.pos, inside)).horn;
        assert_eq!(horn(&s, &c, true), 0.0);
        s.rotors.speed *= 0.92;
        assert!(horn(&s, &c, true) > 0.1);
        assert_eq!(horn(&s, &c, false), 0.0);
        assert_eq!(horn(&s, &sim::Controls { throttle: 0.0, ..c }, true), 0.0);
    });
}

/// The R22 over a microphone, 150 m below, at 90 % of the speed that it holds
/// with its continuous power: its certified sound exposure level is 77.4 dB(A)
/// (handbook, p. 5-12). The ground under a microphone adds about 3 dB. The
/// sound is fitted to recordings, which have no level: this is its check.
#[test]
fn the_r22s_certified_noise() {
    const KNOT: f64 = 1852.0 / 3600.0;
    let speed = 0.9 * 95.0 * KNOT;
    let (ac, s) = r22(150.0, speed, 0.0, glam::DVec3::ZERO, false);
    let step = 0.25;
    let levels: Vec<f64> = (-60..=60)
        .map(|k| {
            let passed = f64::from(k) * step * speed;
            level_a(&voices(&ac, &Inputs { listener: [-passed, 0.0, 150.0], listener_velocity: s.velocity.map(|v| -v), ..s })) + 3.0
        })
        .collect();
    let exposure = 10.0 * levels.iter().map(|l| 10f64.powf(l / 10.0) * step).sum::<f64>().log10();
    println!("{:.1} dB(A) at most, exposure {exposure:.1}, certified 77.4", levels.iter().cloned().fold(f64::MIN, f64::max));
    assert!((exposure - 77.4).abs() < 5.0);
}
