//! Where the simulator runs: in a browser's page (`web`), or as a native
//! program (`native`, native/). Each gives the same few things, and
//! everything else of the app is the same code on both: the error the
//! loaders fail with, how work that waits for data is run, the clock,
//! and the page's `<body>` attributes, which tools read to know where
//! the page is (`data-settled`, `data-stats`): a native program keeps
//! them in a map and reads them itself.
//!
//! Menus and the HUD use shared Rust state and GPU drawing. Browser-only
//! services include persisted flights, telemetry and sound
//! (`native/` provides the native implementations or stand-ins).

pub mod connection;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::*;

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
