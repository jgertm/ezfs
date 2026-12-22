//! The public site on Cloudflare: the release laid out (`release`), the
//! buckets and the Worker it goes to (`store`, `host`), and publishing,
//! checking, rolling back and pulling telemetry (`publish`), and what
//! the tool says of it (`report`).
//! deploy/README.md says what goes where and why.

pub mod host;
pub mod http;
pub mod publish;
pub mod release;
pub mod report;
pub mod sigv4;
pub mod store;

/// The Workers runtime's date the script is written for.
pub const COMPATIBILITY_DATE: &str = "2026-12-01";
