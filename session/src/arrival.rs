//! The way to a runway from anywhere near it, and the coach on it: how the
//! height, the airspeed and the track stand against the ranges that lead to
//! a landing, and the one thing to do better now.
//!
//! The way is a straight-in final. Who comes from in front of the place where
//! it begins flies straight to that place and turns in; who comes from
//! beyond it (after a go-around) flies the traffic pattern's downwind and
//! base first, on its published side. The final begins farther out for one
//! who is too high, so that the way is long enough to come down on.
//!
//! Places over the ground are (out, right), m: out along the final from the
//! landing threshold, and right of its centre line, as the pilot on final
//! sees it.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::geodesy::{Geodetic, from_ecef, to_ecef};
use sim::{Earth, State};

use crate::airport::Site;
use crate::coach::{MORE, Range, Said};
use crate::pilot::{Seen, turned};
use crate::trimming::Trimming;

const KNOT: f64 = 1852.0 / 3600.0;

/// A runway to land on, and what its authority publishes of the way to it.
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub site: Site,
    /// The altitude of the threshold, m above sea level.
    pub field: f64,
    /// The side that the traffic pattern is on, seen on final: 1 right, -1
    /// left.
    pub side: f64,
    /// The height of the traffic pattern above the runway, m.
    pub pattern: f64,
    /// The angle of the runway's visual glide slope, rad, and its height
    /// over the threshold, m.
    pub slope: f64,
    pub crossing: f64,
}

/// The least and the most that the turn onto the final is from the
/// threshold, m.
const TURN_IN: (f64, f64) = (6500.0, 14_000.0);

/// How far before the threshold the runway's own slope begins, m: about
/// where it meets a traffic pattern 800 ft high.
const NEAR: f64 = 5000.0;

/// How steep the way down before that is, rad: 670 ft/min at 90 kt, which a
/// light aircraft does on little power.
const COMES_DOWN: f64 = 4.2 * std::f64::consts::PI / 180.0;

/// How far ahead on the way its mark is, m: two turn radii at 90 kt and 20
/// degrees of bank. Nearer on final, where the way is held closer.
const LEAD: f64 = 1200.0;
const LEAD_ON_FINAL: (f64, f64) = (0.3, 150.0);

/// How near its centre line one is over the runway, m, and not on the way
/// round.
const OVERHEAD: f64 = 60.0;

/// How far to the side of the runway the downwind is, m.
const DOWNWIND: f64 = 2000.0;

/// How far out the turn onto the final is for one who comes round the
/// pattern, m, and how far over the pattern's height is still well there.
const BASE: f64 = 4500.0;
const OVER: f64 = 60.0;

/// How far the height may be off the way, m, and more for each metre to go:
/// 0.6 degrees, about a dot of a glide slope.
const HEIGHT: (f64, f64) = (12.0, 0.0105);

/// The share of the way's height that it may be under it.
const LOW: f64 = 0.35;

/// How many times that one must be too high for a longer way.
const LONGER: f64 = 2.5;

/// How far the track may be off, rad: on the way to the final, on it, and
/// close to the runway, at so many m or less and more from there to twice as
/// far. The heading in the words is to 5
/// degrees, so one who flies it may be half of that off.
const TRACK: (f64, f64) = (0.17, 0.085);
const TRACK_LAST: (f64, f64) = (0.055, 2000.0);

/// How far under the pattern's height is still well before the final, m.
const UNDER: f64 = 30.0;

/// How far ahead each is thought of, s: as long as its remedy takes. The
/// height is led by its rate instead (`INSIDE`).
const AHEAD: [f64; 3] = [0.0, 4.0, 2.0];
const SMOOTHS: f64 = 0.7;

/// How far inside its range the height begins to be led back, of the range;
/// in how long, s, and how fast at most, m/s (500 ft/min).
const INSIDE: ([f64; 2], f64) = ([0.25, 0.25], 18.0);
const FASTEST: f64 = 2.5;

/// The same over the last of the approach, below this above the runway, m:
/// 400 ft. There is little time left to mend it there, and low is worse than
/// high: with less power anyone comes down. So the way down to it is slower than
/// the way up, m/s.
const INSIDE_LAST: ([f64; 2], f64) = ([0.45, 0.25], 8.0);
const FASTEST_LAST: f64 = 0.6;
const LAST: f64 = 400.0 * 0.3048;

/// On the last of the approach (`LAST`), one who goes on down as now is to
/// cross the threshold at this share of its height or more. Lower, the coach
/// asks for power, and for at least so much more of it: a hand that stops a
/// little before the setting in the words does not stay low.
const CROSSES: f64 = 0.5;
const MORE_POWER: f64 = 0.1;

/// How far the climb or descent may be off what leads back, m/s: 250 ft/min.
/// A remedy that mends it within this, s, works.
const LEAVES: f64 = 1.27;
const WORKS: f64 = 4.0;

/// How long before the way one who comes back to it fast slows that down, s.
const NEARS: f64 = 10.0;

/// How far inside its range one that was off is good again, of the range.
const WELL: f64 = 0.3;

/// The step's own words come first unless one is this many widths off.
const FAR: f64 = 1.5;

/// After a correction the coach is quiet for so long, s, so that it can work,
/// farther than this from the threshold, m; nearer there is no time for it,
/// and only the trim waits. What matters `URGENT` widths does not wait.
const CALM: (f64, f64) = (6.0, 5500.0);
const URGENT: f64 = 1.55;
/// Words that lead the height the other way wait for so long, s, and for the
/// second on the last of the approach (`LAST`).
const TURNS_BACK: [f64; 2] = [10.0, 6.0];

/// A long turn matters no more than this many widths off, so that the height
/// is heard in it too.
const TURNS: f64 = 1.4;
/// Off by so many of its widths a turn is far off too, and matters this much.
const TURNED_AWAY: (f64, f64) = (2.7, 1.6);

/// The steady force that matters as much as a height at the edge of its range,
/// of the control's most.
const BURDEN: f64 = 0.1;

/// What all of the throttle adds to the climb of the 172S at 65 to 90 kt, m/s,
/// flown in the simulator: at 65 kt with flaps 30, 0.6 of it is worth 830 ft/min.
const LIFTS: f64 = 7.0;
/// In how long the airspeed is to be back in the middle of its range, s, and
/// how fast it is to change at most, m/s².
const SPEEDS: (f64, f64) = (15.0, 0.35);
/// The throttle is set right so near to what is needed, and is where the words
/// have it so near to that.
const POWER: f64 = 0.12;
const REACHED: f64 = 0.06;
/// So far from the middle of its range the airspeed has some to trade for
/// height, of the range.
const TRADES: f64 = 0.4;
/// What a throttle that is far from right matters at most, so that a turn is
/// heard too.
const POWERS: f64 = 1.3;

/// Power that is missing on the last of the approach (`LAST`) matters this
/// much: more than any turn, and its words come at once.
const SAVES: f64 = 2.5;

/// A turn is flown ahead in stretches so long, m, on this radius, m: 90 kt and
/// 20 degrees of bank. It ends where the aircraft is so near to the way, rad,
/// and the way bends less than that in a stretch, or after a corner.
const STRETCH: f64 = 150.0;
const RADIUS: f64 = 600.0;
const STRETCHES: usize = 40;
const STRAIGHT: (f64, f64) = (0.05, 0.05);
const CORNER: f64 = 1.5;
/// A place, the course there, the way's bearing before it, how far it has
/// turned, rad, and whether it ends.
type Turn = ((f64, f64), f64, f64, f64, bool);

/// The heading in the words stays until it is so far from right, rad; that of a
/// turn that is asked for until it is so far; and that of one along the final
/// until it is so far, as close to the runway it follows the way.
const HEADS: [f64; 3] = [0.11, 0.26, 0.06];
/// So near the runway's heading, rad, the course is along the final.
const ALONG: f64 = 0.35;
/// A throttle setting in the words stays until so much more or less is needed,
/// and for so long, s.
const WRONG: f64 = 0.2;
const HOLDS: f64 = 6.0;
/// The most that the words take off the throttle at once on the last of the
/// approach (`LAST`): the aircraft is on the ground before more comes back.
const LESS: f64 = 0.15;
/// After the throttle is where the words have it, the engine has so long to
/// work, s.
const PULLS: f64 = 5.0;

/// So far below its range the airspeed comes back by the nose alone, m/s: the
/// power is slow, and the stall is near.
const FAR_SLOW: f64 = 5.0 * KNOT;
/// The least height that the way has over the runway, m.
const LEAST: f64 = 1.0;
/// The way is another one, a corner nearer, if its height is so far from what
/// it was a frame before, m.
const ANOTHER: f64 = 1.0;
/// Up faster than this, m/s, and slower each second, on the way down.
const ZOOMS: f64 = 1.5;
/// Final is lost with its way this far off the course, rad.
const LOST: f64 = 1.2;
/// Farther out than this, m, there is room for the turn.
const TURNS_IN: f64 = 3500.0;

/// Below this above the runway, m, an approach that is not stable is given
/// up: 300 ft (FAA-H-8083-3C, p. 9-6). It is not stable after this long, s,
/// `SHORT` on the last of it.
const DECIDES: f64 = 300.0 * 0.3048;
const UNSTABLE: f64 = 2.0;

/// The share of the way's height that is too low there, and how fast is too
/// fast to go down on the last of it, m/s: 700 ft/min.
const TOO_LOW: f64 = 0.45;
const SINKS: f64 = 3.6;
const SHORT: f64 = 0.7;

/// From here, m out, one whose descent ends this far before the runway, m, is
/// too low.
const NEARLY: f64 = 220.0;
const BEFORE: f64 = 25.0;

/// The way from one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// Its corners, from the aircraft to beyond the threshold.
    pub corners: Vec<(f64, f64)>,
    /// How far it is to the threshold on it, m.
    pub left: f64,
    /// Whether the final is held: its centre line is near.
    pub on_final: bool,
    /// Whether it goes round the traffic pattern first.
    pub round: bool,
}

impl Way {
    /// The place `far` m on.
    fn along(&self, mut far: f64) -> (f64, f64) {
        for pair in self.corners.windows(2) {
            let ((a, b), (c, d)) = (pair[0], pair[1]);
            let long = (c - a).hypot(d - b);
            if far <= long && long > 0.0 {
                return (a + (c - a) * far / long, b + (d - b) * far / long);
            }
            far -= long;
        }
        self.corners[self.corners.len() - 1]
    }
}

impl Arrival {
    /// Where a place (ECEF) is.
    pub fn over(&self, pos: DVec3) -> (f64, f64) {
        let v = self.site.frame.conjugate() * (pos - self.site.centre);
        let (sin, cos) = self.site.heading.sin_cos();
        (-(v.x * cos + v.y * sin) - self.site.length / 2.0 + self.site.displaced, v.y * cos - v.x * sin)
    }

    /// The place (ECEF) at (out, right), `height` m above the runway.
    pub fn place(&self, earth: &Earth, (out, right): (f64, f64), height: f64) -> DVec3 {
        let g = self.on_the_earth((out, right));
        to_ecef(Geodetic { height: (earth.sea_level)(g.lat, g.lon) + self.field + height, ..g })
    }

    fn on_the_earth(&self, (out, right): (f64, f64)) -> Geodetic {
        let along = -(out + self.site.length / 2.0 - self.site.displaced);
        let (sin, cos) = self.site.heading.sin_cos();
        from_ecef(self.site.centre + self.site.frame * DVec3::new(along * cos - right * sin, along * sin + right * cos, 0.0))
    }

    /// The way from `at`, the final begun `turn_in` m out.
    pub fn way(&self, at: (f64, f64), turn_in: f64) -> Way {
        let (out, right) = at;
        // Beyond the threshold too, so that the last of the way has a mark.
        let end = (-1500.0, 0.0);
        let on_final = out <= 0.0 && right.abs() < OVERHEAD && out > -self.site.length || out > 0.0 && right.abs() < LEAD.min(0.5 * out + 150.0);
        let mut corners = vec![at];
        let round = !on_final && out < turn_in - 0.5 * right.abs();
        if on_final {
            let lead = (LEAD_ON_FINAL.0 * out).clamp(LEAD_ON_FINAL.1, LEAD);
            corners.push((out - (lead * lead - right * right).max(0.0).sqrt().max(0.1 * lead), 0.0));
        } else if round {
            let turn = turn_in.min(BASE);
            let side = if right.abs() > LEAD && out > 0.0 { right.signum() } else { self.side };
            // Abeam that corner it is behind already.
            if out < turn - LEAD / 2.0 {
                corners.push((turn, side * DOWNWIND));
            }
            corners.push((turn, 0.0));
        } else {
            corners.push((turn_in, 0.0));
        }
        let to = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
        let last = corners[corners.len() - 1];
        let left = corners.windows(2).map(|p| to(p[0], p[1])).sum::<f64>() + last.0;
        corners.push(end);
        Way { corners, left: left.max(0.0), on_final, round }
    }

    /// How high the way is, m above the runway, `left` m before the threshold.
    pub fn height(&self, left: f64) -> f64 {
        self.crossing + left.min(NEAR) * self.slope.tan() + (left - NEAR).max(0.0) * COMES_DOWN.tan()
    }

    /// Where the final begins for one `height` m above the runway: as near as
    /// the way is still long enough.
    fn turn_in(&self, at: (f64, f64), height: f64) -> f64 {
        let (mut turn, most) = TURN_IN;
        while turn < most && !self.way(at, turn).round && self.height(self.way(at, turn).left) < height {
            turn += 250.0;
        }
        turn
    }

    /// The way as it is drawn: places (ECEF) a stretch apart, its corners
    /// flown as an aircraft turns.
    pub fn drawn(&self, earth: &Earth, state: &State, coach: &Coach) -> Vec<DVec3> {
        const RADIUS: f64 = 500.0;
        let turn_in = self.begins(earth, state, coach);
        let mut at = self.over(state.pos);
        let mut course = self.course(state);
        let mut out = Vec::new();
        while out.len() < 160 {
            let way = self.way(at, turn_in);
            if at.0 < 0.0 && way.on_final {
                break;
            }
            let off = turned(course, self.bearing(&way));
            course += off.clamp(-STRETCH / RADIUS, STRETCH / RADIUS);
            at = (at.0 - STRETCH * course.cos(), at.1 + STRETCH * course.sin());
            out.push(self.place(earth, at, self.height(self.way(at, turn_in).left).min(self.above(earth, state))));
        }
        out
    }

    /// Where to fly to now (ECEF).
    pub fn mark(&self, earth: &Earth, state: &State, coach: &Coach) -> DVec3 {
        let turn_in = self.begins(earth, state, coach);
        let way = self.way(self.over(state.pos), turn_in);
        let lead = self.lead(&way);
        // On the last of the way, the runway itself.
        let height = if way.left > lead { self.height(way.left - lead).min(self.above(earth, state)) } else { 0.0 };
        self.place(earth, way.along(lead), height)
    }

    /// Where the final begins: where the coach has it, or would.
    fn begins(&self, earth: &Earth, state: &State, coach: &Coach) -> f64 {
        if coach.turn_in > 0.0 { coach.turn_in } else { self.turn_in(self.over(state.pos), self.above(earth, state)) }
    }

    /// How far the threshold is over the ground, m, and where it is (ECEF).
    pub fn threshold(&self, earth: &Earth, state: &State) -> (f64, DVec3) {
        let (out, right) = self.over(state.pos);
        (out.hypot(right), self.place(earth, (0.0, 0.0), 0.0))
    }

    fn lead(&self, way: &Way) -> f64 {
        if way.on_final { (LEAD_ON_FINAL.0 * way.left).clamp(LEAD_ON_FINAL.1, LEAD) } else { LEAD }
    }

    fn above(&self, earth: &Earth, state: &State) -> f64 {
        let g = from_ecef(state.pos);
        earth.altitude(g.lat, g.lon, g.height) - self.field
    }

    /// Where the way leads now, rad right of the runway's heading.
    fn bearing(&self, way: &Way) -> f64 {
        let (at, to) = (way.corners[0], way.along(self.lead(way)));
        (to.1 - at.1).atan2(at.0 - to.0)
    }

    /// How far a course is `off`, rad right: about as far either way, one turns
    /// round on the pattern's side.
    fn round(&self, off: f64) -> f64 {
        if off.abs() > 2.6 { -self.side * off.abs() } else { off }
    }

    /// Where a turn begun now at `at` ends, rad right of the runway's heading:
    /// flown on along the way until this is straight again. So the words name
    /// the heading of the next leg, and not one that goes on with the aircraft.
    fn heads(&self, at: (f64, f64), course: f64, turn_in: f64) -> f64 {
        let flown = |(at, course, was, by, _): Turn| {
            let bearing = self.bearing(&self.way(at, turn_in));
            let off = -self.round(turned(bearing, course));
            let ends = off.abs() < STRAIGHT.0 && (turned(was, bearing).abs() < STRAIGHT.1 || by > CORNER);
            let turns = off.clamp(-STRETCH / RADIUS, STRETCH / RADIUS);
            let course = course + turns;
            ((at.0 - STRETCH * course.cos(), at.1 + STRETCH * course.sin()), course, bearing, by + turns.abs(), ends)
        };
        // The first stretch only tells how the way bends.
        let first = flown((at, course, course, 0.0, false));
        std::iter::successors(Some(first), |&turn| (!turn.4).then(|| flown(turn))).skip(1).take(STRETCHES).last().map_or(first.2, |turn| turn.2)
    }

    /// The track over the ground, rad right of the runway's heading.
    pub fn course(&self, state: &State) -> f64 {
        let v = self.site.frame.conjugate() * state.vel;
        turned(self.site.heading, v.y.atan2(v.x))
    }
}

/// What to do. Each has its section in tutorial.md (`section`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Advice {
    /// Too high: less power, and with none left the nose lower.
    HighPower,
    HighNose,
    /// Too low: more power, or the nose higher for one who is fast.
    LowPower,
    LowNose,
    /// Down so much faster than the way that it is soon too low.
    Sinks,
    /// The reverse: soon too high.
    Floats,
    /// Up on the way down, and slower: the nose lower.
    Climbs,
    FastPower,
    FastNose,
    SlowPower,
    SlowNose,
    Left,
    Right,
    /// A force is held that the trim can take away.
    TrimUp,
    TrimDown,
    /// The trim is right, and still runs.
    ReleaseUp,
    ReleaseDown,
    /// In the lesson on trim, the control let go: the nose still rises, or it
    /// falls.
    Rises,
    Falls,
}

impl Advice {
    pub const ALL: [Advice; 19] = [Advice::HighPower, Advice::HighNose, Advice::LowPower, Advice::LowNose, Advice::Sinks, Advice::Floats, Advice::Climbs, Advice::FastPower, Advice::FastNose, Advice::SlowPower, Advice::SlowNose, Advice::Left, Advice::Right, Advice::TrimUp, Advice::TrimDown, Advice::ReleaseUp, Advice::ReleaseDown, Advice::Rises, Advice::Falls];

    /// The script's section with its words.
    pub fn section(self) -> &'static str {
        match self {
            Advice::HighPower => "high-power",
            Advice::HighNose => "high-nose",
            Advice::LowPower => "low-power",
            Advice::LowNose => "low-nose",
            Advice::Sinks => "sinks",
            Advice::Floats => "floats",
            Advice::Climbs => "climbs",
            Advice::FastPower => "fast-power",
            Advice::FastNose => "fast-nose",
            Advice::SlowPower => "slow-power",
            Advice::SlowNose => "slow-nose",
            Advice::Left => "left",
            Advice::Right => "right",
            Advice::TrimUp => "trim-up",
            Advice::TrimDown => "trim-down",
            Advice::ReleaseUp => "release-up",
            Advice::ReleaseDown => "release-down",
            Advice::Rises => "rises",
            Advice::Falls => "falls",
        }
    }

    /// Whether its words name a throttle setting.
    pub fn is_power(self) -> bool {
        matches!(self, Advice::HighPower | Advice::LowPower | Advice::Sinks | Advice::Floats | Advice::FastPower | Advice::SlowPower)
    }

    /// Which way its words lead the height: 1 up, -1 down, 0 for the others.
    pub fn leads(self) -> f64 {
        match self {
            Advice::LowPower | Advice::LowNose | Advice::Sinks => 1.0,
            Advice::HighPower | Advice::HighNose | Advice::Floats | Advice::Climbs => -1.0,
            _ => 0.0,
        }
    }

    /// Whether it asks for the release of the trim.
    fn releases(self) -> bool {
        matches!(self, Advice::ReleaseUp | Advice::ReleaseDown)
    }

    /// Which of the three it is about; 3 for the trim.
    pub fn part(self) -> usize {
        match self {
            Advice::HighPower | Advice::HighNose | Advice::LowPower | Advice::LowNose | Advice::Sinks | Advice::Floats | Advice::Climbs => 0,
            Advice::FastPower | Advice::FastNose | Advice::SlowPower | Advice::SlowNose => 1,
            Advice::Left | Advice::Right => 2,
            Advice::TrimUp | Advice::TrimDown | Advice::ReleaseUp | Advice::ReleaseDown | Advice::Rises | Advice::Falls => 3,
        }
    }
}

/// The coach through a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Coach {
    /// The height above the runway, m, the airspeed, m/s, and the track, rad
    /// right of the way's.
    pub seen: Option<[Range; 3]>,
    rates: [f64; 3],
    /// How fast the first of the rates changes, m/s².
    bends: f64,
    pub said: Said<Advice>,
    /// The force held against the trim.
    #[serde(default)]
    pub trim: Trimming,
    /// Where the final begins, m out, once the way is known.
    pub turn_in: f64,
    /// How far it is on the way, m, and whether that goes round the pattern.
    pub left: f64,
    #[serde(default)]
    pub round: bool,
    /// The heading of the way, rad, as last said, and how long ago, s.
    pub heading: f64,
    /// Where the throttle is to be, 0 to 1, as last said.
    #[serde(default)]
    pub power: f64,
    /// How much of the descent is too much to come to the runway, m/s, less than 0.
    #[serde(default)]
    short: f64,
    /// How long the coach has been quiet, s.
    #[serde(default)]
    quiet: f64,
    /// Which way the last words on the height led, 1 up and -1 down, and how
    /// long ago, s.
    #[serde(default)]
    led: (f64, f64),
    /// How long the approach has not been stable near the ground, s.
    unstable: f64,
}

impl Coach {
    /// A frame of `dt` s later on the way to `arrival`. `knots`: the range of
    /// the airspeed; `most`: how many widths off is worth a word, none for
    /// one who is only watched.
    pub fn after(self, arrival: &Arrival, knots: [f64; 2], seen: &Seen, speaks: Option<bool>, dt: f64) -> Coach {
        let (state, t) = (&seen.state, &seen.telemetry);
        let at = arrival.over(state.pos);
        let above = t.altitude - arrival.field;
        // It is chosen once, and again only for one who has come much too high
        // for it: until then the words are to come down.
        let far_off = {
            let left = arrival.way(at, self.turn_in).left;
            above > arrival.height(left) + LONGER * (HEIGHT.0 + HEIGHT.1 * left) && !arrival.way(at, self.turn_in).on_final
        };
        let turn_in = if self.turn_in == 0.0 || far_off { self.turn_in.max(arrival.turn_in(at, above)) } else { self.turn_in };
        let way = arrival.way(at, turn_in);
        let margin = HEIGHT.0 + HEIGHT.1 * way.left;
        // Over the runway it goes on down to it.
        let on_it = (arrival.height(way.left) + at.0.min(0.0) * arrival.slope.tan()).max(LEAST);
        // Short of the runway, low is lower than two thirds of the way's height.
        let height = Range::about(above, on_it, margin.min(LOW * on_it), margin);
        // Level at the pattern's height until the way comes down to it.
        let height = Range { low: height.low.min(arrival.pattern - UNDER), high: if way.round { height.high.min(arrival.pattern + OVER) } else { height.high } , ..height };
        let bearing = arrival.bearing(&way);
        let near = if way.on_final { TRACK_LAST.0 + (TRACK.1 - TRACK_LAST.0) * (way.left / TRACK_LAST.1 - 1.0).clamp(0.0, 1.0) } else { TRACK.0 };
        let course = arrival.course(state);
        // Along the final its line is what counts, wherever that leads.
        let along = way.on_final && course.abs() < ALONG;
        let heads = if along { bearing } else { arrival.heads(at, course, turn_in) };
        let said = turned(arrival.site.heading, self.heading);
        let turns = self.turns();
        // A turn that is asked for goes on farther, but it does not end before.
        let ends = turns && !along && turned(said, heads) * turned(course, said) < 0.0;
        let stays = match (along, turns) {
            (false, false) => HEADS[0],
            (false, true) => HEADS[1],
            (true, true) if way.left > TRACK_LAST.1 => HEADS[2],
            (true, _) => 0.0,
        };
        let named = if self.turn_in == 0.0 || !ends && turned(said, heads).abs() > stays { heads } else { said };
        // On the way round to the heading of the next leg nothing is off.
        let off = turned(bearing, course);
        let to = turned(named, course);
        let off = if along { off } else if turns { to } else if off * to < 0.0 && off.abs() + to.abs() < 2.6 { 0.0 } else if to.abs() < off.abs() { to } else { off };
        let track = Range::about(arrival.round(off), 0.0, near, near);
        let speed = Range { now: t.ias, low: knots[0] * KNOT, high: knots[1] * KNOT };
        let heading = turned(0.0, arrival.site.heading + named);
        // One who is low far out has the time to level off with more power.
        let shaky = above < DECIDES && way.on_final && {
            // Down at this rate, it is on the ground before the runway.
            let short = at.0 < NEARLY && t.vertical_speed < 0.0 && above / -t.vertical_speed * t.ias < at.0 - BEFORE;
            short || above > on_it + 1.8 * margin || above < TOO_LOW * on_it || at.1.abs() > 20.0 + 0.05 * at.0.max(0.0) || speed.now > speed.high + 8.0 * KNOT || speed.now < speed.low - 5.0 * KNOT
        };
        let shaky = shaky || way.on_final && way.left < TURNS_IN && turned(bearing, course).abs() > LOST;
        // Where the descent of now ends, wherever on the way it is.
        let time = at.0 / state.vel.length().max(1.0);
        let lands_short = way.on_final && above < LAST && at.0 > 0.0 && above + t.vertical_speed * time < CROSSES * arrival.crossing;
        let short = if lands_short { ((above - arrival.crossing) / time + t.vertical_speed).min(0.0) } else { 0.0 };
        let next = Coach { short, turn_in, left: way.left, round: way.round, heading, unstable: if shaky { self.unstable + dt } else { 0.0 }, ..self };
        next.advised([height, speed, track], [margin, 8.0 * KNOT, near], seen, speaks, true, dt)
    }

    /// The lesson on trim, in which `goes` is the way that the aircraft goes by
    /// itself, 1 up. While the trim runs, and for a time after it, no words
    /// come that turn the last ones round.
    pub fn lets_go(self, goes: f64, dt: f64) -> Coach {
        let advice = if goes > 0.0 { Some(Advice::Rises) } else if goes < 0.0 { Some(Advice::Falls) } else { None };
        let waits = self.trim.runs() || goes * self.led.0 < 0.0 && self.led.1 < TURNS_BACK[0];
        let said = self.said.after(advice.filter(|_| advice == self.said.advice || !waits), false, dt).0;
        let led = match said.advice {
            Some(a) => (if a == Advice::Rises { 1.0 } else { -1.0 }, 0.0),
            None => (self.led.0, self.led.1 + dt),
        };
        Coach { said, led, ..self }
    }

    /// As the next step on the way begins: the way stays the same, and a turn
    /// that is begun is ended.
    pub fn carried(self) -> Coach {
        let said = if self.turns() { self.said } else { Said::default() };
        Coach { said, turn_in: self.turn_in, heading: self.heading, quiet: self.quiet, led: self.led, ..Coach::default() }
    }

    /// Whether a turn is asked for now.
    fn turns(&self) -> bool {
        self.said.advice.is_some_and(|a| a.part() == 2)
    }

    /// The same for a climb away along the runway's heading `along`, rad, or on any heading.
    pub fn climb(self, knots: [f64; 2], along: Option<f64>, seen: &Seen, dt: f64) -> Coach {
        let free = Range { now: 0.0, low: -1.0, high: 1.0 };
        let track = along.map_or(free, |h| Range::about(turned(h, seen.telemetry.heading), 0.0, TRACK.0, TRACK.0));
        let speed = Range { now: seen.telemetry.ias, low: knots[0] * KNOT, high: knots[1] * KNOT };
        // The power is full, and the nose alone sets it.
        Coach { seen: None, heading: along.unwrap_or(0.0), ..self.advised([free, speed, track], [1.0, 8.0 * KNOT, TRACK.0], seen, Some(false), false, dt) }
    }

    /// The same where nothing is watched but the trim.
    pub fn trims(self, dt: f64) -> Coach {
        let advice = self.trim.advice();
        Coach { said: self.said.after(advice, advice != self.said.advice, dt).0, trim: self.trim, ..Coach::default() }
    }

    /// Whether the approach is to be given up.
    pub fn gives_up(&self) -> bool {
        self.unstable >= UNSTABLE
    }

    /// The same over the last few hundred metres, where there is less time.
    pub fn falls_short(&self) -> bool {
        self.unstable >= SHORT && self.seen.is_some_and(|[height, ..]| height.place() < 0.0)
    }

    /// Whether the last of the approach can go on to a landing.
    pub fn lands(&self, vertical_speed: f64) -> bool {
        let near = |r: &Range| r.place().abs() < 1.6;
        self.unstable == 0.0 && vertical_speed > -SINKS && self.seen.is_some_and(|[height, speed, _]| near(&height) && near(&speed))
    }

    fn advised(self, ranges: [Range; 3], widths: [f64; 3], seen: &Seen, speaks: Option<bool>, powers: bool, dt: f64) -> Coach {
        let share = (dt / SMOOTHS).min(1.0);
        let middle = |r: &Range| r.now - r.high;
        let rates: [f64; 3] = std::array::from_fn(|i| match self.seen {
            Some(was) if i == 0 && (was[0].high - ranges[0].high).abs() > ANOTHER => self.rates[0],
            Some(was) if dt > 0.0 => self.rates[i] + ((middle(&ranges[i]) - middle(&was[i])) / dt - self.rates[i]) * share,
            _ => self.rates[i],
        });
        let bends = if self.seen.is_some() && dt > 0.0 { self.bends + ((rates[0] - self.rates[0]) / dt - self.bends) * share } else { self.bends };
        let is_said = |i: usize| self.said.advice.is_some_and(|a| a.part() == i);
        // The airspeed and the track as they will be when a remedy works. One
        // that is back in its range by then needs none; one still in it needs
        // none yet.
        let off: [f64; 3] = std::array::from_fn(|i| {
            // What is said stays true until it is well inside.
            let inside = if is_said(i) { WELL * (ranges[i].high - ranges[i].low).min(2.0 * widths[i]) } else { 0.0 };
            let range = Range { now: ranges[i].now, low: ranges[i].low + inside, high: ranges[i].high - inside };
            let soon = Range { now: range.now + rates[i] * AHEAD[i], ..range }.off();
            let now = range.off();
            if now * soon > 0.0 { if now.abs() < soon.abs() { now } else { soon } } else { 0.0 }
        });
        // The height has the longest way back, so it is led by how fast it
        // changes: level with the way inside the range, back to it outside.
        let (height, near) = (ranges[0], ranges[0].now < LAST);
        let whole = (height.high - height.low).min(2.0 * widths[0]);
        let ([under, over], back) = if near { INSIDE_LAST } else { INSIDE };
        let out = Range { now: height.now, low: height.low + under * whole, high: height.high - over * whole }.off();
        let wants = (-out / back).clamp(if near { -FASTEST_LAST } else { -FASTEST }, FASTEST);
        let leaves = if self.short < 0.0 { (rates[0] - wants).min(self.short) } else { rates[0] - wants };
        let least = LEAVES * (if is_said(0) || height.off() != 0.0 { 0.5 } else { 1.0 }) * (if near { 0.5 } else { 1.0 });
        // A remedy that works already has its time.
        let works = leaves * (leaves + bends * WORKS) <= 0.0 || (leaves + bends * WORKS).abs() < 0.5 * least;
        // Down faster than the way is right for one who is high, and up for one
        // who is low, until the way comes near.
        let then = Range { now: height.now + rates[0] * NEARS, ..height };
        let mends = leaves * height.place() < 0.0 && [height, then].iter().all(|r| r.place() * height.place().signum() > 0.3);
        let climbs = if leaves.abs() > least && !works && !mends { leaves } else { 0.0 };
        let least = match speaks {
            None => f64::INFINITY,
            Some(busy) => if busy { FAR } else { 0.0 },
        };
        let turns = off[2].abs() / widths[2];
        let turns = if turns > TURNED_AWAY.0 { TURNED_AWAY.1 } else { turns.min(TURNS) };
        let matter = [height.place().abs().max(climbs.abs() / (2.0 * LEAVES)), off[1].abs() / widths[1], turns];
        let throttle = seen.controls.throttle;
        // The power sets how fast the aircraft gains or loses energy, whether
        // as height or as airspeed; the nose only trades the two.
        let gains = {
            let (v, middle) = (ranges[1].now, (ranges[1].low + ranges[1].high) / 2.0);
            let quickens = ((middle - v) / SPEEDS.0).clamp(-SPEEDS.1, SPEEDS.1);
            -leaves + v / sim::atmosphere::G0 * (quickens - rates[1])
        };
        // Little less at a time near the ground, and no more over the runway.
        let (less, more) = (if near { LESS } else { 1.0 }, if self.left > 0.0 { 1.0 } else { 0.0 });
        let needs = (throttle + (gains / LIFTS).clamp(-less, more)).clamp(0.0, 1.0);
        let short = if powers { needs - throttle } else { 0.0 };
        let lands_short = self.short < 0.0 && short > 0.0;
        let is_power = self.said.advice.is_some_and(Advice::is_power);
        // The throttle is where the words have it.
        let reached = is_power && !lands_short && (throttle - self.power).abs() <= REACHED;
        let powered = !reached && short.abs() > if lands_short || is_power { REACHED } else { POWER };
        let (fast, slow) = (off[1] > 0.0, off[1] < 0.0);
        let (high, low) = (height.place() > 0.8, height.place() < -0.8);
        let speed = ranges[1].place();
        let far_slow = ranges[1].now < ranges[1].low - FAR_SLOW;
        let zooms = climbs > 0.0 && !fast && seen.telemetry.vertical_speed > ZOOMS && rates[1] < 0.0;
        // The power would do for the height and the airspeed together, but the
        // airspeed is spent only by the nose.
        let dives = self.short < 0.0 && speed > 0.0 && !powered;
        // One who is low as well needs the power more than the nose.
        let vertical = if far_slow && slow && !(low && powered && short > 0.0) {
            Some(Advice::SlowNose)
        } else if zooms {
            Some(Advice::Climbs)
        } else if low && climbs < 0.0 && speed > TRADES || dives {
            // The nose trades the one for the other at once.
            Some(Advice::LowNose)
        } else if high && climbs > 0.0 && speed < -TRADES {
            Some(Advice::HighNose)
        } else if powered && short > 0.0 {
            Some(if low { Advice::LowPower } else if slow { Advice::SlowPower } else { Advice::Sinks })
        } else if powered {
            Some(if high { Advice::HighPower } else if fast { Advice::FastPower } else { Advice::Floats })
        } else if fast {
            Some(if low { Advice::LowNose } else { Advice::FastNose })
        } else if slow {
            Some(if high { Advice::HighNose } else { Advice::SlowNose })
        } else if low && climbs < 0.0 && speed > 0.0 {
            // The power is right or full: the nose climbs as far as the airspeed lets it.
            Some(Advice::LowNose)
        } else if high && climbs > 0.0 && speed < 0.5 {
            Some(Advice::HighNose)
        } else {
            None
        };
        let across = if off[2] > 0.0 { Some(Advice::Left) } else if off[2] < 0.0 { Some(Advice::Right) } else { None };
        // Too slow comes first: it ends in a stall.
        let of_height = matter[0] * f64::from(climbs != 0.0) * (if near { MORE } else { 1.0 });
        let most = of_height.max(matter[1] * if slow { 2.0 } else { 1.0 }).max(if powered { (short.abs() / POWER).min(POWERS) } else { 0.0 });
        let saves = near && powered && short > 0.0;
        let most = if saves { most.max(SAVES) } else { most };
        // The trim is for a speed in its range. A light force waits until nothing
        // else is off; a heavy one makes all the rest harder to fly.
        // One who is low and near the ground, or goes on down, is not to look at
        // the trim.
        let trim = self.trim.advice().filter(|a| a.releases() || speed.abs() < 1.0 && !(low && (near || climbs < 0.0) || near && lands_short)).map(|a| (a, if a.releases() { FAR + 0.1 } else { self.trim.off.abs() / BURDEN }));
        let wants = [vertical.map(|a| (a, most)), across.map(|a| (a, matter[2])), trim].map(|w| w.filter(|(a, m)| *m > if a.part() == 2 && self.turns() { 0.0 } else { least }));
        let best = wants.into_iter().flatten().max_by(|a, b| a.1.total_cmp(&b.1));
        let still = self.said.advice.and_then(|a| wants.into_iter().flatten().find(|(b, _)| *b == a));
        let meant = match (still, best) {
            // A turn that is begun is ended first.
            (Some((a, _)), Some((_, most))) if a.part() == 2 && most < URGENT => Some(a),
            (Some((a, m)), Some((_, most))) if most < MORE * m => Some(a),
            (_, best) => best.map(|(a, _)| a),
        };
        // The words on the trim go away at once when it is right, and give way at
        // once to what matters more.
        let at_once = speaks.is_none() && !self.turns() || is_said(3) && meant != self.said.advice || saves && is_said(2) && meant.is_some_and(|a| a.part() < 2);
        let urgent = lands_short || dives || (near || low) && climbs < 0.0 && height.place() < 0.0 || far_slow || zooms || best.is_some_and(|(_, m)| m > URGENT);
        // The words that are said stay or go; others come after a pause.
        let waits = |a: Advice| self.said.advice.is_some() && !a.releases()
            || self.quiet < CALM.0 && (self.left > CALM.1 || a.part() == 3)
            || self.quiet < PULLS && a.is_power() && !near
            || a.leads() * self.led.0 < 0.0 && self.led.1 < TURNS_BACK[near as usize];
        let meant = meant.filter(|&a| self.said.advice == Some(a) || !waits(a) || urgent);
        let (said, new) = self.said.after(meant, at_once, dt);
        // A number stays until the throttle is there.
        let needs = if lands_short { needs.max(throttle + MORE_POWER).min(1.0) } else { needs };
        let power = if said.advice.is_some_and(Advice::is_power) && (new || (needs - self.power).abs() > WRONG && said.stood > HOLDS || lands_short && needs > self.power + MORE_POWER) { (needs * 20.0).round() / 20.0 } else { self.power };
        let leads = said.advice.map_or(0.0, Advice::leads);
        let led = if leads != 0.0 { (leads, 0.0) } else { (self.led.0, self.led.1 + dt) };
        Coach { seen: Some(ranges), rates, bends, said, power, led, quiet: if said.advice.is_some() { 0.0 } else { self.quiet + dt }, ..self }
    }
}
