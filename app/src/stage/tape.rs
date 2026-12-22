//! No session record in the native scene program (`//app:stage_native`):
//! `app/src/native/tape.rs` is the native program's.

use super::Sim;

pub struct Recording;

impl Sim {
    pub(super) fn tape(&mut self) -> Option<&mut ::record::Tape> {
        None
    }

    pub(super) fn record_frame(&mut self, _: f64) {}
}
