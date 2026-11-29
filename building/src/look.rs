//! What a building is made of, as the page draws it: its walls' material
//! and form, and its roof's, chosen from tables of plausible ones by the
//! map's tags where it has them (`Style`), else by a rule of its kind,
//! height and footprint, `noise` of its place choosing among the
//! plausible (`noise::BUILDING_MATERIALS`). A tile's part holds the two
//! choices as two bytes, indices into `WALLS` and `ROOFS`; a block's are
//! those nearest its buildings' mean colours, weighted by their ground,
//! in the form and family most of them have (`Mix`), so that a block far
//! off is the colour its buildings come to near.
//!
//! The rule is meant to hold anywhere, and is the same everywhere for
//! now: how often each material is chosen is one default, an estimate,
//! where it should be a region's (README, "World": per-region styles, a
//! file `assets/buildings/styles.json` of regions and their shares).
//!
//! # Sources
//!
//! Reflectances are solar, linear, of the sRGB primaries. Those with a
//! source say so; the rest are estimates, marked `ESTIMATE` and listed in
//! the README ("Buildings", "What they are made of").
//!
//! - Asphalt shingles: 0.05 to 0.25 by colour, "white" ones about 0.25
//!   (Berkeley Lab Heat Island Group, Akbari et al., "Cool colored
//!   roofs", news release 2004-08-27,
//!   https://newscenter.lbl.gov/2004/08/27/cool-colors-cool-roofs/).
//! - White tile and white metal: about 0.70 (the same).
//! - Clay and metal products: 0.05 to 0.25 conventionally, 0.30 to 0.45
//!   with cool pigments (the same).
//! - A low-sloped roof of a non-residential building in California,
//!   built or re-roofed since 2005: aged solar reflectance at least 0.63
//!   (Title 24, Part 6, 2022, section 140.3(a)1 and 141.0(b)2B; California
//!   Energy Commission, "2022 Nonresidential Cool Roof" fact sheet,
//!   https://www.energy.ca.gov/sites/default/files/2023-08/2022_Nonres_Cool_Roof_ada.pdf).

use glam::DVec3;

use crate::{Building, Kind};

/// How a wall's glass is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Windows in a wall of masonry, stucco, siding or concrete.
    Punched,
    /// Bands of glass the length of the wall, a band a storey.
    Strip,
    /// Glass over the whole wall, on a grid of mullions; `Wall::color` is
    /// the glass's tint.
    Curtain,
    /// A shed's panels, metal or concrete, a high band of glass or none.
    Panel,
}

impl Form {
    pub const ALL: [Form; 4] = [Form::Punched, Form::Strip, Form::Curtain, Form::Panel];

    pub fn code(self) -> u8 {
        Form::ALL.iter().position(|&f| f == self).expect("every form is listed") as u8
    }
}

/// A wall's material.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    pub name: &'static str,
    /// Its reflectance, linear RGB; a curtain wall's glass's tint.
    pub color: [f32; 3],
    pub form: Form,
    /// How much of a bay (3 m, `BAY`) and of a storey is glass: the
    /// day's panes and the night's lit windows both (render/shaders/
    /// landmark.wgsl), and so what its windows send out
    /// (`rules::lit_glass`).
    pub across: f32,
    pub along: f32,
    /// What it is chosen as by the map's `building:material`.
    pub family: Family,
}

/// The kinds of wall the map's `building:material` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Stucco,
    Siding,
    Brick,
    Concrete,
    Glass,
    Metal,
}

const fn wall(name: &'static str, color: [f32; 3], form: Form, across: f32, along: f32, family: Family) -> Wall {
    Wall { name, color, form, across, along, family }
}

// Windows' shares by use: a house's few, flats' more, an office's most,
// as they were by kind before (0.35 by 0.45, 0.45 by 0.5, 0.65 by 0.6).
// ESTIMATE.
const HOUSE: (f32, f32) = (0.35, 0.45);
const FLATS: (f32, f32) = (0.45, 0.5);
const OFFICE: (f32, f32) = (0.65, 0.6);

/// Every wall there is, by index: what a part's wall byte names.
/// Colours ESTIMATE, within the ranges of white paint (0.5 to 0.9),
/// brick (0.2 to 0.4) and concrete (0.1 to 0.35) usually given for walls.
pub const WALLS: [Wall; 30] = [
    // Houses.
    wall("white stucco", [0.72, 0.70, 0.64], Form::Punched, HOUSE.0, HOUSE.1, Family::Stucco),
    wall("cream stucco", [0.66, 0.58, 0.44], Form::Punched, HOUSE.0, HOUSE.1, Family::Stucco),
    wall("tan stucco", [0.52, 0.43, 0.32], Form::Punched, HOUSE.0, HOUSE.1, Family::Stucco),
    wall("grey stucco", [0.56, 0.56, 0.54], Form::Punched, HOUSE.0, HOUSE.1, Family::Stucco),
    wall("white siding", [0.64, 0.64, 0.62], Form::Punched, HOUSE.0, HOUSE.1, Family::Siding),
    wall("blue-grey siding", [0.34, 0.38, 0.42], Form::Punched, HOUSE.0, HOUSE.1, Family::Siding),
    wall("sage siding", [0.35, 0.39, 0.31], Form::Punched, HOUSE.0, HOUSE.1, Family::Siding),
    wall("beige siding", [0.54, 0.48, 0.38], Form::Punched, HOUSE.0, HOUSE.1, Family::Siding),
    wall("red brick house", [0.30, 0.14, 0.10], Form::Punched, HOUSE.0, HOUSE.1, Family::Brick),
    // Flats.
    wall("white stucco flats", [0.72, 0.70, 0.64], Form::Punched, FLATS.0, FLATS.1, Family::Stucco),
    wall("cream stucco flats", [0.66, 0.58, 0.44], Form::Punched, FLATS.0, FLATS.1, Family::Stucco),
    wall("tan stucco flats", [0.52, 0.43, 0.32], Form::Punched, FLATS.0, FLATS.1, Family::Stucco),
    wall("red brick flats", [0.30, 0.14, 0.10], Form::Punched, FLATS.0, FLATS.1, Family::Brick),
    wall("grey siding flats", [0.50, 0.50, 0.48], Form::Punched, FLATS.0, FLATS.1, Family::Siding),
    // Offices, shops, schools: punched.
    wall("grey concrete", [0.36, 0.35, 0.33], Form::Punched, OFFICE.0, OFFICE.1, Family::Concrete),
    wall("light precast", [0.50, 0.48, 0.44], Form::Punched, OFFICE.0, OFFICE.1, Family::Concrete),
    wall("red brick", [0.30, 0.14, 0.10], Form::Punched, OFFICE.0, OFFICE.1, Family::Brick),
    wall("buff brick", [0.46, 0.37, 0.26], Form::Punched, OFFICE.0, OFFICE.1, Family::Brick),
    wall("white stucco office", [0.70, 0.68, 0.62], Form::Punched, OFFICE.0, OFFICE.1, Family::Stucco),
    // Strip windows.
    wall("grey concrete strip", [0.36, 0.35, 0.33], Form::Strip, 1.0, 0.45, Family::Concrete),
    wall("light precast strip", [0.50, 0.48, 0.44], Form::Strip, 1.0, 0.45, Family::Concrete),
    wall("buff brick strip", [0.46, 0.37, 0.26], Form::Strip, 1.0, 0.45, Family::Brick),
    // Curtain walls: the glass's tint.
    wall("blue-green glass", [0.020, 0.040, 0.050], Form::Curtain, 0.92, 0.85, Family::Glass),
    wall("bronze glass", [0.050, 0.035, 0.025], Form::Curtain, 0.92, 0.85, Family::Glass),
    wall("grey glass", [0.030, 0.032, 0.035], Form::Curtain, 0.92, 0.85, Family::Glass),
    // Sheds and industry.
    wall("white metal", [0.62, 0.63, 0.62], Form::Panel, 1.0, 0.0, Family::Metal),
    wall("grey metal", [0.33, 0.35, 0.37], Form::Panel, 1.0, 0.0, Family::Metal),
    wall("beige metal", [0.50, 0.45, 0.36], Form::Panel, 1.0, 0.0, Family::Metal),
    wall("light tilt-up", [0.52, 0.50, 0.46], Form::Panel, 1.0, 0.2, Family::Concrete),
    wall("grey tilt-up", [0.38, 0.37, 0.35], Form::Panel, 1.0, 0.2, Family::Concrete),
];

/// A roof's material.
#[derive(Clone, Copy, Debug)]
pub struct Roof {
    pub name: &'static str,
    pub color: [f32; 3],
    /// A steep roof's: shingle or tile, which a house's roof is however
    /// a level draws it (flat where it draws no pitch).
    pub pitched: bool,
    /// What it is chosen as by the map's `roof:material`.
    pub family: RoofFamily,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofFamily {
    Membrane,
    Gravel,
    Asphalt,
    Tile,
    Metal,
}

const fn roof(name: &'static str, color: [f32; 3], pitched: bool, family: RoofFamily) -> Roof {
    Roof { name, color, pitched, family }
}

/// Every roof there is, by index: what a part's roof byte names.
pub const ROOFS: [Roof; 12] = [
    // Low-sloped. A new or re-roofed cool roof, at least 0.63 aged
    // (Title 24); the rest ESTIMATE: a membrane aged and soiled, a grey
    // cap sheet, gravel, dark bitumen.
    roof("white membrane", [0.70, 0.70, 0.68], false, RoofFamily::Membrane),
    roof("aged membrane", [0.55, 0.54, 0.50], false, RoofFamily::Membrane),
    roof("grey cap sheet", [0.40, 0.40, 0.39], false, RoofFamily::Asphalt),
    roof("gravel", [0.24, 0.23, 0.21], false, RoofFamily::Gravel),
    roof("dark bitumen", [0.10, 0.10, 0.10], false, RoofFamily::Asphalt),
    // Steep. Shingles within 0.05 to 0.25 (Berkeley Lab); clay tile at
    // the top of the conventional range; concrete tile and metal ESTIMATE.
    roof("charcoal shingle", [0.07, 0.07, 0.07], true, RoofFamily::Asphalt),
    roof("grey shingle", [0.15, 0.15, 0.15], true, RoofFamily::Asphalt),
    roof("brown shingle", [0.14, 0.10, 0.07], true, RoofFamily::Asphalt),
    roof("weathered shingle", [0.22, 0.20, 0.17], true, RoofFamily::Asphalt),
    roof("clay tile", [0.30, 0.17, 0.11], true, RoofFamily::Tile),
    roof("concrete tile", [0.24, 0.20, 0.17], true, RoofFamily::Tile),
    roof("grey metal roof", [0.33, 0.35, 0.37], true, RoofFamily::Metal),
];

/// What the map says a building is made of, where it says (rarely: of
/// the bay area's 2.8 million building ways, 791 have `building:material`,
/// 406 `building:colour`, 188 `roof:material`, 868 `roof:colour`, in
/// November 2026). Colours are sRGB, 8 bits a channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub wall: Option<WallTag>,
    pub roof: Option<RoofTag>,
    pub wall_colour: Option<[u8; 3]>,
    pub roof_colour: Option<[u8; 3]>,
}

/// `building:material`, as its family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallTag(pub Family);

/// `roof:material`, as its family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoofTag(pub RoofFamily);

impl Family {
    pub const ALL: [Family; 6] = [Family::Stucco, Family::Siding, Family::Brick, Family::Concrete, Family::Glass, Family::Metal];

    /// From the map's `building:material` (its wiki's values).
    pub fn of_tag(value: &str) -> Option<Family> {
        Some(match value {
            "plaster" | "stucco" | "render" | "cement_block" => Family::Stucco,
            "wood" | "timber_framing" | "vinyl" | "wood_shingles" => Family::Siding,
            "brick" | "stone" | "sandstone" | "limestone" | "granite" | "masonry" => Family::Brick,
            "concrete" | "reinforced_concrete" | "concrete_block" => Family::Concrete,
            "glass" | "mirror" => Family::Glass,
            "metal" | "steel" | "aluminium" | "aluminum" | "metal_plates" => Family::Metal,
            _ => return None,
        })
    }
}

impl RoofFamily {
    pub const ALL: [RoofFamily; 5] = [RoofFamily::Membrane, RoofFamily::Gravel, RoofFamily::Asphalt, RoofFamily::Tile, RoofFamily::Metal];

    /// From the map's `roof:material`.
    pub fn of_tag(value: &str) -> Option<RoofFamily> {
        Some(match value {
            "membrane" | "plastic" | "pvc" | "tpo" | "epdm" => RoofFamily::Membrane,
            "gravel" | "pebblestone" => RoofFamily::Gravel,
            "asphalt" | "tar_paper" | "roofing_felt" | "asphalt_shingle" | "bitumen" | "shingle" => RoofFamily::Asphalt,
            "roof_tiles" | "tile" | "tiles" | "clay" | "slate" | "concrete" => RoofFamily::Tile,
            "metal" | "metal_sheet" | "copper" | "zinc" | "steel" | "tin" => RoofFamily::Metal,
            _ => return None,
        })
    }
}

/// A colour of the map's `*:colour`: `#rgb`, `#rrggbb`, or one of the
/// CSS colour names it is most often given as.
pub fn colour_of_tag(value: &str) -> Option<[u8; 3]> {
    let v = value.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        let b = hex.as_bytes();
        return match b.len() {
            3 => Some([digit(b[0])? * 17, digit(b[1])? * 17, digit(b[2])? * 17]),
            6 => Some([digit(b[0])? * 16 + digit(b[1])?, digit(b[2])? * 16 + digit(b[3])?, digit(b[4])? * 16 + digit(b[5])?]),
            _ => None,
        };
    }
    // CSS Color Module Level 4, named colours: those the map uses most.
    Some(match v.as_str() {
        "white" => [255, 255, 255],
        "black" => [0, 0, 0],
        "grey" | "gray" => [128, 128, 128],
        "lightgrey" | "lightgray" | "light_grey" | "light_gray" => [211, 211, 211],
        "darkgrey" | "darkgray" | "dark_grey" | "dark_gray" => [169, 169, 169],
        "silver" => [192, 192, 192],
        "red" => [255, 0, 0],
        "darkred" => [139, 0, 0],
        "maroon" => [128, 0, 0],
        "brown" => [165, 42, 42],
        "tan" => [210, 180, 140],
        "beige" => [245, 245, 220],
        "wheat" => [245, 222, 179],
        "ivory" => [255, 255, 240],
        "cream" => [255, 253, 208],
        "yellow" => [255, 255, 0],
        "orange" => [255, 165, 0],
        "green" => [0, 128, 0],
        "darkgreen" => [0, 100, 0],
        "olive" => [128, 128, 0],
        "blue" => [0, 0, 255],
        "navy" => [0, 0, 128],
        "lightblue" => [173, 216, 230],
        "teal" => [0, 128, 128],
        "pink" => [255, 192, 203],
        "salmon" => [250, 128, 114],
        "sienna" => [160, 82, 45],
        "terracotta" => [204, 78, 92],
        _ => return None,
    })
}

/// An sRGB 8-bit colour as linear reflectance, roughly: a painted wall
/// is not as white as the sRGB white of its tag, so scaled to the
/// lightest of the tables (0.72). ESTIMATE.
fn linear(c: [u8; 3]) -> [f32; 3] {
    let channel = |v: u8| {
        let s = v as f32 / 255.0;
        let l = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        0.72 * l + 0.03
    };
    [channel(c[0]), channel(c[1]), channel(c[2])]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>()
}

/// The index of the entry nearest `color` among those `allowed`.
fn nearest<T>(table: &[T], color: [f32; 3], of: impl Fn(&T) -> [f32; 3], allowed: impl Fn(&T) -> bool) -> Option<u8> {
    table
        .iter()
        .enumerate()
        .filter(|(_, e)| allowed(e))
        .min_by(|(_, a), (_, b)| distance(of(a), color).total_cmp(&distance(of(b), color)))
        .map(|(n, _)| n as u8)
}

/// Whether a building is a house however the map tags it: a house, or
/// no more than 10 m high and 400 m² on the ground where the map says
/// only that it is a building (`yes`, and Microsoft's). ESTIMATE: a
/// detached house in the United States is 2,200 ft² (204 m²) of floor on
/// average, a one or two storey one up to about 10 m.
pub fn house_like(kind: Kind, height: f64, area: f64) -> bool {
    kind == Kind::House || (kind == Kind::Other && height <= 10.0 && area <= 400.0)
}

/// A number from 0 to 1, the `k`th of a building whose foot is `foot`:
/// `noise` of its place, its own stream's.
fn chance(foot: DVec3, k: u32) -> f32 {
    let p = foot.floor();
    let h = noise::xxh32(noise::BUILDING_MATERIALS.key().0, &[p.x as i64 as u32, p.y as i64 as u32, p.z as i64 as u32, k]);
    (h >> 8) as f32 / 16_777_216.0
}

/// Picks among `weights`, by `c` from 0 to 1.
fn pick(c: f32, weights: &[(u8, f32)]) -> u8 {
    let total: f32 = weights.iter().map(|w| w.1).sum();
    let mut at = c * total;
    for &(n, w) in weights {
        if at < w {
            return n;
        }
        at -= w;
    }
    weights.last().map_or(0, |w| w.0)
}

/// The walls and roof of a building, as indices into `WALLS` and `ROOFS`:
/// the map's tags where it has them, else the rule. `foot` is its foot,
/// ECEF; `area` its footprint, m².
pub fn choose(kind: Kind, height: f64, area: f64, style: &Style, foot: DVec3) -> (u8, u8) {
    let house = house_like(kind, height, area);
    let (c, r) = (chance(foot, 1), chance(foot, 3));
    // The rule's walls, by use. Shares ESTIMATE.
    let by_rule = match kind {
        _ if house => pick(c, &[(0, 3.0), (1, 2.0), (2, 2.0), (3, 1.0), (4, 2.0), (5, 1.0), (6, 0.5), (7, 1.0), (8, 0.3)]),
        Kind::Flats => pick(c, &[(9, 3.0), (10, 2.0), (11, 2.0), (12, 1.0), (13, 1.5)]),
        Kind::Industrial | Kind::Shed => pick(c, &[(25, 2.0), (26, 2.0), (27, 1.0), (28, 2.0), (29, 2.0)]),
        _ if height >= 35.0 => pick(c, &[(22, 2.5), (23, 1.0), (24, 1.5), (14, 1.0), (15, 1.5), (19, 0.5), (20, 0.5)]),
        _ if height >= 12.0 => pick(c, &[(22, 0.8), (23, 0.4), (24, 0.6), (19, 1.0), (20, 1.0), (21, 0.8), (14, 1.0), (15, 1.0), (16, 0.6), (17, 0.6)]),
        _ => pick(c, &[(18, 3.0), (14, 1.5), (15, 1.0), (16, 0.7), (17, 0.7)]),
    };
    let wall = match (style.wall, style.wall_colour) {
        (Some(WallTag(family)), colour) => {
            let target = colour.map(linear).unwrap_or(WALLS[by_rule as usize].color);
            let fits = |w: &Wall| w.family == family && (w.form == Form::Curtain) == (family == Family::Glass);
            // Of the tagged family, in the use's windows where it has them.
            nearest(&WALLS, target, |w| w.color, |w| fits(w) && w.across == WALLS[by_rule as usize].across)
                .or_else(|| nearest(&WALLS, target, |w| w.color, fits))
                .unwrap_or(by_rule)
        }
        (None, Some(colour)) => {
            let form = WALLS[by_rule as usize].form;
            nearest(&WALLS, linear(colour), |w| w.color, |w| w.form == form && w.across == WALLS[by_rule as usize].across).unwrap_or(by_rule)
        }
        (None, None) => by_rule,
    };
    // Roofs: a house's shingle or tile, the rest's low-sloped. Shares
    // ESTIMATE: shingle most of a house's (86%), clay tile 8%, concrete
    // tile 6%; a low roof new white in one in five, as cool roofs have
    // been required of new and re-roofed ones in California since 2005,
    // aged membrane as many, the rest grey cap sheet, gravel or dark.
    let by_rule = if house {
        pick(r, &[(5, 2.8), (6, 2.8), (7, 1.6), (8, 1.4), (9, 0.8), (10, 0.6)])
    } else {
        pick(r, &[(0, 2.0), (1, 2.0), (2, 2.5), (3, 2.0), (4, 1.5)])
    };
    let roof = match (style.roof, style.roof_colour) {
        (Some(RoofTag(family)), colour) => {
            let target = colour.map(linear).unwrap_or(ROOFS[by_rule as usize].color);
            nearest(&ROOFS, target, |r| r.color, |r| r.family == family && r.pitched == house)
                .or_else(|| nearest(&ROOFS, target, |r| r.color, |r| r.family == family))
                .unwrap_or(by_rule)
        }
        (None, Some(colour)) => nearest(&ROOFS, linear(colour), |r| r.color, |r| r.pitched == house).unwrap_or(by_rule),
        (None, None) => by_rule,
    };
    (wall, roof)
}

/// A building's choice, from what it is.
pub fn of(b: &Building, area: f64) -> (u8, u8) {
    let foot = geodesy::to_ecef(geodesy::Geodetic::from_degrees(b.rings[0][0][0], b.rings[0][0][1], b.base));
    choose(b.kind, b.height, area, &b.style, foot)
}

/// Whether a ground floor is a shop's, glass most of its storey: an
/// office's or a shop's of punched or strip windows, no taller than
/// 60 m. ESTIMATE.
pub fn storefront(kind: Kind, wall: u8, height: f64) -> bool {
    matches!(kind, Kind::Commercial | Kind::Other | Kind::Civic)
        && matches!(WALLS[wall as usize].form, Form::Punched | Form::Strip)
        && WALLS[wall as usize].across >= OFFICE.0
        && height <= 60.0
}

/// What a block's buildings are made of, summed over their ground, for
/// the block's own choice (`Mix::choice`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mix {
    /// Each wall form's ground, m², and the walls' colours and the
    /// roofs' times their ground.
    pub forms: [f64; 4],
    pub wall: [f64; 3],
    pub roof: [f64; 3],
    /// The ground of steep roofs, of houses.
    pub pitched: f64,
    pub area: f64,
}

impl Mix {
    pub fn of(wall: u8, roof: u8, area: f64) -> Mix {
        let (w, r) = (WALLS[wall as usize], ROOFS[roof as usize]);
        let mut forms = [0.0; 4];
        forms[w.form.code() as usize] = area;
        Mix {
            forms,
            wall: w.color.map(|c| c as f64 * area),
            roof: r.color.map(|c| c as f64 * area),
            pitched: if r.pitched { area } else { 0.0 },
            area,
        }
    }

    pub fn add(&mut self, other: &Mix) {
        for k in 0..4 {
            self.forms[k] += other.forms[k];
        }
        for k in 0..3 {
            self.wall[k] += other.wall[k];
            self.roof[k] += other.roof[k];
        }
        self.pitched += other.pitched;
        self.area += other.area;
    }

    /// A block's walls and roof: the entries nearest its buildings'
    /// mean colours, in the wall form most of their ground has and the
    /// roofs' family, steep where most of it is.
    pub fn choice(&self) -> (u8, u8) {
        let area = self.area.max(1e-9);
        let form = Form::ALL[(0..4).max_by(|&a, &b| self.forms[a].total_cmp(&self.forms[b]).then(b.cmp(&a))).unwrap_or(0)];
        let mean = |s: [f64; 3]| s.map(|c| (c / area) as f32);
        let pitched = self.pitched * 2.0 > area;
        let wall = nearest(&WALLS, mean(self.wall), |w| w.color, |w| w.form == form).unwrap_or(0);
        let roof = nearest(&ROOFS, mean(self.roof), |r| r.color, |r| r.pitched == pitched).unwrap_or(0);
        (wall, roof)
    }
}

/// The tables' colours as WGSL constants, `LOOK_WALLS` and `LOOK_ROOFS`:
/// the text `render/shaders/materials.wgsl` must contain, which a test
/// holds it to, so that a landmark's generator may name a wall or a
/// roof of the ordinary buildings' as its own material
/// (`material_look_wall`, `material_look_roof`).
pub fn wgsl() -> String {
    let list = |colors: Vec<[f32; 3]>| colors.iter().map(|c| format!("vec3f({:?}, {:?}, {:?})", c[0], c[1], c[2])).collect::<Vec<_>>().join(", ");
    format!(
        "const LOOK_WALLS = array<vec3f, {}>({});\nconst LOOK_ROOFS = array<vec3f, {}>({});\n",
        WALLS.len(),
        list(WALLS.iter().map(|w| w.color).collect()),
        ROOFS.len(),
        list(ROOFS.iter().map(|r| r.color).collect())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_has_the_tables() {
        let shader = include_str!("../../render/shaders/materials.wgsl");
        assert!(shader.contains(&wgsl()), "render/shaders/materials.wgsl should contain:\n{}", wgsl());
    }

    #[test]
    fn tables_are_within_what_the_bytes_hold() {
        assert!(WALLS.len() <= 256 && ROOFS.len() <= 256);
        for w in WALLS {
            assert!(w.color.iter().all(|&c| (0.0..=1.0).contains(&c)), "{}", w.name);
            assert!((0.0..=1.0).contains(&w.across) && (0.0..=1.0).contains(&w.along), "{}", w.name);
            assert_eq!(w.form == Form::Curtain, w.family == Family::Glass, "{}", w.name);
        }
    }

    #[test]
    fn shingles_are_within_berkeley_lab_s_range() {
        for r in ROOFS.iter().filter(|r| r.family == RoofFamily::Asphalt && r.pitched) {
            let y = 0.2126 * r.color[0] + 0.7152 * r.color[1] + 0.0722 * r.color[2];
            assert!((0.05..=0.25).contains(&y), "{} {y}", r.name);
        }
        let white = ROOFS[0].color;
        assert!(0.2126 * white[0] + 0.7152 * white[1] + 0.0722 * white[2] >= 0.63);
    }

    #[test]
    fn a_tag_chooses_its_family() {
        let foot = DVec3::new(-2.7e6, -4.26e6, 3.88e6);
        let brick = Style { wall: Some(WallTag(Family::Brick)), ..Default::default() };
        let (w, _) = choose(Kind::Commercial, 20.0, 800.0, &brick, foot);
        assert_eq!(WALLS[w as usize].family, Family::Brick);
        let tile = Style { roof: Some(RoofTag(RoofFamily::Tile)), roof_colour: Some([200, 80, 60]), ..Default::default() };
        let (_, r) = choose(Kind::House, 6.0, 150.0, &tile, foot);
        assert_eq!(ROOFS[r as usize].name, "clay tile");
        assert_eq!(colour_of_tag("#c84f3c"), Some([200, 79, 60]));
        assert_eq!(colour_of_tag("Light_Grey"), Some([211, 211, 211]));
    }

    #[test]
    fn a_block_of_houses_keeps_steep_roofs_colours() {
        let mut mix = Mix::default();
        for (n, roof) in [5u8, 6, 7, 8, 9].into_iter().enumerate() {
            mix.add(&Mix::of(n as u8, roof, 150.0));
        }
        let (wall, roof) = mix.choice();
        assert!(ROOFS[roof as usize].pitched);
        assert_eq!(WALLS[wall as usize].form, Form::Punched);
    }
}
