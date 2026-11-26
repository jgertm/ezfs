//! Checks of the sky the build makes against the real one.

use sky::atmosphere::Atmosphere;

fn file(name: &str) -> Vec<u8> {
    let path = std::env::var(name).expect("the path in the environment");
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The sun's illuminance outside the atmosphere at one astronomical
/// unit, the "solar illuminance constant", is 133.8 klx by Darula,
/// Kittler and Gueymard ("Reference luminous solar constant and solar
/// luminance for illuminance calculations", Solar Energy 79, 2005), from
/// an older spectrum; the TSIS-1 spectrum should come within a percent.
#[test]
fn sunlight_is_as_bright_as_published() {
    let atmosphere: Atmosphere = serde_json::from_slice(&file("ATMOSPHERE")).unwrap();
    let [r, g, b] = atmosphere.sun_illuminance;
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    assert!((luminance / 133_800.0 - 1.0).abs() < 0.01, "{luminance}");
    // The sun outside the air is white with a touch of warmth: red the
    // most, blue the least.
    assert!(r > g && g > b && b / r > 0.8, "{r} {g} {b}");
    // The ozone's Chappuis band absorbs most at about 600 nm, and
    // hardly at all at 400 nm.
    let at = |w: f64| atmosphere.ozone_absorption[atmosphere.wavelengths.iter().position(|&x| x == w).expect("a sample")];
    assert!(at(600.0) > at(500.0) && at(500.0) > at(400.0) && at(600.0) > 10.0 * at(400.0));
    // Each channel's weights add up to the sun's light in it.
    for c in 0..3 {
        let sum: f64 = atmosphere.weights[c].iter().sum();
        assert!((sum / atmosphere.sun_illuminance[c] - 1.0).abs() < 1e-9);
    }
}

/// Sirius is the brightest star, Polaris where it should be.
#[test]
fn the_stars_are_the_real_ones() {
    let stars = sky::stars::decode(&file("STARS")).unwrap();
    assert!(stars.len() > 9000, "{}", stars.len());
    let luminance = |s: &sky::stars::Star| s.illuminance.dot(glam::Vec3::new(0.2126, 0.7152, 0.0722));
    let brightest = stars.iter().max_by(|a, b| luminance(a).total_cmp(&luminance(b))).unwrap();
    // Sirius: V = -1.46, at 6h45m09s -16°43'.
    assert!((luminance(brightest) as f64 / sky::illuminance_of_magnitude(-1.46) - 1.0).abs() < 0.02);
    let ra = brightest.direction.y.atan2(brightest.direction.x).to_degrees().rem_euclid(360.0);
    assert!((ra - 101.287).abs() < 0.01, "{ra}");
    // Polaris is within 0.75 degrees of the pole in J2000.
    assert!(stars.iter().any(|s| s.direction.z > 89.2f32.to_radians().sin() && luminance(s) > 1e-7));
}
