//! The positions of the flap lever in each aircraft of the fleet, as the
//! player reads them in the Aircraft Actions, one notch at a time.
use session::actions::{self, Action};
use session::flight::Flight;
use sim::aircraft::Input;
use sim::{Aircraft, Earth};

/// What the handbook of each aircraft names, from up to full. An aircraft
/// without flaps has none.
const LEVERS: [(&str, &[&str]); 10] = [
    ("b738", &["up", "1", "2", "5", "10", "15", "25", "30", "40"]),
    ("bf109", &["up", "10", "20", "30", "42"]),
    ("c172sp", &["up", "10", "20", "30"]),
    ("crj7", &["up", "1", "8", "20", "30", "45"]),
    ("f4u", &["up", "10", "20", "30", "40", "50"]),
    ("pa28", &["up", "10", "25", "40"]),
    ("pc21", &["up", "20", "34"]),
    ("r22", &[]),
    ("sr22", &["up", "50%", "100%"]),
    ("t38a", &["up", "60%", "100%"]),
];

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

/// The lever's positions as the menu shows them, notch by notch until the
/// lever goes no farther.
fn shown(ac: &Aircraft) -> Vec<String> {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    let start = Flight::in_air(ac, &Earth::SMOOTH, &airport.site("31").unwrap());
    let up = Flight { controls: sim::Controls { flaps: 0.0, ..start.controls }, ..start };
    let notches = std::iter::successors(Some(up), |f| {
        let mut next = *f;
        actions::change(ac, &mut next, Action::Flaps, 1);
        (next.controls.flaps > f.controls.flaps).then_some(next)
    });
    notches.map(|f| actions::rows(ac, &f).into_iter().find(|r| r.action == Action::Flaps).unwrap().value).collect()
}

/// The whole fleet: an aircraft that this list or its own data leaves out
/// fails.
#[test]
fn each_flap_lever_has_the_names_of_its_handbook() {
    let mut fleet: Vec<String> = std::fs::read_dir("assets/aircraft").unwrap().map(|d| d.unwrap().file_name().into_string().unwrap()).collect();
    fleet.sort();
    assert_eq!(fleet, LEVERS.map(|(id, _)| id), "the fleet, and the aircraft with a list here");
    for (id, names) in LEVERS {
        let ac = aircraft(id);
        if !ac.description.flaps.contains_key(&Input::Flap) {
            assert!(names.is_empty(), "{id} has no flaps");
            continue;
        }
        assert!(!ac.description.flap_positions.is_empty(), "{id} has flaps and no [[flap_positions]]");
        let shown = shown(&ac);
        println!("{id}: {}", shown.join(" "));
        assert_eq!(shown, names, "{id}");
    }
}
