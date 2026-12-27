//! The new program: it loads the flight's place behind the old one, and takes
//! the flight up.

use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use app::native::{Options, Sim};

use crate::{About, Told, priority};

/// How often a frame is drawn unseen while the place loads, and once it has:
/// the GPU is the flight's that the player sees. And how often one is only
/// worked out.
const DRAWS: Duration = Duration::from_millis(1000);
const KEEPS: Duration = Duration::from_millis(2000);
const LOADS: Duration = Duration::from_millis(16);
/// How long the last of the picture may still take once the flight is held.
/// The ground under the aircraft may take `GROUND`.
const LAST: Duration = Duration::from_millis(700);
const GROUND: Duration = Duration::from_secs(6);
/// How long the flight stands once it can be seen.
const STANDS: Duration = Duration::from_millis(1500);
/// How long the notice shows.
const SAYS: Duration = Duration::from_secs(4);
/// The pictures that a window has had when it is said to show one.
const PICTURES: u64 = 2;

/// Tells the old program.
fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// The flight of another program, held, for a window to show.
pub struct Arrived {
    from: Receiver<(bool, Told)>,
    told: Told,
    /// It is a plain flight, not the one flown.
    plain: bool,
    phase: Phase,
}

enum Phase {
    /// Until the window has had pictures: how many the simulator had drawn.
    Shows { from: u64 },
    Stands { until: Instant },
    Flies { since: Instant },
    Done,
}

/// Loads the flight that the old program tells of, until that says to take
/// it. `options` sets the simulator up for a window as told, which comes
/// later. None: the old program ended, or the player did, and nothing is to
/// be flown.
pub fn arrive(options: impl Fn(&About) -> Result<Options, String>) -> Result<Option<(Sim, Arrived)>, String> {
    let outcome = load(options);
    if let Err(why) = &outcome {
        say(&format!("failed {}", why.replace('\n', " ")));
    }
    outcome
}

fn load(options: impl Fn(&About) -> Result<Options, String>) -> Result<Option<(Sim, Arrived)>, String> {
    let nice = priority::lower();
    let (send, from) = mpsc::channel();
    // Ends with the old program, or with a line that cannot be read, which
    // both close the channel.
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Some((word, json)) = line.split_once(' ') else { continue };
            match serde_json::from_str::<Told>(json) {
                Ok(told) => {
                    if send.send((word == "take", told)).is_err() {
                        return;
                    }
                }
                Err(e) => return say(&format!("failed what the program before told: {e}")),
            }
        }
    });
    let Ok((_, mut told)) = from.recv() else { return Ok(None) };
    let (mut sim, why) = Sim::take_up(options(&told.about)?, || options(&told.about), &told.flight)?;
    let plain = why.is_some();
    if let Some(why) = why {
        say(&format!("plain {}", why.replace('\n', " ")));
    }
    if let Some(hz) = told.about.display {
        sim.set_display(hz);
    }
    let mut ready = false;
    let mut drawn: Option<Instant> = None;
    let mut frame = |sim: &mut Sim, every: Duration| {
        let draw = drawn.is_none_or(|at| at.elapsed() >= every);
        if draw {
            drawn = Some(Instant::now());
        }
        sim.load(draw)
    };
    loop {
        let taken = match from.try_recv() {
            Ok((take, next)) => {
                // A plain flight stays where it was put.
                if !plain {
                    sim.follow(&next.flight)?;
                }
                told = next;
                take
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => return Ok(None),
        };
        if taken {
            break;
        }
        if frame(&mut sim, if ready { KEEPS } else { DRAWS }) && !ready {
            ready = true;
            say("ready");
        }
        std::thread::sleep(LOADS);
    }
    priority::raise(nice);
    let held = Instant::now();
    while !frame(&mut sim, Duration::ZERO) && (held.elapsed() < LAST || !sim.ground_ready()) {
        if held.elapsed() > GROUND {
            return Err("the ground under the aircraft did not come".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    sim.say(Some(if plain { "NEW FLIGHT" } else { "NEW VERSION" }));
    let phase = Phase::Shows { from: sim.drawn() };
    Ok(Some((sim, Arrived { from, told, plain, phase })))
}

impl Arrived {
    pub fn about(&self) -> &About {
        &self.told.about
    }

    /// After a frame in the window. Whether there is more to do.
    pub fn frame(&mut self, sim: &mut Sim) -> bool {
        self.phase = match std::mem::replace(&mut self.phase, Phase::Done) {
            Phase::Shows { from } if sim.drawn() < from + PICTURES => Phase::Shows { from },
            Phase::Shows { .. } => {
                say("drawn");
                if !self.plain {
                    sim.settle(&self.told.flight);
                }
                Phase::Stands { until: Instant::now() + STANDS }
            }
            Phase::Stands { until } if Instant::now() < until => Phase::Stands { until },
            Phase::Stands { .. } => {
                if self.plain {
                    sim.hold(false);
                } else {
                    sim.release(&self.told.flight);
                }
                Phase::Flies { since: Instant::now() }
            }
            Phase::Flies { since } if since.elapsed() < SAYS => Phase::Flies { since },
            Phase::Flies { .. } | Phase::Done => {
                sim.say(None);
                Phase::Done
            }
        };
        !matches!(self.phase, Phase::Done)
    }

    /// Whether the flight goes on: it is this program's from now on.
    pub fn flies(&self) -> bool {
        matches!(self.phase, Phase::Flies { .. } | Phase::Done)
    }

    /// Whether the old program has ended: its record is complete then, and
    /// the name of its socket is free. It is waited for `most` at the most.
    pub fn alone(&self, most: Duration) -> bool {
        loop {
            match self.from.recv_timeout(most) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    priority::own_output();
                    return true;
                }
                Err(RecvTimeoutError::Timeout) => return false,
            }
        }
    }
}
