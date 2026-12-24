//! No tree in the picture is left out, and none is drawn in too coarse a
//! shape: the renderer chooses groups of trees from a camera on a grid
//! (`render::gpu`, `prepare_placed`), and here each tree is judged by
//! itself from where the camera truly is, in every frame of a flight.

/// The Steam Deck's picture.
const DECK: (u32, u32) = (1280, 720);

/// Low over Palo Alto's street trees and gardens.
const PALO_ALTO: &str = "lat=37.4480&lon=-122.1700&heading=130";

/// Flies `track` at `speed`, m/s, for `seconds`, 30 frames a second.
fn fly(track: &str, speed: f64, seconds: f64) {
    let query = format!("?{track}&speed={speed}&carried&hide-aircraft&camera=cockpit&stepped=30&date=2026-04-20&time=18:30");
    let sim = &mut headless::loaded(&query, DECK);
    sim.draw_every_frame();
    let (mut most, mut error, mut drawn) = (0, 0f32, 0);
    for frame in 0..(seconds * 30.0) as usize {
        sim.steps(1);
        sim.fly();
        let seen = sim.renderer().trees_seen();
        assert_eq!(seen.missing, 0, "frame {frame}: {seen:?}");
        most = most.max(seen.in_sight);
        drawn = drawn.max(seen.drawn);
        error = error.max(seen.error);
    }
    println!("{track} at {speed} m/s: at most {most} trees in sight, {drawn} drawn, off by {error:.3} pixels; last {:?}", sim.renderer().trees_seen());
    // Enough to judge by. Only a tree of a run that is drawn whole counts
    // (`render::thin`).
    assert!(most > 500, "only {most} trees in sight");
    assert!(error <= render::SHAPE_ERROR, "a crown {error} pixels off");
}

#[test]
fn the_172_low_down() {
    fly(&format!("{PALO_ALTO}&agl=60"), 50.0, 4.0);
}

/// Twice as fast as the T-38 low down, and in a bank.
#[test]
fn mach_2_in_a_bank() {
    fly(&format!("{PALO_ALTO}&agl=229&bank=60"), 686.0, 4.0);
}

/// What stays in sight stays in the renderer, far beyond where it casts a
/// shadow: a level is dropped some 600 frames after it was last drawn.
/// The scale is fixed: a slow machine would choose a smaller picture, which
/// needs fewer trees.
#[test]
fn trees_in_sight_are_kept() {
    let sim = &mut headless::loaded(&format!("?{PALO_ALTO}&agl=229&paused&scale=off&hide-aircraft&camera=cockpit&date=2026-04-20&time=18:30"), DECK);
    sim.draw_every_frame();
    let first = {
        headless::frames(sim, 10);
        sim.renderer().trees_seen().drawn
    };
    for _ in 0..70 {
        headless::frames(sim, 10);
        assert_eq!(sim.renderer().trees_seen().drawn, first);
        assert!(sim.unfinished().is_empty(), "waits for {:?}", sim.unfinished());
    }
}
