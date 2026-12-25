//! The weather and time menus, without a browser and without a GPU
//! (`//app:headless`): the help on "?", listing the menus' keys; a wind
//! on the nose of the aircraft standing on the runway shows on its
//! airspeed indicator and not over the ground; the night preset puts
//! the sun below the horizon and the clock at that night's midnight;
//! and cloud layers typed in the menu are the weather's.
//!
//! The picture's exposure after a change of time is a test of the
//! picture (`tests/weather.rs`).

use headless::{act, choose, discard, fill, flight, frames, json, key, menu, pause, press, readout, resume, settled, until};

type Sim = headless::Sim;

#[test]
fn the_help_shows_on_a_question_mark() {
    let sim = &mut settled(&format!("?still&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
    assert_eq!(menu(sim), "");
    sim.key_down("Slash", "?", false);
    sim.key_up("Slash");
    frames(sim, 1);
    assert_eq!(menu(sim), "Keys");
    // Every binding, in one table.
    let rows = pause(sim)["rows"].to_string();
    for label in ["weight and balance", "weather and time of day", "choose the aircraft"] {
        assert!(rows.contains(label), "{rows}");
    }
    key(sim, "Escape");
    assert_eq!(menu(sim), "Controls");
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
    resume(sim);
    // The same key without Shift is not the help.
    sim.key_down("Slash", "/", false);
    sim.key_up("Slash");
    frames(sim, 1);
    assert_eq!(menu(sim), "");
}

fn sun(sim: &Sim) -> f64 {
    pause(sim)["sun_elevation"].as_f64().unwrap_or(f64::NAN)
}

#[test]
fn wind_and_time_of_day() {
    // Noon at Palo Alto on the June solstice is 20:10 UTC.
    let sim = &mut settled("?still&date=2026-06-21&time=20:10&lights=off&turbulence=off", headless::SMALL);
    let heading = readout(sim, "hdg");
    // The default breeze, 5 kt from 300 (app/src/start.rs,
    // DEFAULT_WIND), nearly on the nose of an aircraft lined up on runway
    // 31: the airspeed indicator reads most of it standing still.
    let ias = readout(sim, "ias");
    assert!((3.0..=6.0).contains(&ias), "{ias} kt standing still in the default breeze");

    // O opens it; 20 kt straight down the runway, on the nose.
    press(sim, "KeyO", "o");
    assert_eq!(menu(sim), "Weather");
    assert!((sun(sim) - 76.0).abs() < 1.0, "the sun {} degrees up at noon", sun(sim));
    fill(sim, "wind-from", &heading.to_string());
    fill(sim, "wind-speed", "20");
    resume(sim);
    // Standing still, the airspeed indicator reads the wind at the wing:
    // of the 20 kt at 10 m, two thirds (`sim::wind`). The speed over the
    // ground stays near nothing, the brakes off and the engine idling.
    until(sim, 1500, "the wind on the airspeed indicator", |sim| readout(sim, "ias") >= 12.0);
    let (ias, gs) = (readout(sim, "ias"), readout(sim, "gs"));
    assert!(ias <= 17.0 && gs <= 3.0, "{ias} kt through the air, {gs} over the ground");

    // Night, from its preset: the sun at its lowest, the date and time
    // the menu's.
    press(sim, "KeyO", "o");
    key(sim, "Escape");
    choose(sim, "Time");
    act(sim, "preset", "night");
    let fields = pause(sim)["fields"].clone();
    // That night's midnight is 08:10 UTC the next day.
    assert_eq!((fields["date"].as_str(), fields["time"].as_str()), (Some("2026-06-22"), Some("08:10")), "{fields}");
    assert!((sun(sim) + (90.0 - 37.46 - 23.44)).abs() < 1.0, "the sun {} degrees up at midnight", sun(sim));
    resume(sim);
    // A new time is a new picture: the simulator says at once that it
    // is not settled.
    assert_eq!(sim.body("data-settled").as_deref(), Some("false"));
    frames(sim, 1);
    let utc = flight(sim)["utc"].as_f64().unwrap();
    assert!((utc - 1_782_115_800.0).abs() < 60.0, "the clock says {utc}");
    // The wind is kept.
    assert!(readout(sim, "ias") >= 15.0);
}

#[test]
fn layers_from_the_weather_menu() {
    let sim = &mut settled(&format!("?still&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
    assert_eq!(json(sim, "data-clouds")["metar"], "9999 NSC");

    // Broken stratocumulus at 1,500 ft above sea level, and few cumulus
    // above it.
    press(sim, "KeyO", "o");
    assert_eq!(menu(sim), "Weather");
    fill(sim, "clouds", "BKN015SC/025 FEW040CU");
    resume(sim);
    until(sim, 3000, "the layers", |sim| json(sim, "data-clouds")["metar"] != "9999 NSC");
    // The airport is a metre or two above sea level: 1,493 ft above it,
    // which a METAR gives as 1,400.
    assert_eq!(json(sim, "data-clouds")["metar"], "9999 BKN014 FEW039");
    // The menu shows them again, with their tops.
    press(sim, "KeyO", "o");
    assert_eq!(pause(sim)["fields"]["clouds"], "BKN015SC/025 FEW040CU/090");
    discard(sim);
}

/// The clouds' noise is not one of a clear start's files: it is asked
/// for when the picture is first complete, or as soon as the weather has
/// cloud, and no cloud is reported or drawn before it is there.
#[test]
fn a_clear_start_asks_for_the_clouds_noise_later_and_shows_no_cloud_without_it() {
    let clear = format!("?still&date=2026-04-20&time=17:30&{}", headless::PLAIN);
    let noise = |sim: &Sim| sim.body("data-cloud-noise");
    let metar = |sim: &Sim| json(sim, "data-clouds")["metar"].as_str().unwrap_or_default().to_string();

    // Under cloud it is there from the start.
    let sim = &mut headless::start(&format!("{clear}&clouds=BKN030"), headless::SMALL);
    assert_eq!(noise(sim).as_deref(), Some("there"));

    // Under a clear sky it is asked for once the picture is complete.
    let sim = &mut headless::start(&clear, headless::SMALL);
    assert_eq!(noise(sim), None);
    assert!(!sim.completed());
    for _ in 0..900 {
        if noise(sim).is_some() {
            break;
        }
        let complete = sim.completed();
        sim.fly();
        assert!(complete || noise(sim).is_none(), "asked for before the picture was complete");
    }
    assert!(noise(sim).is_some(), "never asked for");
    until(sim, 900, "the noise", |sim| noise(sim).as_deref() == Some("there"));

    // Cloud set before the page is ready: asked for at once, and the
    // sky stays clear until it has come.
    let sim = &mut headless::start(&clear, headless::SMALL);
    sim.set_scene(&format!("{clear}&clouds=BKN030")).expect("the scene with cloud");
    let mut frames_without = 0;
    for _ in 0..900 {
        sim.fly();
        let there = noise(sim).as_deref() == Some("there");
        assert!(noise(sim).is_some(), "not asked for with cloud in the weather");
        if !there {
            frames_without += 1;
            assert!(!metar(sim).contains("BKN"), "cloud reported without its noise: {}", metar(sim));
            assert!(!sim.completed(), "the picture complete without its clouds");
        } else if metar(sim).contains("BKN") {
            break;
        }
    }
    assert!(metar(sim).contains("BKN"), "no cloud once the noise had come: {}", metar(sim));
    eprintln!("{frames_without} frames waited for the noise");
}
