//! The rotor speed of each kind of wind turbine that the inventory
//! (USWTDB, `third_party/uswtdb`) names in the built region.
//!
//! A rotor turns at `low` rev/min from the cut-in wind speed `start`,
//! m/s, up to `high` at the rated wind speed `rated`, and stops above
//! `stop`. A fixed-speed rotor has `low` equal to `high`.
//!
//! Where no maker's figure was read, the speeds are a rule: 70 m/s at
//! the blade tip at the rated wind, half that at cut-in, cut-in 3.5 m/s,
//! rated 12 m/s, stop 25 m/s. The read figures put the tip at 64 to
//! 95 m/s at rated speed (the six sourced kinds below).

/// A kind of rotor and its speed curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotor {
    /// The inventory's `t_model`. Empty for a turbine the inventory gives
    /// no model for.
    pub model: &'static str,
    pub diameter: f64,
    pub start: f64,
    pub rated: f64,
    pub stop: f64,
    pub low: f64,
    pub high: f64,
}

/// The tip speed of the rule at the rated wind, m/s.
pub const RULE_TIP: f64 = 70.0;

const fn sourced(model: &'static str, diameter: f64, start: f64, rated: f64, stop: f64, low: f64, high: f64) -> Rotor {
    Rotor { model, diameter, start, rated, stop, low, high }
}

/// The rule's curve for a rotor of `diameter` m.
pub fn rule(model: &'static str, diameter: f64) -> Rotor {
    let high = RULE_TIP * 60.0 / (std::f64::consts::PI * diameter);
    Rotor { model, diameter, start: 3.5, rated: 12.0, stop: 25.0, low: 0.5 * high, high }
}

/// The renderer keeps this many rotor clocks (`render::gpu`).
pub const CLOCKS: usize = 18;

/// The kinds with a maker's figure, from the sources in
/// assets/landmarks/README.md: Mitsubishi MWT62 §3.1, Vestas V47,
/// Siemens SWT-2.3-101, GE 1.x-100, GE 2.3-116, GE 2.0-2.7-116.
const SOURCED: [Rotor; 6] = [
    sourced("SWT-2.3-101", 101.0, 3.5, 12.5, 25.0, 6.0, 16.0),
    sourced("MWT62/1.0", 61.4, 3.0, 12.5, 25.0, 19.8, 19.8),
    sourced("V47-0.66", 47.0, 4.0, 15.0, 25.0, 28.5, 28.5),
    sourced("GE2.3-116", 116.0, 3.0, 12.0, 25.0, 7.9, 15.6),
    sourced("GE2.7-116", 116.0, 3.0, 12.0, 25.0, 7.4, 15.7),
    sourced("GE1.7-100", 100.0, 3.5, 12.0, 25.0, 9.65, 16.1),
];

/// The kinds by the rule: model and rotor diameter, m, as the
/// inventory gives them. The empty model is the turbines the inventory
/// sizes from the FAA's height alone (`landmark/turbines`), taken at
/// 136 m, the largest rotor of the Mulqueeney Ranch repowering.
const RULED: [(&str, f64); 12] = [
    ("GE1.5-77", 77.0),
    ("V80-1.8", 80.0),
    ("MM92", 92.5),
    ("V90-1.8", 90.0),
    ("V90-3.0", 90.0),
    ("SWT-2.3-93", 93.0),
    ("V150-4.5", 150.0),
    ("GE1.85-82.5", 82.5),
    ("NTK65", 16.0),
    ("29-STALL-225", 29.1),
    ("Bonus", 16.0),
    ("", 136.0),
];

/// Every kind, in the order of the renderer's rotor clocks.
pub fn rotors() -> Vec<Rotor> {
    SOURCED.into_iter().chain(RULED.into_iter().map(|(model, diameter)| rule(model, diameter))).collect()
}

/// The clock of a turbine of `model`: its place in `rotors`.
pub fn clock(model: &str) -> Option<usize> {
    rotors().iter().position(|r| r.model == model)
}

/// A rotor's angle at `utc`, s, in a wind of `speed` m/s: radians, from
/// 0 to -2π, as the renderer turns it.
pub fn angle(rotor: &Rotor, speed: f64, utc: f64) -> f32 {
    let rpm = if (rotor.start..rotor.stop).contains(&speed) {
        rotor.low + (rotor.high - rotor.low) * ((speed - rotor.start) / (rotor.rated - rotor.start)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    -((utc * rpm / 60.0).rem_euclid(1.0) * std::f64::consts::TAU) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_clock() {
        let all = rotors();
        assert!(all.len() <= CLOCKS);
        for (n, r) in all.iter().enumerate() {
            assert_eq!(clock(r.model), Some(n), "{} twice", r.model);
            assert!(r.low > 0.0 && r.low <= r.high && r.start < r.rated && r.rated < r.stop);
        }
    }

    #[test]
    fn the_rule_is_within_the_sourced_tip_speeds() {
        for r in SOURCED {
            let tip = r.high * std::f64::consts::PI * r.diameter / 60.0;
            assert!((60.0..100.0).contains(&tip), "{}: {tip}", r.model);
        }
        let r = rule("x", 100.0);
        assert!((r.high * std::f64::consts::PI * 100.0 / 60.0 - RULE_TIP).abs() < 1e-9);
    }
}
