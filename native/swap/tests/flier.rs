//! The native program's part in a swap without its window and its GPU, for
//! `swap.rs`: it flies, is asked on a socket, and hands its flight over to
//! another of its kind, or takes one up. It says what it does in a file, a
//! line each, with the flight as JSON.

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use app::native::{Options, Sim};
use clap::Parser;
use swap::{About, Old, Step};

#[derive(Parser)]
struct Cli {
    #[arg(long, default_value = "")]
    query: String,
    #[arg(long)]
    take_over: bool,
    #[arg(long)]
    socket: PathBuf,
    #[arg(long)]
    says: PathBuf,
}

fn options() -> Result<Options, String> {
    let index = std::fs::read_to_string("web/terrain_tars.index").map_err(|e| e.to_string())?;
    let site = site::Site::open_indexed(".".as_ref(), &index).map_err(|e| e.to_string())?;
    Ok(Options { target: render::NativeTarget::Null, present: wgpu::PresentMode::Fifo, size: (640, 100), live: true, site })
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&cli.says).map_err(|e| e.to_string())?;
    let id = std::process::id();
    let mut says = move |what: &str, sim: &Sim| {
        let _ = file.write_all(format!("{id} {what} {}\n", sim.flight_json()).as_bytes());
    };
    let listen = || Old::listen(&cli.socket, std::env::args_os().skip(1).collect()).map_err(|e| e.to_string());
    let (mut sim, mut arrived, mut old) = if cli.take_over {
        let Some((sim, arrived)) = swap::arrive(|_: &About| options())? else { return Ok(()) };
        says("took", &sim);
        (sim, Some(arrived), None)
    } else {
        (Sim::start(options()?, &cli.query)?, None, Some(listen()?))
    };
    let about = |_: &Sim| About { size: (640, 100), format: "Bgra8Unorm".into(), display: Some(60.0), session: id.to_string() };
    let mut said = 0;
    loop {
        std::thread::sleep(Duration::from_millis(16));
        sim.fly();
        if let Some(taken) = arrived.as_mut() {
            let more = taken.frame(&mut sim);
            if old.is_none() && taken.flies() && taken.alone(Duration::ZERO) {
                says(&format!("follows-{}", taken.about().session), &sim);
                old = Some(listen()?);
            }
            if !more && old.is_some() {
                arrived = None;
            }
        } else if let Some(old) = old.as_mut() {
            let held = sim.held();
            let step = old.frame(&mut sim, about, |line| eprintln!("{id}: {line}"));
            if sim.held() != held {
                says(if held { "released" } else { "held" }, &sim);
            }
            if step == Step::Gone {
                says("gone", &sim);
                return Ok(());
            }
        }
        // Where it is about each second.
        said += 1;
        if said % 60 == 0 {
            says("flies", &sim);
        }
    }
}
