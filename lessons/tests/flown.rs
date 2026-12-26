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
use lessons::plan::{Done, Guide, LESSONS};
use lessons::run::{self, Fault, Run};
use lessons::situation::Situation;
use sim::{Aircraft, DT, Earth, State, geodesy};

const ARMED: [&str; 2] = ["f4u", "t38a"];

/// Steps in a frame, and the longest that a lesson is flown for, s.
const STEPS: usize = 5;
const LONGEST: f64 = 120.0;

fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    let ac = Aircraft::from_json(&std::fs::read_to_string(&path).expect(&path)).expect("the flight model");
    let guns = ac.description.armaments.iter().position(|a| a.guns.is_some());
    ac.armed(guns)
}

const PALO_ALTO: Place = Place { lat: 0.654_3, lon: -2.130_7, heading: 5.6 };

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
}

/// How a lesson went: when each step ended, s flown, and the mistakes.
#[derive(Clone, Debug, Default)]
struct Went {
    steps: Vec<f64>,
    faults: Vec<Fault>,
    ended: bool,
    fired: u32,
    /// The least height over the ground, m.
    low: f64,
    hints: Vec<String>,
}

fn sees(s: &State) -> Player {
    Player { pos: s.pos, vel: s.vel, acc: DVec3::ZERO, att: s.att, flies: true, game: true, hunted: false, utc: None, air: None, light: Light::default() }
}

/// What the pilot does now, and whether it holds the trigger.
fn flies(pilot: Pilot, run: &Run, ac: &Aircraft, earth: &Earth, l: &Limits, me: &State, c: &Combat) -> (Order, bool) {
    let e = &c.enemies[0].state;
    let s = Situation::of(me, e);
    let guns = ac.guns().expect("guns");
    let step = run.step();
    let near = s.range < 1.6 * guns.converge;
    let guide = match (step.guide, step.done) {
        (Guide::None, Done::Down) if near => Guide::Aim,
        (Guide::None, Done::Down) => Guide::Trail,
        // As in the guided steps: up, and then down behind it.
        (Guide::None, _) if run.top < guide::height(l, step.script) && s.closure > 0.08 * s.speed => Guide::High,
        (Guide::None, _) => Guide::Down,
        (guide, _) => guide,
    };
    let to = (e.pos - me.pos).normalize();
    if matches!(pilot, Pilot::Pulls | Pilot::Brakes) {
        let speed = if pilot == Pilot::Brakes { 0.9 * s.enemy_speed } else { 2.0 * l.fast };
        return (Order { way: to, pull: l.load, speed }, near && s.off_nose < 0.1);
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

fn fly(ac: &Aircraft, lesson: usize, pilot: Pilot) -> Went {
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let mut run = Run::new(lesson, 0);
    let mut went = Went { low: f64::INFINITY, ..Went::default() };
    let mut known = None;
    let (mut flown, mut frame) = (0.0, 0u64);
    let mut acts: Option<(Order, bool)> = None;
    let mut now: Option<(Limits, Enemy, Combat)> = None;
    while !run.ended && flown < LONGEST {
        if run.place || now.is_none() {
            let b = run::begin(&run, ac, &earth, &PALO_ALTO, known);
            let post = Post { at: geodesy::to_ecef(b.at), radius: 1000.0, right: true };
            known = Some(b.known);
            now = Some((b.known.limits, enemy::start(ac, 0, b.at, b.heading, b.speed, post, 1.0), b.combat));
            run.place = false;
        }
        let (l, mut me, c) = now.take().expect("placed");
        if run.stands() {
            run = run::advance(run, ac, &l, &me.state, false, &c, STEPS as f64 * DT);
            now = Some((l, me, c));
            continue;
        }
        let before = me.state;
        if pilot != Pilot::Clumsy || frame.is_multiple_of(if c.targets[0].after(0.0).distance(before.pos) < 1.6 * ac.guns().expect("guns").converge { 15 } else { 50 }) || acts.is_none() {
            acts = Some(flies(pilot, &run, ac, &earth, &l, &before, &c));
        }
        let (order, trigger) = acts.expect("an order");
        let order = if pilot == Pilot::Clumsy { Order { pull: 0.75 * order.pull, ..order } } else { order };
        let c = run::told(&run, &l, &before, c);
        me.role = Role::Told { order, fires: false };
        for i in 0..STEPS as u64 {
            me = me.advance(ac, &earth, &sees(&c.enemies[0].state), &[], [0; 3], frame * STEPS as u64 + i);
        }
        let c = combat::tick(c, ac, &earth, Flown { before: &before, after: &me.state }, trigger, STEPS);
        let next = run::advance(run, ac, &l, &me.state, false, &c, STEPS as f64 * DT);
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
        if next.step != run.step && next.fault.is_none() || next.ended {
            went.steps.push(flown);
        }
        went.fired = went.fired.max(c.fired);
        run = next;
        now = Some((l, me, c));
        if went.faults.len() > 5 {
            break;
        }
    }
    went.ended = run.ended;
    went
}

#[test]
fn the_mark_works_and_a_hard_pull_does_not() {
    let cases: Vec<_> = ARMED.iter().flat_map(|&id| (0..LESSONS.len()).flat_map(move |n| [Pilot::Follows, Pilot::Clumsy, Pilot::Pulls, Pilot::Brakes].map(|p| (id, n, p)))).collect();
    let rows = laps::parallel::map_singly(&cases, |_, &(id, n, p)| fly(&aircraft(id), n, p));
    for ((id, n, p), w) in cases.iter().zip(&rows) {
        println!("{id:5} {:12} {p:?}: ended {} steps {:.0?} faults {:?} fired {} low {:.0} hints {:?}", LESSONS[*n].id, w.ended, w.steps, w.faults, w.fired, w.low, w.hints);
    }
    for ((id, n, p), w) in cases.iter().zip(&rows) {
        let which = format!("{id} {} {p:?}: {w:.0?}", LESSONS[*n].id);
        match p {
            Pilot::Follows => assert!(w.ended && w.faults.is_empty(), "{which}"),
            Pilot::Clumsy => assert!(w.ended && w.faults.len() <= 2, "{which}"),
            Pilot::Pulls | Pilot::Brakes => assert!(!w.ended, "{which}"),
        }
        assert!(w.low > 500.0, "{which}");
    }
}
