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
//! The rule is meant to hold anywhere: how often each material is chosen
//! is a region's (`Region`, `assets/buildings/styles.json`): a district
//! with a style of its own, or the default. The file gives each region's
//! shares and their sources. A part's choice is held in its tile only where the map
//! says what the building is made of, and for a block; else the tile's
//! reader works it out from the part as read (`derived`), and a finer
//! level's part of the same building takes it from the level above
//! (`tile::LookFrom`).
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
    /// Whether its ground floor is an arcade: arches a bay wide.
    pub arcade: bool,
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
    Wall { name, color, form, across, along, family, arcade: false }
}

const fn arcade(wall: Wall) -> Wall {
    Wall { arcade: true, ..wall }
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
pub const WALLS: [Wall; 33] = [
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
    // Stone, and concrete or plaster in its colour: a mission campus's.
    // The stone is Stanford's Main Quad's, from the photograph
    // https://commons.wikimedia.org/wiki/File:Stanford_Quad_and_Oval.jpg
    // (CC BY 2.0, 2008-05-03), scaled by the court's paving as Sentinel-2
    // has it (Copernicus, L2A, six clear days of 2023 to 2025). Its hue is
    // surer than its brightness. The precast ESTIMATE, as Hoover Tower's
    // concrete in the same photographs.
    arcade(wall("sandstone arcade", [0.35, 0.265, 0.145], Form::Punched, 0.35, 0.5, Family::Brick)),
    wall("sandstone", [0.35, 0.265, 0.145], Form::Punched, 0.4, 0.5, Family::Brick),
    wall("sandstone precast", [0.42, 0.345, 0.265], Form::Punched, 0.5, 0.5, Family::Concrete),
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
pub const ROOFS: [Roof; 13] = [
    // Low-sloped. A new or re-roofed cool roof, at least 0.63 aged
    // (Title 24); the rest ESTIMATE: a membrane aged and soiled, a grey
    // cap sheet, gravel, dark bitumen. How often each is chosen, a
    // region's, the default's held to Berkeley Lab's measurement of
    // California's roofs by a test.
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
    // The Main Quad's, from the photograph of the sandstone above; its
    // roofs in Sentinel-2, part in shade, are [0.19, 0.11, 0.07].
    roof("red clay tile", [0.24, 0.105, 0.065], true, RoofFamily::Tile),
];

/// Whether a building's level roof has rows of skylights: a works' or a
/// store's, whatever the map calls it (most of the map's buildings have
/// no use), which is wide and low. ESTIMATE: from 1,200 m² and to 15 m,
/// a store or a tilt-up warehouse against a block of flats or offices; and
/// two in three of those, by their `look`.
pub fn skylights(kind: Kind, height: f32, look: f32, ring: &[[f32; 2]]) -> bool {
    let twice: f32 = (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
    let wide = twice.abs() / 2.0 >= 1200.0 && height <= 15.0 && look < 0.67;
    match kind {
        Kind::Industrial | Kind::Commercial | Kind::Other => wide,
        Kind::House | Kind::Flats | Kind::Civic | Kind::Shed => false,
    }
}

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

/// What buildings are made of in a region: how often each wall and roof
/// is chosen for each use, where the map does not say, and how large a
/// house is (`assets/buildings/styles.json`, which the crate holds).
#[derive(Clone, Debug)]
pub struct Region {
    pub name: String,
    /// Where it holds, a ring of latitudes and longitudes, degrees; None
    /// for everywhere, the last region's.
    pub area: Option<Vec<[f64; 2]>>,
    /// The most a building the map calls only a building may be and be a
    /// house: its height, m, and its footprint, m².
    pub house: (f64, f64),
    /// The least height of a tall office, m, and of a middling one.
    pub tall: f64,
    pub mid: f64,
    /// Walls by use, as indices into `WALLS` and weights: houses, flats,
    /// industry and sheds, tall, middling and low offices and shops.
    pub walls: [Vec<(u8, f32)>; 6],
    /// Roofs by use, as indices into `ROOFS` and weights: houses'; the
    /// rest's, low-sloped; and the rest's, steep.
    pub roofs: [Vec<(u8, f32)>; 3],
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StylesFile {
    format: u32,
    #[allow(dead_code)]
    about: String,
    regions: Vec<RegionFile>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct HouseFile {
    height: f64,
    area: f64,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WallsFile {
    house: Vec<(String, f32)>,
    flats: Vec<(String, f32)>,
    industry: Vec<(String, f32)>,
    tall: Vec<(String, f32)>,
    mid: Vec<(String, f32)>,
    low: Vec<(String, f32)>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RoofsFile {
    house: Vec<(String, f32)>,
    low: Vec<(String, f32)>,
    /// What the rest's steep roofs are, where a region's differ from its
    /// low ones.
    steep: Option<Vec<(String, f32)>>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RegionFile {
    name: String,
    #[allow(dead_code)]
    about: String,
    /// Where its shares come from, each cited.
    #[allow(dead_code)]
    sources: Vec<String>,
    area: Option<Vec<[f64; 2]>>,
    house: HouseFile,
    tall: f64,
    mid: f64,
    walls: WallsFile,
    roofs: RoofsFile,
}

/// The regions of a styles file, every name it uses found in the tables.
pub fn parse_styles(json: &str) -> Result<Vec<Region>, String> {
    let file: StylesFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if file.format != 1 {
        return Err(format!("styles format {}, not 1", file.format));
    }
    let walls = |list: &[(String, f32)]| -> Result<Vec<(u8, f32)>, String> {
        list.iter().map(|(name, w)| WALLS.iter().position(|x| x.name == name).map(|n| (n as u8, *w)).ok_or(format!("no wall called {name:?}"))).collect()
    };
    let roofs = |list: &[(String, f32)]| -> Result<Vec<(u8, f32)>, String> {
        list.iter().map(|(name, w)| ROOFS.iter().position(|x| x.name == name).map(|n| (n as u8, *w)).ok_or(format!("no roof called {name:?}"))).collect()
    };
    let regions: Vec<Region> = file
        .regions
        .iter()
        .map(|r| {
            let (houses, low) = (roofs(&r.roofs.house)?, roofs(&r.roofs.low)?);
            let steep = r.roofs.steep.as_deref().map(roofs).transpose()?;
            if houses.iter().chain(steep.iter().flatten()).any(|&(n, _)| !ROOFS[n as usize].pitched) {
                return Err(format!("{}: a steep roof of a low roof's material", r.name));
            }
            Ok(Region {
                name: r.name.clone(),
                area: r.area.clone(),
                house: (r.house.height, r.house.area),
                tall: r.tall,
                mid: r.mid,
                walls: [walls(&r.walls.house)?, walls(&r.walls.flats)?, walls(&r.walls.industry)?, walls(&r.walls.tall)?, walls(&r.walls.mid)?, walls(&r.walls.low)?],
                roofs: [houses, low.clone(), steep.unwrap_or(low)],
            })
        })
        .collect::<Result<_, String>>()?;
    match regions.last() {
        Some(last) if last.area.is_none() => Ok(regions),
        _ => Err("the last region must hold the rest: no area".into()),
    }
}

/// The regions, from `assets/buildings/styles.json` as the crate was
/// built with it.
pub fn regions() -> &'static [Region] {
    static REGIONS: std::sync::OnceLock<Vec<Region>> = std::sync::OnceLock::new();
    REGIONS.get_or_init(|| parse_styles(include_str!("../../assets/buildings/styles.json")).expect("assets/buildings/styles.json, which a test holds to"))
}

/// The region a point is in: the first whose area holds it.
pub fn region_of(foot: DVec3) -> &'static Region {
    let g = geodesy::from_ecef(foot);
    let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
    let regions = regions();
    regions
        .iter()
        .find(|r| r.area.as_ref().is_none_or(|ring| crate::shape::contains(std::slice::from_ref(ring), [lat, lon])))
        .unwrap_or(&regions[regions.len() - 1])
}

/// Whether a building is a house however the map tags it: a house, or no
/// higher and no larger on the ground than its region says a house is
/// where the map says only that it is a building (`yes`, and
/// Microsoft's).
pub fn house_like(region: &Region, kind: Kind, height: f64, area: f64) -> bool {
    kind == Kind::House || (kind == Kind::Other && height <= region.house.0 && area <= region.house.1)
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
/// ECEF; `area` its footprint, m²; `steep` whether its roof is.
pub fn choose(kind: Kind, height: f64, area: f64, steep: bool, style: &Style, foot: DVec3) -> (u8, u8) {
    let region = region_of(foot);
    let house = house_like(region, kind, height, area);
    let (c, r) = (chance(foot, 1), chance(foot, 3));
    // The rule's walls, by use, the region's shares.
    let use_ = match kind {
        _ if house => 0,
        Kind::Flats => 1,
        Kind::Industrial | Kind::Shed => 2,
        _ if height >= region.tall => 3,
        _ if height >= region.mid => 4,
        _ => 5,
    };
    let by_rule = pick(c, &region.walls[use_]);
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
    // Roofs: a house's shingle or tile however it is drawn, the rest's
    // by whether it is steep, the region's shares.
    let by_rule = pick(r, &region.roofs[if house { 0 } else if steep { 2 } else { 1 }]);
    let steep = house || ROOFS[by_rule as usize].pitched;
    let roof = match (style.roof, style.roof_colour) {
        (Some(RoofTag(family)), colour) => {
            let target = colour.map(linear).unwrap_or(ROOFS[by_rule as usize].color);
            nearest(&ROOFS, target, |r| r.color, |r| r.family == family && r.pitched == steep)
                .or_else(|| nearest(&ROOFS, target, |r| r.color, |r| r.family == family))
                .unwrap_or(by_rule)
        }
        (None, Some(colour)) => nearest(&ROOFS, linear(colour), |r| r.color, |r| r.pitched == steep).unwrap_or(by_rule),
        (None, None) => by_rule,
    };
    (wall, roof)
}

/// A building's foot under the middle of its outline, ECEF: what a
/// tile's part holds as its anchor (`lod::part`), and what the rule's
/// chances are drawn at.
pub fn foot_of(rings: &[Vec<[f64; 2]>], base: f64) -> DVec3 {
    let first = crate::shape::Plane::new(rings[0][0]);
    let flat: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|&p| first.to_plane(p)).collect()).collect();
    let middle = first.from_plane(crate::shape::centroid(&flat));
    geodesy::to_ecef(geodesy::Geodetic::from_degrees(middle[0], middle[1], base))
}

/// A building's choice, from what it is.
pub fn of(b: &Building, area: f64) -> (u8, u8) {
    choose(b.kind, b.height, area, b.roof != crate::Roof::Flat, &b.style, foot_of(&b.rings, b.base))
}

/// A part's choice by the rule alone, as a tile's reader works it out
/// where the tile does not hold it: from the part as read, its kind, its
/// height, its footprint and its foot (`tile::Tile::decode`).
pub fn derived(part: &crate::tile::Part, origin: DVec3) -> (u8, u8) {
    let flat: Vec<Vec<[f64; 2]>> = part.rings.iter().map(|r| r.iter().map(|c| [c[0] as f64, c[1] as f64]).collect()).collect();
    choose(part.kind, part.height as f64, crate::shape::area(&flat), part.roof != crate::Roof::Flat, &Style::default(), origin + part.anchor.as_dvec3())
}

/// Whether the map says what a building is made of: then its choice is
/// held in its tile, else worked out where the tile is read.
pub fn given(style: &Style) -> bool {
    *style != Style::default()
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

/// The tables' colours as WGSL constants, `LOOK_WALLS` and `LOOK_ROOFS`,
/// how much of each wall is glass and how bright each kind's windows are:
/// the text `render/shaders/materials.wgsl` must contain, which a test
/// holds it to, so that a landmark's finish may have the colour of a wall
/// or a roof of the ordinary buildings.
pub fn wgsl() -> String {
    let list = |colors: Vec<[f32; 3]>| colors.iter().map(|c| format!("vec3f({:?}, {:?}, {:?})", c[0], c[1], c[2])).collect::<Vec<_>>().join(", ");
    // How much of each wall is glass, below 0 for a curtain wall.
    let windows = crate::rules::WINDOW_LUMINANCE.map(|w| format!("{:?}", w)).join(", ");
    let glass = WALLS.iter().map(|w| format!("{:?}", w.across * w.along * if w.form == Form::Curtain { -1.0 } else { 1.0 })).collect::<Vec<_>>().join(", ");
    format!(
        "const LOOK_WALLS = array<vec3f, {}>({});\nconst LOOK_ROOFS = array<vec3f, {}>({});\nconst LOOK_GLASS = array<f32, {}>({glass});\nconst LOOK_WINDOWS = array<f32, 7>({windows});\n",
        WALLS.len(),
        list(WALLS.iter().map(|w| w.color).collect()),
        ROOFS.len(),
        list(ROOFS.iter().map(|r| r.color).collect()),
        WALLS.len()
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
    fn the_styles_are_read() {
        let regions = regions();
        assert_eq!(regions.last().map(|r| r.name.as_str()), Some("default"));
        assert!(regions.iter().all(|r| r.walls.iter().chain(&r.roofs).all(|list| !list.is_empty())));
        assert!(parse_styles(&include_str!("../../assets/buildings/styles.json").replace("white stucco", "pink stucco")).is_err());
    }

    /// The default region's roofs, as their mean albedo over the roofs of
    /// each kind, against what Berkeley Lab measured from the air over
    /// California cities in 2009 (Ban-Weiss, Woods and Levinson, CARB
    /// project 10-321, 2014, section 4.3.1): small roofs, under 400 m²,
    /// homes mostly, 0.14 to 0.17 on average by city; large ones, over
    /// 1,000 m², 0.18 to 0.34.
    #[test]
    fn the_default_roofs_are_as_bright_as_california_s() {
        let region = regions().last().unwrap();
        let mean = |list: &[(u8, f32)]| {
            let total: f32 = list.iter().map(|w| w.1).sum();
            list.iter().map(|&(n, w)| {
                let c = ROOFS[n as usize].color;
                w * (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
            }).sum::<f32>() / total
        };
        let (homes, low) = (mean(&region.roofs[0]), mean(&region.roofs[1]));
        assert!((0.14..=0.17).contains(&homes), "homes' roofs {homes}");
        assert!((0.18..=0.34).contains(&low), "low-sloped roofs {low}");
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
        let (w, _) = choose(Kind::Commercial, 20.0, 800.0, false, &brick, foot);
        assert_eq!(WALLS[w as usize].family, Family::Brick);
        let tile = Style { roof: Some(RoofTag(RoofFamily::Tile)), roof_colour: Some([200, 80, 60]), ..Default::default() };
        let (_, r) = choose(Kind::House, 6.0, 150.0, true, &tile, foot);
        assert!(ROOFS[r as usize].name.ends_with("clay tile"), "{}", ROOFS[r as usize].name);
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
