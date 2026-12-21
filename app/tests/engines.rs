//! The shipped page in each browser engine that the user flies with:
//! it starts, draws, flies, and opens its pause menu, with no WebGPU
//! error (`page::starts`). Chrome passes the same checks in the smoke
//! test (smoke.rs). This is Firefox's, on the GPU worker.
//!
//! A browser test: what is tested is the browser's own WebGPU, and its
//! own compiler of the page's shaders (naga in Firefox, Tint in Chrome).
//! Firefox on Linux draws on Vulkan; the Metal of a Mac is not tested
//! here (render/src/gpu.rs checks the shaders' translation to Metal).

mod page;

use std::io;

#[test]
fn the_page_starts_and_flies_in_firefox() -> io::Result<()> {
    let query = format!("wind=0,0&{}&{}", page::SCALE, page::DAY);
    let renderer = browser::Renderer::of_test()?;
    let (server, mut firefox) = page::open_in(&query, |width, height| browser::Firefox::launch(width, height, renderer))?;
    page::starts(&mut firefox)?;

    // Firefox tells the page nothing of its adapter. That it draws on
    // the worker's GPU, and not on a CPU, the GPU's own count of its
    // memory says.
    let held = firefox.gpu_mib()?;
    eprintln!("Firefox's processes hold {held} MiB of the GPU's memory");
    assert!(held > 0, "Firefox holds none of the GPU's memory: it does not draw on it");
    let allowed: u64 = std::env::var(browser::GPU_MIB).ok().and_then(|mib| mib.parse().ok()).unwrap_or(u64::MAX);
    assert!(held <= allowed, "Firefox holds {held} MiB of the GPU's memory and the test said {allowed}: give its rule gpu_mib = {}", held * 13 / 10);
    eprintln!("The worker: {}", browser::firefox::worker_state());
    firefox.passed();
    let _ = server;
    Ok(())
}
