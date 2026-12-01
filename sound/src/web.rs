//! The synthesiser as the page's AudioWorklet calls it (web/sound.js):
//! plain exported functions over numbers in the module's memory, no
//! JavaScript glue. The worklet writes the aircraft's and the inputs'
//! words where `sound_aircraft` and `sound_inputs` point, calls
//! `sound_render` for each block and copies the samples it points to.

use crate::{AIRCRAFT_WORDS, Aircraft, INPUT_WORDS, Inputs, Synth, Volume, voices};
use std::cell::UnsafeCell;

/// The most frames a block may have.
const MOST_FRAMES: usize = 4096;

struct State {
    aircraft: [f64; AIRCRAFT_WORDS],
    inputs: [f64; INPUT_WORDS],
    out: [f32; MOST_FRAMES],
    synth: Option<(Synth, Volume)>,
    /// The words the voices were last worked out from, and those voices:
    /// worked out again only when the page has sent new words (each
    /// frame), not for every block.
    heard: Option<([f64; AIRCRAFT_WORDS], [f64; INPUT_WORDS], crate::Voices)>,
}

/// The one state of the module. The audio thread is its only user.
struct Global(UnsafeCell<State>);
unsafe impl Sync for Global {}

static STATE: Global = Global(UnsafeCell::new(State {
    aircraft: [0.0; AIRCRAFT_WORDS],
    inputs: [0.0; INPUT_WORDS],
    out: [0.0; MOST_FRAMES],
    synth: None,
    heard: None,
}));

fn state() -> &'static mut State {
    // A worklet runs one call at a time on its one thread.
    unsafe { &mut *STATE.0.get() }
}

/// Where the aircraft's words go: `crate::AIRCRAFT_WORDS` of them.
#[unsafe(no_mangle)]
pub extern "C" fn sound_aircraft() -> *mut f64 {
    state().aircraft.as_mut_ptr()
}

/// Where the inputs' words go: `crate::INPUT_WORDS` of them.
#[unsafe(no_mangle)]
pub extern "C" fn sound_inputs() -> *mut f64 {
    state().inputs.as_mut_ptr()
}

/// Starts the synthesiser at a sample rate, Hz.
#[unsafe(no_mangle)]
pub extern "C" fn sound_start(rate: f64) {
    state().synth = Some((Synth::new(rate), Volume::new(rate)));
}

/// Renders `frames` samples of output (at most 4096) from the words as
/// they are now, and says where they are.
#[unsafe(no_mangle)]
pub extern "C" fn sound_render(frames: u32) -> *const f32 {
    let s = state();
    let frames = (frames as usize).min(MOST_FRAMES);
    let (_, volume) = Inputs::from_words(&s.inputs);
    let target = match &s.heard {
        Some((aircraft, inputs, voices)) if *aircraft == s.aircraft && *inputs == s.inputs => *voices,
        _ => {
            let (inputs, _) = Inputs::from_words(&s.inputs);
            let target = voices(&Aircraft::from_words(&s.aircraft), &inputs);
            s.heard = Some((s.aircraft, s.inputs, target));
            target
        }
    };
    let out = &mut s.out[..frames];
    match &mut s.synth {
        Some((synth, level)) => {
            synth.render(&target, out);
            level.apply(out, volume);
        }
        None => out.fill(0.0),
    }
    s.out.as_ptr()
}
