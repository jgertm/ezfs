//! The simulator without a browser and without a GPU, for tests of what
//! it does: `app::native::Sim`, the page's own start and frames, on
//! wgpu's no-op device (`render::NativeTarget::Null`). Keys, pads, the
//! pointer and the mouse go in as the native program gives them; what
//! the page would publish in its `<body>` (`data-flight`,
//! `data-controls`, `data-pause`) is read back.
//!
//! Nothing is drawn: a test of the picture is a `browser_test`.

use std::path::PathBuf;
use std::time::Instant;

pub use app::native::Sim;
use serde_json::Value;

/// The site's tars, as the build lists them (`:site_tars`).
const TARS: &str = "app/headless/site_tars.txt";

/// Starts the simulator as the page with `query` as its address would
/// start, `width` by `height` pixels. The site is the test's runfiles.
pub fn start(query: &str, (width, height): (u32, u32)) -> Sim {
    let root = PathBuf::from(".");
    let tars = std::fs::read_to_string(root.join(TARS)).unwrap_or_else(|e| panic!("{TARS}: {e}"));
    let site = site::Site::open(&root, &tars).unwrap_or_else(|e| panic!("the site: {e}"));
    let options = app::native::Options { target: render::NativeTarget::Null, present: wgpu::PresentMode::Fifo, size: (width, height), site };
    let began = Instant::now();
    let sim = Sim::start(options, query).unwrap_or_else(|e| panic!("the start with {query:?}: {e}"));
    eprintln!("headless: started {query:?} in {:.2} s", began.elapsed().as_secs_f64());
    sim
}

/// Frames of flight, as the display asks for them.
pub fn frames(sim: &mut Sim, n: usize) {
    for _ in 0..n {
        sim.fly();
    }
}

/// Frames until `done` says so; panics after `most` of them.
pub fn until(sim: &mut Sim, most: usize, what: &str, done: impl Fn(&Sim) -> bool) -> usize {
    for n in 0..most {
        if done(sim) {
            return n;
        }
        sim.fly();
    }
    panic!("{what}: not after {most} frames");
}

/// An attribute of the page's `<body>` that holds JSON, parsed.
pub fn json(sim: &Sim, name: &str) -> Value {
    let text = sim.body(name).unwrap_or_else(|| panic!("the page has no {name}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}: {text}"))
}

/// A key pressed and let go, by its `KeyboardEvent.code` and `.key`.
pub fn press(sim: &mut Sim, code: &str, key: &str) {
    sim.key_down(code, key, false);
    sim.key_up(code);
}
