//! Which requests for a file are made again: the one rule for every file
//! the game asks for (`ask`), an exception to "fail, do not retry".
//!
//! - **No answer**: the connection dropped, there is none, or nothing
//!   came for `QUIET`. The request is made again for as long as it takes,
//!   after longer and longer (`wait`), and at once when the browser says it
//!   is online again (`online`). Nothing is wrong with the file.
//! - **The server is unwell**: a status of 5xx. Made again `UNWELL`
//!   times, and then it is an answer.
//! - **Any other answer** is final: a 404, a file that is broken. Asked
//!   for again it would be the same, and would hide the fault.
//!
//! A request keeps its slot of the gate (`crate::gate`) while it waits, so
//! that a connection that is gone has five requests to try, not hundreds.
//! Each time one is to be made again is a line in the log. `lost` says
//! whether the last thing heard of the network was a drop: a flight that
//! waits for a file then says so (`crate::hud::readouts`).

use std::cell::RefCell;
use std::pin::pin;
use std::task::{Poll, Waker};

use super::{Error, error};

/// How a request failed.
pub enum Failed {
    /// No answer came, or not all of it.
    Dropped(String),
    /// The server answered that it cannot now.
    Unwell(String),
    /// The answer is wrong.
    Answer(Error),
}

impl Failed {
    /// The answer of status `status`, which is not a file.
    pub fn status(path: &str, status: u16) -> Failed {
        let why = format!("{path}: HTTP {status}");
        if (500..600).contains(&status) { Failed::Unwell(why) } else { Failed::Answer(error(why)) }
    }
}

/// How long nothing may come from the network before a request that waits
/// counts as dropped, ms.
#[cfg(target_arch = "wasm32")]
pub const QUIET: f64 = 30_000.0;

/// How many times a server that is unwell is asked again.
pub const UNWELL: u32 = 3;

/// How long before a request is made again, s, after `failed` failures: a
/// second, then twice as long each time, to 16.
fn wait(failed: u32) -> u32 {
    1 << failed.saturating_sub(1).min(4)
}

#[derive(Default)]
struct Connection {
    /// The requests that have dropped and have had no answer since.
    out: usize,
    /// Whether nothing has answered since the last drop.
    silent: bool,
    /// How often the browser has come online.
    online: u64,
    wakers: Vec<Waker>,
}

thread_local! {
    static CONNECTION: RefCell<Connection> = RefCell::default();
}

/// Whether requests wait for a connection that has dropped.
pub fn lost() -> bool {
    CONNECTION.with_borrow(|c| c.out > 0 && c.silent)
}

fn silent(silent: bool) {
    let changed = CONNECTION.with_borrow_mut(|c| std::mem::replace(&mut c.silent, silent) != silent);
    if changed {
        crate::loading::connection();
    }
}

/// The browser is online again: what waits is asked for at once.
pub fn online() {
    let wakers = CONNECTION.with_borrow_mut(|c| {
        c.online += 1;
        std::mem::take(&mut c.wakers)
    });
    wakers.into_iter().for_each(Waker::wake);
}

/// A request that has dropped, until it is answered or let go of.
struct Out;

impl Out {
    fn new() -> Out {
        CONNECTION.with_borrow_mut(|c| c.out += 1);
        Out
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        CONNECTION.with_borrow_mut(|c| c.out -= 1);
    }
}

/// Waits `seconds`, or until the browser is online again: whether it was
/// that.
async fn rest(seconds: u32) -> bool {
    let online = || CONNECTION.with_borrow(|c| c.online);
    let before = online();
    let mut timer = pin!(super::sleep(1000 * seconds));
    std::future::poll_fn(|cx| {
        if online() != before {
            return Poll::Ready(true);
        }
        CONNECTION.with_borrow_mut(|c| {
            if !c.wakers.iter().any(|w| w.will_wake(cx.waker())) {
                c.wakers.push(cx.waker().clone());
            }
        });
        timer.as_mut().poll(cx).map(|()| false)
    })
    .await
}

/// Makes `request` for the file at `path` until it is answered: the
/// module's rule.
pub async fn ask<T>(path: &str, mut request: impl AsyncFnMut() -> Result<T, Failed>) -> Result<T, Error> {
    let (mut drops, mut unwell, mut out) = (0, 0, None);
    loop {
        let (what, seconds) = match request().await {
            Ok(file) => {
                silent(false);
                return Ok(file);
            }
            Err(Failed::Answer(why)) => {
                silent(false);
                return Err(why);
            }
            Err(Failed::Unwell(why)) => {
                silent(false);
                unwell += 1;
                if unwell > UNWELL {
                    return Err(error(why));
                }
                (why, wait(unwell))
            }
            Err(Failed::Dropped(why)) => {
                drops += 1;
                out.get_or_insert_with(Out::new);
                silent(true);
                (format!("{path}: no connection ({why})"), wait(drops))
            }
        };
        super::log(&format!("{what}: asked again in {seconds} s"));
        if rest(seconds).await {
            drops = 0;
        }
    }
}
