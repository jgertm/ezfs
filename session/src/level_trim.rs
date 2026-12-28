//! Trim for level flight: the tab at which, at the present power and
//! configuration (throttle, flaps, gear, airbrake, loading, height,
//! weather), the aircraft settles hands off into steady level flight.
//!
//! A start in the air has that tab, however far its speed is (`start`). A
//! press of the pilot's (`within`) goes no further from the present speed
//! than `TRADE` metres of height make up: a trim for a speed far off is a
//! dive or a zoom to it, of thousands of feet in a fast aircraft at full
//! power. With power to spare at that speed the aircraft then climbs, and
//! with too little it sinks (`Outcome`), and a press later, when the speed
//! has changed, goes further. The speed, on the parabola through the
//! acceleration along the path at the present speed and at both ends of that
//! reach, is where it vanishes, or, where the power holds no speed level,
//! where the aircraft sinks least; and it goes there only as far as the
//! aircraft climbs or sinks the less for it, for on the way it swings up or
//! down. So level flight keeps its speed, and the trim does not jump with the
//! speed or the power. A trim that does not reach the present speed is at its
//! stop; and where there is no steady flight at that speed, near the stall,
//! the trim is that of the faster end of the reach.
//!
//! Level flight hands off at a throttle is the speed, angle of attack,
//! sideslip, tab, roll force and engine state at which, with the flight
//! path level, the wings held level by the aileron's trim, or by the
//! pilot's hand where the cockpit has none, the stick otherwise let go and
//! the feet off the pedals, nothing accelerates: not along the path (the
//! propeller's thrust is the drag), not across it (the lift is the
//! weight), not in pitch (the elevator floats where the tab puts it and
//! the moments balance), roll or yaw (the aircraft takes the sideslip
//! its propeller and rigging ask for, which costs drag, or, after a press,
//! the one at which the ball is in the middle, where the rudder's trim
//! reaches it), and the engine turns steadily (at a governor's speed, its
//! blades where that takes them, or for a fixed propeller where its
//! torque is the propeller's). The aileron's and the rudder's trims are
//! right for that speed and power only: as the speed goes on changing, a
//! propeller aircraft at high power rolls off slowly. The tab alone sets where the aircraft
//! settles; the speed is the one the power holds level, not the present
//! one, which it flies to, through its phugoid, once trimmed.
//!
//! At a speed, `level_at` solves them by Newton's method, the
//! aerodynamic states (circulation, separation, inflow, the floating
//! surfaces) run to their steady values for every trial; what is left is
//! the acceleration along the path.
//! Where that changes sign from forward to back, with the speed rising,
//! is a level flight the aircraft returns to when disturbed: the front
//! side of the power curve. The one nearest the present speed is taken.
//! Where the trim's travel does not reach the present speed (too slow,
//! the tab on its nose-up stop), the search starts at the nearest one it
//! does reach.
//! If there is none (the power cannot hold the aircraft level in this
//! configuration at any speed it can trim to), nothing is trimmed.
//!
//! Everything is solved on copies of the state; the flight is not
//! stepped. The aerodynamic states are run to their steady values in
//! rounds of a second (`RELAX`), not of a simulation step: what they
//! settle to does not depend on the length of a round, and in a second
//! the wake, the separation, the inflow and the gas generator are at
//! theirs; only the circulation is held to a quarter of the way a round
//! (`sim::dynamics::relaxed`).
//!
//! Solved at once it takes up to 2000 evaluations of the simulation's
//! rates, 50 ms in the page, so the page solves it a speed a frame
//! (`Solve`, `advance`): 4 to 8 frames, none of them more than 600
//! evaluations.
use glam::{DQuat, DVec3};
use sim::{Aircraft, Controls, Earth, State};

/// The level flight trimmed for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// The tab, -1 to 1 (`Controls::trim`).
    pub tab: f64,
    /// The aileron's and the rudder's trims (`Controls::roll_trim`,
    /// `yaw_trim`): with the wings level, no force on the stick and the ball
    /// in the middle, as far as they go. One that the cockpit does not have
    /// stays where it is.
    pub roll_trim: f64,
    pub yaw_trim: f64,
    /// True airspeed, m/s; angle of attack and sideslip, rad.
    pub speed: f64,
    pub alpha: f64,
    pub beta: f64,
    /// How fast it climbs at that speed on the power it has to spare, m/s.
    pub climb: f64,
    /// The trim is at its stop, and that holds no speed near the present one.
    pub short: bool,
}

impl From<&Point> for Level {
    fn from(p: &Point) -> Level {
        Level { tab: p.x[TAB], roll_trim: p.roll_trim, yaw_trim: p.x[YAW].clamp(-1.0, 1.0), speed: p.speed, alpha: p.x[ALPHA], beta: p.x[BETA], climb: p.along * p.speed / sim::atmosphere::G0, short: false }
    }
}

/// How a press of level trim came out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Set, and the aircraft flies level; or it climbs, or sinks, with the
    /// power it has.
    Level,
    Climbs,
    Sinks,
    /// Set as far as the trim goes, and that is not enough.
    Stop,
    /// Not set: on the ground, stalled, with the autopilot on, or with no
    /// steady flight to be had.
    Unable,
}

/// Up to this vertical speed the aircraft flies level, m/s: 100 ft/min, as
/// for the autopilot.
const LEVEL: f64 = 100.0 * 0.3048 / 60.0;

impl Outcome {
    /// Of a level flight found.
    pub fn of(level: &Level) -> Outcome {
        match level.climb {
            _ if level.short => Outcome::Stop,
            climb if climb > LEVEL => Outcome::Climbs,
            climb if climb < -LEVEL => Outcome::Sinks,
            _ => Outcome::Level,
        }
    }
}

/// The tab for level flight, if there is one, solved at once: see the
/// module.
pub fn tab(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Option<f64> {
    level(ac, earth, state, controls).map(|l| l.tab)
}

/// The level flight the present power holds, nearest the present speed,
/// solved at once.
pub fn level(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Option<Level> {
    let mut solve = start(ac, earth, state, controls);
    loop {
        if let Some(found) = solve.outcome() {
            return found;
        }
        solve = advance(ac, earth, &solve);
    }
}

/// A level trim being solved, one speed at a time: plain data, so that
/// the page can carry it from frame to frame and spend one speed's
/// solving on each (`advance`), never so long on one frame that it is
/// seen. Everything is of the moment it was asked for: the state, the
/// power, the configuration.
#[derive(Clone, Copy, Debug)]
pub struct Solve {
    controls: Controls,
    /// Where it was asked for, ECEF: the mean wind there is its wind.
    at: glam::DVec3,
    ned: DQuat,
    heading: DQuat,
    /// A press of the pilot's: no further than `TRADE`.
    near: bool,
    /// How far the last step came with its speed, and how often.
    unfinished: Option<(Point, u32)>,
    stage: Stage,
    /// How many times the last `advance` evaluated the simulation's
    /// rates (`sim::rates`): what it cost.
    spent: usize,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// The present speed is next, from the flight as it is; or, `steps`
    /// on, a speed nearer to what the trim's travel reaches.
    Here { start: Point, steps: u32 },
    /// Marching from `here`, a step at a time in `direction` (1 faster,
    /// -1 slower), to a change of sign of the acceleration along the path
    /// from forward (slower) to back (faster).
    March { here: Point, previous: Point, direction: f64, slope: Option<f64>, growing: u32, steps: u32 },
    /// Between two speeds, slower and faster, where it changes sign: the
    /// speed where it vanishes, by regula falsi (Illinois).
    Refine { low: Point, high: Point, fl: f64, fh: f64, side: i32, steps: u32 },
    /// Of a press: the present speed solved, the slower end of its reach is
    /// next; then the faster one; then the speed between them.
    /// There is no steady flight at the present speed, or the trim does not
    /// reach it, at this stop: perhaps at an end of the reach.
    Again { start: Point, speed: f64, stop: Option<f64> },
    /// The trim holds that end, `at`; whether it is at its stop at the
    /// present speed, `from`, is what a speed a little nearer to it tells.
    Edge { at: Point, from: f64, stop: f64 },
    Slower { here: Point },
    Faster { here: Point, slower: Option<Point> },
    Between { here: Point, speed: f64 },
    Done(Option<Level>),
}

/// The height that the way to the speed trimmed for may cost, m: 50 ft, a
/// choice. At 91 kt that is 6 kt, and at 225 kt 2.5 kt.
const TRADE: f64 = 15.24;

/// How much less it must climb or sink at another speed to go all the way
/// there, m/s: 50 ft/min, a choice.
const WORTH: f64 = LEVEL / 2.0;

/// How often a press goes on with one speed in the next frame, and the
/// evaluations after which it leaves the rest to that.
const TRIES: u32 = 4;
const MOST: usize = 440;

/// The speed that an aircraft has after it has fallen `height`, or risen by a
/// negative one: what its energy leaves. m/s, m.
fn fallen(speed: f64, height: f64) -> f64 {
    (speed * speed + 2.0 * sim::atmosphere::G0 * height).max(0.25 * speed * speed).sqrt()
}

/// The speed to trim for: where the acceleration along the path goes from
/// forward to back, on the parabola through three speeds in rising order, or
/// the line through two, or where it is the most; within them.
fn between(points: &[&Point]) -> f64 {
    let (first, last) = (points[0], points[points.len() - 1]);
    let ends = |v: f64| v.clamp(first.speed, last.speed);
    let slope = |a: &Point, b: &Point| (b.along - a.along) / (b.speed - a.speed);
    if let [a, b, c] = points {
        let bend = (slope(b, c) - slope(a, b)) / (c.speed - a.speed);
        if bend < 0.0 {
            let top = (a.speed + b.speed - slope(a, b) / bend) / 2.0;
            let most = b.along - bend * (b.speed - top).powi(2);
            return ends(top + (most / -bend).max(0.0).sqrt());
        }
    }
    let line = slope(first, last);
    if line < 0.0 { ends(last.speed - last.along / line) } else { last.speed }
}

/// The acceleration along the path at a speed, on the polynomial through those
/// of `points`.
fn along(points: &[&Point], speed: f64) -> f64 {
    let share = |p: &Point| points.iter().filter(|q| q.speed != p.speed).map(|q| (speed - q.speed) / (p.speed - q.speed)).product::<f64>();
    points.iter().map(|p| p.along * share(p)).sum()
}

/// The solve for level flight from a state at a throttle, nothing solved
/// yet. Nothing to solve on the ground, stalled or crashed.
pub fn start(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Solve {
    let earth = &earth.steady(state.pos);
    let t = sim::telemetry(ac, earth, state);
    let state = &steadied(ac, state, &controls);
    let engine = Engine::start(ac, state);
    let here = Point {
        speed: t.tas,
        x: [t.alpha.clamp(-0.1, 0.24), t.beta.clamp(-0.1, 0.1), controls.trim, if trims_roll(ac) { controls.roll_trim } else { 0.0 }, engine.value(state), controls.yaw_trim],
        engine,
        roll_trim: controls.roll_trim,
        // Of a press only (`Problem::anew`): a start's is found after its
        // speed (`flight::Balance`).
        ball: false,
        along: 0.0,
        sample: *state,
        jacobian: None,
    };
    let flying = !(t.on_ground || t.stalled || state.crashed || t.tas < 5.0);
    Solve {
        controls: Controls { pitch: 0.0, roll: 0.0, yaw: 0.0, by_position: false, ..controls },
        at: state.pos,
        ned: sim::geodesy::ned_frame(t.lat, t.lon),
        heading: DQuat::from_rotation_z(t.heading),
        near: false,
        unfinished: None,
        stage: if flying { Stage::Here { start: here, steps: 0 } } else { Stage::Done(None) },
        spent: 0,
    }
}

/// The solve for a press of the pilot's, nothing solved yet: as `start`, no
/// further from the present speed than `TRADE` metres of height make up.
pub fn within(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Solve {
    Solve { near: true, ..start(ac, earth, state, controls) }
}

/// `state` with what steady level flight has: the load factor that a
/// bobweight feels is one, whatever the pilot pulls at the moment, and the
/// flaps, the gear and the airbrake are where their levers send them.
fn steadied(ac: &Aircraft, state: &State, c: &Controls) -> State {
    State {
        load_factor: 1.0,
        pitching: 0.0,
        flap: c.flaps.clamp(0.0, 1.0),
        gear: ac.gear_time.map_or(state.gear, |_| c.gear.clamp(0.0, 1.0)),
        airbrake: ac.airbrake_time.map_or(state.airbrake, |_| c.airbrake.clamp(0.0, ac.description.airbrake_flight)),
        ..*state
    }
}

impl Solve {
    /// What was found, once it is solved: a level flight, or none.
    pub fn outcome(&self) -> Option<Option<Level>> {
        match self.stage {
            Stage::Done(found) => Some(found),
            _ => None,
        }
    }

    /// How many times the last step evaluated the simulation's rates.
    pub fn spent(&self) -> usize {
        self.spent
    }
}

/// A press's solve one speed further on: the present speed's, those of both
/// ends of its reach, and the one between them.
fn nearer(ac: &Aircraft, earth: &Earth, solve: &Solve) -> Solve {
    let earth = &earth.steady(solve.at);
    let problem = Problem { ac, earth, controls: solve.controls, ned: solve.ned, heading: solve.heading, spent: Default::default(), most: MOST };
    let (speed, from, rounds) = match &solve.stage {
        Stage::Here { start, .. } => (start.speed, start, FIRST),
        Stage::Again { start, speed, .. } => (*speed, start, FIRST),
        Stage::Edge { at, from, .. } => (at.speed + (from - at.speed) / 4.0, at, TRIAL),
        Stage::Slower { here } => (fallen(here.speed, -TRADE), here, TRIAL),
        Stage::Faster { here, .. } => (fallen(here.speed, TRADE), here, TRIAL),
        Stage::Between { here, speed } => (*speed, here, TRIAL),
        Stage::March { .. } | Stage::Refine { .. } | Stage::Done(_) => return *solve,
    };
    let (from, tries) = solve.unfinished.map_or((problem.anew(from), 0), |unfinished| unfinished);
    let found = problem.level_at(speed, &from, rounds);
    let spent = problem.spent.get();
    if let Err(Unsolved::More(p)) = &found
        && tries < TRIES
    {
        return Solve { unfinished: Some((*p, tries + 1)), spent, ..*solve };
    }
    let stage = match (solve.stage, found) {
        (Stage::Here { .. }, Ok(here)) => Stage::Slower { here },
        // Nose up the trim reaches faster speeds, and nose down slower ones.
        (Stage::Here { start, .. }, Err(Unsolved::Stop(at))) => Stage::Again { start, speed: fallen(speed, TRADE * at.x[TAB].signum()), stop: Some(at.x[TAB].signum()) },
        // No steady flight so slow, near the stall: perhaps at the faster end.
        (Stage::Here { start, .. }, Err(_)) => Stage::Again { start, speed: fallen(speed, TRADE), stop: None },
        (Stage::Again { start, stop: Some(stop), .. }, Ok(at)) => Stage::Edge { at, from: start.speed, stop },
        (Stage::Again { .. }, Ok(p)) => Stage::Done(Some((&p).into())),
        // As far as the trim goes; but near the stall not onto its stop.
        (Stage::Again { .. }, Err(Unsolved::Stop(at))) if !sim::telemetry(ac, earth, &at.sample).stalled => {
            Stage::Done(Some(Level { tab: at.x[TAB].signum(), short: true, ..(&at).into() }))
        }
        // At its stop, if it gets there on the way to the present speed; if
        // not, it is the stall that is in the way.
        (Stage::Edge { at, from, stop }, found) => {
            let there = found.map_or(at.x[TAB], |p| at.x[TAB] + (p.x[TAB] - at.x[TAB]) * (from - at.speed) / (p.speed - at.speed));
            let tab = if there * stop >= 1.0 { stop } else { at.x[TAB] };
            Stage::Done(Some(Level { tab, ..(&at).into() }))
        }
        (Stage::Slower { here }, found) => Stage::Faster { here, slower: found.ok() },
        (Stage::Faster { here, slower }, found) => {
            let faster = found.ok();
            let points: Vec<&Point> = [slower.as_ref(), Some(&here), faster.as_ref()].into_iter().flatten().collect();
            let to = if points.len() > 1 { between(&points) } else { here.speed };
            // As far on as it climbs or sinks the less for it: where it flies
            // level already it stays, and below the speed of the least drag,
            // with power to spare, it would climb the more, faster. To get to
            // another speed it swings up or down first, for little.
            let climb = |along: f64, speed: f64| (along * speed / sim::atmosphere::G0).abs();
            let less = climb(here.along, here.speed) - climb(along(&points, to), to);
            Stage::Between { here, speed: here.speed + (to - here.speed) * (less / WORTH).clamp(0.0, 1.0) }
        }
        (Stage::Between { here, .. }, found) => Stage::Done(Some((&found.unwrap_or(here)).into())),
        _ => Stage::Done(None),
    };
    Solve { stage, unfinished: None, spent, ..*solve }
}

/// The solve one speed further on.
pub fn advance(ac: &Aircraft, earth: &Earth, solve: &Solve) -> Solve {
    if solve.near {
        return nearer(ac, earth, solve);
    }
    let earth = &earth.steady(solve.at);
    let problem = Problem { ac, earth, controls: solve.controls, ned: solve.ned, heading: solve.heading, spent: Default::default(), most: usize::MAX };
    let march = |here: Point, direction: f64| Stage::March { here, previous: here, direction, slope: None, growing: 0, steps: 0 };
    let stage = match solve.stage {
        Stage::Again { .. } | Stage::Edge { .. } | Stage::Slower { .. } | Stage::Faster { .. } | Stage::Between { .. } => solve.stage,
        Stage::Done(found) => Stage::Done(found),
        // Slower if it decelerates here and that is the front side;
        // otherwise faster.
        Stage::Here { start, steps } => match problem.level_at(start.speed, &start, if steps == 0 { FIRST } else { TRIAL }) {
            Err(Unsolved::Stop(at)) if steps < REACHES => {
                let speed = at.speed * (1.0 + at.x[TAB] * MARCH.1);
                Stage::Here { start: Point { speed, ..at }, steps: steps + 1 }
            }
            Err(_) => Stage::Done(None),
            Ok(here) => march(here, if here.along < 0.0 { -1.0 } else { 1.0 }),
        },
        Stage::March { here, previous, direction, slope, growing, steps } => {
            // As far as the slope says the crossing is, and a little
            // further, within bounds.
            let guess = slope.filter(|k| *k != 0.0).map_or(MARCH.0, |k| 1.2 * (previous.along / k).abs() / previous.speed);
            let speed = previous.speed * (1.0 + direction * guess.clamp(MARCH.0, MARCH.1));
            match problem.level_at(speed, &previous, TRIAL) {
                Err(_) => Stage::Done(None),
                Ok(p) => {
                    let (slow, fast) = if direction > 0.0 { (previous, p) } else { (p, previous) };
                    // Slowing on the back side, or speeding up past the
                    // most a decelerating aircraft gets back to: no level
                    // flight this way. From the back side, it is faster.
                    let worse = p.along < previous.along && p.along < 0.0;
                    let growing = if worse { growing + 1 } else { 0 };
                    if slow.along > 0.0 && fast.along <= 0.0 {
                        Stage::Refine { low: slow, high: fast, fl: slow.along, fh: fast.along, side: 0, steps: 0 }
                    } else if growing >= 2 && direction < 0.0 {
                        march(here, 1.0)
                    } else if growing >= 2 || steps + 1 >= STEPS {
                        Stage::Done(None)
                    } else {
                        let slope = Some((p.along - previous.along) / (p.speed - previous.speed));
                        Stage::March { here, previous: p, direction, slope, growing, steps: steps + 1 }
                    }
                }
            }
        }
        Stage::Refine { low, high, mut fl, mut fh, side, steps } => {
            let speed = (low.speed * fh - high.speed * fl) / (fh - fl);
            let guess = if speed - low.speed < high.speed - speed { &low } else { &high };
            match problem.level_at(speed, guess, TRIAL) {
                Err(_) => Stage::Done(None),
                Ok(p) if high.speed - low.speed < SPEED_TOLERANCE || p.along.abs() < 1e-4 => {
                    Stage::Done(Some((&p).into()))
                }
                Ok(_) if steps + 1 >= REFINES => Stage::Done(None),
                Ok(p) if p.along > 0.0 => {
                    if side == 1 {
                        fh *= 0.5;
                    }
                    Stage::Refine { low: p, high, fl: p.along, fh, side: 1, steps: steps + 1 }
                }
                Ok(p) => {
                    if side == -1 {
                        fl *= 0.5;
                    }
                    Stage::Refine { low, high: p, fl, fh: p.along, side: -1, steps: steps + 1 }
                }
            }
        }
    };
    Solve { stage, spent: problem.spent.get(), ..*solve }
}

/// The throttle that holds the present speed in level flight, with the tab
/// there, being solved a throttle at a time (`Power::advance`): the start of
/// a flight at a speed (`flight::begin_level`), where `Solve` finds the speed
/// of a throttle.
#[derive(Clone, Copy, Debug)]
pub struct Power {
    solve: Solve,
    /// The level flight solved last, the acceleration along the path left
    /// over, and its throttle.
    last: Option<(f64, Point)>,
    /// The throttles, and that acceleration, between which it is.
    low: Option<(f64, f64)>,
    high: Option<(f64, f64)>,
    steps: u32,
    done: bool,
}

/// The first step to more or less throttle; each next one is twice that.
const THROTTLE_STEP: f64 = 0.1;
/// Solved when what is left along the path is less than this, m/s^2: a tenth
/// of a knot in ten seconds; or after so many throttles.
const POWER_TOLERANCE: f64 = 0.005;
const THROTTLES: u32 = 16;

/// The solve for the power of a state in level flight, nothing solved yet,
/// from the throttle of the controls. Nothing to solve on the ground,
/// stalled or crashed.
pub fn power(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Power {
    let solve = start(ac, earth, state, controls);
    let done = matches!(solve.stage, Stage::Done(_));
    Power { solve, last: None, low: None, high: None, steps: 0, done }
}

impl Power {
    /// The throttle, the tab, and the state flown, with its propeller as it
    /// then turns, once they are solved; none where there is no level flight
    /// at the speed. With too little power it is all of it.
    pub fn outcome(&self) -> Option<Option<(f64, f64, State)>> {
        self.done.then(|| self.last.map(|(throttle, p)| (throttle, p.x[TAB], p.sample)))
    }

    /// The solve one throttle further on.
    pub fn advance(self, ac: &Aircraft, earth: &Earth) -> Power {
        let guess = match (self.last, self.solve.stage) {
            (Some((_, p)), _) | (None, Stage::Here { start: p, .. }) => p,
            _ => return Power { done: true, ..self },
        };
        let throttle = match (self.last, self.low, self.high) {
            (None, ..) => self.solve.controls.throttle,
            (_, Some((a, fa)), Some((b, fb))) => {
                // By regula falsi, kept off the ends, which it can stick to.
                let share = (fa / (fa - fb)).clamp(0.1, 0.9);
                a + (b - a) * share
            }
            (Some((at, p)), ..) => (at + THROTTLE_STEP * f64::from(1 << self.steps.min(4)) * -p.along.signum()).clamp(0.0, 1.0),
        };
        let earth = &earth.steady(self.solve.at);
        let problem = Problem { ac, earth, controls: Controls { throttle, ..self.solve.controls }, ned: self.solve.ned, heading: self.solve.heading, spent: Default::default(), most: usize::MAX };
        let rounds = if self.last.is_none() { FIRST } else { TRIAL };
        // The Jacobian is another at another power, and so is the engine's
        // state: on its governor again where it had come off.
        let guess = Point { jacobian: None, ..guess };
        let Ok(p) = problem.level_at(guess.speed, &guess, rounds) else { return Power { done: true, ..self } };
        let (low, high) = if p.along < 0.0 { (Some((throttle, p.along)), self.high) } else { (self.low, Some((throttle, p.along))) };
        let ends = (throttle >= 1.0 && p.along < 0.0) || (throttle <= 0.0 && p.along > 0.0);
        let steps = self.steps + 1;
        Power { last: Some((throttle, p)), low, high, steps, done: ends || p.along.abs() < POWER_TOLERANCE || steps >= THROTTLES, ..self }
    }
}

/// What the engine's steady state is solved for: the engine speed of a
/// fixed propeller (or a governed one on a stop), or the blade pitch of
/// a governed one, the engine at the governor's speed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Engine {
    Speed,
    Pitch,
}

impl Engine {
    fn start(ac: &Aircraft, state: &State) -> Engine {
        match ac.rotor.governor {
            Some(g) if (0.0..=g.travel).contains(&state.blade_pitch) => Engine::Pitch,
            _ => Engine::Speed,
        }
    }
    fn value(self, state: &State) -> f64 {
        match self {
            Engine::Speed => state.engine_speed,
            Engine::Pitch => state.blade_pitch,
        }
    }
}

/// Whether the cockpit has an aileron trim.
fn trims_roll(ac: &Aircraft) -> bool {
    ac.lateral_trim.aileron.is_some_and(|k| k.cockpit.is_some())
}

/// Whether it has a rudder trim, and one that works: with the damper's
/// switch off, one that goes through the damper is dead.
fn trims_yaw(ac: &Aircraft, c: &Controls) -> bool {
    ac.lateral_trim.rudder.is_some_and(|k| k.cockpit.is_some() && !(c.damper_off && k.damper.is_some()))
}

/// The unknowns at a speed, by index into `Point::x`: angle of attack
/// and sideslip, rad; the tab; what holds the wings level, the aileron's trim
/// and, past its stop or without one, the pilot's force on the stick in roll,
/// of all a pilot has (`sim::controls`); the engine's speed, rad/s, or
/// its blades' pitch, rad (`Engine`); and the rudder's trim, past its stop
/// the pedals too, if it is to centre the ball (`Point::ball`).
const ALPHA: usize = 0;
const BETA: usize = 1;
const TAB: usize = 2;
const ROLL: usize = 3;
const ENGINE: usize = 4;
const YAW: usize = 5;
const N: usize = 6;

/// A level flight at a speed, solved but for the acceleration along the
/// path, m/s^2, positive forward.
#[derive(Clone, Copy, Debug)]
struct Point {
    speed: f64,
    x: [f64; N],
    engine: Engine,
    roll_trim: f64,
    /// The rudder's trim centres the ball; else it stays, there being none, or
    /// at its stop, and the aircraft takes the sideslip it asks for.
    ball: bool,
    along: f64,
    /// The state with its aerodynamic states settled.
    sample: State,
    /// The Jacobian last used to solve it.
    jacobian: Option<[[f64; N]; N]>,
}

/// Why a speed has no solution.
enum Unsolved {
    /// The tab is on a stop, 1 or -1, and more is wanted: as near as it
    /// comes. It reaches faster speeds nose up, slower ones nose down.
    Stop(Point),
    /// `Problem::most` evaluations were made, and it is this far.
    More(Point),
    No,
}

struct Problem<'a> {
    ac: &'a Aircraft,
    earth: &'a Earth<'a>,
    controls: Controls,
    ned: DQuat,
    heading: DQuat,
    /// How many times the simulation's rates have been evaluated.
    spent: std::cell::Cell<usize>,
    most: usize,
}

/// The length of a round of relaxation of the aerodynamic states, s,
/// and how many rounds: from the flight as it is, from a settled state
/// nearby for a trial and for a difference of the Jacobian, and to let
/// the last of the lag out of a solution.
const RELAX: f64 = 1.0;
const FIRST: usize = 60;
const TRIAL: usize = 15;
const JACOBIAN: usize = 15;
const SETTLED: usize = 30;

/// The least and most step of a march, of the speed.
const MARCH: (f64, f64) = (0.03, 0.15);
/// The most steps a march takes, and a refinement.
const STEPS: u32 = 24;
const REFINES: u32 = 30;
/// The most steps to a speed the trim's travel reaches.
const REACHES: u32 = 5;
/// Settled when the speed is known to this, m/s: a few hundredths of
/// the speed one step of the tab moves (`input::trim`).
const SPEED_TOLERANCE: f64 = 0.02;

impl Problem<'_> {
    /// The aileron's trim and the force on the stick that `x` has.
    fn roll(&self, x: &[f64; N]) -> (f64, f64) {
        let trim = if trims_roll(self.ac) { x[ROLL].clamp(-1.0, 1.0) } else { 0.0 };
        (if trims_roll(self.ac) { trim } else { self.controls.roll_trim }, x[ROLL] - trim)
    }

    /// The accelerations that must vanish at a speed (across the path,
    /// m/s^2; roll, pitch and yaw, rad/s^2; the shaft's, scaled; sideways,
    /// m/s^2, or nothing if the ball is let go), the one
    /// along the path, and the settled state.
    fn residual(&self, speed: f64, x: &[f64; N], (engine, ball): (Engine, bool), from: &State, rounds: usize) -> ([f64; N], f64, State) {
        let (roll_trim, roll) = self.roll(x);
        let yaw_trim = x[YAW].clamp(-1.0, 1.0);
        let c = Controls { trim: x[TAB], roll_trim, roll, yaw_trim, yaw: x[YAW] - yaw_trim, ..self.controls };
        let air = self.heading * DVec3::X;
        let (engine_speed, blade_pitch) = match (engine, self.ac.rotor.governor) {
            (Engine::Pitch, Some(g)) => (g.set(c.throttle), x[ENGINE]),
            (Engine::Pitch, None) => (from.engine_speed, x[ENGINE]),
            (Engine::Speed, _) => (x[ENGINE], from.blade_pitch),
        };
        let s = State {
            vel: self.ned * (air * speed + self.earth.weather.wind),
            // Yawed off the path by the sideslip, pitched up by the
            // angle of attack, the wings level.
            att: self.ned * self.heading * DQuat::from_rotation_z(-x[BETA]) * DQuat::from_rotation_y(x[ALPHA]),
            omega: DVec3::ZERO,
            engine_speed,
            blade_pitch,
            ..*from
        };
        // A gas turbine is where the lever puts it.
        let s = sim::dynamics::spooled(self.ac, self.earth, &s, &c);
        self.spent.set(self.spent.get() + rounds + 2);
        let s = (0..rounds).fold(s, |s, _| {
            sim::dynamics::relaxed(self.ac, &s, &sim::rates(self.ac, self.earth, &s, &c).evaluation, RELAX)
        });
        let r = sim::rates(self.ac, self.earth, &s, &c);
        let a = self.ned.conjugate() * r.acceleration;
        let w = r.angular_acceleration;
        let sideways = if ball { a.dot(self.heading * DVec3::Y) } else { 0.0 };
        ([a.z, w.x, w.y, w.z, 0.01 * r.shaft_acceleration, sideways], a.dot(air), s)
    }

    /// A guess for another speed: there the rudder's trim may centre the ball.
    fn anew(&self, from: &Point) -> Point {
        let ball = trims_yaw(self.ac, &self.controls);
        Point { ball, jacobian: from.jacobian.filter(|_| from.ball == ball), ..*from }
    }

    /// Level flight at `speed` but for the acceleration along the path,
    /// from a guess.
    fn level_at(&self, speed: f64, guess: &Point, rounds: usize) -> Result<Point, Unsolved> {
        let p = self.governed(speed, guess, rounds)?;
        // The rudder's trim past its stop: there, and the ball let go.
        if p.ball && p.x[YAW].abs() > 1.0 {
            let mut x = p.x;
            x[YAW] = x[YAW].clamp(-1.0, 1.0);
            return self.governed(speed, &Point { x, ball: false, jacobian: None, ..p }, rounds);
        }
        Ok(p)
    }

    fn governed(&self, speed: f64, guess: &Point, rounds: usize) -> Result<Point, Unsolved> {
        let p = self.newton(speed, guess, rounds)?;
        // A governor's blades past their travel: on the stop, and the
        // engine speed is what is solved for.
        match (p.engine, self.ac.rotor.governor) {
            (Engine::Pitch, Some(g)) if !(0.0..=g.travel).contains(&p.x[ENGINE]) => {
                let sample = State { blade_pitch: p.x[ENGINE].clamp(0.0, g.travel), ..p.sample };
                let mut x = p.x;
                x[ENGINE] = sample.engine_speed;
                self.newton(speed, &Point { x, engine: Engine::Speed, sample, jacobian: None, ..p }, rounds)
            }
            _ => Ok(p),
        }
    }

    fn newton(&self, speed: f64, guess: &Point, rounds: usize) -> Result<Point, Unsolved> {
        let how = (guess.engine, guess.ball);
        let mut x = guess.x;
        let (mut r, _, mut sample) = self.residual(speed, &x, how, &guess.sample, rounds);
        let at = |x: [f64; N], along, sample, jacobian| Point { speed, x, roll_trim: self.roll(&x).0, along, sample, jacobian, ..*guess };
        // The Jacobian is kept while it serves (the chord method): it
        // changes little from one speed to the next, and each one costs
        // as much as five trials.
        let mut jacobian = guess.jacobian;
        // A trim does less than the hand: it may go further at a time.
        let (hand, most) = if trims_roll(self.ac) { (0.2, 2.0) } else { (0.1, 1.0) };
        for _ in 0..30 {
            if self.spent.get() > self.most {
                return Err(Unsolved::More(at(x, 0.0, sample, jacobian)));
            }
            let j = match jacobian {
                Some(j) => j,
                None => self.jacobian(speed, &x, how, &sample),
            };
            let dx = solve(j, r.map(|v| -v)).ok_or(Unsolved::No)?;
            // Steps no longer than the linearisation holds for.
            let scale = [(ALPHA, 0.05), (BETA, 0.02), (TAB, 0.3), (ROLL, hand), (YAW, 0.5)]
                .iter()
                .fold(1.0f64, |k, &(i, step)| k.min(step / dx[i].abs()));
            let mut next = x;
            for i in 0..N {
                next[i] += scale * dx[i];
            }
            next[ALPHA] = next[ALPHA].clamp(-0.2, 0.3);
            next[BETA] = next[BETA].clamp(-0.2, 0.2);
            next[TAB] = next[TAB].clamp(-1.0, 1.0);
            next[ROLL] = next[ROLL].clamp(-most, most);
            next[YAW] = next[YAW].clamp(-2.0, 2.0);
            if guess.engine == Engine::Speed {
                next[ENGINE] = next[ENGINE].max(if self.ac.rotor.present() { 1.0 } else { 0.0 });
            }
            let fresh = jacobian.is_none();
            // On the stop already, and a fresh Jacobian asks for more.
            if fresh && x[TAB].abs() == 1.0 && next[TAB] == x[TAB] {
                return Err(Unsolved::Stop(at(next, 0.0, sample, Some(j))));
            }
            let (rn, _, sn) = self.residual(speed, &next, how, &sample, TRIAL);
            // A Jacobian that no longer halves what is left (or half of
            // what a shortened step should take out) is made afresh; a
            // fresh one's step is taken whatever comes.
            if size(&rn) > (1.0 - 0.5 * scale) * size(&r) && !fresh {
                jacobian = None;
                continue;
            }
            jacobian = Some(j);
            (x, r, sample) = (next, rn, sn);
            if scale == 1.0 && dx[ALPHA].abs() < 1e-5 && dx[BETA].abs() < 1e-5 && dx[TAB].abs() < 1e-5 {
                break;
            }
        }
        // Settled: the last of the lag let out, and what is left small.
        let (r, along, sample) = self.residual(speed, &x, how, &sample, SETTLED);
        if size(&r) < 1.0 { Ok(at(x, along, sample, jacobian)) } else { Err(Unsolved::No) }
    }

    /// The Jacobian of the residual at `x`, by forward differences taken
    /// away from the tab's and the hand's stops, where they do nothing
    /// more. Each difference is from the same settled state and the same
    /// rounds as its base, so what settling is left cancels.
    fn jacobian(&self, speed: f64, x: &[f64; N], how: (Engine, bool), sample: &State) -> [[f64; N]; N] {
        let away = |v: f64, h: f64| if v > 0.9 { -h } else { h };
        let steps = [1e-4, 1e-4, away(x[TAB], 1e-4), away(x[ROLL], 1e-3), if how.0 == Engine::Speed { 0.2 } else { 1e-3 }, away(x[YAW], 1e-3)];
        let (r, _, _) = self.residual(speed, x, how, sample, JACOBIAN);
        let mut jacobian = [[0.0; N]; N];
        // A rudder's trim that stays costs no difference.
        jacobian[YAW][YAW] = 1.0;
        for (col, h) in steps.into_iter().enumerate().take(if how.1 { N } else { YAW }) {
            let mut moved = *x;
            moved[col] += h;
            let (rm, _, _) = self.residual(speed, &moved, how, sample, JACOBIAN);
            for row in 0..N {
                jacobian[row][col] = (rm[row] - r[row]) / h;
            }
        }
        jacobian
    }
}

/// How far a residual is from steady: 1 at the most that counts as
/// steady, 0.02 m/s^2 across the path and sideways, 0.002 rad/s^2 about each axis,
/// 5 rad/s^2 of the shaft's.
fn size(r: &[f64; N]) -> f64 {
    let most = [0.02, 0.002, 0.002, 0.002, 0.05, 0.02];
    r.iter().zip(most).fold(0.0, |m, (v, k)| m.max(v.abs() / k))
}

/// Solves `a x = b` by Gaussian elimination with partial pivoting.
fn solve(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if !a[pivot][col].is_finite() || a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..N {
            let k = a[row][col] / a[col][col];
            for j in col..N {
                a[row][j] -= k * a[col][j];
            }
            b[row] -= k * b[col];
        }
    }
    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let sum: f64 = (row + 1..N).map(|j| a[row][j] * x[j]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    Some(x)
}
