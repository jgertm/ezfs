//! The render scale: what share of the canvas's size the scene is drawn
//! at (`Renderer::set_scale`), chosen from the GPU's time for a frame so
//! as to hold a frame rate.
//!
//! The rate held is 60 a second, or 30 where even the least scale
//! cannot hold 60. The frames since the last judgement are taken
//! together, a second of them or `FRAMES`, whichever comes first, and at
//! least `FEWEST`: where their median time is over `HIGH` of the frame's budget, or under `LOW`, the
//! scale is set to what would make it `AIM` of it, the time taken as
//! going with the picture's pixels, the square of the scale, and rounded
//! down to a `STEP`. Between `LOW` and `HIGH` nothing changes, so that a
//! scale, once chosen, holds; and after a change the targets are made
//! again and the frames of the next `SETTLE` are left out.
//!
//! A step down is judged by what it bought: the time is taken as going
//! with the pixels, and where the frame fell by less than `BOUGHT` of
//! what that says it would, its time is not the pixels' (a GPU held up by
//! something else), and the scale goes back to 1 and stays there.

/// The least scale, and the steps it moves in.
pub const LEAST: f32 = 0.5;
pub const STEP: f32 = 1.0 / 16.0;

/// The rates held, frames a second: the first that can be.
pub const RATES: [f64; 2] = [60.0, 30.0];

/// Shares of a frame's budget: over `HIGH` the scale falls, under `LOW`
/// it rises, and either way to where the time would be `AIM`.
pub const HIGH: f64 = 0.9;
pub const LOW: f64 = 0.55;
pub const AIM: f64 = 0.75;

/// How long after a change frames are left out, ms; how long a time of
/// frames is judged, ms, or how many, whichever comes first, and the
/// fewest judged.
pub const SETTLE: f64 = 1000.0;
/// The least share of what a step down was expected to save that it
/// must save to be kept.
pub const BOUGHT: f64 = 0.5;
pub const SPAN: f64 = 1000.0;
pub const FRAMES: usize = 20;
pub const FEWEST: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Scaler {
    pub scale: f32,
    /// The rate held, frames a second.
    pub rate: f64,
    /// The GPU's times of the frames since the last judgement, ms, and
    /// when the first of them came.
    times: Vec<f64>,
    first: f64,
    /// When the scale last changed, ms.
    changed: f64,
    /// The scale and the frame's time before the last step down, until
    /// what it bought is judged.
    before: Option<(f32, f64)>,
    /// Whether a step down bought too little: the scale stays at 1.
    pub futile: bool,
}

impl Default for Scaler {
    fn default() -> Scaler {
        Scaler { scale: 1.0, rate: RATES[0], times: Vec::new(), first: 0.0, changed: f64::NEG_INFINITY, before: None, futile: false }
    }
}

/// The scale at which a frame that took `ms` at `scale` takes `AIM` of
/// a frame at `rate`.
fn aimed(scale: f32, ms: f64, rate: f64) -> f64 {
    scale as f64 * (AIM * 1000.0 / rate / ms.max(1e-3)).sqrt()
}

/// Down to a step, within the bounds.
fn stepped(scale: f64) -> f32 {
    ((scale as f32 / STEP + 1e-4).floor() * STEP).clamp(LEAST, 1.0)
}

impl Scaler {
    /// Takes a frame the GPU drew in `gpu_ms` at `now`, ms; says the new
    /// scale when it changes.
    pub fn frame(&mut self, now: f64, gpu_ms: f64) -> Option<f32> {
        if self.futile || now - self.changed < SETTLE {
            return None;
        }
        if self.times.is_empty() {
            self.first = now;
        }
        self.times.push(gpu_ms);
        if self.times.len() < FRAMES && (now - self.first < SPAN || self.times.len() < FEWEST) {
            return None;
        }
        let mut sorted = std::mem::take(&mut self.times);
        sorted.sort_by(f64::total_cmp);
        let ms = sorted[sorted.len() / 2];
        // What the last step down bought, against what the pixels said.
        if let Some((scale, was)) = self.before.take() {
            let expected = was - was * (self.scale as f64 / scale as f64).powi(2);
            if was - ms < BOUGHT * expected {
                self.futile = true;
                self.changed = now;
                self.scale = 1.0;
                return Some(1.0);
            }
        }
        let budget = 1000.0 / self.rate;
        let (scale, rate) = if ms > HIGH * budget {
            let at = aimed(self.scale, ms, self.rate);
            // What 60 a second cannot have, 30 may.
            match RATES.iter().position(|&r| r == self.rate) {
                Some(i) if at < LEAST as f64 && i + 1 < RATES.len() => (aimed(self.scale, ms, RATES[i + 1]), RATES[i + 1]),
                _ => (at, self.rate),
            }
        } else if ms < LOW * budget {
            // Back to the higher rate where it would be held at a scale
            // there is.
            let faster = RATES.iter().copied().filter(|&r| r > self.rate).find(|&r| aimed(self.scale, ms, r) >= LEAST as f64);
            match faster {
                Some(r) => (aimed(self.scale, ms, r), r),
                None => (aimed(self.scale, ms, self.rate), self.rate),
            }
        } else {
            return None;
        };
        let scale = stepped(scale);
        if scale == self.scale && rate == self.rate {
            return None;
        }
        self.rate = rate;
        self.changed = now;
        if scale < self.scale {
            self.before = Some((self.scale, ms));
        }
        (scale != self.scale).then(|| {
            self.scale = scale;
            scale
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GPU whose frame takes `fixed` plus `per_pixel` times the
    /// picture's share of the canvas, ms; flown for `seconds` at 60
    /// frames a second, or as fast as it draws.
    fn fly(scaler: &mut Scaler, fixed: f64, full: f64, seconds: f64) -> Vec<(f64, f32)> {
        let mut now = 0.0;
        let mut changes = Vec::new();
        while now < seconds * 1000.0 {
            let ms = fixed + full * (scaler.scale as f64).powi(2);
            if let Some(scale) = scaler.frame(now, ms) {
                changes.push((now, scale));
            }
            now += ms.max(1000.0 / 60.0);
        }
        changes
    }

    #[test]
    fn a_light_frame_stays_at_full_size() {
        let mut s = Scaler::default();
        assert!(fly(&mut s, 1.0, 8.0, 20.0).is_empty());
        assert_eq!((s.scale, s.rate), (1.0, 60.0));
    }

    /// The user's Mac at its full canvas: 30 ms a frame at full size.
    #[test]
    fn a_heavy_frame_comes_down_to_sixty_a_second_and_holds() {
        let mut s = Scaler::default();
        let changes = fly(&mut s, 2.0, 28.0, 30.0);
        assert!(changes.len() <= 2, "{changes:?}");
        let ms = 2.0 + 28.0 * (s.scale as f64).powi(2);
        assert_eq!(s.rate, 60.0);
        assert!(ms <= HIGH * 1000.0 / 60.0 && ms >= LOW * 1000.0 / 60.0, "{} at {ms} ms", s.scale);
        // And holds: no change in the last twenty seconds.
        assert!(changes.iter().all(|&(at, _)| at < 10_000.0), "{changes:?}");
    }

    #[test]
    fn what_cannot_hold_sixty_holds_thirty_and_comes_back() {
        let mut s = Scaler::default();
        fly(&mut s, 12.0, 60.0, 20.0);
        assert_eq!(s.rate, 30.0);
        let ms = 12.0 + 60.0 * (s.scale as f64).powi(2);
        assert!(ms <= HIGH * 1000.0 / 30.0, "{} at {ms} ms", s.scale);
        // The scene grows lighter: sixty again, and in time the full size.
        fly(&mut s, 1.0, 8.0, 20.0);
        assert_eq!((s.scale, s.rate), (1.0, 60.0));
    }

    /// When the first change comes, and the scale and rate at the end.
    fn first_change(fixed: f64, full: f64) -> (f64, f32, f64) {
        let mut s = Scaler::default();
        let changes = fly(&mut s, fixed, full, 30.0);
        (changes.first().map_or(f64::INFINITY, |c| c.0), s.scale, s.rate)
    }

    /// The user's Mac at its window's size, fragment-bound: four times
    /// the 3060's 10.7 ms at the user's place 431 m up (the bench of
    /// 2026-11-29), and 200 ms, what it took aloft before the waves were
    /// tiles.
    #[test]
    fn the_user_s_mac_comes_down_within_a_second_or_two() {
        let (at, scale, rate) = first_change(0.5, 42.5);
        println!("43 ms at full size: to {scale} at {rate}/s, first after {:.1} s", at / 1000.0);
        assert!(at <= 1500.0 && scale == LEAST && rate == 60.0, "{at} {scale} {rate}");
        let (at, scale, rate) = first_change(0.5, 199.5);
        println!("200 ms at full size: to {scale} at {rate}/s, first after {:.1} s", at / 1000.0);
        assert!(at <= 1500.0 && scale == LEAST && rate == 30.0, "{at} {scale} {rate}");
    }

    /// A frame whose time is not the pixels': at 0.5 it is hardly
    /// faster, and the scale goes back to 1 and stays.
    #[test]
    fn a_step_that_buys_nothing_is_undone() {
        let mut s = Scaler::default();
        let changes = fly(&mut s, 160.0, 40.0, 30.0);
        assert_eq!(changes.first().map(|c| c.1), Some(LEAST), "{changes:?}");
        assert_eq!(changes.last().map(|c| c.1), Some(1.0), "{changes:?}");
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert!(s.futile && s.scale == 1.0);
    }

    #[test]
    fn the_scale_is_bounded_and_stepped() {
        let mut s = Scaler::default();
        fly(&mut s, 50.0, 200.0, 20.0);
        assert_eq!(s.scale, LEAST);
        assert_eq!((s.scale / STEP).fract(), 0.0);
    }
}
