//! What a way's tags leave open, filled by rule: how wide it is, how
//! many lanes, what is painted on it, and from how far it is drawn.
//!
//! A rule belongs to a jurisdiction, because roads are built and
//! painted to national and state standards: `Jurisdiction` is the key.
//! Today there are the United States (`Us`) and California (`UsCa`),
//! which paints its lane lines to its own manual. A map of another
//! country needs its own entry; `Jurisdiction::named` refuses a name it
//! has no rules for, rather than paint Germany as California.
//!
//! # Width
//!
//! In order: the way's `width` tag; its `lanes` tag times the lane
//! width of its class, plus the shoulders of its class; the usual
//! number of lanes of its class likewise. `Basis` records which.
//!
//! United States (ft; `geometry`):
//!
//! | class | lane | shoulders left, right | lanes if untagged | source |
//! |---|---|---|---|---|
//! | motorway | 12 | 4, 10; 10, 10 with three lanes or more a carriageway | 2 a carriageway | the Interstate standards, [1] |
//! | trunk | 12 | 4, 8 one way; 8, 8 | 2 | [2]: arterials 10 to 12, shoulders 2 to 8 |
//! | ramp, link | 12 | 4, 8 | 1 | [2]: ramps 12 to 30; [3] 504.3: 12, "4 feet on the left and 8 feet on the right" |
//! | primary | 12 | none: kerbed | 2 | [2]: urban arterials 10 to 12 |
//! | secondary, tertiary | 11 | none | 2 | [2]: collectors 10 to 12 |
//! | street | 10 | 7, 7: parking | 2 | [2]: local streets 9 to 12; the parking lanes are an assumption, below |
//! | service | 12 | none | 1 | a single lane |
//! | track | 10 | none | 1 | a single lane |
//! | cycleway | 10 (the path) | | | [4] |
//! | footway, path | 5 (the walk) | | | [5] |
//! | rail | 56½ in between the rails | ties of 8½ ft and 12 in of ballast beyond them | 1 | [6] |
//!
//! California differs in one number: a freeway of two lanes a
//! carriageway has a left shoulder of 5 ft ([3], table 302.1).
//!
//! 1. Federal Highway Administration, "Mitigation Strategies for Design
//!    Exceptions", FHWA-SA-07-011, 2007, chapter 3, on AASHTO's "A
//!    Policy on Design Standards: Interstate System": lanes of 12 ft;
//!    "the paved width of the right shoulder shall not be less than 10
//!    feet"; "on a four-lane section, the paved width of the left
//!    shoulder shall be at least 4 feet"; "on sections with six or more
//!    lanes, a 10-foot paved width for the left shoulder should be
//!    provided".
//! 2. The same, tables 3 and 7: the ranges of lane and shoulder width
//!    of AASHTO's "A Policy on Geometric Design of Highways and
//!    Streets". Within a range the choice here is a rule.
//! 3. California Department of Transportation, "Highway Design Manual",
//!    7th edition: index 301.1 (lanes of 12 ft), table 302.1
//!    (shoulders), index 504.3 (ramps).
//! 4. AASHTO, "Guide for the Development of Bicycle Facilities", 4th
//!    edition, 2012, 5.2.1: "The minimum paved width for a
//!    two-directional shared use path is 10 ft".
//! 5. FHWA, "Designing Sidewalks and Trails for Access", part I, 1999,
//!    chapter 4: "most guidelines require sidewalk design widths to be
//!    at least 1.525 m (60 in) wide".
//! 6. US Department of Defense, "Railroad Design and Rehabilitation",
//!    UFC 4-860-01, 2022: C-3.10.1, "Standard Gage is 56-1/2 in.";
//!    5-14.1.2, "Use minimum 8.5-ft (2.6 m) length ties"; 5-12.5,
//!    "Increase shoulder ballast width to 12-in. (300 mm) for track
//!    with continuously welded rail".
//!
//! Not from a source read: the 7 ft of parking either side of a street
//! (the Green Book is said to give 7 to 8 ft; it is not public), which
//! makes a street 34 ft between kerbs; and the 70 mm of a rail's head.
//!
//! A way that is not one-way and has no `lanes` tag has the class's
//! usual number in all; one that is one-way has half of it.
//!
//! # Paint
//!
//! The Manual on Uniform Traffic Control Devices (FHWA, 11th edition,
//! December 2023), part 3:
//!
//! - Yellow separates traffic going opposite ways and is the left edge
//!   of a divided highway's roadway, a one-way street or a ramp; white
//!   separates lanes going the same way and is the right edge (3A.03).
//! - A normal line is 4 to 6 in wide; the space within a double line
//!   "should not exceed two times the line width"; a broken line is
//!   "10-foot line segments and 30-foot gaps" (3A.04). The rule paints
//!   4 in and a space as wide as a line.
//! - Centre lines are required on paved urban arterials and collectors
//!   of 20 ft or more with 6,000 vehicles a day, and on any undivided
//!   road of three lanes or more (3B.02); with four lanes or more they
//!   are a double solid line (3B.01). Edge lines are required on
//!   freeways and expressways (3B.10), white on the right and yellow on
//!   the left of a one-way roadway (3B.09). Lane lines are required on
//!   freeways (3B.06). So streets and service roads get no paint, and
//!   only motorways, trunks and their ramps get edge lines: a rule from
//!   the class, since the map has no traffic counts.
//! - Where passing is allowed the centre line of a two-lane road is
//!   broken; the map does not say where, and around towns it rarely
//!   is. The rule paints the double solid line everywhere.
//! - A road with an odd number of lanes, three or more, both ways, is
//!   taken to have a two-way left-turn lane in the middle: "a normal
//!   width broken yellow line and a normal width solid yellow line",
//!   "the broken line toward the two-way left-turn lane" (3B.05).
//!
//! California (California MUTCD, 2026 edition, chapter 3A): lines on
//! state highways are 6 in wide, on other roads at least 4 in (3A.04);
//! lane lines are 12 ft with gaps of 36 ft at 45 mph and more (figure
//! 3A-102(CA), details 11 to 12A; 12A is the freeways') and 7 ft with
//! 17 ft at 40 mph and less (details 8 to 9A); the two lines of a
//! double yellow are 3 in apart (figure 3A-104(CA), details 21 and
//! 22). Motorways, trunks and their ramps are taken as fast state
//! highways and the rest as slow local roads: a rule, since the map's
//! speed limits are sparse. The lidar over the Dumbarton Bridge has the
//! first pattern (README, Landmarks: a cycle of 14.61 m).
//!
//! Lane lines, lanes and the centre are placed from the number of lanes
//! alone: every lane the same width, the centre in the middle. Turn
//! lanes, tapers, gores, stop lines, crossings, arrows, words and
//! raised markers are not drawn.
//!
//! # How far a road is seen
//!
//! A tile of level `L` holds the classes whose `min_level` is `L` or
//! less. So that nothing appears when a finer tile takes over, a class
//! of `min_level` `M` is faded out by the shader where a pixel is
//! larger than a quarter of the sample spacing of level `M`, and gone
//! at half of it, which is where a tile of level `M - 1` may be drawn
//! instead (`app::terrain_view`, `SHARP_ENOUGH`). On top of that every
//! road is as faint as the share of a pixel it covers.
//!
//! For motorways and trunks (level 7: gone where a pixel is 305 m) and
//! primary roads (level 8, 153 m) that is where they would be a
//! fifteenth of a pixel wide and gone anyway. The lesser classes go
//! earlier than their width alone would have them, because the tiles
//! that would hold every street of a city at once are megabytes: a
//! street is gone where a pixel is 19 m, a third of a pixel wide. What
//! the eye loses is the fine grey grain of a city seen from 15 km and
//! more. `min_level` is that choice, made on the sizes in the README.

use crate::class::{Class, Surface};
use crate::dimensions::Basis;

const FOOT: f64 = 0.3048;
const INCH: f64 = 0.0254;

/// Whose standards a way was built and painted to.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Jurisdiction {
    /// The United States, where a state has no entry of its own.
    Us = 0,
    /// California.
    UsCa = 1,
}

impl Jurisdiction {
    /// By ISO 3166 code: "US", "US-CA".
    pub fn named(code: &str) -> Result<Jurisdiction, String> {
        match code {
            "US" => Ok(Jurisdiction::Us),
            "US-CA" => Ok(Jurisdiction::UsCa),
            other => Err(format!("no road rules for {other}: road/src/rules.rs has US and US-CA")),
        }
    }

    /// By its number in a tile's header.
    pub fn from_u8(n: u8) -> Option<Jurisdiction> {
        [Jurisdiction::Us, Jurisdiction::UsCa].get(n as usize).copied()
    }

    pub fn code(self) -> &'static str {
        match self {
            Jurisdiction::Us => "US",
            Jurisdiction::UsCa => "US-CA",
        }
    }
}

/// What is painted along a way, as an entry of `STYLES`. The numbers
/// are the file's and the shader's.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Style {
    /// Nothing.
    Plain = 0,
    /// United States: a freeway, an expressway or a ramp. Edge lines,
    /// lane lines, a centre line if it runs both ways.
    UsHighway = 1,
    UsCaHighway = 2,
    /// United States: an arterial or a collector. A centre line and
    /// lane lines.
    UsStreet = 3,
    UsCaStreet = 4,
    /// A railway track: its two rails.
    Rails = 5,
}

/// How a style is painted: what the shader reads (`RoadStyle` in
/// roads.wgsl). Lengths in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Half the width of a line.
    pub half_width: f32,
    /// A broken line's stripe and the length of stripe and gap together.
    pub stripe: f32,
    pub cycle: f32,
    /// From the middle of a double line to the middle of each of its two.
    pub double: f32,
    /// A centre line where the way runs both ways.
    pub centre: bool,
    /// Lines at the edges of the travelled way.
    pub edges: bool,
    /// Lines between lanes going the same way.
    pub lanes: bool,
    /// The lines are rails, not paint.
    pub rails: bool,
}

const fn paint(inches: f64, space_inches: f64, stripe_ft: f64, gap_ft: f64, edges: bool) -> Paint {
    Paint {
        half_width: (inches * INCH / 2.0) as f32,
        stripe: (stripe_ft * FOOT) as f32,
        cycle: ((stripe_ft + gap_ft) * FOOT) as f32,
        double: ((inches + space_inches) * INCH / 2.0) as f32,
        centre: true,
        edges,
        lanes: true,
        rails: false,
    }
}

/// The paint of each `Style`, by its number: the module's notes say
/// where each number is from.
pub const STYLES: [Paint; 6] = [
    Paint { half_width: 0.0, stripe: 0.0, cycle: 0.0, double: 0.0, centre: false, edges: false, lanes: false, rails: false },
    paint(4.0, 4.0, 10.0, 30.0, true),
    paint(6.0, 3.0, 12.0, 36.0, true),
    paint(4.0, 4.0, 10.0, 30.0, false),
    paint(4.0, 3.0, 7.0, 17.0, false),
    // The head of a rail, about 70 mm.
    Paint { half_width: 0.035, stripe: 0.0, cycle: 0.0, double: 0.0, centre: false, edges: true, lanes: false, rails: true },
];

impl Style {
    pub fn from_u8(n: u8) -> Option<Style> {
        [Style::Plain, Style::UsHighway, Style::UsCaHighway, Style::UsStreet, Style::UsCaStreet, Style::Rails].get(n as usize).copied()
    }

    pub fn paint(self) -> Paint {
        STYLES[self as usize]
    }

    fn of(class: Class, jurisdiction: Jurisdiction) -> Style {
        let california = jurisdiction == Jurisdiction::UsCa;
        match class {
            Class::Motorway | Class::Trunk | Class::Ramp | Class::Link => {
                if california { Style::UsCaHighway } else { Style::UsHighway }
            }
            Class::Primary | Class::Secondary | Class::Tertiary => {
                if california { Style::UsCaStreet } else { Style::UsStreet }
            }
            Class::Rail | Class::LightRail => Style::Rails,
            _ => Style::Plain,
        }
    }
}

/// Standard gauge, m: 56½ in.
pub const GAUGE: f64 = 56.5 * INCH;

/// A class's cross-section where nothing is tagged: the module's table.
struct Geometry {
    /// The width of a lane, m.
    lane: f64,
    /// Shoulders left and right of the travelled way, m, for a one-way
    /// roadway; and for one that runs both ways.
    one_way: [f64; 2],
    two_way: [f64; 2],
    /// Lanes in all of a way that runs both ways.
    lanes: u8,
}

fn geometry(class: Class, lanes: Option<u8>, jurisdiction: Jurisdiction) -> Geometry {
    let ft = |left: f64, right: f64| [left * FOOT, right * FOOT];
    let simple = |lane_ft: f64, lanes: u8| Geometry { lane: lane_ft * FOOT, one_way: [0.0; 2], two_way: [0.0; 2], lanes };
    match class {
        Class::Motorway => Geometry {
            lane: 12.0 * FOOT,
            one_way: match (lanes.is_some_and(|n| n >= 3), jurisdiction) {
                (true, _) => ft(10.0, 10.0),
                (false, Jurisdiction::UsCa) => ft(5.0, 10.0),
                (false, Jurisdiction::Us) => ft(4.0, 10.0),
            },
            two_way: ft(10.0, 10.0),
            lanes: 4,
        },
        Class::Trunk => Geometry { lane: 12.0 * FOOT, one_way: ft(4.0, 8.0), two_way: ft(8.0, 8.0), lanes: 2 },
        Class::Ramp | Class::Link => Geometry { lane: 12.0 * FOOT, one_way: ft(4.0, 8.0), two_way: ft(4.0, 4.0), lanes: 2 },
        Class::Primary => simple(12.0, 2),
        Class::Secondary | Class::Tertiary => simple(11.0, 2),
        Class::Street => Geometry { lane: 10.0 * FOOT, one_way: ft(7.0, 7.0), two_way: ft(7.0, 7.0), lanes: 2 },
        Class::Service => simple(12.0, 1),
        Class::Track => simple(10.0, 1),
        Class::Cycleway => simple(10.0, 1),
        Class::Footway | Class::Path => simple(5.0, 1),
        Class::Rail | Class::LightRail => {
            // Ties of 8 ft 6 in and a foot of ballast beyond each end.
            let shoulder = (8.5 * FOOT + 2.0 * FOOT - GAUGE) / 2.0;
            Geometry { lane: GAUGE, one_way: [shoulder; 2], two_way: [shoulder; 2], lanes: 1 }
        }
    }
}

/// The coarsest level of tile a class is in: "How far a road is seen".
pub fn min_level(class: Class, minor: bool) -> u8 {
    let level = match class {
        Class::Motorway | Class::Trunk => 7,
        Class::Primary => 8,
        Class::Secondary | Class::Ramp | Class::Link | Class::Rail => 9,
        Class::Tertiary => 10,
        Class::Street | Class::LightRail => 11,
        Class::Service | Class::Track => 12,
        Class::Cycleway | Class::Footway | Class::Path => 13,
    };
    // Driveways, the aisles of car parks, sidings: a level later.
    if minor { (level + 1).min(13) } else { level }
}

/// A way as it is drawn.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Described {
    pub class: Class,
    pub surface: Surface,
    pub style: Style,
    /// Lanes in all.
    pub lanes: u8,
    pub one_way: bool,
    /// The way is drawn against its nodes' order (`oneway=-1`), so that
    /// left and right are those of its traffic.
    pub reversed: bool,
    /// The paved width, shoulders included, m.
    pub width: f64,
    /// Of that, the shoulders left and right of the travelled way, m.
    pub shoulders: [f64; 2],
    pub min_level: u8,
    pub basis: Basis,
}

/// A length a `width` tag gives, m: "7", "7.5 m", "24 ft", "24'".
fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let (number, unit) = match text.find(|c: char| !(c.is_ascii_digit() || c == '.')) {
        Some(at) => (&text[..at], text[at..].trim()),
        None => (text, ""),
    };
    let value: f64 = number.parse().ok()?;
    let metres = match unit {
        "" | "m" => value,
        "ft" | "'" | "feet" => value * FOOT,
        _ => return None,
    };
    (metres > 0.5 && metres < 100.0).then_some(metres)
}

/// Why a way with a class is not drawn.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Omitted {
    /// `bridge=*`: its deck is above the ground by a height nothing
    /// says. README, Roads.
    Bridge,
    /// `tunnel=*`, `covered=*`, `indoor=*`: not seen from the air.
    Tunnel,
    /// `area=yes`: a square, not a line.
    Area,
    /// `footway=crossing`: paint on a road, which is not drawn.
    Crossing,
}

/// What a way with these tags is, as it is drawn; `Ok(None)` if it is
/// not a road or railway that is drawn at all.
pub fn describe<'t>(tag: &dyn Fn(&str) -> Option<&'t str>, jurisdiction: Jurisdiction) -> Result<Option<Described>, Omitted> {
    let Some(class) = Class::of(tag) else {
        return Ok(None);
    };
    let is = |key: &str, values: &[&str]| tag(key).is_some_and(|v| values.contains(&v));
    let set = |key: &str| tag(key).is_some_and(|v| v != "no");
    if set("bridge") {
        return Err(Omitted::Bridge);
    }
    if set("tunnel") || set("covered") || set("indoor") || is("location", &["underground"]) {
        return Err(Omitted::Tunnel);
    }
    if is("area", &["yes"]) {
        return Err(Omitted::Area);
    }
    if is("footway", &["crossing"]) || is("path", &["crossing"]) || is("cycleway", &["crossing"]) {
        return Err(Omitted::Crossing);
    }

    let reversed = is("oneway", &["-1", "reverse"]);
    let one_way = !class.is_railway()
        && (is("oneway", &["yes", "true", "1", "-1", "reverse"])
            || is("junction", &["roundabout", "circular"])
            || (matches!(class, Class::Motorway | Class::Ramp) && !is("oneway", &["no"])));
    let tagged_lanes = tag("lanes")
        .and_then(|v| v.split(';').next()?.trim().parse::<u8>().ok())
        .filter(|n| (1..=12).contains(n))
        // A railway's `lanes` would be nonsense; a way is one track.
        .filter(|_| !class.is_railway());
    let geometry = geometry(class, tagged_lanes, jurisdiction);
    let lanes = tagged_lanes.unwrap_or(if one_way { (geometry.lanes / 2).max(1) } else { geometry.lanes });
    let shoulders = if one_way { geometry.one_way } else { geometry.two_way };
    let by_rule = lanes as f64 * geometry.lane + shoulders[0] + shoulders[1];
    // A tagged width is the paved width. Its shoulders are the class's
    // as far as that leaves lanes of nine feet, the least the Green
    // Book has.
    let tagged_width = tag("width").and_then(length).filter(|_| !class.is_railway());
    let (width, shoulders) = match tagged_width {
        Some(width) => {
            let spare = (width - lanes as f64 * 9.0 * FOOT).max(0.0);
            let scale = (spare / (shoulders[0] + shoulders[1]).max(1e-9)).min(1.0);
            (width, [shoulders[0] * scale, shoulders[1] * scale])
        }
        None => (by_rule, shoulders),
    };
    let tagged_surface = tag("surface").and_then(Surface::tagged).filter(|_| !class.is_railway());
    let surface = tagged_surface.unwrap_or(Surface::usual(class));
    let minor = is("service", &["driveway", "parking_aisle", "drive-through", "yard", "siding", "spur", "crossover"]);
    Ok(Some(Described {
        class,
        surface,
        // Paint is for sealed roads.
        style: if surface == Surface::Unpaved { Style::Plain } else { Style::of(class, jurisdiction) },
        lanes,
        one_way,
        reversed,
        width,
        shoulders,
        min_level: min_level(class, minor),
        basis: Basis { width: tagged_width.is_some(), lanes: tagged_lanes.is_some(), surface: tagged_surface.is_some() },
    }))
}

/// The colour of a painted line, or a rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    White,
    Yellow,
    /// The head of a rail: steel, not paint.
    Rail,
}

/// A line painted along a way, as the terrain's shader paints it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintedLine {
    /// Its middle, m to the right of the way's middle looking along its
    /// traffic (along its nodes for one that runs both ways).
    pub offset: f64,
    pub half_width: f64,
    /// For a broken line, its stripe and the length of stripe and gap
    /// together, m, the first stripe beginning where the way does.
    pub dashes: Option<(f64, f64)>,
    pub colour: Colour,
}

/// The lines a way is painted with: the same lines, in the same places,
/// as `road_paint` in `render/shaders/roads.wgsl` paints on the ground,
/// for a deck that carries the way to paint as the road runs on to it.
/// The shoulders are taken in the table's units of 0.2 m, as the shader
/// has them (`grid`).
pub fn lines(d: &Described) -> Vec<PaintedLine> {
    let paint = d.style.paint();
    if d.lanes < 1 || paint.half_width <= 0.0 {
        return Vec::new();
    }
    let lanes = d.lanes as f64;
    let quantum = |m: f64| ((m * 5.0).round().min(63.0)) / 5.0;
    let (left, right) = (quantum(d.shoulders[0]), quantum(d.shoulders[1]));
    let half = d.width / 2.0;
    let lane = (d.width - left - right) / lanes;
    let half_width = paint.half_width as f64;
    let double = paint.double as f64;
    let dashes = Some((paint.stripe as f64, paint.cycle as f64));
    let line = |offset: f64, dashes: Option<(f64, f64)>, colour: Colour| PaintedLine { offset, half_width, dashes, colour };
    let mut out = Vec::new();
    for k in 0..=d.lanes {
        let at = -half + left + k as f64 * lane;
        let kf = k as f64;
        if k == 0 || k == d.lanes {
            if paint.rails {
                out.push(line(at, None, Colour::Rail));
            } else if paint.edges {
                out.push(line(at, None, if k == 0 && d.one_way { Colour::Yellow } else { Colour::White }));
            }
            continue;
        }
        if !d.one_way {
            let middle = lanes / 2.0;
            if kf == middle {
                if paint.centre {
                    out.push(line(at - double, None, Colour::Yellow));
                    out.push(line(at + double, None, Colour::Yellow));
                }
                continue;
            }
            if lanes >= 3.0 && (kf - middle).abs() == 0.5 {
                // Either side of a two-way left-turn lane: solid outside,
                // broken towards the lane.
                if paint.centre {
                    let towards = if kf < middle { 1.0 } else { -1.0 };
                    out.push(line(at - towards * double, None, Colour::Yellow));
                    out.push(line(at + towards * double, dashes, Colour::Yellow));
                }
                continue;
            }
        }
        if paint.lanes {
            out.push(line(at, dashes, Colour::White));
        }
    }
    out
}

/// Where a class first held at `min_level` is drawn no more: it begins
/// to fade where a pixel is the first of these, m, and is gone at the
/// second (`road_fade` in roads.wgsl; "How far a road is seen"). What
/// carries the way, a bridge, is faded out with it.
pub fn fade(min_level: u8) -> [f64; 2] {
    let spacing = crate::dimensions::spacing(min_level);
    [0.25 * spacing, 0.5 * spacing]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn described(tags: &[(&str, &str)]) -> Result<Option<Described>, Omitted> {
        describe(&|key| tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v), Jurisdiction::UsCa)
    }

    fn road(tags: &[(&str, &str)]) -> Described {
        described(tags).unwrap().unwrap()
    }

    #[test]
    fn a_freeway_carriageway_is_its_lanes_and_shoulders() {
        // US 101 through Palo Alto: five lanes one way.
        let wide = road(&[("highway", "motorway"), ("lanes", "5")]);
        assert!(wide.one_way && wide.basis.lanes && !wide.basis.width);
        assert!((wide.width - 80.0 * FOOT).abs() < 1e-9, "{}", wide.width);
        assert_eq!(wide.shoulders, [10.0 * FOOT, 10.0 * FOOT]);
        assert_eq!((wide.style, wide.min_level), (Style::UsCaHighway, 7));
        // Two lanes: the narrow left shoulder.
        let narrow = road(&[("highway", "motorway")]);
        assert_eq!(narrow.lanes, 2);
        assert!((narrow.width - 39.0 * FOOT).abs() < 1e-9);
    }

    #[test]
    fn a_street_has_two_lanes_and_parking_and_no_paint() {
        let street = road(&[("highway", "residential")]);
        assert!((street.width - 34.0 * FOOT).abs() < 1e-9);
        assert_eq!((street.lanes, street.one_way, street.style, street.surface), (2, false, Style::Plain, Surface::Asphalt));
        assert_eq!(street.basis, Basis::default());
        assert_eq!(street.min_level, 11);
        assert_eq!(road(&[("highway", "service"), ("service", "driveway")]).min_level, 13);
    }

    #[test]
    fn tags_come_before_rules() {
        let wide = road(&[("highway", "tertiary"), ("width", "40 ft"), ("lanes", "4"), ("surface", "concrete")]);
        assert!((wide.width - 40.0 * FOOT).abs() < 1e-9);
        assert_eq!((wide.lanes, wide.surface), (4, Surface::Concrete));
        assert_eq!(wide.basis, Basis { width: true, lanes: true, surface: true });
        assert_eq!(length("7.5"), Some(7.5));
        assert_eq!(length("12 m"), Some(12.0));
        assert_eq!(length("24'"), Some(24.0 * FOOT));
        assert_eq!(length("narrow"), None);
        // A gravel road has no paint whatever its class.
        assert_eq!(road(&[("highway", "tertiary"), ("surface", "gravel")]).style, Style::Plain);
    }

    #[test]
    fn what_cannot_be_placed_or_seen_is_left_out() {
        assert_eq!(described(&[("highway", "motorway"), ("bridge", "yes")]), Err(Omitted::Bridge));
        assert_eq!(described(&[("highway", "primary"), ("bridge", "viaduct")]), Err(Omitted::Bridge));
        assert_eq!(described(&[("railway", "subway"), ("tunnel", "yes")]), Err(Omitted::Tunnel));
        assert_eq!(described(&[("highway", "footway"), ("footway", "crossing")]), Err(Omitted::Crossing));
        assert_eq!(described(&[("highway", "pedestrian"), ("area", "yes")]), Err(Omitted::Area));
        assert!(described(&[("highway", "primary"), ("bridge", "no")]).is_ok());
        assert_eq!(described(&[("aeroway", "runway")]), Ok(None));
    }

    #[test]
    fn a_track_of_a_railway_is_its_ties_and_ballast() {
        let track = road(&[("railway", "rail"), ("lanes", "3"), ("width", "30")]);
        assert!((track.width - 10.5 * FOOT).abs() < 1e-9);
        assert!((track.width - track.shoulders[0] - track.shoulders[1] - GAUGE).abs() < 1e-9);
        assert_eq!((track.style, track.surface, track.lanes, track.one_way), (Style::Rails, Surface::Ballast, 1, false));
    }

    #[test]
    fn every_jurisdiction_has_a_name_and_others_are_refused() {
        assert_eq!(Jurisdiction::named("US-CA"), Ok(Jurisdiction::UsCa));
        assert_eq!(Jurisdiction::named(Jurisdiction::Us.code()), Ok(Jurisdiction::Us));
        assert!(Jurisdiction::named("DE").is_err());
    }

    #[test]
    fn styles_have_their_numbers() {
        for n in 0..STYLES.len() as u8 {
            assert_eq!(Style::from_u8(n).unwrap() as u8, n);
        }
        assert_eq!(Style::from_u8(STYLES.len() as u8), None);
        // California's fast lane line is the one the lidar found on
        // the Dumbarton Bridge: a cycle of 48 ft.
        assert!((Style::UsCaHighway.paint().cycle - 14.63).abs() < 0.005);
    }
    #[test]
    fn a_road_s_lines_are_where_the_shader_paints_them() {
        // A freeway carriageway of three lanes: edges, yellow on the
        // left, and two broken lane lines, 12 ft lanes from 10 ft
        // shoulders.
        let freeway = road(&[("highway", "motorway"), ("lanes", "3")]);
        let lines = lines(&freeway);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].colour, Colour::Yellow);
        assert!((lines[0].offset - (-freeway.width / 2.0 + 3.0)).abs() < 0.01, "{:?}", lines[0]);
        // The shoulders in units of 0.2 m, as the table has them: a few
        // centimetres on a lane.
        assert!((lines[1].offset - lines[0].offset - 12.0 * FOOT).abs() < 0.05);
        assert!(lines[1].dashes.is_some() && lines[3].dashes.is_none());
        assert_eq!(lines[3].colour, Colour::White);
        // A two-way primary road of four lanes: a double yellow in the
        // middle, a broken white line either side, no edges.
        let primary = road(&[("highway", "primary"), ("lanes", "4")]);
        let lines = super::lines(&primary);
        let yellow: Vec<f64> = lines.iter().filter(|l| l.colour == Colour::Yellow).map(|l| l.offset).collect();
        assert_eq!(yellow.len(), 2);
        assert!((yellow[0] + yellow[1]).abs() < 1e-9 && yellow[1] > 0.0);
        assert_eq!(lines.iter().filter(|l| l.colour == Colour::White).count(), 2);
        // Five lanes both ways: a turn lane in the middle.
        let turning = super::lines(&road(&[("highway", "primary"), ("lanes", "5")]));
        assert_eq!(turning.iter().filter(|l| l.colour == Colour::Yellow && l.dashes.is_some()).count(), 2);
        // A street has no paint; a railway its rails.
        assert!(super::lines(&road(&[("highway", "residential")])).is_empty());
        let rails = super::lines(&road(&[("railway", "rail")]));
        assert_eq!(rails.len(), 2);
        // The table keeps shoulders to 0.2 m, which puts the rails
        // 0.17 m further apart than standard gauge on the ground: the
        // deck paints them where the ground does.
        assert!((rails[1].offset - rails[0].offset - GAUGE).abs() < 0.2);
        // A street is gone where a pixel is 19 m.
        assert!((fade(11)[1] - 19.1).abs() < 0.2, "{:?}", fade(11));
    }
}
