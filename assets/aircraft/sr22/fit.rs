//! Fits flight.toml to the handbook: see flightlab/src/fitting.rs.

#[path = "handbook.rs"]
mod handbook;

fn main() {
    flightlab::fitting::main(handbook::checks);
}
