//! Air Combat in the page and the native program: where a round starts,
//! what the controls are in it, the display over the picture, and
//! `data-combat` for tests. The round itself is the crate `combat`.
//!
//! `data-combat` on the body, while a round is played, is JSON:
//!
//! ```json
//! {"score": 100, "total": 100, "left": 9, "wave": 1, "time": 12.3, "over": null,
//!  "fired": 40, "hits": 6, "taken": 0, "hurt": 0.0, "heals": false, "fired_at": 0,
//!  "chosen": 1, "firing": true, "fighting": true,
//!  "ready": true, "reticle": [0.01, -0.2],
//!  "targets": [{"kind": "Balloon", "up": false, "damage": 1.0,
//!               "distance": 850.0, "off": 12.5, "at": [0.1, 0.3],
//!               "nose": [2.1, 9.8]}], "aim": [0.2, -1.1]}
//! ```
//!
//! `taken` and `fired_at` count the hits on the aircraft and the shots at
//! it, `hurt` is 1 when it is lost, and `heals` whether that goes down now. `over` is null, "cleared" or "lost". `ready` is whether the ground the
//! round is placed on has come. `at` and `reticle` are places in the
//! picture, right and up, -1 to 1 at its edges; null where behind. `off`
//! is the angle from the middle of the view, degrees. `nose` and `aim` are
//! the angles to the right of the nose and up from it, degrees, of the
//! target and of where the rounds go.

use ::combat::{self as round, Combat, Flown, Happened, Kind, Over, Puff, Smoke, Target, field, radar, sight};
use glam::{DVec3, Vec3};
use input::Duty;
use render::combat::{Fight, Look, Sprite};
use render::ui::{Font, Frame};
use session::flight::{Beginning, Camera, Flight};
use sim::Earth;
use sim::armament::Guns;

use crate::App;
use crate::settings::Mode;

pub(crate) const INK: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
pub(crate) const DIM: [f32; 4] = [0.62, 0.71, 0.79, 1.0];
/// The target chosen, the sight in range of it, and points.
const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];
/// A hit, and an aircraft lost.
const RED: [f32; 4] = [1.0, 0.36, 0.25, 1.0];
/// On the radar: higher than the aircraft, and lower.
const HIGHER: [f32; 4] = [0.45, 0.80, 1.0, 1.0];
const LOWER: [f32; 4] = [0.98, 0.55, 0.30, 1.0];
/// Under every line and letter, for a light sky.
pub(crate) const SHADE: [f32; 4] = [0.01, 0.02, 0.03, 0.6];
const PANEL: [f32; 4] = [0.035, 0.055, 0.078, 0.8];

/// How far from the aircraft the radar's rim is, m.
const RADAR: f64 = 6000.0;

/// How long a target shot down is called out, and how long a hit shows
/// on the sight, s.
const CALLED: f64 = 2.4;
const HIT: f64 = 0.18;

/// How long a hit on the aircraft shows, s.
const STRUCK: f64 = 0.35;

/// How long the gleam takes along the bar of an aircraft that heals, s.
const GLEAMS: f64 = 1.5;

/// The aircraft's guns, if it has any.
fn guns(app: &App) -> Option<&Guns> {
    app.aircraft.guns()
}

/// Whether a round is played: the mode is Air Combat, the aircraft has
/// guns, and no tutorial runs.
pub(crate) fn plays(app: &App) -> bool {
    app.start.settings.mode == Mode::Combat && guns(app).is_some() && app.tutorial.is_none()
}

/// What the pilot is at: in a round, and off the ground or wrecked, the
/// guns' trigger is where the brakes are.
pub(crate) fn duty(app: &App) -> Duty {
    let fights = app.combat.is_some() && app.pause.is_none() && (!app.on_ground || app.flight.state.crashed);
    if fights { Duty::Combat } else { Duty::Flight }
}

/// Which commands the keys and the pad's buttons give: a round's while
/// one is played, on the ground too, and a wreck's, which has no other.
pub(crate) fn commanded(app: &App) -> Duty {
    if (app.combat.is_some() || wrecked(app)) && app.pause.is_none() { Duty::Combat } else { Duty::Flight }
}

/// Whether a flight without a round has ended in a crash.
pub(crate) fn wrecked(app: &App) -> bool {
    app.flight.state.crashed && app.combat.is_none() && app.tutorial.is_none()
}

/// The key, or the pad's button, or a tap, for `NewRound`.
pub(crate) fn again(app: &App) -> &'static str {
    match app.pads.pad.as_ref().map(|p| p.id.as_str()) {
        Some(input::touch::ID) => "TAP",
        Some(input::mouse::ID) | None => "ENTER",
        Some(_) => crate::restart_button(app).unwrap_or("ENTER"),
    }
}

/// Whether a round is under way, which only the pause menu's New round
/// ends before its result.
pub(crate) fn under_way(app: &App) -> bool {
    app.combat.as_ref().is_some_and(|c| c.over.is_none())
}

/// What the pilot is taught in the table of keys: a round's from its
/// start, its pauses included.
pub(crate) fn taught(app: &App) -> Duty {
    if plays(app) { Duty::Combat } else { Duty::Flight }
}

/// Where a round takes place: at the end of the runway chosen.
pub(crate) fn place(site: &session::airport::Site) -> field::Place {
    let threshold = site.on_centreline(-site.length / 2.0);
    field::Place { lat: threshold.lat, lon: threshold.lon, heading: site.heading }
}

/// The start of a round in the air, nothing solved yet.
pub(crate) fn start(app: &App, earth: &Earth) -> Beginning {
    if let Some(start) = crate::lesson::start(app, earth) {
        return start;
    }
    let start = field::start(&app.aircraft, earth, &place(&app.site));
    session::flight::begin_aloft(&app.aircraft, earth, start.at, start.heading, start.speed)
}

/// A new round, if one is played; with `fight` in the address, as it is
/// after so long a fight.
pub(crate) fn begin(app: &App, earth: &Earth, flight: &Flight) -> Option<Combat> {
    if !plays(app) {
        return None;
    }
    if let Some(round) = crate::lesson::begin(app, earth) {
        return Some(round);
    }
    let round = round::begin(&app.aircraft, earth, &place(&app.site));
    let round = Combat { chosen: round::next_target(&round.targets, None, &flight.state), ..round };
    Some(match app.start.fight {
        Some(seconds) => round::rehearse(round, &app.aircraft, earth, &flight.state, seconds),
        None => round,
    })
}

/// The highest that buildings stand over the ground round the aircraft, m,
/// and how far off they are asked about: choices. A line to an enemy, who
/// keeps higher, is over the city beyond.
const TALL: f64 = 330.0;
const NEAR: f64 = 600.0;

/// The lines from the aircraft, `height` m over the ground, to the enemies
/// that can see it, as far as a building can stand between.
pub(crate) fn looked_along(app: &App, height: f64) -> Vec<solids::Course> {
    let Some(c) = app.combat.as_ref().filter(|_| height < TALL) else { return Vec::new() };
    let from = app.flight.state.pos;
    let up = from.normalize();
    let line = |to: DVec3| {
        let way = to - from;
        let share = (NEAR / way.length().max(1.0)).min((TALL - height) / way.dot(up).max(1.0)).min(1.0);
        solids::Course::between(from, from + way * share)
    };
    c.enemies.iter().filter(|e| c.targets[e.target].up() && e.state.pos.distance(from) < combat::enemy::KEEPS).map(|e| line(e.state.pos)).collect()
}

/// The round after a frame in which the flight went from `before` to
/// `flight`, which a target flown into has wrecked; and where the sight
/// is. `utc`: the clouds' time, once they are drawn; `fight`: the guns fire whatever the pilot does;
/// `peace`: the enemies do not.
#[allow(clippy::too_many_arguments)]
pub(crate) fn frame(ac: &sim::Aircraft, earth: &Earth, combat: Option<Combat>, before: &Flight, flight: &mut Flight, utc: Option<f64>, fight: bool, peace: bool) -> (Option<Combat>, Option<Sight>) {
    let (Some(combat), Some(guns)) = (combat, ac.guns()) else { return (None, None) };
    // Counted by the clock: a wrecked aircraft's own has stopped.
    let steps = ((flight.utc - before.utc) / sim::DT).round().max(0.0) as usize;
    let combat = match steps {
        0 => combat,
        _ => {
            let (sky, sun) = if combat.enemies.is_empty() { (0.0, 0.0) } else { sky::day::sky_luminance(flight.utc, flight.state.pos) };
            let light = combat::look::Light { sky, sun, lit: flight.lights.exterior || flight.lights.landing };
            let combat = round::tick(Combat { peace, utc, light, ..combat }, ac, earth, Flown { before: &before.state, after: &flight.state }, flight.trigger || fight, steps);
            let (combat, state) = round::suffered(combat, ac, &flight.state);
            flight.state = state;
            combat
        }
    };
    flight.state.crashed |= combat.struck;
    let sight = (!flight.state.crashed).then(|| sight_at(ac, guns, earth, &combat, flight));
    (Some(combat), sight)
}

/// Where the sight is: over what the rounds would hit at the distance of
/// the target chosen, where that is in range, else at the guns' range.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sight {
    at: DVec3,
    /// The target chosen is in range, and the rounds would hit it.
    in_range: bool,
    on: bool,
}

fn sight_at(ac: &sim::Aircraft, guns: &Guns, earth: &Earth, combat: &Combat, flight: &Flight) -> Sight {
    let from = flight.state.pos;
    let target = combat.chosen.map(|i| &combat.targets[i]);
    let distance = target.map(|t| t.pos.distance(from)).filter(|&d| d <= guns.range);
    let at = match target.filter(|_| distance.is_some()) {
        Some(t) if t.vel != DVec3::ZERO => sight::lead(guns, earth, &flight.state, |time| t.after(time)).at,
        _ => sight::aim(guns, earth, &flight.state, distance.unwrap_or(guns.range)).at,
    };
    // On the target: the line to the sight, carried on past it, meets it.
    let on = distance.is_some() && target.is_some_and(|t| t.crossed(ac, from, from + (at - from) * 1.2).is_some());
    Sight { at, in_range: distance.is_some(), on }
}

/// Chooses the target nearest to the middle of the view, and the next one
/// outwards with each press that follows.
pub(crate) fn next(app: &mut App) {
    let state = app.flight.state;
    let (eye, gaze) = app.gaze.unwrap_or((state.pos, state.att * DVec3::X));
    let locked = app.flight.camera == Camera::Cockpit && app.flight.look.lock.is_some();
    app.combat = app.combat.take().map(|c| round::outward(c, eye, gaze, locked));
}

/// Whether the next camera is the cockpit's locked on the target: in a
/// round, after the cockpit's own.
pub(crate) fn locks_next(app: &App) -> bool {
    app.combat.is_some() && app.flight.camera == Camera::Cockpit && app.flight.look.lock.is_none()
}

/// Locks the cockpit's view on the target, from any camera, or lets it go:
/// the head then turns ahead.
pub(crate) fn toggle_lock(app: &mut App) {
    if app.combat.is_none() {
        return;
    }
    let cockpit = app.flight.camera == Camera::Cockpit;
    let look = app.flight.look;
    let look = match look.lock.filter(|_| cockpit) {
        Some(head) => session::look::Look { lock: Some(session::head::Head { leaves: !head.leaves, ..head }), ..look },
        None => look.locked(),
    };
    app.flight = Flight { camera: Camera::Cockpit, observer: None, look, ..app.flight };
}

/// `flight` with the pilot's head turned to the target chosen, after a
/// frame that `before` began, if the view is locked on it. Without a round
/// there is no such view.
pub(crate) fn watch(visual: &crate::scene::Visual, combat: Option<&Combat>, before: &Flight, flight: Flight) -> Flight {
    let lock = flight.look.lock.zip(combat).map(|(head, c)| {
        let target = c.chosen.map(|i| &c.targets[i]).filter(|t| t.up() && !head.leaves);
        let seen = target.map(|t| session::head::seen(&flight.state, crate::scene::pilot(visual), t.pos, t.vel));
        head.advance(seen, flight.utc - before.utc)
    });
    let lock = lock.filter(|head| !(head.leaves && head.ahead()));
    Flight { look: session::look::Look { lock, ..flight.look }, ..flight }
}

/// What a pointer can hit of the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    /// A target's box: it is chosen.
    Target(usize),
    /// The radar: the next target.
    Radar,
    /// The result: a new round.
    Result,
}

/// A pointer or a finger at (x, y), renderer pixels. Whether it was on
/// something of the display.
#[cfg_attr(any(stage, not(target_arch = "wasm32")), allow(dead_code))]
pub(crate) fn point(app: &mut App, x: f32, y: f32) -> bool {
    // The line that says how to fly again (`ending::draw`).
    if wrecked(app) && app.pause.is_none() && crate::ending::holds(app, x, y) {
        crate::obey(app, input::Command::NewRound);
        return true;
    }
    if app.pause.is_some() || app.combat.is_none() {
        return false;
    }
    let hit = app.combat_hits.borrow().iter().find(|([l, t, w, h], _)| x >= *l && x <= l + w && y >= *t && y <= t + h).map(|(_, hit)| *hit);
    match hit {
        Some(Hit::Target(i)) => {
            if let Some(c) = app.combat.as_mut() {
                c.chosen = Some(i);
            }
        }
        Some(Hit::Radar) => next(app),
        Some(Hit::Result) => crate::obey(app, input::Command::NewRound),
        None => return false,
    }
    true
}

/// A point of the world in the camera's axes: right, up, and ahead.
fn seen(view: &render::View, at: DVec3) -> Vec3 {
    let c = view.camera_rot.conjugate() * (at - view.camera_pos).as_vec3();
    Vec3::new(c.x, c.y, -c.z)
}

/// Where it is in the picture, right and up, 1 at its top and bottom
/// edges; None behind the camera.
pub(crate) fn projected(view: &render::View, at: DVec3) -> Option<[f32; 2]> {
    let c = seen(view, at);
    let f = 1.0 / (view.fov_y / 2.0).tan();
    (c.z > 0.1).then(|| [c.x / c.z * f, c.y / c.z * f])
}

/// What `data-combat` says: see the module.
pub(crate) fn shown(app: &App, view: &render::View) -> Option<String> {
    let c = app.combat.as_ref()?;
    let aspect = app.renderer.size().0 as f32 / app.renderer.size().1 as f32;
    let place = |at: DVec3| projected(view, at).map(|[x, y]| [(x / aspect * 1e3).round() / 1e3, (y * 1e3).round() / 1e3]);
    // As the pilot has it whichever way the view is turned.
    let state = &app.flight.state;
    let from_nose = |at: DVec3| {
        let (yaw, pitch) = session::head::angles(session::head::seen(state, crate::scene::pilot(&app.visual), at, state.vel).to);
        [yaw, pitch].map(|v| (v.to_degrees() * 1e2).round() / 1e2)
    };
    let round1 = |v: f64| (v * 10.0).round() / 10.0;
    let targets: Vec<_> = c
        .targets
        .iter()
        .map(|t| {
            serde_json::json!({
                "kind": format!("{:?}", t.kind),
                "up": t.up(),
                "gone": t.gone,
                "damage": (t.damage * 1e3).round() / 1e3,
                "distance": round1(t.pos.distance(app.flight.state.pos)),
                "off": round1(f64::from(seen(view, t.pos).angle_between(Vec3::Z)).to_degrees()),
                "at": place(t.pos),
                "nose": from_nose(t.pos),
            })
        })
        .collect();
    let over = c.over.map(|o| if matches!(o, Over::Cleared { .. }) { "cleared" } else { "lost" });
    Some(
        serde_json::json!({
            "score": c.score,
            "total": c.total(),
            "left": c.left(),
            "wave": c.wave + 1,
            "time": (c.time() * 1e3).round() / 1e3,
            "over": over,
            "fired": c.fired,
            "hits": c.hits,
            "taken": c.taken,
            "hurt": (c.hurt * 1e3).round() / 1e3,
            "heals": c.health.heals(),
            "fired_at": c.fired_at,
            "chosen": c.chosen,
            "firing": c.firing(),
            "fighting": duty(app) == Duty::Combat,
            "ready": app.placing.is_none(),
            "reticle": app.sight.and_then(|s| place(s.at)),
            "aim": app.sight.map(|s| from_nose(s.at)),
            "targets": targets,
        })
        .to_string(),
    )
}

/// The brush: the frame, the text's size and the font's pixel.
struct Brush<'a> {
    frame: &'a mut Frame,
    ts: f32,
    u: f32,
}

impl Brush<'_> {
    fn text(&mut self, x: f32, y: f32, size: f32, text: &str, color: [f32; 4]) {
        let off = size / 8.0;
        self.frame.text(x + off, y + off, size, text, SHADE);
        self.frame.text(x, y, size, text, color);
    }

    fn middle(&mut self, x: f32, y: f32, size: f32, text: &str, color: [f32; 4]) {
        self.text(x - Font::DepartureMono.width(text, size) / 2.0, y, size, text, color);
    }

    /// Lines, a dark edge under all of them.
    fn lines(&mut self, lines: &[[[f32; 2]; 2]], width: f32, color: [f32; 4]) {
        for (w, c) in [(width + 2.0 * self.u, SHADE), (width, color)] {
            for &[a, b] in lines {
                self.frame.smooth_line(a, b, w, c);
            }
        }
    }

    fn circle(&mut self, [x, y]: [f32; 2], r: f32, width: f32, color: [f32; 4]) {
        let at = |i: usize| {
            let (s, c) = (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
            [x + r * c, y + r * s]
        };
        let lines: Vec<_> = (0..32).map(|i| [at(i), at(i + 1)]).collect();
        self.lines(&lines, width, color);
    }

    fn disc(&mut self, [x, y]: [f32; 2], r: f32, color: [f32; 4]) {
        let corners: Vec<_> = (0..32)
            .map(|i| {
                let (s, c) = (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
                [x + r * c, y + r * s]
            })
            .collect();
        self.frame.polygon(&corners, color);
    }
}

/// A distance as the pilot reads it: nautical miles, and feet close to.
fn distance(m: f64) -> String {
    let nm = m / 1852.0;
    if nm >= 1.0 { format!("{nm:.1} NM") } else { format!("{:.0} FT", (m / 0.3048 / 50.0).round() * 50.0) }
}

fn minutes(s: f64) -> String {
    let tenths = (s * 10.0) as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// Half a target's width and height in the picture, renderer pixels, `f`
/// of them to a slope of one: its ellipsoid's.
fn extent(app: &App, view: &render::View, t: &Target, depth: f32, f: f32) -> [f32; 2] {
    let half = t.kind.half(&app.aircraft).as_vec3();
    let att = view.camera_rot.conjugate() * t.att.as_quat();
    let axes = [att * Vec3::X * half.x, att * Vec3::Y * half.y, att * Vec3::Z * half.z];
    let along = |pick: fn(&Vec3) -> f32| axes.iter().map(|a| pick(a).powi(2)).sum::<f32>().sqrt();
    [along(|v| v.x) / depth * f, along(|v| v.y) / depth * f]
}

/// The display over the flight, in every view: a box on each target, an
/// arrow to the one chosen where it is out of the picture, the sight, the
/// radar, the score, and what has just happened. Nothing while paused.
pub(crate) fn draw(app: &App, view: &render::View, frame: &mut Frame) {
    app.combat_hits.borrow_mut().clear();
    let Some(c) = app.combat.as_ref().filter(|_| app.pause.is_none()) else { return };
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    let ts = frame.text_size;
    let u = ts / 8.0;
    let mut b = Brush { frame, ts, u };
    // A crash has the picture to itself, but for the round's result.
    let lesson = crate::lesson::runs(app);
    if let Some(over) = c.over.filter(|_| crate::ending::shown(app).is_some()) {
        if lesson {
            return;
        }
        return result(app, &mut b, c, over);
    }
    let now = c.time();
    let f = h / 2.0 / (view.fov_y / 2.0).tan();
    let middle = [w / 2.0, h / 2.0];
    let on_screen = |v: Vec3| [middle[0] + v.x / v.z * f, middle[1] - v.y / v.z * f];

    let area = edges(app, b.frame);

    // The targets, the one chosen last, over the others.
    let order = (0..c.targets.len()).filter(|&i| c.chosen != Some(i)).chain(c.chosen);
    for i in order.filter(|&i| c.targets[i].up()) {
        target(app, &mut b, view, c, i, area, (f, middle, &on_screen));
    }
    names(app, &mut b, view, c, (f, middle, &on_screen));

    // The sight: a ring with a point where the rounds go. Out of range of
    // the target chosen it is a small cross, at the end of their reach.
    let hit = c.events.iter().any(|e| matches!(e.what, Happened::Hit | Happened::Down { .. }) && now - e.time < HIT);
    if let Some(sight) = app.sight {
        let v = seen(view, sight.at);
        if v.z > 0.1 {
            let [x, y] = on_screen(v);
            let r = 11.0 * u;
            if sight.in_range {
                let color = if hit { RED } else if sight.on { GOLD } else { INK };
                b.circle([x, y], r, 1.5 * u, color);
                b.disc([x, y], 1.5 * u, color);
            } else {
                b.lines(&[[[x - 5.0 * u, y], [x + 5.0 * u, y]], [[x, y - 5.0 * u], [x, y + 5.0 * u]]], u, DIM);
            }
            if hit {
                let tick = |sx: f32, sy: f32| [[x + sx * 0.8 * r, y + sy * 0.8 * r], [x + sx * 1.35 * r, y + sy * 1.35 * r]];
                b.lines(&[tick(1.0, 1.0), tick(-1.0, 1.0), tick(1.0, -1.0), tick(-1.0, -1.0)], 1.5 * u, RED);
            }
        }
    }

    let struck = c.events.iter().filter(|e| matches!(e.what, Happened::Struck)).map(|e| 1.0 - (now - e.time) / STRUCK).fold(0.0, f64::max) as f32;
    // A hit on the aircraft reddens the picture's edges.
    for n in 0..8 {
        let (deep, off) = (9.0 * u, 9.0 * u * n as f32);
        let color = [RED[0], RED[1], RED[2], 0.5 * struck * (1.0 - n as f32 / 8.0).powi(2)];
        if struck > 0.0 {
            b.frame.rect(0.0, off, w, deep, color);
            b.frame.rect(0.0, h - off - deep, w, deep, color);
            b.frame.rect(off, 0.0, deep, h, color);
            b.frame.rect(w - off - deep, 0.0, deep, h, color);
        }
    }
    let (rows, size, [left, mut y, ..]) = score(app, b.frame, c);
    for (label, value, color) in &rows {
        b.text(left, y, ts, label, DIM);
        b.text(left, y + ts + 3.0 * u, size, value, *color);
        if value.is_empty() {
            health(&mut b, c, app.flight.state.damage.is_whole(), [left, y + ts + 3.0 * u], [6.5 * size, size], struck);
        }
        y += ts + size + 11.0 * u;
    }
    if let Some(place) = radar_box(app, b.frame) {
        round_about(app, &mut b, c, place);
    }

    // What was shot down, and for how much.
    let called: Vec<_> = c.events.iter().rev().filter_map(|e| if let Happened::Down { points, times } = e.what { Some(((points, times), now - e.time)) } else { None }).filter(|&(_, age)| age < CALLED).take(3).collect();
    let over = c.over.is_some() || lesson;
    let come = c.events.iter().rev().find_map(|e| if let Happened::Wave { number } = e.what { Some((number, now - e.time)) } else { None });
    if let Some((number, age)) = come.filter(|&(_, age)| age < CALLED && !over) {
        let fade = ((CALLED - age) / 0.5).clamp(0.0, 1.0) as f32;
        let text = format!("WAVE {number}");
        b.frame.text(w / 2.0 - Font::DepartureMono.width(&text, 3.0 * ts) / 2.0, h * 0.2 - 4.0 * ts, 3.0 * ts, &text, [INK[0], INK[1], INK[2], INK[3] * fade]);
    }
    for (n, ((points, times), age)) in called.into_iter().enumerate().filter(|_| !over) {
        let fade = ((CALLED - age) / 0.5).clamp(0.0, 1.0) as f32;
        let name = [Kind::Balloon, Kind::Zeppelin, Kind::Enemy].into_iter().find(|k| k.points() * times == points).map_or("", Kind::name);
        let down = if times > 1 { format!("{name} DOWN  X{times}") } else { format!("{name} DOWN") };
        let faint = |c: [f32; 4]| [c[0], c[1], c[2], c[3] * fade];
        let y = h * 0.2 + n as f32 * 34.0 * u;
        b.frame.text(w / 2.0 - Font::DepartureMono.width(&format!("+{points}"), 2.0 * ts) / 2.0, y, 2.0 * ts, &format!("+{points}"), faint(GOLD));
        b.frame.text(w / 2.0 - Font::DepartureMono.width(&down, ts) / 2.0, y + 2.0 * ts + 4.0 * u, ts, &down, faint(INK));
    }
    if let Some(over) = c.over.filter(|_| !lesson) {
        result(app, &mut b, c, over);
    }
}

/// Where the display's edges are, [left, top, right, bottom]: clear of the
/// touch controls, and of a lesson's panel between them.
fn edges(app: &App, frame: &Frame) -> [f32; 4] {
    let (w, h, u) = (frame.size.0 as f32, frame.size.1 as f32, frame.text_size / 8.0);
    match crate::touch::layout(app) {
        Some(layout) => {
            let (r, k) = (layout.panel(), w / layout.width as f32);
            [r.left as f32 * k + 4.0 * u, (r.top as f32 * k + 8.0 * u).max(crate::lesson::below(app, frame)), r.right as f32 * k - 4.0 * u, r.bottom as f32 * k]
        }
        None => [24.0 * u, 20.0 * u, w - 24.0 * u, h - 100.0 * u],
    }
}

/// Whether the display has little room between its edges.
fn narrow(app: &App, frame: &Frame) -> bool {
    let [left, _, right, _] = edges(app, frame);
    right - beside_actions(app, frame, left) < 300.0 * frame.text_size / 8.0
}

/// The left edge, beside the Aircraft Actions list while that has its place
/// (`Frame::actions`).
fn beside_actions(app: &App, frame: &Frame, left: f32) -> f32 {
    let list = 384.0 * (frame.size.1 as f32 / 800.0).clamp(0.65, 1.5);
    if app.flight.actions.open && crate::touch::layout(app).is_none() { left + list } else { left }
}

/// Score, targets and time, always there: each label, value and colour, the
/// size of the values, and their place as [left, top, width, height].
#[allow(clippy::type_complexity)]
fn score(app: &App, frame: &Frame, c: &Combat) -> (Vec<(&'static str, String, [f32; 4])>, f32, [f32; 4]) {
    let (ts, u) = (frame.text_size, frame.text_size / 8.0);
    let mut rows = vec![("SCORE", c.total().to_string(), INK), ("TARGETS", format!("{} / {}", c.left(), c.targets.len()), INK), ("TIME", minutes(ended(c)), INK)];
    if crate::lesson::runs(app) {
        rows.clear();
    }
    if c.waves() > 1 {
        rows.insert(rows.len().min(1), ("WAVE", format!("{} / {}", c.wave + 1, c.waves()), INK));
    }
    if !c.peace && !c.enemies.is_empty() {
        rows.push(("HEALTH", String::new(), INK));
    }
    let size = if narrow(app, frame) { ts } else { 2.0 * ts };
    let [left, top, ..] = edges(app, frame);
    let font = Font::DepartureMono;
    let wide = rows.iter().map(|(label, value, _)| font.width(label, ts).max(if value.is_empty() { 6.5 * size } else { font.width(value, size) })).fold(0.0, f32::max);
    let tall = rows.len() as f32 * (ts + size + 11.0 * u);
    (rows, size, [beside_actions(app, frame, left), top, wide, tall])
}

/// Where the radar is, [left, top, width, height]. Between the touch controls
/// the words for the wait have its place, and nothing flies meanwhile.
fn radar_box(app: &App, frame: &Frame) -> Option<[f32; 4]> {
    if app.waited && crate::touch::layout(app).is_some() {
        return None;
    }
    let [_, top, right, _] = edges(app, frame);
    let wide = if narrow(app, frame) { 72.0 } else { 116.0 } * frame.text_size / 8.0;
    Some([right - wide, top, wide, wide])
}

#[cfg(not(stage))]
fn meet(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// Where a warning of letters `size` tall goes: its lines, each with its left
/// edge and top. It is in the middle, `top` down the picture. In Air Combat
/// it goes below the score and HEALTH if it would lie on them, and it has
/// two lines or more beside the radar if it would lie on that. So has one
/// that is wider than the picture.
#[cfg(not(stage))]
pub(crate) fn warning(app: &App, frame: &Frame, words: &str, size: f32, top: f32) -> Vec<(String, f32, f32)> {
    let (w, u, font) = (frame.size.0 as f32, frame.text_size / 8.0, Font::DepartureMono);
    let words = &*lang::say(words);
    let within = |left: f32, right: f32, top: f32| -> Vec<(String, f32, f32)> {
        let lines = broken(words, size, right - left).into_iter().enumerate();
        lines.map(|(i, line)| { let x = (left + right - font.width_said(&line, size)) / 2.0; (line, x, top + i as f32 * (size + 6.0 * u)) }).collect()
    };
    let whole = |top: f32| within(0.0, w, top);
    let wide = font.width_said(words, size).min(w);
    let tall = broken(words, size, w).len() as f32 * (size + 6.0 * u);
    let place = |top: f32| [(w - wide) / 2.0, top, wide, tall];
    let Some(c) = app.combat.as_ref() else { return whole(top) };
    let (_, _, rows) = score(app, frame, c);
    let top = if meet(place(top), rows) { rows[1] + rows[3] } else { top };
    let Some(radar) = radar_box(app, frame).filter(|r| meet(place(top), *r)) else { return whole(top) };
    // In the room to the left of the radar, below the rows there.
    let (left, right) = (rows[0], radar[0] - 6.0 * u);
    within(left, right, top.max(rows[1] + rows[3]))
}

/// `words`, in the player's language, in lines of letters `size` tall, `room`
/// wide at most.
pub(crate) fn broken(words: &str, size: f32, room: f32) -> Vec<String> {
    words.split(' ').fold(Vec::new(), |mut lines: Vec<String>, word| {
        match lines.last_mut() {
            Some(line) if Font::DepartureMono.width_said(&format!("{line} {word}"), size) <= room => *line = format!("{line} {word}"),
            _ => lines.push(word.to_string()),
        }
        lines
    })
}

/// The places of a warning's lines, the score and the radar, for the tests.
#[cfg(all(not(target_arch = "wasm32"), not(stage)))]
pub(crate) fn warning_places(app: &App, frame: &Frame, words: &str) -> Option<(Vec<[f32; 4]>, [f32; 4], [f32; 4])> {
    let size = 2.0 * frame.text_size;
    let lines = warning(app, frame, words, size, crate::pause::warning_top(app, frame));
    let lines = lines.into_iter().map(|(line, x, y)| [x, y, Font::DepartureMono.width_said(&line, size), size]).collect();
    Some((lines, score(app, frame, app.combat.as_ref()?).2, radar_box(app, frame)?))
}

/// How much more the aircraft can take, as a bar: red when that is little
/// or it is hit, and gold, with a gleam that runs along it, as it heals.
fn health(b: &mut Brush, c: &Combat, whole: bool, [x, y]: [f32; 2], [w, h]: [f32; 2], struck: f32) {
    let left = (1.0 - c.hurt).clamp(0.0, 1.0) as f32;
    let heals = c.health.heals() && !whole && c.over.is_none();
    let color = if struck > 0.0 || left <= 0.3 { RED } else if heals { GOLD } else { INK };
    let edge = 1.5 * b.u;
    b.frame.rect(x, y, w, h, SHADE);
    b.frame.rect(x + edge, y + edge, (w - 2.0 * edge) * left, h - 2.0 * edge, color);
    if heals {
        let at = (c.time() / GLEAMS).fract() as f32 * (w - 2.0 * edge);
        b.frame.rect(x + edge + at, y + edge, (8.0 * b.u).min(w - 2.0 * edge - at), h - 2.0 * edge, [1.0, 1.0, 1.0, 0.45]);
    }
}

/// The time shown: the round's, and once it is over, when it ended.
fn ended(c: &Combat) -> f64 {
    match c.over {
        Some(Over::Cleared { time, .. } | Over::Lost { time }) => time,
        None => c.time(),
    }
}

type Screen<'a> = (f32, [f32; 2], &'a dyn Fn(Vec3) -> [f32; 2]);

fn target(app: &App, b: &mut Brush, view: &render::View, c: &Combat, i: usize, area: [f32; 4], (f, middle, on_screen): Screen) {
    let u = b.u;
    let t = &c.targets[i];
    let chosen = c.chosen == Some(i);
    let far = distance(t.pos.distance(app.flight.state.pos));
    let v = seen(view, t.pos);
    let at = (v.z > 0.1).then(|| on_screen(v));
    let (w, h) = (2.0 * middle[0], 2.0 * middle[1]);
    if let Some([x, y]) = at.filter(|&[x, y]| x > 0.0 && x < w && y > 0.0 && y < h) {
        let [ex, ey] = extent(app, view, t, v.z, f);
        let (ex, ey) = (ex.max(7.0 * u) + 3.0 * u, ey.max(7.0 * u) + 3.0 * u);
        let (l, r, top, foot) = (x - ex, x + ex, y - ey, y + ey);
        let color = if chosen { GOLD } else { INK };
        let edges = if chosen {
            // Whole, and heavier.
            vec![[[l, top], [r, top]], [[r, top], [r, foot]], [[r, foot], [l, foot]], [[l, foot], [l, top]]]
        } else {
            let k = (0.4 * ex.min(ey)).min(8.0 * u);
            [(l, top, 1.0, 1.0), (r, top, -1.0, 1.0), (r, foot, -1.0, -1.0), (l, foot, 1.0, -1.0)]
                .into_iter()
                .flat_map(|(cx, cy, sx, sy)| [[[cx, cy], [cx + sx * k, cy]], [[cx, cy], [cx, cy + sy * k]]])
                .collect()
        };
        b.lines(&edges, if chosen { 1.5 * u } else { u }, color);
        // What is left of what it can take, once it is hit.
        if t.damage > 0.0 {
            let (width, y) = (2.0 * ex.max(12.0 * u), foot + b.ts + 8.0 * u);
            b.frame.rect(x - width / 2.0, y, width, 3.0 * u, SHADE);
            b.frame.rect(x - width / 2.0, y, width * (1.0 - t.damage as f32), 3.0 * u, RED);
        }
        app.combat_hits.borrow_mut().push(([l - 6.0 * u, top - 14.0 * u, 2.0 * ex + 12.0 * u, 2.0 * ey + 28.0 * u], Hit::Target(i)));
        return;
    }
    if !chosen {
        return;
    }
    // An arrow on a ring about the middle, the way to turn.
    let way = Vec3::new(v.x, -v.y, 0.0).normalize_or(Vec3::NEG_Y);
    let r = 0.36 * (area[2] - area[0]).min(h);
    let [x, y] = [middle[0] + way.x * r, middle[1] + way.y * r];
    let across = [-way.y, way.x];
    let corner = |along: f32, side: f32| [x + way.x * along * u + across[0] * side * u, y + way.y * along * u + across[1] * side * u];
    b.frame.polygon(&[corner(17.0, 0.0), corner(-7.0, 12.0), corner(-7.0, -12.0)], SHADE);
    b.frame.polygon(&[corner(14.0, 0.0), corner(-5.0, 9.0), corner(-5.0, -9.0)], GOLD);
    // Behind the arrow, by half the text's own width or height: what it
    // is, and how far.
    let name = t.kind.name();
    let wide = Font::DepartureMono.width(&far, b.ts).max(Font::DepartureMono.width(name, b.ts));
    let tall = 2.0 * b.ts + 3.0 * u;
    let clear = (way.x.abs() * wide + way.y.abs() * tall) / 2.0;
    let [x, y] = corner(-13.0 - clear / u, 0.0);
    b.middle(x, y - tall / 2.0, b.ts, name, GOLD);
    b.middle(x, y + tall / 2.0 - b.ts, b.ts, &far, GOLD);
}

/// The name over each target's box and the distance under it: the one
/// chosen's, then the nearest's, and no more where they would lie over
/// those.
fn names(app: &App, b: &mut Brush, view: &render::View, c: &Combat, (f, _, on_screen): Screen) {
    let u = b.u;
    let from = app.flight.state.pos;
    let mut up: Vec<usize> = (0..c.targets.len()).filter(|&i| c.targets[i].up()).collect();
    let key = |i: usize| if c.chosen == Some(i) { -1.0 } else { c.targets[i].pos.distance(from) };
    up.sort_by(|&i, &j| key(i).total_cmp(&key(j)));
    let mut taken: Vec<[f32; 4]> = Vec::new();
    for i in up {
        let t = &c.targets[i];
        let v = seen(view, t.pos);
        if v.z <= 0.1 {
            continue;
        }
        let [x, y] = on_screen(v);
        let [ex, ey] = extent(app, view, t, v.z, f);
        let (name, far) = (t.kind.name(), distance(t.pos.distance(from)));
        let wide = Font::DepartureMono.width(name, b.ts).max(Font::DepartureMono.width(&far, b.ts)).max(2.0 * ex.max(7.0 * u) + 6.0 * u) / 2.0 + 3.0 * u;
        let (top, foot) = (y - ey.max(7.0 * u) - 7.0 * u - b.ts, y + ey.max(7.0 * u) + 7.0 * u);
        let place = [x - wide, top - 2.0 * u, x + wide, foot + b.ts + 2.0 * u];
        if taken.iter().any(|t| t[0] < place[2] && place[0] < t[2] && t[1] < place[3] && place[1] < t[3]) {
            continue;
        }
        taken.push(place);
        let color = if c.chosen == Some(i) { GOLD } else { INK };
        b.middle(x, top, b.ts, name, color);
        b.middle(x, foot, b.ts, &far, color);
    }
}

/// The targets round the aircraft, from above, the way it points up. An
/// enemy is a dart with a line ahead of it, the way it goes; chevrons over
/// or under it, and its colour, say that it is higher or lower.
fn round_about(app: &App, b: &mut Brush, c: &Combat, [left, top, wide, _]: [f32; 4]) {
    let u = b.u;
    let r = wide / 2.0;
    let at = [left + r, top + r];
    b.disc(at, r, [0.02, 0.04, 0.07, 0.6]);
    b.circle(at, r, u, DIM);
    b.circle(at, r / 2.0, 0.5 * u, [DIM[0], DIM[1], DIM[2], 0.4]);
    let state = &app.flight.state;
    // The one chosen last, over the others, and the enemies over the rest.
    let mut up: Vec<usize> = (0..c.targets.len()).filter(|&i| c.targets[i].up()).collect();
    up.sort_by_key(|&i| (c.chosen == Some(i), c.targets[i].kind == Kind::Enemy));
    for i in up {
        let t = &c.targets[i];
        let blip = radar::blip(state.pos, state.att, t.pos, t.vel);
        let [ahead, across] = blip.at;
        let flat = ahead.hypot(across).max(1.0);
        let share = (flat / RADAR).min(0.94) * f64::from(r) / flat;
        let [x, y] = [at[0] + (across * share) as f32, at[1] - (ahead * share) as f32];
        let chosen = c.chosen == Some(i);
        let n = if t.kind == Kind::Enemy { radar::chevrons(blip.above) } else { 0 };
        let color = match n {
            _ if t.kind != Kind::Enemy => if chosen { GOLD } else { DIM },
            1.. => HIGHER,
            0 => INK,
            _ => LOWER,
        };
        let size = match t.kind {
            Kind::Enemy => 6.0,
            Kind::Zeppelin => 3.5,
            Kind::Balloon => 2.0,
        } * u;
        if chosen {
            b.circle([x, y], size + 3.0 * u, u, GOLD);
        }
        if t.kind == Kind::Enemy {
            let [up, side] = blip.way.map(|v| v as f32 * u);
            let corner = |along: f32, over: f32| [x + side * along + up * over, y - up * along + side * over];
            b.lines(&[[corner(6.0, 0.0), corner(15.0, 0.0)]], 1.5 * u, color);
            // A dart, its tail notched: two halves, each without a hollow.
            for (grown, color) in [(1.5, SHADE), (0.0, color)] {
                for side in [-1.0, 1.0] {
                    b.frame.polygon(&[corner(7.0 + grown, 0.0), corner(-5.0 - grown, side * (4.5 + grown)), corner(-2.5 - grown, 0.0)], color);
                }
            }
        } else {
            b.frame.rect(x - size, y - size, 2.0 * size, 2.0 * size, color);
        }
        // Over it where it is higher, under it where lower.
        let way = -n.signum() as f32 * u;
        let off = size / u + if chosen { 7.0 } else { 4.0 };
        for k in 0..n.abs() {
            let tip = y + way * (off + 3.0 + 3.5 * k as f32);
            let foot = tip - way * 3.0;
            b.lines(&[[[x - 3.5 * u, foot], [x, tip]], [[x, tip], [x + 3.5 * u, foot]]], 1.2 * u, color);
        }
    }
    // The aircraft itself, an aeroplane from above, over all of them.
    let line = |x0: f32, y0: f32, x1: f32, y1: f32| [[at[0] + x0 * u, at[1] + y0 * u], [at[0] + x1 * u, at[1] + y1 * u]];
    b.lines(&[line(0.0, -5.0, 0.0, 5.0), line(-5.0, -1.0, 5.0, -1.0), line(-2.0, 4.5, 2.0, 4.5)], 1.2 * u, INK);
    app.combat_hits.borrow_mut().push(([at[0] - r, at[1] - r, 2.0 * r, 2.0 * r], Hit::Radar));
}

/// Where the radar was drawn last, renderer pixels as [left, top, width,
/// height]: for the tests.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn radar_place(app: &App) -> Option<[f32; 4]> {
    app.combat_hits.borrow().iter().find(|(_, hit)| matches!(hit, Hit::Radar)).map(|(at, _)| *at)
}

/// How the round ended, and how to play another.
fn result(app: &App, b: &mut Brush, c: &Combat, over: Over) {
    let (u, ts) = (b.u, b.ts);
    let (w, h) = (b.frame.size.0 as f32, b.frame.size.1 as f32);
    let (title, color, time, bonus) = match over {
        Over::Cleared { time, bonus } => ("SKY CLEAR", GOLD, time, Some(bonus)),
        Over::Lost { time } => ("AIRCRAFT LOST", RED, time, None),
    };
    let mut rows = vec![("TARGETS", format!("{}", c.score)), ("TIME", minutes(time))];
    rows.extend(bonus.map(|bonus| ("TIME BONUS", format!("+{bonus}"))));
    let width = 230.0 * u;
    // Under the cause of a crash, which says how the round ended.
    let ends = crate::ending::shown(app).is_some();
    let head = if ends { 14.0 * u } else { 44.0 * u };
    let height = head + (18.0 + 16.0 * (rows.len() + 1) as f32 + 26.0) * u;
    let (left, top) = ((w - width) / 2.0, if ends { crate::ending::under(b.frame.size, ts) } else { h * 0.16 });
    b.frame.rect(left, top, width, height, PANEL);
    b.frame.rect(left, top, width, 2.0 * u, color);
    if !ends {
        b.middle(w / 2.0, top + 14.0 * u, 2.0 * ts, title, color);
    }
    let mut y = top + head;
    let font = Font::DepartureMono;
    let edge = 20.0 * u;
    for (label, value) in &rows {
        b.frame.text(left + edge, y, ts, label, DIM);
        b.frame.text(left + width - edge - font.width(value, ts), y, ts, value, INK);
        y += 16.0 * u;
    }
    b.frame.rect(left + edge, y - 3.0 * u, width - 2.0 * edge, u, DIM);
    let total = c.total().to_string();
    y += 5.0 * u;
    b.frame.text(left + edge, y + 4.0 * u, ts, "SCORE", INK);
    b.frame.text(left + width - edge - font.width(&total, 2.0 * ts), y, 2.0 * ts, &total, GOLD);
    y += 28.0 * u;
    let key = again(app);
    let (cap, says) = (font.width(key, ts) + 8.0 * u, font.width("NEW ROUND", ts));
    let x = (w - cap - 8.0 * u - says) / 2.0;
    b.frame.rect(x, y - 3.0 * u, cap, ts + 6.0 * u, GOLD);
    b.frame.text(x + 4.0 * u, y, ts, key, [0.043, 0.067, 0.094, 1.0]);
    b.frame.text(x + cap + 8.0 * u, y, ts, "NEW ROUND", INK);
    app.combat_hits.borrow_mut().push(([left, top, width, height], Hit::Result));
}

/// How long a tracer's streak is, s of its flight past the camera: a
/// thirtieth, a film's exposure, for its speed to be seen.
const STREAK: f64 = 1.0 / 30.0;

/// How long a gun's flash lasts, s.
const MUZZLE: f64 = 0.022;

/// The radius of the flash of the Corsair's 20 mm cannon, m, and the energy
/// that one of its rounds leaves with, J.
const FLASH: (f64, f64) = (0.55, 45.5e3);

/// The radius of a gun's flash, m. A blast keeps its shape, and its size goes
/// with the cube root of its energy (Hopkinson).
fn flash(guns: &sim::armament::Guns) -> f64 {
    FLASH.0 * (guns.energy() / FLASH.1).cbrt()
}

/// What is heard of the round where the camera is.
pub(crate) fn heard(ac: &sim::Aircraft, earth: &Earth, combat: Option<&Combat>, flight: &Flight, camera: DVec3, speed_of_sound: f64) -> sound::Blasts {
    let who = round::Listener { at: camera, moves: moves(flight), speed_of_sound };
    combat.map_or(sound::Blasts::default(), |c| round::heard(c, ac, earth, &flight.state, &who))
}

/// How fast the camera moves over the earth: the ground observer stands
/// still, the others ride with the aircraft.
fn moves(flight: &Flight) -> DVec3 {
    if flight.camera == Camera::Observer { DVec3::ZERO } else { flight.state.vel }
}

/// The aircraft of the nearest enemy, as it sounds where the camera is, and
/// how much of it is heard (`round::passing`).
pub(crate) fn passing(ac: &sim::Aircraft, earth: &Earth, combat: Option<&Combat>, flight: &Flight, camera: DVec3) -> Option<(sound::Inputs, f64)> {
    let (state, level) = round::passing(combat?, camera)?;
    let own = session::sound::inputs(ac, earth, state, camera, false);
    let listener_velocity = (state.att.conjugate() * (moves(flight) - state.vel)).to_array();
    Some((sound::Inputs { listener_velocity, ..own }, level))
}

const LIGHT: Sprite = Sprite { look: Look::Streak, from: DVec3::ZERO, to: DVec3::ZERO, radius: 0.0, glow: Vec3::ZERO, smoke: 0.0, cover: 1.0, number: 0.0, age: 0.0 };

/// Tells a sprite made at a time and a place from the others.
fn number(born: f64, at: DVec3) -> f32 {
    (noise::xxh32(noise::COMBAT_LOOK.key().0, &[(born * 1e3) as u32, (at.x * 10.0) as i64 as u32, (at.y * 10.0) as i64 as u32]) % 1000) as f32 / 100.0
}

/// How far off a wreck on the ground is drawn, m.
const WRECKS: f64 = 3000.0;

/// What the renderer draws of the round, seen from the aircraft.
pub(crate) fn picture(app: &App) -> Option<Fight> {
    use render::combat::{Kind as Shape, Target as Drawn};
    guns(app)?;
    let c = app.combat.as_ref()?;
    let muzzles: Vec<(DVec3, f64)> = app.aircraft.batteries().flat_map(|guns| guns.muzzles.iter().map(|&m| (m, flash(guns)))).collect();
    let now = c.time();
    let state = &app.flight.state;
    // A balloon folds in five seconds; a zeppelin's skin burns away in
    // twelve.
    let gone = |t: &Target| t.down.map_or(0.0, |down| ((now - down) / if t.kind == Kind::Balloon { 5.0 } else { 12.0 }).clamp(0.0, 1.0));
    let targets = c.targets.iter().enumerate().filter(|(_, t)| !t.gone).filter_map(|(i, t)| {
        let kind = match t.kind {
            Kind::Balloon => Shape::Balloon,
            Kind::Zeppelin => Shape::Zeppelin,
            Kind::Enemy => return None,
        };
        Some(Drawn { kind, pos: t.pos, rot: t.att.as_quat(), damage: t.damage as f32, gone: gone(t) as f32, number: i as u32 })
    });
    let (flyers, discs): (Vec<_>, Vec<_>) = c.enemies.iter().filter(|e| !e.state.crashed || e.state.pos.distance(state.pos) < WRECKS).map(|e| crate::scene::another(&app.visual, &app.aircraft, &e.state, &e.controls)).unzip();
    let tracers = c.shots.iter().filter(|s| s.tracer).map(|s| {
        // No longer than its way from the gun.
        let flown = (f64::from(s.age) * sim::DT).min(STREAK);
        Sprite { from: s.pos - (s.vel - state.vel) * flown, to: s.pos, radius: 0.12, glow: Vec3::new(9.0, 3.2, 0.7), ..LIGHT }
    });
    let own = c.guns.iter().map(|gun| (state, gun)).zip(&muzzles);
    let theirs = c.enemies.iter().filter(|e| !e.state.crashed).flat_map(|e| e.guns.iter().map(move |gun| (&e.state, gun)).zip(&muzzles));
    let flashes = own.chain(theirs).filter_map(|((state, gun), &(muzzle, radius))| {
        let since = gun.since(now)?;
        let at = state.pos + state.att * (muzzle + DVec3::X * (0.64 * radius));
        (0.0..MUZZLE).contains(&since).then(|| Sprite { look: Look::Flash, from: at, to: at, radius: radius as f32, glow: Vec3::new(5.0, 3.0, 1.1), number: number(gun.last, muzzle), age: (since / MUZZLE) as f32 * 0.6, ..LIGHT })
    });
    let discs = discs.into_iter().flatten().map(|(hub, axis, tip)| Sprite { look: Look::Disc, from: hub, to: hub + axis, radius: tip, smoke: 0.05, cover: 0.35, ..LIGHT });
    Some(Fight { targets: targets.collect(), flyers, sprites: discs.chain(tracers).chain(flashes).chain(puffs(&c.puffs, now)).collect() })
}

/// Smoke and fire as they are drawn at a time.
pub(crate) fn puffs(puffs: &[Puff], now: f64) -> impl Iterator<Item = Sprite> + '_ {
    puffs.iter().flat_map(move |p| {
        let since = now - p.born;
        let f = (since / p.what.life()).clamp(0.0, 1.0) as f32;
        // Thrown out, and slowed by the air.
        let at = p.pos + p.vel * 3.0 * (1.0 - (-since / 3.0).exp());
        let size = p.size as f32;
        let puff = Sprite { look: Look::Puff, from: at, to: at, number: number(p.born, p.pos), age: f, ..LIGHT };
        let left = 1.0 - f;
        let parts = match p.what {
            Smoke::Hit => [
                Some(Sprite { look: Look::Flash, radius: size * (0.7 + 0.8 * f), glow: Vec3::new(7.0, 4.2, 1.6), ..puff }),
                Some(Sprite { radius: size * (0.3 + 0.6 * f), glow: Vec3::new(4.0, 1.8, 0.5) * left * left, smoke: 0.08, cover: 0.8 * left, ..puff }),
            ],
            Smoke::Dust => [Some(Sprite { radius: size * (0.3 + 0.7 * f.sqrt()), smoke: 0.30, cover: 0.75 * left, ..puff }), None],
            Smoke::Spray => [Some(Sprite { radius: size * (0.3 + 0.7 * f.sqrt()), smoke: 0.75, cover: 0.85 * left, ..puff }), None],
            Smoke::Fire => [Some(Sprite { radius: size * (0.55 + 0.6 * f), glow: Vec3::new(5.5, 2.6, 0.9) * left, smoke: 0.05, cover: 0.95 * (1.0 - f * f), ..puff }), None],
            Smoke::Smoke => [Some(Sprite { radius: size * (0.45 + 1.3 * f.sqrt()), smoke: 0.07, cover: 0.85 * left.powf(1.2), ..puff }), None],
            Smoke::Blast => [
                (f < 0.15).then(|| Sprite { look: Look::Flash, radius: size * 2.6, glow: Vec3::new(12.0, 8.0, 4.0), age: f / 0.15, ..puff }),
                Some(Sprite { radius: size * (0.4 + 0.9 * f.powf(0.4)), glow: Vec3::new(9.0, 4.4, 1.6) * left.powf(1.4), smoke: 0.06, cover: 1.0 - f * f, ..puff }),
            ],
        };
        parts.into_iter().flatten()
    })
}
