//! Clouds: what the weather says of them, the field of cloud water that
//! follows from it, and the marine layer's reach over the terrain.
//!
//! - **The weather's clouds** (`Clouds`) are a METAR's: up to
//!   `MAX_LAYERS` layers, each a kind, an amount in oktas, a base and a
//!   top, and, apart from them, the marine layer (`Marine`): the cool
//!   air under the inversion that caps it, with a deck of stratus in its
//!   top. `Clouds::parse` and `Clouds::metar` read and write them as a
//!   METAR's cloud groups (`field::layer_metar`).
//! - **The field** (`field`) is where the cloud water is, as an
//!   extinction coefficient at a place and a time: a pure function of
//!   the world's seed, the cloud streams, the place and UTC (README,
//!   "Randomness"), carried by the wind. `render/shaders/clouds.wgsl` is
//!   the same function on the GPU, and `//clouds:wgsl_test` holds the
//!   two together; the visibility and ceiling the page reports come
//!   from this one.
//! - **The marine layer's reach** (`marine`) is worked out from the
//!   terrain around the camera: where the cool air can flow from the
//!   sea under the inversion, over which ridges and through which gaps,
//!   and how far it has come over land.
//!
//! Heights are above mean sea level, the EGM2008 geoid, as altitude is
//! everywhere in the simulator.

pub mod field;
pub mod marine;
pub mod optics;
pub mod report;
pub mod tables;

use serde::{Deserialize, Serialize};

/// The most layers a weather has, besides the marine layer: as many as
/// a METAR reports in practice (FMH-1 and ICAO Annex 3 allow up to
/// three, plus significant convective cloud).
pub const MAX_LAYERS: usize = 4;

/// A foot, m.
pub const FOOT: f64 = 0.3048;

/// What a layer is made of and how it is shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Heaps with flat bases and rounded tops, a kilometre or so across.
    Cumulus,
    /// A layer of rolls and lumps, joined or not.
    Stratocumulus,
    /// An even grey sheet.
    Stratus,
    /// Thin ice cloud high up.
    Cirrus,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Cumulus, Kind::Stratocumulus, Kind::Stratus, Kind::Cirrus];

    /// The abbreviation of the WMO's International Cloud Atlas, as a
    /// METAR's remarks and a TAF use them.
    pub fn code(self) -> &'static str {
        match self {
            Kind::Cumulus => "CU",
            Kind::Stratocumulus => "SC",
            Kind::Stratus => "ST",
            Kind::Cirrus => "CI",
        }
    }

    pub fn from_code(code: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.code().eq_ignore_ascii_case(code))
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Cumulus => "cumulus",
            Kind::Stratocumulus => "stratocumulus",
            Kind::Stratus => "stratus",
            Kind::Cirrus => "cirrus",
        }
    }

    /// How deep a layer of this kind is when only its base is given, m:
    /// a typical depth. Cumulus of fair weather (humilis to mediocris)
    /// are about as deep as they are wide, a kilometre or two; a sheet
    /// of stratus or stratocumulus a few hundred metres, as the marine
    /// stratus of Iacobellis and Cayan (2013), 300 m; cirrus about two
    /// kilometres, Sassen and Comstock's (2001) mean of 1.8 km at
    /// mid-latitudes rounded (`optics`). Choices, for a METAR that
    /// gives no tops, in whole hundreds of feet as tops are reported.
    pub fn default_depth(self) -> f64 {
        let hundreds = match self {
            Kind::Cumulus => 50.0,
            Kind::Stratocumulus => 13.0,
            Kind::Stratus => 10.0,
            Kind::Cirrus => 60.0,
        };
        hundreds * 100.0 * FOOT
    }

    /// The kind a layer is taken to be when the report does not say:
    /// by its base, as the cloud atlas's étages have it, low cloud below
    /// 2 km being stratocumulus, the commonest, and high cloud above
    /// 6 km cirrus.
    pub fn by_height(base: f64) -> Kind {
        if base >= 6000.0 { Kind::Cirrus } else { Kind::Stratocumulus }
    }
}

/// One layer of cloud, the same everywhere: a METAR's cloud group.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub kind: Kind,
    /// How much of the sky it covers, eighths: 1-2 FEW, 3-4 SCT, 5-7
    /// BKN, 8 OVC.
    pub oktas: u8,
    /// Its base and top, m above mean sea level.
    pub base: f64,
    pub top: f64,
}

impl Layer {
    /// The fraction of the sky it covers.
    pub fn cover(&self) -> f64 {
        self.oktas as f64 / 8.0
    }

    /// Whether it makes a ceiling: broken or overcast (ICAO Annex 3,
    /// 4.5.4.4; the FAA's AIM, 7-1-17).
    pub fn is_ceiling(&self) -> bool {
        self.oktas >= 5
    }
}

/// The marine layer: cool, moist air from the sea under the inversion
/// that caps it, the top of it a deck of stratus where it is cool
/// enough to be cloud. Where it goes over the land follows from the
/// terrain (`marine`); these are its heights where it comes in from
/// the open sea.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marine {
    /// The base of the inversion, which is the top of the cloud, m
    /// above mean sea level.
    pub inversion: f64,
    /// How deep the deck of cloud below the inversion is over the open
    /// sea, m. Its base is the condensation level of the air under it;
    /// at or below the sea it is fog.
    pub thickness: f64,
}

impl Marine {
    /// The summer marine layer of the coast of central California: the
    /// inversion's base at 427 m, the 12Z mean over Oakland's soundings
    /// on the days of 1996 to 2011 when marine stratus covered the
    /// central coast (Iacobellis and Cayan, "The variability of
    /// California summertime marine stratus: Impacts on surface air
    /// temperatures", JGR Atmospheres 118, 2013, doi:10.1002/jgrd.50652,
    /// table 2), and a deck 300 m thick, the geometric thickness they
    /// give as typical of summertime marine stratus (paragraph 25).
    pub const SUMMER: Marine = Marine { inversion: 427.0, thickness: 300.0 };

    /// The deck's base over the open sea, m above mean sea level.
    pub fn base(&self) -> f64 {
        self.inversion - self.thickness
    }
}

/// The weather's clouds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clouds {
    /// From the lowest up; `None` past the last.
    pub layers: [Option<Layer>; MAX_LAYERS],
    pub marine: Option<Marine>,
}

impl Clouds {
    /// No cloud at all.
    pub const CLEAR: Clouds = Clouds { layers: [None; MAX_LAYERS], marine: None };

    pub fn layers(&self) -> impl Iterator<Item = &Layer> {
        self.layers.iter().flatten()
    }

    /// Whether there is any cloud.
    pub fn any(&self) -> bool {
        self.marine.is_some() || self.layers().next().is_some()
    }

    /// Reads cloud groups as a METAR writes them, separated by spaces or
    /// commas, heights in hundreds of feet: `FEW030CU SCT045 BKN250CI`.
    /// A layer's kind follows its height as a METAR's CB and TCU do,
    /// here any of `Kind::code`; without one it is `Kind::by_height`.
    /// Its top may follow a slash, `BKN045SC/060`, in hundreds of feet
    /// too, as a pilot report gives tops; without one it is the kind's
    /// `default_depth` above the base. `SKC`, `CLR`, `NSC`, `NCD` and an
    /// empty string are no layers. Heights here are above mean sea
    /// level: the layers are the same everywhere, and a METAR's are
    /// above its aerodrome.
    pub fn parse_layers(text: &str) -> Result<[Option<Layer>; MAX_LAYERS], String> {
        let mut layers = [None; MAX_LAYERS];
        let groups: Vec<&str> = text.split([' ', ',', '+']).filter(|g| !g.is_empty()).collect();
        let mut n = 0;
        for group in groups {
            let upper = group.to_ascii_uppercase();
            if ["SKC", "CLR", "NSC", "NCD"].contains(&upper.as_str()) {
                continue;
            }
            let bad = || format!("{group}: a cloud group, as BKN030, SCT045CU or OVC008ST/012");
            let (head, top) = match upper.split_once('/') {
                Some((head, top)) => (head, Some(top)),
                None => (upper.as_str(), None),
            };
            if head.len() < 6 || !head.is_char_boundary(3) || !head.is_char_boundary(6) {
                return Err(bad());
            }
            let oktas = match &head[..3] {
                "FEW" => 2,
                "SCT" => 4,
                "BKN" => 6,
                "OVC" => 8,
                _ => return Err(bad()),
            };
            let hundreds = |digits: &str| digits.parse::<u32>().ok().filter(|_| digits.len() == 3).map(|h| h as f64 * 100.0 * FOOT);
            let base = hundreds(&head[3..6]).ok_or_else(bad)?;
            let kind = match &head[6..] {
                "" => Kind::by_height(base),
                code => Kind::from_code(code).ok_or_else(bad)?,
            };
            let top = match top {
                Some(top) => hundreds(top).filter(|t| *t > base).ok_or_else(bad)?,
                None => base + kind.default_depth(),
            };
            if n == MAX_LAYERS {
                return Err(format!("{text}: at most {MAX_LAYERS} layers"));
            }
            layers[n] = Some(Layer { kind, oktas, base, top });
            n += 1;
        }
        layers[..n].sort_by(|a, b| a.map(|l| l.base).partial_cmp(&b.map(|l| l.base)).unwrap_or(std::cmp::Ordering::Equal));
        Ok(layers)
    }

    /// The layers as `parse_layers` reads them, tops included: the
    /// inverse of it. "" for none.
    pub fn layers_text(&self) -> String {
        self.layers()
            .map(|l| {
                let base = (l.base / FOOT / 100.0).round() as u32;
                let top = (l.top / FOOT / 100.0).round() as u32;
                format!("{}{:03}{}/{:03}", cover_code(l.oktas), base, l.kind.code(), top)
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A METAR's abbreviation for an amount of cloud, oktas.
pub fn cover_code(oktas: u8) -> &'static str {
    match oktas {
        0 => "SKC",
        1..=2 => "FEW",
        3..=4 => "SCT",
        5..=7 => "BKN",
        _ => "OVC",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_groups_are_read_as_a_metar_writes_them() {
        let layers = Clouds::parse_layers("BKN250 few030cu, OVC008ST/012").unwrap();
        let layers: Vec<Layer> = layers.into_iter().flatten().collect();
        assert_eq!(layers.len(), 3);
        // Sorted from the lowest.
        assert_eq!((layers[0].kind, layers[0].oktas), (Kind::Stratus, 8));
        assert!((layers[0].base - 243.84).abs() < 1e-9 && (layers[0].top - 365.76).abs() < 1e-9);
        assert_eq!((layers[1].kind, layers[1].oktas), (Kind::Cumulus, 2));
        assert!((layers[1].top - layers[1].base - Kind::Cumulus.default_depth()).abs() < 1e-9);
        // High and unnamed: cirrus.
        assert_eq!((layers[2].kind, layers[2].oktas), (Kind::Cirrus, 6));
        let clouds = Clouds { layers: Clouds::parse_layers("BKN250 few030cu, OVC008ST/012").unwrap(), marine: None };
        let again = Clouds { layers: Clouds::parse_layers(&clouds.layers_text()).unwrap(), marine: None };
        assert_eq!(again.layers_text(), clouds.layers_text());
        for (a, b) in again.layers().zip(clouds.layers()) {
            assert!((a.top - b.top).abs() < 1e-6 && a.base == b.base && a.kind == b.kind && a.oktas == b.oktas);
        }
        assert_eq!(Clouds::parse_layers("CLR").unwrap(), [None; MAX_LAYERS]);
        for bad in ["BKN30", "XXX030", "BKN030QQ", "BKN030/020", "FEW010 FEW020 FEW030 FEW040 FEW050"] {
            assert!(Clouds::parse_layers(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn broken_and_overcast_are_ceilings() {
        let layer = |oktas| Layer { kind: Kind::Stratus, oktas, base: 300.0, top: 600.0 };
        assert!(!layer(4).is_ceiling() && layer(5).is_ceiling() && layer(8).is_ceiling());
        assert_eq!([1, 3, 5, 8].map(cover_code), ["FEW", "SCT", "BKN", "OVC"]);
    }
}
