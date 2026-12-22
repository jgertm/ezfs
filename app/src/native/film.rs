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

use super::Sim;
use crate::Film;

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

    /// Flies a step and draws it. Gives the number of its frame, as
    /// `film_times` has it.
    pub fn film_frame(&mut self) -> u64 {
        let number = self.renderer().frame();
        self.film_call(true, true);
        number
    }

    /// Draws a frame, as `film_frame`, but the flight stays where it is.
    pub fn film_still(&mut self) -> u64 {
        let number = self.renderer().frame();
        self.film_call(false, true);
        number
    }

    /// The GPU's times that have come since the last call, ms, by the
    /// frame's number; none where the GPU's time is not measured.
    pub fn film_times(&mut self) -> Vec<(u64, f64)> {
        self.app.borrow_mut().renderer.take_gpu_frame_times().into_iter().map(|(number, ms, _)| (number, ms)).collect()
    }
}
