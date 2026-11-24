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
//! A day that is not standard is described by one temperature offset,
//! applied at every height, with the pressure left as the standard gives
//! it. Heights are then pressure altitudes, which is how aircraft
//! handbooks state performance ("pressure altitude 4000 ft, 20 C above
//! standard"). It is not a hydrostatically consistent atmosphere: a real
//! warm column is also taller.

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

/// The air at a geometric height above sea level (m), on a day warmer
/// than standard by `temperature_offset` (K) at every height.
pub fn air(height: f64, temperature_offset: f64) -> Air {
    let (standard_temperature, pressure) = standard(geopotential(height));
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
}
