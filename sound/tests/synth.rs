//! The synthesiser rendered for stated conditions and analysed with a
//! Fourier transform: what it makes is where, and as loud as, the models
//! of `sound::model` say; it changes without clicks; the same voices make
//! the same samples. And the PC-21 at the levels it is heard at, against
//! a published certification level of a comparable aircraft.

use sound::model::{BANDS, VORTEX, WALL, WING};
use sound::spectrum::power;
use sound::{Aircraft, Inputs, Synth, Volume, voices};

const RATE: f64 = 48_000.0;
const N: usize = 1 << 16; // 1.37 s

fn pc21() -> (sim::Aircraft, Aircraft) {
    let path = std::env::var("PC21").expect("PC21: the flight model file");
    let text = std::fs::read_to_string(&path).unwrap();
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let table = session::sound::table(&text).unwrap().expect("the PC-21's [sound]");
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

/// The loading tones against Gutin's formula for a static propeller, an
/// independent form of the same physics (RP-1258 p. 15, ref. 15; as in
/// Marte and Kurtz, JPL TR 32-1462, eq. 1): the amplitude of harmonic m
/// is m B Omega / (2 pi c r) |T cos(theta) - Q c / (Omega R_e^2)|
/// J_mB(m B Omega R_e sin(theta) / c), for a compact blade (Hanson's
/// Psi_L of 1). The thickness tones are another term; the thin-bladed
/// propeller of this test has none.
#[test]
fn the_loading_tones_are_gutins_at_rest() {
    let (_, mut ac) = pc21();
    let p = ac.propeller.as_mut().unwrap();
    for st in p.stations.iter_mut() {
        st.thickness = 0.0;
        st.chord *= 1e-3;
    }
    let (rpm, t, q) = TAKEOFF;
    for listener in [[0.0, 30.0, 0.0], [-20.0, 20.0, 5.0], [15.0, 10.0, 0.0]] {
        let s = Inputs { listener, ..inputs(rpm, t, q) };
        let v = voices(&ac, &s);
        let r = (listener[0].powi(2) + listener[1].powi(2) + listener[2].powi(2)).sqrt();
        let (cos, sin) = (listener[0] / r, (listener[1].powi(2) + listener[2].powi(2)).sqrt() / r);
        let (b, omega, c, re) = (5.0, s.shaft_speed, s.speed_of_sound, 0.8 * ac.propeller.unwrap().radius);
        for m in 1..=6 {
            let mb = m as f64 * b;
            let gutin = mb * omega / (std::f64::consts::TAU * c * r)
                * (t * cos - q * c / (omega * re * re)).abs()
                * sound::bessel::j(mb as u32, mb * omega * re * sin / c).abs();
            let got = v.harmonics[m - 1].amplitude();
            assert!((got / gutin - 1.0).abs() < 1e-3, "harmonic {m} at {listener:?}: {got} Pa, Gutin {gutin}");
        }
    }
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
        assert!((v.whine_frequency - want).abs() < 1e-9);
        assert!(v.whine_frequency > last);
        last = v.whine_frequency;
        let p = power(&render(&ac, &s));
        let peak = (bin(want) - 5..=bin(want) + 5).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap();
        assert!((peak as f64 - want * N as f64 / RATE).abs() <= 1.0, "the whine at bin {peak}, not {want} Hz");
        let got = tone_power(&p, want);
        assert!((10.0 * (got / (v.whine.powi(2) / 2.0)).log10()).abs() < 0.3);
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
    let (_, ac) = pc21();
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

    // Each band as synthesised, alone.
    for band in 0..BANDS {
        let mut v = voices(&ac, &flying(100.0, band == WALL));
        v.harmonics = Default::default();
        v.whine = 0.0;
        // The wall pressure is only heard through the canopy: one that
        // lets everything through, for this.
        v.cabin = if band == WALL { 20_000.0 } else { 0.0 };
        for (i, other) in v.bands.iter_mut().enumerate() {
            if i != band {
                other.rms = 0.0;
            }
        }
        let want = v.bands[band].rms;
        let mut synth = Synth::new(RATE);
        let mut settle = vec![0.0f32; (0.3 * RATE) as usize];
        synth.render(&v, &mut settle);
        let mut out = vec![0.0f32; 4 * N];
        synth.render(&v, &mut out);
        let got = rms(&out);
        assert!(db(got / want).abs() < 0.5, "band {band} ({:?}): {got} Pa, the model {want}", v.bands[band]);
    }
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

/// A-weighting, IEC 61672-1:2013 eq. (E.6), dB.
fn a_weight(f: f64) -> f64 {
    let f2 = f * f;
    let ra = 12194f64.powi(2) * f2 * f2
        / ((f2 + 20.6f64.powi(2)) * ((f2 + 107.7f64.powi(2)) * (f2 + 737.9f64.powi(2))).sqrt() * (f2 + 12194f64.powi(2)));
    20.0 * ra.log10() + 2.00
}

/// The A-weighted level of what the model says is heard, dB(A): tones
/// at their frequencies, the bands by their filters' shapes.
fn level_a(v: &sound::Voices) -> f64 {
    // Through the canopy's low-pass, for a listener inside.
    let canopy = |f: f64| if v.cabin > 0.0 { 1.0 / (1.0 + (f / v.cabin).powi(2)) } else { 1.0 };
    let weight = |f: f64| 10f64.powf(a_weight(f) / 10.0) * canopy(f);
    let mut energy = 0.0;
    for (m, t) in v.harmonics.iter().enumerate() {
        let f = (m + 1) as f64 * v.blade_passing;
        energy += t.amplitude().powi(2) / 2.0 * weight(f);
    }
    energy += v.whine.powi(2) / 2.0 * weight(v.whine_frequency.max(1.0));
    for b in &v.bands {
        if b.rms == 0.0 {
            continue;
        }
        // The band's shape on a log grid, normalised to its rms.
        let (mut total, mut weighted) = (0.0, 0.0);
        for k in 0..400 {
            let f = 10f64.powf(1.0 + 3.3 * k as f64 / 400.0);
            let shape = f * f / (f * f + b.low * b.low) * b.high * b.high / (f * f + b.high * b.high) * f; // per log-frequency
            total += shape;
            weighted += shape * weight(f);
        }
        energy += b.rms * b.rms * weighted / total;
    }
    10.0 * (energy / 4e-10).log10()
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
    ac.compressor = None;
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
        ..inputs(rpm, 0.0, 0.0)
    };
    // The aircraft flying over: the microphone `height` below the shaft,
    // from 2 heights ahead of it to 4 behind.
    let loudest = (-200..=400)
        .map(|k| {
            let behind = k as f64 * height / 100.0;
            level_a(&voices(&ac, &Inputs { listener: [-behind, 0.0, height], ..base }))
        })
        .fold(f64::MIN, f64::max)
        + 3.0;
    println!("the PC-12/47E's take-off level by the model: {loudest:.1} dB(A); certificated 77.0");
    assert!(loudest < 77.0 + 3.0 && loudest > 77.0 - 15.0, "{loudest:.1} dB(A)");
}

/// The PC-21 as the page hears it, at its levels: printed, for the
/// README, and held to their order: idle well below take-off, by tens of
/// decibels, and the cabin quieter than outside.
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
    assert!(levels[2] - levels[0] > 20.0, "{levels:?}");
    assert!(levels[3] < levels[2], "{levels:?}");
}
