//! Each lesson flown in the full flight model and the real round, by a pilot
//! who flies to the mark that the lesson draws and by ones who do not. The
//! mark works, the manoeuvre pays, and what the lesson warns of happens. The
//! coach names the fault of a pilot who has one.

use combat::enemy::{self, Enemy, Order, Player, Post, Role};
use combat::field::Place;
use combat::look::Light;
use combat::Combat;
use glam::DVec3;
use lessons::coach::{Advice, Flown};
use lessons::guide;
use lessons::limits::Limits;
use lessons::plan::{Guide, LESSONS};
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
    /// In the break turn: turns at once, when it is nearly too late, or away.
    Hasty,
    Tardy,
    Astray,
    /// Flies to the mark with one fault.
    With(Slip),
    /// As `Slip::Deep`, but does what the coach says, late, and starts each
    /// repetition with the same habit.
    Learns,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slip {
    /// Full power.
    Fast,
    /// Beside the mark by `ASTRAY`.
    High,
    Low,
    Ahead,
    /// Dives and dives, short of full power.
    Deep,
}

/// What a learner flies: how far above the mark, in radii of the enemy's
/// turn, and whether at full power.
#[derive(Clone, Copy, Debug)]
struct Habit {
    over: f64,
    full: bool,
}

/// One who dives and dives, short of full power.
const DIVES: Habit = Habit { over: -1.3, full: false };

/// The habit after the coach has said a thing for long enough.
fn heard(habit: Habit, says: Advice) -> Habit {
    match says {
        Advice::NoseUp | Advice::LessBank | Advice::Climb => Habit { over: 0.4, ..habit },
        Advice::NoseDown => Habit { over: -0.4, ..habit },
        Advice::FullThrottle => Habit { full: true, ..habit },
        Advice::Good | Advice::Keep => Habit { over: 0.0, ..habit },
        _ => habit,
    }
}

/// How long a slow learner takes to do what it is told, s, and the most
/// throttle that it uses before.
const HEARS: f64 = 1.5;
const LAZY: f64 = 0.85;

/// How far a slip flies beside the mark: above or below it, m, and ahead of
/// it in the turn, rad.
const ASTRAY: (f64, f64) = (400.0, 1.0);

/// From how far off a late one breaks, m.
const TARDY: f64 = 235.0;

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
    flown: f64,
    faults: Vec<Fault>,
    ended: bool,
    fired: u32,
    /// The least height over the ground, m.
    low: f64,
    /// The most that the pilot's view narrowed, 0 to 1.
    dark: f64,
    hints: Vec<String>,
    /// The steps whose words changed on the way.
    changed: Vec<&'static str>,
    /// How long the coach said each thing, s, and what it said a repetition
    /// cost.
    coach: Vec<(Advice, f64)>,
    costs: Vec<String>,
    /// The longest that it was too low while the coach did not say so, s.
    unwarned: f64,
    /// How long all three were said to be good while one was not, s.
    flattered: f64,
    /// What the lesson says at its end.
    said: String,
}

fn sees(s: &State) -> Player {
    Player { pos: s.pos, vel: s.vel, acc: DVec3::ZERO, att: s.att, flies: true, game: true, hunted: false, utc: None, air: None, light: Light::default() }
}

/// What the pilot does now, and whether it holds the trigger.
fn flies(pilot: Pilot, habit: Habit, run: &Run, shown: usize, ac: &Aircraft, earth: &Earth, l: &Limits, me: &State, c: &Combat) -> (Order, bool) {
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
    // A turn on the level, to the right.
    let round = |right: f64| Order { way: glam::DQuat::from_axis_angle(me.pos.normalize(), -right) * me.vel.normalize(), pull: l.load, speed: 2.0 * l.fast };
    match pilot {
        Pilot::Hasty if guide == Guide::Wait => return (round(1.0), false),
        Pilot::Astray if guide == Guide::Break => return (round(-run.broke.side), false),
        Pilot::Tardy if guide == Guide::Break && s.range > TARDY && run.broke.from.is_none() => return (Order { way: me.vel.normalize(), pull: l.load, speed: s.speed }, false),
        _ => {}
    }
    let goal = guide::goal(guide, step.script, l, guns, (e, run.rate), me, run.broke.side).expect("a mark");
    if guide != Guide::Aim {
        let up = me.pos.normalize();
        let (at, turned, speed) = match pilot {
            Pilot::With(Slip::Fast) => (goal.at, 0.0, 2.0 * l.fast),
            Pilot::With(Slip::High) => (goal.at + up * ASTRAY.0, 0.0, goal.speed),
            Pilot::With(Slip::Low) => (goal.at - up * ASTRAY.0, 0.0, goal.speed),
            // A turn to the right is one about the way down.
            Pilot::With(Slip::Ahead) => (goal.at, ASTRAY.1 * run.rate.signum(), goal.speed),
            _ => (goal.at, 0.0, goal.speed),
        };
        let at = if matches!(pilot, Pilot::With(Slip::Deep) | Pilot::Learns) { at + up * habit.over * step.script.turn(l).radius() } else { at };
        let way = glam::DQuat::from_axis_angle(-up, turned) * (at - me.pos).normalize();
        return (Order { way, pull: l.load, speed }, false);
    }
    let sight = combat::sight::lead(guns, earth, me, |t| c.targets[0].after(t)).at - me.pos;
    let off = to - sight.normalize();
    let moves = e.vel - me.vel;
    let round = (moves - to * moves.dot(to)) / s.range;
    let way = (me.vel.normalize() + off * 2.0 + round).normalize();
    (Order { way, pull: l.load, speed: goal.speed }, near && off.length() < 0.03)
}

/// `most`: the longest that it flies, s.
fn fly(ac: &Aircraft, lesson: usize, pilot: Pilot, place: &Place, most: f64) -> Went {
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let mut run = Run::new(lesson, 0);
    let mut went = Went { low: f64::INFINITY, ..Went::default() };
    let mut known = None;
    let (mut flown, mut frame) = (0.0, 0u64);
    let mut eyes = session::eyes::Eyes::default();
    let mut acts: Option<(Order, bool)> = None;
    let mut now: Option<(Limits, Enemy, Combat)> = None;
    let (mut habit, mut says) = (DIVES, (None, 0.0));
    let mut unwarned = 0.0;
    while !run.ended && flown < if bad(lesson).contains(&pilot) && went.reps.is_empty() { TRIES } else { most } {
        if run.place || now.is_none() {
            let b = run::begin(&run, ac, &earth, place, known);
            let post = Post { at: geodesy::to_ecef(b.at), radius: 1000.0, right: true };
            known = Some(b.known);
            now = Some((b.known.limits, enemy::start(ac, 0, b.at, b.heading, b.speed, post, 1.0), b.combat));
            run.place = false;
            eyes = Default::default();
        }
        let (l, mut me, c) = now.take().expect("placed");
        if run.since <= 0.0 && run.step == run.from() {
            (habit, says) = (DIVES, (None, 0.0));
        }
        // What it was told last, and for how long.
        says = if says.0 == run.coach.advice { (says.0, says.1 + STEPS as f64 * DT) } else { (run.coach.advice, 0.0) };
        if let (Pilot::Learns, (Some(a), true)) = (pilot, (says.0, says.1 > HEARS)) {
            habit = heard(habit, a);
        }
        if run.stands() {
            run = run::advance(run, ac, &l, &Flown { state: &me.state, controls: &me.controls, stalled: false }, &c, STEPS as f64 * DT);
            now = Some((l, me, c));
            continue;
        }
        let before = me.state;
        if pilot != Pilot::Clumsy || frame.is_multiple_of(if c.targets[0].after(0.0).distance(before.pos) < 1.6 * ac.guns().expect("guns").converge { 15 } else { 50 }) || acts.is_none() {
            acts = Some(flies(pilot, habit, &run, run.at, ac, &earth, &l, &before, &c));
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
            let lazy = matches!(pilot, Pilot::With(Slip::Deep) | Pilot::Learns) && !habit.full;
            if pilot == Pilot::Hauls || lazy {
                me.controls.pitch = if lazy { me.controls.pitch } else { 1.0 };
                me.controls.throttle = if lazy { me.controls.throttle.min(LAZY) } else { me.controls.throttle };
                me.state = sim::step(ac, &earth, &was.state, &me.controls, DT);
            }
            eyes = eyes.flown(ac, &me.state, DT);
        }
        went.dark = went.dark.max(eyes.sight().tunnel);
        let stalled = sim::telemetry(ac, &earth, &me.state).stalled;
        let c = combat::tick(c, ac, &earth, combat::Flown { before: &before, after: &me.state }, trigger, STEPS);
        let next = run::advance(run, ac, &l, &Flown { state: &me.state, controls: &me.controls, stalled }, &c, STEPS as f64 * DT);
        flown += STEPS as f64 * DT;
        frame += 1;
        went.low = went.low.min(geodesy::from_ecef(me.state.pos).height);
        if let (Some(f), true) = (next.fault, next.again > 0.0) {
            went.faults.push(f);
        }
        // Words go when what they ask for is done.
        if next.then && !run.then {
            let of = |run: &Run| lessons::words::sentence(&Run { hint: None, coach: Default::default(), erred: true, reads: 0.0, ..*run }, session::tutorial::Family::Keys, 1.0);
            assert_ne!(of(&next), of(&Run { then: false, ..next }));
            went.changed.push(next.step().id);
        }
        if next.hint != run.hint
            && let Some(h) = next.hint
        {
            went.hints.push(format!("{h:?}@{flown:.0}"));
        }
        let up = matches!(next.coach.advice, Some(Advice::NoseUp | Advice::LessBank | Advice::Climb));
        unwarned = if up || next.coach.seen.is_none_or(|seen| seen[0].place() > LOW) { 0.0 } else { unwarned + STEPS as f64 * DT };
        went.unwarned = went.unwarned.max(unwarned);
        if next.coach.advice == Some(Advice::Good) && next.coach.seen.is_some_and(|seen| seen.iter().any(|r| r.off() != 0.0)) {
            went.flattered += STEPS as f64 * DT;
        }
        if let Some(a) = next.coach.advice.filter(|_| !next.stands() && next.won <= 0.0) {
            match went.coach.last_mut().filter(|(last, _)| *last == a) {
                Some((_, time)) => *time += STEPS as f64 * DT,
                None => went.coach.push((a, 0.0)),
            }
        }
        if (next.cost.is_some() || next.hunted()) && (next.won > 0.0 && run.won <= 0.0 || next.again > 0.0 && run.again <= 0.0) {
            went.costs.push(lessons::words::sentence(&if next.hunted() && next.again > 0.0 { Run { reads: 1.0, erred: true, ..next.restarted() } } else { Run { again: 0.0, won: 1.0, ..next } }, session::tutorial::Family::Keys, l.indicated));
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
    (went.ended, went.flown) = (run.ended, flown);
    if let Some((.., c)) = &now {
        went.said = lessons::words::ended(&run, c, session::tutorial::Family::Keys);
    }
    went
}

/// The lessons that this shard of the test flies: one each.
fn mine() -> impl Iterator<Item = usize> + Clone {
    shards::mine(LESSONS.len())
}

#[test]
fn the_mark_works_and_a_hard_pull_does_not() {
    let cases: Vec<_> = ARMED.iter().flat_map(|&id| mine().flat_map(move |n| [Pilot::Follows, Pilot::Clumsy].into_iter().chain(bad(n)).flat_map(move |p| (0..PLACES.len()).map(move |at| (id, n, p, at))))).collect();
    let rows = laps::parallel::map_singly(&cases, |_, &(id, n, p, at)| fly(&aircraft(id), n, p, &PLACES[at], LONGEST));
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
        // One who has done the first part, or has passed the enemy too late, is
        // not told it again.
        let changes = [(Pilot::Follows, "scissors", "scissors-1"), (Pilot::Late, "merge", "merge-1")];
        assert!(changes.iter().all(|(q, id, step)| (q, *id) != (p, LESSONS[*n].id) || w.changed.contains(step)), "{which}");
        // A long fight sinks, but no lower than its enemy, which turns up 200 m
        // above the ground.
        let floor = if LESSONS[*n].id == "fight" { 150.0 } else { 500.0 };
        assert!(w.low > floor || !matches!(p, Pilot::Follows | Pilot::Clumsy), "{which}");
        assert!(LESSONS[*n].id != "fight" || !w.ended || w.said.starts_with("THE FIGHT TIME ") && !w.said.contains('{'), "{which}");
    }
}

/// How long a pilot with a slip flies, s; and how long at least the coach must
/// name it; how much of the time at most it may correct a good one.
const SLIPS: f64 = 60.0;
const NAMED: f64 = 3.0;
/// How long words must stand, s.
const READ: f64 = 2.0;
const CORRECTED: f64 = 0.3;
/// How long one may be too low before the coach says so, s.
const WARNED: f64 = 4.0;
/// Its place on the scale of the height from which on it is too low: the range
/// ends at -1.
const LOW: f64 = -1.25;

const SLIPPED: [(&str, Pilot, &[Advice]); 19] = {
    use Advice::*;
    [
        ("pursuit", Pilot::Follows, &[]),
        ("pursuit", Pilot::With(Slip::Fast), &[ThrottleBack]),
        ("pursuit", Pilot::With(Slip::High), &[NoseDown]),
        ("pursuit", Pilot::With(Slip::Low), &[NoseUp, LessBank]),
        ("pursuit", Pilot::With(Slip::Ahead), &[EaseTheTurn]),
        ("pursuit", Pilot::Gentle, &[TurnHarder]),
        ("low-yo-yo", Pilot::Follows, &[]),
        ("low-yo-yo", Pilot::With(Slip::High), &[NoseDown]),
        ("low-yo-yo", Pilot::With(Slip::Deep), &[FullThrottle, NoseUp, LessBank, Climb]),
        ("low-yo-yo", Pilot::Learns, &[FullThrottle, NoseUp, LessBank, Climb]),
        ("high-yo-yo", Pilot::Follows, &[NoseUp, Climb]),
        ("high-yo-yo", Pilot::With(Slip::Fast), &[ThrottleBack, Climb, NoseUp]),
        ("high-yo-yo", Pilot::With(Slip::High), &[NoseDown]),
        ("high-yo-yo", Pilot::With(Slip::Low), &[NoseUp, LessBank, Climb, ThrottleBack]),
        ("high-yo-yo", Pilot::Learns, &[NoseUp, LessBank, Climb, FullThrottle, NoseDown]),
        ("barrel-roll", Pilot::Follows, &[NoseUp, Climb]),
        ("barrel-roll", Pilot::With(Slip::Fast), &[ThrottleBack, Climb, NoseUp]),
        ("barrel-roll", Pilot::With(Slip::High), &[NoseDown]),
        ("barrel-roll", Pilot::With(Slip::Low), &[NoseUp, LessBank, Climb]),
    ]
};

#[test]
fn the_coach_names_what_is_wrong() {
    // No lesson has a coach that nothing here tests.
    for n in mine() {
        assert_eq!(LESSONS[n].coached, SLIPPED.iter().any(|(lesson, ..)| *lesson == LESSONS[n].id), "{}", LESSONS[n].id);
    }
    let cases: Vec<_> = ARMED.iter().flat_map(|&id| mine().flat_map(move |n| SLIPPED.iter().filter(move |(lesson, ..)| *lesson == LESSONS[n].id).map(move |&(_, p, says)| (id, n, p, says)))).collect();
    let rows = laps::parallel::map_singly(&cases, |_, &(id, n, p, _)| fly(&aircraft(id), n, p, &PLACES[0], if p == Pilot::Learns { LONGEST } else { SLIPS }));
    for ((id, n, p, _), w) in cases.iter().zip(&rows) {
        println!("{id:5} {:12} {p:?}: ended {} reps {:.0?} faults {:?} unwarned {:.1} {:.1?} {:?}", LESSONS[*n].id, w.ended, w.reps, w.faults, w.unwarned, w.coach, w.costs);
    }
    for ((id, n, p, says), w) in cases.iter().zip(&rows) {
        let which = format!("{id} {} {p:?}: {:.1?} {:?}", LESSONS[*n].id, w.coach, w.costs);
        let long = |of: &dyn Fn(Advice) -> bool| w.coach.iter().filter(|(a, _)| of(*a)).map(|(_, t)| t).sum::<f64>();
        let named = long(&|a| says.contains(&a));
        let other = long(&|a| !says.contains(&a) && a.part().is_some());
        // A good one is told what the first step says, if anything.
        if *p == Pilot::Follows {
            assert!(other < CORRECTED * w.flown, "{which}");
        } else {
            assert!(named > NAMED && named > other, "{which}");
        }
        assert!(!matches!(p, Pilot::With(Slip::Deep) | Pilot::Learns) || w.unwarned < WARNED, "{which}: {:.1} s", w.unwarned);
        assert!(*p != Pilot::Learns || w.ended, "{which}");
        assert!(w.flattered == 0.0, "{which}: {:.1} s", w.flattered);
        // Only the end of a repetition takes words back before they can be
        // read, and all three good goes at once.
        let short = w.coach.iter().filter(|(a, t)| *t < READ && *a != Advice::Good).count();
        assert!(short <= w.reps.len() + w.faults.len() + 1, "{which}");
    }
}

/// A break too soon, too late, away from the attacker and too gently: what
/// goes wrong, and what is said after it. A good one is said to be good.
#[test]
fn the_break_turn_says_what_went_wrong() {
    let cases: &[(Pilot, &[Fault], &str)] = &[
        (Pilot::Follows, &[], "GOOD. YOU TURNED WHEN"),
        (Pilot::Hasty, &[Fault::Early], "WAIT UNTIL THE ENEMY IS 1,500 FT AWAY"),
        (Pilot::Runs, &[Fault::Late], "WAIT UNTIL THE ENEMY IS 1,500 FT AWAY"),
        (Pilot::Tardy, &[Fault::Hit, Fault::Late], "ENEMY"),
        (Pilot::Astray, &[Fault::Wrong], "TURN TOWARD THE ENEMY"),
        (Pilot::Gentle, &[Fault::Hit, Fault::Followed], "PULL HARDER"),
    ];
    let cases: Vec<_> = ARMED.iter().flat_map(|&id| mine().filter(|&n| LESSONS[n].id == "break").flat_map(move |n| cases.iter().map(move |c| (id, n, c)))).collect();
    let rows = laps::parallel::map_singly(&cases, |_, &(id, n, (p, ..))| fly(&aircraft(id), n, *p, &PLACES[0], SLIPS));
    for ((id, _, (p, ..)), w) in cases.iter().zip(&rows) {
        println!("{id:5} {p:?}: reps {:.0?} faults {:?} {:?} {:?}", w.reps, w.faults, w.costs, w.hints);
    }
    for ((id, _, (p, faults, line)), w) in cases.iter().zip(&rows) {
        let which = format!("{id} {p:?}: {w:.1?}");
        // A late break can still work.
        assert!(w.faults.iter().all(|f| faults.contains(f)) && (faults.is_empty() || !w.faults.is_empty() || *p == Pilot::Tardy), "{which}");
        assert!(!w.costs.is_empty() && w.costs.iter().all(|c| c.contains(line)), "{which}");
    }
}
