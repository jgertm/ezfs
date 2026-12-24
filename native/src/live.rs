//! The recorded inputs of a session flown again as a flight of now
//! (`--replay --live`, record/README.md): at this machine's own pace, at
//! the levels its own controller chooses. A replay draws the recorded
//! frames and no other; this one says how the same flight feels with
//! another program.
//!
//! The clock is the machine's. An input is given in the first frame at
//! or after its recorded time from the start. The steps of time are not
//! the recorded ones, so the flight drifts: each key item puts it back.

use std::time::Instant;

use app::native::Sim;
use record::{Item, Key};

pub struct Live {
    key: Key,
    items: std::vec::IntoIter<Item>,
    /// Items taken for the next frame, and that frame's recorded time.
    next: Option<(Vec<Item>, f64)>,
    /// When the flight began: once the picture at its start was complete.
    began: Option<Instant>,
}

impl Live {
    pub fn new(key: Key, items: Vec<Item>) -> Live {
        Live { key, items: items.into_iter(), next: None, began: None }
    }

    /// Gives the simulator what the recorded flight had by now. Returns
    /// whether there is more to fly.
    pub fn give(&mut self, sim: &mut Sim) -> Result<bool, String> {
        let Some(began) = self.began else {
            sim.fly_from(&self.key)?;
            if sim.completed() {
                self.began = Some(Instant::now());
                crate::log::line(&format!("live: the flight begins, recorded at {}", record::iso(self.key.utc)));
            }
            return Ok(true);
        };
        let now = self.key.last_frame + began.elapsed().as_secs_f64() * 1000.0;
        loop {
            if self.next.is_none() {
                self.next = self.read();
            }
            match self.next.take() {
                None => return Ok(false),
                Some((items, due)) if due > now => {
                    self.next = Some((items, due));
                    return Ok(true);
                }
                Some((items, _)) => {
                    for item in &items {
                        match item {
                            Item::Key(key) => sim.fly_from(key)?,
                            // This machine's, not the recorded one's.
                            Item::Level(_) | Item::Resize { .. } | Item::Display { .. } | Item::Modes(_) => {}
                            _ => sim.replay_item(item),
                        }
                    }
                }
            }
        }
    }

    /// The items up to the next recorded frame, and its time.
    fn read(&mut self) -> Option<(Vec<Item>, f64)> {
        let mut items = Vec::new();
        for item in self.items.by_ref() {
            if let Item::Frame(frame) = item {
                return Some((items, frame.now));
            }
            items.push(item);
        }
        None
    }
}
