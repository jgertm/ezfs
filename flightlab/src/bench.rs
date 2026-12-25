//! Times the simulation step.
//!
//!     bazelisk run -c opt //flightlab:bench
//!
//! The step runs 250 times a second beside the renderer, so it has
//! 4000 microseconds and should use a small fraction of one percent of
//! them. Four flights are timed: cruise, where only the strips and the
//! propeller work; cruise in the living air, with its gusts;
//! low over the runway, where every strip also has a mirror image; and
//! parked, where the gear does. It also counts heap
//! allocations made by the step, which must be none.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use clap::Parser;
use flightlab::Day;
use flightlab::trim::{Problem, trim};
use glam::DVec3;
use sim::atmosphere::Weather;
use sim::{Controls, DT, Earth, State, step};

/// Counts allocations, to show the step makes none.
struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[derive(Parser)]
#[command(about = "Time the simulation step")]
struct Args {
    /// The built flight model file.
    #[arg(long, default_value = "assets/aircraft/c172sp/flight.json")]
    flight: String,
    /// Steps to time in each flight.
    #[arg(long, default_value_t = 200_000)]
    steps: usize,
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    Day::STANDARD.earth(|earth| {
        let cruise = trim(&ac, earth, &Problem::level(1500.0, 55.0));
        let wheels = ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max);
        let low = trim(&ac, earth, &Problem::level(wheels + 1.0, 40.0));
        let site = flightlab::site();
        let parked = State::parked(&ac, earth, site.lat, site.lon, 0.0);
        let brakes = Controls { brake: 1.0, ..Controls::default() };
        let living = Earth { weather: Weather { wind: DVec3::new(-4.0, 3.0, 0.0), ..earth.weather }, utc: Some(1_776_718_800.0), ..*earth };
        for (name, earth, start, controls) in [
            ("cruise", earth, cruise.state, cruise.controls),
            ("in rough air", &living, cruise.state, cruise.controls),
            ("in ground effect", earth, low.state, low.controls),
            ("parked", earth, parked, brakes),
        ] {
            let before = ALLOCATIONS.load(Ordering::Relaxed);
            let started = Instant::now();
            // Restart from the same state now and then, so that the flight
            // timed is the one named.
            let mut s = start;
            for i in 0..args.steps {
                if i % 250 == 0 {
                    s = start;
                }
                // As a flight does each frame.
                if i % 4 == 0 {
                    s.around = s.around.after(earth, s.time, &sim::geodesy::local(s.pos));
                }
                s = step(&ac, earth, &s, &controls, DT);
            }
            let each = started.elapsed().as_secs_f64() / args.steps as f64;
            let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
            std::hint::black_box(s);
            println!(
                "{name:17} {:6.2} microseconds a step, {:.2} % of real time, {allocations} allocations",
                each * 1e6,
                each / DT * 100.0
            );
            assert_eq!(allocations, 0, "the step allocates");
        }
    });
}
