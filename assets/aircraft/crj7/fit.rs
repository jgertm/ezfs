//! Fits flight.toml to the published figures: see flightlab/src/fitting.rs.

use sim as _;

#[path = "handbook.rs"]
mod handbook;

fn main() {
    flightlab::fitting::main(handbook::checks);
}
