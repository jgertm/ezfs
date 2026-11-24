//! A piston engine turning a fixed-pitch propeller.
//!
//! **Propeller.** Blade-element theory: each blade is cut into stations
//! with a chord and a pitch angle, and each station is an aerofoil
//! section (`section`) in the flow it meets, which is its own motion
//! round the shaft, the air coming at the disc, and the velocity the
//! propeller itself induces. The induced velocity is uniform over the
//! disc and comes from Glauert's momentum equation for a disc in any
//! flow,
//!
//!     T = 2 rho A v sqrt(U_p^2 + (U_a + v)^2),
//!
//! with U_a and U_p the flow through and across the disc (Glauert,
//! "Airplane propellers", in Durand's "Aerodynamic Theory" vol. IV,
//! 1935). It is a state: it follows the thrust with the lag of the air
//! the disc has to set moving, an apparent mass of 8/(3 pi) rho A R
//! (Pitt and Peters, "Theoretical prediction of dynamic-inflow
//! derivatives", Vertica 5, 1981). Lift near the tips is reduced by
//! Prandtl's tip-loss factor.
//!
//! The blades are evaluated at four positions round the disc, so a disc
//! that meets the air at an angle has more thrust on the side where the
//! blade goes down into the flow (P-factor) and a force in its own
//! plane, without either being put in by hand. Thrust, torque and their
//! variation with airspeed and engine speed all come from the blade
//! geometry.
//!
//! Left out: the swirl the propeller induces in its own inflow (a few
//! percent of efficiency), radial variation of the induced velocity, and
//! compressibility at the tips beyond the section model's
//! Prandtl-Glauert factor, which at the 0.8 Mach of a 172's tips at full
//! speed is past what that factor is good for.
//!
//! **Slipstream.** Behind the disc the induced velocity grows from v at
//! the disc towards 2v, as v (1 + s / sqrt(s^2 + R^2)) at a distance s
//! (McCormick, "Aerodynamics of V/STOL Flight", 1967, the velocity on
//! the axis of a vortex tube). The stream also turns with the propeller:
//! the torque is the angular momentum given to the air each second.
//! `Slipstream` carries both to the surfaces behind.
//!
//! **Engine.** A naturally aspirated piston engine, as a mean-value
//! model. The power the gas does on the pistons is proportional to the
//! air the engine breathes: to manifold pressure, to engine speed, and
//! to a power of the air temperature. Friction and pumping take a torque
//! that grows with speed. So
//!
//!     Q = Q_i (b delta theta^-n  -  f (1 + w / w_rated) / 2  -  p delta (1 - b))
//!
//! with b the air breathed per revolution as a fraction of full
//! throttle's, delta and theta the ambient
//! pressure and temperature over sea-level standard, w the shaft speed
//! and f the friction fraction; half the friction torque is there at any
//! speed and half grows with it, which is how friction mean effective
//! pressure behaves (Heywood, "Internal Combustion Engine
//! Fundamentals", 1988, section 13.6). The last term is the work of
//! pumping the air in past the throttle, which the pistons do against
//! the difference between exhaust and manifold pressure: nothing at
//! full throttle, and p of the full-throttle torque with the manifold
//! at a vacuum. Q_i is such that the rated power comes out at rated
//! speed at sea level.
//!
//! The throttle is an opening that the engine draws its air through.
//! Wide open it does not restrict; nearly closed it passes a fixed flow
//! of air however fast the engine turns, so the air per revolution falls
//! as the speed rises:
//!
//!     1 / b = 1 + (w / w_rated) (1 - t) / (t + t0)
//!
//! for a throttle position t, with t0 the opening left when it is
//! closed. That is why a closed throttle holds a steady idle on the
//! ground, and why in a glide the propeller, turning faster, drives the
//! engine and is a brake. With
//! n = 1 and f = 0.117 that is the altitude law of Gagg and Farrar
//! ("Altitude performance of aircraft engines equipped with
//! gear-driven superchargers", SAE Transactions 29, 1934), which a test
//! checks. The mixture is not a control: power is at best-power mixture
//! everywhere, and fuel flow is that of a leaned engine in cruise, a
//! fixed amount of fuel per unit of work done on the pistons. The engine
//! can be starved (`Controls::cutoff`), after which the propeller turns
//! it; it cannot be stopped or started otherwise, and fuel burnt does
//! not lighten the aircraft.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::atmosphere::{Air, SEA_LEVEL_PRESSURE, SEA_LEVEL_TEMPERATURE};
use crate::section::{FlapEffect, Section};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Engine {
    /// Brake power at rated speed, full throttle, sea level standard, W.
    pub rated_power: f64,
    /// Rev/min.
    pub rated_rpm: f64,
    /// Friction and pumping power at rated speed, as a fraction of the
    /// power done on the pistons there. 0.10 to 0.18.
    pub friction: f64,
    /// Exponent of the fall of power with air temperature at a given
    /// pressure: 0.5 is the usual test-bed correction, 1 makes power
    /// follow density.
    pub temperature_exponent: f64,
    /// The opening left with the throttle closed, as a throttle
    /// position. Sets the idle speed. 0.02 to 0.08.
    pub closed_throttle: f64,
    /// Fuel per unit of work done on the pistons, leaned for cruise, kg/J.
    pub indicated_fuel: f64,
    /// Pumping torque with the manifold at a vacuum, as a fraction of the
    /// torque done on the pistons at full throttle: ambient pressure over
    /// the full-throttle indicated mean effective pressure, 1 bar over 10
    /// to 13 for unsupercharged aircraft engines.
    pub pumping: f64,
    /// Fraction of the dynamic pressure of the air coming at the intake
    /// (the flight speed and the propeller's wash) that is recovered as
    /// pressure ahead of the throttle. 0 for a flush or sheltered
    /// intake, towards 1 for a forward-facing scoop.
    pub ram_recovery: f64,
}

/// Shaft speed, rad/s, for rev/min.
pub fn rad_per_s(rpm: f64) -> f64 {
    rpm * std::f64::consts::TAU / 60.0
}

impl Engine {
    /// Torque done on the pistons per unit of breathing, N m.
    fn indicated_torque(&self) -> f64 {
        self.rated_power / (1.0 - self.friction) / rad_per_s(self.rated_rpm)
    }

    /// How much air the engine breathes per revolution, relative to full
    /// throttle at sea level. `ram` is the dynamic pressure at the
    /// intake, Pa.
    fn breathing(&self, throttle: f64, speed: f64, air: &Air, ram: f64) -> f64 {
        self.manifold(throttle, speed) * (air.pressure + self.ram_recovery * ram) / SEA_LEVEL_PRESSURE
            * (SEA_LEVEL_TEMPERATURE / air.temperature).powf(self.temperature_exponent)
    }

    /// Torque at the shaft, N m, at a shaft speed in rad/s. An engine
    /// that is not `firing` (no fuel, or no spark) does no work on its
    /// pistons and is left with its friction and pumping.
    pub fn torque(&self, throttle: f64, speed: f64, air: &Air, ram: f64, firing: bool) -> f64 {
        let breathing = if firing { self.breathing(throttle, speed, air, ram) } else { 0.0 };
        let pressure = air.pressure / SEA_LEVEL_PRESSURE;
        // The manifold's pressure over ambient is the breathing without
        // its density terms.
        let manifold = self.manifold(throttle, speed);
        self.indicated_torque()
            * (breathing
                - self.friction * 0.5 * (1.0 + speed / rad_per_s(self.rated_rpm))
                - self.pumping * pressure * (1.0 - manifold))
    }

    /// Manifold pressure over ambient.
    fn manifold(&self, throttle: f64, speed: f64) -> f64 {
        let t = throttle.clamp(0.0, 1.0);
        let relative = speed.max(0.0) / rad_per_s(self.rated_rpm);
        1.0 / (1.0 + relative * (1.0 - t) / (t + self.closed_throttle))
    }

    /// Fuel burnt by a firing engine, kg/s.
    pub fn fuel_flow(&self, throttle: f64, speed: f64, air: &Air, ram: f64) -> f64 {
        self.indicated_fuel * self.indicated_torque() * self.breathing(throttle, speed, air, ram) * speed.max(0.0)
    }
}

/// One station along a blade.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BladeStation {
    /// Distance from the shaft, m.
    pub radius: f64,
    /// Blade chord, m.
    pub chord: f64,
    /// Angle of the blade's chord to the plane of rotation, rad.
    pub pitch: f64,
}

/// A propeller as the aircraft file describes it. Positions and
/// directions in body axes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Propeller {
    /// Centre of the disc.
    pub hub: DVec3,
    /// Unit vector along the shaft, the way the thrust goes.
    pub axis: DVec3,
    /// Tip radius, m.
    pub radius: f64,
    pub blades: u32,
    /// +1 if it turns clockwise seen from behind, -1 otherwise.
    pub direction: f64,
    /// From root to tip. The blade is taken as straight segments between
    /// them.
    pub stations: Vec<BladeStation>,
    /// Name of the blade's aerofoil section.
    pub section: String,
    /// Added to every station's pitch, rad. Propeller pitch is quoted
    /// from the flat lower face of the blade, not from its chord line or
    /// its zero-lift line, so this is a few degrees.
    pub pitch_offset: f64,
    /// Multiplies every station's chord.
    pub chord_scale: f64,
    /// Moment of inertia of everything that turns with the shaft, kg m^2.
    pub inertia: f64,
    /// Fraction of the slipstream's rotation that reaches the surfaces
    /// behind; the rest is taken out by the fuselage and wing roots. 0 to 1.
    pub swirl: f64,
}

/// Blade elements per blade and positions round the disc.
const ELEMENTS: usize = 6;
const AZIMUTHS: usize = 4;

/// A blade element, ready to evaluate.
#[derive(Clone, Copy, Debug, Default)]
struct Element {
    radius: f64,
    chord: f64,
    pitch: f64,
    width: f64,
}

/// A propeller with its blade cut into elements.
#[derive(Clone, Debug)]
pub struct Rotor {
    pub hub: DVec3,
    pub axis: DVec3,
    pub radius: f64,
    pub blades: f64,
    pub direction: f64,
    pub inertia: f64,
    pub swirl: f64,
    section: Section,
    elements: [Element; ELEMENTS],
    /// Two unit vectors square to the shaft and to each other.
    across: [DVec3; 2],
}

/// What the propeller does to the aircraft, and what the engine feels.
#[derive(Clone, Copy, Debug, Default)]
pub struct RotorLoads {
    /// Force at the hub, body axes, N.
    pub force: DVec3,
    /// Moment about the hub, body axes, N m, the torque about the shaft
    /// included.
    pub moment: DVec3,
    /// Torque the air puts on the shaft against its rotation, N m.
    pub torque: f64,
    /// Force along the shaft, N.
    pub thrust: f64,
    /// Induced velocity the momentum equation asks for, m/s, and how fast
    /// the actual one approaches it, 1/s.
    pub induced_target: f64,
    pub induced_rate: f64,
}

impl Rotor {
    pub fn new(p: &Propeller, section: Section) -> Result<Rotor, String> {
        if p.stations.len() < 2 {
            return Err("propeller: needs at least two blade stations".into());
        }
        let at = |radius: f64| {
            let i = p.stations.windows(2).position(|w| radius <= w[1].radius).unwrap_or(p.stations.len() - 2);
            let (s0, s1) = (p.stations[i], p.stations[i + 1]);
            let t = (radius - s0.radius) / (s1.radius - s0.radius);
            (s0.chord + t * (s1.chord - s0.chord), s0.pitch + t * (s1.pitch - s0.pitch))
        };
        let root = p.stations[0].radius;
        let width = (p.radius - root) / ELEMENTS as f64;
        let mut elements = [Element::default(); ELEMENTS];
        for (i, e) in elements.iter_mut().enumerate() {
            let radius = root + (i as f64 + 0.5) * width;
            let (chord, pitch) = at(radius);
            *e = Element { radius, chord: chord * p.chord_scale, pitch: pitch + p.pitch_offset, width };
        }
        let axis = p.axis.normalize();
        let first = axis.any_orthonormal_vector();
        Ok(Rotor {
            hub: p.hub,
            axis,
            radius: p.radius,
            blades: p.blades as f64,
            direction: p.direction.signum(),
            inertia: p.inertia,
            swirl: p.swirl,
            section,
            elements,
            across: [first, axis.cross(first)],
        })
    }

    /// Dynamic pressure of the air passing through the disc, Pa: what an
    /// engine intake behind the propeller meets.
    pub fn ram(&self, air: &Air, flow: DVec3, induced: f64) -> f64 {
        let through = (-flow.dot(self.axis) + induced).max(0.0);
        0.5 * air.density * through * through
    }

    pub fn disc_area(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius
    }

    /// Loads for air moving at `flow` relative to the hub (body axes,
    /// m/s), a shaft speed (rad/s) and an induced velocity (m/s).
    pub fn loads(&self, air: &Air, flow: DVec3, speed: f64, induced: f64) -> RotorLoads {
        let through = -flow.dot(self.axis);
        let axial = through + induced;
        let mut force = DVec3::ZERO;
        let mut moment = DVec3::ZERO;
        for e in &self.elements {
            // Tip loss from the mean inflow angle at this radius.
            let x = e.radius / self.radius;
            let sin_phi = axial.abs() / axial.hypot(speed * e.radius).max(1e-9);
            let tip_loss = if sin_phi > 1e-6 {
                let f = 0.5 * self.blades * (1.0 - x) / (x * sin_phi);
                std::f64::consts::FRAC_2_PI * (-f).exp().min(1.0).acos()
            } else {
                1.0
            };
            for k in 0..AZIMUTHS {
                let (sin, cos) = (k as f64 * std::f64::consts::TAU / AZIMUTHS as f64).sin_cos();
                let radial = self.across[0] * cos + self.across[1] * sin;
                // The way the blade moves.
                let tangent = self.direction * self.axis.cross(radial);
                let headwind = speed * e.radius - flow.dot(tangent);
                let w2 = axial * axial + headwind * headwind;
                if w2 < 1e-6 {
                    continue;
                }
                let w = w2.sqrt();
                let alpha = e.pitch - axial.atan2(headwind);
                let none = FlapEffect::default();
                let attached = self.section.steady_attachment(alpha, &none);
                let c = self.section.coefficients(alpha, w / air.speed_of_sound, attached, &none);
                let lift_dir = (self.axis * headwind - tangent * axial) / w;
                let drag_dir = -(self.axis * axial + tangent * headwind) / w;
                let f = (lift_dir * (c.lift * tip_loss) + drag_dir * c.drag)
                    * (0.5 * air.density * w2 * e.chord * e.width);
                force += f;
                moment += (radial * e.radius).cross(f);
            }
        }
        let share = self.blades / AZIMUTHS as f64;
        let (force, moment) = (force * share, moment * share);
        let thrust = force.dot(self.axis);

        // Momentum: thrust = 2 rho A v |V|, V the flow at the disc.
        let across = flow + self.axis * through;
        let at_disc = across.length().hypot(axial).max(1.0);
        let mass_flow = 2.0 * air.density * self.disc_area() * at_disc;
        RotorLoads {
            force,
            moment,
            torque: -self.direction * moment.dot(self.axis),
            thrust,
            induced_target: thrust / mass_flow,
            // Apparent mass 8/(3 pi) rho A R.
            induced_rate: mass_flow / (8.0 / (3.0 * std::f64::consts::PI) * air.density * self.disc_area() * self.radius),
        }
    }
}

/// The propeller's wake as the surfaces behind it meet it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slipstream {
    /// Induced velocity at the disc, m/s.
    pub induced: f64,
    /// Speed at which the stream turns about the shaft, m/s, the same at
    /// every radius, in the propeller's direction of rotation.
    pub swirl: f64,
}

impl Slipstream {
    pub fn new(rotor: &Rotor, air: &Air, flow: DVec3, loads: &RotorLoads, induced: f64) -> Slipstream {
        // Torque = mass flow through the disc x swirl x radius, with the
        // swirl taken at two thirds of the tip radius.
        let through = (-flow.dot(rotor.axis) + induced).abs().max(5.0);
        let mass_flow = air.density * rotor.disc_area() * through;
        Slipstream {
            induced,
            swirl: rotor.swirl * loads.torque / (mass_flow * rotor.radius * 2.0 / 3.0),
        }
    }

    /// Velocity added to the air at a point a distance `behind` the disc
    /// and `off` the shaft (a vector square to it), body axes.
    pub fn velocity(&self, rotor: &Rotor, behind: f64, off: DVec3) -> DVec3 {
        let growth = 1.0 + behind / behind.hypot(rotor.radius);
        let round = rotor.direction * rotor.axis.cross(off).normalize_or_zero();
        -rotor.axis * (self.induced * growth) + round * self.swirl
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::air;
    use crate::section::Subsonic;

    fn engine() -> Engine {
        Engine {
            rated_power: 134_226.0,
            rated_rpm: 2700.0,
            friction: 0.117,
            temperature_exponent: 1.0,
            closed_throttle: 0.045,
            indicated_fuel: 7.0e-8,
            pumping: 0.08,
            ram_recovery: 0.0,
        }
    }

    #[test]
    fn rated_power_at_rated_speed_at_sea_level() {
        let e = engine();
        let w = rad_per_s(2700.0);
        assert!((e.torque(1.0, w, &air(0.0, 0.0), 0.0, true) * w - 134_226.0).abs() < 1e-6);
    }

    #[test]
    fn power_falls_with_altitude_as_gagg_and_farrar_found() {
        // P / P0 = (sigma - 0.117) / 0.883, sigma the density ratio.
        let e = engine();
        let w = rad_per_s(2700.0);
        for height in [0.0, 1500.0, 3000.0, 4500.0, 6000.0] {
            let a = air(height, 0.0);
            let sigma = a.density / crate::atmosphere::SEA_LEVEL_DENSITY;
            let expected = (sigma - 0.117) / 0.883;
            let got = e.torque(1.0, w, &a, 0.0, true) * w / 134_226.0;
            assert!((got - expected).abs() < 1e-9, "{height} m: {got} against {expected}");
        }
    }

    fn rotor() -> Rotor {
        // A 1.93 m propeller of 1.52 m pitch, like a light single's.
        let radius = 0.965;
        let stations = [0.2, 0.45, 0.75, 1.0]
            .iter()
            .zip([0.11, 0.15, 0.125, 0.06])
            .map(|(&x, c): (&f64, f64)| BladeStation {
                radius: x * radius,
                chord: c * radius,
                pitch: (1.524 / (std::f64::consts::TAU * x * radius)).atan(),
            })
            .collect();
        let blade = Section::Subsonic(Subsonic {
            lift_slope: 6.0,
            zero_lift_alpha: -0.05,
            stall_alpha: 0.24,
            negative_stall_alpha: -0.2,
            stall_sharpness: 30.0,
            separation_lag: 3.0,
            drag_min: 0.01,
            drag_min_lift: 0.3,
            drag_rise: 0.01,
            moment: -0.05,
            drag_broadside: 1.98,
            critical_mach: 0.75,
        });
        let p = Propeller {
            hub: DVec3::new(2.0, 0.0, 0.0),
            axis: DVec3::X,
            radius,
            blades: 2,
            direction: 1.0,
            stations,
            section: "blade".into(),
            pitch_offset: 0.0,
            chord_scale: 1.0,
            inertia: 2.0,
            swirl: 1.0,
        };
        Rotor::new(&p, blade).unwrap()
    }

    /// Thrust, torque and induced velocity once the inflow has settled.
    fn settled(r: &Rotor, flow: DVec3, speed: f64) -> (RotorLoads, f64) {
        let a = air(0.0, 0.0);
        let induced = (0..400).fold(0.0, |v, _| {
            let l = r.loads(&a, flow, speed, v);
            l.induced_target + (v - l.induced_target) * (-l.induced_rate * 0.004f64).exp()
        });
        (r.loads(&a, flow, speed, induced), induced)
    }

    #[test]
    fn a_light_single_propeller_behaves_like_one() {
        let r = rotor();
        // Static at 2300 rev/min: a few kilonewtons for most of 180 hp.
        let w = rad_per_s(2300.0);
        let (still, induced) = settled(&r, DVec3::ZERO, w);
        assert!((1500.0..3200.0).contains(&still.thrust), "static thrust {}", still.thrust);
        assert!((60e3..150e3).contains(&(still.torque * w)), "static power {}", still.torque * w);
        // Momentum theory holds at the settled inflow.
        let ideal = (still.thrust / (2.0 * 1.225 * r.disc_area())).sqrt();
        assert!((induced - ideal).abs() < 0.02 * ideal, "{induced} against {ideal}");

        // In cruise it is an efficient propeller.
        let (w, v) = (rad_per_s(2500.0), 58.0);
        let (cruise, _) = settled(&r, DVec3::new(-v, 0.0, 0.0), w);
        let efficiency = cruise.thrust * v / (cruise.torque * w);
        assert!((0.7..0.92).contains(&efficiency), "efficiency {efficiency}");
        assert!(cruise.thrust < still.thrust);
        // No side loads when the flow is along the shaft.
        assert!(cruise.force.y.abs() < 1e-6 && cruise.moment.z.abs() < 1e-6 && cruise.moment.y.abs() < 1e-6);

        // Fast enough, it windmills: drag, and the air drives the shaft.
        let (dive, _) = settled(&r, DVec3::new(-70.0, 0.0, 0.0), rad_per_s(1000.0));
        assert!(dive.thrust < 0.0 && dive.torque < 0.0, "{dive:?}");
    }

    #[test]
    fn at_an_angle_of_attack_the_thrust_moves_to_the_down_going_blade() {
        // Clockwise from behind, nose up: the right-hand blade goes down
        // into the flow and pulls harder, which yaws the nose left
        // (negative, about the body's z axis, down).
        let r = rotor();
        let alpha = 10f64.to_radians();
        let flow = -DVec3::new(alpha.cos(), 0.0, alpha.sin()) * 35.0;
        let (l, _) = settled(&r, flow, rad_per_s(2400.0));
        assert!(l.moment.z < -5.0, "yawing moment {}", l.moment.z);
        // And the disc is pushed up, the way the flow is turned.
        assert!(l.force.z < -5.0, "normal force {}", l.force.z);
    }
}
