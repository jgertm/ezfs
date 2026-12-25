//! The panel of the autopilot as a table: what is pressed, and the modes and
//! the line that come of it, without a step of the flight (`panel`). How the
//! aircraft flies them is in `modes.rs`, `flc.rs` and `fms.rs`.
use session::actions::{self, Action, rows};
use session::autopilot::{self, Climb, Stands};
use session::autothrottle::Speed;
use session::flight::Flight;
use session::panel::{Lateral, Vertical, lateral, vertical};
use sim::{Aircraft, Earth};

const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
const FPM: f64 = FOOT / 60.0;

fn aircraft() -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string("assets/aircraft/pc21/flight.json").unwrap()).unwrap()
}

/// It holds 5,000 ft and the heading 270 at 200 kt.
fn holds(ac: &Aircraft) -> Flight {
    let site = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap();
    let mut f = Flight::in_air(ac, &Earth::SMOOTH, &site);
    f.autopilot = autopilot::engage(ac, &Earth::SMOOTH, &f.state, &f.controls).unwrap();
    let ap = &mut f.autopilot;
    (ap.altitude, ap.levelling, ap.now) = (Some(5000.0 * FOOT), false, Some((5000.0 * FOOT, 0.0)));
    (ap.heading, ap.airspeed, ap.range) = (Some(270f64.to_radians()), Some(Speed::Ias(200.0 * KNOT)), (80.0 * KNOT, 370.0 * KNOT));
    f
}

/// The rows as they are pressed: a letter, and `+` right, `-` left, `!` A.
fn press(ac: &Aircraft, f: &mut Flight, keys: &str) {
    for key in keys.split_whitespace() {
        let (row, way) = key.split_at(key.len() - 1);
        let row = match row {
            "lat" => Action::Lateral,
            "hdg" => Action::Heading,
            "vert" => Action::Vertical,
            "alt" => Action::Altitude,
            "vs" => Action::Climb,
            "spd" => Action::Speed,
            other => panic!("{other}"),
        };
        actions::change(ac, f, row, match way { "+" => 1, "-" => -1, _ => 0 });
    }
}

/// The line, with what is armed in round brackets, and what is only selected
/// in square ones.
fn line(f: &Flight) -> String {
    let part = |(text, stands): (String, Stands)| match stands {
        Stands::Active => text,
        Stands::Armed => format!("({text})"),
        Stands::Selected => format!("[{text}]"),
        Stands::Short => format!("!{text}"),
    };
    autopilot::annunciation(&f.autopilot).into_iter().map(part).collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Copy)]
enum From {
    /// It holds its altitude, by its power as it is.
    Alt,
    /// The same with the autothrottle on.
    Autothrottle,
    /// It climbs at 1,000 ft/min through 5,200 ft to 6,000.
    Vs,
    /// FLC at 200 kt, there.
    Flc,
}

#[test]
fn what_is_pressed_makes_the_modes() {
    use Lateral::*;
    use Vertical::*;
    let ac = aircraft();
    let table = [
        // A value alone moves nothing.
        (From::Alt, "", Hdg, Alt, "AP HDG 270 ALT 5000", "HOLD"),
        (From::Alt, "alt+ alt+", Hdg, Alt, "AP HDG 270 ALT 5000 [SEL 6000]", "VS"),
        (From::Autothrottle, "alt+ alt+", Hdg, Alt, "AP HDG 270 ALT 5000 [SEL 6000]", "FLC"),
        (From::Alt, "alt+ alt-", Hdg, Alt, "AP HDG 270 ALT 5000", "HOLD"),
        (From::Alt, "hdg+ vs+ spd+", Hdg, Alt, "AP HDG 280 ALT 5000", "HOLD"),
        (From::Alt, "lat- hdg+", Lvl, Alt, "AP LVL ALT 5000", "HOLD"),
        // A flies it: FLC where the autothrottle has the power, else VS.
        (From::Autothrottle, "alt+ alt+ alt!", Hdg, Flc, "AP HDG 270 FLC 200 KT (ALT 6000)", "ARMED"),
        (From::Alt, "alt- alt- vs- vs!", Hdg, Vs, "AP HDG 270 VS -700 (ALT 4000)", "ARMED"),
        (From::Alt, "alt!", Hdg, Alt, "AP HDG 270 ALT 5000", "HOLD"),
        (From::Alt, "lat- hdg+ hdg!", Hdg, Alt, "AP HDG 280 ALT 5000", "HOLD"),
        // The mode's row acts at once.
        (From::Alt, "alt+ vert+ vert+", Hdg, Flc, "AP HDG 270 FLC 200 KT (ALT 5500)", "ARMED"),
        (From::Alt, "spd- alt+ vert+ vert+", Hdg, Flc, "AP HDG 270 FLC 190 KT (ALT 5500)", "ARMED"),
        (From::Alt, "vert+ vert+", Hdg, Flc, "AP HDG 270 FLC 200 KT [SEL 5000]", "HOLD"),
        (From::Vs, "vert-", Hdg, Alt, "AP HDG 270 ALT", "HOLD"),
        (From::Vs, "vert+", Hdg, Flc, "AP HDG 270 FLC 200 KT (ALT 6000)", "ARMED"),
        // What a mode flies acts at once; it goes on to the new altitude, but
        // away from it there is no capture.
        (From::Vs, "vs+", Hdg, Vs, "AP HDG 270 VS +1100 (ALT 6000)", "ARMED"),
        (From::Vs, "alt+", Hdg, Vs, "AP HDG 270 VS +1000 (ALT 6500)", "ARMED"),
        (From::Vs, "alt- alt- alt-", Hdg, Vs, "AP HDG 270 VS +1000 [SEL 4500]", "AWAY"),
        (From::Vs, "alt- alt- alt- vs- vs- vs- vs- vs- vs- vs- vs- vs- vs- vs-", Hdg, Vs, "AP HDG 270 VS -100 (ALT 4500)", "ARMED"),
        (From::Flc, "spd-", Hdg, Flc, "AP HDG 270 FLC 190 KT (ALT 6000)", "ARMED"),
        (From::Flc, "alt- alt- alt-", Hdg, Flc, "AP HDG 270 FLC 200 KT (ALT 4500)", "ARMED"),
        (From::Flc, "vert-", Hdg, Vs, "AP HDG 270 VS +2000 (ALT 6000)", "ARMED"),
        // NAV and VNAV only where there is a path.
        (From::Alt, "lat+ vert+ vert+ vert+", Hdg, Flc, "AP HDG 270 FLC 200 KT [SEL 5000]", "HOLD"),
    ];
    let mut wrong = vec![];
    for (from, keys, lat, vert, shows, note) in table {
        let mut f = holds(&ac);
        match from {
            From::Alt => {}
            From::Autothrottle => f.autothrottle.speed = Some(Speed::Ias(200.0 * KNOT)),
            From::Vs | From::Flc => {
                let (by, climb) = if matches!(from, From::Vs) { (Climb::Vs(1000.0 * FPM), 1000.0) } else { (Climb::Flc(Speed::Ias(200.0 * KNOT)), 2000.0) };
                let ap = &mut f.autopilot;
                (ap.altitude, ap.changing, ap.armed, ap.now) = (Some(6000.0 * FOOT), Some(by), true, Some((5200.0 * FOOT, climb * FPM)));
            }
        }
        press(&ac, &mut f, keys);
        f.actions.panel = true;
        let word = rows(&ac, &f).into_iter().find(|r| r.action == Action::Altitude).unwrap().note;
        let got = (lateral(&f), vertical(&f), line(&f), word);
        if got != (lat, vert, shows.to_string(), note) {
            wrong.push(format!("{keys:?}: {got:?}, not {:?}", (lat, vert, shows, note)));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The rows are the same in every mode, and those of a value that no mode
/// flies are dim.
#[test]
fn the_rows_stay_and_the_idle_ones_are_dim() {
    let ac = aircraft();
    let shown = |keys: &str| {
        let mut f = holds(&ac);
        press(&ac, &mut f, keys);
        f.actions.panel = true;
        rows(&ac, &f)
    };
    let labels = |keys: &str| shown(keys).into_iter().map(|r| r.label).collect::<Vec<_>>();
    assert_eq!(labels(""), ["Autopilot", "Lateral mode", "Heading", "Vertical mode", "Altitude", "Vert speed", "Speed", "Autothrottle"]);
    for (keys, dim) in [("", vec!["Vert speed", "Speed"]), ("lat- vert+", vec!["Heading", "Speed"]), ("alt+ vert+ vert+", vec!["Vert speed"]), ("vert+ vert+", vec!["Vert speed", "Speed"])] {
        assert_eq!(labels(keys), labels(""));
        assert_eq!(shown(keys).into_iter().filter(|r| r.dim).map(|r| r.label).collect::<Vec<_>>(), dim, "{keys}");
    }
    let mut off = holds(&ac);
    (off.autopilot.engaged, off.actions.panel) = (false, true);
    assert_eq!(rows(&ac, &off).into_iter().map(|r| r.label).collect::<Vec<_>>(), ["Autopilot", "Speed", "Autothrottle"]);
}
