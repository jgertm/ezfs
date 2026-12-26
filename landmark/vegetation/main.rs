mod clear;
mod corridor;
mod floor;
mod kinds;
mod regional;
mod street;
mod unmapped;

use clap::Parser;

#[derive(Parser)]
enum Command {
    Trees(Box<regional::Region>),
    Floor(floor::Floor),
}

fn main() -> Result<(), String> {
    match Command::parse() {
        Command::Trees(args) => regional::run(*args),
        Command::Floor(args) => floor::run(args),
    }
}
