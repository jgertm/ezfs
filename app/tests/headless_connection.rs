//! What a flight does without a connection, by the rule of
//! `platform::connection`: a request that has no answer is made again, and
//! an answer is never asked for again. The network is the test's
//! (`app::native::cut`).

use std::cell::Cell;
use std::rc::Rc;

use app::native::{Fault, cut, failures, logged, online};
use headless::{Sim, fill, flight, frames, key, menu, pause, press, start, text, until};

/// In the air, below the height where a flight waits for its ground, over
/// the flat Central Valley.
const LOW: &str = "?lat=37.90&lon=-121.45&agl=250&autopilot&speed=75&heading=90&date=2026-04-20&time=17:30";
const DAY: &str = "?agl=900&speed=60&heading=310&date=2026-04-20&time=17:30";
const NOISE: &str = "assets/clouds/noise.bin";
const AIRPORTS: &str = "assets/airports/airports.json";

fn scene(query: &str, more: &str) -> Sim {
    start(&format!("{query}&{}{more}", headless::PLAIN), headless::SMALL)
}

/// Clouds come to a flight that began under a clear sky, and so without
/// their noise.
fn clouds(sim: &mut Sim) {
    sim.set_scene(&format!("{DAY}&{}&clouds=BKN030", headless::PLAIN)).expect("a scene");
}

/// Every request for a path with `part` fails so. Counts them.
fn failing(part: &'static str, fault: Fault) -> Rc<Cell<u32>> {
    let asked = Rc::new(Cell::new(0));
    let count = asked.clone();
    cut(Some(Box::new(move |path| {
        path.contains(part).then(|| {
            count.set(count.get() + 1);
            fault
        })
    })));
    asked
}

fn back() {
    cut(None);
    online();
}

fn utc(sim: &Sim) -> f64 {
    flight(sim)["utc"].as_f64().expect("a clock")
}

fn warning(sim: &Sim) -> String {
    text(sim, "warning")
}

/// Low over ground that has not come, the flight holds where it is and says
/// why. It goes on when the connection is back, with nothing given up.
#[test]
fn a_flight_holds_without_its_ground_and_goes_on_when_it_comes() {
    let sim = &mut scene(LOW, "&stepped");
    until(sim, 900, "the flight moves", |sim| warning(sim).is_empty() && sim.completed());
    failing("", Fault::Dropped);
    for _ in 0..6000 {
        if !warning(sim).is_empty() {
            break;
        }
        sim.steps(1);
        sim.fly();
    }
    assert_eq!(warning(sim), "NO CONNECTION", "{}", flight(sim));
    let held = utc(sim);
    for _ in 0..30 {
        sim.steps(1);
        sim.fly();
    }
    assert_eq!(utc(sim), held, "the flight goes on over ground it has not");
    let said = logged();
    assert!(!said.is_empty() && said.iter().all(|line| line.contains(": no connection (cut): asked again in ")), "{said:#?}");

    back();
    for _ in 0..900 {
        sim.steps(1);
        sim.fly();
        if utc(sim) > held + 1.0 {
            break;
        }
    }
    assert!(utc(sim) > held + 1.0, "the flight did not go on: {}", warning(sim));
    assert_eq!(warning(sim), "");
    // The list is of the whole process: the tests of a status put theirs
    // in it, and this test has none.
    let given_up = failures().into_iter().filter(|failure| !failure.contains(": HTTP ")).collect::<Vec<_>>();
    assert_eq!(given_up, Vec::<String>::new());
}

/// A drop that ends with no word from the browser: the request is made
/// again by itself, after longer each time. The start waits for it.
#[test]
fn a_start_waits_for_a_connection_that_drops() {
    let drops = Cell::new(0);
    cut(Some(Box::new(move |path| {
        let cut = path.starts_with("assets/terrain/terrain.json") && drops.get() < 2;
        cut.then(|| {
            drops.set(drops.get() + 1);
            Fault::Dropped
        })
    })));
    let sim = &mut scene(DAY, "");
    frames(sim, 1);
    let said = logged();
    assert_eq!(said.len(), 2, "{said:#?}");
    assert!(said[0].ends_with("asked again in 1 s") && said[1].ends_with("asked again in 2 s"), "{said:#?}");
}

/// The clouds' noise dropped in a clear sky is no matter; a sky with cloud
/// waits for it, says so, and has it.
#[test]
fn a_sky_with_cloud_waits_for_its_noise() {
    let sim = &mut scene(DAY, "");
    failing("", Fault::Dropped);
    clouds(sim);
    until(sim, 900, "the word", |sim| warning(sim) == "NO CONNECTION");
    let held = utc(sim);
    frames(sim, 20);
    assert_eq!(utc(sim), held);
    back();
    until(sim, 3000, "the noise", |sim| sim.body("data-cloud-noise").as_deref() == Some("there"));
    until(sim, 900, "the flight", |sim| utc(sim) > held && warning(sim).is_empty());
}

/// A file the flight does not need drops without a word.
#[test]
fn what_the_flight_does_not_need_waits_without_a_word() {
    let asked = failing(NOISE, Fault::Dropped);
    let sim = &mut scene(DAY, "");
    until(sim, 900, "the noise asked for", |_| asked.get() > 0);
    let before = utc(sim);
    for _ in 0..30 {
        sim.fly();
        assert_eq!(warning(sim), "");
    }
    assert!(utc(sim) > before);
}

/// A file the server says it has not is asked for once, and stops the
/// flight that needs it with the reason.
#[test]
fn an_answer_is_not_asked_for_again() {
    let sim = &mut scene(DAY, "");
    let asked = failing(NOISE, Fault::Status(404));
    clouds(sim);
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| frames(sim, 900)));
    let why = ended.expect_err("the flight goes on").downcast::<String>().expect("a reason");
    assert!(why.contains(NOISE) && why.ends_with("HTTP 404"), "{why}");
    assert_eq!(asked.get(), 1);
}

/// A server that is unwell is asked four times in all, then its answer stands.
#[test]
fn a_server_that_stays_unwell_is_an_answer_in_the_end() {
    let sim = &mut scene(DAY, "");
    let asked = failing(NOISE, Fault::Status(503));
    clouds(sim);
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for _ in 0..900 {
            sim.fly();
            assert_ne!(warning(sim), "NO CONNECTION", "the server answers");
            // No wait of seconds between the requests.
            online();
        }
    }));
    let why = ended.expect_err("the flight goes on").downcast::<String>().expect("a reason");
    assert!(why.ends_with("HTTP 503"), "{why}");
    assert_eq!(asked.get(), 4);
}

/// The airport menu says that there is no connection, and has the index and
/// the code typed meanwhile looked up once it is back. An index the server
/// has not is not said to be loading.
#[test]
fn the_airport_menu_says_why_it_has_no_index() {
    let sim = &mut scene(DAY, "");
    failing("", Fault::Dropped);
    press(sim, "KeyI", "i");
    assert_eq!(menu(sim), "Airport");
    until(sim, 60, "the word", |sim| pause(sim)["note"] == "No connection");
    fill(sim, "airport-code", "ksql");
    assert_eq!(pause(sim)["note"], "No connection");
    back();
    until(sim, 600, "the airport", |sim| pause(sim)["airport"]["code"] == "KSQL");
}

#[test]
fn an_airport_index_that_is_not_there_is_not_loading() {
    let sim = &mut scene(DAY, "");
    let asked = failing(AIRPORTS, Fault::Status(404));
    press(sim, "KeyI", "i");
    until(sim, 60, "the reason", |sim| pause(sim)["note"].as_str().is_some_and(|note| note.contains("HTTP 404")));
    fill(sim, "airport-code", "ksql");
    assert_eq!(pause(sim)["note"], "The airport list is not available.");
    assert_eq!(asked.get(), 1);
}

/// A menu that waits for an aircraft's files without a connection can be
/// left, and what then comes of them changes nothing.
#[test]
fn a_menu_that_waits_without_a_connection_can_be_left() {
    let sim = &mut scene(DAY, "");
    press(sim, "KeyL", "l");
    failing("assets/aircraft/pc21", Fault::Dropped);
    headless::act(sim, "aircraft", "pc21");
    until(sim, 60, "the word", |sim| pause(sim)["busy"] == true && pause(sim)["note"] == "No connection");
    key(sim, "Escape");
    assert_eq!((pause(sim)["busy"].as_bool(), menu(sim).as_str()), (Some(false), "Aircraft"));
    let entry = pause(sim)["entry"].clone();
    back();
    frames(sim, 60);
    assert_eq!(pause(sim)["entry"], entry);
    key(sim, "Escape");
    assert_ne!(menu(sim), "Aircraft");
}
