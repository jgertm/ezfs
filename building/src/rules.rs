//! What fills what the data leaves open, each rule with its source or
//! said to be a choice.

use crate::{Kind, Roof};

/// The kind a `building=*` value is. Values not listed are `Other`.
pub fn kind(value: &str) -> Kind {
    match value {
        "house" | "detached" | "semidetached_house" | "terrace" | "bungalow" | "cabin" | "static_caravan" | "houseboat" | "farm" => Kind::House,
        "apartments" | "residential" | "dormitory" => Kind::Flats,
        "commercial" | "retail" | "office" | "hotel" | "mixed_use" | "supermarket" | "kiosk" => Kind::Commercial,
        "industrial" | "warehouse" | "manufacture" | "hangar" | "service" | "storage_tank" => Kind::Industrial,
        "school" | "university" | "college" | "hospital" | "church" | "civic" | "government" | "public" | "fire_station" | "train_station" | "transportation" => Kind::Civic,
        "garage" | "garages" | "carport" | "shed" | "roof" | "barn" | "greenhouse" | "stable" | "farm_auxiliary" | "hut" => Kind::Shed,
        _ => Kind::Other,
    }
}

/// Whether `building=*` is a building at all: `no` is not, nor ruins
/// or a building site, which do not stand as a building does.
pub fn is_building(value: &str) -> bool {
    !matches!(value, "no" | "ruins" | "construction" | "demolished" | "destroyed" | "proposed")
}

/// The roof a `roof:shape` names, as drawn: the shapes not drawn
/// (skillion, round, dome, saltbox and others) are drawn flat.
pub fn roof(value: Option<&str>) -> Roof {
    match value {
        Some("gabled") | Some("half-hipped") => Roof::Gabled,
        Some("hipped") => Roof::Hipped,
        Some("pyramidal") => Roof::Pyramidal,
        _ => Roof::Flat,
    }
}

/// A length as OpenStreetMap gives one, in metres: `12`, `12.5 m`,
/// `40'`, `40 ft`, `12'6"`. None for anything else.
pub fn length(text: &str) -> Option<f64> {
    let t = text.trim();
    let metres = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    if let Some(v) = t.strip_suffix('m') {
        return metres(v);
    }
    if let Some(v) = t.strip_suffix("ft") {
        return metres(v).map(|f| f * FOOT);
    }
    if let Some((feet, rest)) = t.split_once('\'') {
        let inches = rest.trim().trim_end_matches('"');
        let inches = if inches.is_empty() { Some(0.0) } else { metres(inches) };
        return Some(metres(feet)? * FOOT + inches? * FOOT / 12.0);
    }
    metres(t)
}

/// The international foot, m.
pub const FOOT: f64 = 0.3048;

/// A storey's height, floor to floor, m: the Council on Tall Buildings
/// and Urban Habitat's height calculator, "Height Calculator: floor to
/// floor heights" (CTBUH, 2016): 3.9 m for an office, 3.1 m for a
/// residential building or a hotel. Shops, schools, halls and industry
/// are given the office's; houses and sheds the residential. The
/// calculator's allowances for a tall building's lobby, plant floors
/// and spire are left out: they are for towers, which have heights of
/// their own here, not for the low buildings the rule is for.
pub fn storey(kind: Kind) -> f64 {
    match kind {
        Kind::House | Kind::Flats | Kind::Shed | Kind::Other => 3.1,
        Kind::Commercial | Kind::Industrial | Kind::Civic => 3.9,
    }
}

/// How far a flat roof's parapet stands above its top floor's ceiling,
/// m: a choice, a metre, which is about a parapet's usual height.
pub const PARAPET: f64 = 1.0;

/// How many storeys a building of a kind has when nothing says: a
/// choice, made for the bay area, reported (`Basis::Rule`). Houses of
/// one and two storeys are both common; a flat-roofed `yes` is most
/// often a house or a small shop.
pub fn storeys(kind: Kind) -> f64 {
    match kind {
        Kind::House => 1.5,
        Kind::Flats => 3.0,
        Kind::Commercial => 2.0,
        Kind::Industrial => 2.0,
        Kind::Civic => 2.0,
        Kind::Shed => 1.0,
        Kind::Other => 1.5,
    }
}

/// The height of the walls of `levels` storeys of a kind, m: to the
/// eaves of a pitched roof, to the parapet of a flat one.
pub fn walls(kind: Kind, levels: f64, roof: Roof) -> f64 {
    levels * storey(kind) + if roof == Roof::Flat { PARAPET } else { 0.0 }
}

/// Microsoft's heights are taken as they are only under this, m, and
/// over it as no more than a floor. Against OpenStreetMap's heights in
/// San Francisco, which came from lidar, they are 0.9 m low at the
/// median under 10 m, 4 m low between 10 and 20 m, and lower the
/// taller the building, never more than 35 m whatever it is
/// (`//assets/buildings:buildings_test`, "Microsoft's heights").
pub const TRUSTED: f64 = 12.0;

/// The rise of a pitched roof with nothing to say how steep, over half
/// the span it rises across: a choice, 6 in 12 (26.6 degrees), the
/// middle of what houses have.
pub const PITCH: f64 = 0.5;

/// What fraction of the sunlight that falls on them a building's walls
/// and roof send back, by kind: chosen within the ranges of T. R. Oke,
/// "Boundary Layer Climates", 2nd edition (Routledge, 1987), table
/// 8.2, "Radiative properties of typical urban materials and areas":
/// brick 0.20 to 0.40, concrete 0.10 to 0.35, stone 0.20 to 0.35,
/// white paint 0.50 to 0.90, coloured paint 0.15 to 0.35, clear glass
/// 0.08 (windows, at the angles they are seen from); tar and gravel
/// roofs 0.08 to 0.18, tile 0.10 to 0.35, corrugated iron 0.10 to
/// 0.16. Houses in the bay area are mostly stucco, painted, weathered;
/// offices concrete and glass; industry sheet metal and concrete.
/// `[walls, roof]`.
pub fn albedo(kind: Kind) -> [f32; 2] {
    match kind {
        Kind::House => [0.45, 0.15],
        Kind::Flats => [0.40, 0.16],
        Kind::Commercial => [0.28, 0.18],
        Kind::Industrial => [0.30, 0.20],
        Kind::Civic => [0.35, 0.17],
        Kind::Shed => [0.30, 0.14],
        Kind::Other => [0.38, 0.16],
    }
}

/// How much a building's albedo is varied from its kind's, either way,
/// by `noise` of its place (`noise::BUILDING_LOOK`): a quarter, a
/// choice that keeps every value inside Oke's ranges.
pub const ALBEDO_SPREAD: f32 = 0.25;

/// How much of a storey and of a bay of a wall is window, by kind, in
/// the order of `Kind::ALL`: choices. The ordinary buildings' are their
/// walls' now (`look::Wall`); these stand for a kind's where a wall is
/// not chosen, as the landmarks' roofs have them (landmark/roofs).
pub const WINDOW_ALONG: [f32; 7] = [0.45, 0.5, 0.6, 0.25, 0.5, 0.0, 0.45];
pub const WINDOW_ACROSS: [f32; 7] = [0.35, 0.45, 0.65, 0.25, 0.5, 0.0, 0.4];

/// The share of a building's windows lit at night: a choice, the
/// shader's `BUILDING_LIT`.
pub const LIT: f32 = 0.35;

/// How much light a square metre of a building's footprint sends out at
/// night, relative to a shop's, by kind: the paver's weights for the
/// land's light (`paver/src/land.rs`, `building`). Each footprint uses
/// the lumens per unit of weight in its road-light cell. The building
/// tiles use that flux to scale their lit windows at each level.
pub fn light_weight(kind: Kind) -> f32 {
    match kind {
        Kind::Commercial => 1.0,
        Kind::Industrial => 0.6,
        Kind::Civic => 0.3,
        Kind::Flats => 0.1,
        Kind::House => 0.03,
        Kind::Shed => 0.01,
        Kind::Other => 0.05,
    }
}

/// How bright a lit window is from outside, cd/m², by kind, in the
/// order of `Kind::ALL`, before a block's light is shared out
/// (`window_scale`): the room behind the glass as a diffuse surface lit
/// to its standard's illuminance, `ρ E / π`, through the glass, `τ`.
/// Illuminances: 500 lx for offices, shops and schools (EN 12464-1:2021,
/// table 5.26, writing and reading; IES RP-1-20 likewise), 300 lx for
/// industry's general work (EN 12464-1, table 5.9 and onwards), 100 lx
/// for a home's living rooms (IES Lighting Handbook, 10th edition, table
/// 38.4, residential); a mean reflectance of the room of 0.5 (EN
/// 12464-1, 4.2.2: walls 0.5 to 0.8, floors 0.2 to 0.4, ceilings 0.7 to
/// 0.9); a visible transmittance of 0.65, double glazing with a low-e
/// coat. So an office's 52 cd/m², a home's 10. Sheds have no windows.
pub const WINDOW_LUMINANCE: [f32; 7] = {
    const T: f32 = 0.65 * 0.5 / std::f32::consts::PI;
    [100.0 * T, 100.0 * T, 500.0 * T, 300.0 * T, 500.0 * T, 0.0, 100.0 * T]
};

/// How bright a lit window of a hospital ward is from outside, cd/m², as
/// `WINDOW_LUMINANCE` gives it: the ward's general light, 100 lx (EN
/// 12464-1, health care premises, wards, general lighting; DIAL's table,
/// https://dialux4.support-en.dial.de/support/solutions/articles/9000080311).
/// It is a home's level, a fifth of an office's.
pub const WARD_LUMINANCE: f32 = 100.0 * 0.65 * 0.5 / std::f32::consts::PI;

/// The lit glass of a building, m²: its walls' area times the share of
/// them that is window, its wall's (`look::Wall`, `across` and `along`:
/// the panes by day and the lit windows by night), and the share of
/// windows lit.
pub fn lit_glass(wall: u8, perimeter: f64, height: f64) -> f64 {
    let w = crate::look::WALLS[wall as usize];
    perimeter * height * (w.across * w.along * LIT) as f64
}

/// What a building's lit windows send out at night, lm, at its kind's
/// `WINDOW_LUMINANCE`: each window a diffuse source, `π L A`.
pub fn window_lumens(kind: Kind, wall: u8, perimeter: f64, height: f64) -> f64 {
    std::f64::consts::PI * WINDOW_LUMINANCE[kind.code() as usize] as f64 * lit_glass(wall, perimeter, height)
}

/// The length round every ring of an outline in a plane, m.
fn perimeter(rings: impl IntoIterator<Item = Vec<[f64; 2]>>) -> f64 {
    rings
        .into_iter()
        .map(|r| (0..r.len()).map(|i| { let (a, c) = (r[i], r[(i + 1) % r.len()]); (c[0] - a[0]).hypot(c[1] - a[1]) }).sum::<f64>())
        .sum()
}

/// What a building of the map sends out of its windows at its kind's
/// luminance, lm: `window_lumens` of its walls round every ring.
pub fn building_window_lumens(b: &crate::Building) -> f64 {
    let plane = crate::shape::Plane::new(b.rings[0][0]);
    let flat: Vec<Vec<[f64; 2]>> = b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
    let (wall, _) = crate::look::of(b, crate::shape::area(&flat));
    window_lumens(b.kind, wall, perimeter(flat), b.height)
}

/// What a part of a tile sends out of its windows at its kind's
/// luminance, lm, as the page draws them: its walls round every ring,
/// from its foot to its eaves; none for a part drawn without walls
/// (`tile::Part::walls`). A tile's `window_scale` makes its parts' sum
/// its buildings' (modeller/src/buildings.rs, `scale_for`).
pub fn part_window_lumens(p: &crate::tile::Part) -> f64 {
    if !p.walls {
        return 0.0;
    }
    let outer = perimeter(p.rings.iter().map(|r| r.iter().map(|q| [q[0] as f64, q[1] as f64]).collect()));
    let height = p.height as f64;
    let area = if let Some(detail) = crate::commercial::Profile::of(p).and_then(|profile| profile.roof(p)).filter(|detail| !detail.parapet) {
        let inner = perimeter([detail.inset.iter().map(|q| [q[0] as f64, q[1] as f64]).collect()]);
        let shoulder = detail.shoulder as f64;
        outer * shoulder + inner * (height - shoulder)
    } else {
        outer * height
    };
    window_lumens(p.kind, p.wall, area, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_in_the_map_s_forms() {
        assert_eq!(length("12"), Some(12.0));
        assert_eq!(length("12.5 m"), Some(12.5));
        assert_eq!(length("12.5m"), Some(12.5));
        assert!((length("40'").unwrap() - 12.192).abs() < 1e-9);
        assert!((length("40 ft").unwrap() - 12.192).abs() < 1e-9);
        assert!((length("12'6\"").unwrap() - 3.81).abs() < 1e-9);
        assert_eq!(length("tall"), None);
        assert_eq!(length("-3"), None);
    }

    #[test]
    fn kinds_and_roofs() {
        assert_eq!(kind("detached"), Kind::House);
        assert_eq!(kind("yes"), Kind::Other);
        assert_eq!(roof(Some("skillion")), Roof::Flat);
        assert!(!is_building("no"));
        assert!((walls(Kind::Commercial, 10.0, Roof::Flat) - 40.0).abs() < 1e-9);
    }
}
