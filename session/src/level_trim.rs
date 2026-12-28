//! Trim for level flight: the tab at which, at the present power and
//! configuration (throttle, flaps, gear, airbrake, loading, height,
//! weather), the aircraft settles hands off into steady level flight.
//!
//! Level flight hands off at a throttle is the speed, angle of attack,
//! sideslip, tab, roll force and engine state at which, with the flight
//! path level, the wings held level by the pilot's hand (as a pilot
//! does; nothing else holds them), the stick otherwise let go and the
//! feet off the pedals, nothing accelerates: not along the path (the
//! propeller's thrust is the drag), not across it (the lift is the
//! weight), not in pitch (the elevator floats where the tab puts it and
//! the moments balance), roll or yaw (the aircraft takes the sideslip
//! its propeller and rigging ask for, which costs drag: 2 degrees in the
//! PC-21), and the engine turns steadily (at a governor's speed, its
//! blades where that takes them, or for a fixed propeller where its
//! torque is the propeller's). The tab alone sets where the aircraft
//! settles; the speed is the one the power holds level, not the present
//! one, which it flies to, through its phugoid, once trimmed.
//!
//! At a speed, `level_at` solves the five by Newton's method, the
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
    /// True airspeed, m/s; angle of attack and sideslip, rad.
    pub speed: f64,
    pub alpha: f64,
    pub beta: f64,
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
    Done(Option<Level>),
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
        x: [t.alpha.clamp(-0.1, 0.24), t.beta.clamp(-0.1, 0.1), controls.trim, 0.0, engine.value(state)],
        engine,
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
        stage: if flying { Stage::Here { start: here, steps: 0 } } else { Stage::Done(None) },
        spent: 0,
    }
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

    /// The pitch trim when it was asked for.
    pub fn trim(&self) -> f64 {
        self.controls.trim
    }
}

/// The solve one speed further on.
pub fn advance(ac: &Aircraft, earth: &Earth, solve: &Solve) -> Solve {
    let earth = &earth.steady(solve.at);
    let problem = Problem { ac, earth, controls: solve.controls, ned: solve.ned, heading: solve.heading, spent: Default::default() };
    let march = |here: Point, direction: f64| Stage::March { here, previous: here, direction, slope: None, growing: 0, steps: 0 };
    let stage = match solve.stage {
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
                    Stage::Done(Some(Level { tab: p.x[TAB], speed: p.speed, alpha: p.x[ALPHA], beta: p.x[BETA] }))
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
        let problem = Problem { ac, earth, controls: Controls { throttle, ..self.solve.controls }, ned: self.solve.ned, heading: self.solve.heading, spent: Default::default() };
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

/// The unknowns at a speed, by index into `Point::x`: angle of attack
/// and sideslip, rad; the tab; the pilot's force on the stick in roll,
/// of all a pilot has (`sim::controls`); the engine's speed, rad/s, or
/// its blades' pitch, rad (`Engine`).
const ALPHA: usize = 0;
const BETA: usize = 1;
const TAB: usize = 2;
const ROLL: usize = 3;
const ENGINE: usize = 4;
const N: usize = 5;

/// A level flight at a speed, solved but for the acceleration along the
/// path, m/s^2, positive forward.
#[derive(Clone, Copy, Debug)]
struct Point {
    speed: f64,
    x: [f64; N],
    engine: Engine,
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
    /// The accelerations that must vanish at a speed (across the path,
    /// m/s^2; roll, pitch and yaw, rad/s^2; the shaft's, scaled), the one
    /// along the path, and the settled state.
    fn residual(&self, speed: f64, x: &[f64; N], engine: Engine, from: &State, rounds: usize) -> ([f64; N], f64, State) {
        let c = Controls { trim: x[TAB], roll: x[ROLL], ..self.controls };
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
        ([a.z, w.x, w.y, w.z, 0.01 * r.shaft_acceleration], a.dot(air), s)
    }

    /// Level flight at `speed` but for the acceleration along the path,
    /// from a guess.
    fn level_at(&self, speed: f64, guess: &Point, rounds: usize) -> Result<Point, Unsolved> {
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
        let engine = guess.engine;
        let mut x = guess.x;
        let (mut r, _, mut sample) = self.residual(speed, &x, engine, &guess.sample, rounds);
        // The Jacobian is kept while it serves (the chord method): it
        // changes little from one speed to the next, and each one costs
        // as much as five trials.
        let mut jacobian = guess.jacobian.filter(|_| guess.engine == engine);
        for _ in 0..30 {
            let j = match jacobian {
                Some(j) => j,
                None => self.jacobian(speed, &x, engine, &sample),
            };
            let dx = solve(j, r.map(|v| -v)).ok_or(Unsolved::No)?;
            // Steps no longer than the linearisation holds for.
            let scale = [(ALPHA, 0.05), (BETA, 0.02), (TAB, 0.3), (ROLL, 0.1)]
                .iter()
                .fold(1.0f64, |k, &(i, most)| k.min(most / dx[i].abs()));
            let mut next = x;
            for i in 0..N {
                next[i] += scale * dx[i];
            }
            next[ALPHA] = next[ALPHA].clamp(-0.2, 0.3);
            next[BETA] = next[BETA].clamp(-0.2, 0.2);
            next[TAB] = next[TAB].clamp(-1.0, 1.0);
            next[ROLL] = next[ROLL].clamp(-1.0, 1.0);
            if engine == Engine::Speed {
                next[ENGINE] = next[ENGINE].max(if self.ac.rotor.present() { 1.0 } else { 0.0 });
            }
            let fresh = jacobian.is_none();
            // On the stop already, and a fresh Jacobian asks for more.
            if fresh && x[TAB].abs() == 1.0 && next[TAB] == x[TAB] {
                return Err(Unsolved::Stop(Point { speed, x: next, engine, along: 0.0, sample, jacobian: Some(j) }));
            }
            let (rn, _, sn) = self.residual(speed, &next, engine, &sample, TRIAL);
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
        let (r, along, sample) = self.residual(speed, &x, engine, &sample, SETTLED);
        if size(&r) < 1.0 { Ok(Point { speed, x, engine, along, sample, jacobian }) } else { Err(Unsolved::No) }
    }

    /// The Jacobian of the residual at `x`, by forward differences taken
    /// away from the tab's and the hand's stops, where they do nothing
    /// more. Each difference is from the same settled state and the same
    /// rounds as its base, so what settling is left cancels.
    fn jacobian(&self, speed: f64, x: &[f64; N], engine: Engine, sample: &State) -> [[f64; N]; N] {
        let away = |v: f64, h: f64| if v > 0.9 { -h } else { h };
        let steps = [1e-4, 1e-4, away(x[TAB], 1e-4), away(x[ROLL], 1e-3), if engine == Engine::Speed { 0.2 } else { 1e-3 }];
        let (r, _, _) = self.residual(speed, x, engine, sample, JACOBIAN);
        let mut jacobian = [[0.0; N]; N];
        for (col, h) in steps.into_iter().enumerate() {
            let mut moved = *x;
            moved[col] += h;
            let (rm, _, _) = self.residual(speed, &moved, engine, sample, JACOBIAN);
            for row in 0..N {
                jacobian[row][col] = (rm[row] - r[row]) / h;
            }
        }
        jacobian
    }
}

/// How far a residual is from steady: 1 at the most that counts as
/// steady, 0.02 m/s^2 across the path, 0.002 rad/s^2 about each axis,
/// 5 rad/s^2 of the shaft's.
fn size(r: &[f64; N]) -> f64 {
    let most = [0.02, 0.002, 0.002, 0.002, 0.05];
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
