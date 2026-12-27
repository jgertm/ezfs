//! The session record from the simulator's side (record/README.md):
//! each input the program gives and each call for a frame is written
//! to a tape as it happens, and a replay gives them back in order.
//!
//! **Recording.** The tape is one buffer, made at its full size when
//! the recording starts; the program swaps a full buffer for an empty
//! one (`swap_tape`). A frame writes a few dozen bytes into it: no
//! allocation and no file. Each `record::KEY_EVERY` a key item holds
//! the flight, and the pads, the level, the size and the display after
//! it; each `record::CHUNK_EVERY` the key item starts a chunk file.
//!
//! **Replay.** The program starts the simulator with the key item's
//! address, `fidelity=fed` and no sound, and gives it the items in
//! order: inputs as the program gave them (`replay_item`), the levels
//! held (`Level`), and each frame at the clock's recorded time, with
//! the flight held where it was held (`replay_frame`). The flight is
//! then the recorded one as long as the ground and the obstacles that
//! the flight touches are the same: the program waits for the ground
//! before a frame that flew (`ground_ready`). What the air takes from
//! terrain further away is in the record (`Item::Air`).

use ::record::{Frame, Item, Key, Tape, flags};

use super::Sim;
use crate::platform;

/// What a recording holds besides its tape.
pub struct Recording {
    tape: Tape,
    /// The flight's JSON for a key item, and a second's passes: made
    /// in buffers kept between uses.
    json: Vec<u8>,
    text: String,
    /// The level last written, as bits.
    level: Option<(u32, usize, u64, usize)>,
    /// When the air last written was found, s of the flight.
    found: Option<f64>,
    /// What the recording has cost the frame thread: calls, and their
    /// whole and longest time, ns (`record_cost`).
    cost: (u64, u64, u64),
}

/// A key item's `flight`: the flight, and among its own fields the round
/// of Air Combat it flies in, if it does (`record::Key`).
#[derive(serde::Serialize)]
struct Kept<'a> {
    #[serde(flatten)]
    flight: &'a session::flight::Flight,
    #[serde(skip_serializing_if = "Option::is_none")]
    combat: Option<&'a combat::Combat>,
}

/// The round, read back.
#[derive(serde::Deserialize)]
struct Round {
    combat: Option<combat::Combat>,
}

impl Sim {
    /// Starts to record this simulator's inputs and frames.
    pub fn record(&mut self) {
        self.recording = Some(Box::new(Recording { tape: Tape::new(), json: Vec::with_capacity(16 * 1024), text: String::with_capacity(1024), level: None, found: None, cost: (0, 0, 0) }));
        // What was kept from a run before (`gamepad`): a replay has none.
        let kept: std::collections::BTreeMap<String, String> = self.window.layouts.borrow().clone().into_iter().collect();
        if let Some(tape) = self.tape() {
            for (id, layout) in &kept {
                tape.encoder().layout(id, layout);
            }
        }
    }

    /// Whether the program should take the tape's buffer now.
    pub fn tape_full(&self) -> bool {
        self.recording.as_ref().is_some_and(|r| r.tape.full())
    }

    /// The tape's items for an empty buffer: and where in them a chunk
    /// starts, if one does (`record::Tape::swap`).
    pub fn swap_tape(&mut self, empty: Vec<u8>) -> Option<(Vec<u8>, Option<usize>)> {
        Some(self.recording.as_mut()?.tape.swap(empty))
    }

    pub(super) fn tape(&mut self) -> Option<&mut Tape> {
        self.recording.as_mut().map(|r| &mut r.tape)
    }

    /// Writes what the program says into the record, if it records.
    pub fn note(&mut self, text: &str) {
        if let Some(tape) = self.tape() {
            tape.encoder().note(text);
        }
    }

    /// Writes the pads given, where they differ from those last written.
    pub(super) fn record_pads(&mut self, pads: &[input::Pad]) {
        if let Some(tape) = self.tape() {
            tape.pads(pads.iter().map(|p| (p.index, p.id.as_str(), p.mapping.as_str(), p.timestamp, p.axes.as_slice(), p.buttons.as_slice())));
        }
    }

    /// After a call for a frame at `now`: the level where it changed,
    /// the frame, and a second's and a key item when they are due.
    pub(super) fn record_frame(&mut self, now: f64) {
        let began = std::time::Instant::now();
        self.write_frame(now);
        if let Some(r) = self.recording.as_mut() {
            let ns = began.elapsed().as_nanos() as u64;
            r.cost = (r.cost.0 + 1, r.cost.1 + ns, r.cost.2.max(ns));
        }
    }

    /// What recording has cost the frame thread since it began: frames,
    /// and the whole and the longest time a frame spent on it, ns.
    pub fn record_cost(&self) -> Option<(u64, u64, u64)> {
        self.recording.as_ref().map(|r| r.cost)
    }

    fn write_frame(&mut self, now: f64) {
        let Some(recording) = self.recording.as_mut() else { return };
        let app = self.app.borrow();
        let Recording { tape, json, text, level, found, .. } = &mut **recording;
        if let Some(fidelity) = &app.fidelity {
            let l = fidelity.state.level;
            let bits = (l.scale.to_bits(), l.rung, l.rate.to_bits(), l.reach);
            if *level != Some(bits) {
                *level = Some(bits);
                write_level(tape, fidelity);
            }
        }
        let flight = &app.flight;
        // The frame flew through it, so it comes before the frame.
        if let Some((when, slow)) = flight.state.around.found().filter(|(when, _)| *found != Some(*when)) {
            *found = Some(when);
            tape.encoder().air(&slow.numbers());
        }
        let bit = |on: bool, bit: u8| if on { bit } else { 0 };
        let flags = bit(app.rendered, flags::GAVE)
            | bit(app.waited || app.replay_hold, flags::WAITING)
            | bit(flight.paused, flags::PAUSED)
            | bit(app.pause.is_some(), flags::MENU)
            | bit(app.completed, flags::COMPLETE)
            | bit(flight.state.crashed, flags::CRASHED);
        let (cpu, gpu) = app.frame_ms;
        let utc = platform::utc_ms();
        let att = flight.state.att;
        tape.encoder().frame(&Frame {
            now,
            utc,
            flags,
            cpu_ms: cpu as f32,
            gpu_ms: gpu.map_or(f32::NAN, |g| g as f32),
            pos: flight.state.pos.to_array(),
            att: [att.x as f32, att.y as f32, att.z as f32, att.w as f32],
            ev100: app.exposure.ev100,
        });
        if tape.seconds.is_none_or(|at| now - at >= record::SECOND_EVERY) {
            tape.seconds = Some(now);
            let cache = app.terrain.borrow();
            let keys = || cache.tiles.loaded().map(|id| (u64::from(id.level) << 56) | (u64::from(id.x) << 28) | u64::from(id.y));
            text.clear();
            for (n, (name, ms)) in app.pass_gpu_ms.iter().enumerate() {
                use std::fmt::Write;
                let _ = write!(text, "{}{name}:{ms:.3}", if n > 0 { ";" } else { "" });
            }
            let second = record::Second { tiles: keys().count() as u32, tiles_hash: record::set_hash(keys()), passes: std::mem::take(text) };
            tape.encoder().second(&second);
            *text = second.passes;
        }
        if tape.keyed.is_none_or(|at| now - at >= record::KEY_EVERY) {
            tape.keyed = Some(now);
            if tape.chunked.is_none_or(|at| now - at >= record::CHUNK_EVERY) {
                tape.chunked = Some(now);
                tape.chunk_at = Some(tape.buffer.len());
            }
            json.clear();
            if serde_json::to_writer(&mut *json, &Kept { flight, combat: app.combat.as_ref() }).is_ok() {
                let address = self.window.address.borrow();
                let flight = std::str::from_utf8(json).unwrap_or("");
                let mouse = app.mouse.state.captured;
                tape.encoder().key(utc, &address, flight, app.keys.iter().map(String::as_str), mouse, app.last_frame.unwrap_or(now), app.exposure.ev100);
                // What the program holds that is not in the flight, so
                // that a replay can start here.
                tape.pads_again();
                let (width, height) = self.window.size.get();
                tape.encoder().resize(width, height);
                if let Some(hz) = app.display {
                    tape.encoder().display(hz);
                }
                if !app.modes.is_empty() {
                    tape.encoder().modes(&app.modes);
                }
                if let Some(fidelity) = &app.fidelity {
                    write_level(tape, fidelity);
                }
            }
        }
    }

    /// Gives the simulator a recorded input as the program gave it.
    /// Other items are not inputs: a replay reads them itself.
    pub fn replay_item(&mut self, item: &Item) {
        match item {
            Item::KeyDown { code, key, repeat } => self.key_down(code, key, *repeat),
            Item::KeyUp { code } => self.key_up(code),
            Item::KeysLost => self.keys_lost(),
            Item::Pointer { x, y } => {
                self.pointer(*x, *y);
            }
            Item::PointerMoved { x, y } => self.pointer_moved(*x, *y),
            Item::PointerUp => self.pointer_up(),
            Item::Finger { id, phase, x, y } => self.finger(*id, *phase, *x, *y),
            Item::Pinch { larger } => self.pinch(*larger),
            Item::MouseCaptured => self.mouse_captured(),
            Item::MouseLost => self.mouse_lost(),
            Item::MouseMoved { dx, dy } => self.mouse_moved(*dx, *dy),
            Item::MouseButton { button, down } => self.mouse_button(*button, *down),
            Item::MouseWheel { delta, mode } => self.mouse_wheel(*delta, *mode),
            Item::Pads(pads) => self.set_pads(pads.iter().map(|p| input::Pad { index: p.index, id: p.id.clone(), mapping: p.mapping.clone(), timestamp: p.timestamp, axes: p.axes.clone(), buttons: p.buttons.clone(), ..Default::default() }).collect()),
            Item::Resize { width, height } => self.resize(*width, *height),
            Item::Display { hz } => self.set_display(*hz),
            Item::Modes(modes) => self.set_modes(modes),
            Item::Layout { id, layout } => self.set_layout(id, layout),
            Item::Level(level) => self.hold_level(level),
            Item::Scene { query } => {
                if let Err(e) = self.set_scene(query) {
                    eprintln!("ezfs: replay: the scene {query}: {e}");
                }
            }
            Item::Frame(_) | Item::Key(_) | Item::Second(_) | Item::Note { .. } => {}
            Item::Air(numbers) => {
                if let Some(slow) = sim::wind::Slow::from_numbers(numbers) {
                    let state = &mut self.app.borrow_mut().flight.state;
                    state.around = state.around.renewed(slow, state.time);
                }
            }
        }
    }

    /// Holds the fidelity at a recorded level: the replay draws what the
    /// recorded frames drew. The flight must have `fidelity=fed`.
    pub fn hold_level(&mut self, level: &record::Level) {
        let mut app = self.app.borrow_mut();
        if let Some(fidelity) = app.fidelity.as_mut() {
            fidelity.state.level = render::scale::Level { scale: level.scale, rung: level.rung as usize, rate: level.rate, reach: level.reach as usize };
            fidelity.state.display = level.display;
        }
    }

    /// Puts the flight of now where a key item says, with the keys held:
    /// the clock, the level and the exposure stay this simulator's.
    pub fn fly_from(&mut self, key: &Key) -> Result<(), String> {
        let flight: session::flight::Flight = serde_json::from_str(&key.flight).map_err(|e| format!("the key item's flight: {e}"))?;
        let round: Round = serde_json::from_str(&key.flight).map_err(|e| format!("the key item's round: {e}"))?;
        let mut app = self.app.borrow_mut();
        app.flight = flight;
        app.combat = round.combat;
        app.placing = None;
        app.keys = key.keys.iter().cloned().collect();
        Ok(())
    }

    /// Puts the simulator where a key item says: its flight, the keys
    /// held, and the time of the frame before. The simulator must have
    /// started with the key's address.
    pub fn replay_key(&mut self, key: &Key) -> Result<(), String> {
        self.fly_from(key)?;
        let mut app = self.app.borrow_mut();
        app.last_frame = Some(key.last_frame);
        // Everything the flight's place asks for is loaded again.
        app.completed = false;
        // The recorded exposure, and not the meter's (`record::Frame::ev100`).
        app.exposure.ev100 = key.ev100;
        app.exposure.metered = true;
        app.exposure_held = true;
        drop(app);
        self.replay_last = Some(key.last_frame);
        platform::set_clock(key.last_frame);
        Ok(())
    }

    /// Flies one recorded frame: at its time on the clock, with the
    /// flight held or flown as it was. Returns how far the replayed
    /// aircraft is from the recorded one, m, and the angle between their
    /// attitudes, rad.
    pub fn replay_frame(&mut self, frame: &Frame) -> (f64, f64) {
        platform::set_clock(frame.now);
        if self.replay_draws {
            // The frames before are done: none is still on the GPU.
            self.renderer().poll(true);
        }
        {
            let mut app = self.app.borrow_mut();
            app.replay_gave = self.replay_draws.then_some(frame.flags & flags::GAVE != 0);
            app.replay_waiting = Some(frame.flags & flags::WAITING != 0);
            app.replay_hold = false;
            // Frames that waited for the ground in the replay alone do
            // not count: the step is from the recorded frame before.
            if let Some(last) = self.replay_last {
                app.last_frame = Some(last);
            }
        }
        self.replay_last = Some(frame.now);
        self.fly();
        // The next frame's exposure, as recorded.
        {
            let mut app = self.app.borrow_mut();
            app.exposure.ev100 = frame.ev100;
            app.exposure_held = true;
        }
        let app = self.app.borrow();
        let state = &app.flight.state;
        let distance = (state.pos - glam::DVec3::from_array(frame.pos)).length();
        let recorded = glam::DQuat::from_xyzw(frame.att[0] as f64, frame.att[1] as f64, frame.att[2] as f64, frame.att[3] as f64).normalize();
        let angle = state.att.angle_between(recorded);
        (distance, angle)
    }

    /// Lets the page load while the clock is held and the flight too:
    /// a frame that flies nothing, at the clock's time.
    /// Draws the recorded frames, each after the GPU has done the frames
    /// before, and no other: for a replay's pictures. Without it, which
    /// frames are drawn follows the GPU's pace, as in a flight.
    pub fn replay_draws(&mut self) {
        self.replay_draws = true;
    }

    pub fn replay_wait(&mut self) {
        {
            let mut app = self.app.borrow_mut();
            app.replay_waiting = None;
            app.replay_hold = true;
            app.replay_gave = None;
        }
        self.fly();
    }

    /// Whether the ground under the aircraft is loaded as a frame that
    /// flies it needs (`crate::ground_ready`).
    /// The terrain tiles loaded: how many, and the hash of their set,
    /// as a `record::Second` item gives them.
    pub fn terrain_tiles(&self) -> (u32, u64) {
        let app = self.app.borrow();
        let cache = app.terrain.borrow();
        let keys = || cache.tiles.loaded().map(|id| (u64::from(id.level) << 56) | (u64::from(id.x) << 28) | u64::from(id.y));
        (keys().count() as u32, record::set_hash(keys()))
    }

    pub fn ground_ready(&mut self) -> bool {
        crate::ground_ready(&mut self.app.borrow_mut())
    }

    /// The flight as JSON, as a key item holds it.
    pub fn flight_json(&self) -> String {
        {
            let app = self.app.borrow();
            serde_json::to_string(&Kept { flight: &app.flight, combat: app.combat.as_ref() }).unwrap_or_default()
        }
    }
}

fn write_level(tape: &mut Tape, fidelity: &crate::fidelity::Fidelity) {
    let s = &fidelity.state;
    let why = format!("{:?}", s.why);
    tape.encoder().level(&record::Level { scale: s.level.scale, rung: s.level.rung as u8, rate: s.level.rate, reach: s.level.reach as u8, display: s.display, why });
}
