//! The map on the PC-21's left display. Each case writes a picture of the
//! panel to the test's outputs, made by `raster` from the frame's triangles:
//! no GPU draws it, so what is behind the panel is black.

mod raster;

use headless::{Sim, until};
use raster::{raster, write};
use serde_json::{Value, json};

/// The Steam Deck's screen.
const DECK: (u32, u32) = (1280, 800);

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v}"))
}

fn picture(sim: &Sim, name: &str, (w, h): (u32, u32)) {
    write(name, w, h, &raster(&sim.over_picture(), w as usize, h as usize));
}

/// The left display alone, four times as large as on the Deck.
fn close(sim: &Sim, name: &str) -> Vec<u8> {
    let (w, h) = (800, 1060);
    let [x, y, k] = [313.0, 489.0, 4.0];
    let at = |[px, py, pw]: [f32; 3]| {
        let (sx, sy) = ((px + 1.0) * 640.0, (1.0 - py) * 400.0);
        [(sx - x) * k / w as f32 * 2.0 - 1.0, 1.0 - (sy - y) * k / h as f32 * 2.0, pw]
    };
    let corners: Vec<_> = sim.over_picture().into_iter().map(|(p, color, stroke)| (at(p), color, stroke)).collect();
    let pixels = raster(&corners, w as usize, h as usize);
    write(name, w, h, &pixels);
    pixels
}

/// The PC-21 over the Bay, the map whole.
fn flown(query: &str, size: (u32, u32)) -> Sim {
    let mut sim = headless::loaded(&format!("?aircraft=pc21&camera=cockpit&{query}"), size);
    whole(&mut sim);
    sim
}

/// Waits until the display shows all that is to come.
fn whole(sim: &mut Sim) {
    until(sim, 6000, "the whole map", |sim| sim.cockpit_map()["whole"] == true);
    // And one frame is drawn of it.
    headless::frames(sim, 30);
}

#[test]
fn over_the_bay() {
    let sim = flown("lat=37.55&lon=-122.20&agl=900&heading=320&speed=110&date=2026-04-20&time=19:00", DECK);
    picture(&sim, "bay-day-deck", DECK);
    let day = close(&sim, "bay-day-close");
    grounds(&sim, &day);
}

/// The other way round: the ground turns with the rose.
#[test]
fn heading_south() {
    let sim = flown("lat=37.55&lon=-122.20&agl=900&heading=150&speed=110&date=2026-04-20&time=19:00", DECK);
    let south = close(&sim, "bay-south-close");
    grounds(&sim, &south);
}

/// What the picture has at places of the real world: water, a city and a
/// field, as their colours by day are.
fn grounds(sim: &Sim, pixels: &[u8]) {
    let f = headless::flight(sim);
    let (lat, lon, heading) = (number(&f["lat"]), number(&f["lon"]), number(&f["heading"]));
    for (what, at) in [
        ("water", [37.62, -122.75]),
        ("water", [37.60, -122.24]),
        ("city", [37.335, -121.835]),
        ("land", [37.42, -121.72]),
    ] {
        let (north, east) = ((at[0] - lat) * 60.0, (at[1] - lon) * 60.0 * lat.to_radians().cos());
        let a = f64::atan2(east, north) - heading.to_radians();
        // 82.4 panel pixels are 20 NM, and one is 3.7 of the picture's.
        let r = north.hypot(east) * 82.4 / 20.0;
        let (x, y) = (20.0 + 3.7 * (103.0 + r * a.sin()), 22.0 + 3.7 * (137.5 - r * a.cos()));
        // The commonest kind of ground about there: lines cross it.
        let mut kinds = [0; 3];
        for dy in -12..=12 {
            for dx in -12..=12 {
                let i = 3 * ((y as i64 + dy) * 800 + x as i64 + dx) as usize;
                let [red, _, blue] = [pixels[i], pixels[i + 1], pixels[i + 2]].map(i32::from);
                kinds[if blue > red + 30 { 0 } else if red > blue + 70 { 1 } else { 2 }] += 1;
            }
        }
        let most = (0..3).max_by_key(|&k| kinds[k]).unwrap();
        assert_eq!(["water", "city", "land"][most], what, "{at:?} at {x:.0}, {y:.0}: {kinds:?}");
    }
}

/// From outside the panel is not in the picture: nothing is made or asked
/// for.
#[test]
fn no_map_from_outside() {
    let mut sim = headless::loaded("?aircraft=pc21&camera=chase&lat=37.55&lon=-122.20&agl=900&heading=320&speed=110&date=2026-04-20&time=19:00", DECK);
    headless::frames(&mut sim, 200);
    let map = sim.cockpit_map();
    assert!(map["seen"].is_null() && map["blocks"] == 0 && map["made"] == 0, "{map}");
}

#[test]
fn by_night() {
    let sim = flown("lat=37.55&lon=-122.20&agl=900&heading=320&speed=110&date=2026-04-20&time=07:00", DECK);
    picture(&sim, "bay-night-deck", DECK);
    close(&sim, "bay-night-close");
}

#[test]
fn ranges() {
    let mut sim = flown("lat=37.55&lon=-122.20&agl=900&heading=320&speed=110&date=2026-04-20&time=19:00", DECK);
    for range in [40, 80, 5, 10] {
        sim.map_range(range as f64);
        whole(&mut sim);
        assert_eq!(number(&sim.cockpit_map()["range"]), range as f64);
        close(&sim, &format!("bay-{range}-close"));
    }
}

/// 2026-06-21 17:00 UTC, when the recorded flight begins.
const BEGIN: f64 = 1_782_061_200.0;

/// A flight that is made up, as a receiver writes it (`headless_recording`):
/// at 110 m/s and 1500 m by these places, each turned at.
const PLACES: [[f64; 2]; 5] = [[37.40, -122.10], [37.62, -122.05], [37.72, -122.35], [37.95, -122.45], [38.10, -122.10]];

fn trace() -> Vec<u8> {
    let mut points = Vec::new();
    let mut time = 4.0;
    for leg in PLACES.windows(2) {
        let north = (leg[1][0] - leg[0][0]) * 110_990.0;
        let east = (leg[1][1] - leg[0][1]) * 111_320.0 * leg[0][0].to_radians().cos();
        let (length, track) = (f64::hypot(north, east), east.atan2(north).to_degrees().rem_euclid(360.0));
        let n = (length / 440.0).round() as usize;
        for i in 0..n {
            let k = i as f64 / n as f64;
            let at = [0, 1].map(|j| leg[0][j] + (leg[1][j] - leg[0][j]) * k);
            points.push(json!([time, at[0], at[1], 5000.0, 214.0, track, 0, null, null, "adsb_icao", 4900.0]));
            time += 4.0;
        }
    }
    json!({"icao": "abcdef", "t": "PC21", "timestamp": BEGIN, "trace": points}).to_string().into_bytes()
}

/// The route and its active leg, while the FMS flies it.
#[test]
fn a_route() {
    let name = app::native::hold_recording(trace()).unwrap();
    let sim = flown(&format!("trace={name}&date=2026-06-21&time=17:01:40"), DECK);
    let map = sim.cockpit_map();
    // Beside the route, on its first leg: 7 to 9 NM from its end.
    assert_eq!(names(&map, "active").len(), 1, "{map}");
    assert!((6.0..10.0).contains(&(number(&map["next"][0]) / 1852.0)), "{map}");
    assert!((number(&map["next"][0]) / number(&map["next"][1]) - 110.0).abs() < 15.0, "{map}");
    close(&sim, "route-close");
    picture(&sim, "route-deck", DECK);
}

fn names(map: &Value, kind: &str) -> Vec<String> {
    map["marks"].as_array().unwrap().iter().filter(|m| m["kind"] == kind).map(|m| m["name"].as_str().unwrap().to_string()).collect()
}
