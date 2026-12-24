//! The two-dimensional section model: lift, drag and pitching moment of
//! one aerofoil section at any angle of attack, with a hinged flap.
//!
//! A section is described by a handful of parameters (`Section`) rather
//! than a table, so that an aircraft can be flown from what its
//! documents give. The model has three parts, blended by how much of the
//! upper surface the flow is attached to, `attached`, from 1 to 0:
//!
//! **Attached flow.** Thin-aerofoil theory: lift `a0 sin(alpha - alpha0)`
//! about the quarter chord, a constant moment there, and a drag polar
//! with a minimum. A flap of chord fraction E deflected by delta shifts
//! the zero-lift angle and the moment by the theory's
//!
//!     theta = acos(2E - 1)
//!     d(alpha0)/d(delta) = -(1 - (theta - sin theta) / pi)
//!     d(cm)/d(delta)     = -sin theta (1 - cos theta) / 2
//!
//! (Abbott and von Doenhoff, "Theory of Wing Sections", 1959, section
//! 8.2; Glauert 1927). Real flaps do less, and less still at large
//! angles, which `Flap::effectiveness` and `Flap::saturation` describe.
//!
//! **Separated flow.** A flat plate, by Hoerner's fit to measurements
//! (Hoerner and Borst, "Fluid-Dynamic Lift", 1975, chapter 21, in the
//! form of Lindenburg, "Stall coefficients", ECN-RX-01-004, 2001):
//!
//!     cn = cd90 sin(alpha) / (0.56 + 0.44 |sin(alpha)|)
//!
//! normal to the chord, acting at 0.5 - 0.25 cos(alpha) of the chord:
//! the quarter chord at small angles, mid chord broadside on, three
//! quarters in reversed flow. This is what makes the model valid over
//! the whole circle, tail-first included.
//!
//! **Separation.** In steady flow the attached fraction falls from 1 to
//! 0 around the stall angle (a logistic curve; positive and negative
//! stall separately). A deflected flap moves the stall angle. The
//! fraction does not follow the angle of attack at once: `attached` is a
//! state that relaxes towards the steady value over a few chords of
//! travel, the first-order model of Goman and Khrabrov ("State-space
//! representation of aerodynamic characteristics of an aircraft at high
//! angles of attack", Journal of Aircraft 31(5), 1994), without their
//! pitch-rate delay term. That lag is where the hysteresis of a stall
//! comes from. The blend itself is linear in `attached`, not Kirchhoff's
//! ((1 + sqrt f) / 2)^2, because the separated end is taken from
//! measurements that Kirchhoff's free-streamline theory falls short of.
//!
//! **Compressibility.** The attached lift slope and moment are divided
//! by sqrt(1 - M^2), the Prandtl-Glauert rule, with the Mach number held
//! at `critical_mach` above it. That is a subsonic model: sound to about
//! Mach 0.6 for ordinary sections, and wrong beyond the critical Mach
//! number, where it has no shock stall, no wave drag and no movement of
//! the centre of pressure. A supersonic aircraft needs another variant
//! of `Section`; the enum is where it goes.
//!
//! Not modelled: Reynolds number (the parameters are for the Reynolds
//! numbers the aircraft flies at), leading-edge stall as a separate
//! mechanism, unsteady (apparent mass and shed wake) lift.

use serde::{Deserialize, Serialize};

/// An aerofoil section. Each variant is one model; an aircraft's file
/// says which with `model = "..."`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "model", rename_all = "snake_case")]
pub enum Section {
    Subsonic(Subsonic),
}

/// The subsonic section described at the top of this file. Angles in
/// radians, coefficients per radian.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Subsonic {
    /// Lift curve slope in attached, incompressible flow. Thin-aerofoil
    /// theory gives 2 pi; measured sections 5.7 to 6.3.
    pub lift_slope: f64,
    /// Angle of attack of zero lift, negative for positive camber.
    pub zero_lift_alpha: f64,
    /// Angle of attack at which half the flow has separated, flap up.
    pub stall_alpha: f64,
    /// The same for negative angles of attack, a negative number.
    pub negative_stall_alpha: f64,
    /// How abruptly the flow separates around the stall angle, 1/rad. 15
    /// is a gentle trailing-edge stall, 60 a sharp leading-edge one.
    pub stall_sharpness: f64,
    /// Chords of travel over which separation follows the angle of
    /// attack. 1 to 6.
    pub separation_lag: f64,
    /// Minimum profile drag coefficient.
    pub drag_min: f64,
    /// Lift coefficient at which drag is least.
    pub drag_min_lift: f64,
    /// Growth of profile drag with lift: cd = min + rise (cl - cl_min)^2.
    pub drag_rise: f64,
    /// Moment coefficient about the quarter chord in attached flow.
    pub moment: f64,
    /// Drag coefficient broadside on. 1.98 for a plate of infinite span;
    /// nearer 1.2 for strips of a wing of ordinary aspect ratio, whose
    /// ends let the flow round.
    pub drag_broadside: f64,
    /// Mach number above which the Prandtl-Glauert factor stops growing.
    pub critical_mach: f64,
}

/// How a hinged surface behaves beyond thin-aerofoil theory. One per
/// control input of an aircraft.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Flap {
    /// Fraction of the theoretical lift change achieved at small angles.
    /// 0.6 to 0.9 for sealed plain flaps, near 1 for a slotted flap.
    pub effectiveness: f64,
    /// Deflection, rad, at which the effect saturates: the effective
    /// deflection is `saturation tanh(delta / saturation)`.
    pub saturation: f64,
    /// How far the stall angle moves per radian of shift in the zero
    /// lift angle. Positive: a flap down brings the stall to a lower
    /// angle of attack. 0.2 to 0.6.
    pub stall_shift: f64,
    /// Profile drag of the deflected flap: cd = drag E^1.38 sin^2(delta).
    /// McCormick, "Aerodynamics, Aeronautics and Flight Mechanics", 2nd
    /// edition, section on flap drag, gives 1.7 for plain and split flaps
    /// and 0.9 for slotted ones.
    pub drag: f64,
}

/// A flap as one strip has it: where its hinge is and how far it is
/// deflected, with the behaviour of its control.
#[derive(Clone, Copy, Debug)]
pub struct Deflected {
    /// Flap chord over section chord.
    pub chord_fraction: f64,
    /// Rad, positive trailing edge down (towards negative lift normal).
    pub deflection: f64,
    pub flap: Flap,
}

/// What a deflected flap does to its section, to be summed over the
/// flaps of a strip.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlapEffect {
    /// Shift of the zero-lift angle, rad; negative for trailing edge down.
    pub zero_lift_shift: f64,
    /// Shift of both stall angles, rad.
    pub stall_shift: f64,
    /// Added moment coefficient about the quarter chord.
    pub moment: f64,
    /// Added profile drag coefficient.
    pub drag: f64,
    /// How far the line from leading to trailing edge has turned, rad.
    pub chord_line: f64,
}

/// Thin-aerofoil theory for a flap of chord fraction `e`: the change of
/// the zero-lift angle and of the quarter-chord moment coefficient per
/// radian of deflection.
pub fn flap_theory(e: f64) -> (f64, f64) {
    // The hinge is at x = 1 - e; with x = (1 - cos theta) / 2.
    let theta = (2.0 * e - 1.0).clamp(-1.0, 1.0).acos();
    let lift = 1.0 - (theta - theta.sin()) / std::f64::consts::PI;
    let moment = -0.5 * theta.sin() * (1.0 - theta.cos());
    (-lift, moment)
}

pub fn flap_effect(d: &Deflected) -> FlapEffect {
    let (zero_lift, moment) = flap_theory(d.chord_fraction);
    let f = &d.flap;
    let effective = f.effectiveness * f.saturation * (d.deflection / f.saturation).tanh();
    let shift = zero_lift * effective;
    FlapEffect {
        zero_lift_shift: shift,
        stall_shift: f.stall_shift * shift,
        moment: moment * effective,
        drag: f.drag * d.chord_fraction.powf(1.38) * d.deflection.sin().powi(2),
        chord_line: d.chord_fraction * d.deflection,
    }
}

impl std::ops::Add for FlapEffect {
    type Output = FlapEffect;
    fn add(self, o: FlapEffect) -> FlapEffect {
        FlapEffect {
            zero_lift_shift: self.zero_lift_shift + o.zero_lift_shift,
            stall_shift: self.stall_shift + o.stall_shift,
            moment: self.moment + o.moment,
            drag: self.drag + o.drag,
            chord_line: self.chord_line + o.chord_line,
        }
    }
}

/// Section coefficients, on the wind axes of the section: lift square to
/// the local flow, drag along it, moment nose up about the quarter chord.
#[derive(Clone, Copy, Debug, Default)]
pub struct Coefficients {
    pub lift: f64,
    pub drag: f64,
    pub moment: f64,
}

/// An angle wrapped into -pi..pi.
fn wrap(angle: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

impl Subsonic {
    /// The attached fraction the flow settles at, for an angle of attack.
    pub fn steady_attachment(&self, alpha: f64, flap: &FlapEffect) -> f64 {
        let alpha = wrap(alpha);
        let k = self.stall_sharpness;
        logistic(k * (self.stall_alpha + flap.stall_shift - alpha))
            * logistic(k * (alpha - self.negative_stall_alpha - flap.stall_shift))
    }

    /// Coefficients at an angle of attack and Mach number, for a given
    /// attached fraction.
    pub fn coefficients(&self, alpha: f64, mach: f64, attached: f64, flap: &FlapEffect) -> Coefficients {
        let alpha = wrap(alpha);
        let m = mach.min(self.critical_mach);
        let compressibility = 1.0 / (1.0 - m * m).sqrt();

        let lift = compressibility * self.lift_slope * (alpha - self.zero_lift_alpha - flap.zero_lift_shift).sin();
        let drag = self.drag_min + self.drag_rise * (lift - self.drag_min_lift).powi(2) + flap.drag;
        let moment = compressibility * (self.moment + flap.moment);

        // The plate is the line from the leading to the trailing edge.
        let (sin, cos) = (alpha + flap.chord_line).sin_cos();
        let normal = self.drag_broadside * sin / (0.56 + 0.44 * sin.abs());
        let centre = 0.5 - 0.25 * cos;

        let f = attached.clamp(0.0, 1.0);
        Coefficients {
            lift: f * lift + (1.0 - f) * normal * cos,
            drag: f * drag + (1.0 - f) * (normal * sin + self.drag_min + flap.drag),
            moment: f * moment - (1.0 - f) * normal * (centre - 0.25),
        }
    }
}

impl Section {
    pub fn steady_attachment(&self, alpha: f64, flap: &FlapEffect) -> f64 {
        match self {
            Section::Subsonic(s) => s.steady_attachment(alpha, flap),
        }
    }

    pub fn coefficients(&self, alpha: f64, mach: f64, attached: f64, flap: &FlapEffect) -> Coefficients {
        match self {
            Section::Subsonic(s) => s.coefficients(alpha, mach, attached, flap),
        }
    }

    /// The Mach number above which the section's compressibility rule
    /// stops growing.
    pub fn critical_mach(&self) -> f64 {
        match self {
            Section::Subsonic(s) => s.critical_mach,
        }
    }

    /// Chords of travel over which separation follows the angle of attack.
    pub fn separation_lag(&self) -> f64 {
        match self {
            Section::Subsonic(s) => s.separation_lag,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A NACA 2412-like section.
    fn section() -> Subsonic {
        Subsonic {
            lift_slope: 6.0,
            zero_lift_alpha: -0.036,
            stall_alpha: 0.28,
            negative_stall_alpha: -0.24,
            stall_sharpness: 30.0,
            separation_lag: 3.0,
            drag_min: 0.007,
            drag_min_lift: 0.2,
            drag_rise: 0.006,
            moment: -0.047,
            drag_broadside: 1.98,
            critical_mach: 0.7,
        }
    }

    fn steady(s: &Subsonic, alpha: f64) -> Coefficients {
        let none = FlapEffect::default();
        s.coefficients(alpha, 0.0, s.steady_attachment(alpha, &none), &none)
    }

    #[test]
    fn flap_theory_matches_the_textbook_values() {
        // The theory's well-known values: a 20 % flap is worth 0.55 of
        // an equal change in angle of attack, a 30 % flap 0.66, and a
        // full-chord "flap" is the whole section.
        assert!((flap_theory(0.2).0 + 0.550).abs() < 0.002, "{}", flap_theory(0.2).0);
        assert!((flap_theory(0.3).0 + 0.661).abs() < 0.002, "{}", flap_theory(0.3).0);
        assert!((flap_theory(1.0).0 + 1.0).abs() < 1e-12);
        assert!(flap_theory(0.0).0.abs() < 1e-12 && flap_theory(0.0).1.abs() < 1e-12);
        // The moment is nose down and largest for a flap of about a quarter chord.
        assert!((flap_theory(0.25).1 + 0.6495).abs() < 0.001, "{}", flap_theory(0.25).1);
    }

    #[test]
    fn lift_is_linear_then_breaks_then_follows_the_plate() {
        let s = section();
        let slope = (steady(&s, 0.06).lift - steady(&s, 0.02).lift) / 0.04;
        assert!((slope - 6.0).abs() < 0.05, "slope {slope}");
        assert!(steady(&s, -0.036).lift.abs() < 0.01);

        // A maximum between 12 and 18 degrees, of a believable size.
        let (peak_alpha, peak) = (0..400)
            .map(|i| i as f64 * 0.001)
            .map(|a| (a, steady(&s, a).lift))
            .fold((0.0, 0.0), |best, x| if x.1 > best.1 { x } else { best });
        assert!((1.2..1.8).contains(&peak), "cl max {peak}");
        assert!((0.2..0.32).contains(&peak_alpha), "at {peak_alpha}");
        // Past the stall the lift has dropped and the drag has risen.
        let stalled = steady(&s, 0.45);
        assert!(stalled.lift < peak - 0.2 && stalled.drag > 0.3, "{stalled:?}");

        // Broadside on: no lift, the plate's drag, and it acts at mid chord.
        let broadside = steady(&s, std::f64::consts::FRAC_PI_2);
        assert!(broadside.lift.abs() < 1e-9 && (broadside.drag - 1.987).abs() < 0.01, "{broadside:?}");
        assert!((broadside.moment + 0.25 * 1.98).abs() < 0.01);
        // Tail first it still lifts the right way: a positive angle to
        // the reversed flow pushes the same side.
        let reversed = steady(&s, std::f64::consts::PI - 0.1);
        assert!(reversed.lift < -0.2 && reversed.drag > 0.0, "{reversed:?}");
    }

    #[test]
    fn coefficients_are_continuous_round_the_circle() {
        let s = section();
        let mut previous = steady(&s, -3.2);
        for i in 1..=6400 {
            let c = steady(&s, -3.2 + i as f64 * 0.001);
            assert!((c.lift - previous.lift).abs() < 0.04, "lift jumps at {}", -3.2 + i as f64 * 0.001);
            assert!((c.drag - previous.drag).abs() < 0.04);
            assert!((c.moment - previous.moment).abs() < 0.04);
            assert!(c.drag > 0.0);
            previous = c;
        }
    }

    #[test]
    fn a_flap_adds_lift_drag_and_nose_down_moment_and_stalls_earlier() {
        let s = section();
        let flap = Flap { effectiveness: 0.9, saturation: 0.7, stall_shift: 0.4, drag: 0.9 };
        let down = flap_effect(&Deflected { chord_fraction: 0.3, deflection: 0.35, flap });
        let none = FlapEffect::default();
        let at = |alpha: f64, e: &FlapEffect| s.coefficients(alpha, 0.0, s.steady_attachment(alpha, e), e);
        let (clean, flapped) = (at(0.05, &none), at(0.05, &down));
        assert!((0.9..1.4).contains(&(flapped.lift - clean.lift)), "lift gain {}", flapped.lift - clean.lift);
        assert!(flapped.drag > clean.drag + 0.01 && flapped.moment < clean.moment - 0.1);
        let peak = |e: &FlapEffect| (0..400).map(|i| at(i as f64 * 0.001, e).lift).fold(0.0, f64::max);
        assert!(peak(&down) > peak(&none) + 0.4, "{} against {}", peak(&down), peak(&none));
        assert!(s.steady_attachment(0.24, &down) < s.steady_attachment(0.24, &none) - 0.2);
    }

    #[test]
    fn compressibility_steepens_the_lift_curve_up_to_the_critical_mach_number() {
        let s = section();
        let none = FlapEffect::default();
        let lift = |mach: f64| s.coefficients(0.05, mach, 1.0, &none).lift;
        assert!((lift(0.5) / lift(0.0) - 1.0 / (1.0f64 - 0.25).sqrt()).abs() < 1e-12);
        assert_eq!(lift(0.7), lift(2.0));
    }
}
