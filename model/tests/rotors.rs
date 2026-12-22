//! The rotors found in the aircraft as the asset build writes them,
//! against the figures their airframe files quote from the sources:
//! blade count, diameter, the spinner, and the blade's pitch where the
//! source gives it.

use model::{BANDS, Model, Rotor, rotors};

fn load(path: &str) -> Model {
    // Bazel runs tests among their data files.
    model::load(&std::fs::read(path).unwrap()).unwrap()
}

/// The band whose middle is nearest `radius`, m.
fn band_at(rotor: &Rotor, radius: f32) -> &model::Band {
    let at = ((radius - rotor.root) / (rotor.tip - rotor.root) * BANDS as f32 - 0.5).round();
    &rotor.bands[at.clamp(0.0, BANDS as f32 - 1.0) as usize]
}

fn only_rotor(model: &Model) -> Rotor {
    let found = rotors(model);
    let names: Vec<&str> = found.iter().map(|r| model.nodes[r.node].name.as_str()).collect();
    // The wheels spin too, but are whole all round: no blades.
    assert_eq!(names, ["propeller"]);
    found.into_iter().next().unwrap()
}

#[test]
fn the_pc21_s_propeller() {
    let model = load("assets/aircraft/pc21/pc21.glb");
    let rotor = only_rotor(&model);
    println!("{rotor:#?}");
    // Five blades, 2388 mm across (TCDS, airframe.toml [propeller]).
    assert_eq!(rotor.blades, 5);
    assert!((rotor.tip - 1.194).abs() < 0.012, "tip at {} m", rotor.tip);
    // The blades come out of the spinner, 275 mm in radius as measured.
    assert!((rotor.root - 0.275).abs() < 0.02, "root at {} m", rotor.root);
    // 39 degrees at the 30 in (762 mm) station, as the maker's three-view
    // draws the blades (airframe.toml [propeller.blade]).
    let pitch = band_at(&rotor, 0.762).slope.atan().to_degrees();
    assert!((pitch - 39.0).abs() < 1.5, "{pitch} degrees at the 30 in station");
    // Every blade is a blade: none covers its whole share of the circle.
    for band in &rotor.bands {
        assert!(band.width > 0.0 && band.width < std::f32::consts::TAU / 5.0, "{band:?}");
    }
}

#[test]
fn the_172_s_propeller() {
    let model = load("assets/aircraft/c172sp/c172sp.glb");
    let rotor = only_rotor(&model);
    println!("{rotor:#?}");
    // Two blades, 76 in across (airframe.toml [propeller]).
    assert_eq!(rotor.blades, 2);
    assert!((rotor.tip - 0.9652).abs() < 0.01, "tip at {} m", rotor.tip);
    // 60 in of pitch, quoted at three-quarters of the radius.
    let r = 0.75 * 0.9652;
    let expected = (1.524 / (std::f32::consts::TAU * r)).atan().to_degrees();
    let pitch = band_at(&rotor, r).slope.atan().to_degrees();
    assert!((pitch - expected).abs() < 1.5, "{pitch} degrees at three-quarters, {expected} quoted");
}
