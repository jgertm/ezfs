//! The synthesiser as the page's AudioWorklet calls it (web/sound.js):
//! plain exported functions over numbers in the module's memory, no
//! JavaScript glue. The worklet writes the aircraft's and the inputs'
//! words where `sound_aircraft` and `sound_inputs` point, and those of
//! another aircraft of the same type near it at `sound_other`, calls
//! `sound_render` for each block and copies the samples it points to.

use crate::{AIRCRAFT_WORDS, Aircraft, Ears, INPUT_WORDS, Inputs, Other, Voices, mixed};
use std::cell::UnsafeCell;

/// The most frames a block may have.
const MOST_FRAMES: usize = 4096;

/// The words the voices were last worked out from, and those voices:
/// worked out again only when the page has sent new words (each frame),
/// not for every block.
type Known = Option<([f64; AIRCRAFT_WORDS], [f64; INPUT_WORDS], Voices)>;

struct State {
    aircraft: [f64; AIRCRAFT_WORDS],
    inputs: [f64; INPUT_WORDS],
    other: [f64; INPUT_WORDS],
    out: [f32; MOST_FRAMES],
    ears: Option<Ears>,
    heard: Known,
    heard_of_other: Known,
}

/// The one state of the module. The audio thread is its only user.
struct Global(UnsafeCell<State>);
unsafe impl Sync for Global {}

static STATE: Global = Global(UnsafeCell::new(State {
    aircraft: [0.0; AIRCRAFT_WORDS],
    inputs: [0.0; INPUT_WORDS],
    other: [0.0; INPUT_WORDS],
    out: [0.0; MOST_FRAMES],
    ears: None,
    heard: None,
    heard_of_other: None,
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

/// Where another aircraft's go. Their last says how much of it is heard, 0
/// to 1, in place of the volume.
#[unsafe(no_mangle)]
pub extern "C" fn sound_other() -> *mut f64 {
    state().other.as_mut_ptr()
}

/// The voices for an instant's words, and the last word.
fn voices(known: &mut Known, aircraft: &[f64; AIRCRAFT_WORDS], words: &[f64; INPUT_WORDS]) -> (Voices, f64) {
    let last = words[INPUT_WORDS - 1];
    match known {
        Some((a, w, voices)) if a == aircraft && w == words => (*voices, last),
        _ => {
            let voices = mixed(&Aircraft::from_words(aircraft), &Inputs::from_words(words).0);
            *known = Some((*aircraft, *words, voices));
            (voices, last)
        }
    }
}

/// Starts the synthesiser at a sample rate, Hz.
#[unsafe(no_mangle)]
pub extern "C" fn sound_start(rate: f64) {
    state().ears = Some(Ears::new(rate));
}

/// Renders `frames` samples of output (at most 4096) from the words as
/// they are now, and says where they are.
#[unsafe(no_mangle)]
pub extern "C" fn sound_render(frames: u32) -> *const f32 {
    let s = state();
    let frames = (frames as usize).min(MOST_FRAMES);
    let (own, volume) = voices(&mut s.heard, &s.aircraft, &s.inputs);
    let (other, level) = voices(&mut s.heard_of_other, &s.aircraft, &s.other);
    let out = &mut s.out[..frames];
    match &mut s.ears {
        Some(ears) => ears.render(&own, &Other { voices: other, level }, volume, out),
        None => out.fill(0.0),
    }
    s.out.as_ptr()
}
