//! The panel's rate under gamescope, the compositor of the Steam Deck's Gaming Mode.
//!
//! Gamescope writes the panel's current rate, Hz, in the root window's `GAMESCOPE_DISPLAY_REFRESH_RATE_FEEDBACK`
//! (ValveSoftware/gamescope src/steamcompmgr.cpp, `update_mode_atoms`, line 9783 at commit 9de20ffe).
//! The modes of gamescope's Xwayland are emulated at one rate and do not follow the panel
//! (src/wlserver.cpp, lines 2046 to 2078 at the same commit). The monitor's rate that winit gives is thus 89.89 Hz
//! on a Deck OLED, also when Steam's per-game setting has set the panel to 60 Hz.
//!
//! The program only reads the property. It never sets the panel's rate: gamescope has no request for one
//! program's rate. Its one request (`gamescope_control.set_app_target_refresh_cycle`) sets the rate for all
//! programs, and it stays after a program that sets it stops. Steam's per-game setting is the way (deck/README.txt).

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

const FEEDBACK: &[u8] = b"GAMESCOPE_DISPLAY_REFRESH_RATE_FEEDBACK";

/// A connection to the X server of `DISPLAY`, where it is gamescope's.
pub struct Gamescope {
    connection: RustConnection,
    root: Window,
    feedback: Atom,
}

impl Gamescope {
    /// The X server of `DISPLAY`, where its root window has gamescope's property. None elsewhere: another X
    /// server, Wayland, no display.
    pub fn open() -> Option<Gamescope> {
        std::env::var_os("DISPLAY")?;
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let feedback = connection.intern_atom(true, FEEDBACK).ok()?.reply().ok()?.atom;
        if feedback == x11rb::NONE {
            return None;
        }
        let gamescope = Gamescope { connection, root, feedback };
        gamescope.hz().map(|_| gamescope)
    }

    /// The panel's rate now, Hz.
    pub fn hz(&self) -> Option<f64> {
        let reply = self.connection.get_property(false, self.root, self.feedback, AtomEnum::CARDINAL, 0, 1).ok()?.reply().ok()?;
        let hz = reply.value32()?.next()?;
        (hz > 0).then_some(f64::from(hz))
    }
}
