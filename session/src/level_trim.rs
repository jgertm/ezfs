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
//! If there is none (the power cannot hold the aircraft level in this
//! configuration at any speed it can trim to), nothing is trimmed.
//!
//! Everything is solved on copies of the state; the flight is not
//! stepped.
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

/// The tab for level flight, if there is one: see the module.
pub fn tab(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Option<f64> {
    level(ac, earth, state, controls).map(|l| l.tab)
}

/// The level flight the present power holds, nearest the present speed.
pub fn level(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Option<Level> {
    let t = sim::telemetry(ac, earth, state);
    if t.on_ground || t.stalled || state.crashed || t.tas < 5.0 {
        return None;
    }
    let problem = Problem {
        ac,
        earth,
        controls: Controls { pitch: 0.0, roll: 0.0, yaw: 0.0, by_position: false, ..controls },
        ned: sim::geodesy::ned_frame(t.lat, t.lon),
        heading: DQuat::from_rotation_z(t.heading),
    };
    let engine = Engine::start(ac, state);
    let start = Point {
        speed: t.tas,
        x: [t.alpha.clamp(-0.1, 0.24), t.beta.clamp(-0.1, 0.1), controls.trim, 0.0, engine.value(state)],
        engine,
        along: 0.0,
        sample: *state,
        jacobian: None,
    };
    let here = problem.level_at(t.tas, &start, 200)?;
    // March from here to a change of sign of the acceleration along the
    // path from forward (slower) to back (faster). Slower if it
    // decelerates here and that is the front side; otherwise faster.
    let bracket = if here.along < 0.0 {
        match problem.march(&here, -1.0) {
            March::Found(low, high) => Some((low, high)),
            March::BackSide => problem.march(&here, 1.0).found(),
            March::None => None,
        }
    } else {
        problem.march(&here, 1.0).found()
    }?;
    let found = problem.refine(bracket)?;
    Some(Level { tab: found.x[TAB], speed: found.speed, alpha: found.x[ALPHA], beta: found.x[BETA] })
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

enum March {
    /// Two speeds, slower and faster, between which the acceleration
    /// along the path goes from forward to back.
    Found(Point, Point),
    /// Slowing, the deceleration grows: the back side of the curve.
    BackSide,
    None,
}

impl March {
    fn found(self) -> Option<(Point, Point)> {
        match self {
            March::Found(low, high) => Some((low, high)),
            _ => None,
        }
    }
}

struct Problem<'a> {
    ac: &'a Aircraft,
    earth: &'a Earth<'a>,
    controls: Controls,
    ned: DQuat,
    heading: DQuat,
}

/// The least and most step of a march, of the speed.
const MARCH: (f64, f64) = (0.03, 0.15);
/// The most steps a march takes.
const STEPS: usize = 24;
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
            (Engine::Pitch, Some(g)) => (sim::propulsion::rad_per_s(g.rpm), x[ENGINE]),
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
        // A turboprop's gas generator is where the lever puts it.
        let s = State { core: sim::rates(self.ac, self.earth, &s, &c).evaluation.core_target, ..s };
        let s = (0..rounds).fold(s, |s, _| {
            sim::dynamics::relaxed(self.ac, &s, &sim::rates(self.ac, self.earth, &s, &c).evaluation, 0.02)
        });
        let r = sim::rates(self.ac, self.earth, &s, &c);
        let a = self.ned.conjugate() * r.acceleration;
        let w = r.angular_acceleration;
        ([a.z, w.x, w.y, w.z, 0.01 * r.shaft_acceleration], a.dot(air), s)
    }

    /// Level flight at `speed` but for the acceleration along the path,
    /// from a guess.
    fn level_at(&self, speed: f64, guess: &Point, rounds: usize) -> Option<Point> {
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
            _ => Some(p),
        }
    }

    fn newton(&self, speed: f64, guess: &Point, rounds: usize) -> Option<Point> {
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
                None => self.jacobian(speed, &x, engine, &sample, &r),
            };
            let dx = solve(j, r.map(|v| -v))?;
            // Steps no longer than the linearisation holds for.
            let scale = [(ALPHA, 0.02), (BETA, 0.02), (TAB, 0.1), (ROLL, 0.1)]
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
                next[ENGINE] = next[ENGINE].max(1.0);
            }
            let (rn, _, sn) = self.residual(speed, &next, engine, &sample, 40);
            // A Jacobian that no longer halves what is left is
            // made afresh; a fresh one's step is taken whatever comes.
            let fresh = jacobian.is_none();
            if size(&rn) > 0.5 * size(&r) && !fresh {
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
        let (r, along, sample) = self.residual(speed, &x, engine, &sample, 100);
        (size(&r) < 1.0).then_some(Point { speed, x, engine, along, sample, jacobian })
    }

    /// The Jacobian of the residual at `x`, by forward differences taken
    /// away from the tab's and the hand's stops, where they do nothing
    /// more.
    fn jacobian(&self, speed: f64, x: &[f64; N], engine: Engine, sample: &State, r: &[f64; N]) -> [[f64; N]; N] {
        let away = |v: f64, h: f64| if v > 0.9 { -h } else { h };
        let steps = [1e-4, 1e-4, away(x[TAB], 1e-4), away(x[ROLL], 1e-3), if engine == Engine::Speed { 0.2 } else { 1e-3 }];
        let mut jacobian = [[0.0; N]; N];
        for (col, h) in steps.into_iter().enumerate() {
            let mut moved = *x;
            moved[col] += h;
            let (rm, _, _) = self.residual(speed, &moved, engine, sample, 40);
            for row in 0..N {
                jacobian[row][col] = (rm[row] - r[row]) / h;
            }
        }
        jacobian
    }

    /// From `from`, a step at a time in `direction` (1 faster, -1
    /// slower), to the change of sign wanted: see `March`.
    fn march(&self, from: &Point, direction: f64) -> March {
        let mut previous = *from;
        let mut slope: Option<f64> = None;
        let mut growing = 0;
        for _ in 0..STEPS {
            // As far as the slope says the crossing is, and a little
            // further, within bounds.
            let guess = slope.filter(|k| *k != 0.0).map_or(MARCH.0, |k| 1.2 * (previous.along / k).abs() / previous.speed);
            let speed = previous.speed * (1.0 + direction * guess.clamp(MARCH.0, MARCH.1));
            let Some(p) = self.level_at(speed, &previous, 40) else { return March::None };
            let (slow, fast) = if direction > 0.0 { (previous, p) } else { (p, previous) };
            if slow.along > 0.0 && fast.along <= 0.0 {
                return March::Found(slow, fast);
            }
            // Slowing on the back side, or speeding up past the most a
            // decelerating aircraft gets back to: no level flight this way.
            let worse = p.along < previous.along && p.along < 0.0;
            growing = if worse { growing + 1 } else { 0 };
            if growing >= 2 {
                return if direction < 0.0 { March::BackSide } else { March::None };
            }
            slope = Some((p.along - previous.along) / (p.speed - previous.speed));
            previous = p;
        }
        March::None
    }

    /// The speed between `low` and `high` at which the acceleration along
    /// the path vanishes, by regula falsi (Illinois).
    fn refine(&self, (mut low, mut high): (Point, Point)) -> Option<Point> {
        let (mut fl, mut fh) = (low.along, high.along);
        let mut side = 0;
        for _ in 0..30 {
            let speed = (low.speed * fh - high.speed * fl) / (fh - fl);
            let guess = if speed - low.speed < high.speed - speed { &low } else { &high };
            let p = self.level_at(speed, guess, 40)?;
            if high.speed - low.speed < SPEED_TOLERANCE || p.along.abs() < 1e-4 {
                return Some(p);
            }
            if p.along > 0.0 {
                (low, fl) = (p, p.along);
                if side == 1 {
                    fh *= 0.5;
                }
                side = 1;
            } else {
                (high, fh) = (p, p.along);
                if side == -1 {
                    fl *= 0.5;
                }
                side = -1;
            }
        }
        None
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
