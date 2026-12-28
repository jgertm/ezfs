//! What a load does to the pilot's sight, flown in the simulator without a
//! browser and without a GPU (`//app:headless`): the view from the cockpit
//! greys and narrows in a held turn and comes back, a push reddens it, and the
//! cameras outside show nothing of it or, in Air Combat, half. The figures
//! themselves are tested in `//session:eyes_test`.

use headless::{Sim, flight, loaded, pad, press, step, until};

fn cockpit(aircraft: &str, more: &str) -> Sim {
    loaded(&format!("?aircraft={aircraft}&date=2026-04-20&time=17:30&stepped=60&turbulence=off&camera=cockpit&{}{more}", headless::PLAIN), headless::SMALL)
}

/// The colour that is gone, how far the view has narrowed, how dark its middle
/// is, and how red it is.
fn sight(sim: &Sim) -> [f64; 4] {
    let all = &flight(sim)["sight"];
    ["grey", "tunnel", "dark", "red"].map(|part| all[part].as_f64().unwrap())
}

/// The sight at each step with the stick at `aft` for `seconds`.
fn flown(sim: &mut Sim, aft: f64, seconds: usize) -> Vec<[f64; 4]> {
    let mut stick = pad("stick", "standard");
    stick.axes[1] = aft;
    sim.set_pads(vec![stick]);
    (0..seconds * 60).map(|_| { step(sim); sight(sim) }).collect()
}

/// The keys and a pad's stick pull as far as they go. In a steep dive that
/// takes the colour and then the edge of the view; the turn takes the speed, and
/// so gives the sight back to a pilot who never lets go.
#[test]
fn a_full_pull_takes_the_sight_for_some_seconds() {
    let mut sim = cockpit("f4u", "&agl=4000&speed=190&pitch=-45");
    assert_eq!(sight(&sim), [0.0; 4]);
    let pull = flown(&mut sim, 1.0, 14);
    let first = |part: usize| pull.iter().position(|s| s[part] > 0.5).map(|n| n as f64 / 60.0);
    let narrow = pull.iter().filter(|s| s[1] > 0.5).count() as f64 / 60.0;
    println!("pull: half grey after {:?} s, narrow after {:?} s and for {narrow:.1} s", first(0), first(1));
    assert!(first(0).unwrap() > 1.5 && first(0) < first(1), "the colour first, then the edge");
    assert!(first(1).is_some() && narrow < 4.0);
    assert_eq!(pull.last(), Some(&[0.0; 4]));
}

#[test]
fn a_held_push_reddens() {
    let push = flown(&mut cockpit("pc21", "&agl=3000&speed=100"), -1.0, 7);
    let [grey, tunnel, dark, red] = *push.last().unwrap();
    println!("push: {red:.2} red");
    assert!(red > 0.5 && [grey, tunnel, dark] == [0.0; 3]);
}

/// `held-g` begins a flight with the load borne.
#[test]
fn a_camera_outside_shows_nothing_in_free_flight() {
    let mut sim = cockpit("f4u", "&held-g=8,8&agl=3000&speed=100");
    assert!(sight(&sim)[1] > 0.5, "{:?}", sight(&sim));
    press(&mut sim, "KeyC", "c");
    step(&mut sim);
    assert_eq!(sight(&sim), [0.0; 4]);
}

#[test]
fn a_camera_outside_shows_half_in_air_combat() {
    let mut sim = cockpit("f4u", "&mode=combat");
    until(&mut sim, 600, "the round on its ground", |sim| headless::json(sim, "data-combat")["ready"] == true);
    // A dive for speed, and out of it.
    flown(&mut sim, -0.35, 4);
    flown(&mut sim, 0.0, 6);
    let inside = (0..5).map(|_| flown(&mut sim, 1.0, 1)[59]).find(|s| s[0] > 0.1).expect("the pull greys the view");
    // The camera locked on the target is the pilot's eye too; then the chase.
    press(&mut sim, "KeyC", "c");
    step(&mut sim);
    assert!((sight(&sim)[0] - inside[0]).abs() < 0.1);
    press(&mut sim, "KeyC", "c");
    step(&mut sim);
    let outside = sight(&sim);
    println!("inside {inside:.2?}, outside {outside:.2?}");
    assert!((outside[0] / inside[0] - 0.5).abs() < 0.1 && outside[2] == 0.0);
}
