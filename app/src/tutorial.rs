//! The first-flight tutorial in the page and the native program: what
//! starts it, the family of input whose words it shows, the address
//! kept on its step, and `data-tutorial` for tests. The tutorial itself
//! is `session::tutorial`.
//!
//! `data-tutorial` on the body, while a tutorial runs, is JSON:
//!
//! ```json
//! {"step": 19, "name": "join", "n": 19, "of": 23, "family": "touch",
//!  "words": "TOO HIGH. SLIDE ...", "card": null, "phase": 2, "again": false,
//!  "ways": [true, false], "coach": "HighPower", "gauges": [1.3, 0.1, -0.2],
//!  "heading": "235", "mistakes": 0}
//! ```
//!
//! `step` is the index in `session::tutorial::STEPS`; `n` and `of` are
//! the counter's; `focus` is the intro's row in focus, 0 START or 1
//! SKIP; `card` is the card that the flight stands still for, from 0, whose
//! words `words` then are. On the way to San Carlos, `coach` is the
//! coach's advice (`session::arrival::Advice`), null for the step's own
//! words; `gauges` are the height, the airspeed and the track, each -1 to 1
//! inside its range; `heading` is the way's. Ended, the attribute is `{"ended": true}` while the end's line
//! shows (`END`). With no tutorial and the TUTORIAL prompt shown, it is
//! `{"offer": true}`.
//!
//! A tutorial starts from its address (`?tutorial`, `?tutorial=<step>`),
//! from the Paused screen's TUTORIAL row, or from the prompt. The prompt
//! shows on each visit until the last step is done. That is kept with the
//! pads' settings (`crate::gamepad`); nothing is kept before it.
//! Started in a flight, the tutorial flies the 172 from Palo Alto 31,
//! calm, at noon, and END TUTORIAL gives the flight before it back. The
//! last step leaves the aircraft at San Carlos.

use lessons::guide::{self, Aid};
use session::airport::{Airport, Site};
use session::tutorial::{self, Family, Run, STEPS};

use crate::settings::Mode;
use render::ui::Frame;

use crate::tutorial_words as typeset;
use crate::{App, start::Start};

/// The tutorial a page starts with: the one its address asks for, at the
/// step it names.
pub fn starting(start: &Start) -> Option<Run> {
    let step = tutorial::named(start.settings.tutorial.as_deref()?)?;
    Some(tutorial::begin(step, Family::Keys))
}

/// The airport that the tutorial lands at, and its runway.
pub(crate) type Lands = (Airport, Site);

pub(crate) async fn lands() -> Result<Lands, crate::platform::Error> {
    let path = crate::assets::LANDS;
    let airport = Airport::from_json(&crate::assets::load_text(path).await?).map_err(|e| crate::platform::Error::from(format!("{path}: {e}")))?;
    let site = airport.takeoff(tutorial::LANDS.1).ok_or(format!("{path}: no runway {}", tutorial::LANDS.1))?;
    Ok((airport, site))
}

pub(crate) fn site(app: &App) -> &Site {
    &app.lands.1
}

/// The places whose ground the step needs that is to be put at its place,
/// degrees.
pub(crate) fn ground_points(app: &App) -> Vec<(f64, f64)> {
    let step = app.tutorial.filter(|r| r.place).map(|r| r.progress.step);
    step.into_iter().flat_map(|n| tutorial::ground(n, site(app))).map(|p| (p.lat.to_degrees(), p.lon.to_degrees())).collect()
}

/// The family of input that flies: the touch controls, the mouse, a
/// gamepad, or else the keys.
pub fn family(app: &App) -> Family {
    match app.pads.pad.as_ref().map(|pad| pad.id.as_str()) {
        Some(input::touch::ID) => Family::Touch,
        Some(input::mouse::ID) => Family::Mouse,
        Some(id) if input::device::joystick_of(id).is_some() => Family::Stick,
        Some(_) => Family::Pad,
        None => Family::Keys,
    }
}

/// The words that show now (`session::tutorial::sentence`), each button
/// named as the pad or the joystick that flies prints it.
pub fn sentence(app: &App, run: &Run) -> Option<String> {
    Some(named_as(app, &tutorial::sentence(run)?, run.family))
}

/// `words` for a family, each control in brackets named as the pad or the
/// joystick that flies prints it.
pub(crate) fn named_as(app: &App, words: &str, family: Family) -> String {
    match (family, app.pads.pad.as_ref()) {
        (Family::Pad, Some(pad)) => tutorial::for_pad(words, input::family::Family::of(&pad.id)),
        (Family::Stick, Some(pad)) => tutorial::for_stick(words, &pad.own),
        _ => words.to_string(),
    }
}

/// Whether the tutorial's autopilot step runs: the HUD then shows AP,
/// dim, where it lights, so that the step can point to it.
pub fn points_to_autopilot(app: &App) -> bool {
    app.tutorial.is_some_and(|r| !r.ended && r.again <= 0.0 && STEPS[r.progress.step].done == tutorial::Done::Autopilot)
}

/// After a frame: the tutorial as `run` left it. A new step goes into
/// the address, so that a reload starts it; an end takes `tutorial` out
/// of the address and leaves the rest.
pub fn follow(app: &mut App, run: Option<Run>) {
    // START is kept while the flight waits to be put at the step's place.
    app.tutorial_chosen &= app.waited || app.tutorial.is_some_and(|r| r.place);
    let before = app.tutorial.map(|r| r.progress.step);
    app.tutorial = run.filter(|r| !r.ended);
    if run.is_some_and(|r| r.ended) && before.is_some() {
        crate::gamepad::save_tutorial(&app.window);
        app.tutorial_offer = false;
        // Ended: the flight goes on from where the tutorial left it, on
        // the runway at San Carlos.
        app.tutorial_before = None;
        (app.airport, app.site) = app.lands.clone();
        (app.code, app.runway) = (tutorial::LANDS.0.to_string(), tutorial::LANDS.1.to_string());
        stay(app);
        app.tutorial_end = Some(crate::platform::clock(&app.window) / 1000.0 + END);
    }
    let now = app.tutorial.map(|r| r.progress.step);
    if before != now {
        app.start.settings.tutorial = now.map(|n| STEPS[n].name.to_string());
        crate::remember(app, if now.is_none() { &PLACE } else { &[] });
    }
    let shown = if offers(app) {
        serde_json::json!({ "offer": true }).to_string()
    } else {
        shown(app.tutorial.as_ref().map(|r| (r, sentence(app, r))), run.is_some() || ending(app), app.tutorial_focus)
    };
    if shown != app.tutorial_shown {
        crate::set_body(&app.window, "data-tutorial", (!shown.is_empty()).then_some(shown.as_str()));
        app.tutorial_shown = shown;
    }
}

/// What an address says of the place of a start.
pub(crate) const PLACE: [&str; 5] = ["lat", "lon", "agl", "heading", "pitch"];

/// The flight goes on from the tutorial's: the address is for its
/// airport, not for the one before, so that a reload resumes it. No
/// `airport` is Palo Alto.
fn stay(app: &mut App) {
    let home = app.code == crate::start::HOME;
    app.start.settings.airport = (!home).then(|| app.code.clone());
    // The usual runway is no choice: another aircraft goes to its own airport.
    app.start.settings.runway = (!home || app.runway != crate::start::RUNWAY).then(|| app.runway.clone());
    app.start.place = None;
    app.start.agl = 0.0;
    app.start.heading = None;
}

/// Another aircraft, airport or mode was chosen in the tutorial: it is
/// over, and the flight before it too. `airport`: the new settings name
/// one.
pub(crate) fn leave(app: &mut App, airport: bool) {
    if !airport {
        stay(app);
    }
    app.tutorial = None;
    app.tutorial_chosen = false;
    app.tutorial_before = None;
    app.start.settings.tutorial = None;
}

/// What `data-tutorial` says: see the module.
fn shown(run: Option<(&Run, Option<String>)>, ran: bool, focus: usize) -> String {
    let Some((run, words)) = run else {
        return if ran { serde_json::json!({ "ended": true }).to_string() } else { String::new() };
    };
    let (step, coach) = (run.progress.step, &run.progress.coach);
    let (n, of) = tutorial::count(step, run.family);
    serde_json::json!({
        "step": step,
        "name": STEPS[step].name,
        "n": n,
        "of": of,
        "family": format!("{:?}", run.family).to_lowercase(),
        "words": words,
        "card": run.card,
        "phase": run.progress.phase,
        "tapped": run.progress.tapped,
        "again": run.again > 0.0,
        "ways": run.progress.ways,
        "coach": coach.said.advice.map(|a| format!("{a:?}")),
        "gauges": coach.seen.map(|seen| seen.map(|r| (r.place() * 20.0).round() / 20.0)),
        "heading": coach.seen.map(|_| tutorial::heading(coach.heading)),
        "taps": run.progress.taps,
        "mistakes": run.mistakes,
        "focus": focus,
    })
    .to_string()
}

use crate::pause::{FOCUS, GOLD, INK, INK_ON_GOLD, PANEL, SCRIM};

/// A keycap's edge, the sentence's words, and the 01K bar.
const CAP: [f32; 4] = [1.0, 1.0, 1.0, 0.75];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const TRACK: [f32; 4] = [1.0, 1.0, 1.0, 0.12];
const BAR: [f32; 4] = [1.0, 1.0, 1.0, 0.85];
/// The dark edge under a bracket and the line, for a light picture.
const SHADE: [f32; 4] = [0.0, 0.0, 0.0, 0.55];

/// Where the panel goes and its unit: left, top, width and the font's
/// pixel, renderer pixels. Top centre, 460 font pixels wide at most; with
/// the touch controls, in the band across the top clear of them
/// (`band` font pixels tall: `typeset::band`), or with no band, for the
/// intro, which sits lower, in the column between their sides.
fn place(app: &App, frame: &Frame, band: Option<f32>) -> (f32, f32, f32, f32) {
    let (w, _) = (frame.size.0 as f32, frame.size.1 as f32);
    let u = frame.text_size / 8.0;
    let (left, right, top) = match crate::touch::layout(app) {
        Some(layout) => {
            let r = band.map_or_else(|| layout.panel(), |b| layout.band(b as f64));
            let k = w / layout.width as f32;
            (r.left as f32 * k, r.right as f32 * k, r.top as f32 * k + typeset::TOP * u)
        }
        None => (0.0, w, 24.0 * u),
    };
    let width = typeset::width(right - left, u);
    ((left + right - width) / 2.0, top, width, u)
}

/// The tutorial's panel over the flight: its title and count, the step's
/// sentence with its keycaps, and the step's two squares or its bar; the
/// intro's choices over the scrim; TRY AGAIN in the middle after a
/// mistake. Nothing while paused.
pub fn draw(app: &App, view: &render::View, frame: &mut Frame) {
    app.tutorial_hits.borrow_mut().clear();
    if app.pause.is_some() {
        if app.tutorial.is_some_and(|r| STEPS[r.progress.step].done == tutorial::Done::PausedThenResumed) {
            draw_resume(app, frame);
        }
        return;
    }
    if ending(app) {
        draw_end(app, frame);
    }
    let Some(run) = app.tutorial.as_ref() else {
        if offers(app) {
            draw_offer(app, frame);
        }
        return;
    };
    let step = run.progress.step;
    let spec = &STEPS[step];
    let intro = step == 0;
    let card = run.card.is_some();
    // On the way to San Carlos: the coach's gauges, the way and the place.
    if tutorial::coached(spec) && !card {
        let brackets: Vec<[f32; 4]> = targets(run).iter().filter_map(|&t| target(app, view, frame, t)).collect();
        for r in brackets.iter().filter(|_| run.again <= 0.0) {
            bracket(frame, *r, frame.text_size / 8.0);
        }
        let gauges = gauges(app, run);
        let on = run.progress.coach.said.advice.map(|a| a.part());
        let foot = panel(app, frame, tutorial::text("panel", 0), &counted(run), &sentence(app, run).unwrap_or_default(), None, gauges.as_ref().map(|g| (&g[..], on)));
        if run.again > 0.0 {
            try_again(frame);
        } else {
            the_way(app, run, view, frame, foot);
        }
        return;
    }
    let size = frame.text_size;
    let (left, mut top, width, u) = place(app, frame, (!intro).then(|| if run.card.is_some() { typeset::card_band() } else { typeset::band(typeset::foot(&spec.done)) }));
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    if intro {
        frame.rect(0.0, 0.0, w, h, SCRIM);
        top = (h * 0.4 - 65.0 * u).max(top);
    }
    let sentence = if intro { tutorial::text(spec.id, 0).to_string() } else { sentence(app, run).unwrap_or_default() };
    let words = typeset::split(&sentence);
    let inner = typeset::inner(width, u);
    let (places, lines) = typeset::lay_out(&words, inner, size, u);
    let line = 16.0 * u;
    let gap = 6.0 * u;
    let ways = !card && matches!(spec.done, tutorial::Done::BothWays(..));
    let bar = match spec.done {
        tutorial::Done::Taps { axis, times, .. } if !card => Some((axis, times)),
        _ => None,
    };
    // How long the aircraft has kept its speed, the control let go.
    let keeps = match spec.done {
        tutorial::Done::Trimmed { for_s, .. } if !card => Some(if run.progress.phase == 2 { (run.progress.held / for_s).min(1.0) as f32 } else { 0.0 }),
        _ => None,
    };
    let foot = if ways || bar.is_some() || keeps.is_some() { gap + 8.0 * u } else if card { gap + line } else { 0.0 };
    let choices = if intro { 2.0 * (gap + 28.0 * u) } else { 0.0 };
    let height = 8.0 * u + line + gap + lines as f32 * line + foot + choices + 10.0 * u;
    if !intro && run.again <= 0.0 {
        let rects: Vec<[f32; 4]> = targets(run).iter().filter_map(|&t| target(app, view, frame, t)).collect();
        for r in &rects {
            bracket(frame, *r, u);
        }
        if let Some(&[x, y, tw, th]) = rects.first() {
            // From the panel's edge nearest the target to the bracket's.
            let (cx, cy) = (x + tw / 2.0, y + th / 2.0);
            let px = cx.clamp(left, left + width);
            let below = cy > top + height;
            let (py, ty) = if below { (top + height, y - 4.0 * u) } else { (top, y + th + 4.0 * u) };
            let tx = px.clamp(x - 4.0 * u, x + tw + 4.0 * u);
            frame.line([px, py], [tx, ty], 3.0 * u, SHADE);
            frame.line([px, py], [tx, ty], u, GOLD);
        }
    }
    let count = if intro { String::new() } else { counted(run) };
    let x0 = left + 12.0 * u;
    let mut y = said(frame, [left, top, width, height], tutorial::text("panel", 0), &count, &words, &places);
    y += lines as f32 * line;
    if card {
        // What goes on, at the right of the foot; all of the card takes a tap.
        let label = named_as(app, tutorial::words("go on", run.family).unwrap_or_default(), run.family);
        let words = typeset::split(&label);
        let (places, _) = typeset::lay_out(&words, inner, size, u);
        let x = x0 + inner - row_width(&words, &places, size, u);
        for (word, (at, _)) in words.iter().zip(&places) {
            self::word(frame, word, x + at, y + gap + 4.0 * u, GOLD);
        }
        app.tutorial_hits.borrow_mut().push(([left, top, width, height], Hit::Next));
        if tutorial::coached(spec) {
            the_way(app, run, view, frame, top + height);
        }
    }
    if ways {
        y += gap;
        for (i, done) in run.progress.ways.iter().enumerate() {
            let x = x0 + i as f32 * 13.0 * u;
            if *done {
                frame.rect(x, y, 8.0 * u, 8.0 * u, GOLD);
            }
            outline(frame, x, y, 8.0 * u, 8.0 * u, u, GOLD);
        }
    }
    // A square for each tap, then the bar: the force, as it rises while
    // the key is held and falls when it is let go.
    if let Some((axis, times)) = bar {
        y += gap;
        for i in 0..times {
            let x = x0 + i as f32 * 13.0 * u;
            if i < run.progress.taps {
                frame.rect(x, y, 8.0 * u, 8.0 * u, GOLD);
            }
            outline(frame, x, y, 8.0 * u, 8.0 * u, u, GOLD);
        }
        let left = x0 + times as f32 * 13.0 * u + 5.0 * u;
        let long = x0 + inner - left;
        let value = tutorial::axis(&app.flight.controls, axis).clamp(0.0, 1.0) as f32;
        frame.rect(left, y, long, 8.0 * u, TRACK);
        frame.rect(left, y, long * value, 8.0 * u, BAR);
    }
    if let Some(full) = keeps {
        y += gap;
        frame.rect(x0, y, inner, 8.0 * u, TRACK);
        frame.rect(x0, y, inner * full, 8.0 * u, BAR);
    }
    if intro {
        for (i, choice) in [tutorial::text("intro choices", 0), tutorial::text("intro choices", 1)].iter().enumerate() {
            y += gap;
            let focused = i == app.tutorial_focus;
            app.tutorial_hits.borrow_mut().push(([x0, y, inner, 28.0 * u], if i == 0 { Hit::Start } else { Hit::Skip }));
            if focused {
                frame.rect(x0, y, inner, 28.0 * u, FOCUS);
                frame.rect(x0, y, 2.0 * u, 28.0 * u, GOLD);
            }
            frame.text(x0 + 10.0 * u, y + 10.0 * u, size, choice, if focused { GOLD } else { INK });
            y += 28.0 * u;
        }
    }
    if run.again > 0.0 {
        try_again(frame);
    }
}

/// What is bracketed now: the step's targets, or what the coach's words are
/// about.
fn targets(run: &Run) -> &'static [tutorial::Target] {
    match run.progress.coach.said.advice {
        Some(advice) if run.card.is_none() => tutorial::advice_targets(advice),
        _ => tutorial::targets(STEPS[run.progress.step].name, run.progress.phase),
    }
}

/// The counter of the steps.
fn counted(run: &Run) -> String {
    let (n, of) = tutorial::count(run.progress.step, run.family);
    tutorial::text("panel", 1).replace("{n}", &n.to_string()).replace("{of}", &of.to_string())
}

/// `run` with the way to San Carlos (`session::arrival`) and the world.
fn on_the_way<T>(app: &App, run: impl FnOnce(&session::arrival::Arrival, &session::pilot::World) -> T) -> T {
    let cache = app.terrain.borrow();
    crate::with_earth_for_now(&app.geoid, &cache.tiles, crate::air(&app.flight), |earth| {
        let world = session::pilot::World { aircraft: &app.aircraft, earth, site: &app.site };
        run(&tutorial::arrival(&world, site(app)), &world)
    })
}

/// The coach's three for the panel, as the instruments show them.
fn gauges(app: &App, run: &Run) -> Option<[Gauge; 3]> {
    let seen = run.progress.coach.seen?;
    let (field, heading) = on_the_way(app, |way, world| (way.field, session::pilot::see(world, &app.flight).telemetry.heading));
    let values = [
        format!("{:.0} FT", ((seen[0].now + field) / 0.3048 / 10.0).round() * 10.0),
        format!("{:.0} KT", seen[1].now * 3600.0 / 1852.0),
        format!("{:03.0}°", heading.to_degrees().round().rem_euclid(360.0)),
    ];
    let mut values = values.into_iter();
    Some(std::array::from_fn(|i| Gauge { kind: typeset::ARRIVAL[i], value: values.next().unwrap_or_default(), place: seen[i].place() as f32, good: seen[i].off() == 0.0 }))
}

/// The way to San Carlos in the world and the mark on it, and where San
/// Carlos is, under the panel, whose lower edge is `foot`.
fn the_way(app: &App, run: &Run, view: &render::View, frame: &mut Frame, foot: f32) {
    let (state, coach) = (&app.flight.state, &run.progress.coach);
    let (aid, (far, threshold)) = on_the_way(app, |way, world| {
        let earth = world.earth;
        let aid = Aid { mark: Some(way.mark(earth, state, coach)), way: way.drawn(earth, state, coach), ..Aid::default() };
        (aid, way.threshold(earth, state))
    });
    crate::lesson::lines(view, frame, &aid, foot);
    // Its name over the runway, or at the edge towards it, until it is near
    // enough to be seen by itself.
    let miles = far / 1852.0;
    if miles < 0.7 {
        return;
    }
    let size = frame.text_size;
    let u = size / 8.0;
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    let f = h / 2.0 / (view.fov_y / 2.0).tan();
    let seen = view.camera_rot.conjugate() * (threshold - view.camera_pos).as_vec3();
    let ([x, y], out) = guide::held(seen, f, [w, h], [12.0 * u, foot + 34.0 * u, w - 12.0 * u, h * 0.7]);
    let name = tutorial::text("place", 0).replace("{nm}", &format!("{miles:.1}"));
    let name = match out {
        Some([dx, _]) if dx < 0.0 => format!("◄ {name}"),
        Some(_) => format!("{name} ►"),
        None => name,
    };
    let wide = render::ui::Font::DepartureMono.width(&name, size);
    let left = (x - wide / 2.0).clamp(12.0 * u, (w - 12.0 * u - wide).max(12.0 * u));
    if out.is_none() {
        frame.line([x, y - 20.0 * u], [x, y], 3.0 * u, SHADE);
        frame.line([x, y - 20.0 * u], [x, y], u, GOLD);
    }
    frame.rect(left - 4.0 * u, y - 33.0 * u, wide + 8.0 * u, size + 6.0 * u, SHADE);
    frame.text(left, y - 30.0 * u, size, &name, GOLD);
}

/// A panel's title, its count at the right, and its sentence with the
/// keycaps; with no title, no row for it. Gives where the sentence's lines
/// begin.
fn said(frame: &mut Frame, [left, top, width, height]: [f32; 4], title: &str, count: &str, words: &[typeset::Word], places: &[(f32, usize)]) -> f32 {
    let size = frame.text_size;
    let u = size / 8.0;
    let font = render::ui::Font::DepartureMono;
    frame.rect(left, top, width, height, PANEL);
    frame.rect(left, top, u, height, GOLD);
    let x0 = left + 12.0 * u;
    let y = top + 8.0 * u;
    frame.text(x0, y + 4.0 * u, size, title, GOLD);
    frame.text(left + width - 12.0 * u - font.width(count, size), y + 4.0 * u, size, count, GOLD);
    let y = if title.is_empty() { y } else { y + typeset::TITLE * u };
    for (word, &(x, l)) in words.iter().zip(places) {
        self::word(frame, word, x0 + x, y + l as f32 * 16.0 * u + 4.0 * u, WHITE);
    }
    y
}

/// One of the coach's gauges: a scale with the range to be in from -1 to 1,
/// and where the value is on it.
pub(crate) struct Gauge {
    /// Its name, and the widest value that it can show.
    pub kind: (&'static str, &'static str),
    pub value: String,
    pub place: f32,
    pub good: bool,
}

/// How much of a scale its range takes, and the green of the range.
const RANGE: f32 = 0.34;
const GREEN: [f32; 4] = [0.42, 0.78, 0.47, 1.0];

/// A fighter lesson's panel (`crate::lesson`), where the tutorial's is, with
/// a bar at its foot that is this full. `gauges`: the coach's, and which of
/// them the sentence is about; they take the title's row where the touch
/// controls leave little room. Gives its lower edge.
pub(crate) fn panel(app: &App, frame: &mut Frame, title: &str, count: &str, sentence: &str, bar: Option<f32>, gauges: Option<(&[Gauge], Option<usize>)>) -> f32 {
    let (left, top, width, u) = place(app, frame, Some(typeset::band(true)));
    let bare = gauges.is_some() && crate::touch::layout(app).is_some();
    let (title, count) = if bare { ("", "") } else { (title, count) };
    let inner = typeset::inner(width, u);
    let kinds: Vec<_> = gauges.iter().flat_map(|(all, _)| *all).map(|g| g.kind).collect();
    let wide = typeset::gauge(inner, u, kinds.len().max(1));
    let beside = typeset::beside(&kinds, wide, frame.text_size, u);
    let more = if gauges.is_some() { typeset::gauges(beside) } else { 0.0 } - if bare { typeset::TITLE } else { 0.0 } + if gauges.is_some() && !bare { 5.0 } else { 0.0 };
    let words = typeset::split(sentence);
    let (places, lines) = typeset::lay_out(&words, inner, frame.text_size, u);
    // Without a sentence, the title alone. With the gauges, one line is
    // kept for it, so that they stand still.
    let lines = if words.is_empty() { usize::from(gauges.is_some()) } else { lines };
    let height = (40.0 + 16.0 * lines as f32 + more) * u;
    let y = said(frame, [left, top, width, height], title, count, &words, &places);
    let x0 = left + 12.0 * u;
    let y = y + (16.0 * lines as f32 + 3.0) * u;
    if let Some(full) = bar {
        frame.rect(x0, y, inner, 2.0 * u, TRACK);
        frame.rect(x0, y, inner * full, 2.0 * u, BAR);
    }
    if let Some((gauges, on)) = gauges {
        for (i, g) in gauges.iter().enumerate() {
            let x = x0 + i as f32 * (wide + typeset::GAP * u);
            self::gauge(frame, g, on == Some(i), beside, [x, y + 9.0 * u, wide]);
        }
    }
    top + height
}

fn gauge(frame: &mut Frame, g: &Gauge, on: bool, beside: bool, [x, y, wide]: [f32; 3]) {
    let size = frame.text_size;
    let u = size / 8.0;
    let color = if g.good { GREEN } else { GOLD };
    frame.text(x, y, size, g.kind.0, if on { GOLD } else { INK });
    let (at, y) = if beside { (x + wide - render::ui::Font::DepartureMono.width(&g.value, size), y) } else { (x, y + typeset::BELOW * u) };
    frame.text(at, y, size, &g.value, if g.good { WHITE } else { GOLD });
    let y = y + size + 6.0 * u;
    frame.rect(x, y, wide, 4.0 * u, TRACK);
    let half = wide * RANGE / 2.0;
    let middle = x + wide / 2.0;
    frame.rect(middle - half, y, 2.0 * half, 4.0 * u, [GREEN[0], GREEN[1], GREEN[2], 0.45]);
    let at = (middle + g.place * half).clamp(x + 1.5 * u, x + wide - 1.5 * u);
    frame.rect(at - 1.5 * u, y - 3.0 * u, 3.0 * u, 10.0 * u, color);
}

/// TRY AGAIN in the middle, after a mistake.
pub(crate) fn try_again(frame: &mut Frame) {
    let size = frame.text_size;
    let u = size / 8.0;
    let again = tutorial::text("again", 0);
    let aw = render::ui::Font::DepartureMono.width(again, size) + 20.0 * u;
    let (x, y) = ((frame.size.0 as f32 - aw) / 2.0, frame.size.1 as f32 * 0.46);
    frame.rect(x, y, aw, size + 8.0 * u, GOLD);
    frame.text(x + 10.0 * u, y + 4.0 * u, size, again, INK_ON_GOLD);
}

/// Paused in the last step: a panel beside the menu that says RESUME
/// ends the tutorial with the autopilot on, and brackets on the RESUME
/// and TUTORIAL rows. With the touch controls it is at the foot of the
/// column, under the menu's rows.
fn draw_resume(app: &App, frame: &mut Frame) {
    let size = frame.text_size;
    let u = size / 8.0;
    let ([left, _, width, bottom], touch) = crate::pause::menu_place(app);
    let words = typeset::split(tutorial::text("resume", 0));
    let (panel_w, x, y) = if touch {
        (width - 24.0 * u, left + 12.0 * u, 0.0)
    } else {
        let w = (440.0 * u).min(frame.size.0 as f32 - left - width - 72.0 * u);
        (w, left + width + 36.0 * u, 120.0 * u)
    };
    if panel_w < 120.0 * u {
        return;
    }
    let inner = typeset::inner(panel_w, u);
    let (places, lines) = typeset::lay_out(&words, inner, size, u);
    let line = 16.0 * u;
    let height = 8.0 * u + line + 6.0 * u + lines as f32 * line + 10.0 * u;
    let y = if touch { bottom - height - 8.0 * u } else { y };
    for label in ["RESUME", tutorial::text("pause menu rows", 0)] {
        if let Some(r) = crate::pause::row_place(app, label) {
            bracket(frame, r, u);
        }
    }
    frame.rect(x, y, panel_w, height, PANEL);
    frame.rect(x, y, u, height, GOLD);
    let x0 = x + 12.0 * u;
    frame.text(x0, y + 12.0 * u, size, tutorial::text("panel", 0), GOLD);
    let y = y + 8.0 * u + line + 6.0 * u;
    for (word, &(wx, l)) in words.iter().zip(&places) {
        frame.text(x0 + wx, y + l as f32 * line + 4.0 * u, size, word.text, WHITE);
    }
}

/// The seconds after the end: the line that says well done,
/// over the picture; in lines where
/// the screen is narrow (`typeset::end_lines`).
fn draw_end(app: &App, frame: &mut Frame) {
    let size = frame.text_size;
    let u = size / 8.0;
    let text = tutorial::words("end", family(app)).unwrap_or_else(|| tutorial::text("end", 0));
    let font = render::ui::Font::DepartureMono;
    let lines = typeset::end_lines(text, frame.size.0 as f32, size, u);
    let w = lines.iter().map(|l| font.width(l, size)).fold(0.0, f32::max);
    let line = 16.0 * u;
    let (x, y) = ((frame.size.0 as f32 - w) / 2.0, frame.size.1 as f32 * 0.3);
    frame.rect(x - 8.0 * u, y - 5.0 * u, w + 16.0 * u, size + 10.0 * u + (lines.len() - 1) as f32 * line, SHADE);
    for (i, l) in lines.iter().enumerate() {
        frame.text((frame.size.0 as f32 - font.width(l, size)) / 2.0, y + i as f32 * line, size, l, GOLD);
    }
}

/// Whether the end's line shows: for `END` after a run ends.
fn ending(app: &App) -> bool {
    app.tutorial_end.is_some_and(|until| crate::platform::clock(&app.window) / 1000.0 < until)
}

/// How long the end's line shows, s.
const END: f64 = 4.0;

/// Whether the prompt shows now: not while anything else has the player,
/// nor where the tutorial cannot start.
fn offers(app: &App) -> bool {
    let busy = app.tutorial.is_some()
        || ending(app)
        || app.pause.is_some()
        || app.flight.actions.open
        || app.setup.is_some()
        || app.replay_hold
        || app.replay_waiting.is_some()
        || app.start.path.is_some()
        || app.start.settings.mode == Mode::Combat
        || app.combat.is_some()
        || crate::lesson::runs(app)
        || crate::lesson::ending(app)
        || app.flight.wreck.is_some();
    app.tutorial_offer && !busy && can_start(app)
}

/// The prompt: one quiet TUTORIAL chip where the panel goes, with the key
/// or the button that opens the menu whose row starts it too.
fn draw_offer(app: &App, frame: &mut Frame) {
    let (left, top, width, u) = place(app, frame, Some(typeset::band(false)));
    let size = frame.text_size;
    let family = family(app);
    let label = named_as(app, tutorial::words("first visit", family).unwrap_or_default(), family);
    let words = typeset::split(&label);
    let (places, _) = typeset::lay_out(&words, typeset::inner(width, u), size, u);
    let (w, h) = (row_width(&words, &places, size, u) + 20.0 * u, size + 14.0 * u);
    let x = left + (width - w) / 2.0;
    frame.rect(x, top, w, h, PANEL);
    frame.rect(x, top, 2.0 * u, h, GOLD);
    for (word, (at, _)) in words.iter().zip(&places) {
        self::word(frame, word, x + 10.0 * u + at, top + 7.0 * u, INK);
    }
    app.tutorial_hits.borrow_mut().push(([x, top, w, h], Hit::Offer));
}

/// How wide words laid out in one line are.
fn row_width(words: &[typeset::Word], places: &[(f32, usize)], size: f32, u: f32) -> f32 {
    let font = render::ui::Font::DepartureMono;
    words.last().zip(places.last()).map_or(0.0, |(word, (x, _))| x + font.width(word.text, size) + if word.cap { 8.0 * u } else { 0.0 })
}

/// How far down the picture the panel of a running tutorial can go,
/// renderer pixels: other words go below it.
pub(crate) fn below(app: &App, frame: &Frame) -> f32 {
    if app.tutorial.is_none() {
        return 0.0;
    }
    let (_, top, _, u) = place(app, frame, Some(typeset::card_band()));
    top + (typeset::card_band() - typeset::TOP + 6.0) * u
}

/// The same for a lesson's panel (`panel`), whose band is the tallest that
/// it can be: with its gauges it has no title.
pub(crate) fn panel_below(app: &App, frame: &Frame) -> f32 {
    let (_, top, _, u) = place(app, frame, Some(typeset::band(true)));
    top + (typeset::band(true) - typeset::TOP + 6.0) * u
}

/// A word of a sentence, or a control's name in its keycap.
fn word(frame: &mut Frame, word: &typeset::Word, x: f32, y: f32, color: [f32; 4]) {
    let size = frame.text_size;
    let u = size / 8.0;
    if !word.cap {
        return frame.text(x, y, size, word.text, color);
    }
    let cw = render::ui::Font::DepartureMono.width(word.text, size) + 8.0 * u;
    let (top, bottom) = (y - 3.0 * u, y + size + 3.0 * u);
    for [a, b] in [[[x, top], [x + cw, top]], [[x, bottom], [x + cw, bottom]], [[x + u / 2.0, top], [x + u / 2.0, bottom]], [[x + cw - u / 2.0, top], [x + cw - u / 2.0, bottom]]] {
        frame.line(a, b, u, CAP);
    }
    frame.text(x + 4.0 * u, y, size, word.text, color);
}

/// A rectangle's edge, `t` thick, inside it.
fn outline(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, t: f32, color: [f32; 4]) {
    frame.rect(x, y, w, t, color);
    frame.rect(x, y + h - t, w, t, color);
    frame.rect(x, y, t, h, color);
    frame.rect(x + w - t, y, t, h, color);
}

/// A target's place now, renderer pixels as [left, top, width, height];
/// None where it is not on the screen.
fn target(app: &App, view: &render::View, frame: &Frame, t: tutorial::Target) -> Option<[f32; 4]> {
    use tutorial::Target::*;
    // A control by name, or None for the stick's pad.
    let touch = |control: Option<input::touch::Control>| -> Option<[f32; 4]> {
        let (_, css, _) = crate::touch::panel(app)?;
        let k = frame.size.0 as f32 / css as f32;
        let layout = crate::touch::layout(app)?;
        let r = match control {
            None => layout.pad(input::touch::Side::Left)?,
            Some(c) => layout.controls.iter().find(|(_, x, _)| *x == c).map(|&(_, _, r)| r)?,
        };
        Some([r.left as f32 * k, r.top as f32 * k, r.width() as f32 * k, r.height() as f32 * k])
    };
    match t {
        Stick => touch(None),
        Brake => touch(Some(input::touch::Control::Brake)),
        Power => touch(Some(input::touch::Control::Throttle)).or_else(|| crate::pause::readout(app, "thr")),
        Yaw => touch(Some(input::touch::Control::Yaw)),
        TrimUp => touch(Some(input::touch::Control::Down)),
        TrimDown => touch(Some(input::touch::Control::Up)),
        FlapsDown => touch(Some(input::touch::Control::Right)),
        FlapsUp => touch(Some(input::touch::Control::Left)),
        Act => touch(Some(input::touch::Control::Actions)),
        Autopilot => crate::pause::readout(app, "ap"),
        Menu => touch(Some(input::touch::Control::Pause)),
        Readout(id) => crate::pause::readout(app, id),
        Elevator => part(app, view, frame, "elevator", 0.0),
        AileronLeft => part(app, view, frame, "aileron", -1.0),
        AileronRight => part(app, view, frame, "aileron", 1.0),
        Rudder => part(app, view, frame, "rudder", 0.0),
        Horizon => horizon(view, frame),
    }
}

/// Where a point of the world is in the picture, renderer pixels; None
/// behind the camera. `from_camera` is the point less the camera's place.
fn project(view: &render::View, frame: &Frame, from_camera: glam::DVec3) -> Option<[f32; 2]> {
    let c = view.camera_rot.conjugate() * from_camera.as_vec3();
    if c.z > -0.1 {
        return None;
    }
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    let f = h / 2.0 / (view.fov_y / 2.0).tan();
    Some([w / 2.0 + c.x / -c.z * f, h / 2.0 - c.y / -c.z * f])
}

/// The box round the aircraft's parts moved by `control`, as they are
/// posed: all of them, or with `side` -1 or 1 those on the left or the
/// right of the model's middle.
fn part(app: &App, view: &render::View, frame: &Frame, control: &str, side: f32) -> Option<[f32; 4]> {
    if !view.aircraft_drawn {
        return None;
    }
    let model = &app.visual.model;
    let roots: Vec<usize> = (0..model.nodes.len())
        .filter(|&n| model.nodes[n].articulation.as_ref().is_some_and(|a| a.control == control))
        .filter(|&n| side == 0.0 || view.aircraft_nodes[n].transform_point3(glam::Vec3::ZERO).x * side > 0.0)
        .collect();
    let to_aircraft = view.aircraft_pos - view.camera_pos;
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for n in (0..model.nodes.len()).filter(|&n| roots.iter().any(|&r| model::is_within(model, n, r))) {
        let pose = view.aircraft_nodes[n];
        for corner in model::triangles(model, n).flatten() {
            let at = view.aircraft_rot * pose.transform_point3(corner);
            let [x, y] = project(view, frame, to_aircraft + at.as_dvec3())?;
            (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]);
        }
    }
    (lo[0] < hi[0]).then(|| [lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]])
}

/// A band across the picture where the horizon is, ahead of the camera.
fn horizon(view: &render::View, frame: &Frame) -> Option<[f32; 4]> {
    let up = view.camera_pos.normalize();
    let ahead = (view.camera_rot * glam::Vec3::NEG_Z).as_dvec3();
    let level = (ahead - up * ahead.dot(up)).normalize_or_zero();
    let [_, y] = project(view, frame, level * 10_000.0)?;
    let (w, u) = (frame.size.0 as f32, frame.text_size / 8.0);
    (y > 0.0 && y < frame.size.1 as f32).then(|| [20.0 * u, y - 7.0 * u, w - 40.0 * u, 14.0 * u])
}

/// Corners round a target, as the canvas's: seven font pixels long,
/// four out from it, gold over a dark edge.
fn bracket(frame: &mut Frame, [x, y, w, h]: [f32; 4], u: f32) {
    let (o, k) = (4.0 * u, 7.0 * u);
    let (l, t, r, b) = (x - o, y - o, x + w + o, y + h + o);
    let (kx, ky) = (k.min((r - l) / 2.0), k.min((b - t) / 2.0));
    let strokes = [
        [[l, t + ky], [l, t]], [[l, t], [l + kx, t]],
        [[r - kx, t], [r, t]], [[r, t], [r, t + ky]],
        [[r, b - ky], [r, b]], [[r, b], [r - kx, b]],
        [[l + kx, b], [l, b]], [[l, b], [l, b - ky]],
    ];
    for (width, color) in [(4.0 * u, SHADE), (2.0 * u, GOLD)] {
        for [a, c] in strokes {
            frame.line(a, c, width, color);
        }
    }
}

/// What a pointer can hit of the tutorial's: the intro's rows, a
/// card, and the prompt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Start,
    Skip,
    Next,
    Offer,
}

/// The tutorial's rows on the Paused screen: TUTORIAL, which starts it;
/// while it runs, its step (left and right go to the one before or
/// after, OK starts it again) and END TUTORIAL.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Start,
    Step,
    End,
}

/// The flight the player had before a tutorial started in it.
pub struct Before {
    flight: crate::flight::Flight,
    mode: Mode,
    combat: Option<combat::Combat>,
    site: session::airport::Site,
    code: String,
    airport: session::airport::Airport,
    runway: String,
    placing: Option<crate::Placing>,
}

/// Whether a tutorial can start in this flight: always in the page,
/// which loads itself again for another aircraft; natively, in the 172.
fn can_start(app: &App) -> bool {
    cfg!(target_arch = "wasm32") || flies_the_172(app)
}

fn flies_the_172(app: &App) -> bool {
    app.entries[app.entry].id == "c172sp"
}

/// The Paused screen's tutorial rows, with their labels.
pub fn rows(app: &App) -> Vec<(String, Row)> {
    match &app.tutorial {
        None if can_start(app) => vec![(tutorial::text("pause menu rows", 0).to_string(), Row::Start)],
        None => Vec::new(),
        Some(run) => {
            let (n, of) = tutorial::count(run.progress.step, run.family);
            let step = tutorial::text("pause menu rows", 1).replace("{n}", &n.to_string()).replace("{of}", &of.to_string());
            vec![(step, Row::Step), (tutorial::text("pause menu rows", 2).to_string(), Row::End)]
        }
    }
}

/// A tutorial row chosen.
pub fn activate(app: &mut App, row: Row) {
    match (row, app.tutorial) {
        (Row::Start, None) => start(app, 0),
        (Row::Step, Some(run)) => go(app, run.progress.step),
        (Row::End, Some(_)) => end(app),
        _ => {}
    }
}

/// Left or right on the step's row: the step before or after it.
pub fn step_by(app: &mut App, up: bool) {
    let Some(run) = app.tutorial else { return };
    let to = if up { tutorial::next(run.progress.step, run.family) } else { tutorial::previous(run.progress.step, run.family) };
    if let Some(step) = to {
        go(app, step);
    }
}

/// The tutorial at `step`, from its place, once the ground there has
/// come.
fn go(app: &mut App, step: usize) {
    crate::place_for_now(app, crate::Placing::Runway(crate::flight::Runway::LinedUp));
    app.tutorial = Some(tutorial::begin(step, family(app)));
    app.tutorial_focus = 0;
}

/// The tutorial started in this flight, at `step`: the 172 at Palo Alto
/// 31, calm, at noon, the flight before it kept for its end. In the page
/// with another aircraft, the page loads itself again with the tutorial
/// in its address.
pub fn start(app: &mut App, step: usize) {
    let name = STEPS[step].name.to_string();
    if !flies_the_172(app) {
        #[cfg(target_arch = "wasm32")]
        {
            app.start.settings.mode = Mode::Free;
            app.start.settings.tutorial = Some(name);
            crate::remember(app, &[]);
            let _ = app.window.location().reload();
        }
        return;
    }
    let mut asked = app.start.clone();
    asked.settings.tutorial = Some(name);
    let flown = crate::start::flown(&asked);
    let Ok(chosen) = crate::start::chosen(&flown, &app.home, None, None) else { return };
    let before = Before { flight: app.flight, mode: app.start.settings.mode, combat: app.combat.take(), site: app.site.clone(), code: app.code.clone(), airport: app.airport.clone(), runway: app.runway.clone(), placing: app.placing };
    app.tutorial_before.get_or_insert(before);
    app.start.settings.mode = Mode::Free;
    let utc = crate::start::utc(&flown, crate::platform::utc_ms() / 1000.0);
    let weather = flown.settings.weather();
    app.site = chosen.site;
    app.code = chosen.code;
    app.airport = chosen.airport;
    app.runway = chosen.runway;
    app.flight.weather = weather;
    app.flight.utc = utc;
    app.flight.camera = crate::flight::Camera::Chase;
    app.flight.paused = false;
    app.renderer.set_atmosphere(&crate::render_atmosphere(&app.atmosphere, &weather));
    app.renderer.set_stars(&crate::render_stars(&app.stars, utc));
    go(app, step);
}

/// The tutorial ended by the player: SKIP or END TUTORIAL. The flight
/// before it comes back where it started in one; from an address, the
/// flight goes on as it is.
pub fn end(app: &mut App) {
    app.tutorial = None;
    app.tutorial_chosen = false;
    if let Some(b) = app.tutorial_before.take() {
        app.renderer.set_atmosphere(&crate::render_atmosphere(&app.atmosphere, &b.flight.weather));
        app.renderer.set_stars(&crate::render_stars(&app.stars, b.flight.utc));
        app.flight = crate::flight::Flight { paused: false, ..b.flight };
        app.start.settings.mode = b.mode;
        app.combat = b.combat;
        app.site = b.site;
        app.code = b.code;
        app.airport = b.airport;
        app.runway = b.runway;
        (app.placing, app.beginning) = (b.placing, None);
        app.start.settings.tutorial = None;
        crate::remember(app, &[]);
    } else {
        stay(app);
        app.start.settings.tutorial = None;
        crate::remember(app, &PLACE);
    }
}

fn on_intro(app: &App) -> bool {
    app.pause.is_none() && app.tutorial.is_some_and(|r| r.progress.step == 0 && !r.ended)
}

/// Whether a card is on the screen, over a flight that stands still.
pub(crate) fn stands(app: &App) -> bool {
    app.tutorial.is_some_and(|r| r.stands())
}

fn on_card(app: &App) -> bool {
    app.pause.is_none() && stands(app)
}

/// The intro's row chosen: START goes on to the first step; SKIP ends.
fn choose(app: &mut App) {
    if app.tutorial_focus == 0 {
        app.tutorial_chosen = true;
    } else {
        end(app);
    }
}

/// A key on the intro: up and down move between START and SKIP, Enter or
/// Space chooses. Enter on a card goes on. True where the key was the
/// tutorial's.
pub fn key(app: &mut App, code: &str) -> bool {
    if on_card(app) && matches!(code, "Enter" | "NumpadEnter") {
        app.tutorial_chosen = true;
        return true;
    }
    if !on_intro(app) {
        return false;
    }
    match code {
        "ArrowUp" | "ArrowDown" | "KeyW" | "KeyS" => app.tutorial_focus = 1 - app.tutorial_focus.min(1),
        "Enter" | "NumpadEnter" | "Space" => choose(app),
        _ => return false,
    }
    true
}

/// A gamepad on the intro: the d-pad moves, A chooses. True while the
/// intro shows, so that no button flies meanwhile. On a card the button
/// that chooses goes on when it is let go: it is also the brakes, and the
/// flight then goes on without them. All others do what they do in flight.
pub fn pads(app: &mut App) -> bool {
    let card = on_card(app);
    app.tutorial_pressed &= card;
    if !card && !on_intro(app) {
        return false;
    }
    let Some(pad) = &app.pads.pad else { return !card };
    if pad.id == input::touch::ID || pad.id == input::mouse::ID {
        return !card;
    }
    let pressed = |f: input::Function| {
        input::gamepad::menu_held(pad, f) && !app.pads.before.as_ref().is_some_and(|p| input::gamepad::menu_held(p, f))
    };
    let (up, down, a) = (pressed(input::Function::Up), pressed(input::Function::Down), pressed(input::Function::Select));
    if card {
        app.tutorial_chosen |= app.tutorial_pressed && !input::gamepad::menu_held(pad, input::Function::Select);
        app.tutorial_pressed = a || (app.tutorial_pressed && !app.tutorial_chosen);
        return false;
    }
    if up || down {
        app.tutorial_focus = 1 - app.tutorial_focus.min(1);
    }
    if a {
        choose(app);
    }
    true
}

/// A pointer at (x, y), renderer pixels, on a row of the intro, a card, or
/// the prompt. True where it was.
pub fn point(app: &mut App, x: f32, y: f32) -> bool {
    if app.pause.is_some() {
        return false;
    }
    let hit = app.tutorial_hits.borrow().iter().find(|([l, t, w, h], _)| x >= *l && x <= l + w && y >= *t && y <= t + h).map(|(_, hit)| *hit);
    match hit {
        Some(Hit::Start) if on_intro(app) => {
            app.tutorial_focus = 0;
            choose(app);
        }
        Some(Hit::Skip) if on_intro(app) => {
            app.tutorial_focus = 1;
            choose(app);
        }
        Some(Hit::Next) if on_card(app) => app.tutorial_chosen = true,
        Some(Hit::Offer) if offers(app) => start(app, 0),
        _ => return false,
    }
    true
}

/// Whether this visit has the prompt: on a page that starts at an address
/// that says no date or time, for a player who has not completed the
/// tutorial. Every test's page and gallery scene says when it is
/// (`app/tests/page.rs`), so none shows the prompt unless it asks for it
/// with `offer`.
pub fn offer(window: &crate::platform::Window, start: &Start) -> bool {
    let plain = start.settings.date.is_none() && start.settings.time.is_none() && !start.driven && !start.bare;
    (plain || start.offer) && !crate::gamepad::saved_tutorial(window)
}

/// Where the prompt or a card was last drawn, renderer pixels, for the tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn tapped(app: &App) -> Option<[f32; 4]> {
    app.tutorial_hits.borrow().iter().find(|(_, hit)| matches!(hit, Hit::Offer | Hit::Next)).map(|(at, _)| *at)
}
