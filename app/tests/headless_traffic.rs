//! The road traffic follows the flight's clock (road/README.md,
//! "Traffic"). Every vehicle's place is a function of the routes in the
//! tiles and of the odometers the renderer sends with each frame
//! (`Sim::traffic_sent`). These tests hold the odometers: they stand
//! while the pause menu is open, and the same time of a replayed flight
//! gives the same odometers, bit for bit.

use headless::{frames, json, key, menu, until};

/// Over US 101 at night, with little drawn: the odometers do not
/// depend on what is drawn.
fn query() -> String {
    format!("?lat=37.443&lon=-122.116&agl=300&heading=306&date=2026-04-20&time=22:00&{}", headless::PLAIN)
}

fn odometers(sim: &headless::Sim) -> Vec<u32> {
    sim.traffic_sent()[..32].to_vec()
}

fn utc(sim: &headless::Sim) -> f64 {
    json(sim, "data-flight")["utc"].as_f64().unwrap()
}

#[test]
fn the_traffic_stands_while_the_flight_is_paused() {
    let mut sim = headless::loaded(&query(), headless::SMALL);
    sim.draw_every_frame();
    app::native::hold_clock();
    let mut tick = |sim: &mut headless::Sim, n: usize| {
        for _ in 0..n {
            app::native::skip_clock(16.7);
            frames(sim, 1);
        }
    };
    tick(&mut sim, 5);
    let moving = odometers(&sim);
    tick(&mut sim, 5);
    assert_ne!(odometers(&sim), moving, "the traffic moves while the flight does");
    key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");
    tick(&mut sim, 2);
    let paused = odometers(&sim);
    let clock = utc(&sim);
    tick(&mut sim, 30);
    assert_eq!(utc(&sim), clock, "the flight's clock stands");
    assert_eq!(odometers(&sim), paused, "the traffic stands while the menu is open");
    key(&mut sim, "Escape");
    until(&mut sim, 600, "the menu closed", |sim| menu(sim).is_empty());
    tick(&mut sim, 5);
    assert_ne!(odometers(&sim), paused, "the traffic moves on after the pause");
}

#[test]
fn the_same_time_gives_the_same_traffic() {
    // At a fixed step: each frame moves the flight by 1/60 s.
    let stepped = format!("{}&stepped=60", query());
    let mut sim = headless::loaded(&stepped, headless::SMALL);
    sim.draw_every_frame();
    // The clock is held and moved a display's tick each frame, so that
    // every frame is drawn and sends its odometers.
    app::native::hold_clock();
    let mut fly = |sim: &mut headless::Sim| -> Vec<(f64, Vec<u32>)> {
        (0..40)
            .map(|_| {
                app::native::skip_clock(16.7);
                sim.steps(1);
                frames(sim, 1);
                (utc(sim), odometers(sim))
            })
            .collect()
    };
    let first = fly(&mut sim);
    sim.set_scene(&stepped).unwrap();
    until(&mut sim, 900, "the scene loaded again", headless::Sim::completed);
    let again = fly(&mut sim);
    assert!(first.first().unwrap().0 < first.last().unwrap().0, "the flight's clock moves: {:?}", first.iter().map(|f| f.0).collect::<Vec<_>>());
    for pair in first.windows(2) {
        assert_ne!(pair[0].1, pair[1].1, "the traffic moves from {} s to {} s", pair[0].0, pair[1].0);
    }
    for ((t1, o1), (t2, o2)) in first.iter().zip(&again) {
        assert_eq!(t1, t2, "the replay's clock");
        assert_eq!(o1, o2, "the traffic at {t1} s");
    }
}
