//! The first-flight tutorial: one flight in the 172 from Palo Alto's runway
//! 31 to San Carlos's 30. After the take-off come the ideas of flight at
//! `HIGH`: trim, speed and height, slow flight, a stall and its recovery,
//! and flaps; then the way down to a straight-in final, the landing and the
//! stop. On that way a coach says what to do better (`crate::arrival`), and
//! an approach that is not stable becomes a go-around and another try. Each step
//! shows one sentence and ends when the learner does what it says; reading
//! alone never ends a step. The sentence changes as soon as a part of what
//! it says is done (`Progress::phase`).
//!
//! A step can begin with cards: one idea each, over a flight that stands
//! still until the learner goes on. No card has a time limit.
//!
//! - `STEPS` is the steps as data: what each holds, where it starts,
//!   what ends it and what sends the learner back to its start.
//! - The words come from `tutorial.md`, next to this file, which the
//!   build reads (`SCRIPT`). Its format is at its top.
//! - `frame` runs the tutorial one frame: the page's own `flight::tick`,
//!   then `advance`, then the step's hold. The page, the native program
//!   and the tests call it.
//! - `place` makes the flight a step starts from. A mistake, a step
//!   chosen from the menu and `tutorial=<name>` in the address all start
//!   a step there.
//!
//! Nothing here draws or reads a device. Units are SI unless a name says
//! otherwise.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use input::Inputs;
use sim::Controls;
use sim::geodesy::Geodetic;

use crate::airport::Site;
use crate::arrival::{Advice, Arrival, Coach};
use crate::flight::{self, Flight};
use crate::pilot::{self, Seen, World, see, turned};
use crate::trimming;

const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;

/// The script: every string the learner sees, per device family.
pub const SCRIPT: &str = include_str!("tutorial.md");

/// The kind of input the learner flies with: it chooses the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    Keys,
    Mouse,
    Pad,
    /// A joystick (`input::joystick`).
    Stick,
    Touch,
}

/// One `## <id> <name>` section of the script, its lines in order as
/// (kind, words): kind is `keys`, `mouse`, `pad`, `stick`, `touch` or `text`.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: String,
    pub name: String,
    pub lines: Vec<(String, String)>,
}

/// Reads a script. Lines other than headings and words are notes for the
/// editor and are not read.
pub fn parse(text: &str) -> Result<Vec<Section>, String> {
    let mut sections: Vec<Section> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if let Some(heading) = line.strip_prefix("## ") {
            let (id, name) = heading.split_once(' ').unwrap_or((heading, ""));
            if sections.iter().any(|s| s.id == id) {
                return Err(format!("line {}: a second section {id}", n + 1));
            }
            sections.push(Section { id: id.to_string(), name: name.to_string(), lines: Vec::new() });
            continue;
        }
        let Some((kind, words)) = line.split_once(": ") else { continue };
        if !matches!(kind, "keys" | "mouse" | "pad" | "stick" | "touch" | "text") {
            continue;
        }
        let Some(section) = sections.last_mut() else {
            return Err(format!("line {}: words before the first section", n + 1));
        };
        section.lines.push((kind.to_string(), words.to_string()));
    }
    Ok(sections)
}

/// The script this program was built with.
pub fn script() -> &'static [Section] {
    static SECTIONS: OnceLock<Vec<Section>> = OnceLock::new();
    SECTIONS.get_or_init(|| parse(SCRIPT).expect("tutorial.md"))
}

/// The section `id`: its id, or its whole heading where the heading has
/// no number (`intro choices`).
fn section(id: &str) -> &'static Section {
    script().iter().find(|s| s.id == id || format!("{} {}", s.id, s.name) == id).unwrap_or_else(|| panic!("tutorial.md has no section {id}"))
}

/// The words of a step for a family, or None where the family does not
/// see it.
pub fn words(id: &str, family: Family) -> Option<&'static str> {
    said(section(id), family)
}

/// The words of a section for a family, if it has any. One with one `text`
/// line has the same words for all.
pub fn said(section: &Section, family: Family) -> Option<&str> {
    let kind = match family {
        Family::Keys => "keys",
        Family::Mouse => "mouse",
        Family::Pad => "pad",
        Family::Stick => "stick",
        Family::Touch => "touch",
    };
    let lines = &section.lines;
    let line = lines.iter().find(|(k, _)| k == kind).or_else(|| lines.iter().find(|(k, _)| k == "text"))?;
    (line.1 != "(not shown)").then_some(line.1.as_str())
}

/// The cards a step begins with, in order: the `text` lines of the section
/// with a `w` after the step's id.
pub fn cards(id: &str) -> impl Iterator<Item = &'static str> + use<> {
    let own = format!("{id}w");
    script().iter().filter(move |s| s.id == own).flat_map(|s| &s.lines).map(|(_, words)| words.as_str())
}

/// The section of a step that begins with less power, for one whose throttle is
/// closed already: that with an `x` after the step's id.
pub fn closed(id: &str) -> Option<&'static Section> {
    script().iter().find(|s| s.id.strip_suffix('x') == Some(id))
}

/// The sections that a step's sentence is from: its own, then those with a
/// letter after its id, one for each phase of the step from the second on.
pub fn sections(id: &'static str) -> impl Iterator<Item = &'static Section> {
    ["", "b", "c", "d", "e"].into_iter().filter_map(move |letter| script().iter().find(|s| s.id.strip_prefix(id) == Some(letter)))
}

/// What a run says now to its family: its card, or its step's sentence.
/// The coach's advice takes the sentence's place.
pub fn sentence(run: &Run) -> Option<String> {
    let id = STEPS[run.progress.step].id;
    if let Some(card) = run.card {
        return cards(id).nth(card).map(str::to_string);
    }
    let coach = &run.progress.coach;
    if let Some(advice) = coach.said.advice {
        return words(advice.section(), run.family).map(|w| w.replace("{hdg}", &heading(coach.heading)).replace("{thr}", &format!("{:.0}", coach.power * 100.0)));
    }
    if let Some(section) = closed(id).filter(|_| run.progress.closed && run.progress.phase == 0) {
        return said(section, run.family).map(str::to_string);
    }
    let all: Vec<_> = sections(id).filter_map(|s| said(s, run.family)).collect();
    all.get(run.progress.phase).or(all.first()).map(|w| w.replace("{hdg}", &heading(coach.heading)))
}

/// A heading as HDG shows it, to 5 degrees.
pub fn heading(rad: f64) -> String {
    let n = (rad.to_degrees() / 5.0).round() * 5.0;
    format!("{:03.0}", if n.rem_euclid(360.0) == 0.0 { 360.0 } else { n.rem_euclid(360.0) })
}

/// The `n`th `text` line of a section.
pub fn text(id: &str, n: usize) -> &'static str {
    section(id).lines.iter().filter(|(k, _)| k == "text").nth(n).map(|(_, w)| w.as_str()).unwrap_or_else(|| panic!("tutorial.md: {id} has no text {n}"))
}

/// What the tutorial holds while a step runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// The flight stands still, as under a menu.
    Held,
    /// The flight runs on its parking brake with the throttle closed:
    /// only the control surfaces move.
    Parked,
    /// The flight as it is.
    Live,
}

/// Where a step starts, flown there by `pilot`: on Palo Alto's runway 31 or
/// straight out along it, over the practice area, or on the way to San
/// Carlos's runway 30.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// On the runway on its parking brake, the flaps up.
    Runway,
    /// Rolling along the centre line at full power at this airspeed, kt.
    Rolling { knots: f64 },
    /// Climbing at full power, this high above the runway, ft.
    Climbing { feet: f64 },
    /// Level over `PRACTICE` this high above sea level, ft, at `CRUISE` on the
    /// power that holds it, with the trim this much nose up of where it holds
    /// it.
    Cruise { feet: f64, off: f64 },
    /// As `Cruise` at `HIGH`, the autopilot engaged.
    Holding,
    /// From `Cruise`, the throttle closed, slowed to this in level flight, kt.
    Slow { knots: f64 },
    /// From `Slow`, pulled into a stall.
    Stalled,
    /// Level at `HIGH` where the practice ends, `LEAVES`.
    Inbound,
    /// On final for San Carlos this far from the threshold, m, on the
    /// way down, at this airspeed, kt, the flap lever here.
    Final { out: f64, knots: f64, flaps: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    Pitch,
    Roll,
    Yaw,
}

/// What ends a step: read from the flight, never from a button but the
/// intro's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    /// START chosen.
    Chosen,
    /// The control past this fraction of its travel, each way.
    BothWays(Axis, f64),
    /// `times` taps: each a press of the control let go before its force
    /// passes `most` of full. Or, so that no learner stays in the step,
    /// `presses` presses of any length, or `for_s` seconds in the step
    /// after one press. A longer press does not count as a tap, and
    /// is never a mistake.
    Taps { axis: Axis, times: u32, most: f64, presses: u32, for_s: f64 },
    /// The brakes held for this long, s.
    Brakes(f64),
    /// The brakes let go and the throttle at this fraction or more.
    Power(f64),
    /// The airspeed at this, kt.
    Ias(f64),
    /// Every wheel off the ground for this long, s.
    Airborne(f64),
    /// This high above the runway, ft.
    Height(f64),
    /// A bank past `bank` degrees, the heading `by` degrees or more
    /// from where the step began, either way, then the wings within
    /// `level` degrees of level. A phase for each.
    Turned { bank: f64, by: f64, level: f64 },
    /// This high above the runway or higher, ft, the vertical speed
    /// within `vs_fpm` of level for `for_s` seconds.
    Level { height: f64, vs_fpm: f64, for_s: f64 },
    /// The nose held level against the trim, then the trim moved until no
    /// force is needed, then the control let go and the aircraft level within
    /// `vs_fpm` and at its speed within `knots` for `for_s` seconds. From the
    /// second minute in the step on, more is near enough, so that no learner
    /// stays in it.
    Trimmed { vs_fpm: f64, knots: f64, for_s: f64 },
    /// The airspeed down to `slow`, then up to `fast`, kt.
    Traded { slow: f64, fast: f64 },
    /// The throttle closed, then the airspeed down to this, kt.
    Slowed(f64),
    /// The wing stalled for this long, s.
    Stalled(f64),
    /// The wing not stalled, then the throttle open, then this airspeed or
    /// more, kt, and a vertical speed of `vs_fpm` or more, for `for_s`
    /// seconds; then in trim (`TRIMS`).
    Recovered { knots: f64, vs_fpm: f64, for_s: f64 },
    /// The airspeed at `below` or less, kt, then the flap lever a notch or
    /// more down for `for_s` seconds and until in trim (`TRIMS`), then up and
    /// in trim again.
    Flaps { below: f64, for_s: f64 },
    /// The autopilot engaged. The second phase is of a learner whose short
    /// press opened the Aircraft Actions list.
    Autopilot,
    /// Paused, then resumed.
    PausedThenResumed,
    /// The autopilot off, then the throttle at `EASED` or less, for the words;
    /// and on final: near its centre line, along it, and no farther than this
    /// from the threshold, m.
    Joined(f64),
    /// The airspeed at `below` or less, kt, then the flap lever at `flaps` or
    /// lower, then the airspeed at `then` or less, or `by` m to go.
    Slower { below: f64, flaps: f64, then: f64, by: f64 },
    /// The airspeed at `below` or less, kt, then the flaps down, then this
    /// high above the runway, ft. The height alone also does.
    Down { below: f64, feet: f64 },
    /// Low over the runway, the throttle closed, then the wheels on it.
    Landed,
    /// On the wheels, the throttle closed, then standing.
    Stopped,
    /// Full power, the flaps up a step, `feet` above the runway, then the
    /// flaps up.
    Around { feet: f64 },
}

/// What sends the learner back to the step's start: only what ends the
/// flight. Imprecision is never a mistake.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mistake {
    /// On the wheels with the aircraft's centre past the pavement's
    /// edge, or past the runway's far end: one main wheel on the grass,
    /// where the take-off roll cannot go on.
    OffRunway,
    /// The wing stalled for this long, s: a stall not recovered.
    Stall(f64),
    /// Less than this above the ground, ft.
    Low(f64),
    /// On the wheels, but not on San Carlos's runway.
    Missed,
    /// Crashed: the hull on the ground (a tail strike too) or a wheel
    /// broken (`sim::ground`).
    Crash,
}

/// The taps step 01K asks for. A held key builds to full force in 2/3 s
/// and a released one loses it in 1/3 s (`input`). A tap counts when it
/// is let go before full force: at most 2/3 s held and 2/3 s to fall
/// back, so three take 4 s at the most. Six presses of any length, or
/// 12 s in the step once a press has been seen, also end it.
pub const TAPS: u32 = 3;

/// The altitude step 10 is made for, ft above sea level. It is done at any
/// height from `SENSIBLE` up.
pub const LEVEL: f64 = 1000.0;

/// The altitude of the steps on trim, speed and the stall, ft above sea
/// level: 2,000 above `FLOOR`, for a learner who dives out of the stall, and
/// under the Class B airspace of San Francisco, whose floor is 4,000 ft over
/// all of the practice (Area I, 83 FR 26568, 8 June 2018).
pub const HIGH: f64 = 3500.0;

/// Where those steps start, degrees, and the heading, degrees true: over
/// the salt ponds south of the Dumbarton Bridge's east end. Nobody lives
/// there, the ground is flat, and it leads on towards the final for San
/// Carlos.
const PRACTICE: (f64, f64, f64) = (37.500, -122.065, 215.0);

/// Where they end, about, with the same heading.
const LEAVES: (f64, f64) = (37.470, -122.091);

/// San Carlos's runway 30 as the FAA publishes it (NASR, `third_party/faa_nasr`,
/// cycle of 26 November 2026): fixed-wing traffic on the right, the pattern
/// at 800 ft above sea level, the slope of the VASI 3.00 degrees, 25 ft over
/// the threshold.
const TRAFFIC: f64 = 1.0;
const PATTERN: f64 = 800.0;
const SLOPE: f64 = 3.0;
const CROSSING: f64 = 25.0;

/// The runway that the flight ends on, of the airport `KSQL`.
pub const LANDS: (&str, &str) = ("KSQL", "30");

/// The places whose ground must be known before a step can start at its
/// place: `to`, where one starts on the final to it.
pub fn ground(step: usize, to: &Site) -> Vec<Geodetic> {
    let Place::Final { out, .. } = STEPS[step].from else { return Vec::new() };
    let ends = [-to.length / 2.0, to.length / 2.0];
    ends.into_iter().chain([-to.length / 2.0 - out, -to.length / 2.0 - out / 2.0]).map(|along| to.on_centreline(along)).collect()
}

/// The way to it. `to` is that runway.
pub fn arrival(world: &World, to: &Site) -> Arrival {
    let field = field(&World { site: to, ..*world });
    Arrival { site: *to, field, side: TRAFFIC, pattern: PATTERN * FOOT - field, slope: SLOPE.to_radians(), crossing: CROSSING * FOOT }
}

/// The height above the runway at which the final gives way to the landing,
/// ft. No card stops the flight here: those on the landing are the final's.
const SHORT: f64 = 100.0;

/// The height above the ground, m, from which the throttle is closed and
/// the nose raised: 20 ft (FAA-H-8083-3C, p. 9-8: 10 to 20).
const FLARE: f64 = 20.0 * FOOT;

/// One who comes down fast needs more time for it, s.
const FLARES: f64 = 3.0;

/// How near the threshold it may begin, m: three seconds before it. Nearer than
/// `SHORTLY` no one low is sent around any more.
const NEAR: f64 = 100.0;
/// So near, m, it must be over the runway's width.
const LINED_UP: f64 = 60.0;
const SHORTLY: f64 = 120.0;

/// How far past the threshold the wheels are to be on the runway, m: with
/// half of San Carlos's 799 m left, twice what the 172S rolls (575 ft, POH
/// section 5).
const FLOATS: f64 = 400.0;
/// The same for one who is about to touch down, lower than this, m, or
/// slower than this, m/s: it stops in the rest sooner than it climbs away.
const FLOATS_LOW: (f64, f64, f64) = (600.0, 3.0, 55.0 * KNOT);

/// Slower than this on the ground, m/s, a go-around has become a landing:
/// the 172S lifts off at 51 kt with short-field flaps (POH, section 5).
const ROLLS: f64 = 45.0 * KNOT;

/// The flap lever at 10, 20 and 30 degrees.
const NOTCH: [f64; 3] = [1.0 / 3.0, 2.0 / 3.0, 1.0];

/// The least height above the ground to stall at and to be recovered by, ft:
/// FAA-H-8083-3C, chapter 5, "Fundamentals of Stall Recovery" (p. 5-16).
pub const FLOOR: f64 = 1500.0;

/// The least height above the ground at which a step before the stall starts,
/// ft: 1,500 to recover in. The handbook of the 172S gives up to 230 ft of
/// height lost (figure 5-3).
const ROOM: f64 = 2800.0;

/// How long a step's own words stand before the coach's, s; `READ` in the
/// landing, where one who sinks has ten seconds left.
const SPEAKS: f64 = 4.0;

/// The throttle for the way down, at most.
const EASED: f64 = 0.75;

/// The throttle counts as closed at so much, and until it is at so much again.
const CLOSED: (f64, f64) = (0.02, 0.12);

/// The least time a sentence shows before the step can end or call
/// a mistake that is not a crash, s.
pub const READ: f64 = 1.5;

/// How far nose up of level flight the trim step starts, of the trim's
/// travel: as a climb at 75 kt and full power has it, flown here.
const OFF_TRIM: f64 = 0.09;

/// The push in the trim step that has been felt, and how long, s.
const FELT: (f64, f64) = (0.05, 3.0);
/// The aircraft is in trim before that push: let go, it stays this near to
/// level, ft/min, for so long, s.
const TRIMMED: (f64, f64) = (300.0, 5.0);

/// How long a learner is waited for who does not trim: after the stall, and
/// with the flaps down, s.
const TRIMS: [f64; 2] = [25.0, 20.0];

/// Below this above the runway the coach asks for no trim, ft: the flare is
/// near.
const LAST_TRIM: f64 = 200.0;

/// The airspeed the steps at `HIGH` start at, kt.
const CRUISE: f64 = 95.0;

/// The lowest height above the runway at which step 10 is done, ft. The climb of step 08 goes on to it, as no step after asks for height.
pub const SENSIBLE: f64 = 500.0;

/// One step: one idea, one sentence, ended by doing it.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// The script's section: `01K`.
    pub id: &'static str,
    /// The address's name for it: `tutorial=tap`.
    pub name: &'static str,
    /// The only family that sees it, if one.
    pub only: Option<Family>,
    pub hold: Hold,
    pub from: Place,
    pub done: Done,
    pub mistakes: &'static [Mistake],
    /// The step is also put at its place, as from the menu or after a mistake,
    /// where the flight comes to it lower than this above the ground, ft.
    pub least: f64,
    /// What the coach watches in it.
    pub coach: Watch,
    /// From which of its phases on the coach asks for trim in it.
    pub trims: Option<usize>,
    /// Not in the order of the steps: only a go-around leads to it.
    pub aside: bool,
}

/// What the coach watches in a step: the airspeed alone, or the way to the
/// runway too, with the airspeed's range, kt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Watch {
    Nothing,
    Speed([f64; 2]),
    Way([f64; 2]),
}

const GROUND: &[Mistake] = &[Mistake::OffRunway, Mistake::Crash];
const AIR: &[Mistake] = &[Mistake::Stall(3.0), Mistake::Crash];

const HIGH_AIR: &[Mistake] = &[Mistake::Low(FLOOR), Mistake::Stall(5.0), Mistake::Crash];
/// For the steps with a stall that is asked for.
const STALLING: &[Mistake] = &[Mistake::Low(FLOOR), Mistake::Crash];
const RECOVERING: &[Mistake] = &[Mistake::Low(FLOOR), Mistake::Stall(10.0), Mistake::Crash];

const fn step(id: &'static str, name: &'static str, hold: Hold, from: Place, done: Done, mistakes: &'static [Mistake]) -> Step {
    Step { id, name, only: None, hold, from, done, mistakes, least: 0.0, coach: Watch::Nothing, trims: None, aside: false }
}

const ARRIVING: &[Mistake] = &[Mistake::Missed, Mistake::Stall(3.0), Mistake::Crash];
const ON_RUNWAY: &[Mistake] = &[Mistake::Missed, Mistake::Crash];

/// The steps in order.
pub const STEPS: &[Step] = &[
    step("00", "intro", Hold::Held, Place::Runway, Done::Chosen, &[]),
    step("01", "pitch", Hold::Parked, Place::Runway, Done::BothWays(Axis::Pitch, 0.5), &[]),
    Step { only: Some(Family::Keys), ..step("01K", "tap", Hold::Parked, Place::Runway, Done::Taps { axis: Axis::Pitch, times: TAPS, most: 0.99, presses: 6, for_s: 12.0 }, &[]) },
    step("02", "roll", Hold::Parked, Place::Runway, Done::BothWays(Axis::Roll, 0.5), &[]),
    step("03", "yaw", Hold::Parked, Place::Runway, Done::BothWays(Axis::Yaw, 0.5), &[]),
    step("04", "brake", Hold::Parked, Place::Runway, Done::Brakes(0.5), &[]),
    step("05", "power", Hold::Live, Place::Runway, Done::Power(0.95), GROUND),
    step("06", "roll-out", Hold::Live, Place::Rolling { knots: 5.0 }, Done::Ias(50.0), GROUND),
    step("07", "rotate", Hold::Live, Place::Rolling { knots: 45.0 }, Done::Airborne(2.0), GROUND),
    Step { coach: Watch::Speed([60.0, 90.0]), ..step("08", "climb", Hold::Live, Place::Climbing { feet: 100.0 }, Done::Height(SENSIBLE), AIR) },
    step("09", "turn", Hold::Live, Place::Climbing { feet: SENSIBLE }, Done::Turned { bank: 20.0, by: 15.0, level: 17.0 }, AIR),
    step("10", "level", Hold::Live, Place::Climbing { feet: LEVEL - 150.0 }, Done::Level { height: SENSIBLE, vs_fpm: 300.0, for_s: 1.0 }, AIR),
    Step { least: f64::INFINITY, ..step("11", "trim", Hold::Live, Place::Cruise { feet: HIGH, off: OFF_TRIM }, Done::Trimmed { vs_fpm: 700.0, knots: 6.0, for_s: 5.0 }, HIGH_AIR) },
    Step { least: ROOM, ..step("12", "trade", Hold::Live, Place::Cruise { feet: HIGH, off: 0.0 }, Done::Traded { slow: 80.0, fast: CRUISE }, HIGH_AIR) },
    Step { least: ROOM, trims: Some(1), ..step("13", "slow", Hold::Live, Place::Cruise { feet: HIGH, off: 0.0 }, Done::Slowed(60.0), STALLING) },
    Step { least: ROOM, ..step("14", "stall", Hold::Live, Place::Slow { knots: 60.0 }, Done::Stalled(0.3), STALLING) },
    Step { trims: Some(3), ..step("15", "recover", Hold::Live, Place::Stalled, Done::Recovered { knots: 60.0, vs_fpm: -300.0, for_s: 1.0 }, RECOVERING) },
    Step { trims: Some(2), ..step("16", "flaps", Hold::Live, Place::Cruise { feet: HIGH, off: 0.0 }, Done::Flaps { below: 100.0, for_s: 4.0 }, HIGH_AIR) },
    step("17", "hold", Hold::Live, Place::Cruise { feet: HIGH, off: 0.0 }, Done::Autopilot, AIR),
    step("18", "menu", Hold::Live, Place::Holding, Done::PausedThenResumed, AIR),
    Step { coach: Watch::Way([80.0, 100.0]), trims: Some(2), ..step("19", "join", Hold::Live, Place::Inbound, Done::Joined(6500.0), ARRIVING) },
    Step { coach: Watch::Way([67.0, 88.0]), trims: Some(2), ..step("20", "approach", Hold::Live, Place::Final { out: 4900.0, knots: 90.0, flaps: 0.0 }, Done::Slower { below: 95.0, flaps: NOTCH[0], then: 82.0, by: 3200.0 }, ARRIVING) },
    Step { coach: Watch::Way([60.0, 73.0]), trims: Some(2), ..step("21", "final", Hold::Live, Place::Final { out: 3500.0, knots: 75.0, flaps: NOTCH[0] }, Done::Down { below: 80.0, feet: SHORT }, ARRIVING) },
    Step { coach: Watch::Way([58.0, 73.0]), ..step("22", "land", Hold::Live, Place::Final { out: 700.0, knots: 65.0, flaps: NOTCH[2] }, Done::Landed, ARRIVING) },
    step("23", "stop", Hold::Live, Place::Final { out: 700.0, knots: 65.0, flaps: NOTCH[2] }, Done::Stopped, ON_RUNWAY),
    Step { coach: Watch::Speed([58.0, 85.0]), trims: Some(2), aside: true, ..step("24", "around", Hold::Live, Place::Final { out: 3500.0, knots: 75.0, flaps: NOTCH[0] }, Done::Around { feet: 500.0 }, AIR) },
];

/// The step that one starts again from: where a step begins on the ground or
/// in a go-around, the one before it.
fn restart(step: usize) -> usize {
    match STEPS[step].name {
        "stop" => named("land").unwrap_or(step),
        "around" => named("final").unwrap_or(step),
        _ => step,
    }
}

/// What a step brackets on the screen, by identity: the page finds
/// where each is now. A control is the touch controls' (and none
/// without them); a readout is the strip's, by its id; a part is the
/// aircraft's, moved by that control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Stick,
    Brake,
    /// The POWER slider with the touch controls; else the THR readout.
    Power,
    Yaw,
    Act,
    Menu,
    TrimUp,
    TrimDown,
    FlapsDown,
    FlapsUp,
    /// Where the autopilot's annunciation, AP, shows.
    Autopilot,
    Readout(&'static str),
    Elevator,
    AileronLeft,
    AileronRight,
    Rudder,
    /// The horizon, across the picture.
    Horizon,
}

/// The targets of a step in its `phase`, after the instruments that its words
/// name (`marks`).
fn targets(name: &str, phase: usize) -> &'static [Target] {
    use Target::*;
    match name {
        "pitch" => &[Stick, Elevator],
        "tap" => &[Elevator],
        "roll" => &[Stick, AileronLeft, AileronRight],
        "yaw" => &[Yaw, Rudder],
        "brake" => &[Brake, Readout("brake")],
        "power" => &[Brake, Power],
        "roll-out" => &[Readout("ias"), Yaw],
        "rotate" => &[Readout("ias"), Stick],
        "climb" => &[Readout("alt"), Readout("vs"), Horizon],
        "turn" => &[Readout("hdg"), Stick],
        "level" => &[Readout("alt"), Readout("vs"), Horizon],
        "trim" if phase == 1 => &[Readout("vs"), Readout("trim"), TrimDown],
        "trim" => &[Readout("vs"), Stick],
        "trade" => &[Readout("ias"), Readout("alt"), Stick],
        "slow" => &[Readout("ias"), Readout("alt"), Power],
        "stall" => &[Readout("ias"), Stick],
        "recover" => &[Readout("ias"), Stick, Power],
        "flaps" => &[Readout("ias"), Readout("flaps"), FlapsDown, FlapsUp],
        "hold" => &[Autopilot, Act],
        "menu" => &[Menu],
        "approach" => &[Readout("ias"), Readout("flaps"), FlapsDown],
        "final" => &[Readout("ias"), Readout("flaps"), FlapsDown],
        "land" => &[Power],
        "stop" => &[Brake],
        "around" => &[Readout("ias"), Power, FlapsUp],
        _ => &[],
    }
}

/// The words that name an instrument, and where it is.
const NAMED: [(&str, Target); 12] = [
    ("AIRSPEED", Target::Readout("ias")),
    ("IAS", Target::Readout("ias")),
    ("ALTITUDE", Target::Readout("alt")),
    ("ALT", Target::Readout("alt")),
    ("VERTICAL", Target::Readout("vs")),
    ("VS", Target::Readout("vs")),
    ("HEADING", Target::Readout("hdg")),
    ("HDG", Target::Readout("hdg")),
    ("TRIM", Target::Readout("trim")),
    ("FLAPS", Target::Readout("flaps")),
    ("BRAKES", Target::Readout("brake")),
    ("THROTTLE", Target::Power),
];

/// What `run` marks now. The instruments that its words name are first, in
/// the order of the words, and then the step's other targets. A card marks no
/// instrument that it does not name. Advice has its own targets, as the
/// gauges show the rest.
pub fn marks(run: &Run) -> Vec<Target> {
    if let Some(advice) = run.progress.coach.said.advice.filter(|_| run.card.is_none()) {
        return advice_targets(advice).to_vec();
    }
    let words = sentence(run).unwrap_or_default();
    let named = words.split(|c: char| !c.is_ascii_alphabetic()).filter_map(|word| NAMED.iter().find(|(name, _)| *name == word).map(|(_, target)| *target));
    let others = targets(STEPS[run.progress.step].name, run.progress.phase).iter().copied().filter(|t| run.card.is_none() || !matches!(t, Target::Readout(_)));
    named.chain(others).fold(Vec::new(), |marks, t| if marks.contains(&t) { marks } else { [marks, vec![t]].concat() })
}

/// What the coach's words bracket: the throttle and the trim, as the gauges
/// show the rest.
fn advice_targets(advice: Advice) -> &'static [Target] {
    use Target::*;
    match advice {
        Advice::TrimUp | Advice::ReleaseUp | Advice::Falls => &[Readout("trim"), TrimUp],
        Advice::TrimDown | Advice::ReleaseDown | Advice::Rises => &[Readout("trim"), TrimDown],
        a if a.is_power() => &[Power],
        _ => &[],
    }
}

/// The step called `name` in the address.
pub fn named(name: &str) -> Option<usize> {
    STEPS.iter().position(|s| s.name == name)
}

/// Whether a family sees a step.
pub fn shown(step: usize, family: Family) -> bool {
    STEPS[step].only.is_none_or(|f| f == family)
}

/// The step after `step` that a family sees, if one.
pub fn next(step: usize, family: Family) -> Option<usize> {
    (step + 1..STEPS.len()).find(|&n| shown(n, family) && !STEPS[n].aside)
}

/// The step before `step` that a family sees, if one.
pub fn previous(step: usize, family: Family) -> Option<usize> {
    (0..step).rev().find(|&n| shown(n, family))
}

/// The step's number on the counter, and how many there are, for a
/// family: the intro is not counted, and a go-around is of the final.
pub fn count(step: usize, family: Family) -> (usize, usize) {
    let counted = |n: usize| n > 0 && shown(n, family) && !STEPS[n].aside;
    let step = if STEPS[step].aside { restart(step) } else { step };
    ((1..=step).filter(|&n| counted(n)).count(), (0..STEPS.len()).filter(|&n| counted(n)).count())
}

/// Whether the coach leads the learner to the runway in a step.
pub fn coached(step: &Step) -> bool {
    matches!(step.coach, Watch::Way(_))
}

/// Where the learner is in a step. Plain data.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    #[serde(with = "by_name")]
    pub step: usize,
    /// How long the step has run, s.
    pub since: f64,
    /// Each way done, for `BothWays`; the bank, then the heading's
    /// change, for `Turned`; a press under way, for `Taps`.
    pub ways: [bool; 2],
    /// For `Taps`: the control a frame before, and the most it reached
    /// in the press now. For `Trimmed`: which way the aircraft let go
    /// went, 1 up; the airspeed when it was let go.
    pub mean: f64,
    pub peak: f64,
    /// For `Taps`, how many have counted, and how many presses of any
    /// length there have been.
    pub taps: u32,
    pub presses: u32,
    /// How long the step's condition has held, s.
    pub held: f64,
    /// The heading when the step began, rad.
    pub from_heading: f64,
    /// Whether the flight has been paused in this step.
    pub paused: bool,
    /// How long the wing has been stalled, s.
    pub stalled: f64,
    /// Whether a short press of the Actions button opened the list in
    /// the autopilot step: the step then says to hold it (its phase 1).
    pub tapped: bool,
    /// How many parts of what the step says are done: it chooses the
    /// sentence (`sections`). It can go back, as in a second stall.
    #[serde(default)]
    pub phase: usize,
    /// Whether all of it was done, though not yet for `READ`.
    #[serde(default)]
    pub met: bool,
    #[serde(default)]
    pub coach: Coach,
    /// Whether the throttle is closed: no words then ask for less power.
    #[serde(default)]
    pub closed: bool,
}

/// A step written by its name, so that a flight handed over to another
/// version goes on in it. The number of a version before that is of `OLD`.
mod by_name {
    use serde::{Deserialize, Deserializer, Serializer};

    const OLD: [&str; 14] = ["intro", "pitch", "tap", "roll", "yaw", "brake", "power", "roll-out", "rotate", "climb", "turn", "level", "hold", "menu"];

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Name(String),
        Number(usize),
    }

    // `#[serde(with)]` names it in a string.
    #[allow(dead_code)]
    pub fn serialize<S: Serializer>(step: &usize, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(super::STEPS[*step].name)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<usize, D::Error> {
        let name = match Written::deserialize(from)? {
            Written::Name(name) => name,
            Written::Number(n) => OLD.get(n).copied().unwrap_or_default().to_string(),
        };
        super::named(&name).ok_or_else(|| serde::de::Error::custom(format!("no step {name}")))
    }
}

impl Progress {
    /// The start of `step`, nothing done.
    pub fn new(step: usize) -> Progress {
        Progress { step, since: 0.0, ways: [false; 2], mean: 0.0, peak: 0.0, taps: 0, presses: 0, held: 0.0, from_heading: 0.0, paused: false, stalled: 0.0, tapped: false, phase: 0, met: false, coach: Coach::default(), closed: false }
    }

    /// The start of `step` with the flight as it is.
    pub fn at(step: usize, seen: &Seen) -> Progress {
        Progress { from_heading: seen.telemetry.heading, ..Progress::new(step) }
    }
}

/// What happened in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    None,
    /// The step is done.
    Next,
    /// A mistake: back to the step's start.
    Again,
    /// On in this step, out of the order: a go-around, and the way back.
    To(usize),
}

/// What the learner did this frame beside flying.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    /// START chosen on the intro, or a card read.
    pub chosen: bool,
    /// The flight is paused.
    pub paused: bool,
}

/// The altitude of the runway, m above sea level: of the ground where a
/// flight starts on it.
pub fn field(world: &World) -> f64 {
    let start = world.site.start();
    (world.earth.ground)(start.lat, start.lon) - (world.earth.sea_level)(start.lat, start.lon)
}

/// Where the controls put `axis`, -1 to 1.
pub fn axis(controls: &Controls, axis: Axis) -> f64 {
    match axis {
        Axis::Pitch => controls.pitch,
        Axis::Roll => controls.roll,
        Axis::Yaw => controls.yaw,
    }
}

/// Where `pos` (ECEF) is from the runway's centre: along it, m, and to
/// the right of its centre line, m.
pub fn on_runway(world: &World, pos: glam::DVec3) -> (f64, f64) {
    let site = world.site;
    let from_centre = site.frame.conjugate() * (pos - site.centre);
    let (sin, cos) = site.heading.sin_cos();
    (from_centre.x * cos + from_centre.y * sin, from_centre.y * cos - from_centre.x * sin)
}

/// The mistake the learner has made this frame, if one.
fn mistake(world: &World, to: &Site, step: &Step, p: &Progress, seen: &Seen) -> Option<Mistake> {
    let t = &seen.telemetry;
    step.mistakes.iter().copied().find(|m| match *m {
        Mistake::OffRunway => {
            let (along, across) = on_runway(world, seen.state.pos);
            t.on_ground && (across.abs() > world.site.width / 2.0 || along > world.site.length / 2.0)
        }
        Mistake::Missed => t.on_ground && !to.holds(sim::geodesy::from_ecef(seen.state.pos)),
        Mistake::Stall(seconds) => p.stalled >= seconds,
        Mistake::Low(feet) => p.since >= READ && t.height < feet * FOOT,
        Mistake::Crash => seen.state.crashed,
    })
}

/// The step one frame on: the flight `flight` as `flight::tick` has just
/// left it, before the step's hold. `to`: the runway it is to land on.
pub fn advance(world: &World, to: &Site, p: &Progress, flight: &Flight, asked: &Asked, dt: f64) -> (Progress, Event) {
    let step = &STEPS[p.step];
    let seen = see(world, flight);
    let t = &seen.telemetry;
    let mut p = Progress { since: p.since + dt, stalled: if t.stalled { p.stalled + dt } else { 0.0 }, ..*p };
    if mistake(world, to, step, &p, &seen).is_some() {
        return (p, Event::Again);
    }
    let field = field(world);
    let way = arrival(world, to);
    let above = t.altitude - way.field;
    // The words of a new step or phase are read first, and what a phase asks
    // for comes before the coach's words, unless something is far off.
    let last = sections(step.id).count() - 1;
    let own = if step.done == Done::Landed { READ } else { SPEAKS };
    let speaks = (p.since >= own).then_some(p.phase < last);
    let may = step.trims.is_some_and(|from| p.phase >= from) && speaks.is_some() && !flight.autopilot.engaged && above > LAST_TRIM * FOOT;
    let heard = matches!(p.coach.said.advice, Some(Advice::TrimUp | Advice::TrimDown));
    // A press of level trim is the answer to the words on trim: no more of
    // them while its trim is found and runs.
    let levels = flight.leveling.is_some() || flight.actions.running.is_some();
    p.coach.trim = p.coach.trim.after(&seen, may && !levels, heard, dt);
    p.closed = flight.controls.throttle <= if p.closed { CLOSED.1 } else { CLOSED.0 };
    let phase = p.phase;
    p.coach = match step.coach {
        // The lesson on trim has words of its own.
        Watch::Nothing if matches!(step.done, Done::Trimmed { .. }) => p.coach,
        Watch::Nothing => p.coach.trims(dt),
        Watch::Speed(knots) if speaks.is_some() && (last == 0 || p.phase >= 2) => p.coach.climb(knots, step.aside.then_some(to.heading), &seen, dt),
        Watch::Speed(_) => p.coach.trims(dt),
        // It is silent while the autopilot flies, and in the flare, whose
        // words come fast enough.
        Watch::Way(knots) => p.coach.after(&way, knots, &seen, speaks.map(|busy| busy && !matches!(step.done, Done::Landed | Done::Joined(_))).filter(|_| !flight.autopilot.engaged && (step.done != Done::Landed || p.phase == 0)), dt),
    };
    let to_step = |name: &str| named(name).map_or(Event::None, Event::To);
    let keep = |p: &mut Progress, on: bool| {
        p.held = if on { p.held + dt } else { 0.0 };
        p.held
    };
    let done = match step.done {
        Done::Chosen => asked.chosen,
        Done::BothWays(a, past) => {
            let value = axis(&flight.controls, a);
            p.ways[0] |= value >= past;
            p.ways[1] |= value <= -past;
            p.ways == [true; 2]
        }
        Done::Taps { axis: a, times, most, presses, for_s } => {
            // A press: the force rises. Let go: it falls. A press ends
            // the first frame it falls, and counts if it stayed under
            // `most`.
            let value = axis(&flight.controls, a).max(0.0);
            if value > p.mean + 1e-9 {
                p.peak = if p.ways[0] { p.peak.max(value) } else { value };
                p.ways[0] = true;
            } else if value < p.mean - 1e-9 && p.ways[0] {
                p.ways[0] = false;
                p.taps += (p.peak <= most) as u32;
                p.presses += 1;
            }
            p.mean = value;
            p.taps >= times || p.presses >= presses || (p.presses > 0 && p.since >= for_s)
        }
        Done::Brakes(for_s) => {
            let on = !flight.parking_brake && flight.controls.brake > 0.5;
            keep(&mut p, on) >= for_s
        }
        Done::Power(at) => {
            let off = !flight.parking_brake && flight.controls.brake <= 0.0;
            p.phase = off as usize;
            off && flight.controls.throttle >= at
        }
        Done::Ias(knots) => t.ias >= knots * KNOT,
        Done::Airborne(for_s) => keep(&mut p, !t.on_ground) >= for_s,
        Done::Height(feet) => t.altitude - field >= feet * FOOT,
        Done::Turned { bank, by, level } => {
            p.ways[0] |= t.roll.abs() >= bank.to_radians();
            p.ways[1] |= turned(p.from_heading, t.heading).abs() >= by.to_radians();
            p.phase = if !p.ways[0] { 0 } else if !p.ways[1] { 1 } else { 2 };
            p.phase == 2 && t.roll.abs() <= level.to_radians()
        }
        Done::Level { height, vs_fpm, for_s } => {
            let on = t.altitude - field >= height * FOOT && t.vertical_speed.abs() <= vs_fpm * FOOT / 60.0;
            keep(&mut p, on) >= for_s
        }
        Done::Trimmed { vs_fpm, knots, for_s } => {
            let (off, vs) = (p.coach.trim.off, t.vertical_speed * 60.0 / FOOT);
            let near = vs_fpm * (p.since / 60.0).max(1.0);
            let level = vs.abs() <= near;
            let free = flight.controls.pitch.abs() < 0.05;
            // Let go, it goes up or down by itself; or a force is held again.
            let goes = if free && !level { vs.signum() } else if !free && off.abs() > trimming::HEAVY { -off.signum() } else { 0.0 };
            if p.phase < 2 && levels {
                // Level trim has done what the words ask for next.
                (p.phase, p.held, p.peak) = (2, 0.0, t.ias);
            } else if p.phase == 0 {
                // One who has trimmed already has no force to feel: let go, the
                // aircraft stays level.
                let trimmed = free && vs.abs() < TRIMMED.0 && p.coach.trim.light();
                let held = keep(&mut p, level && off < -FELT.0 || trimmed);
                if held >= if trimmed { TRIMMED.1 } else { FELT.1 } {
                    (p.phase, p.held, p.peak) = (if trimmed { 2 } else { 1 }, 0.0, t.ias);
                } else if p.coach.trim.taken < -FELT.0 {
                    // The learner trims it away without the push.
                    p.phase = 1;
                }
            } else if p.phase == 1 {
                p.phase += (level && p.coach.trim.takes_the_push()) as usize;
                (p.held, p.peak) = (0.0, t.ias);
            } else {
                let on = free && level && (t.ias - p.peak).abs() <= knots * KNOT;
                if keep(&mut p, on) == 0.0 {
                    p.peak = t.ias;
                }
            }
            // The words of the phase ask for the first push and the first trim.
            if goes > 0.0 && p.phase == 2 || goes < 0.0 && p.phase > 0 {
                p.mean = goes;
            } else if level && off.abs() < trimming::LIGHT {
                p.mean = 0.0;
            }
            p.coach = p.coach.lets_go(p.mean, dt);
            p.held >= for_s && p.phase == 2
        }
        Done::Traded { slow, fast } => {
            p.ways[0] |= t.ias <= slow * KNOT;
            p.phase = p.ways[0] as usize;
            p.ways[0] && t.ias >= fast * KNOT
        }
        Done::Slowed(knots) => {
            let closed = flight.controls.throttle <= 0.05;
            p.phase = closed as usize;
            closed && t.ias <= knots * KNOT
        }
        Done::Stalled(for_s) => p.stalled >= for_s,
        Done::Recovered { knots, vs_fpm, for_s } => {
            // The wing flying for half a second: a stall flickers at its edge.
            p.mean = if t.stalled { 0.0 } else { p.mean + dt };
            p.ways[0] &= p.mean >= 0.5;
            p.phase = if p.mean < 0.5 { 0 } else if p.ways[0] { 3 } else if flight.controls.throttle < 0.95 { 1 } else { 2 };
            if p.ways[0] {
                p.peak += dt;
                let light = p.coach.trim.light();
                keep(&mut p, light) >= FELT.1 || p.peak >= TRIMS[0]
            } else {
                let on = p.phase == 2 && t.ias >= knots * KNOT && t.vertical_speed >= vs_fpm * FOOT / 60.0;
                p.ways[0] = keep(&mut p, on) >= for_s;
                if p.ways[0] {
                    (p.held, p.peak) = (0.0, 0.0);
                }
                false
            }
        }
        Done::Flaps { below, for_s } => {
            let down = flight.controls.flaps > 0.0;
            if !p.ways[0] {
                let light = p.coach.trim.light();
                let held = keep(&mut p, down);
                p.ways[0] = held >= for_s && (light || held >= TRIMS[1]);
            }
            p.phase = match (p.ways[0], down) {
                (true, _) => 3 + !down as usize,
                (_, true) => 2,
                _ => (t.ias <= below * KNOT) as usize,
            };
            p.phase == 4 && {
                if phase < 4 {
                    (p.held, p.peak) = (0.0, 0.0);
                }
                p.peak += dt;
                let light = p.coach.trim.light();
                keep(&mut p, light) >= FELT.1 || p.peak >= TRIMS[1]
            }
        }
        Done::Autopilot => {
            p.phase = p.tapped as usize;
            flight.autopilot.engaged
        }
        Done::PausedThenResumed => p.paused && !asked.paused,
        Done::Joined(most) => {
            p.ways[0] |= flight.controls.throttle <= EASED + 0.01;
            p.phase = if flight.autopilot.engaged { 0 } else { 1 + p.ways[0] as usize };
            let (out, right) = way.over(seen.state.pos);
            let along = way.course(&seen.state).abs() < 0.3 && right.abs() < 150.0 + 0.05 * out;
            // One who comes round the pattern slows down on its base.
            let on_base = p.coach.round && p.coach.left <= most;
            p.phase > 0 && (on_base || along && (1000.0..=most).contains(&out))
        }
        Done::Slower { below, flaps, then, by } => {
            let set = flight.controls.flaps >= flaps - 0.01;
            p.phase = if set { 2 } else { (t.ias <= below * KNOT) as usize };
            set && !p.coach.round && (t.ias <= then * KNOT || p.coach.left <= by)
        }
        Done::Down { below, feet } => {
            if p.coach.gives_up() {
                return (p, to_step("around"));
            }
            let set = flight.controls.flaps >= 0.99;
            p.phase = if set { 2 } else { (t.ias <= below * KNOT) as usize };
            let short = above <= feet * FOOT;
            if short && !p.coach.lands(t.vertical_speed) {
                return (p, to_step("around"));
            }
            short
        }
        Done::Landed => {
            let (out, right) = way.over(seen.state.pos);
            let floats = if t.height < FLOATS_LOW.1 || t.ias < FLOATS_LOW.2 { FLOATS_LOW.0 } else { FLOATS };
            if !t.on_ground && (p.phase == 0 && out > SHORTLY && p.coach.falls_short() || out < -floats || out < LINED_UP && right.abs() > to.width / 2.0) {
                return (p, to_step("around"));
            }
            // Begun, it goes on: the flare itself slows the descent. Short of the
            // runway the power stays, and the coach asks for more.
            let flares = p.phase > 0 || out < NEAR && t.height < (FLARE + 2.0).max(-t.vertical_speed * FLARES);
            p.phase = if !flares { 0 } else if flight.controls.throttle > 0.05 { 1 } else { 2 };
            keep(&mut p, t.on_ground) >= 0.3
        }
        Done::Stopped => {
            p.phase = (flight.controls.throttle <= 0.05) as usize;
            let stands = t.on_ground && seen.state.vel.length() < 0.5;
            keep(&mut p, stands) >= 0.5
        }
        Done::Around { feet } => {
            let c = &flight.controls;
            // Down again all the same, and slowing: it is a landing.
            if keep(&mut p, t.on_ground && (c.throttle <= 0.05 || t.ias < ROLLS)) >= 1.0 {
                return (p, to_step("stop"));
            }
            let high = above >= feet * FOOT;
            p.phase = if c.throttle < 0.95 && !high { 0 } else if c.flaps > NOTCH[1] + 0.01 { 1 } else if !high { 2 } else { 3 };
            // The way round begins beyond the runway.
            if high && c.flaps <= 0.01 && way.over(seen.state.pos).0 < -way.site.length {
                return (p, to_step("join"));
            }
            false
        }
    };
    // New words are read before the trim is spoken of.
    if p.phase != phase {
        p.coach.trim = p.coach.trim.later();
    }
    // The intro and the menu wait for a choice, not for a reader.
    p.met |= done;
    let read = p.since >= READ || matches!(step.done, Done::Chosen | Done::PausedThenResumed);
    (p, if p.met && read { Event::Next } else { Event::None })
}

/// The flight with a step's hold put on it.
pub fn hold(flight: &Flight, hold: Hold) -> Flight {
    match hold {
        Hold::Parked => Flight {
            parking_brake: true,
            controls: Controls { throttle: 0.0, brake: 1.0, ..flight.controls },
            ..*flight
        },
        Hold::Held | Hold::Live => *flight,
    }
}

/// The flight `at` is, in the session of `flight`: its camera, view,
/// time, weather, loading and lights kept, as a restart keeps them.
pub fn place(world: &World, to: &Site, flight: &Flight, at: Place) -> Result<Flight, String> {
    let placed = placed(world, to, at)?;
    Ok(Flight {
        camera: flight.camera,
        look: flight.look,
        utc: flight.utc,
        weather: flight.weather,
        loads: flight.loads,
        lights: flight.lights,
        state: sim::State { time: flight.state.time, ..placed.state },
        ..placed
    })
}

/// Full power, brakes off, the stick left alone: the hands of a take-off.
fn opened(flight: Flight) -> Flight {
    Flight { controls: Controls { throttle: 1.0, ..flight.controls }, parking_brake: false, ..flight }
}

/// The pitch a rotation is flown to, rad.
const ROTATION: f64 = 0.14;

/// The airspeed the climbs are flown at, kt: the 172S's best rate of
/// climb, 74 KIAS (POH section 4, normal climb), less a little for the
/// steeper picture.
const CLIMB: f64 = 70.0;

fn placed(world: &World, to: &Site, at: Place) -> Result<Flight, String> {
    let (ac, earth, site) = (world.aircraft, world.earth, world.site);
    // No step has the flap lever, and at full power in level flight the 172
    // passes the limit speed of its take-off flaps. Its handbook also takes
    // off with them up.
    let start = Flight::on_runway(ac, earth, site);
    let runway = Flight { state: sim::State { flap: 0.0, ..start.state }, controls: Controls { flaps: 0.0, ..start.controls }, ..start };
    let heading = site.heading;
    let rolling = |knots: f64| pilot::accelerate(world, opened(runway), heading, 1.0, knots * KNOT, 60.0);
    let climbing = |feet: f64| -> Result<Flight, String> {
        let flight = rolling(55.0)?;
        let flight = pilot::rotate(world, flight, heading, ROTATION, pilot::clear(world, &flight, 10.0), 30.0)?;
        pilot::climb(world, flight, heading, CLIMB * KNOT, field(world) + feet * FOOT, 300.0)
    };
    // Level at an altitude, m, and an airspeed, kt, on the power for it.
    let level = |lat: f64, lon: f64, heading: f64, altitude: f64, knots: f64, flaps: f64| {
        let over = sim::geodesy::Geodetic::from_degrees(lat, lon, 0.0);
        level_at(world, runway, over, heading, altitude, knots, flaps)
    };
    match at {
        Place::Runway => Ok(runway),
        Place::Rolling { knots } => rolling(knots),
        Place::Climbing { feet } => climbing(feet),
        Place::Holding => {
            let flight = placed(world, to, Place::Cruise { feet: HIGH, off: 0.0 })?;
            let autopilot = crate::autopilot::engage(world.aircraft, world.earth, &flight.state, &flight.controls).map_err(|off| format!("the autopilot does not engage: {off:?}"))?;
            Ok(Flight { autopilot, ..flight })
        }
        Place::Cruise { feet, off } => {
            let flight = level(PRACTICE.0, PRACTICE.1, PRACTICE.2.to_radians(), feet * FOOT, CRUISE, 0.0);
            Ok(Flight { controls: Controls { trim: flight.controls.trim + off, ..flight.controls }, ..flight })
        }
        Place::Inbound => Ok(level(LEAVES.0, LEAVES.1, PRACTICE.2.to_radians(), HIGH * FOOT, CRUISE, 0.0)),
        Place::Final { out, knots, flaps } => {
            // Flown down to its place, for twenty seconds.
            let way = arrival(world, to);
            let before = out + 20.0 * knots * KNOT;
            let at = sim::geodesy::from_ecef(way.place(earth, (before, 0.0), way.height(before)));
            let flight = level_at(world, runway, at, to.heading, way.field + way.height(before), knots, flaps);
            pilot::approach(world, flight, &way, knots * KNOT, out)
        }
        Place::Slow { knots } => {
            let flight = placed(world, to, Place::Cruise { feet: HIGH, off: 0.0 })?;
            pulled(world, flight, HIGH * FOOT, |seen| seen.telemetry.ias <= knots * KNOT)
        }
        Place::Stalled => {
            let flight = placed(world, to, Place::Slow { knots: 60.0 })?;
            pulled(world, flight, f64::INFINITY, |seen| seen.telemetry.stalled)
        }
    }
}

/// `runway`'s aircraft in level flight.
fn level_at(world: &World, runway: Flight, over: sim::Geodetic, heading: f64, altitude: f64, knots: f64, flaps: f64) -> Flight {
    let (ac, earth) = (world.aircraft, world.earth);
    let at = sim::Geodetic { height: (earth.sea_level)(over.lat, over.lon) + altitude, ..over };
    let controls = Controls { throttle: 0.6, brake: 0.0, flaps, ..runway.controls };
    let state = sim::State::at(at, heading, flight::true_airspeed(earth, at, knots * KNOT)).airborne(ac, &controls);
    let flight = Flight { state: sim::State { flap: flaps, ..state }, controls, parking_brake: false, ..runway };
    // A card can show it standing still: a second, for the air round the
    // wings to settle to a load of 1.
    pilot::wait(world, flight::begin_level(ac, earth, flight).solved(ac, earth), 1.0)
}

/// The throttle closed and the nose raised to stay at `altitude`, m, the
/// wings level, until `done`.
fn pulled(world: &World, flight: Flight, altitude: f64, done: impl Fn(&Seen) -> bool) -> Result<Flight, String> {
    let think = |hand: pilot::Hand, seen: &Seen| {
        let t = &seen.telemetry;
        let climb = ((altitude - t.altitude) / 5.0).clamp(-3.0, 3.0);
        let (hand, pitch) = hand.hold(seen, (t.alpha + climb / t.tas).clamp(-0.1, 0.4));
        let roll = (-2.0 * t.roll - 0.5 * seen.state.omega.x).clamp(-0.5, 0.5);
        (hand, pilot::Wanted { pitch, roll, yaw: 0.0, throttle: 0.0, brake: false })
    };
    pilot::fly(world, flight, pilot::Hand::on(&flight.controls), 60.0, "slowing down", think, done)
}

/// A tutorial running: the step and how far into it, and the time left
/// of a mistake's pause before the step starts again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub progress: Progress,
    pub family: Family,
    /// Seconds left of TRY AGAIN, while the picture holds.
    pub again: f64,
    /// How many mistakes there have been.
    pub mistakes: u32,
    /// Whether the last step is done.
    pub ended: bool,
    /// Whether the flight is still to be put where the step starts,
    /// before the next frame is flown.
    pub place: bool,
    /// The card over the flight, which stands still (`cards`).
    #[serde(default)]
    pub card: Option<usize>,
    /// How many go-arounds there have been. After one, no card is read again.
    #[serde(default)]
    pub arounds: u32,
}

impl Run {
    /// Whether the flight stands still for a card.
    pub fn stands(&self) -> bool {
        self.card.is_some() && !self.ended
    }
}

/// The first card of a step, if it has one.
fn first_card(step: usize) -> Option<usize> {
    cards(STEPS[step].id).next().map(|_| 0)
}

/// How long the picture holds on a mistake, s.
pub const AGAIN: f64 = 1.0;

/// A tutorial starting at `step` in the flight `flight`, already put
/// where the step starts, at its first card.
pub fn start(world: &World, step: usize, family: Family, flight: &Flight) -> Run {
    Run { progress: Progress::at(step, &see(world, flight)), family, again: 0.0, mistakes: 0, ended: false, place: false, card: first_card(step), arounds: 0 }
}

/// A tutorial to start at `step`: its first frame puts the flight where
/// the step starts.
pub fn begin(step: usize, family: Family) -> Run {
    let step = restart(step);
    Run { progress: Progress::new(step), family, again: 0.0, mistakes: 0, ended: false, place: true, card: first_card(step), arounds: 0 }
}

/// The tutorial and the flight one frame on: a card, over the flight as it
/// is, until it is read; else the hold, the page's frame
/// step, then the step's progress. A mistake holds the picture for
/// `AGAIN`, then starts the step again at its place. A step done gives
/// way to the next the family sees, the flight as it is; after the
/// last, `ended`.
/// `to`: the runway that it lands on.
pub fn frame(world: &World, to: &Site, run: &Run, flight: &Flight, inputs: &Inputs, asked: &Asked, dt: f64) -> (Run, Flight) {
    if run.ended {
        return (*run, flight::tick(world.aircraft, world.earth, flight, inputs, dt));
    }
    // Paused, the flight stands; the menu step notes the pause.
    if asked.paused {
        return (Run { progress: Progress { paused: true, ..run.progress }, ..*run }, *flight);
    }
    // A step the family does not see (01K away from the keys), as an
    // address or a change of input leaves it: the next, from its place.
    if !shown(run.progress.step, run.family) {
        if let Some(n) = next(run.progress.step, run.family) {
            return (Run { progress: Progress::new(n), place: true, again: 0.0, card: first_card(n), ..*run }, *flight);
        }
    }
    let step = &STEPS[run.progress.step];
    if run.again > 0.0 {
        let again = run.again - dt;
        return (Run { again: again.max(0.0), place: again <= 0.0, ..*run }, *flight);
    }
    if run.place {
        let placed = place(world, to, flight, step.from).unwrap_or(*flight);
        let progress = Progress::at(run.progress.step, &see(world, &placed));
        return (Run { place: false, progress, ..*run }, hold(&placed, step.hold));
    }
    if let Some(card) = run.card {
        // The lesson on trim starts out of trim: a press of level trim while
        // its cards are read would leave nothing to learn.
        let flight = match step.done {
            Done::Trimmed { .. } => &Flight { leveling: None, actions: crate::actions::State { level: None, running: None, asked: false, ..flight.actions }, ..*flight },
            _ => flight,
        };
        let next = (card + 1 < cards(step.id).count()).then_some(card + 1);
        return (Run { card: if asked.chosen { next } else { Some(card) }, ..*run }, *flight);
    }
    let mut next = match step.hold {
        Hold::Held => *flight,
        _ => flight::tick(world.aircraft, world.earth, &hold(flight, step.hold), inputs, dt),
    };
    // The autopilot step wants a long press of the Actions button; a
    // short one opens the list. The step closes it and says to hold.
    let mut tapped = run.progress.tapped;
    if step.done == Done::Autopilot && next.actions.open {
        next.actions.open = false;
        tapped = true;
    }
    let (progress, event) = advance(world, to, &Progress { tapped, ..run.progress }, &next, asked, dt);
    match event {
        Event::None => (Run { progress, ..*run }, hold(&next, step.hold)),
        // The flight stands still in a mistake: the step it goes back to is
        // the one it says.
        Event::Again => (Run { progress: Progress { step: restart(progress.step), coach: Coach::default(), ..progress }, again: AGAIN, mistakes: run.mistakes + 1, ..*run }, next),
        Event::To(n) => {
            let around = STEPS[n].aside;
            let card = first_card(n).filter(|_| around && run.arounds == 0);
            (Run { progress: Progress::at(n, &see(world, &next)), card, arounds: run.arounds + around as u32, ..*run }, next)
        }
        Event::Next => match self::next(run.progress.step, run.family) {
            Some(n) => (Run { progress: Progress { coach: if matches!((step.coach, STEPS[n].coach), (Watch::Way(_), Watch::Way(_))) { progress.coach.carried() } else { Coach::default() }, ..Progress::at(n, &see(world, &next)) }, card: first_card(n).filter(|_| run.arounds == 0), place: see(world, &next).telemetry.height < STEPS[n].least * FOOT, ..*run }, hold(&next, STEPS[n].hold)),
            None => (Run { progress, ended: true, ..*run }, next),
        },
    }
}

/// The `[NAME]`s of a step's words: the controls it names, as drawn.
pub fn keycaps(words: &str) -> Vec<&str> {
    words.split('[').skip(1).filter_map(|w| w.split_once(']').map(|(name, _)| name)).collect()
}

/// The buttons a `pad:` line names by their place on a standard pad,
/// with their index in the standard layout.
pub const PAD_PLACES: [(&str, usize); 14] = [("L3", 10), ("↑", 12), ("↓", 13), ("←", 14), ("→", 15), ("A", 0), ("B", 1), ("X", 2), ("Y", 3), ("L1", 4), ("R1", 5), ("L2", 6), ("R2", 7), ("START", 9)];

/// A `pad:` line with each button in brackets named as the pad `pad`
/// prints it: `[START]` is `[≡]` on a Steam Deck.
pub fn for_pad(words: &str, pad: input::family::Family) -> String {
    let mut out = String::with_capacity(words.len());
    for (i, part) in words.split(['[', ']']).enumerate() {
        if i % 2 == 0 {
            out.push_str(part);
            continue;
        }
        let name = PAD_PLACES.iter().find(|(n, _)| *n == part).map_or(part, |&(_, index)| pad.name(index));
        out.push('[');
        out.push_str(name);
        out.push(']');
    }
    out
}

/// The names a `stick:` line has for the controls of a joystick that are
/// called differently on each, and what they do: the first of these that
/// the joystick has. The locked view is one press from each camera.
pub const STICK_PLACES: [(&str, &[input::Function]); 8] = [
    ("TRIM UP", &[input::Function::TrimUp]),
    ("TRIM DOWN", &[input::Function::TrimDown]),
    ("FLAPS DOWN", &[input::Function::FlapsDown]),
    ("FLAPS UP", &[input::Function::FlapsUp]),
    ("VIEW", &[input::Function::LockedView, input::Function::Camera]),
    ("TRIGGER", &[input::Function::Brake]),
    ("ACTIONS", &[input::Function::Actions]),
    ("PAUSE", &[input::Function::Pause]),
];

/// A `stick:` line with each control in brackets named as the joystick
/// prints it: `[PAUSE]` is `[F3]` on a VKB Gladiator EVO. `say` gives in the
/// language of `words` what stands for a control that it does not have.
pub fn for_stick(words: &str, own: &input::device::Own, say: impl Fn(&str) -> String) -> String {
    STICK_PLACES.iter().fold(words.to_string(), |words, &(place, functions)| {
        let name = match functions.iter().find_map(|&f| own.name(f)) {
            Some(name) => format!("[{name}]"),
            // The Aircraft Actions list has what a joystick has no button for.
            None if place.starts_with("TRIM") => say("[ACTIONS], THEN PITCH TRIM,"),
            None if place.starts_with("FLAPS") => say("[ACTIONS], THEN FLAPS,"),
            None => format!("[{place}]"),
        };
        words.replace(&format!("[{place}]"), &name)
    })
}

/// A key's name as a keycap shows it, from its code: `KeyS` is `S`.
pub fn key_name(code: &str) -> String {
    match code {
        "Space" => "SPACE".into(),
        "Backslash" => "\\".into(),
        "Equal" => "=".into(),
        _ => code.trim_start_matches("Key").trim_start_matches("Digit").to_uppercase(),
    }
}

/// Whether a `[NAME]` that a family is shown is a name the game gives one of
/// its controls: a key of the keyboard, a pad's input as the help says it, a
/// touch control's label. For the tests of the scripts.
pub fn names_a_control(name: &str, family: Family) -> bool {
    use input::device::{At, gamepad, keyboard};
    let on = |name: &str, label: &str| {
        let words: Vec<&str> = label.split([' ', '/']).filter(|w| !w.is_empty()).collect();
        let wanted: Vec<&str> = name.split(' ').collect();
        words.windows(wanted.len()).any(|w| w == wanted.as_slice())
    };
    match family {
        Family::Mouse if name == "LEFT BUTTON" => true,
        Family::Keys | Family::Mouse => keyboard().controls.iter().any(|c| matches!(&c.at, At::Key(code) if key_name(code) == name)),
        Family::Pad => {
            PAD_PLACES.iter().any(|(n, _)| *n == name) || input::help::ROWS.iter().any(|r| on(name, &input::help::label(gamepad(), r).to_uppercase().replace("LEFT STICK", "L STICK")))
        }
        Family::Stick => ["STICK", "TWIST", "THROTTLE"].contains(&name) || STICK_PLACES.iter().any(|(n, _)| *n == name),
        // In a fight BRAKE is FIRE (`input::touch::view`).
        Family::Touch => {
            let label = |c: &input::touch::Control| c.label(input::touch::Mode::Flight).replace('\n', " ");
            [input::touch::STICK_LABEL, "FIRE"].contains(&name) || input::touch::CONTROLS.iter().any(|c| label(c).trim_matches(['<', '>', ' ']) == name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `[NAME]` a family is shown is a name the game gives one of
    /// its controls: a key of the keyboard, a pad's input as the
    /// help says it, a touch control's label.
    #[test]
    fn every_control_the_words_name_is_one_the_game_has() {
        for (n, step) in STEPS.iter().enumerate() {
            for family in [Family::Keys, Family::Mouse, Family::Pad, Family::Stick, Family::Touch] {
                let advice = crate::arrival::Advice::ALL.iter().map(|a| section(a.section()));
                for section in sections(step.id).chain(closed(step.id)).filter(|_| shown(n, family)).chain(advice) {
                    for name in said(section, family).map(keycaps).unwrap_or_default() {
                        assert!(names_a_control(name, family), "{} for {family:?}: [{name}] names no control the game has", section.id);
                    }
                }
            }
        }
    }

    /// Each card and each step, on each device, marks the instruments that
    /// its words name, the first named first.
    #[test]
    fn each_step_marks_the_instruments_that_its_words_name() {
        let run = |name: &str, phase: usize, card: Option<usize>, family: Family| {
            let step = named(name).unwrap();
            Run { progress: Progress { phase, ..Progress::new(step) }, family, again: 0.0, mistakes: 0, ended: false, place: false, card, arounds: 0 }
        };
        for (n, step) in STEPS.iter().enumerate() {
            for family in [Family::Keys, Family::Mouse, Family::Pad, Family::Stick, Family::Touch].into_iter().filter(|&f| shown(n, f)) {
                let phases = sections(step.id).filter(|s| said(s, family).is_some()).count();
                let runs = (0..phases).map(|p| run(step.name, p, None, family)).chain((0..cards(step.id).count()).map(|c| run(step.name, 0, Some(c), family)));
                for run in runs {
                    let (words, marks) = (sentence(&run).unwrap_or_default(), marks(&run));
                    let mut at: Vec<(usize, &str)> = [("IAS", "ias"), ("VS", "vs"), ("HDG", "hdg"), ("ALT", "alt")]
                        .into_iter()
                        .filter_map(|(word, id)| Some((words.split([' ', '.', ',', '(', ')']).position(|w| w == word)?, id)))
                        .collect();
                    at.sort();
                    let places: Vec<_> = at.iter().map(|(_, id)| marks.iter().position(|t| *t == Target::Readout(id))).collect();
                    assert!(places.iter().all(Option::is_some) && places.is_sorted(), "{} {words}: {marks:?}", step.name);
                }
            }
        }
        assert_eq!(marks(&run("climb", 0, None, Family::Keys))[0], Target::Readout("ias"));
        assert_eq!(marks(&run("trim", 0, Some(3), Family::Keys))[..2], [Target::Power, Target::Readout("ias")]);
        assert_eq!(marks(&run("trim", 0, Some(0), Family::Keys)), [Target::Stick], "a card that names no instrument");
    }

    #[test]
    fn the_page_finds_each_text_it_draws() {
        for (id, n) in [("panel", 1), ("intro choices", 1), ("again", 0), ("end", 0), ("resume", 0), ("pause menu rows", 2)] {
            assert!(!text(id, n).is_empty(), "{id}");
        }
    }

    #[test]
    fn every_step_has_words_for_every_family_that_sees_it() {
        for (n, step) in STEPS.iter().enumerate() {
            for family in [Family::Keys, Family::Mouse, Family::Pad, Family::Stick, Family::Touch] {
                assert_eq!(words(step.id, family).is_some(), shown(n, family), "{} for {family:?}", step.id);
            }
        }
        for family in [Family::Keys, Family::Mouse, Family::Pad, Family::Stick, Family::Touch] {
            let prompt = words("first visit", family).unwrap();
            assert!(keycaps(prompt).iter().all(|name| names_a_control(name, family)), "{prompt}");
        }
        for family in [Family::Pad, Family::Stick, Family::Touch] {
            assert!(words("17b", family).is_some());
        }
        assert_eq!(for_pad("PRESS [START] OR [L STICK]", input::family::Family::Deck), "PRESS [≡] OR [L STICK]");
        assert_eq!(for_pad("HOLD [X]", input::family::Family::PlayStation), "HOLD [□]");
        for id in ["resume", "again", "end"] {
            assert!(!text(id, 0).is_empty());
        }
    }

    #[test]
    fn the_counter_leaves_out_the_intro_and_counts_tap_on_keys_only() {
        let last = named("stop").unwrap();
        assert_eq!(count(last, Family::Keys), (last, last));
        assert_eq!(count(last, Family::Touch), (last - 1, last - 1));
        // A go-around is not counted: it leads back to the final.
        assert_eq!(count(named("around").unwrap(), Family::Keys), count(named("final").unwrap(), Family::Keys));
        assert_eq!(next(named("pitch").unwrap(), Family::Pad), named("roll"));
        assert_eq!(next(named("pitch").unwrap(), Family::Keys), named("tap"));
    }

    #[test]
    fn a_script_section_reads_its_lines_and_skips_notes() {
        let s = parse("# t\nnote: x\n## 01 pitch\nkeys: A [S]\ndone (not shown): y\n## end\ntext: Z\n").unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].id.as_str(), s[0].name.as_str()), ("01", "pitch"));
        assert_eq!(s[0].lines, vec![("keys".to_string(), "A [S]".to_string())]);
        assert_eq!(s[1].lines, vec![("text".to_string(), "Z".to_string())]);
        assert!(parse("## a\n## a\n").is_err());
    }
}
