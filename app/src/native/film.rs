//! A flight that a program flies again and again, for a video of it or
//! for its frame times (native/src/film.rs). The address holds the level
//! (`scale=`) and the time step (`stepped=`).
//!
//! 1. `film` puts the flight at the start of the address. It lets go of
//!    what the flight before loaded on its way.
//! 2. `film_wait`, until `film_ready`, loads what the picture needs. The
//!    flight does not move and nothing is drawn, so the number of these
//!    frames does not show in the picture.
//! 3. `film_frame` flies one step and draws it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::Sim;
use crate::Film;

/// Frames on the GPU at a time, as the flight in a window has them.
const AT_ONCE: usize = 2;

/// How long each frame of a flight took, ms.
#[derive(Default)]
pub struct Lap {
    /// From the frame before to this one: what a pilot would see.
    pub interval: Vec<f64>,
    /// The simulator's own work on the frame's thread.
    pub cpu: Vec<f64>,
    /// NaN where the GPU gave no time.
    pub gpu: Vec<f64>,
    /// The GPU's time in each pass that ran, by its name, in order; none
    /// where it gave no time.
    pub passes: Vec<Vec<(&'static str, f64)>>,
    /// What the last frame drew.
    pub draws: Vec<render::DrawStats>,
}

impl Sim {
    /// Starts the flight of `query`: for its pictures, or `timed`.
    pub fn film(&mut self, query: &str, timed: bool) -> Result<(), String> {
        self.app.borrow_mut().film = if timed { Film::Timed } else { Film::Exact };
        self.set_scene(query)?;
        let app = &mut *self.app.borrow_mut();
        if app.stepped.is_none() || app.fidelity.is_some() {
            return Err(format!("{query}: a flight that repeats has a stepped= and a scale="));
        }
        app.renderer.keep_gpu_frame_times();
        // The times of a flight before are not of this one.
        app.renderer.take_gpu_frame_times();
        Ok(())
    }

    fn film_call(&mut self, flies: bool, draws: bool) {
        {
            let mut app = self.app.borrow_mut();
            app.replay_waiting = Some(false);
            app.replay_hold = !flies;
            app.replay_gave = Some(draws);
        }
        self.steps(u32::from(flies));
        self.fly();
    }

    /// Loads, and neither flies nor draws.
    pub fn film_wait(&mut self) {
        self.tend();
        self.film_call(false, false);
    }

    /// Whether all is there that the picture needs, as the last frame
    /// found it.
    pub fn film_ready(&self) -> bool {
        self.completed() && self.unfinished().is_empty()
    }

    /// Flies a step and draws it. Gives the number of its frame.
    pub fn film_frame(&mut self) -> u64 {
        let number = self.renderer().frame();
        self.film_call(true, true);
        number
    }

    /// The sound of the last frame, for `seconds`: one channel of
    /// `FILM_RATE` samples a second, 1 at full scale.
    pub fn film_sound(&mut self, seconds: f64) -> Vec<f32> {
        self.app.borrow_mut().audio.listen((seconds * f64::from(crate::audio::FILM_RATE)).round() as usize)
    }

    /// Draws a frame, as `film_frame`, but the flight stays where it is.
    pub fn film_still(&mut self) -> u64 {
        let number = self.renderer().frame();
        self.film_call(false, true);
        number
    }

    /// The GPU's times that have come since the last call, by the frame's
    /// number, with the time of each pass; none where the GPU's time is
    /// not measured.
    fn film_pass_times(&mut self) -> Vec<render::FrameTime> {
        self.app.borrow_mut().renderer.take_gpu_frame_times()
    }

    /// Waits until all is there that the last frame asked for.
    pub fn film_load(&mut self, timeout: Duration) -> Result<(), String> {
        let began = Instant::now();
        while !self.film_ready() {
            self.film_wait();
            if began.elapsed() > timeout {
                return Err(format!("not loaded after {} s: waits for {:?}", timeout.as_secs(), self.unfinished()));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        Ok(())
    }

    /// Flies `frames` of the flight that is loaded as fast as the machine
    /// draws them, and times them. The flight starts with the first frame
    /// that counts: the `before` ones draw its first picture again.
    pub fn film_lap(&mut self, before: u32, frames: u32) -> Lap {
        let (mut lap, mut numbers, mut times) = (Lap::default(), Vec::new(), BTreeMap::new());
        let mut drawing = VecDeque::new();
        let mut last = Instant::now();
        for n in 0..before + frames {
            let began = Instant::now();
            let number = if n < before { self.film_still() } else { self.film_frame() };
            let cpu = began.elapsed();
            drawing.push_back(self.renderer().when_drawn());
            while drawing.len() >= AT_ONCE && !drawing.front().is_some_and(|d| d.load(Ordering::Acquire)) {
                std::thread::sleep(Duration::from_micros(50));
                self.renderer().poll(false);
            }
            drawing.retain(|d| !d.load(Ordering::Acquire));
            let now = Instant::now();
            if n >= before {
                lap.interval.push((now - last).as_secs_f64() * 1000.0);
                lap.cpu.push(cpu.as_secs_f64() * 1000.0);
                numbers.push(number);
            }
            last = now;
            times.extend(self.film_pass_times().into_iter().map(|(number, ms, passes)| (number, (ms, passes))));
        }
        self.renderer().poll(true);
        times.extend(self.film_pass_times().into_iter().map(|(number, ms, passes)| (number, (ms, passes))));
        lap.gpu = numbers.iter().map(|n| times.get(n).map_or(f64::NAN, |(ms, _)| *ms)).collect();
        lap.passes = numbers.iter().map(|n| times.remove(n).map_or_else(Vec::new, |(_, passes)| passes)).collect();
        lap.draws.clone_from(&self.app.borrow().film_draws);
        lap
    }
}
