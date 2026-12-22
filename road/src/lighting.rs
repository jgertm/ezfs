//! Street lights, by rule: which roads are lit, how brightly, by heads
//! how far apart and how high, in what white; and the light of a city
//! that is not its streets'.
//!
//! # Which roads, and how brightly
//!
//! The map's explicit `lit` tag comes first for supported classes. Where
//! it is absent the paver tests the built-up land surrounding the OSM way.
//! Fixture schedules are US defaults, not an inventory of installed heads.
//! The City of Albany, California, *Street Lighting Evaluation* (2023),
//! pp. 22–24, gives output, spacing, height and arrangement by street class:
//! <https://www.albanyca.gov/files/assets/city/v/1/public-works/documents/albany-streetlighting-guidelines.pdf>.
//! We use the midpoints of its continuous arterial (S1), collector (S2)
//! and residential (S4) examples. S1 has two rows. Alternating heads at
//! half the per-side spacing preserves their number and flux per metre.
//!
//! | Class | Lumens per head | Feet per head | Mount (ft) |
//! |---|---:|---:|---:|
//! | Trunk, primary, link | 12,000 | 82.5 (165 per side) | 30 |
//! | Secondary, tertiary | 10,000 | 205 | 30 |
//! | Street | 6,000 | 350 | 25 |
//!
//! Ramps use Caltrans's *Traffic Operations Manual*, chapter 205 (2025),
//! part 1, table 205-1: 0.8 foot-candles and a maximum spacing of 180 ft.
//! The 7.3 m design width, 40 ft mount and 0.4 utilisation are assumptions.
//! The default 3,000 K white is Caltrans's section 2. Motorways between
//! interchanges and classes without a fixture schedule have no default heads.
//! <https://dot.ca.gov/-/media/dot-media/programs/traffic-operations/documents/trafficops/202501-ch-205-part-1-roadway-lighting-a11y.pdf>.
//!
//! # A city's other light
//!
//! Street lights are about a fifth of the light a city sends up.
//! Kyba, Ruby, Kuechly and others, "Direct measurement of the
//! contribution of street lighting to satellite observations of
//! nighttime light emissions from urban areas", Lighting Research &
//! Technology 53, 189-211 (2021), dimmed Tucson's street lights and
//! estimated from satellite measurements that undimmed municipal lamps
//! would account for 18% of emissions (95% interval 15 to 23%), 21% with others'
//! street lights. The model lights all the mapped roads, whoever owns
//! the lamps, so it takes the 21%. So the rest of a city's light, from windows, car
//! parks, signs and floodlights, is taken as `OTHER_TO_STREETS` times
//! its street lights', and spread over the built-up land as the paver
//! finds it (`paver/src/land.rs`).
//!
//! That light is of many kinds of lamp (`OTHER_LAMPS`). Their shares are
//! those of the lamps over car parks and outdoor areas in the United
//! States in 2018: 54.0% LED, 30.6% metal halide, 9.5% high pressure
//! sodium, and 5.9% others, left out here. U.S. Department of Energy,
//! *Adoption of Light-Emitting Diodes in Common Lighting Applications*
//! (2020), figure 3.13:
//! <https://www.energy.gov/eere/ssl/downloads/2020-led-adoption-report>.
//! The shares are of lamps, taken here as of light. The colour
//! temperatures are rules: 2,050 K for sodium, 4,000 K for metal halide,
//! and half of the LEDs each at 3,000 K and 5,000 K. Street lights keep
//! their one white: San José replaced its sodium street lights by 2023.
//! <https://www.sanjoseca.gov/your-government/departments-offices/transportation/streets/streetlights/led-conversion-program>.

use crate::class::Class;
use crate::rules::Jurisdiction;

const FOOT: f32 = 0.3048;
/// Lux to a foot-candle.
pub const FOOT_CANDLE: f32 = 10.763_91;

/// How a class of road is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// Luminous flux from one fixture, lm.
    pub flux: f32,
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
/// 0.79 / 0.21 (the module's notes).
pub const OTHER_TO_STREETS: f32 = 0.79 / 0.21;

/// The lamps of a city's other light: the share of it each kind sends,
/// and its white, K (the module's notes). The shares' sum is 1.
pub const OTHER_LAMPS: [(f32, f32); 4] = [(9.5 / 94.1, 2050.0), (27.0 / 94.1, 3000.0), (30.6 / 94.1, 4000.0), (27.0 / 94.1, 5000.0)];

/// The reflectance of the ground the street lights light, for the light
/// it sends up: asphalt and what is beside it, a rule.
pub const GROUND_REFLECTANCE: f32 = 0.1;

impl Lighting {
    /// The lumens of each head: what gives the design's average over
    /// the usual width, a head every `spacing` metres.
    pub fn lumens(&self) -> f32 {
        self.flux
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
    let lit = |flux: f32, spacing_ft: f32, staggered, mount_ft: f32, width| Lighting {
        flux,
        design: flux * UTILISATION / (spacing_ft * FOOT * width),
        spacing: spacing_ft * FOOT,
        staggered,
        mount: mount_ft * FOOT,
        inset: 2.0,
        width,
        kelvin: 3000.0,
    };
    match class {
        Class::Ramp => Some(lit(0.8 * FOOT_CANDLE * (180.0 * FOOT) * 7.3 / UTILISATION, 180.0, false, 40.0, 7.3)),
        Class::Trunk | Class::Primary | Class::Link => Some(lit(12_000.0, 82.5, true, 30.0, 22.0)),
        Class::Secondary | Class::Tertiary => Some(lit(10_000.0, 205.0, false, 30.0, 14.0)),
        Class::Street => Some(lit(6_000.0, 350.0, false, 25.0, 10.4)),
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
