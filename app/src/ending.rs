//! The end of a flight on the page: `session::ending` says how far its
//! crash has been shown, and `session::cause` why it ended. This draws the
//! cause over the picture, and gives the synthesiser the low hit.

use combat::Combat;
use render::ui::{Font, Frame};
use session::airport::Site;
use session::cause::{self, Cause, Met};
use session::ending::Wreck;
use session::flight::Flight;
use sim::{Aircraft, Earth};

use crate::App;

const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];
const RED: [f32; 3] = [1.0, 0.36, 0.25];
const BAND: [f32; 4] = [0.01, 0.015, 0.022, 0.55];

/// Runways within so far of a crash are looked at, nautical miles: those
/// of the largest airport, from its middle.
const ABOUT: f64 = 5.0;

/// How long the cause waits for the index of airports, s.
const WAITS: f64 = 4.0;

/// The flight after a frame that `before` began, its crash shown if it has
/// crashed. `flown`: its state before the round had its part.
pub(crate) fn after(ac: &Aircraft, earth: &Earth, before: &Flight, flown: &sim::State, flight: &Flight, combat: Option<&Combat>) -> Flight {
    let met = combat.filter(|_| flight.wreck.is_none() && !flown.crashed).and_then(|c| match c.struck {
        true if c.hurt < 1.0 => Some(Met::Aircraft),
        struck => (struck || !c.wounds.is_empty()).then_some(Met::Rounds),
    });
    session::ending::after(ac, earth, before, flown, flight, met)
}

/// The crash that is shown now: not behind a menu.
pub(crate) fn shown(app: &App) -> Option<Wreck> {
    app.flight.wreck.filter(|_| app.pause.is_none())
}

/// Finds the cause once, before it is said. The runways about the place are
/// in the index of airports, which is asked for as the aircraft crashes.
pub(crate) fn settle(app: &mut App) {
    let Some(wreck) = app.flight.wreck else {
        (app.cause, app.cause_asked) = (None, false);
        return;
    };
    if !std::mem::replace(&mut app.cause_asked, true) {
        crate::pause::ask_index(app);
    }
    if app.cause.is_some() || wreck.says() == 0.0 || (app.index_asked && wreck.since < WAITS) {
        return;
    }
    let at = sim::geodesy::from_ecef(app.flight.state.pos);
    let near = app.index.as_ref().map(|index| index.within_radius_nm(at, ABOUT)).unwrap_or_default();
    let known = near.into_iter().map(|(entry, _)| entry.airport()).chain([app.airport.clone()]);
    let runways: Vec<Site> = known.flat_map(|airport| airport.takeoffs().into_iter().map(|(_, site)| site).collect::<Vec<_>>()).collect();
    app.cause = Some(cause::cause(&app.flight.past, &runways));
}

/// The code that is on the picture, for a test.
pub(crate) fn said(app: &App) -> Option<&'static str> {
    app.flight.wreck.filter(|wreck| wreck.says() > 0.0).and(app.cause).map(Cause::code)
}

/// The word on the picture: the code as a verb in the past. The one that is
/// no category is a verb already.
fn word(cause: Cause) -> String {
    match cause {
        Cause::Splashed => cause.code().into(),
        _ => format!("{}'ED", cause.code()),
    }
}

/// How wide the longest of them is, one high.
fn widest() -> f32 {
    Cause::ALL.into_iter().map(|cause| Font::DepartureMono.width(&word(cause), 1.0)).fold(0.0, f32::max)
}

/// The cause's size, of the text's, and the band behind it: its top and its
/// height.
fn band(size: (u32, u32), ts: f32) -> (f32, f32, f32) {
    let (w, h) = (size.0 as f32, size.1 as f32);
    // The longest there is. Whole pixels of the font.
    let most = (0.17 * h).min(0.9 * w / widest());
    let letters = (most / ts).floor().max(2.0) * ts;
    let height = 1.7 * letters;
    (letters, ((h - height) / 2.0).round(), height.round())
}

/// Where the line under the band is, and in Air Combat the round's result.
pub(crate) fn under(size: (u32, u32), ts: f32) -> f32 {
    let (_, top, height) = band(size, ts);
    top + height + 2.0 * ts
}

/// Whether a pointer at (x, y), renderer pixels, is on the band or on the
/// line under it.
pub(crate) fn holds(app: &App, x: f32, y: f32) -> bool {
    let (size, ts) = (app.renderer.size(), crate::pause::text_size(app));
    let (_, top, _) = band(size, ts);
    (x / size.0 as f32 - 0.5).abs() < 0.3 && (top..under(size, ts) + 4.0 * ts).contains(&y)
}

/// The cause across the picture, and under it how to fly again (a round of
/// Air Combat has its result there).
pub(crate) fn draw(app: &App, frame: &mut Frame) {
    let Some(wreck) = shown(app) else { return };
    let (w, ts) = (frame.size.0 as f32, frame.text_size);
    let (letters, top, height) = band(frame.size, ts);
    let font = Font::DepartureMono;
    let there = wreck.says() as f32;
    if let Some(code) = app.cause.map(word).filter(|_| there > 0.0) {
        frame.rect(0.0, top, w, height, [BAND[0], BAND[1], BAND[2], BAND[3] * there]);
        let y = top + (height - letters) / 2.0;
        frame.text(((w - font.width(&code, letters)) / 2.0).round(), y.round(), letters, &code, [RED[0], RED[1], RED[2], there]);
    }
    let line = app.hud.text("warning");
    if app.combat.is_none() {
        for (i, line) in crate::air_combat::broken(&lang::say(line), 2.0 * ts, w).iter().enumerate() {
            let (x, y, off) = ((w - font.width_said(line, 2.0 * ts)) / 2.0, under(frame.size, ts) + i as f32 * 2.75 * ts, ts / 4.0);
            frame.said(x + off, y + off, 2.0 * ts, line, [0.01, 0.02, 0.03, 0.6]);
            frame.said(x, y, 2.0 * ts, line, GOLD);
        }
    }
}

/// What is heard, with the low hit as the cause is on the picture, and the
/// world fading.
pub(crate) fn heard(flight: &Flight, found: Option<Cause>, blasts: sound::Blasts) -> sound::Blasts {
    let Some(wreck) = flight.wreck else { return blasts };
    sound::Blasts { knells: if found.is_some() && wreck.says() > 0.0 { 1.0 } else { 0.0 }, hush: wreck.hush(), ..blasts }
}
