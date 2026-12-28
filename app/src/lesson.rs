//! The fighter lessons (the crate `lessons`) in the page and the native
//! program: what starts one, its panel and what it draws in the world, which
//! are done, and `data-lesson` for tests. A lesson is a round of Air Combat
//! against its own enemy.
//!
//! `data-lesson` on the body, while a lesson runs, is JSON:
//!
//! ```json
//! {"lesson": "guns", "step": 0, "rep": 0, "of": 5, "words": "FOLLOW THE LINE. ...",
//!  "hint": null, "again": false, "stands": false, "mistakes": 0, "coach": "ThrottleBack",
//!  "mark": [0.1, -0.2]}
//! ```
//!
//! `coach` is what the coach says (`lessons::coach::Advice`), null where it
//! says nothing. `mark` is the place in the picture of where to fly to, right and up, -1
//! to 1 at its edges; null where there is none or it is behind. With the
//! lesson done it is `{"ended": true}` while that is said (`END`).
//!
//! The lessons done are kept with the pads' settings (`crate::gamepad`).

use std::cell::Cell;

use ::combat::Combat;
use glam::DVec3;
use lessons::guide::{self, Aid};
use lessons::run::{Known, READS};
use lessons::{LESSONS, Run};
use render::ui::Frame;
use session::flight::{Beginning, Flight};
use sim::Earth;

use crate::App;
use crate::settings::Mode;
use crate::tutorial::Gauge;

const GOLD: [f32; 4] = crate::pause::GOLD;
const INK: [f32; 4] = crate::pause::INK;
const SHADE: [f32; 4] = [0.0, 0.0, 0.0, 0.45];
const RED: [f32; 4] = [0.95, 0.25, 0.2, 1.0];

/// How long it is said that a lesson is done, s, and how a fight went.
const END: f64 = 2.5;
const TOLD: f64 = 7.0;

/// What the page has of the lessons.
#[derive(Default)]
pub(crate) struct State {
    run: Option<Run>,
    known: Cell<Option<Known>>,
    /// The one that has just been done, until when that is said, UTC, and the
    /// words.
    ended: Option<(usize, f64, String)>,
    /// What `data-lesson` last said.
    shown: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl State {
    /// The one that runs.
    pub(crate) fn running(&self) -> Option<Run> {
        self.run
    }
}

/// Whether a lesson runs.
pub(crate) fn runs(app: &App) -> bool {
    app.lesson.run.is_some()
}

/// Whether it is said that one has ended.
pub(crate) fn ending(app: &App) -> bool {
    app.lesson.ended.is_some()
}

/// Whether one holds the flight, for its words or after a mistake.
pub(crate) fn stands(lesson: &State) -> bool {
    lesson.run.is_some_and(|r| r.stands())
}

/// The places whose ground a lesson needs, rad, if one runs.
pub(crate) fn ground_points(app: &App) -> Option<Vec<(f64, f64)>> {
    app.lesson.run.map(|_| lessons::run::ground_points(&crate::air_combat::place(&app.site)))
}

/// A lesson as another program carries it on (`native::handover`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Carried = (Run, Option<Known>);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn carried(app: &App) -> Option<Carried> {
    app.lesson.run.map(|run| (run, app.lesson.known.get()))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn take_up(app: &mut App, carried: Option<Carried>) {
    app.lesson = State { run: carried.map(|(run, _)| run), known: Cell::new(carried.and_then(|(_, known)| known)), ..std::mem::take(&mut app.lesson) };
}

/// Whether its step is still to be put at its start.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn places(app: &App) -> bool {
    app.lesson.run.is_some_and(|run| run.place)
}

fn beginning(app: &App, earth: &Earth) -> Option<lessons::run::Beginning> {
    let run = app.lesson.run.as_ref()?;
    let b = lessons::run::begin(run, &app.aircraft, earth, &crate::air_combat::place(&app.site), app.lesson.known.get());
    app.lesson.known.set(Some(b.known));
    Some(b)
}

/// The start of the lesson's step in the air, nothing solved yet.
pub(crate) fn start(app: &App, earth: &Earth) -> Option<Beginning> {
    beginning(app, earth).map(|b| session::flight::begin_aloft(&app.aircraft, earth, b.at, b.heading, b.speed))
}

/// Its round.
pub(crate) fn begin(app: &App, earth: &Earth) -> Option<Combat> {
    beginning(app, earth).map(|b| b.combat)
}

/// The round with its enemy told what to do in the frame to come.
pub(crate) fn told(lesson: &State, aircraft: &sim::Aircraft, combat: Option<Combat>, player: &sim::State) -> Option<Combat> {
    match (combat, lesson.run, lesson.known.get().zip(aircraft.guns())) {
        (Some(c), Some(run), Some((known, guns))) => Some(lessons::told(&run, &known.limits, guns, player, c)),
        (combat, ..) => combat,
    }
}

/// Whether the enemies hold their fire: a lesson says so itself, whatever
/// the setting.
pub(crate) fn peace(lesson: &State, setting: bool) -> bool {
    lesson.run.map_or(setting, |r| r.peaceful())
}

/// The lesson after a frame of `dt` s.
pub(crate) fn advance(lesson: &State, ac: &sim::Aircraft, flight: &Flight, stalled: bool, combat: Option<&Combat>, dt: f64) -> Option<Run> {
    let me = lessons::coach::Flown { state: &flight.state, controls: &flight.controls, stalled };
    match (lesson.run, lesson.known.get(), combat) {
        (Some(run), Some(known), Some(c)) => Some(lessons::advance(run, ac, &known.limits, &me, c, dt)),
        (run, ..) => run,
    }
}

/// The lesson that the settings name begins, if the aircraft has the guns
/// for it: at the sun's highest there on the flight's day, calm and clear.
pub(crate) fn starting(app: &mut App) {
    let named = app.start.settings.lesson.as_deref().and_then(lessons::plan::named);
    app.lesson.run = named.filter(|_| app.aircraft.guns().is_some()).map(|n| Run::new(n, 0));
    app.lesson.ended = None;
    if app.lesson.run.is_none() {
        return;
    }
    let day = sky::time::DAY;
    let noon = (0.5 - app.site.start().lon / std::f64::consts::TAU).rem_euclid(1.0) * day;
    let utc = (app.flight.utc / day).floor() * day + noon;
    let weather = crate::settings::Settings { wind: (0.0, 0.0), ..Default::default() }.weather();
    app.flight.weather = weather;
    app.flight.utc = utc;
    app.renderer.set_atmosphere(&crate::render_atmosphere(&app.atmosphere, &weather));
    app.renderer.set_stars(&crate::render_stars(&app.stars, utc));
}

/// The lesson's step from its start again, as the player asks for it.
pub(crate) fn again(app: &mut App) {
    if let Some(run) = app.lesson.run {
        app.lesson.run = Some(run.restarted());
    }
}

/// After a frame: the lesson as `run` left it. A step that starts is put at
/// its place, and one done opens the menu's lessons.
pub(crate) fn follow(app: &mut App, run: Option<Run>) {
    app.lesson.run = run;
    if let Some(run) = run.filter(|r| r.place && app.placing.is_none()) {
        crate::place_for_now(app, crate::Placing::Round);
        app.lesson.run = Some(Run { place: false, ..run });
        crate::repicture(app);
    }
    let now = crate::platform::utc_ms() / 1000.0;
    if let Some(run) = app.lesson.run.filter(|r| r.ended) {
        let mut done = done(app);
        if !done.contains(&run.lesson) {
            done.push(run.lesson);
            let names: Vec<&str> = done.iter().map(|&n| LESSONS[n].id).collect();
            crate::gamepad::save_lessons(&app.window, &names);
        }
        let said = app.combat.as_ref().map(|c| lessons::words::ended(&run, c, session::tutorial::Family::Keys)).unwrap_or_default();
        leave(app);
        app.lesson.ended = Some((run.lesson, now + if run.fights() { TOLD } else { END }, said));
        crate::remember(app, &[]);
    }
    if let Some((lesson, ..)) = app.lesson.ended.take_if(|(_, until, _)| now > *until) {
        if app.pause.is_none() {
            crate::pause::open_lessons(app, (lesson + 1) % LESSONS.len());
        }
    }
}

/// The lesson is over, and the flight goes on, free.
pub(crate) fn leave(app: &mut App) {
    app.lesson.run = None;
    app.lesson.ended = None;
    app.start.settings.lesson = None;
    app.start.settings.mode = Mode::Free;
    app.combat = None;
}

/// The lessons done, by their places in `LESSONS`.
pub(crate) fn done(app: &App) -> Vec<usize> {
    crate::gamepad::saved_lessons(&app.window).iter().filter_map(|n| lessons::plan::named(n)).collect()
}

/// The name of a lesson.
pub(crate) fn name(lesson: usize) -> &'static str {
    lessons::words::words(LESSONS[lesson].id, session::tutorial::Family::Keys)
}

/// The one that runs.
pub(crate) fn running(app: &App) -> Option<usize> {
    app.lesson.run.map(|r| r.lesson)
}

fn aid(app: &App) -> Aid {
    let (Some(run), Some(known), Some(c), Some(guns)) = (app.lesson.run, app.lesson.known.get(), app.combat.as_ref(), app.aircraft.guns()) else { return Aid::default() };
    match c.enemies.first() {
        Some(e) if c.targets[e.target].up() && run.again <= 0.0 && run.won <= 0.0 => guide::aid(run.step().guide, run.step().script, &known.limits, guns, (&e.state, run.rate), &app.flight.state, run.broke.side),
        _ => Aid::default(),
    }
}

fn sentence(app: &App, run: &Run) -> String {
    let family = crate::tutorial::family(app);
    crate::tutorial::named_as(app, &lessons::words::sentence(run, family, indicated(app)), family)
}

/// The airspeed that the instruments show, as a share of the true one.
fn indicated(app: &App) -> f64 {
    app.lesson.known.get().map_or(1.0, |k| k.limits.indicated)
}

/// Says in `data-lesson` where the lesson is: see the module.
pub(crate) fn publish(app: &mut App, view: &render::View) {
    let mark = aid(app).mark.and_then(|m| crate::air_combat::projected(view, m));
    let aspect = app.renderer.size().0 as f32 / app.renderer.size().1 as f32;
    let shown = match app.lesson.run {
        Some(run) => Some(serde_json::json!({
            "lesson": run.lesson().id,
            "step": run.step,
            "rep": run.rep,
            "of": run.lesson().reps,
            "words": sentence(app, &run),
            "hint": run.hint.map(|h| format!("{h:?}")),
            "again": run.again > 0.0,
            "stands": run.stands(),
            "mistakes": run.mistakes,
            "coach": run.coach.advice.filter(|_| run.lesson().coached).map(|a| format!("{a:?}")),
            "mark": mark.map(|[x, y]| [x / aspect, y]),
        })),
        None => app.lesson.ended.as_ref().map(|_| serde_json::json!({ "ended": true })),
    }
    .map(|v| v.to_string());
    if shown != app.lesson.shown {
        crate::set_body(&app.window, "data-lesson", shown.as_deref());
        app.lesson.shown = shown;
    }
}

/// The break turn's two for the panel, until the attacker has flown past,
/// and which of them counts now.
fn breaks(app: &App, run: &Run) -> Option<([Gauge; 2], usize)> {
    use lessons::plan::Done;
    let enemy = app.combat.as_ref()?.enemies.first()?;
    let now = match run.lesson().steps[run.at].done {
        Done::Comes => false,
        Done::Passed => true,
        _ => return None,
    };
    let seen = run.broke.seen(enemy.state.pos.distance(app.flight.state.pos), now);
    let values = [lessons::words::feet(seen[0].now), format!("{:.1}", seen[1].now)];
    let mut values = values.into_iter();
    Some((std::array::from_fn(|i| Gauge { kind: crate::tutorial_words::BREAK[i], value: values.next().unwrap_or_default(), place: seen[i].place() as f32, good: seen[i].off() == 0.0 }), usize::from(now)))
}

/// The coach's three for the panel.
fn gauges(seen: &lessons::coach::Seen, indicated: f64) -> [Gauge; 3] {
    std::array::from_fn(|i| {
        let part = lessons::coach::PARTS[i];
        let now = seen[i].now;
        // Above and below, before and behind, have a sign.
        let sign = if part != lessons::coach::Part::Speed && now > 0.0 { "+" } else { "" };
        Gauge { kind: crate::tutorial_words::COACH[i], value: format!("{sign}{}", lessons::words::amount(part, now, indicated)), place: seen[i].place() as f32, good: seen[i].off() == 0.0 }
    })
}

/// The panel of the lesson that runs. Gives its lower edge, renderer pixels.
pub(crate) fn panel(app: &App, frame: &mut Frame, run: &Run) -> f32 {
    let count = if run.lesson().reps > 1 { format!("{} / {}", run.rep + 1, run.lesson().reps) } else { String::new() };
    // While the flight stands for the words, a bar that runs out.
    let waits = (run.reads > 0.0).then_some((run.reads / READS) as f32);
    // With the touch controls the gauges take the title's row, so not while
    // the flight stands.
    let room = !(run.stands() && crate::touch::layout(app).is_some());
    let seen = run.coach.seen.filter(|_| run.lesson().coached);
    let shown = if run.hunted() {
        breaks(app, run).filter(|_| !run.stands()).map(|(g, on)| (Vec::from(g), Some(on)))
    } else {
        seen.map(|seen| (Vec::from(gauges(&seen, indicated(app))), run.coach.advice.and_then(|a| a.part()).map(|p| p as usize)))
    };
    let shown = shown.filter(|_| room);
    crate::tutorial::panel(app, frame, name(run.lesson), &count, &sentence(app, run), waits, shown.as_ref().map(|(g, on)| (&g[..], *on)))
}

/// How far down the picture that panel can go with the touch controls,
/// renderer pixels: the radar and the bar go below it, in their narrow
/// column. 0 where it has the middle of a wide picture to itself.
pub(crate) fn below(app: &App, frame: &Frame) -> f32 {
    if !runs(app) || crate::touch::layout(app).is_none() {
        return 0.0;
    }
    crate::tutorial::panel_below(app, frame)
}

/// The lines in the world and the panel over the flight. Nothing while
/// paused.
pub(crate) fn draw(app: &App, view: &render::View, frame: &mut Frame) {
    if app.pause.is_some() {
        return;
    }
    if let Some((lesson, _, words)) = &app.lesson.ended {
        crate::tutorial::panel(app, frame, name(*lesson), "", &lang::say(words), None, None);
    }
    let Some(run) = app.lesson.run else { return };
    let foot = panel(app, frame, &run);
    lines(view, frame, &aid(app), foot);
    if run.again > 0.0 {
        crate::tutorial::try_again(frame);
    }
}

/// The mark and the lines in the world, under the panel, whose lower edge
/// is `foot`. The lines go out before they reach it. A mark out of the
/// picture or behind the panel is held at the edge, with a pointer.
pub(crate) fn lines(view: &render::View, frame: &mut Frame, aid: &Aid, foot: f32) {
    let u = frame.text_size / 8.0;
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    let f = h / 2.0 / (view.fov_y / 2.0).tan();
    let seen = |at: &DVec3| view.camera_rot.conjugate() * (*at - view.camera_pos).as_vec3();
    // Each stretch as far as it is ahead of the camera.
    let mut curve = |points: &[DVec3], width: f32, color: [f32; 4]| {
        for (wide, c) in [(width + 2.0 * u, SHADE), (width, color)] {
            for (i, pair) in points.windows(2).enumerate() {
                let (a, b) = (seen(&pair[0]), seen(&pair[1]));
                let near = -1.0f32;
                if a.z > near && b.z > near {
                    continue;
                }
                let cut = |p: glam::Vec3, q: glam::Vec3| if p.z > near { p + (q - p) * ((near - p.z) / (q.z - p.z)) } else { p };
                let on = |p: glam::Vec3| [w / 2.0 - p.x / p.z * f, h / 2.0 + p.y / p.z * f];
                // It comes in softly at its beginning.
                let (from, to) = (on(cut(a, b)), on(cut(b, a)));
                let under = (((from[1] + to[1]) / 2.0 - foot) / (24.0 * u)).clamp(0.0, 1.0);
                let fade = ((i as f32 + 1.0) / 3.0).min(1.0) * under;
                if fade > 0.0 {
                    frame.smooth_line(from, to, wide, [c[0], c[1], c[2], c[3] * fade]);
                }
            }
        }
    };
    // Where an attacker must aim: thinner until it is near enough to shoot.
    if let Some((line, near)) = &aid.threat {
        curve(line, if *near { 4.0 * u } else { 2.0 * u }, RED);
    }
    curve(&aid.path, u, [INK[0], INK[1], INK[2], 0.75]);
    curve(&aid.way, 2.0 * u, GOLD);
    // The mark: a diamond, open, as large however far it is.
    let Some(mark) = aid.mark else { return };
    let ([x, y], out) = lessons::guide::held(seen(&mark), f, [w, h], [24.0 * u, foot + 24.0 * u, w - 24.0 * u, h - 48.0 * u]);
    let r = 9.0 * u;
    let corners = [[x, y - r], [x + r, y], [x, y + r], [x - r, y]];
    for (wide, c) in [(4.0 * u, SHADE), (2.0 * u, GOLD)] {
        for i in 0..4 {
            frame.smooth_line(corners[i], corners[(i + 1) % 4], wide, c);
        }
    }
    if let Some([dx, dy]) = out {
        let corner = |along: f32, side: f32| [x + (dx * along - dy * side) * u, y + (dy * along + dx * side) * u];
        frame.polygon(&[corner(21.0, 0.0), corner(11.0, 7.0), corner(11.0, -7.0)], SHADE);
        frame.polygon(&[corner(19.0, 0.0), corner(12.0, 5.0), corner(12.0, -5.0)], GOLD);
    }
}
