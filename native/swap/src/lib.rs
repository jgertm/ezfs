//! Swaps a new version in under a flight (README.md): the program that flies
//! (`Old`) starts the new one behind it, keeps it told of the flight, and
//! hands the flight over at a quiet moment. The new one (`new::arrive`) loads the
//! same place unseen, and takes the flight up in its own window.
//!
//! The old one is asked on a socket that only its user can open. The two then
//! speak over the new one's standard input and output, a line each time:
//!
//! | From | Line | Meaning |
//! |---|---|---|
//! | old | `fly <Told>` | where the flight has come to |
//! | old | `take <Told>` | the flight is held here: it is the new one's |
//! | new | `ready` | the place is loaded |
//! | new | `plain <why>` | the flight cannot be read: a plain one at its place |
//! | new | `failed <why>` | it ends |
//! | new | `drawn` | its window has a picture |
//!
//! The end of the new one before `drawn` leaves the flight with the old one.

mod new;
mod old;
mod priority;

pub use new::{Arrived, arrive};
pub use old::{Old, Step};

use app::native::Handover;
use serde::{Deserialize, Serialize};

/// The flight, and what the program that flies it says of itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    pub flight: Handover,
    pub about: About,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    /// The window's size, pixels, and its surface's format as wgpu names it.
    pub size: (u32, u32),
    pub format: String,
    /// The display's rate, Hz.
    pub display: Option<f64>,
    /// Its session record.
    pub session: String,
}

/// The socket of the program that flies, in the program's data directory
/// (deck/install/ezfs-deck.py asks there).
pub const SOCKET: &str = "swap.sock";

/// The argument that starts a program as the new one.
pub const ARGUMENT: &str = "--take-over";
