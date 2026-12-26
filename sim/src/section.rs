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
//! the centre of pressure.
//!
//! **Transonic and supersonic.** `Transonic` is the same section with
//! what a thin wing of low aspect ratio does at any Mach number instead
//! of that rule. It depends on the plan of the whole surface that the
//! section is on (`Planform`), which `Aircraft::new` works out:
//!
//! - The lift slope is that of the surface: below Mach 1 the formula of
//!   the USAF DATCOM, section 4.1.3.2 (Lowry and Polhamus, NACA TN 3911,
//!   1957), with the sweep; above it linear theory for a wing with
//!   square tips, 4 / beta (1 - 1 / (2 A beta)), beta = sqrt(M^2 - 1)
//!   (Busemann's conical tips; Ashley and Landahl, "Aerodynamics of
//!   Wings and Bodies", 1965, section 8-3). Near Mach 1, where that
//!   grows without bound, the lift slope is the one at Mach 1 of the
//!   first. The strip's own slope is the one that makes the lifting line
//!   give it.
//! - The aerodynamic centre goes aft from the quarter chord to where
//!   that theory has it, (A beta - 2/3) / (2 A beta - 1) of the chord.
//! - The suction on the leading edge, which at low speed leaves only the
//!   lifting line's drag due to lift, is lost between the critical Mach
//!   number and the one at which the flow across the leading edge is
//!   supersonic. Without it the force is square to the chord: the drag
//!   grows by cl^2 over the strip's lift slope. The critical Mach number
//!   falls with lift as in Korn's relation, by cl / (10 cos^3 sweep)
//!   (W. H. Mason, "Analytic Models for Technology Integration in
//!   Aircraft Design", AIAA 90-3262, 1990).
//! - A flap changes the flow ahead of it less, and in supersonic flow
//!   not at all: it lifts in proportion to its chord, at its middle.
//! - Shocks separate the flow at a smaller angle of attack: the stall
//!   angles go with `stall_mach`, measured values.
//! - Friction is that of a turbulent boundary layer on a plate, which
//!   falls with the Mach number and the Reynolds number R of the chord:
//!   0.455 / ((log10 R)^2.58 (1 + 0.144 M^2)^0.65) (Raymer, "Aircraft
//!   Design: A Conceptual Approach", 2nd edition, equation 12.27).
//!   `drag_min` is for `REYNOLDS` at low speed. The wave drag of the thickness is not here but with the
//!   whole aircraft, whose volume makes it: `aircraft::Wave`.
//!
//! Not modelled: the effect of the Reynolds number on the stall and, in a
//! `Subsonic` section, on the drag (the parameters are for the Reynolds
//! numbers the aircraft flies at), leading-edge stall as a separate
//! mechanism, unsteady (apparent mass and shed wake) lift.

use serde::{Deserialize, Serialize};

/// An aerofoil section. Each variant is one model; an aircraft's file
/// says which with `model = "..."`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "model", rename_all = "snake_case")]
pub enum Section {
    Subsonic(Subsonic),
    Transonic(Transonic),
}

/// The plan of a whole lifting surface.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Planform {
    /// Span squared over area, as drawn, and as the flow has it with the
    /// root against a body (`StripDescription::aspect_factor`).
    pub aspect: f64,
    pub effective_aspect: f64,
    /// Sweep of the leading edge and of the mid-chord line, rad.
    pub leading_sweep: f64,
    pub middle_sweep: f64,
    /// The mean angle, rad, by which the surface's own vortices turn the
    /// flow down for each unit of its lift coefficient. An elliptical
    /// lifting line has 1 / (pi aspect), and a few strips have less.
    pub downwash: f64,
}

impl Default for Planform {
    /// A section on its own: a wing without ends.
    fn default() -> Planform {
        Planform { aspect: 1e9, effective_aspect: 1e9, leading_sweep: 0.0, middle_sweep: 0.0, downwash: 0.0 }
    }
}

/// A thin section at any Mach number: see the top of this file.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Transonic {
    /// The section at low speed. `critical_mach` is where it begins to
    /// change, at no lift.
    #[serde(flatten)]
    pub low_speed: Subsonic,
    /// The stall angles over those at low speed, by Mach number: [Mach,
    /// factor], straight lines between.
    pub stall_mach: [[f64; 2]; 4],
    #[serde(default)]
    pub planform: Planform,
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
    /// Of a slat or another leading-edge device: how much later the section
    /// stalls, rad for each radian of its travel. It keeps the flow attached
    /// round the nose, and adds lift only there. The stall at a negative
    /// angle stays where it is.
    #[serde(default)]
    pub stall_delay: f64,
    /// The chord that the part adds as it moves out, over the section's, and
    /// the deflection, rad, or m of a slide, where all of it is out: a slat, or a flap that
    /// moves aft before it turns (Fowler's). It grows in a straight line.
    #[serde(default)]
    pub area: Option<[f64; 2]>,
    /// The dynamic pressure, Pa, at which the control reverses: its load
    /// turns the elastic wing the other way, so its lift falls in a
    /// straight line to zero there. None: a stiff surface.
    #[serde(default)]
    pub reversal: Option<f64>,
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
    /// Shift of the stall angle upwards alone, rad.
    pub stall_delay: f64,
    /// The angle of attack, rad, that would load the nose as much: a flap
    /// turns the flow up ahead of it. The first Fourier coefficient of the
    /// same theory, delta (1 - theta / pi).
    pub nose: f64,
    /// The chord added, over the section's.
    pub area: f64,
    /// Added moment coefficient about the quarter chord.
    pub moment: f64,
    /// Added profile drag coefficient.
    pub drag: f64,
    /// How far the line from leading to trailing edge has turned, rad.
    pub chord_line: f64,
    /// In supersonic flow: the shift of the zero-lift angle, rad, and the
    /// moment coefficient about the middle of the chord over the lift
    /// slope.
    pub supersonic_shift: f64,
    pub supersonic_moment: f64,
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
        stall_delay: f.stall_delay * d.deflection,
        nose: effective * (1.0 - (2.0 * d.chord_fraction - 1.0).clamp(-1.0, 1.0).acos() / std::f64::consts::PI),
        area: f.area.map_or(0.0, |[most, at]| most * (d.deflection / at).clamp(0.0, 1.0)),
        moment: moment * effective,
        drag: f.drag * d.chord_fraction.powf(1.38) * d.deflection.sin().powi(2),
        chord_line: d.chord_fraction * d.deflection,
        // Ackeret: the flap alone lifts, evenly along its chord.
        supersonic_shift: -d.chord_fraction * effective,
        supersonic_moment: -0.5 * d.chord_fraction * (1.0 - d.chord_fraction) * effective,
    }
}

impl std::ops::Add for FlapEffect {
    type Output = FlapEffect;
    fn add(self, o: FlapEffect) -> FlapEffect {
        FlapEffect {
            zero_lift_shift: self.zero_lift_shift + o.zero_lift_shift,
            stall_shift: self.stall_shift + o.stall_shift,
            stall_delay: self.stall_delay + o.stall_delay,
            nose: self.nose + o.nose,
            area: self.area + o.area,
            moment: self.moment + o.moment,
            drag: self.drag + o.drag,
            chord_line: self.chord_line + o.chord_line,
            supersonic_shift: self.supersonic_shift + o.supersonic_shift,
            supersonic_moment: self.supersonic_moment + o.supersonic_moment,
        }
    }
}

impl std::ops::Mul<f64> for FlapEffect {
    type Output = FlapEffect;
    fn mul(self, k: f64) -> FlapEffect {
        FlapEffect {
            zero_lift_shift: self.zero_lift_shift * k,
            stall_shift: self.stall_shift * k,
            stall_delay: self.stall_delay * k,
            nose: self.nose * k,
            area: self.area * k,
            moment: self.moment * k,
            drag: self.drag * k,
            chord_line: self.chord_line * k,
            supersonic_shift: self.supersonic_shift * k,
            supersonic_moment: self.supersonic_moment * k,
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

/// From 0 at `from` to 1 at `to`, level at both.
pub fn smooth(x: f64, from: f64, to: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The Reynolds number that the least drag of a `Transonic` section and
/// the drag of a body with a `Wave` are for.
pub const REYNOLDS: f64 = 1e7;

/// Friction at a Mach number and a Reynolds number over that at low speed
/// and `REYNOLDS`.
pub fn friction(mach: f64, reynolds: f64) -> f64 {
    // The plate's law begins at about 1e5.
    (REYNOLDS.log10() / reynolds.max(1e5).log10()).powf(2.58) * (1.0 + 0.144 * mach * mach).powf(-0.65)
}

/// The drag coefficient that shocks add to a section `thickness` over its
/// chord thick, at a lift coefficient and a Mach number. Lock's rule,
/// 20 (M - Mc)^4, above the critical Mach number Mc that Korn's relation
/// gives a NACA 6-series section (Mason, AIAA 90-3262, as above), up to the
/// drag at Mach 1, which goes with the thickness to the power of 5/3 by
/// transonic similarity. Its factor is an estimate.
pub fn shock_drag(thickness: f64, lift: f64, mach: f64) -> f64 {
    // The drag diverges where its slope is 0.1: at Mc + (0.1 / 80)^(1/3).
    let critical = 0.87 - thickness - 0.1 * lift.abs() - 0.108;
    if thickness <= 0.0 || mach <= critical {
        return 0.0;
    }
    (20.0 * (mach - critical).powi(4)).min(4.5 * thickness.powf(5.0 / 3.0))
}

/// By this Mach number a flap no longer moves the flow ahead of it.
const FLAP_ALONE: f64 = 1.1;

impl Planform {
    /// The surface's lift slope, 1/rad, with a section slope of `slope`
    /// at low speed.
    pub fn lift_slope(&self, slope: f64, mach: f64) -> f64 {
        use std::f64::consts::{PI, TAU};
        let a = self.effective_aspect;
        let subsonic = |mach: f64| {
            let beta2 = 1.0 - mach * mach;
            let k = slope / TAU;
            TAU * a / (2.0 + (a * a / (k * k) * (beta2 + self.middle_sweep.tan().powi(2)) + 4.0).sqrt())
        };
        if mach <= 1.0 {
            return subsonic(mach);
        }
        let beta = (mach * mach - 1.0).sqrt();
        // Where the tips' Mach cones cover the whole wing (A beta < 1) the
        // theory is another, and the slope at Mach 1 governs.
        let supersonic = if a * beta > 1.0 { 4.0 / beta * (1.0 - 1.0 / (2.0 * a * beta)) } else { 2.0 / beta };
        let most = subsonic(1.0).min(PI * a / 2.0);
        // The smaller of the two, without a corner.
        (supersonic.powi(-8) + most.powi(-8)).powf(-0.125)
    }

    /// The strip's slope that makes the lifting line give the surface's.
    fn strip_slope(&self, slope: f64, mach: f64) -> f64 {
        let wanted = self.lift_slope(slope, mach);
        wanted / (1.0 - (wanted * self.downwash).min(0.8))
    }

    /// How far the aerodynamic centre is behind the quarter chord, over
    /// the chord.
    pub fn centre_shift(&self, critical: f64, mach: f64) -> f64 {
        let a = self.effective_aspect;
        let at = |ab: f64| (ab - 2.0 / 3.0) / (2.0 * ab - 1.0) - 0.25;
        // The Mach number of A beta = 1.
        let cones = (1.0 + 1.0 / (a * a)).sqrt();
        if mach < cones {
            at(1.0) * ((mach - critical) / (cones - critical)).max(0.0)
        } else {
            at(a * (mach * mach - 1.0).sqrt())
        }
    }
}

impl Transonic {
    fn stall_factor(&self, mach: f64) -> f64 {
        let t = &self.stall_mach;
        let i = t.windows(2).position(|w| mach < w[1][0]).unwrap_or(t.len() - 2);
        let k = ((mach - t[i][0]) / (t[i + 1][0] - t[i][0]).max(1e-9)).clamp(0.0, 1.0);
        t[i][1] + k * (t[i + 1][1] - t[i][1])
    }

    fn stalling(&self, mach: f64) -> Subsonic {
        let k = self.stall_factor(mach);
        let s = self.low_speed;
        Subsonic { stall_alpha: s.stall_alpha * k, negative_stall_alpha: s.negative_stall_alpha * k, ..s }
    }

    /// The part of the leading edge's suction that is lost.
    fn suction_lost(&self, lift: f64, mach: f64) -> f64 {
        let cos = self.planform.leading_sweep.cos();
        let critical = (self.low_speed.critical_mach - 0.1 * lift.abs() / cos.powi(3)).max(0.0);
        smooth(mach, critical, (1.0 / cos).max(1.0))
    }

    pub fn coefficients(&self, alpha: f64, mach: f64, reynolds: f64, attached: f64, flap: &FlapEffect) -> Coefficients {
        let s = &self.low_speed;
        let alone = smooth(mach, s.critical_mach, FLAP_ALONE);
        let slope = self.planform.strip_slope(s.lift_slope, mach);
        let mix = |low: f64, high: f64| low + alone * (high - low);

        let zero = mix(s.zero_lift_alpha + flap.zero_lift_shift, flap.supersonic_shift);
        let lift = slope * (wrap(alpha) - zero).sin();
        let drag = s.drag_min * friction(mach, reynolds)
            + s.drag_rise * (lift - s.drag_min_lift).powi(2)
            + self.suction_lost(lift, mach) * lift * lift / slope
            + flap.drag;
        let m = mach.min(s.critical_mach);
        let low = (s.moment + flap.moment) / (1.0 - m * m).sqrt();
        let moment = mix(low, slope * flap.supersonic_moment) - lift * self.planform.centre_shift(s.critical_mach, mach);
        s.separated(wrap(alpha), attached, flap, Coefficients { lift, drag, moment })
    }
}

impl Subsonic {
    /// The attached fraction the flow settles at, for an angle of attack.
    pub fn steady_attachment(&self, alpha: f64, flap: &FlapEffect) -> f64 {
        let alpha = wrap(alpha);
        let k = self.stall_sharpness;
        logistic(k * (self.stall_alpha + flap.stall_shift + flap.stall_delay - alpha))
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
        self.separated(alpha, attached, flap, Coefficients { lift, drag, moment })
    }

    /// The coefficients `whole` of attached flow, blended with those of
    /// separated flow.
    fn separated(&self, alpha: f64, attached: f64, flap: &FlapEffect, whole: Coefficients) -> Coefficients {
        let Coefficients { lift, drag, moment } = whole;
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
    /// The section as it is on a surface, with its least drag times
    /// `roughness`.
    ///
    /// Lifting-line theory gives a surface of aspect ratio A the lift
    /// slope a / (1 + a / (pi A)), which is too much when A is small: it
    /// knows nothing of the chord. Helmbold's formula in Diederich's form,
    /// a A / (a/pi + sqrt(A^2 + (a/pi)^2)), holds from slender to high
    /// aspect ratios (Helmbold 1942; Diederich, NACA TN 2335, 1951; it is
    /// the formula of the USAF DATCOM, section 4.1.3.2, for unswept wings
    /// in incompressible flow). So the section's slope is scaled by the
    /// factor that makes the lifting line give that instead. The loading's
    /// shape, the induced drag for a given lift and the downwash are still
    /// the lifting line's. A `Transonic` section does the same at each
    /// Mach number.
    pub fn on_surface(self, plan: Planform, roughness: f64) -> Section {
        match self {
            Section::Subsonic(s) => {
                let k = s.lift_slope / std::f64::consts::PI;
                let a = plan.effective_aspect;
                let wanted = s.lift_slope * a / (k + (a * a + k * k).sqrt());
                let factor = wanted / (1.0 - wanted / (std::f64::consts::PI * plan.aspect)) / s.lift_slope;
                Section::Subsonic(Subsonic {
                    drag_min: s.drag_min * roughness,
                    lift_slope: s.lift_slope * factor.clamp(0.3, 1.5),
                    ..s
                })
            }
            Section::Transonic(t) => Section::Transonic(Transonic {
                low_speed: Subsonic { drag_min: t.low_speed.drag_min * roughness, ..t.low_speed },
                planform: plan,
                ..t
            }),
        }
    }

    /// The section at low speed.
    pub fn low_speed(&self) -> &Subsonic {
        match self {
            Section::Subsonic(s) => s,
            Section::Transonic(t) => &t.low_speed,
        }
    }

    pub fn steady_attachment(&self, alpha: f64, mach: f64, flap: &FlapEffect) -> f64 {
        match self {
            Section::Subsonic(s) => s.steady_attachment(alpha, flap),
            Section::Transonic(t) => t.stalling(mach).steady_attachment(alpha, flap),
        }
    }

    /// `reynolds` is the Reynolds number of the chord.
    pub fn coefficients(&self, alpha: f64, mach: f64, reynolds: f64, attached: f64, flap: &FlapEffect) -> Coefficients {
        let c = match self {
            Section::Subsonic(s) => s.coefficients(alpha, mach, attached, flap),
            Section::Transonic(t) => t.coefficients(alpha, mach, reynolds, attached, flap),
        };
        // They stay over the section's own chord. The added chord is taken as
        // even about the quarter chord.
        let chord = 1.0 + flap.area;
        Coefficients { lift: c.lift * chord, drag: c.drag * chord, moment: c.moment * chord * chord }
    }

    /// The Mach number above which the section's compressibility rule
    /// stops growing.
    pub fn critical_mach(&self) -> f64 {
        self.low_speed().critical_mach
    }

    /// The steepest its lift curve gets, 1/rad.
    pub fn steepest(&self) -> f64 {
        match self {
            Section::Subsonic(s) => s.lift_slope / (1.0 - s.critical_mach.powi(2)).sqrt(),
            Section::Transonic(t) => t.planform.strip_slope(t.low_speed.lift_slope, 1.0),
        }
    }

    /// Chords of travel over which separation follows the angle of attack.
    pub fn separation_lag(&self) -> f64 {
        self.low_speed().separation_lag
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

    /// A slat puts off the stall, and leaves the flow at usual angles alone.
    #[test]
    fn a_slat_delays_the_stall_and_changes_nothing_before_it() {
        let s = section();
        let flap = Flap { effectiveness: 0.0, saturation: 1.0, stall_shift: 0.0, drag: 0.0, stall_delay: 0.25, area: None, reversal: None };
        let (none, out) = (FlapEffect::default(), flap_effect(&Deflected { chord_fraction: 0.15, deflection: 1.0, flap }));
        let at = |alpha: f64, e: &FlapEffect| s.coefficients(alpha, 0.0, s.steady_attachment(alpha, e), e);
        let peak = |e: &FlapEffect| (0..600).map(|i| at(i as f64 * 0.001, e).lift).fold(0.0, f64::max);
        assert!(peak(&out) > peak(&none) + 0.5);
        for alpha in [0.0, 0.05, 0.1] {
            assert!((at(alpha, &out).lift - at(alpha, &none).lift).abs() < 0.05 && at(alpha, &out).drag < at(alpha, &none).drag + 1e-3, "{alpha}");
        }
    }

    #[test]
    fn a_flap_adds_lift_drag_and_nose_down_moment_and_stalls_earlier() {
        let s = section();
        let flap = Flap { effectiveness: 0.9, saturation: 0.7, stall_shift: 0.4, drag: 0.9, stall_delay: 0.0, area: None, reversal: None };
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

    fn thin(planform: Planform) -> Transonic {
        Transonic {
            low_speed: Subsonic { lift_slope: std::f64::consts::TAU, zero_lift_alpha: 0.0, critical_mach: 0.8, moment: 0.0, drag_min: 0.0, drag_rise: 0.0, ..section() },
            stall_mach: [[0.0, 1.0], [0.6, 1.0], [0.9, 0.7], [2.0, 0.7]],
            planform,
        }
    }

    /// An endless wing: Prandtl and Glauert below Mach 1, Ackeret above.
    #[test]
    fn a_wing_without_ends_follows_the_theories_of_two_dimensions() {
        let s = thin(Planform::default());
        let none = FlapEffect::default();
        let at = |mach: f64, flap: &FlapEffect| s.coefficients(0.02, mach, REYNOLDS, 1.0, flap);
        for (mach, slope) in [(0.0, 6.2832), (0.6, 7.854), (1.25, 5.3333), (1.5, 3.5777), (2.0, 2.3094)] {
            let c = at(mach, &none);
            assert!((c.lift / (slope * 0.02f64.sin()) - 1.0).abs() < 0.04, "Mach {mach}: {}", c.lift / 0.02);
            if mach > 1.0 {
                // The middle of the chord, and the force square to it.
                assert!((c.moment / c.lift + 0.25).abs() < 1e-3 && (c.drag / (c.lift * 0.02) - 1.0).abs() < 1e-3, "{c:?}");
            }
        }
        // A flap in supersonic flow: 4 E delta / beta, at its own middle.
        let flap = Flap { effectiveness: 1.0, saturation: 10.0, stall_shift: 0.0, drag: 0.0, stall_delay: 0.0, area: None, reversal: None };
        let down = flap_effect(&Deflected { chord_fraction: 0.25, deflection: 0.04, flap });
        let (with, without) = (at(1.5, &down), at(1.5, &none));
        let lift = with.lift - without.lift;
        assert!((lift / (3.5777 * 0.25 * 0.04) - 1.0).abs() < 0.04, "{lift}");
        assert!(((with.moment - without.moment) / lift + (0.875 - 0.25)).abs() < 0.01);
    }

    /// A wing of low aspect ratio has its
    /// steepest lift curve near Mach 1, without the endless wing's peak,
    /// and nothing jumps on the way through.
    #[test]
    fn a_short_wing_goes_smoothly_through_mach_1() {
        let s = thin(Planform { aspect: 3.75, effective_aspect: 3.75, leading_sweep: 0.55, middle_sweep: 0.27, downwash: 0.085 });
        let none = FlapEffect::default();
        let at = |mach: f64| s.coefficients(0.05, mach, REYNOLDS, s.stalling(mach).steady_attachment(0.05, &none), &none);
        let steps: Vec<(f64, Coefficients)> = (0..=1000).map(|i| (i as f64 * 0.002, at(i as f64 * 0.002))).collect();
        for w in steps.windows(2) {
            let ((mach, a), (_, b)) = (w[0], w[1]);
            assert!((a.lift - b.lift).abs() < 0.012 && (a.drag - b.drag).abs() < 0.001 && (a.moment - b.moment).abs() < 0.006, "a jump at Mach {mach}: {a:?} {b:?}");
        }
        let slope = |mach| s.planform.lift_slope(std::f64::consts::TAU, mach);
        let steepest = (0..=200).map(|i| i as f64 * 0.01).max_by(|a, b| slope(*a).total_cmp(&slope(*b))).unwrap();
        assert!((0.95..1.1).contains(&steepest) && slope(steepest) < 6.0, "{} at Mach {steepest}", slope(steepest));
        assert!(slope(1.6) < slope(0.6));
    }
}
