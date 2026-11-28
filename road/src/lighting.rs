//! Street lights, by rule: which roads are lit, how brightly, by heads
//! how far apart and how high, in what white; and the light of a city
//! that is not its streets'.
//!
//! # Which roads, and how brightly
//!
//! A road is lit where it runs through built-up land (`Line::lit`, which
//! the paver sets from the buildings the map has around it), and only if
//! its class is lit at all. The levels are the California Department
//! of Transportation's, "Traffic Operations Manual", chapter 205,
//! part 1, "Roadway Lighting" (January 2025):
//!
//! | class | lit | average maintained illuminance | source |
//! |---|---|---|---|
//! | motorway | no: only its interchanges | | section 3: freeway lighting is interchange lighting, "including ramps, mainlines, cross streets, gore areas"; the mainline between interchanges is not lit |
//! | ramp | yes | 0.8 fc | table 205-1, freeway interchange lanes; "luminaires ... placed a maximum of 180 feet apart" |
//! | trunk, primary, link | yes | 1.25 fc | table 205-4, major roads, 11 to 99 pedestrians an hour after dark |
//! | secondary, tertiary | yes | 0.83 fc | table 205-4, collectors, the same |
//! | street | yes | 0.42 fc | table 205-4, local roads, 10 pedestrians an hour or fewer |
//! | service, track, cycleway, footway, path, railways | no | | lit, where at all, by the road beside them or the land's own light |
//!
//! All of it in a white of 3,000 K: "Roadway lighting luminaires should
//! have a correlated color temperature (CCT) of 3,000 kelvins" (section
//! 2). The state's own highways are built to the manual; a city's
//! streets to the city's standards, which are taken here to be the
//! state's, with the same LED white (most Bay Area cities have
//! replaced their sodium lamps with LEDs; which lamp any street has is
//! not in any source read). That is a rule.
//!
//! # Heads
//!
//! How far apart the heads are, how high, how many lumens each, and on
//! which side, are rules: a design that gives the manual's average on
//! the road's usual width with a coefficient of utilisation of 0.4 (the
//! share of a head's lumens that falls on the road), `Lighting::lumens`
//! working the lumens out. Heads are full cutoff, the shape of
//! `lights::fixture::roadway`. The 180 ft for ramps is the manual's.
//!
//! # A city's other light
//!
//! Street lights are about a fifth of the light a city sends up.
//! Kyba, Ruby, Kuechly and others, "Direct measurement of the
//! contribution of street lighting to satellite observations of
//! nighttime light emissions from urban areas", Lighting Research &
//! Technology 53, 189-211 (2021), dimmed Tucson's street lights and
//! measured from space: the city's own street lights were 18% of what
//! it sent up before midnight (95% interval 15 to 23%), 21% with others'
//! street lights. So the rest of a city's light, from windows, car
//! parks, signs and floodlights, is taken as `OTHER_TO_STREETS` times
//! its street lights', and spread over the built-up land as the paver
//! finds it (`paver/src/land.rs`).

use crate::class::Class;
use crate::rules::Jurisdiction;

const FOOT: f32 = 0.3048;
/// Lux to a foot-candle.
pub const FOOT_CANDLE: f32 = 10.763_91;

/// How a class of road is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// The average maintained illuminance on the road the design is for,
    /// lx.
    pub design: f32,
    /// Heads along the road, m apart, on alternate sides when
    /// `staggered`, else all on the right of the way's direction.
    pub spacing: f32,
    pub staggered: bool,
    /// How high a head hangs over the road, m, and how far in from the
    /// road's edge.
    pub mount: f32,
    pub inset: f32,
    /// The road's usual width the design is made for, m.
    pub width: f32,
    /// The white, K.
    pub kelvin: f32,
}

/// The share of a head's lumens that falls on the road: a rule.
pub const UTILISATION: f32 = 0.4;

/// The rest of a city's light to its street lights': Kyba et al. 2021,
/// 0.82 / 0.18 (the module's notes).
pub const OTHER_TO_STREETS: f32 = 0.82 / 0.18;

/// The reflectance of the ground the street lights light, for the light
/// it sends up: asphalt and what is beside it, a rule.
pub const GROUND_REFLECTANCE: f32 = 0.1;

impl Lighting {
    /// The lumens of each head: what gives the design's average over
    /// the usual width, a head every `spacing` metres.
    pub fn lumens(&self) -> f32 {
        self.design * self.spacing * self.width / UTILISATION
    }

    /// The lumens that land on the ground for each metre of road, the
    /// road and what is beside it: all a full cutoff head sends.
    pub fn lumens_per_metre(&self) -> f32 {
        self.lumens() / self.spacing
    }
}

/// How a class is lit, if it is, under a jurisdiction's rules.
pub fn lighting(class: Class, jurisdiction: Jurisdiction) -> Option<Lighting> {
    let _ = jurisdiction;
    let lit = |design_fc: f32, spacing: f32, staggered: bool, mount_ft: f32, width: f32| Lighting {
        design: design_fc * FOOT_CANDLE,
        spacing,
        staggered,
        mount: mount_ft * FOOT,
        inset: 2.0,
        width,
        kelvin: 3000.0,
    };
    match class {
        Class::Ramp => Some(lit(0.8, 180.0 * FOOT, false, 40.0, 7.3)),
        Class::Trunk | Class::Primary | Class::Link => Some(lit(1.25, 30.0, true, 40.0, 22.0)),
        Class::Secondary | Class::Tertiary => Some(lit(0.83, 45.0, true, 35.0, 14.0)),
        Class::Street => Some(lit(0.42, 50.0, false, 30.0, 10.4)),
        _ => None,
    }
}

/// The lighting of each rank of class (`Class::rank`), as the shader's
/// table takes it: 16 entries of design lux (0 for unlit), spacing,
/// mounting height and inset, and staggered; and the heads' lumens.
pub fn table(jurisdiction: Jurisdiction) -> [[f32; 4]; 32] {
    let mut out = [[0.0; 4]; 32];
    for class in crate::class::CLASSES {
        if let Some(l) = lighting(class, jurisdiction) {
            let rank = class.rank() as usize;
            out[rank] = [l.lumens(), l.spacing, l.mount, l.inset];
            out[16 + rank] = [l.staggered as u32 as f32, l.design, l.kelvin, 0.0];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The heads come out as street lights do: a few thousand lumens on
    /// a local street, ten or twenty thousand on an arterial.
    #[test]
    fn heads_have_the_lumens_of_street_lights() {
        let street = lighting(Class::Street, Jurisdiction::UsCa).unwrap();
        assert!((3_000.0..8_000.0).contains(&street.lumens()), "{}", street.lumens());
        let major = lighting(Class::Primary, Jurisdiction::UsCa).unwrap();
        assert!((8_000.0..30_000.0).contains(&major.lumens()), "{}", major.lumens());
        assert!(lighting(Class::Motorway, Jurisdiction::UsCa).is_none());
        assert!(lighting(Class::Footway, Jurisdiction::UsCa).is_none());
    }
}
