//! A load test of the public site (deploy/README.md, "Load testing"):
//! virtual players asking for what a real page asks for, when it asks,
//! against the live site within a budget of its free tiers, or against
//! the stand-in on this machine. The pure parts: what each player asks
//! for (`plan`), the hostile cases (`cases`), what a run may spend
//! (`budget`), and what it measured (`stats`). The binary (src/main.rs)
//! sends the requests.

pub mod budget;
pub mod cases;
pub mod plan;
pub mod stats;
