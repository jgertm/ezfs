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
//! allocations made by the step, which must be none. A helicopter's
//! (`--flight assets/aircraft/r22/flight.json`) low flight is a hover.
//!
//! Then whole frames of a flight session in cruise, 60 a second, with none
//! of the automatics and with each more of them: the autopilot, the
//! autothrottle, and the FMS on a path.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use clap::Parser;
use flightlab::Day;
use flightlab::trim::{Problem, trim};
use flightpath::{Path, Point};
use glam::DVec3;
use input::{Inputs, Keys, Tracking};
use session::flight::{Flight, begin_on, tick_along};
use sim::atmosphere::Weather;
use sim::geodesy::Geodetic;
use sim::{Aircraft, Controls, DT, Earth, State, step};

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
        let wheels = ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max);
        let level = |height: f64, speed: f64| {
            if ac.helicopter.is_some() {
                let (_, state, controls) = flightlab::hover::power(&ac, earth, height, if height < 100.0 { 0.0 } else { 40.0 }, 0.0).expect("level flight");
                return (state, controls);
            }
            let t = trim(&ac, earth, &Problem::level(height, speed));
            (t.state, t.controls)
        };
        let (cruise, low) = (level(1500.0, 55.0), level(wheels + 1.0, 40.0));
        let site = flightlab::site();
        let parked = State::parked(&ac, earth, site.lat, site.lon, 0.0);
        let brakes = Controls { brake: 1.0, ..Controls::default() };
        let living = Earth { weather: Weather { wind: DVec3::new(-4.0, 3.0, 0.0), ..earth.weather }, utc: Some(1_776_718_800.0), ..*earth };
        for (name, earth, start, controls) in [
            ("cruise", earth, cruise.0, cruise.1),
            ("in rough air", &living, cruise.0, cruise.1),
            ("in ground effect", earth, low.0, low.1),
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
    if ac.helicopter.is_none() {
        frames(&ac, args.steps / 20);
    }
}

/// Times `count` frames of a session with each of the automatics.
fn frames(ac: &Aircraft, count: usize) {
    const FRAME: f64 = 1.0 / 60.0;
    let earth = &Earth::SMOOTH;
    // North at 55 m/s for the time of it, a point every 5 s.
    let points = (0..=(count as f64 * FRAME / 5.0) as usize + 2).map(|i| Point::new(5.0 * i as f64, Geodetic { lat: i as f64 * 5.0 * 55.0 / 6.37e6, lon: 0.0, height: 1500.0 }));
    let path = Path::new(points.collect()).expect("a path");
    let all = begin_on(ac, earth, &path, 0.0).expect("on the path").solved(ac, earth);
    let off = Flight { fms: Default::default(), autopilot: Default::default(), autothrottle: Default::default(), ..all };
    let mut ap = session::autopilot::toggle(ac, earth, &off.autopilot, &off.state, &off.controls);
    ap.altitude = all.autopilot.altitude.or(ap.altitude);
    let flown = [("no automatics", off), ("autopilot", Flight { autopilot: ap, ..off }), ("and autothrottle", Flight { autopilot: ap, autothrottle: all.autothrottle, ..off }), ("and FMS", all)];
    let (keys, tracking) = (Keys::default(), Tracking::default());
    let inputs = Inputs::new(&keys, &tracking);
    for (name, start) in flown {
        let mut flight = start;
        let mut times: Vec<f64> = (0..count)
            .map(|_| {
                let started = Instant::now();
                flight = tick_along(ac, earth, Some(&path), &flight, &inputs, FRAME);
                started.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / count as f64;
        println!("{name:17} {mean:6.0} microseconds a frame, {:.0} at the median, {:.0} in the slowest hundredth", times[count / 2], times[count * 99 / 100]);
        assert!(flight.fms.engaged == start.fms.engaged && flight.autopilot.engaged == start.autopilot.engaged, "{name}: not flown so to the end");
    }
}
