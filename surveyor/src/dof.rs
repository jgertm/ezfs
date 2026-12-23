//! The FAA's Digital Obstacle File: the obstacles of a region and the
//! lights they carry by the FAA's rules for obstruction lighting.
//!
//! A line of a state's file, fixed width (`DOF_README.pdf` in the
//! download, "THE DOF FORMAT"), columns counted from 1:
//!
//! | columns | |
//! |---|---|
//! | 1-9 | the obstacle's number, `06-001212` |
//! | 11 | `O` verified, `U` unverified |
//! | 36-47 | latitude: degrees, minutes, seconds, hemisphere |
//! | 49-61 | longitude: the same |
//! | 63-80 | what it is: `TOWER`, `T-L TWR`, `BLDG` |
//! | 84-88 | its height above the ground, ft |
//! | 90-94 | its height above mean sea level, ft |
//! | 96 | its lighting: `R` red, `D` medium intensity white and red, `H` high intensity white and red, `M` medium intensity white, `S` high intensity white, `F` flood, `C` dual medium catenary, `W` synchronised red, `L` lighted of a kind not known, `N` none, `U` not known |
//!
//! Positions are WGS 84, with no epoch: the FAA converted its obstacle
//! data to WGS 84 in 2007, and its accuracy codes allow from 20 ft to a
//! mile. A light is placed above the ground the page draws there by the
//! obstacle's height above the ground: the file does not say which
//! vertical datum its heights above sea level are in, and the height
//! above the ground puts the light at the top of what is drawn, which
//! has no model of most obstacles. `surveyor obstacles --positions` puts
//! the lights of a modelled one on its model.
//!
//! **Which lights.** By FAA AC 70/7460-1N (2026), chapter 5, for a pole,
//! tower or similar structure, the kinds being those of AC
//! 150/5345-43J:
//! - Red (`R`, `L`, `W`): up to 150 ft, steady red L-810 at the top
//!   (5.5.1.1); above, flashing red L-864 at the top (5.5.1.2), and
//!   flashing red L-810 at intermediate levels up to 350 ft (5.5.2.2),
//!   L-864 at those above (5.5.2.3).
//! - Medium intensity white (`M`): L-865; white and red (`D`, `C`):
//!   L-864/L-865, white by day and red at night, at the same levels.
//! - High intensity (`S`): L-856; with red (`H`): L-856 and L-864.
//! - Flood (`F`), none and not known: no light drawn.
//!
//! How many intermediate levels a structure has is in the AC's figure
//! A-6, which was not read: here as many as keep the levels no more
//! than 350 ft apart, which is a rule. Each level is one light: the
//! two or more fixtures that ring a structure at a level are seen as
//! one from afar.

use glam::DVec3;
use lights::{Fixture, Light};

const FOOT: f64 = 0.3048;

/// An obstacle as its line has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Obstacle {
    pub number: String,
    pub verified: bool,
    pub lat: f64,
    pub lon: f64,
    pub kind: String,
    /// Height above the ground, m.
    pub agl: f64,
    pub lighting: char,
}

fn angle(text: &str, degrees: usize) -> Result<f64, String> {
    let d: f64 = text[..degrees].trim().parse().map_err(|_| format!("{text}: degrees"))?;
    let m: f64 = text[degrees + 1..degrees + 3].trim().parse().map_err(|_| format!("{text}: minutes"))?;
    let s: f64 = text[degrees + 4..degrees + 9].trim().parse().map_err(|_| format!("{text}: seconds"))?;
    let sign = match text.as_bytes()[degrees + 9] {
        b'N' | b'E' => 1.0,
        b'S' | b'W' => -1.0,
        _ => return Err(format!("{text}: hemisphere")),
    };
    Ok(sign * (d + m / 60.0 + s / 3600.0))
}

/// One line of the file, or None for a header line.
pub fn parse(line: &str) -> Result<Option<Obstacle>, String> {
    let b = line.as_bytes();
    if line.len() < 96 || !(b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2] == b'-') {
        return Ok(None);
    }
    let field = |a: usize, b: usize| line.get(a - 1..b).ok_or(format!("{line}: too short"));
    let agl: f64 = field(84, 88)?.trim().parse().map_err(|_| format!("{line}: height"))?;
    Ok(Some(Obstacle {
        number: field(1, 9)?.trim().to_string(),
        verified: field(11, 11)? == "O",
        lat: angle(field(36, 47)?, 2)?,
        lon: angle(field(49, 61)?, 3)?,
        kind: field(63, 80)?.trim().to_string(),
        agl: agl * FOOT,
        lighting: field(96, 96)?.chars().next().unwrap_or('U'),
    }))
}

/// The heights above the ground of an obstacle's intermediate levels of
/// lights, m: none up to 150 ft, one at half the height up to 350 ft,
/// and above that as many as keep them no more than 350 ft apart.
fn levels(agl: f64) -> Vec<f64> {
    if agl <= 150.0 * FOOT {
        return Vec::new();
    }
    let n = ((agl / (350.0 * FOOT)).ceil() as usize).max(2) - 1;
    (1..=n).map(|k| agl * k as f64 / (n + 1) as f64).collect()
}

/// The lights of an obstacle: at its top and at its intermediate levels.
pub fn lights(obstacle: &Obstacle) -> Vec<Light> {
    let tall = obstacle.agl > 150.0 * FOOT;
    let very_tall = obstacle.agl > 350.0 * FOOT;
    let (top, middle): (Fixture, Fixture) = match obstacle.lighting {
        'R' | 'L' | 'W' if !tall => (Fixture::L810, Fixture::L810),
        'R' | 'L' | 'W' => (Fixture::L864, if very_tall { Fixture::L864 } else { Fixture::L810Flashing }),
        'M' => (Fixture::L865, Fixture::L865),
        'D' | 'C' => (Fixture::L864L865, Fixture::L864L865),
        'S' => (Fixture::L856, Fixture::L856),
        'H' => (Fixture::L856L864, Fixture::L856L864),
        _ => return Vec::new(),
    };
    let foot = geodesy::to_ecef(geodesy::Geodetic::from_degrees(obstacle.lat, obstacle.lon, 0.0));
    // Lights that flash on one structure flash together.
    let phase = lights::phase(foot);
    std::iter::once((obstacle.agl, top))
        .chain(levels(obstacle.agl).into_iter().map(|h| (h, middle)))
        .map(|(height, fixture)| Light {
            what: format!("obstruction, {} {}", obstacle.number, obstacle.kind),
            at: foot.to_array(),
            ground: true,
            mount: height as f32,
            facing: 0.0,
            fixture,
            phase,
        })
        .collect()
}

/// The lit obstacles of a file within a box: south, west, north, east.
pub fn within(text: &str, bounds: [f64; 4]) -> Result<Vec<Obstacle>, String> {
    let [south, west, north, east] = bounds;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(o) = parse(line)? {
            if o.lat >= south && o.lat <= north && o.lon >= west && o.lon <= east {
                out.push(o);
            }
        }
    }
    Ok(out)
}

/// The centre of a light's level above its foot, ECEF: for tests.
pub fn position(light: &Light, ground: f64) -> DVec3 {
    let foot = geodesy::from_ecef(DVec3::from_array(light.at));
    geodesy::to_ecef(geodesy::Geodetic { height: ground + light.mount as f64, ..foot })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "06-001212 O US CA NEWARK           37 30 27.60N 122 04 48.60W T-L TWR            1 00204 00212 R 3 C N 2012AWP07613OE C 2015105 ";

    #[test]
    fn a_line_is_read() {
        let o = parse(LINE).unwrap().unwrap();
        assert_eq!(o.number, "06-001212");
        assert!(o.verified);
        assert!((o.lat - (37.0 + 30.0 / 60.0 + 27.6 / 3600.0)).abs() < 1e-9);
        assert!((o.lon + (122.0 + 4.0 / 60.0 + 48.6 / 3600.0)).abs() < 1e-9);
        assert_eq!(o.kind, "T-L TWR");
        assert!((o.agl - 204.0 * FOOT).abs() < 1e-9);
        assert_eq!(o.lighting, 'R');
        assert!(parse("OAS#      V CO ST CITY            DEG MIN SEC   DEG MIN SEC   TYPE                 HT    HT     H V IND STUDY           JDATE").unwrap().is_none());
    }

    /// A red-lit tower of 204 ft: an L-864 on top and a flashing L-810
    /// half way up.
    #[test]
    fn a_red_tower_has_a_flashing_top_and_a_middle() {
        let o = parse(LINE).unwrap().unwrap();
        let l = lights(&o);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].fixture, Fixture::L864);
        assert_eq!(l[1].fixture, Fixture::L810Flashing);
        assert!((l[1].mount as f64 - 102.0 * FOOT).abs() < 1e-3);
        assert_eq!(levels(100.0 * FOOT), Vec::<f64>::new());
        assert_eq!(levels(900.0 * FOOT).len(), 2);
    }
}
