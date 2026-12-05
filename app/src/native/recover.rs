//! A renderer that stops drawing, in a native program: its device lost
//! or an error nobody asked for panics where it happens
//! (`render::Renderer`), as a native program has no page to start again.
//! What the shared code asks of a recovery is here, and there never is
//! one; nor a budget: the native program draws as a desktop does.

use render::Failure;
use render::memory::Device;

use crate::App;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recovery {
    pub budget: u64,
    pub tries: u32,
    pub at: f64,
}

pub fn recovery() -> Option<Recovery> {
    None
}

pub fn device(_: &crate::platform::Window) -> Device {
    Device::default()
}

pub fn budget(_: &Device, _: Option<Recovery>) -> Option<u64> {
    None
}

pub fn stopped(_: &mut App, failure: Failure) {
    panic!("{}", failure.message);
}

/// Nothing is kept natively.
pub fn forget() {}
