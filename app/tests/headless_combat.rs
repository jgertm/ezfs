//! Air Combat in the simulator, without a browser and without a GPU
//! (`//app:headless`): a scripted pilot shoots targets down by what the
//! display shows, a burst that misses scores nothing, a wreck ends the
//! round and a key begins the next, a pause stops it, and each of the
//! controls fires. Free flight has none of it. The rules themselves are
//! tested in `//combat:combat_test`.

use headless::{Sim, act, button, choose, flight, frames, json as data, key, loaded, menu, pad, pause, press, resume, tap, until};
use serde_json::{Value, json};

const RATE: f64 = 60.0;

fn query(more: &str) -> String {
    format!("?aircraft=f4u&date=2026-04-20&time=17:30&stepped={RATE}&{}{more}", headless::PLAIN)
}

fn combat(sim: &Sim) -> Value {
    data(sim, "data-combat")
}

/// A round just begun.
/// In smooth air: the scripted pilot aims by the picture alone and cannot
/// tell a gust from a target that turns.
fn round() -> Sim {
    armed("&turbulence=off")
}

/// A round with `more` in its address.
fn armed(more: &str) -> Sim {
    let mut sim = loaded(&query(&format!("&mode=combat&camera=cockpit{more}")), headless::SMALL);
    until(&mut sim, 600, "the round on its ground", |sim| combat(sim)["ready"] == true);
    sim
}

/// One step of the flight, a sixtieth of a second, flown.
fn step(sim: &mut Sim) {
    sim.steps(1);
    until(sim, 60, "a step", |sim| sim.body("data-steps").as_deref() == Some("0"));
}

fn fired(sim: &Sim) -> u64 {
    combat(sim)["fired"].as_u64().unwrap()
}

/// The pilot: puts the sight on the target chosen by banking towards it
/// and pulling, and fires when they are close, until `seconds` are over.
/// Goes over a target it reaches, and on until there is room to turn back
/// to it. The display alone says where both are. Also how much of the fight
/// had a view that was less than half, and a dark one: 0 to 1.
fn fight(sim: &mut Sim, seconds: f64, done: impl Fn(&Value) -> bool) -> (Value, [f64; 2]) {
    let mut stick = pad("stick", "standard");
    let mut was = (0.0, 0.0);
    // What the stick is held aft by to keep the sight on: learned.
    let mut held = 0.0;
    // The target gone past, until there is room to turn back.
    let mut past = None;
    let mut blind = [0.0; 2];
    for n in 0..(seconds * RATE) as usize {
        let c = combat(sim);
        if done(&c) || !c["over"].is_null() {
            return (c, blind.map(|steps| steps / n as f64));
        }
        let f = flight(sim);
        for (steps, part) in blind.iter_mut().zip(["tunnel", "dark"]) {
            *steps += f64::from(u8::from(f["sight"][part].as_f64().unwrap() > 0.5));
        }
        let bank = f["bank"].as_f64().unwrap();
        let target = &c["targets"][c["chosen"].as_u64().unwrap() as usize];
        let distance = target["distance"].as_f64().unwrap();
        // In the picture or, with the view locked, where the picture ahead
        // would have it.
        let f35 = 1.0 / 35f64.to_radians().tan();
        let ahead = |v: &Value| {
            let (yaw, pitch) = (v[0].as_f64()?.to_radians(), v[1].as_f64()?.to_radians());
            (yaw.cos() > 0.1).then(|| (yaw.tan() * f35, pitch.tan() / yaw.cos() * f35))
        };
        let locked = !f["lock"].is_null();
        let at = |v: &Value, nose: &Value| if locked { ahead(nose) } else { Some((v[0].as_f64()? * 6.4, v[1].as_f64()?)) };
        let chosen = c["chosen"].as_u64();
        past = if distance < 260.0 { chosen } else { past.filter(|_| past == chosen && distance < 1900.0) };
        let level = 0.1 - f["pitch"].as_f64().unwrap() * 0.05;
        let (across, up) = match (at(&target["at"], &target["nose"]), at(&c["reticle"], &c["aim"])) {
            _ if past.is_some() => (0.0, if distance < 260.0 { 0.7 } else { level }),
            (Some(t), Some(r)) => (t.0 - r.0, t.1 - r.1),
            // Behind: round to the right, level.
            _ => (3.0, 0.4 - f["pitch"].as_f64().unwrap() * 0.05),
        };
        let banked = (across * 300.0).clamp(-65.0, 65.0);
        let turning = (across.abs().min(1.0)) * bank.abs() / 60.0 * 0.45;
        let rate = ((across - was.0) * RATE, (up - was.1) * RATE);
        was = (across, up);
        if across.abs() < 0.3 && up.abs() < 0.3 {
            held = f64::clamp(held + up * 4.0 / RATE, -0.4, 0.6);
        }
        stick.axes[0] = ((banked - bank) * 0.045).clamp(-1.0, 1.0);
        // Aft is positive on a pad's stick.
        stick.axes[1] = (up * 2.5 + rate.1.clamp(-2.0, 2.0) * 0.3 + held + turning).clamp(-0.6, 0.85);
        // The rudder brings the nose across the last of it.
        let rudder = (across * 2.5 + rate.0.clamp(-2.0, 2.0) * 0.3).clamp(-0.6, 0.6);
        stick.buttons[7] = rudder.max(0.0);
        stick.buttons[6] = (-rudder).max(0.0);
        stick.timestamp += 1.0;
        let close = across.abs() < 0.05 && up.abs() < 0.05 && distance < 900.0;
        stick.buttons[0] = f64::from(u8::from(close));
        sim.set_pads(vec![stick.clone()]);
        step(sim);
    }
    (combat(sim), blind.map(|steps| steps / (seconds * RATE)))
}

#[test]
fn a_pilot_shoots_targets_down_and_scores() {
    let mut sim = round();
    let start = combat(&sim);
    assert_eq!((start["score"].as_u64(), start["left"].as_u64(), &start["over"]), (Some(0), Some(12), &Value::Null));
    // In the air at speed, the first target ahead and in the picture.
    let f = flight(&sim);
    assert!(f["ias"].as_f64().unwrap() > 150.0 && f["on_ground"] == false, "{f}");
    let first = &start["targets"][start["chosen"].as_u64().unwrap() as usize];
    assert!(first["at"][0].as_f64().unwrap().abs() < 0.8 && first["distance"].as_f64().unwrap() < 2500.0, "{first}");
    let (end, blind) = fight(&mut sim, 120.0, |c| c["left"].as_u64().unwrap() <= 10);
    eprintln!("combat: {} fired, {} hit, {} points, {} left after {} s", end["fired"], end["hits"], end["score"], end["left"], end["time"]);
    assert!(end["left"].as_u64().unwrap() <= 10, "{end}");
    // Its hard turns cost the pilot some sight, and seldom much of it.
    eprintln!("combat: the view less than half for {:.1} % of the time, dark for {:.1} %", blind[0] * 100.0, blind[1] * 100.0);
    assert!(blind[0] < 0.15 && blind[1] < 0.05, "{blind:?}");
    let down: u64 = end["targets"].as_array().unwrap().iter().filter(|t| t["up"] == false).map(|t| match t["kind"].as_str().unwrap() { "Balloon" => 100, "Zeppelin" => 500, _ => 1000 }).sum();
    // The second counts twice if it is soon after the first.
    let score = end["score"].as_u64().unwrap();
    assert!((down..=2 * down).contains(&score), "{end}");
    // Enter and the pad's View leave a round under way as it is.
    let stick = &mut pad("stick", "standard");
    restart_does_nothing(&mut sim, stick);
    assert_eq!((&combat(&sim)["score"], &combat(&sim)["left"]), (&end["score"], &end["left"]));

    // The pause menu's row begins another at any time.
    key(&mut sim, "Escape");
    choose(&mut sim, "New round");
    until(&mut sim, 900, "the menu's new round", |sim| sim.body("data-combat").is_some_and(|_| combat(sim)["left"] == 12 && combat(sim)["ready"] == true));
    assert_eq!(combat(&sim)["score"], 0);

    // And after a crash, View does.
    stick.axes[1] = -1.0;
    sim.set_pads(vec![stick.clone()]);
    (0..3000).any(|_| { step(&mut sim); combat(&sim)["over"] == "lost" });
    assert_eq!(combat(&sim)["over"], "lost", "{}", flight(&sim));
    stick.axes[1] = 0.0;
    tap(&mut sim, stick, 8);
    until(&mut sim, 600, "the round after the crash", |sim| sim.body("data-combat").is_some_and(|_| combat(sim)["over"].is_null() && combat(sim)["ready"] == true));
}

/// Presses Enter and the pad's View, and the round goes on.
fn restart_does_nothing(sim: &mut Sim, stick: &mut input::gamepad::Pad) {
    let was = combat(sim)["time"].as_f64().unwrap();
    press(sim, "Enter", "Enter");
    (0..5).for_each(|_| step(sim));
    tap(sim, stick, 8);
    (0..5).for_each(|_| step(sim));
    let c = combat(sim);
    assert!(c["time"].as_f64().unwrap() > was && c["over"].is_null(), "after {was} s: {c}");
}

/// On its wheels, where View starts afresh in free flight, too.
#[test]
fn a_round_on_the_ground_is_kept() {
    let mut sim = loaded(&query("&mode=combat&lat=37.4585&lon=-122.1124&heading=322"), headless::SMALL);
    until(&mut sim, 600, "the round on its ground", |sim| combat(sim)["ready"] == true);
    (0..30).for_each(|_| step(&mut sim));
    assert_eq!(flight(&sim)["on_ground"], true);
    restart_does_nothing(&mut sim, &mut pad("stick", "standard"));
    assert_eq!(flight(&sim)["on_ground"], true);
}

#[test]
fn a_burst_past_the_targets_scores_nothing_and_a_wreck_ends_the_round() {
    let mut sim = round();
    // Nose up, the guns firing at the sky.
    let mut stick = pad("stick", "standard");
    stick.axes[1] = 0.6;
    sim.set_pads(vec![stick.clone()]);
    (0..60).for_each(|_| step(&mut sim));
    sim.key_down("Space", " ", false);
    (0..60).for_each(|_| step(&mut sim));
    sim.key_up("Space");
    let c = combat(&sim);
    // Six guns at 750 to 850 rounds a minute, for a second.
    assert!((72..=90).contains(&c["fired"].as_u64().unwrap()), "{c}");
    assert_eq!((c["hits"].as_u64(), c["score"].as_u64()), (Some(0), Some(0)));

    // Paused, nothing of the round moves.
    key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");
    let held = combat(&sim);
    (0..20).for_each(|_| { sim.steps(1); frames(&mut sim, 1) });
    assert_eq!(combat(&sim)["time"], held["time"]);
    resume(&mut sim);

    // Into the ground.
    stick.axes[1] = -1.0;
    sim.set_pads(vec![stick.clone()]);
    for _ in 0..3000 {
        if combat(&sim)["over"] == "lost" { break; }
        step(&mut sim);
    }
    let c = combat(&sim);
    assert_eq!(c["over"], "lost", "{}", flight(&sim));
    assert_eq!(c["total"], c["score"], "no bonus");
    let when = c["time"].clone();
    // The guns are silent, and Enter begins the next round at the start.
    stick.axes[1] = 0.0;
    sim.set_pads(vec![stick.clone()]);
    press(&mut sim, "Enter", "Enter");
    until(&mut sim, 600, "the next round", |sim| sim.body("data-combat").is_some_and(|_| combat(sim)["over"].is_null() && combat(sim)["ready"] == true));
    let c = combat(&sim);
    assert!(c["time"].as_f64().unwrap() < 1.0 && when.as_f64().unwrap() > 1.0, "{c}");
    assert_eq!((c["left"].as_u64(), c["fired"].as_u64()), (Some(12), Some(0)));
    assert_eq!(flight(&sim)["crashed"], false);
}

/// The start is flown on straight and level, hands off.
#[test]
fn the_start_is_in_trim() {
    let mut sim = round();
    for _ in 0..600 {
        step(&mut sim);
        let f = flight(&sim);
        let g = f["bank"].as_f64().unwrap();
        assert!(g.abs() < 12.0, "after {} s: {f}", combat(&sim)["time"]);
    }
}

/// Space, the mouse's button, and the pad's A each fire; Tab and the
/// pad's B choose the next target.
#[test]
fn every_control_fires_and_chooses() {
    let mut sim = round();
    let steps = |sim: &mut Sim| (0..15).for_each(|_| step(sim));
    let silent = |sim: &mut Sim| {
        step(sim);
        let n = fired(sim);
        steps(sim);
        assert_eq!(fired(sim), n, "the guns fire on");
        n
    };
    let n = silent(&mut sim);
    sim.key_down("Space", " ", false);
    steps(&mut sim);
    sim.key_up("Space");
    assert!(fired(&sim) > n + 5, "Space");

    let n = silent(&mut sim);
    let stick = &mut pad("stick", "standard");
    button(&mut sim, stick, 0, true);
    steps(&mut sim);
    button(&mut sim, stick, 0, false);
    assert!(fired(&sim) > n + 5, "the pad's A");

    let was = combat(&sim)["chosen"].clone();
    tap(&mut sim, stick, 1);
    step(&mut sim);
    assert_ne!(was, combat(&sim)["chosen"], "the pad's B");

    let n = silent(&mut sim);
    assert!(sim.mouse_may_capture());
    sim.mouse_captured();
    sim.mouse_button(0, true);
    steps(&mut sim);
    sim.mouse_button(0, false);
    assert!(fired(&sim) > n + 5, "the mouse");
    silent(&mut sim);

    let chosen = |sim: &Sim| combat(sim)["chosen"].clone();
    let first = chosen(&sim);
    press(&mut sim, "Tab", "Tab");
    step(&mut sim);
    let second = chosen(&sim);
    assert_ne!(first, second);
}

/// Tab goes to the target nearest to the middle of the view, then
/// outwards, and after a while from the middle again: with the view turned
/// aside, from where the pilot looks and not from the nose.
#[test]
fn the_next_target_goes_outwards_from_the_middle_of_the_view() {
    let mut sim = round();
    let by_angle = |sim: &Sim| {
        let c = combat(sim);
        let mut up: Vec<(f64, u64)> = c["targets"].as_array().unwrap().iter().zip(0..).filter(|(t, _)| t["up"] == true).map(|(t, i)| (t["off"].as_f64().unwrap(), i)).collect();
        up.sort_by(|a, b| a.0.total_cmp(&b.0));
        up.into_iter().map(|(_, i)| i).collect::<Vec<_>>()
    };
    let tab = |sim: &mut Sim| {
        press(sim, "Tab", "Tab");
        step(sim);
        combat(sim)["chosen"].as_u64().unwrap()
    };
    let turn = |sim: &mut Sim, x: f64| {
        let mut stick = pad("stick", "standard");
        stick.axes[2] = x;
        sim.set_pads(vec![stick.clone()]);
        (0..40).for_each(|_| step(sim));
        stick.axes[2] = 0.0;
        sim.set_pads(vec![stick]);
        step(sim);
    };
    let ahead = by_angle(&sim);
    for x in [0.0, 1.0, -1.0] {
        turn(&mut sim, x);
        (0..200).for_each(|_| step(&mut sim));
        let was = combat(&sim)["chosen"].as_u64().unwrap();
        let order = by_angle(&sim);
        assert!(x == 0.0 || order[0] != ahead[0], "the view did not turn: {order:?}");
        // The one in the middle is not chosen again.
        let from = usize::from(order[0] == was);
        for want in &order[from..from + 3] {
            assert_eq!(tab(&mut sim), *want, "looking to {x}: {order:?}, from {was}");
        }
    }
}

/// Free flight has no targets and no guns; the menu's Mode row begins a
/// round and ends it.
#[test]
fn the_menu_changes_the_mode() {
    let mut sim = loaded(&query("&agl=600"), headless::SMALL);
    assert_eq!(sim.body("data-combat"), None);
    sim.key_down("Space", " ", false);
    (0..10).for_each(|_| step(&mut sim));
    sim.key_up("Space");
    assert_eq!(sim.body("data-combat"), None);
    key(&mut sim, "Escape");
    let rows = |sim: &Sim| pause(sim)["rows"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()).collect::<Vec<_>>();
    let mode = |sim: &Sim| rows(sim).into_iter().find(|r| r.starts_with("Mode")).unwrap();
    assert!(mode(&sim).contains("Free flight"), "{}", mode(&sim));
    choose(&mut sim, "Mode");
    assert!(mode(&sim).contains("Air Combat"), "{}", mode(&sim));
    // New round stands under Resume, and the row in use is still Mode.
    assert_eq!(rows(&sim)[1], "New round");
    key(&mut sim, "Enter");
    assert!(mode(&sim).contains("Free flight"), "{}", mode(&sim));
    key(&mut sim, "Enter");
    assert!(mode(&sim).contains("Air Combat"), "{}", mode(&sim));
    resume(&mut sim);
    // The start in the air is solved a part in each frame: solved at once,
    // it takes the time of several. The round waits for the last part.
    let began = flight(&sim)["utc"].clone();
    let held = until(&mut sim, 900, "the round", |sim| {
        let ready = combat(sim)["ready"] == true;
        assert!(ready || flight(sim)["utc"] == began, "the flight waits");
        ready
    });
    assert!((6..60).contains(&held), "solved over {held} frames");
    assert!(sim.address().contains("mode=combat"), "{}", sim.address());
    assert_eq!(combat(&sim)["left"], 12);
    // A native program has made the pipelines of its targets at the start,
    // not in a frame of the flight.
    assert_eq!(sim.renderer().pipelines_made(), 0);

    // The enemies shoot, or do not, from the next frame on.
    key(&mut sim, "Escape");
    choose(&mut sim, "Enemies shoot");
    assert!(sim.address().contains("enemy-fire=off"), "{}", sim.address());
    choose(&mut sim, "Enemies shoot");
    assert!(!sim.address().contains("enemy-fire"), "{}", sim.address());

    // Back to free flight, in the air as it is.
    choose(&mut sim, "Mode");
    resume(&mut sim);
    frames(&mut sim, 2);
    assert_eq!(sim.body("data-combat"), None);
    assert!(!sim.address().contains("mode"), "{}", sim.address());
    assert_eq!(flight(&sim)["on_ground"], false);

}

/// The Skyhawk has no guns: the Mode row leads to the aircraft, and the
/// one chosen there plays.
#[test]
fn an_aircraft_without_guns_is_asked_to_change() {
    let mut sim = loaded(&format!("?aircraft=c172sp&date=2026-04-20&time=17:30&stepped={RATE}&agl=600&{}", headless::PLAIN), headless::SMALL);
    key(&mut sim, "Escape");
    choose(&mut sim, "Mode");
    assert_eq!(menu(&sim), "Aircraft", "{}", pause(&sim));
    assert_eq!(sim.body("data-combat"), None);
    act(&mut sim, "aircraft", "f4u");
    until(&mut sim, 900, "the Corsair's files", |sim| pause(sim)["busy"] != true);
    resume(&mut sim);
    until(&mut sim, 900, "the Corsair's round", |sim| sim.body("data-combat").is_some_and(|_| combat(sim)["ready"] == true));
    assert!(sim.address().contains("aircraft=f4u") && sim.address().contains("mode=combat"), "{}", sim.address());
}

/// A round is flown without lights, by which the enemies would find the
/// aircraft at night; free flight after it has them again.
#[test]
fn a_round_is_flown_without_lights() {
    let mut sim = armed("");
    assert_eq!(flight(&sim)["lights"], json!([false, false]));
    key(&mut sim, "Escape");
    choose(&mut sim, "Mode");
    resume(&mut sim);
    frames(&mut sim, 3);
    assert_eq!(sim.body("data-combat"), None);
    assert_eq!(flight(&sim)["lights"], json!([true, true]));
    let asked = armed("&lights=exterior");
    assert_eq!(flight(&asked)["lights"], json!([true, false]));
}

/// The Aircraft screen's row of the armament: turned by the keys and by
/// the pad as the other rows (a finger's tap: `headless_menu_touch.rs`), it changes the guns of
/// a round under way, and the round goes on; the address has it, and a
/// page opened with it is armed so.
#[test]
fn the_armament_is_chosen_in_the_menu() {
    let mut sim = round();
    let burst = |sim: &mut Sim| {
        let n = fired(sim);
        sim.key_down("Space", " ", false);
        (0..60).for_each(|_| step(sim));
        sim.key_up("Space");
        fired(sim) - n
    };
    let guns = burst(&mut sim);
    let before = combat(&sim);
    let mass = |sim: &Sim| pause(sim)["loading"]["mass"].as_f64().unwrap();
    let open = |sim: &mut Sim| {
        key(sim, "Escape");
        choose(sim, "Aircraft");
        assert_eq!(menu(sim), "Aircraft");
    };
    let shown = |sim: &Sim| pause(sim)["actions"].as_array().unwrap().iter().find(|a| a["kind"] == "armament").map(|a| (a["value"].as_str().unwrap().to_string(), a["label"].as_str().unwrap().to_string(), a["staged"] == true));
    open(&mut sim);
    let (id, label, staged) = shown(&sim).expect("the row");
    assert!(id == "browning" && label.contains("6 X .50 CAL") && !staged, "{label}");
    let light = mass(&sim);

    // Down to it and turned, by the keys and by the pad.
    let to_row = pause(&sim)["actions"].as_array().unwrap().iter().position(|a| a["kind"] == "armament").unwrap();
    while pause(&sim)["focus"].as_u64().unwrap() < to_row as u64 {
        key(&mut sim, "ArrowDown");
    }
    key(&mut sim, "Enter");
    assert_eq!(shown(&sim).unwrap().0, "cannon");
    key(&mut sim, "ArrowLeft");
    assert_eq!(shown(&sim).unwrap().0, "browning");
    key(&mut sim, "ArrowRight");
    let stick = &mut pad("stick", "standard");
    tap(&mut sim, stick, 0);
    assert_eq!(shown(&sim).unwrap().0, "browning", "the pad's A");
    // From the screen's top, by Enter.
    act(&mut sim, "armament", "browning");
    let (id, label, staged) = shown(&sim).unwrap();
    assert!(id == "cannon" && label.contains("4 X 20 MM") && staged, "{label}");
    assert!((mass(&sim) - light - 134.0).abs() < 0.5, "{} kg more", mass(&sim) - light);
    resume(&mut sim);
    step(&mut sim);
    assert!(sim.address().contains("armament=cannon"), "{}", sim.address());

    // The round is the same one, and the cannon fire in it.
    let after = combat(&sim);
    assert_eq!((&after["score"], &after["left"], &after["fired"], &after["over"]), (&before["score"], &before["left"], &before["fired"], &Value::Null));
    assert!(after["time"].as_f64() >= before["time"].as_f64());
    let cannon = burst(&mut sim);
    assert!((72..=90).contains(&guns) && (38..=50).contains(&cannon), "{guns} and {cannon} rounds a second");
    assert_eq!(flight(&sim)["crashed"], false);

    // Back, the first armament is no setting.
    open(&mut sim);
    act(&mut sim, "armament", "cannon");
    resume(&mut sim);
    step(&mut sim);
    assert!(!sim.address().contains("armament"), "{}", sim.address());

    let mut sim = armed("&armament=cannon");
    assert!((38..=50).contains(&burst(&mut sim)));
}

/// The Talon is clean in free flight and has its gun pod in Air Combat,
/// whichever way it gets there; nothing of it is a setting.
#[test]
fn the_talon_takes_up_its_pod_for_a_round() {
    let mut sim = loaded(&query("&agl=600").replace("f4u", "t38a"), headless::SMALL);
    let carried = |sim: &Sim| pause(sim)["actions"].as_array().unwrap().iter().find(|a| a["kind"] == "armament").unwrap()["value"].clone();
    let open = |sim: &mut Sim| {
        key(sim, "Escape");
        choose(sim, "Aircraft");
    };
    open(&mut sim);
    assert_eq!(carried(&sim), "clean");
    key(&mut sim, "Escape");
    act(&mut sim, "mode", "free");
    resume(&mut sim);
    until(&mut sim, 900, "the Talon's round", |sim| sim.body("data-combat").is_some_and(|_| combat(sim)["ready"] == true));
    assert!(!sim.address().contains("armament"), "{}", sim.address());
    sim.key_down("Space", " ", false);
    (0..60).for_each(|_| step(&mut sim));
    sim.key_up("Space");
    assert!((50..=68).contains(&fired(&sim)), "{} rounds in a second", fired(&sim));
    open(&mut sim);
    assert_eq!(carried(&sim), "minigun");
    // There is no other with guns.
    act(&mut sim, "armament", "minigun");
    assert_eq!(carried(&sim), "minigun");
    key(&mut sim, "Escape");
    act(&mut sim, "mode", "combat");
    resume(&mut sim);
    step(&mut sim);
    open(&mut sim);
    assert_eq!(carried(&sim), "clean");
}

/// An aircraft with one armament or none has no row for it.
#[test]
fn an_aircraft_without_a_choice_shows_no_armament() {
    let mut sim = loaded(&query("&agl=600"), headless::SMALL);
    key(&mut sim, "Escape");
    choose(&mut sim, "Aircraft");
    let rows = |sim: &Sim| pause(sim)["rows"].as_array().unwrap().iter().filter(|r| r.as_str().unwrap().starts_with("Armament")).count();
    assert_eq!(rows(&sim), 1);
    act(&mut sim, "aircraft", "c172sp");
    until(&mut sim, 900, "the Skyhawk's files", |sim| pause(sim)["busy"] != true);
    assert_eq!(rows(&sim), 0);
}

/// An aircraft that flies in a wide circle is hit, by what the display says it
/// can take less, and later it can take more again: it heals.
#[test]
fn the_aircraft_heals_after_hits() {
    let mut sim = round();
    let hurt = |sim: &Sim| combat(sim)["hurt"].as_f64().unwrap();
    let mut stick = pad("stick", "standard");
    let mut wait = |sim: &mut Sim, what: &str, done: &dyn Fn(&Value) -> bool| {
        let found = (0..(240.0 * RATE) as usize).any(|_| {
            // Round in a wide circle, near the enemies.
            let f = flight(sim);
            stick.axes[0] = (0.03 * (30.0 - f["bank"].as_f64().unwrap())).clamp(-1.0, 1.0);
            stick.axes[1] = (0.05 * (4.0 - f["pitch"].as_f64().unwrap())).clamp(-0.5, 0.5);
            stick.timestamp += 1.0;
            sim.set_pads(vec![stick.clone()]);
            step(sim);
            done(&combat(sim))
        });
        assert!(found, "{what}: {}", combat(sim));
    };
    wait(&mut sim, "a hit", &|c| c["taken"].as_u64() > Some(0));
    assert!(hurt(&sim) > 0.0 && combat(&sim)["heals"] == false);
    wait(&mut sim, "healing", &|c| c["heals"] == true);
    let most = hurt(&sim);
    (0..30).for_each(|_| step(&mut sim));
    assert!(hurt(&sim) < most || combat(&sim)["heals"] == false, "{}", combat(&sim));
}

/// The camera's steps, by a press of C each: in a round, the view locked on
/// the target comes after the cockpit's. The pad's button and the address
/// give the same.
#[test]
fn the_camera_locks_on_the_target_in_a_round_only() {
    let mut sim = round();
    let camera = |sim: &Sim| (flight(sim)["camera"].as_str().unwrap().to_string(), !flight(sim)["lock"].is_null());
    let press_c = |sim: &mut Sim| {
        press(sim, "KeyC", "c");
        step(sim);
        camera(sim)
    };
    let of = |name: &str, locked| (name.to_string(), locked);
    assert_eq!(camera(&sim), of("Cockpit", false));
    for want in [of("Cockpit", true), of("Observer", false), of("Chase", false), of("Cockpit", false), of("Cockpit", true)] {
        assert_eq!(press_c(&mut sim), want);
    }
    // It is kept for the next round, and gone in free flight.
    key(&mut sim, "Escape");
    choose(&mut sim, "New round");
    until(&mut sim, 900, "the new round", |sim| combat(sim)["ready"] == true);
    assert_eq!(camera(&sim), of("Cockpit", true));
    key(&mut sim, "Escape");
    choose(&mut sim, "Mode");
    resume(&mut sim);
    frames(&mut sim, 3);
    assert_eq!(camera(&sim), of("Cockpit", false));
    assert_eq!(press_c(&mut sim), of("Observer", false));
}

/// A round with the view locked on the target. The enemies do not shoot.
fn locked() -> Sim {
    let mut sim = loaded(&query("&mode=combat&camera=locked&turbulence=off&enemy-fire=off"), headless::SMALL);
    until(&mut sim, 600, "the round on its ground", |sim| combat(sim)["ready"] == true);
    sim
}

/// How far the target chosen is from the middle of the view, degrees, and
/// where it is from the nose.
fn chosen_off(sim: &Sim) -> (f64, f64, f64) {
    let c = combat(sim);
    let t = &c["targets"][c["chosen"].as_u64().unwrap() as usize];
    (t["off"].as_f64().unwrap(), t["nose"][0].as_f64().unwrap(), t["nose"][1].as_f64().unwrap())
}

/// In a hard turn the target stays in the middle while the neck reaches it,
/// and the view does not go farther than that; a look aside comes back.
#[test]
fn the_locked_view_keeps_the_target_in_the_middle_of_a_turn() {
    let mut sim = locked();
    let mut stick = pad("stick", "standard");
    let (mut held, mut most, mut side) = (0, 0f64, 1.0);
    for n in 0..1500 {
        // Past the target, then hard round to its side.
        let bank = flight(&sim)["bank"].as_f64().unwrap();
        let turns = n > 500;
        let wanted = if turns { 65.0 * side } else { side = f64::signum(chosen_off(&sim).1); 0.0 };
        stick.axes[0] = ((wanted - bank) * 0.04).clamp(-1.0, 1.0);
        stick.axes[1] = if turns { 0.5 } else { 0.0 };
        stick.timestamp += 1.0;
        sim.set_pads(vec![stick.clone()]);
        step(&mut sim);
        let (off, yaw, pitch) = chosen_off(&sim);
        let lock = flight(&sim)["lock"].clone();
        let (at, up) = (lock[0].as_f64().unwrap().to_degrees(), lock[1].as_f64().unwrap().to_degrees());
        assert!(at.abs() < 151.0 || up > 45.0, "{at}, {up}");
        most = most.max(yaw.abs());
        if n > 90 && yaw.abs() < 130.0 && pitch > -10.0 {
            held += 1;
            assert!(off < 45.0, "{off} degrees off at {yaw}, {pitch}, looking to {at}, {up}, frame {n}");
            held -= i32::from(off > 3.0);
        }
    }
    eprintln!("in the middle for {held} frames of 1500, to {most} degrees");
    assert!(held > 500 && most > 150.0, "{held}, {most}");

    stick.axes = vec![0.0, 0.0, 1.0, 0.0];
    sim.set_pads(vec![stick.clone()]);
    (0..30).for_each(|_| step(&mut sim));
    assert!(flight(&sim)["look"][0].as_f64().unwrap() > 0.5);
    stick.axes[2] = 0.0;
    sim.set_pads(vec![stick]);
    (0..120).for_each(|_| step(&mut sim));
    assert_eq!(flight(&sim)["look"], json!([0.0, 0.0]));
}

/// Tab goes through all of the targets with the view locked, however slowly
/// it is pressed, and each comes to the middle if the neck reaches it.
#[test]
fn the_locked_view_goes_through_all_targets() {
    let mut sim = locked();
    let up = combat(&sim)["targets"].as_array().unwrap().iter().filter(|t| t["up"] == true).count();
    let mut been = std::collections::BTreeSet::from([combat(&sim)["chosen"].as_u64().unwrap()]);
    // In a gentle turn at its height.
    let mut stick = pad("stick", "standard");
    let mut fly = |sim: &mut Sim, steps: usize| (0..steps).for_each(|_| {
        let f = flight(sim);
        let of = |name: &str| f[name].as_f64().unwrap();
        stick.axes[0] = ((25.0 - of("bank")) * 0.04).clamp(-1.0, 1.0);
        stick.axes[1] = ((4.0 - of("pitch")) * 0.06).clamp(-0.5, 0.5);
        stick.timestamp += 1.0;
        sim.set_pads(vec![stick.clone()]);
        step(sim);
    });
    for _ in 1..up {
        fly(&mut sim, 200);
        press(&mut sim, "Tab", "Tab");
        step(&mut sim);
        let chosen = combat(&sim)["chosen"].as_u64().unwrap();
        assert_eq!(flight(&sim)["crashed"], false);
        assert!(been.insert(chosen), "{chosen} again after {been:?}");
        fly(&mut sim, 100);
        let (off, yaw, pitch) = chosen_off(&sim);
        assert!(off < 2.0 || yaw.abs() > 135.0 || pitch < -10.0, "{off} degrees off at {yaw}, {pitch}");
    }
}

/// The scripted pilot shoots targets down in the locked view, and the head
/// goes on to the next one.
#[test]
fn a_pilot_fights_in_the_locked_view() {
    let mut sim = locked();
    let (end, _) = fight(&mut sim, 120.0, |c| c["left"].as_u64().unwrap() <= 10);
    assert!(end["left"].as_u64().unwrap() <= 10, "{end}");
    assert_eq!(flight(&sim)["camera"], "Cockpit");
    assert!(!flight(&sim)["lock"].is_null());
}
