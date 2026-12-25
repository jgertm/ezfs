//! The U.S. Standard Atmosphere, 1976, from sea level to 86 km.
//!
//! Source: "U.S. Standard Atmosphere, 1976", NOAA, NASA and USAF,
//! NOAA-S/T 76-1562. Part 1 section 1.2 gives the constants, table 4 the
//! seven layers of constant temperature gradient in geopotential height,
//! and equations 33a and 33b the pressure in a layer with and without a
//! gradient. Below 32 km it is the ICAO standard atmosphere.
//!
//! Above 86 km the air is no longer mixed and the model changes form;
//! here the top layer is simply carried on, which is wrong up there.
//!
//! The haze in the air is weather too (`Aerosol`): how far one can see,
//! and what the particles are, by the aerosol types of OPAC.
//!
//! A day that is not standard (`Weather`) is described by one
//! temperature offset, applied at every height, and the pressure at sea
//! level. The pressure is the standard's, shifted in height so that sea
//! level has the pressure asked for: a height's pressure altitude is
//! the height plus the pressure altitude of sea level, which is how an
//! altimeter set to QNH reckons. The temperature is the standard's at
//! the pressure altitude plus the offset, which is how aircraft
//! handbooks state performance ("pressure altitude 4000 ft, 20 C above
//! standard"). It is not a hydrostatically consistent atmosphere: a real
//! warm column is also taller.

use glam::DVec3;
use serde::{Deserialize, Serialize};

/// Standard gravity, m/s^2, by which geopotential height is defined.
pub const G0: f64 = 9.806_65;
/// Gas constant of air, J/(kg K): the 1976 standard's universal gas
/// constant, 8314.32 J/(kmol K), over its molar mass of air, 28.9644
/// kg/kmol.
pub const GAS_CONSTANT: f64 = 8314.32 / 28.9644;
/// Ratio of specific heats of air.
pub const GAMMA: f64 = 1.4;
/// The earth's radius for converting geometric to geopotential height,
/// m. Section 1.2.3 of the standard.
pub const EARTH_RADIUS: f64 = 6_356_766.0;

pub const SEA_LEVEL_PRESSURE: f64 = 101_325.0;
pub const SEA_LEVEL_TEMPERATURE: f64 = 288.15;
pub const SEA_LEVEL_DENSITY: f64 = SEA_LEVEL_PRESSURE / (GAS_CONSTANT * SEA_LEVEL_TEMPERATURE);

/// A layer: its base geopotential height (m), the temperature (K) and
/// pressure (Pa) there, and the temperature gradient above it (K/m).
/// The pressures follow from the rest; a test recomputes them.
const LAYERS: [(f64, f64, f64, f64); 7] = [
    (0.0, 288.15, 101_325.0, -0.0065),
    (11_000.0, 216.65, 22_632.06, 0.0),
    (20_000.0, 216.65, 5_474.889, 0.001),
    (32_000.0, 228.65, 868.018_7, 0.0028),
    (47_000.0, 270.65, 110.906_3, 0.0),
    (51_000.0, 270.65, 66.938_87, -0.0028),
    (71_000.0, 214.65, 3.956_420, -0.002),
];

/// The state of the air at one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// K.
    pub temperature: f64,
    /// Pa.
    pub pressure: f64,
    /// kg/m^3.
    pub density: f64,
    /// m/s.
    pub speed_of_sound: f64,
    /// Dynamic viscosity, Pa s.
    pub viscosity: f64,
}

/// Geopotential height for a geometric height above sea level, m.
pub fn geopotential(height: f64) -> f64 {
    EARTH_RADIUS * height / (EARTH_RADIUS + height)
}

/// Standard temperature (K) and pressure (Pa) at a geopotential height.
fn standard(h: f64) -> (f64, f64) {
    let (base, t0, p0, lapse) = LAYERS.iter().rev().find(|l| h >= l.0).copied().unwrap_or(LAYERS[0]);
    let t = t0 + lapse * (h - base);
    let p = if lapse == 0.0 {
        p0 * (-G0 * (h - base) / (GAS_CONSTANT * t0)).exp()
    } else {
        p0 * (t0 / t).powf(G0 / (GAS_CONSTANT * lapse))
    };
    (t, p)
}

/// The weather: the air's departure from the standard atmosphere, the
/// wind, the haze and the clouds. One report for the whole earth: `wind`
/// has how the air moves at each place, and `clouds` where the clouds are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    /// How much warmer than standard the air is at every pressure
    /// altitude, K.
    pub temperature_offset: f64,
    /// Pressure at sea level, Pa: QNH.
    pub sea_level_pressure: f64,
    /// The air's velocity over the ground in the local north, east and
    /// down axes, m/s, as an aerodrome reports it, 10 m above open ground:
    /// a wind from the west blows east. `wind::mean` has it at each height.
    pub wind: DVec3,
    /// The particles in the air.
    #[serde(default)]
    pub aerosol: Aerosol,
    /// The clouds: layers as a METAR has them, and the marine layer
    /// (`clouds`).
    #[serde(default)]
    pub clouds: clouds::Clouds,
    #[serde(default)]
    pub turbulence: Turbulence,
}

/// How rough the air is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turbulence {
    /// As the wind, the sun and the clouds make it (`wind`).
    #[default]
    Auto,
    Off,
    /// The levels of MIL-F-8785C (`gusts::mil`), in any weather.
    Light,
    Moderate,
    Severe,
}

impl Turbulence {
    pub const ALL: [Turbulence; 5] = [Turbulence::Auto, Turbulence::Off, Turbulence::Light, Turbulence::Moderate, Turbulence::Severe];

    pub fn id(self) -> &'static str {
        match self {
            Turbulence::Auto => "auto",
            Turbulence::Off => "off",
            Turbulence::Light => "light",
            Turbulence::Moderate => "moderate",
            Turbulence::Severe => "severe",
        }
    }

    pub fn from_id(id: &str) -> Option<Turbulence> {
        Turbulence::ALL.into_iter().find(|t| t.id() == id)
    }
}

impl Weather {
    pub const STANDARD: Weather = Weather {
        temperature_offset: 0.0,
        sea_level_pressure: SEA_LEVEL_PRESSURE,
        wind: DVec3::ZERO,
        aerosol: Aerosol::CLEAR,
        clouds: clouds::Clouds::CLEAR,
        turbulence: Turbulence::Auto,
    };

    /// The air at a geometric height above sea level, m.
    pub fn air(&self, height: f64) -> Air {
        let shift = pressure_altitude(self.sea_level_pressure);
        air_at(geopotential(height) + shift, self.temperature_offset)
    }

    /// A wind blowing from `direction` (rad from true north, as winds
    /// are reported) at `speed` (m/s).
    pub fn wind_from(direction: f64, speed: f64) -> DVec3 {
        let (sin, cos) = direction.sin_cos();
        DVec3::new(-speed * cos, -speed * sin, 0.0)
    }
}

impl Default for Weather {
    fn default() -> Weather {
        Weather::STANDARD
    }
}

/// The haze: aerosol, the particles in the air, as a type of OPAC's
/// and an amount. Its extinction falls off with height above sea level
/// as exp(-h / scale_height), and the amount is given as the
/// visibility at sea level that it and the air together leave.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aerosol {
    /// The meteorological optical range at sea level, m: the distance
    /// over which the air, molecules and particles together, takes out
    /// 95% of a beam of light (WMO, "Guide to Instruments and Methods
    /// of Observation", WMO-No. 8, 2018, volume I, chapter 9), so that
    /// the extinction coefficient is -ln 0.05 / visibility. OPAC's own
    /// visibilities (Table 3) are this, at 550 nm.
    pub visibility: f64,
    /// m.
    pub scale_height: f64,
    pub kind: AerosolKind,
}

impl Aerosol {
    /// The clear-day model uses the OPAC continental average aerosol.
    /// The model uses a 1.2 km layer and 32 km visibility for an optical depth of 0.1 at 550 nm.
    /// OPAC specifies 35 km visibility and an optical depth of 0.15 for its deeper layers.
    pub const CLEAR: Aerosol = Aerosol {
        visibility: 32_000.0,
        scale_height: 1200.0,
        kind: AerosolKind::ContinentalAverage,
    };
}

impl Default for Aerosol {
    fn default() -> Aerosol {
        Aerosol::CLEAR
    }
}

/// The extinction of light the visibility is reckoned from: the
/// fraction a beam keeps over the visibility, 5%, as -ln 0.05.
pub const VISIBILITY_CONTRAST: f64 = 2.995_732_273_553_991;

/// The tropospheric aerosol types of OPAC: Hess, Koepke and Schult,
/// "Optical Properties of Aerosols and Clouds: The Software Package
/// OPAC", Bulletin of the American Meteorological Society 79(5), 831
/// (1998).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AerosolKind {
    ContinentalClean,
    ContinentalAverage,
    ContinentalPolluted,
    Urban,
    Desert,
    MaritimeClean,
    MaritimePolluted,
    MaritimeTropical,
    Arctic,
    Antarctic,
}

/// What an aerosol type does to light: OPAC's Table 3 (p. 839), at a
/// relative humidity of 80%.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AerosolOptics {
    /// The single-scattering albedo at 550 nm.
    pub albedo: f64,
    /// The asymmetry parameter of the phase function at 550 nm.
    pub g: f64,
    /// Ångström exponents, extinction going as λ^-α: from 350 to
    /// 500 nm, and from 500 to 800 nm.
    pub angstrom_short: f64,
    pub angstrom_long: f64,
    /// OPAC's own visibility for the type, m, which its typical amount
    /// leaves.
    pub visibility: f64,
}

impl AerosolKind {
    pub const ALL: [AerosolKind; 10] = [
        AerosolKind::ContinentalClean,
        AerosolKind::ContinentalAverage,
        AerosolKind::ContinentalPolluted,
        AerosolKind::Urban,
        AerosolKind::Desert,
        AerosolKind::MaritimeClean,
        AerosolKind::MaritimePolluted,
        AerosolKind::MaritimeTropical,
        AerosolKind::Arctic,
        AerosolKind::Antarctic,
    ];

    /// OPAC's Table 3: ω0, g, α (0.35-0.5 µm), α (0.5-0.8 µm), and the
    /// visibility, km.
    pub fn optics(self) -> AerosolOptics {
        let (albedo, g, angstrom_short, angstrom_long, visibility_km) = match self {
            AerosolKind::ContinentalClean => (0.972, 0.709, 1.10, 1.42, 79.0),
            AerosolKind::ContinentalAverage => (0.925, 0.703, 1.11, 1.42, 35.0),
            AerosolKind::ContinentalPolluted => (0.892, 0.698, 1.13, 1.45, 16.0),
            AerosolKind::Urban => (0.817, 0.689, 1.14, 1.43, 8.0),
            AerosolKind::Desert => (0.888, 0.729, 0.20, 0.17, 19.0),
            AerosolKind::MaritimeClean => (0.997, 0.772, 0.12, 0.08, 30.0),
            AerosolKind::MaritimePolluted => (0.975, 0.756, 0.41, 0.35, 24.0),
            AerosolKind::MaritimeTropical => (0.998, 0.774, 0.07, 0.04, 55.0),
            AerosolKind::Arctic => (0.887, 0.721, 0.85, 0.89, 88.0),
            AerosolKind::Antarctic => (1.000, 0.784, 0.34, 0.73, 130.0),
        };
        AerosolOptics { albedo, g, angstrom_short, angstrom_long, visibility: visibility_km * 1000.0 }
    }

    /// The name OPAC gives it.
    pub fn name(self) -> &'static str {
        match self {
            AerosolKind::ContinentalClean => "Continental clean",
            AerosolKind::ContinentalAverage => "Continental average",
            AerosolKind::ContinentalPolluted => "Continental polluted",
            AerosolKind::Urban => "Urban",
            AerosolKind::Desert => "Desert",
            AerosolKind::MaritimeClean => "Maritime clean",
            AerosolKind::MaritimePolluted => "Maritime polluted",
            AerosolKind::MaritimeTropical => "Maritime tropical",
            AerosolKind::Arctic => "Arctic",
            AerosolKind::Antarctic => "Antarctic",
        }
    }

    /// A short name for page addresses: `continental-average`.
    pub fn id(self) -> &'static str {
        match self {
            AerosolKind::ContinentalClean => "continental-clean",
            AerosolKind::ContinentalAverage => "continental-average",
            AerosolKind::ContinentalPolluted => "continental-polluted",
            AerosolKind::Urban => "urban",
            AerosolKind::Desert => "desert",
            AerosolKind::MaritimeClean => "maritime-clean",
            AerosolKind::MaritimePolluted => "maritime-polluted",
            AerosolKind::MaritimeTropical => "maritime-tropical",
            AerosolKind::Arctic => "arctic",
            AerosolKind::Antarctic => "antarctic",
        }
    }

    pub fn from_id(id: &str) -> Option<AerosolKind> {
        AerosolKind::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// The geopotential height at which the standard atmosphere has
/// `pressure` (Pa), within its lowest layer: the inverse of equation
/// 33a. Exactly 0 at the standard sea-level pressure.
pub fn pressure_altitude(pressure: f64) -> f64 {
    let (_, t0, p0, lapse) = LAYERS[0];
    let t = t0 * (pressure / p0).powf(-GAS_CONSTANT * lapse / G0);
    (t - t0) / lapse
}

/// The air at a geometric height above sea level (m), on a day warmer
/// than standard by `temperature_offset` (K) at every height, with the
/// standard pressure at sea level.
pub fn air(height: f64, temperature_offset: f64) -> Air {
    air_at(geopotential(height), temperature_offset)
}

/// The air at a pressure altitude, as a geopotential height (m), on a
/// day warmer than standard by `temperature_offset` (K).
fn air_at(pressure_altitude: f64, temperature_offset: f64) -> Air {
    let (standard_temperature, pressure) = standard(pressure_altitude);
    // Keep the temperature physical whatever is asked for.
    let temperature = (standard_temperature + temperature_offset).max(100.0);
    Air {
        temperature,
        pressure,
        density: pressure / (GAS_CONSTANT * temperature),
        speed_of_sound: (GAMMA * GAS_CONSTANT * temperature).sqrt(),
        // Sutherland's law with the standard's constants (equation 51).
        viscosity: 1.458e-6 * temperature.powf(1.5) / (temperature + 110.4),
    }
}

/// Standard air density at a height above sea level, kg/m^3.
pub fn density(height: f64) -> f64 {
    air(height, 0.0).density
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: f64, want: f64, relative: f64) -> bool {
        (got - want).abs() <= relative * want.abs()
    }

    #[test]
    fn layer_base_pressures_follow_from_the_layers_below() {
        for pair in LAYERS.windows(2) {
            let (base, _, published, _) = pair[1];
            // Just below the base, so the lower layer's formula is used.
            let (_, p) = standard(base - 1e-6);
            assert!(close(p, published, 2e-6), "{base} m: {p} against {published}");
        }
    }

    #[test]
    fn matches_the_published_tables() {
        // U.S. Standard Atmosphere, 1976, table 1, by geometric height:
        // (m, K, Pa, kg/m^3).
        let table = [
            (0.0, 288.150, 101_325.0, 1.2250),
            (1_000.0, 281.651, 89_876.0, 1.1117),
            (5_000.0, 255.676, 54_048.0, 0.73643),
            (10_000.0, 223.252, 26_500.0, 0.41351),
            (15_000.0, 216.650, 12_112.0, 0.19476),
            (20_000.0, 216.650, 5_529.3, 0.088910),
            (30_000.0, 226.509, 1_197.0, 0.018410),
            (40_000.0, 250.350, 287.14, 0.0039957),
            (50_000.0, 270.650, 79.779, 0.0010269),
            (60_000.0, 247.021, 21.958, 0.00030968),
            (70_000.0, 219.585, 5.2209, 0.000082829),
            (80_000.0, 198.639, 1.0524, 0.000018458),
        ];
        for (height, t, p, rho) in table {
            let a = air(height, 0.0);
            assert!((a.temperature - t).abs() < 0.002, "{height} m: {} K", a.temperature);
            assert!(close(a.pressure, p, 2e-4), "{height} m: {} Pa", a.pressure);
            assert!(close(a.density, rho, 2e-4), "{height} m: {} kg/m^3", a.density);
        }
        // Speed of sound and viscosity at sea level, same table.
        let sea = air(0.0, 0.0);
        assert!(close(sea.speed_of_sound, 340.294, 1e-5), "{}", sea.speed_of_sound);
        assert!(close(sea.viscosity, 1.7894e-5, 1e-4), "{}", sea.viscosity);
    }

    #[test]
    fn a_warm_day_thins_the_air_at_the_same_pressure() {
        let (standard, warm) = (air(2000.0, 0.0), air(2000.0, 20.0));
        assert_eq!(standard.pressure, warm.pressure);
        assert!(close(warm.density, standard.density * standard.temperature / (standard.temperature + 20.0), 1e-12));
    }

    #[test]
    fn a_standard_day_is_the_standard_atmosphere() {
        for height in [0.0, 1500.0, 9000.0, 30_000.0] {
            assert_eq!(Weather::STANDARD.air(height), air(height, 0.0));
        }
    }

    #[test]
    fn sea_level_has_the_pressure_asked_for() {
        for hpa in [950.0, 1000.0, 1013.25, 1040.0] {
            let weather = Weather { sea_level_pressure: hpa * 100.0, ..Weather::STANDARD };
            let sea = weather.air(0.0);
            assert!(close(sea.pressure, hpa * 100.0, 1e-9), "{hpa} hPa: {} Pa", sea.pressure);
        }
        // A high of 20 hPa: sea level is where the standard is about 168 m
        // below it (the standard falls 11.96 hPa in its first 100 m, table
        // 1). The pressure above is up by about as much as at sea level,
        // and the air, a degree warmer there, a little less dense.
        let shift = pressure_altitude(103_325.0);
        assert!((shift + 168.0).abs() < 3.0, "{shift} m");
        let high = Weather { sea_level_pressure: 103_325.0, ..Weather::STANDARD };
        let (high, standard) = (high.air(1000.0), air(1000.0, 0.0));
        let ratio = high.pressure / standard.pressure;
        assert!((1.019..1.023).contains(&ratio), "{ratio}");
        assert!((high.temperature - standard.temperature - 168.0 * 0.0065).abs() < 0.03);
        assert!(close(high.density / standard.density, ratio * standard.temperature / high.temperature, 1e-12));
    }

    #[test]
    fn a_wind_is_named_for_where_it_blows_from() {
        let west = Weather::wind_from(270f64.to_radians(), 10.0);
        assert!((west - DVec3::new(0.0, 10.0, 0.0)).length() < 1e-12, "{west}");
        let north = Weather::wind_from(0.0, 5.0);
        assert!((north - DVec3::new(-5.0, 0.0, 0.0)).length() < 1e-12, "{north}");
    }
}
