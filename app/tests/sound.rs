//! The engine's sound in the page, in the pinned headless Chrome, one
//! page load: nothing is asked of audio before a gesture; the first key
//! makes the audio graph, and its worklet receives the engine's words
//! each frame and makes sound; J mutes and unmutes it. Then the page's
//! own worklet and wasm, rendering offline from the words the page last
//! sent, with the listener moved into the propeller's plane: the
//! blade-passing tone where the propeller's speed puts it, at the level
//! the `sound` crate's model gives. And what the synthesiser costs in
//! this browser's wasm, printed.

use std::io;

mod page;
use page::{open, press, readout};

/// What web/sound.js says of itself.
fn state(chrome: &mut browser::Chrome) -> io::Result<serde_json::Value> {
    chrome.evaluate("window.ezfsSound?.state() ?? null")
}

#[test]
fn the_engine_is_heard() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("aircraft=pc21&{}&{}", page::DAY, page::COARSE))?;
    let chrome = &mut chrome;

    // Nothing asked of audio before a gesture.
    let before = state(chrome)?;
    assert_eq!(before["context"], serde_json::Value::Null, "{before}");
    assert_eq!(before["enabled"], true, "{before}");

    // The first key: C, into the cockpit.
    press(chrome, "KeyC")?;
    chrome.wait_for(
        "(() => { const s = window.ezfsSound.state(); return s.failed !== null || (s.running && (s.heard?.received ?? 0) > 10); })()",
        chrome.patience(),
    )?;
    let live = state(chrome)?;
    println!("live: {live}");
    assert_eq!(live["failed"], serde_json::Value::Null, "{live}");
    assert_eq!(live["context"], "running", "{live}");
    let heard = &live["heard"];
    assert!(heard["blocks"].as_f64().unwrap_or(0.0) > 0.0, "{live}");
    assert!(heard["rms"].as_f64().unwrap_or(0.0) > 0.0, "the worklet made no sound: {live}");
    // The words it receives are the engine's: its propeller's speed, as
    // the instruments show it.
    let rpm = readout(chrome, "rpm")?;
    let received = heard["shaftSpeed"].as_f64().unwrap_or(f64::NAN) * 60.0 / std::f64::consts::TAU;
    assert!(rpm > 100.0 && (received - rpm).abs() < 0.1 * rpm, "the worklet has {received:.0} rev/min; the instruments {rpm}");

    // J mutes, and J again brings it back.
    press(chrome, "KeyJ")?;
    chrome.wait_for("window.ezfsSound.state().volume === 0", chrome.patience())?;
    press(chrome, "KeyJ")?;
    chrome.wait_for("window.ezfsSound.state().volume === 1", chrome.patience())?;

    // Offline, in the propeller's plane 20 m to the right, outside.
    let rendered = chrome.evaluate(
        "(async () => {
            const s = window.ezfsSound;
            const context = new OfflineAudioContext(1, 65536, 48000);
            await context.audioWorklet.addModule(`/web/sound-worklet.js?build=${s.build}`);
            const wasm = await (await fetch(`/sound/sound.wasm?build=${s.build}`)).arrayBuffer();
            const inputs = Float64Array.from(s.last);
            inputs.set([0, 20, 0], 13);
            inputs[19] = 0;
            // And no ground, which would make a dip or a rise of the tone.
            inputs[inputs.length - 2] = 0;
            const node = new AudioWorkletNode(context, 'engine', {
                numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [1],
                processorOptions: { wasm: wasm.slice(0), aircraft: s.words, inputs },
            });
            node.connect(context.destination);
            const samples = (await context.startRendering()).getChannelData(0).subarray(32768);

            // What it costs: the module on this thread, 10 s of audio in
            // blocks of 128, the words changed every 800 samples (a frame).
            const m = (await WebAssembly.instantiate(wasm, {})).instance.exports;
            m.sound_start(48000);
            new Float64Array(m.memory.buffer, m.sound_aircraft(), s.words.length).set(s.words);
            const at = new Float64Array(m.memory.buffer, m.sound_inputs(), inputs.length);
            const began = performance.now();
            let worst = 0;
            for (let i = 0; i < 3750; i++) {
                const block = performance.now();
                if (i % 6 === 0) { inputs[0] *= 1.0001; at.set(inputs); }
                m.sound_render(128);
                worst = Math.max(worst, performance.now() - block);
            }
            const cost = (performance.now() - began) / 10;
            return { samples: Array.from(samples), words: Array.from(s.words), inputs: Array.from(s.last), cost, worst };
        })()",
    )?;
    let samples: Vec<f32> = rendered["samples"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let words: Vec<f64> = rendered["words"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    let mut inputs: Vec<f64> = rendered["inputs"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    inputs[13..16].copy_from_slice(&[0.0, 20.0, 0.0]);
    inputs[19] = 0.0;
    println!(
        "the synthesiser in this browser's wasm: {:.2} ms a second of audio; the slowest block of 128 samples, new words in it, {:.2} ms",
        rendered["cost"].as_f64().unwrap_or(f64::NAN),
        rendered["worst"].as_f64().unwrap_or(f64::NAN)
    );

    let aircraft = sound::Aircraft::from_words(&words.try_into().expect("the aircraft's words"));
    let (inputs, volume) = sound::Inputs::from_words(&inputs.try_into().expect("the inputs' words"));
    let voices = sound::voices(&aircraft, &inputs);
    let bpf = voices.blade_passing;
    assert!(bpf > 20.0, "the propeller should turn: {inputs:?}");
    let p = sound::spectrum::power(&samples);
    let bin = |f: f64| (f * samples.len() as f64 / 48_000.0).round() as usize;
    let k = bin(bpf);
    let peak = (k - 3..=k + 3).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap();
    assert!(peak.abs_diff(k) <= 1, "the blade-passing tone peaks at bin {peak}, not {k} ({bpf:.1} Hz)");
    // Its level: the model's amplitude through the output's scaling.
    let want = (voices.harmonics[0].amplitude() * volume / sound::synth::FULL_SCALE).powi(2) / 2.0;
    let got: f64 = p[k - 3..=k + 3].iter().sum();
    let db = 10.0 * (got / want).log10();
    println!("the blade-passing tone at {bpf:.1} Hz: {db:+.2} dB from the model");
    assert!(db.abs() < 0.5, "the blade-passing tone is {db:+.2} dB from the model");
    Ok(())
}
