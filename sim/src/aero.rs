//! Aerodynamic and propulsive loads, built up from the aircraft's
//! geometry.
//!
//! **Strips.** Every lifting surface is cut into spanwise strips. A
//! strip meets its own local flow: the aircraft's motion and rotation at
//! that strip, the velocity induced there by the circulation of every
//! strip (`vortex`), the propeller's slipstream if it is in it, and the
//! flow the fuselage pushes aside. From the flow's angle and speed the
//! section model (`section`) gives lift, drag and moment, which act at
//! the strip's quarter chord. Roll and pitch damping, dihedral effect,
//! adverse yaw, the downwash at the tail and which part of the wing
//! stalls first are all consequences; nothing here is a stability
//! derivative.
//!
//! **Circulation.** A strip's circulation G = V c cl / 2 is what induces
//! velocity elsewhere. The induced velocities in turn change every
//! strip's cl, so the circulations are the solution of a coupled system
//! (the lifting-line equation). It is not solved within a step: the
//! circulations are part of the simulation's state and relax towards
//! what the sections ask for over a few chords of travel, which is both
//! a stable iteration and roughly how long lift really takes to build
//! (`Aero::circulation_lag`). Strips well behind others (the tail behind
//! the wing) feel a delayed copy of the circulation ahead, with the time
//! the wake takes to reach them.
//!
//! The wake is rigid: trailing vortices leave along the body's x axis
//! whatever the angle of attack, so the wing's wake does not move
//! relative to the tail as the aircraft pitches.
//!
//! **Ground effect.** Near the ground every horseshoe has a mirror image
//! below it, which cancels the flow through the ground. The images'
//! upwash at the wing is the ground effect: less induced drag, more
//! lift, and less downwash at the tail. The ground is taken as a level
//! plane at the height of the terrain under the centre of gravity.
//!
//! **Bodies.** A fuselage, a wheel or a strut is a point with a drag
//! area along each body axis. Along x the force is rho/2 |U| CdA U_x;
//! across, rho/2 |U_c| CdA U_c with U_c the flow across the body alone,
//! which is the cross-flow drag of a body at an angle (Hoerner,
//! "Fluid-Dynamic Drag", 1965, chapter 3): next to nothing at small
//! angles, a bluff body's drag broadside on. A fuselage adds Munk's
//! unstable moment, which is what a slender body has at small angles.
//!
//! In a sideslip the fuselage pushes the sideways flow over and under
//! itself, as a circular cylinder would, and a wing above or below its
//! centre line meets that as an upwash on one side and a downwash on
//! the other: the dihedral effect of a high wing, and the opposite of a
//! low one. Strips of surfaces that ask for it (`beside_body`) feel it.
//! The upwash a fuselage causes at an angle of attack is left out on
//! purpose: the strips run through the fuselage and carry lift there,
//! which stands for the lift that upwash puts on the exposed wing (the
//! lift of a wing and body together is close to that of the whole wing
//! alone).
//!
//! **Controls.** The pilot's inputs are forces, and the surfaces go
//! where those forces and the air's hinge moments balance: `controls`
//! has the whole account. The hinge moments are taken here, strip by
//! strip, from the flow each strip meets.

use geodesy::Local;
use glam::{DMat3, DVec3};

use crate::aircraft::{Aircraft, INPUTS, Input, Inputs, MAX_STRIPS, Strip};
use crate::atmosphere::{Air, SEA_LEVEL_DENSITY, SEA_LEVEL_PRESSURE};
use crate::controls::{Axis, Balance};
use crate::damage::{Damage, Part};
use crate::earth::Earth;
use crate::helicopter::{Meets, Turning};
use crate::jet::{Jet, MAX_JETS, Output, RESERVE};
use crate::propulsion::{RotorLoads, Slipstream};
use crate::section::{Deflected, FlapEffect, flap_effect};
use crate::state::{Controls, State};
use crate::vortex::{image, induced};

pub use crate::atmosphere::density;

/// The air as the aircraft sees it.
#[derive(Clone, Copy, Debug)]
pub struct AirData {
    pub air: Air,
    /// Velocity relative to the air, body frame, m/s.
    pub v_body: DVec3,
    /// True airspeed, m/s.
    pub tas: f64,
    /// Angle of attack, rad.
    pub alpha: f64,
    /// Sideslip angle, rad.
    pub beta: f64,
    pub density: f64,
    /// Dynamic pressure, Pa.
    pub qbar: f64,
    pub mach: f64,
    /// How the air's own velocity differs from place to place, body axes,
    /// 1/s: a gust that is not the same over the whole aircraft.
    pub gradient: DMat3,
}

impl AirData {
    /// The flow past a point `p` of an aircraft that turns at `omega`,
    /// body axes, m/s.
    pub fn flow(&self, omega: DVec3, p: DVec3) -> DVec3 {
        self.gradient * p - (self.v_body + omega.cross(p))
    }
}

/// The air the aircraft in state `s` meets, at `local` (its position)
/// over `earth`: the air there, and the aircraft's velocity through it.
pub fn air_at(ac: &Aircraft, earth: &Earth, s: &State, local: &Local) -> AirData {
    let g = local.geodetic;
    let air = earth.weather.air(earth.altitude(g.lat, g.lon, g.height));
    let gust = crate::wind::at(earth, &s.around, s.time, local, ac.wing_span);
    let body = DMat3::from_quat(s.att);
    AirData { gradient: body.transpose() * gust.gradient * body, ..air_data(s, air, gust.velocity) }
}

/// The aircraft in state `s` in `air` that moves at `wind` (ECEF, m/s).
pub fn air_data(s: &State, air: Air, wind: DVec3) -> AirData {
    let v_body = s.att.conjugate() * (s.vel - wind);
    let tas = v_body.length();
    let (alpha, beta) = if tas > 0.1 {
        (v_body.z.atan2(v_body.x), (v_body.y / tas).clamp(-1.0, 1.0).asin())
    } else {
        (0.0, 0.0)
    };
    AirData {
        air,
        v_body,
        tas,
        alpha,
        beta,
        density: air.density,
        qbar: 0.5 * air.density * tas * tas,
        mach: tas / air.speed_of_sound,
        gradient: DMat3::ZERO,
    }
}

/// Equivalent airspeed, m/s: what an ideal airspeed indicator shows.
pub fn equivalent_airspeed(a: &AirData) -> f64 {
    a.tas * (a.density / SEA_LEVEL_DENSITY).sqrt()
}

/// The pitot pressure over the static one, at a Mach number.
fn pitot(m: f64) -> f64 {
    (1.0 + 0.2 * m * m).powf(3.5) * crate::jet::shock_recovery(m)
}

/// What a pitot tube reads above the static pressure, Pa.
pub fn impact_pressure(a: &AirData) -> f64 {
    a.air.pressure * (pitot(a.mach) - 1.0)
}

/// Calibrated airspeed, m/s: what an airspeed indicator without errors
/// shows. It turns the pressure in the pitot tube, less the static
/// pressure, into the speed that gives it at sea level on a standard day,
/// behind a normal shock above the speed of sound (Rayleigh's pitot
/// formula; NACA Report 1135, equations 44 and 100). The same as
/// `equivalent_airspeed` at low speed or low altitude.
pub fn calibrated_airspeed(a: &AirData) -> f64 {
    let impact = impact_pressure(a) / SEA_LEVEL_PRESSURE + 1.0;
    let sea = crate::atmosphere::air(0.0, 0.0).speed_of_sound;
    let subsonic = (5.0 * (impact.powf(2.0 / 7.0) - 1.0)).max(0.0).sqrt();
    if subsonic <= 1.0 {
        return sea * subsonic;
    }
    // Above Mach 1 there is no closed form: Newton's method.
    let mach = (0..6).fold(subsonic, |m, _| {
        let h = 1e-6;
        m - (pitot(m) - impact) * h / (pitot(m + h) - pitot(m))
    });
    sea * mach
}

/// Force and moment about the centre of gravity, body frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Loads {
    pub force: DVec3,
    pub moment: DVec3,
}

impl Loads {
    fn at(point: DVec3, force: DVec3) -> Loads {
        Loads { force, moment: point.cross(force) }
    }
}

impl std::ops::Add for Loads {
    type Output = Loads;
    fn add(self, o: Loads) -> Loads {
        Loads { force: self.force + o.force, moment: self.moment + o.moment }
    }
}

/// The ground as the aerodynamics see it: a plane.
#[derive(Clone, Copy, Debug)]
pub struct GroundPlane {
    /// Unit vector out of the ground, body axes.
    pub up: DVec3,
    /// Height of the centre of gravity above it, m.
    pub height: f64,
}

/// Everything one evaluation of the aircraft gives: the loads now, and
/// where the aerodynamic states are heading.
#[derive(Clone, Copy, Debug)]
pub struct Evaluation {
    /// Aerodynamic and propeller loads on the whole aircraft. The
    /// propeller's moment includes its torque; `dynamics` exchanges that
    /// for the engine's.
    pub loads: Loads,
    pub rotor: RotorLoads,
    /// A helicopter's rotors, in `loads` too.
    pub rotors: Option<Turning>,
    /// Torque of the engine on the shaft, N m.
    pub engine_torque: f64,
    /// What a turboprop's gas generator power heads for, W, and how
    /// fast, 1/s.
    pub core_target: f64,
    pub core_rate: f64,
    /// The jets, in the order of the aircraft's, and their loads together
    /// (part of `loads`).
    pub jets: [JetRun; MAX_JETS],
    pub jet_loads: Loads,
    /// What each engine burns, kg/s: the propeller's, or the jets.
    pub fuel_flow: [f64; MAX_JETS],
    /// Where the surfaces are.
    pub inputs: Inputs,
    /// Deflection of the pitch surface, rad, positive trailing edge down.
    pub elevator: f64,
    /// The force the pilot applies about each axis, N: pulling, rolling
    /// right, yawing right.
    pub stick: DVec3,
    /// Where the elevator, ailerons and rudder would float with no force
    /// on them, as inputs (`Inputs`' elevator, aileron, rudder).
    pub floats: [f64; 3],
    /// What each strip's circulation and attached fraction tend to, and
    /// how fast, 1/s.
    pub circulation: [f64; MAX_STRIPS],
    pub attached: [f64; MAX_STRIPS],
    pub circulation_rate: [f64; MAX_STRIPS],
    pub attached_rate: [f64; MAX_STRIPS],
    /// Rate at which the delayed circulations follow the present ones, 1/s.
    pub wake_rate: f64,
    /// Area-weighted attached fraction of the main wing.
    pub wing_attached: f64,
    /// Where the air moves the slats of the left and the right wing to
    /// (`aircraft::FreeSlats`).
    pub slats: [f64; 2],
    /// Where the flaps behind the radiators go, and the share of their way
    /// that they go in a second.
    pub cooling: f64,
    pub cooling_rate: f64,
}

/// A jet at an instant: what it does, what its state heads for and how
/// fast, 1/s (the spool, the afterburner and the reverser), and where that ends with the
/// lever held.
#[derive(Clone, Copy, Debug, Default)]
pub struct JetRun {
    pub output: Output,
    pub target: Jet,
    pub rate: [f64; 3],
    pub steady: Jet,
}

/// The jets' loads: each exhaust's thrust at its nozzle, and the momentum
/// of the air each takes in at its intake, along the flow there.
pub fn jets(ac: &Aircraft, a: &AirData, s: &State, c: &Controls) -> ([JetRun; MAX_JETS], Loads) {
    let mut runs = [JetRun::default(); MAX_JETS];
    let mut loads = Loads::default();
    let supplied = crate::fuel::supplied(ac, s);
    let lever = if c.reverse > 0.0 { -c.reverse } else { c.throttle };
    // A jet that is stopped for good turns in the wind without fuel.
    let fires = |i: usize| supplied && !c.cutoff && !c.shut[i] && s.damage.left(Part::engine(i)) > 0.0;
    let failed = (0..ac.jets.len()).any(|i| !fires(i));
    let lever = if failed && lever >= 1.0 { RESERVE } else { lever };
    for (i, j) in ac.jets.iter().enumerate() {
        let (left, firing) = (s.damage.left(Part::engine(i)), fires(i));
        let output = j.engine.output(&a.air, a.mach, &s.jets[i], firing);
        let output = if left == 1.0 || left <= 0.0 { output } else { Output { gross: output.gross * left, airflow: output.airflow * left, bypass_flow: output.bypass_flow * left, ..output } };
        let (target, rate) = j.engine.target(&a.air, a.mach, &s.jets[i], lever, firing);
        runs[i] = JetRun { output, target, rate, steady: j.engine.steady(&a.air, a.mach, lever, firing) };
        let taken = a.flow(s.omega, j.intake) * output.airflow;
        loads = loads + Loads::at(j.nozzle, j.axis * output.gross) + Loads::at(j.intake, taken);
    }
    (runs, loads)
}

/// Where the ground effect begins and is fully felt, in wing spans of
/// height. Above the first the images are left out.
const GROUND_EFFECT_SPANS: (f64, f64) = (2.0, 1.5);

/// The dynamic pressure, Pa, whose hinge stiffness centres a control
/// with no air on it (`hinge_balance`).
const STILL_PRESSURE: f64 = 1.0;

/// Flow speeds below this, m/s, carry no loads worth computing.
const STILL: f64 = 0.05;

/// The drag coefficient that holes and torn skin add to a strip when
/// nearly all of its lift is gone: an estimate, a tenth of a plate's
/// broadside on.
const TORN: f64 = 0.2;
/// The share of its lift that the bent wing of a wreck has lost: an
/// estimate.
const BENT: f64 = 0.95;

/// Seconds in which an engine that is stopped for good, or that has lost
/// its propeller, stops its shaft: an estimate.
const SEIZE_TIME: f64 = 0.5;

/// The flap effects of a strip's controls together, with the slats of the
/// left and the right wing at `slats`.
fn flaps(ac: &Aircraft, strip: &Strip, inputs: &Inputs, slats: [f64; 2], qbar: f64, damage: &Damage) -> FlapEffect {
    let mut own = *inputs;
    own[Input::Slat as usize] = slats[side(strip)];
    let droop = ac.aileron_droop(inputs[Input::Flap as usize]);
    strip.controls.iter().flatten().fold(FlapEffect::default(), |sum, c| {
        let flap = ac.flaps[c.input as usize];
        let deflection = c.deflection(&own) + if c.input == Input::Aileron { droop } else { 0.0 };
        let stiff = flap_effect(&Deflected { chord_fraction: c.chord_fraction, deflection, flap });
        let left = flap.reversal.map_or(1.0, |q| 1.0 - qbar / q);
        let e = FlapEffect {
            zero_lift_shift: stiff.zero_lift_shift * left,
            supersonic_shift: stiff.supersonic_shift * left,
            // A slat is what the nose's suction moves, not a part of it.
            nose: if c.input == Input::Slat { 0.0 } else { stiff.nose },
            ..stiff
        };
        // What the strip itself has lost is in its loads.
        let part = Part::control(c, strip);
        sum + e * (c.span_fraction * if part == strip.part { 1.0 } else { damage.left(part) })
    })
}

/// One strip in one flow: its force (at its quarter chord) and moment,
/// the circulation that goes with its lift, and the steady attached
/// fraction for its angle of attack.
fn strip_loads(strip: &Strip, air: &Air, flow: DVec3, attached: f64, flap: &FlapEffect) -> (DVec3, DVec3, f64, f64) {
    let along = flow.dot(strip.chord_dir);
    let through = flow.dot(strip.normal);
    let v2 = along * along + through * through;
    if v2 < STILL * STILL {
        return (DVec3::ZERO, DVec3::ZERO, 0.0, 1.0);
    }
    let (v, alpha) = (v2.sqrt(), through.atan2(along));
    let steady = strip.section.steady_attachment(alpha, v / air.speed_of_sound, flap);
    // Separated flow, which presses on a stubby surface along its span as
    // along its chord.
    let spanwise = flow.dot(strip.pitch_axis);
    let more = strip.stubby * (1.0 - attached.clamp(0.0, 1.0)) * spanwise * spanwise;
    let (along, v2, v, alpha) = if more > 1e-4 * v2 {
        let along = (along * along + more).sqrt().copysign(along);
        (along, v2 + more, (v2 + more).sqrt(), through.atan2(along))
    } else {
        (along, v2, v, alpha)
    };
    let reynolds = air.density * v * strip.chord / air.viscosity;
    let c = strip.section.coefficients(alpha, v / air.speed_of_sound, reynolds, attached, flap);
    let q = 0.5 * air.density * v2 * strip.area;
    let lift_dir = (strip.normal * along - strip.chord_dir * through) / v;
    let drag_dir = (strip.chord_dir * along + strip.normal * through) / v;
    (
        (lift_dir * c.lift + drag_dir * c.drag) * q,
        strip.pitch_axis * (c.moment * q * strip.chord),
        0.5 * v * strip.chord * c.lift,
        steady,
    )
}

/// The velocity a body adds at a point beside it by pushing the
/// sideways flow aside: a circular cylinder of the body's local radius
/// in the sideways part of the flow.
fn beside_body(flow: DVec3, at: DVec3, centre: DVec3, radius: f64) -> DVec3 {
    let across = DVec3::new(0.0, flow.y, 0.0);
    let r = DVec3::new(0.0, at.y - centre.y, at.z - centre.z);
    let r2 = r.length_squared().max(radius * radius);
    (across * r2 - r * (2.0 * across.dot(r))) * (radius * radius / (r2 * r2))
}

/// The loads with the controls where the forces on them balance.
pub fn evaluate(ac: &Aircraft, a: &AirData, s: &State, c: &Controls, ground: Option<GroundPlane>) -> Evaluation {
    evaluate_after(ac, a, s, c, ground, f64::INFINITY)
}

/// The loads with the controls as far toward the balance of their forces
/// as they travel in `dt` seconds from where `s` has them.
pub fn evaluate_after(ac: &Aircraft, a: &AirData, s: &State, c: &Controls, ground: Option<GroundPlane>, dt: f64) -> Evaluation {
    let n = ac.strips.len();
    let air = &a.air;
    let wake = ac.helicopter.as_ref().map(|h| h.wake(a, s.omega, &s.rotors, s.damage.left(Part::MainRotor)));
    let flow_at = |p: DVec3| match &wake {
        Some(wake) => a.flow(s.omega, p) + wake.at(p),
        None => a.flow(s.omega, p),
    };

    // The propeller and its slipstream.
    let hub_flow = flow_at(ac.rotor.hub);
    let rotor = ac.rotor.loads(air, hub_flow, s.engine_speed, s.induced, s.blade_pitch).scaled(s.damage.left(Part::Propeller));
    let slipstream = Slipstream::new(&ac.rotor, air, hub_flow, &rotor, s.induced);
    let ram = ac.rotor.ram(air, hub_flow, s.induced);
    // Weight on the wheels: a contact at or below the ground plane.
    let on_ground = ground.is_some_and(|g| ac.contacts.iter().any(|k| -k.pos.dot(g.up) >= g.height && !s.damage.gone(k.part())));
    let drive = crate::propulsion::Drive { on_ground, ..drive(ac, a, s, c, ram) };
    let shaft = s.damage.shaft(s.time);
    let rotors = ac.helicopter.as_ref().map(|h| {
        // An engine that is stopped for good holds its shaft.
        let seized = -h.description.transmission.inertia * s.engine_speed / SEIZE_TIME;
        let engine = |opening: f64| match ac.engine {
            Some(e) if shaft > 0.0 => e.torque(&crate::propulsion::Drive { throttle: opening, ..drive }) * shaft,
            _ => seized,
        };
        let left = [s.damage.left(Part::MainRotor), s.damage.left(Part::TailRotor)];
        h.evaluate(&s.rotors, &Meets { air: a, omega: s.omega, ground, engine_speed: s.engine_speed, engine: &engine, left }, c, dt)
    });
    let engine_torque = if let Some(t) = rotors {
        t.engine_torque
    } else if ac.engine.is_some() && shaft <= 0.0 {
        // What brings the shaft to rest and holds it there.
        rotor.torque - ac.rotor.inertia * s.engine_speed / SEIZE_TIME
    } else {
        ac.engine.map_or(0.0, |e| e.torque(&drive)) * shaft
    };
    let (core_target, core_rate) = ac.engine.map_or((0.0, 1.0), |e| e.core_target(&drive));
    let jet = ac.rotor.axis * (ac.engine.map_or(0.0, |e| e.jet_thrust(&drive)) * shaft);
    let (jets, jet_loads) = jets(ac, a, s, c);

    let mut fuel_flow = jets.map(|j| j.output.fuel_flow);
    if let Some(e) = ac.engine.filter(|_| shaft > 0.0) {
        fuel_flow[0] += e.fuel_flow(&drive);
    }

    // The flow at each strip, outside and inside the slipstream.
    let mut flows = [DVec3::ZERO; MAX_STRIPS];
    let mut washed = [DVec3::ZERO; MAX_STRIPS];
    // The part of each strip inside the slipstream.
    let mut inside = [0.0; MAX_STRIPS];
    let reach = crate::aircraft::SLIPSTREAM_RADIUS * ac.rotor.radius;
    for (i, strip) in ac.strips.iter().enumerate() {
        let mut free = flow_at(strip.at);
        if strip.behind_wing_upright {
            // The sideslip a fin meets: the free stream's, less the
            // sidewash and loss of dynamic pressure behind the wing and
            // body (`Aircraft::sidewash`).
            free.y += (ac.sidewash - 1.0) * -a.v_body.y;
        }
        let row = i * n;
        let mut flow = free;
        for j in 0..n {
            flow += ac.influence[row + j] * s.circulation[j] + ac.influence_delayed[row + j] * s.wake[j];
        }
        if let Some((centre, radius)) = strip.beside {
            flow += beside_body(free, strip.at, centre, radius);
        }
        flows[i] = flow;
        if ac.rotor.present() && strip.behind_disc > 0.0 {
            let off = slipstream.carried(&ac.rotor, strip.behind_disc, hub_flow, flow, reach);
            inside[i] = crate::aircraft::fraction_inside(strip.horseshoe.a, strip.horseshoe.b, ac.rotor.hub + off, ac.rotor.axis, reach);
            if inside[i] > 0.0 {
                let share = if strip.behind_wing_upright { ac.rotor.fin_swirl } else { crate::propulsion::WING_SWIRL };
                let stream = Slipstream { swirl: slipstream.swirl * share, ..slipstream };
                washed[i] = flow + stream.velocity(&ac.rotor, strip.behind_disc, strip.off_shaft - off);
            }
        }
    }

    // Mirror images in the ground. The images trail level with the
    // ground, downstream.
    if let Some(g) = ground {
        let (begins, full) = (GROUND_EFFECT_SPANS.0 * ac.wing_span, GROUND_EFFECT_SPANS.1 * ac.wing_span);
        if g.height < begins && a.tas > 1.0 {
            let fade = ((begins - g.height) / (begins - full)).min(1.0);
            let wind = -a.v_body / a.tas;
            let level = (wind - g.up * wind.dot(g.up)).try_normalize().unwrap_or(DVec3::NEG_X);
            for &(start, end) in &ac.image_groups {
                // One horseshoe for the group, with the mean of its
                // circulations by span.
                let (first, last) = (&ac.strips[start].horseshoe, &ac.strips[end - 1].horseshoe);
                let (mut sum, mut span) = (0.0, 0.0);
                for j in start..end {
                    let width = (ac.strips[j].horseshoe.b - ac.strips[j].horseshoe.a).length();
                    sum += width * s.circulation[j];
                    span += width;
                }
                let strength = fade * sum / span;
                if strength == 0.0 {
                    continue;
                }
                let group = crate::vortex::Horseshoe { a: first.a, b: last.b, downstream: level, core: first.core };
                let mirrored = image(&group, g.up, g.height);
                for (i, strip) in ac.strips.iter().enumerate() {
                    let v = induced(&mirrored, strip.at, false) * strength;
                    flows[i] += v;
                    washed[i] += v;
                }
            }
        }
    }

    // Where the pilot's forces and the air's hinge moments put the
    // surfaces.
    let mut inputs: Inputs = [0.0; INPUTS];
    inputs[Input::Flap as usize] = s.flap.clamp(0.0, 1.0);
    inputs[Input::ElevatorTrim as usize] = c.trim.clamp(-1.0, 1.0);
    let trims = lateral_trims(ac, a, s, c, engine_torque, on_ground);
    let mut stick = DVec3::ZERO;
    let mut floats = [0.0; 3];
    let (up_stop, down_stop) = ac.pitch_travel;
    let before = [s.elevator / if s.elevator > 0.0 { down_stop } else { -up_stop }, s.aileron, s.rudder];
    // A helicopter's controls move its rotors.
    let axes = if rotors.is_some() { &[][..] } else { &[Axis::Pitch, Axis::Roll, Axis::Yaw] };
    // The part of the wing that has stalled with the nose up: a push is the
    // way out of that, and into the other.
    let (stalled, wing) = ac.strips.iter().enumerate().filter(|(_, strip)| strip.main).fold((0.0, 0.0), |(stalled, wing), (i, strip)| {
        let up = flows[i].dot(strip.normal) > 0.0;
        (stalled + if up { strip.area * (1.0 - s.attached[i]) } else { 0.0 }, wing + strip.area)
    });
    let stalled = if wing > 0.0 { (stalled / wing).clamp(0.0, 1.0) } else { 0.0 };
    for (k, &axis) in axes.iter().enumerate() {
        let input = surface_input(axis);
        let channel = ac.controls.channel(axis);
        let mut balance = hinge_balance(ac, a, &flows, &washed, &inside, &inputs, axis, trims[k]);
        if let crate::controls::Drive::Powered(d) = channel.drive {
            balance.flap = d.flap * inputs[Input::Flap as usize];
            balance.bobweight = d.bobweight * (s.load_factor + s.pitching * d.bobweight_arm / crate::atmosphere::G0 - 1.0);
        }
        let asked = [c.pitch, c.roll, c.yaw][k].clamp(-1.0, 1.0);
        let strength = ac.controls.strength(axis);
        // The pilot gives the most to push the stick and a pedal as the wing
        // stalls, and pulls no harder.
        let strength = match axis {
            Axis::Pitch if asked >= 0.0 => strength,
            _ => strength + (ac.controls.strength_in_a_spin(axis) - strength) * stalled,
        };
        let position = |force: f64| channel.stopped(channel.position(&balance, force), s.gear);
        let free = position(0.0);
        let force = if c.by_position {
            // Position requests start at the free elevator position or the trim position for the other axes.
            let from = if axis == Axis::Pitch { free } else { balance.neutral };
            let p = if asked > 0.0 { from + asked * (1.0 - from) } else { from + asked * (1.0 + from) };
            let force = if asked.abs() >= 1.0 { asked * strength } else { channel.force_at(&balance, p) };
            force.clamp(-strength, strength)
        } else {
            asked * strength
        };
        floats[k] = input_sense(axis) * free;
        stick[k] = force;
        let sense = input_sense(axis);
        inputs[input as usize] = sense * channel.travelled(sense * before[k], position(force), dt);
    }
    let aileron = inputs[Input::Aileron as usize];
    inputs[Input::Spoiler as usize] = aileron;
    // The first part of the airbrake's travel is the flight's.
    let flight = ac.description.airbrake_flight;
    inputs[Input::FlightSpoiler as usize] = (s.airbrake / flight).min(1.0);
    inputs[Input::GroundSpoiler as usize] = ((s.airbrake - flight) / (1.0 - flight).max(1e-9)).clamp(0.0, 1.0);
    let u = inputs[Input::Elevator as usize];
    let elevator = if u > 0.0 { u * down_stop } else { -u * up_stop };

    // The strips.
    let mut e = Evaluation {
        loads: Loads::default(),
        rotor,
        rotors,
        engine_torque,
        core_target,
        core_rate,
        jets,
        jet_loads,
        fuel_flow,
        inputs,
        elevator,
        stick,
        floats,
        circulation: [0.0; MAX_STRIPS],
        attached: [1.0; MAX_STRIPS],
        circulation_rate: [0.0; MAX_STRIPS],
        attached_rate: [0.0; MAX_STRIPS],
        wake_rate: a.tas / ac.wake_length.max(1e-3),
        wing_attached: 1.0,
        slats: s.slats,
        cooling: s.cooling,
        cooling_rate: 0.0,
    };
    let (mut wing_area, mut wing_attached) = (0.0, 0.0);
    // The angle at the nose, over the length of each slat.
    let mut noses = [glam::DVec2::ZERO; 2];
    let slats = ac.slats(s);
    for (i, strip) in ac.strips.iter().enumerate() {
        let flap = flaps(ac, strip, &inputs, slats, a.qbar, &s.damage);
        let f = inside[i];
        let (mut force, mut moment, mut circulation, mut steady) =
            strip_loads(strip, air, flows[i], s.attached[i], &flap);
        let mut speed = flows[i].length();
        if f > 0.0 {
            let w = strip_loads(strip, air, washed[i], s.attached[i], &flap);
            force = force * (1.0 - f) + w.0 * f;
            moment = moment * (1.0 - f) + w.1 * f;
            circulation = circulation * (1.0 - f) + w.2 * f;
            steady = steady * (1.0 - f) + w.3 * f;
            speed = speed * (1.0 - f) + washed[i].length() * f;
        }
        let bent = if s.crashed && strip.main { BENT } else { 0.0 };
        let worn = s.damage.worn(strip.part).max(bent);
        if worn > 0.0 {
            let torn = TORN * worn * s.damage.there(strip.part);
            force = force * (1.0 - worn) + flows[i] * (0.5 * a.density * flows[i].length() * strip.area * torn);
            moment *= 1.0 - worn;
            circulation *= 1.0 - worn;
        }
        e.loads = e.loads + Loads { force, moment: strip.at.cross(force) + moment };
        if ac.description.free_slats.is_some() && strip.controls.iter().flatten().any(|c| c.input == Input::Slat) {
            let flow = flows[i] * (1.0 - f) + washed[i] * f;
            let alpha = flow.dot(strip.normal).atan2(flow.dot(strip.chord_dir));
            noses[side(strip)] += glam::DVec2::new(alpha + flap.nose, 1.0) * strip.area;
        }
        e.circulation[i] = circulation;
        e.attached[i] = steady;
        e.circulation_rate[i] = speed / (ac.aero.circulation_lag * strip.chord);
        e.attached_rate[i] = speed / (strip.section.separation_lag() * strip.chord);
        if strip.main {
            wing_area += strip.area;
            wing_attached += strip.area * s.attached[i];
        }
    }
    if wing_area > 0.0 {
        e.wing_attached = wing_attached / wing_area;
    }

    if let Some(free) = ac.description.free_slats.filter(|free| a.qbar > free.least_pressure) {
        e.slats = std::array::from_fn(|k| if noses[k].y > 0.0 { free.target(noses[k].x / noses[k].y) } else { 0.0 });
    }

    // The bodies.
    for (((body, &(wash, behind, off)), legs), pieces) in ac.bodies.iter().zip(&ac.body_wash).zip(&ac.body_legs).zip(&ac.body_pieces) {
        let mut flow = flow_at(body.at);
        if wash > 0.0 {
            // The shaft runs through the fuselage: the slipstream turns one
            // way above it and the other way below, and does not push the
            // body as a whole to one side.
            let stream = crate::propulsion::Slipstream { swirl: 0.0, ..slipstream };
            let away = slipstream.carried(&ac.rotor, behind, hub_flow, flow, reach).length();
            let half = (body.areas.x / std::f64::consts::PI).sqrt();
            // The part of the body that the stream still meets.
            let still = ((reach + half - away) / (2.0 * half)).clamp(0.0, 1.0);
            flow += stream.velocity(&ac.rotor, behind, off) * still;
        }
        // Along the body the drag goes with the whole speed; across it,
        // with the cross flow alone, so a body at a small angle has
        // almost no cross force and one broadside on has a bluff body's.
        let out = if body.retracts { 1.0 - s.gear } else { 1.0 } * if body.airbrake { s.airbrake } else { 1.0 };
        if let Some(c) = body.cooling {
            let rated = ac.engine.map_or(f64::INFINITY, |e| e.rated_power());
            e.cooling = c.opening(engine_torque * s.engine_speed / rated, a.qbar);
            e.cooling_rate = 1.0 / c.time;
        }
        let out = out * standing(&s.damage, legs) * body.cooling.map_or(1.0, |c| 1.0 + c.drag * s.cooling);
        let friction = body.wave.map_or(1.0, |w| {
            crate::section::friction(a.mach, air.density * flow.length() * w.length / air.viscosity)
        });
        let drag = flow * body.areas * body.drag * DVec3::X * (flow.length() * friction)
            * (0.5 * air.density * ac.aero.parasite_scale * out)
            + flow * (0.5 * air.density * flow.length() * body.wave.map_or(0.0, |w| w.area(a.mach)));
        e.loads = e.loads + Loads::at(body.at, drag);
        // Each piece meets its own cross flow, so the body resists a turn.
        // The wing's strips run through the fuselage. As their flow
        // separates, from half on (estimated), they have the drag of its area
        // there from above too.
        for &(at, share, wing) in pieces {
            let across = flow_at(at) * DVec3::new(0.0, 1.0, 1.0);
            let counts = DVec3::new(0.0, 1.0, wing.map_or(1.0, |i| (2.0 * s.attached[i]).clamp(0.0, 1.0)));
            let drag = across * counts * body.areas * body.drag * (0.5 * air.density * across.length() * ac.aero.parasite_scale * out * share);
            e.loads = e.loads + Loads::at(at, drag);
        }
        if body.volume > 0.0 {
            // The body moves through the air at -flow.
            e.loads.moment += flow.cross(DVec3::X) * (flow.x * body.munk_factor * air.density * body.volume);
        }
        if let Some(side) = body.side_force {
            let force = DVec3::Y * (0.5 * air.density * flow.x.abs() * flow.y * side.area);
            e.loads = e.loads + Loads::at(side.at, force);
        }
    }

    if let Some(t) = rotors {
        e.loads = e.loads + t.loads;
    }
    e.loads = e.loads + Loads { force: rotor.force + jet, moment: ac.rotor.hub.cross(rotor.force + jet) + rotor.moment } + jet_loads;
    e
}

/// The share of a body's drag that is still there: that of the gear legs
/// it is, and all of any other body.
fn standing(damage: &Damage, legs: &[Part]) -> f64 {
    if legs.is_empty() { 1.0 } else { legs.iter().filter(|&&leg| !damage.gone(leg)).count() as f64 / legs.len() as f64 }
}

/// What the engine meets: the controls, the shaft and the air.
pub fn drive<'a>(ac: &Aircraft, a: &'a AirData, s: &State, c: &Controls, ram: f64) -> crate::propulsion::Drive<'a> {
    crate::propulsion::Drive {
        throttle: ac.helicopter.as_ref().map_or(c.throttle, |h| h.opening(s.rotors.grip, c.throttle)),
        speed: s.engine_speed,
        air: &a.air,
        ram,
        firing: !c.cutoff && crate::fuel::supplied(ac, s),
        mach: a.mach,
        equivalent_airspeed: equivalent_airspeed(a),
        core: s.core,
        on_ground: false,
    }
}

/// 0 for a strip on the left, 1 on the right.
fn side(strip: &Strip) -> usize {
    (strip.at.y > 0.0) as usize
}

/// The input that moves each axis's surfaces.
fn surface_input(axis: Axis) -> Input {
    match axis {
        Axis::Pitch => Input::Elevator,
        Axis::Roll => Input::Aileron,
        Axis::Yaw => Input::Rudder,
    }
}

/// The surface input per unit of the control's position: pulling puts
/// the elevator trailing edge up (its input negative), a right pedal the
/// rudder trailing edge right (its input negative too).
fn input_sense(axis: Axis) -> f64 {
    match axis {
        Axis::Pitch | Axis::Yaw => -1.0,
        Axis::Roll => 1.0,
    }
}

/// Where the trims set the neutral of each axis, as inputs (elevator
/// trailing edge down, aileron roll right, rudder trailing edge left, -1
/// to 1 of their travel). An elevator's tab is its own term: its trim has
/// a neutral here only in a powered control.
pub fn lateral_trims(ac: &Aircraft, a: &AirData, s: &State, c: &Controls, engine_torque: f64, on_ground: bool) -> [f64; 3] {
    let t = &ac.lateral_trim;
    let free = |trimmer: Option<crate::aircraft::Trimmer>, trim: f64, travel: f64| {
        trimmer.map_or(0.0, |k| {
            let (trim, damping) = match k.damper {
                Some(_) if c.damper_off => (0.0, 0.0),
                Some(d) => (trim, -d.gain(impact_pressure(a)) * (s.omega.z - s.yaw_lasting)),
                None => (trim, 0.0),
            };
            k.surface(trim, engine_torque, a.qbar, on_ground, damping) / travel
        })
        .clamp(-1.0, 1.0)
    };
    let pitch = match ac.controls.pitch.drive {
        crate::controls::Drive::Powered(d) => {
            let trim = c.trim.clamp(-1.0, 1.0);
            if trim > 0.0 { trim * d.trim[1] } else { -trim * d.trim[0] }
        }
        _ => 0.0,
    };
    // Nose up is trailing edge up, and nose right trailing edge right:
    // the inputs' negatives.
    [-pitch, free(t.aileron, c.roll_trim, ac.aileron_travel), -free(t.rudder, c.yaw_trim, ac.rudder_travel)]
}

/// The air's hinge moments on an axis's surfaces as the control's
/// generalised force (`controls::Balance`), strip by strip in the flow
/// each meets: `flows` outside the slipstream, `washed` inside it.
/// `trim` is the input the trimmer sets the surface's neutral to.
fn hinge_balance(
    ac: &Aircraft,
    a: &AirData,
    flows: &[DVec3; MAX_STRIPS],
    washed: &[DVec3; MAX_STRIPS],
    inside: &[f64; MAX_STRIPS],
    inputs: &Inputs,
    axis: Axis,
    trim: f64,
) -> Balance {
    let input = surface_input(axis);
    let sense = input_sense(axis);
    let channel = ac.controls.channel(axis);
    let h = channel.hinge;
    let travel = if channel.one_gearing { channel.travel } else { [1.0; 2] };
    let at = |u: f64| {
        let mut i = *inputs;
        i[input as usize] = u;
        i
    };
    let (low, high, neutral) = (at(-sense), at(sense), at(trim));
    let mut balance = Balance { neutral: sense * trim, ..Balance::default() };
    let mut weights = 0.0;
    let mut stiffness = [0.0; 2];
    for (i, strip) in ac.strips.iter().enumerate() {
        let Some(surface) = strip.controls.iter().flatten().find(|k| k.input == input) else { continue };
        let f = inside[i];
        let flow = flows[i] * (1.0 - f) + washed[i] * f;
        let v2 = flows[i].length_squared() * (1.0 - f) + washed[i].length_squared() * f;
        let alpha = if v2 > STILL * STILL { flow.dot(strip.normal).atan2(flow.dot(strip.chord_dir)) } else { 0.0 };
        let m = a.mach.min(strip.section.critical_mach());
        let compressibility = 1.0 / (1.0 - m * m).sqrt();
        let chord = surface.chord_fraction * strip.chord;
        let area = strip.area * surface.span_fraction * surface.chord_fraction;
        let k = 0.5 * a.density * v2 * area * chord * compressibility;
        let tab = strip
            .controls
            .iter()
            .flatten()
            .find(|t| t.input == Input::ElevatorTrim && axis == Axis::Pitch)
            .map_or(0.0, |t| t.deflection(inputs));
        let rest = h.alpha * alpha + h.tab * tab - h.delta * surface.deflection(&neutral);
        let d = [-surface.deflection(&low), surface.deflection(&high)];
        balance.add(k, d, travel, h.delta, rest, area);
        weights += area;
        for s in 0..2 {
            stiffness[s] += area * chord * h.delta * d[s] * d[s];
        }
    }
    if weights > 0.0 {
        balance.reach = balance.reach.map(|r| r / weights);
    }
    // With no air on it a surface would go wherever the least force
    // took it. It rests at its neutral instead, held there as by its
    // hinge stiffness in a pascal of dynamic pressure: the friction and
    // the circuit's own centring that are not modelled. In flight it is
    // a part in several hundred thousand.
    for s in 0..2 {
        balance.b[s] += STILL_PRESSURE * stiffness[s];
        balance.a[s] -= STILL_PRESSURE * stiffness[s] * balance.neutral;
    }
    balance
}
