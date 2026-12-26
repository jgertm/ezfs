//! Each lesson flown in the full flight model and the real round, by a pilot
//! who flies to the mark that the lesson draws and by ones who do not. The
//! mark works, the manoeuvre pays, and what the lesson warns of happens.

use combat::enemy::{self, Enemy, Order, Player, Post, Role};
use combat::field::Place;
use combat::look::Light;
use combat::{Combat, Flown};
use glam::DVec3;
use lessons::guide;
use lessons::limits::Limits;
use lessons::plan::{Guide, LESSONS};
use sim::armament::Guns;
use lessons::run::{self, Fault, Run};
use lessons::situation::Situation;
use sim::{Aircraft, DT, Earth, State, geodesy};

const ARMED: [&str; 3] = ["f4u", "t38a", "bf109"];

/// How many times as long as one who flies to the mark.
const LONGER: f64 = 1.3;

/// How much less a pilot pulls whose view is all dark.
const EASES: f64 = 0.6;

/// Steps in a frame, and the longest that a lesson is flown for, s.
const STEPS: usize = 5;
const LONGEST: f64 = 400.0;
/// How long a pilot who is not to do it once tries, s.
const TRIES: f64 = 120.0;

fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    let ac = Aircraft::from_json(&std::fs::read_to_string(&path).expect(&path)).expect("the flight model");
    let guns = ac.description.armaments.iter().position(|a| a.guns.is_some());
    ac.armed(guns)
}

/// The repetitions differ from place to place: Palo Alto, Sydney, and high
/// over La Paz.
const PLACES: [Place; 3] = [Place { lat: 0.654_3, lon: -2.130_7, heading: 5.6 }, Place { lat: -0.592_4, lon: 2.638_7, heading: 1.2 }, Place { lat: -0.288_1, lon: -1.190_0, heading: 1.6 }];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pilot {
    /// Flies to the mark, and in the free try as the steps before showed.
    Follows,
    /// The same, but looks once a second only and pulls less.
    Clumsy,
    /// Full power, and pulls at the enemy. Shoots without lead.
    Pulls,
    /// The same with the throttle closed until it is as slow as the enemy.
    Brakes,
    /// Pulls the stick all the way back, banked to the enemy.
    Hauls,
    /// Flies straight on, at full power.
    Runs,
    /// Flies to the mark, but turns gently.
    Gentle,
    /// Straight on until the enemy has passed, then pulls at it.
    Late,
}

/// Those who must not do a lesson.
fn bad(lesson: usize) -> [Pilot; 2] {
    match LESSONS[lesson].id {
        "break" => [Pilot::Runs, Pilot::Gentle],
        "turn" => [Pilot::Hauls, Pilot::Gentle],
        "pursuit" => [Pilot::Pulls, Pilot::Pulls],
        "fight" => [Pilot::Runs, Pilot::Runs],
        "merge" => [Pilot::Late, Pilot::Gentle],
        "scissors" => [Pilot::Pulls, Pilot::Runs],
        _ => [Pilot::Pulls, Pilot::Brakes],
    }
}

/// How a lesson went: how long each repetition took, s flown, and the mistakes.
#[derive(Clone, Debug, Default)]
struct Went {
    reps: Vec<f64>,
    faults: Vec<Fault>,
    ended: bool,
    fired: u32,
    /// The least height over the ground, m.
    low: f64,
    /// The most that the pilot's view narrowed, 0 to 1.
    dark: f64,
    hints: Vec<String>,
    /// What the lesson says at its end.
    said: String,
}

fn sees(s: &State) -> Player {
    Player { pos: s.pos, vel: s.vel, acc: DVec3::ZERO, att: s.att, flies: true, game: true, hunted: false, utc: None, air: None, light: Light::default() }
}

/// The step whose mark the pilot flies by: in a free try, the guided ones
/// in turn, as each before is done.
fn shown(run: &Run, before: usize, l: &Limits, guns: &Guns, s: &Situation) -> usize {
    let steps = run.lesson().steps;
    if run.step + 1 < steps.len() {
        return run.step;
    }
    if before + 2 < steps.len() && run::met(&steps[before], l, guns, run, s, 0.0) { before + 1 } else { before }
}

/// What the pilot does now, and whether it holds the trigger.
fn flies(pilot: Pilot, run: &Run, shown: usize, ac: &Aircraft, earth: &Earth, l: &Limits, me: &State, c: &Combat) -> (Order, bool) {
    let e = &c.enemies[0].state;
    let s = Situation::of(me, e);
    let guns = ac.guns().expect("guns");
    let (step, last) = (&run.lesson().steps[shown], shown + 1 == run.lesson().steps.len());
    assert!(!last || run.fights(), "a free try has no mark");
    let near = s.range < 1.6 * guns.converge;
    // In the free fight, behind it and then the sight on it.
    let guide = if !run.fights() { step.guide } else if s.range < 2.0 * guns.range { Guide::Aim } else { Guide::Trail };
    let to = (e.pos - me.pos).normalize();
    if matches!(pilot, Pilot::Pulls | Pilot::Brakes | Pilot::Hauls) || pilot == Pilot::Late && s.off_tail < 1.6 {
        let speed = if pilot == Pilot::Brakes { 0.9 * s.enemy_speed } else { 2.0 * l.fast };
        return (Order { way: to, pull: l.load, speed }, near && s.off_nose < 0.1);
    }
    if pilot == Pilot::Runs || pilot == Pilot::Late && s.closure > 0.0 && run.since < 60.0 && s.off_tail > 1.6 {
        return (Order { way: me.vel.normalize(), pull: l.load, speed: 2.0 * l.fast }, false);
    }
    let goal = guide::goal(guide, step.script, l, guns, (e, run.rate), me).expect("a mark");
    if guide != Guide::Aim {
        return (Order { way: (goal.at - me.pos).normalize(), pull: l.load, speed: goal.speed }, false);
    }
    let sight = combat::sight::lead(guns, earth, me, |t| c.targets[0].after(t)).at - me.pos;
    let off = to - sight.normalize();
    let moves = e.vel - me.vel;
    let round = (moves - to * moves.dot(to)) / s.range;
    let way = (me.vel.normalize() + off * 2.0 + round).normalize();
    (Order { way, pull: l.load, speed: goal.speed }, near && off.length() < 0.03)
}

fn fly(ac: &Aircraft, lesson: usize, pilot: Pilot, place: &Place) -> Went {
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let mut run = Run::new(lesson, 0);
    let mut went = Went { low: f64::INFINITY, ..Went::default() };
    let mut known = None;
    let (mut flown, mut frame) = (0.0, 0u64);
    let mut at = 0;
    let mut eyes = session::eyes::Eyes::default();
    let mut acts: Option<(Order, bool)> = None;
    let mut now: Option<(Limits, Enemy, Combat)> = None;
    while !run.ended && flown < if bad(lesson).contains(&pilot) && went.reps.is_empty() { TRIES } else { LONGEST } {
        if run.place || now.is_none() {
            let b = run::begin(&run, ac, &earth, place, known);
            let post = Post { at: geodesy::to_ecef(b.at), radius: 1000.0, right: true };
            known = Some(b.known);
            now = Some((b.known.limits, enemy::start(ac, 0, b.at, b.heading, b.speed, post, 1.0), b.combat));
            run.place = false;
            at = 0;
            eyes = Default::default();
        }
        let (l, mut me, c) = now.take().expect("placed");
        if run.stands() {
            run = run::advance(run, ac, &l, &me.state, false, &c, STEPS as f64 * DT);
            now = Some((l, me, c));
            continue;
        }
        let before = me.state;
        at = shown(&run, at, &l, ac.guns().expect("guns"), &Situation::of(&before, &c.enemies[0].state));
        if pilot != Pilot::Clumsy || frame.is_multiple_of(if c.targets[0].after(0.0).distance(before.pos) < 1.6 * ac.guns().expect("guns").converge { 15 } else { 50 }) || acts.is_none() {
            acts = Some(flies(pilot, &run, at, ac, &earth, &l, &before, &c));
        }
        let (order, trigger) = acts.expect("an order");
        let order = if pilot == Pilot::Clumsy { Order { pull: 0.75 * order.pull, ..order } } else if pilot == Pilot::Gentle { Order { pull: 1.6, ..order } } else { order };
        // One who sees the view narrow lets the stick go a little.
        let order = if matches!(pilot, Pilot::Follows | Pilot::Clumsy) { Order { pull: order.pull * (1.0 - EASES * eyes.sight().tunnel), ..order } } else { order };
        let c = run::told(&run, &l, ac.guns().expect("guns"), &before, c);
        me.role = Role::Told { order, fires: false };
        for i in 0..STEPS as u64 {
            let was = me;
            me = me.advance(ac, &earth, &sees(&c.enemies[0].state), &[], [0; 3], frame * STEPS as u64 + i);
            if pilot == Pilot::Hauls {
                me.controls.pitch = 1.0;
                me.state = sim::step(ac, &earth, &was.state, &me.controls, DT);
            }
            eyes = eyes.flown(ac, &me.state, DT);
        }
        went.dark = went.dark.max(eyes.sight().tunnel);
        let stalled = sim::telemetry(ac, &earth, &me.state).stalled;
        let c = combat::tick(c, ac, &earth, Flown { before: &before, after: &me.state }, trigger, STEPS);
        let next = run::advance(run, ac, &l, &me.state, stalled, &c, STEPS as f64 * DT);
        flown += STEPS as f64 * DT;
        frame += 1;
        went.low = went.low.min(geodesy::from_ecef(me.state.pos).height);
        if let (Some(f), true) = (next.fault, next.again > 0.0) {
            went.faults.push(f);
        }
        if next.hint != run.hint
            && let Some(h) = next.hint
        {
            went.hints.push(format!("{h:?}@{flown:.0}"));
        }
        if next.won > 0.0 && run.won <= 0.0 {
            went.reps.push(flown - went.reps.iter().sum::<f64>());
        }
        went.fired = went.fired.max(c.fired);
        run = next;
        now = Some((l, me, c));
        if went.faults.len() > 5 || bad(lesson).contains(&pilot) && flown > 2.0 * TRIES {
            break;
        }
    }
    went.ended = run.ended;
    if let Some((.., c)) = &now {
        went.said = lessons::words::ended(&run, c, session::tutorial::Family::Keys);
    }
    went
}

/// The lessons that this shard of the test flies: one each.
fn mine() -> impl Iterator<Item = usize> + Clone {
    let number = |name| std::env::var(name).ok().and_then(|v| v.parse::<usize>().ok());
    let (index, of) = (number("TEST_SHARD_INDEX").unwrap_or(0), number("TEST_TOTAL_SHARDS").unwrap_or(1));
    if let Ok(status) = std::env::var("TEST_SHARD_STATUS_FILE") {
        std::fs::write(status, "").expect("the status file");
    }
    (0..LESSONS.len()).filter(move |n| n % of == index)
}

#[test]
fn the_mark_works_and_a_hard_pull_does_not() {
    let cases: Vec<_> = ARMED.iter().flat_map(|&id| mine().flat_map(move |n| [Pilot::Follows, Pilot::Clumsy].into_iter().chain(bad(n)).flat_map(move |p| (0..PLACES.len()).map(move |at| (id, n, p, at))))).collect();
    let rows = laps::parallel::map_singly(&cases, |_, &(id, n, p, at)| fly(&aircraft(id), n, p, &PLACES[at]));
    for ((id, n, p, at), w) in cases.iter().zip(&rows) {
        println!("{id:5} {:12} {p:?} {at}: ended {} reps {:.0?} faults {:?} fired {} dark {:.1} low {:.0} hints {:?} {}", LESSONS[*n].id, w.ended, w.reps, w.faults, w.fired, w.dark, w.low, w.hints, w.said);
    }
    let mean = |id: &str, n: usize, p: Pilot| {
        let reps: Vec<f64> = cases.iter().zip(&rows).filter(|((i, m, q, _), _)| *i == id && *m == n && *q == p).flat_map(|(_, w)| w.reps.clone()).collect();
        reps.iter().sum::<f64>() / reps.len() as f64
    };
    // Where the manoeuvre saves time only, one who does not fly it takes
    // much longer for a repetition.
    let outflown = |id: &str, n: usize, p: Pilot| ["low-yo-yo", "scissors", "merge"].contains(&LESSONS[n].id) && mean(id, n, p) > LONGER * mean(id, n, Pilot::Follows);
    for ((id, n, p, at), w) in cases.iter().zip(&rows) {
        let which = format!("{id} {} {p:?} {at}: {w:.0?}", LESSONS[*n].id);
        match p {
            Pilot::Follows => assert!(w.ended && w.dark < 0.5 && w.faults.is_empty(), "{which}"),
            Pilot::Clumsy => assert!(w.ended && w.dark < 0.5 && w.faults.len() <= 1, "{which}"),
            _ => assert!(w.reps.len() <= 1 || outflown(id, *n, *p), "{which}"),
        }
        // A long fight sinks, but no lower than its enemy, which turns up 200 m
        // above the ground.
        let floor = if LESSONS[*n].id == "fight" { 150.0 } else { 500.0 };
        assert!(w.low > floor || !matches!(p, Pilot::Follows | Pilot::Clumsy), "{which}");
        assert!(LESSONS[*n].id != "fight" || !w.ended || w.said.starts_with("TIME ") && !w.said.contains('{'), "{which}");
    }
}
