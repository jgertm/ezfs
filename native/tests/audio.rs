//! Native audio without a window or GPU.
mod platform { pub struct Window; }
#[path = "../../app/src/native/audio.rs"]
mod audio;
