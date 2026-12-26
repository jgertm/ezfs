//! From simulation state to what the renderer draws.
//!
//! Both work in ECEF. The simulation's body axes are FRD (forward, right,
//! down) from the centre of gravity; the model's, which the renderer
//! draws, are x right, y up, z back from the manufacturer's datum.

use glam::{DMat3, DQuat, DVec2, DVec3, Mat4, Vec3};
use model::{Articulation, Leg, Model};
use render::combat::Flyer;
use render::{Ground, Light, View};
use sim::geodesy::{self, meridian_radius, normal_radius};
use sim::{Aircraft, Controls, Earth, Part, State};

use crate::airport::Site;
use crate::flight::{Camera, Flight};

/// The aircraft as it is drawn: its model, and what is worked out once
/// from the model and the flight model together.
pub struct Visual {
    pub model: Model,
    /// The radius of each node that is a wheel, m.
    wheel_radius: Vec<Option<f32>>,
    /// The nodes that follow the flight model's gear springs. A leg's
    /// contact is an index into `Aircraft::contacts`.
    legs: Vec<Leg>,
    /// The aircraft's centre of gravity as loaded, in the model frame:
    /// the point the simulation's position is of.
    cg: Vec3,
    /// How far the model reaches from its reference centre of gravity,
    /// m (`model::reach`): the size the chase camera frames.
    reach: f64,
    /// Its rotors, as the renderer finds them (`model::rotors`): for
    /// saying where their blades are drawn.
    rotors: Vec<model::Rotor>,
    /// Where each node is as the model is drawn (`model::rest`).
    rest: Vec<Mat4>,
    /// The parts whose loss takes each node along (`breaking`).
    parts: Vec<Vec<Part>>,
}

/// A point in the body axes of an aircraft loaded with its centre of
/// gravity at `cg` (`Aircraft::cg`), in the model frame.
fn body_to_model(model: &Model, cg: DVec3, point: DVec3) -> Vec3 {
    let point = point + cg;
    model.aircraft.reference_cg + Vec3::new(point.y as f32, -point.z as f32, -point.x as f32)
}

impl Visual {
    pub fn new(model: Model, ac: &Aircraft) -> Visual {
        // A wheel turns about its axle, which is its node's origin, and
        // stands on the ground as the model is drawn.
        let placed = model::rest(&model);
        let wheel_radius = model
            .nodes
            .iter()
            .zip(&placed)
            .map(|(node, to_model)| {
                let rolls = node.articulation.as_ref().is_some_and(|a| a.control == "wheel");
                rolls.then(|| model.aircraft.height_above_ground(to_model.w_axis.truncate()))
            })
            .collect();
        Visual {
            legs: model::legs(&model, &Vec::from_iter(ac.contacts.iter().map(|k| body_to_model(&model, ac.cg, k.pos)))),
            cg: body_to_model(&model, ac.cg, DVec3::ZERO),
            reach: model::reach(&model, model.aircraft.reference_cg) as f64,
            rotors: model::rotors(&model),
            parts: crate::breaking::parts(&model),
            rest: model::rest(&model),
            model,
            wheel_radius,
        }
    }
}

/// Rotates the model's axes into the simulation's body axes.
fn model_to_body() -> DQuat {
    DQuat::from_mat3(&DMat3::from_cols(DVec3::Y, DVec3::NEG_Z, DVec3::NEG_X))
}

/// Where each node of the model is, from an aircraft's state and
/// controls, and how far its wheels have rolled, m,
/// and how deep each is in its spring (`sim::ground::contact_depths`).
///
/// These are the inputs of `assets/aircraft/README.md` that the
/// simulation has something to say about; a node driven by any other
/// stays as it was drawn. The simulation's signs for the three primary
/// surfaces are the model's (`sim/src/aero.rs`). Legs follow the flight
/// model's springs, whatever their inputs are called.
fn pose(visual: &Visual, ac: &Aircraft, state: &State, c: &Controls, rolled: f64, depths: &[f64]) -> Vec<Mat4> {
    // A leg's own node, or a part that moves with it: one that has the
    // same input and hangs from the same part, such as a torque link.
    let nodes = &visual.model.nodes;
    let leg = |node: usize, control: &str| {
        visual.legs.iter().find(|leg| leg.node == node).or_else(|| {
            visual.legs.iter().find(|leg| {
                nodes[leg.node].articulation.as_ref().is_some_and(|a| a.control == control)
                    && nodes[leg.node].parent.is_some_and(|parent| model::is_within(&visual.model, node, parent))
            })
        })
    };
    // The pedals turn the nose wheel through part of its travel only, and with a tiller farther
    // at a walking pace.
    let steering = c.yaw.clamp(-1.0, 1.0) * ac.contacts.iter().map(|k| sim::ground::steering(k, state.vel.length())).fold(0.0, f64::max);
    // The jet on a node's side of the aircraft.
    let jet = |node: usize| {
        let right = visual.rest[node].w_axis.x > 0.0;
        ac.jets.iter().position(|j| (j.nozzle.y > 0.0) == right).map(|i| (state.jets[i], ac.jets[i].engine.rpm()))
    };
    let armament = ac.description.fitted.map(|i| ac.description.armaments[i].id.as_str());
    let there = |node: usize| !visual.parts[node].iter().any(|&part| state.damage.gone(part));
    model::pose(&visual.model, armament, there, |node, a: &Articulation| {
        if let Some(leg) = leg(node, &a.control) {
            return leg.input(depths.get(leg.contact).copied().unwrap_or(0.0) as f32);
        }
        let value = match a.control.as_str() {
            // The elevator is where the flight model's hinge moments
            // have put it, as a fraction of its travel that way.
            "elevator" => {
                let angle = state.elevator;
                if angle > 0.0 { angle / a.max as f64 } else { -angle / a.min as f64 }
            }
            "flap" => state.flap,
            // The ailerons and rudder are where the trims and the pilot
            // have put them, as the flight model has them.
            "aileron" => state.aileron,
            "rudder" => state.rudder,
            // Nose-up trim holds the elevator up with the tab down.
            "elevator_trim" => c.trim.clamp(-1.0, 1.0),
            // Roll spoilers move with the ailerons.
            "spoiler" => state.aileron,
            "gear" => state.gear,
            // Doors that open while the gear moves, and are shut down and up.
            "gear_door" => (4.0 * state.gear.min(1.0 - state.gear)).clamp(0.0, 1.0),
            "airbrake" => state.airbrake,
            "slat" => ac.slats(state)[(visual.rest[node].w_axis.x > 0.0) as usize],
            "radiator_flap" => state.cooling,
            // What an aileron hangs from, where it goes down with the flaps.
            "aileron_droop" => state.flap,
            // Panels that rise with the airbrake's lever on both sides, and with the ailerons on one.
            "flight_spoiler" => {
                let lever = (state.airbrake / ac.description.airbrake_flight).min(1.0);
                a.sense as f64 * (lever + a.sense as f64 * state.aileron).clamp(0.0, 1.0)
            }
            "ground_spoiler" => {
                let flight = ac.description.airbrake_flight;
                ((state.airbrake - flight) / (1.0 - flight).max(1e-9)).clamp(0.0, 1.0)
            }
            "reverser" => jet(node).map_or(0.0, |(jet, _)| jet.reverse),
            // The state has no angle of the fan. It turns too fast for one to be seen.
            "fan" => jet(node).map_or(0.0, |(jet, rpm)| (state.time * jet.speed * rpm / 60.0).fract() * std::f64::consts::TAU),
            "nose_wheel_steering" if a.max > 0.0 => steering / a.max as f64,
            "propeller" => state.propeller_angle,
            // A helicopter's rotors, by their state, and what the pilot holds.
            "main_rotor" => state.rotors.angle[0],
            "tail_rotor" => state.rotors.angle[1],
            "disc_aft" => state.rotors.tilt.x / a.max as f64,
            "disc_right" => state.rotors.tilt.y * ac.helicopter.as_ref().map_or(1.0, |h| h.description.main.direction) / a.max as f64,
            "cyclic_aft" => -state.rotors.cyclic.x,
            "cyclic_right" => state.rotors.cyclic.y,
            "pedals" => state.rotors.pedal,
            "collective" => c.throttle,
            "wheel" => visual.wheel_radius[node].map_or(0.0, |radius| rolled / radius as f64),
            _ => 0.0,
        };
        value as f32
    })
}

/// The parts of the aircraft drawn that grow back (`combat::health`), each
/// by how much of it is there, from the end that holds it: its nodes are
/// drawn that much shorter, a wing's along the span, and a leg or a fin
/// up and down.
pub fn regrown(visual: &Visual, nodes: &mut [Mat4], grown: impl Fn(Part) -> f64) {
    for part in Part::ALL {
        let there = grown(part) as f32;
        if there >= 1.0 {
            continue;
        }
        let all = &visual.model.nodes;
        let own = all.iter().enumerate().fold(Vec::new(), |mut own: Vec<bool>, (n, node)| {
            own.push(node.parent.is_some_and(|p| own[p]) || visual.parts[n].contains(&part));
            own
        });
        let corners = (0..all.len()).filter(|&n| own[n]).flat_map(|n| model::triangles(&visual.model, n).flatten().map(move |p| (n, p)));
        let (low, high) = corners.map(|(n, p)| visual.rest[n].transform_point3(p)).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
        let off = (low + high) / 2.0 - visual.cg;
        let upright = matches!(part, Part::Fin | Part::Rudder | Part::CentreGear | Part::LeftGear | Part::RightGear);
        let axis = if upright { Vec3::Y } else { Vec3::X };
        // The end that is nearer to the middle of the aircraft.
        let held = if off.dot(axis) < 0.0 { high } else { low } * axis;
        let shorter = Mat4::from_translation(held) * Mat4::from_scale(Vec3::ONE - axis * (1.0 - there.max(0.01))) * Mat4::from_translation(-held);
        nodes.iter_mut().zip(&own).filter(|(_, own)| **own).for_each(|(node, _)| *node = shorter * *node);
    }
}

/// An aircraft of the same model that others fly, off the ground: how it is drawn, and its
/// propeller's hub, axis and radius, ECEF, m, where it has one.
pub fn another(visual: &Visual, ac: &Aircraft, state: &State, controls: &Controls) -> (Flyer, Option<(DVec3, DVec3, f32)>) {
    let nodes = pose(visual, ac, state, controls, 0.0, &[]);
    let axes = state.att * model_to_body();
    let pos = state.pos - axes * visual.cg.as_dvec3();
    let disc = visual.rotors.first().filter(|_| state.propeller_speed() > 10.0 && !state.damage.gone(Part::Propeller)).and_then(|rotor| {
        let node = nodes.get(rotor.node)?;
        let world = |p: Vec3| pos + axes * node.transform_point3(p).as_dvec3();
        let hub = world(rotor.axis * rotor.plane);
        Some((hub, world(rotor.axis * (rotor.plane + 1.0)) - hub, rotor.tip))
    });
    (Flyer { pos, rot: axes.as_quat(), nodes, enemy: true }, disc)
}

/// A piece of the aircraft that comes off whole.
#[derive(Clone, Debug)]
pub struct Piece {
    /// The part that takes the rest of it along.
    pub part: Part,
    /// As `View::aircraft_nodes`: all but its own shrunk to a point.
    nodes: Vec<Mat4>,
    /// The middle and half the size of the box about it, in the model's
    /// axes, m.
    middle: DVec3,
    pub half: DVec3,
}

/// What came off the aircraft between two states, the largest first.
pub fn broken_off(visual: &Visual, ac: &Aircraft, before: &State, after: &State, controls: &Controls) -> Vec<Piece> {
    let off: Vec<Part> = Part::ALL.into_iter().filter(|&p| after.damage.off(p) && !before.damage.off(p)).collect();
    if off.is_empty() {
        return Vec::new();
    }
    let placed = pose(visual, ac, before, controls, 0.0, &[]);
    let carried: Vec<Part> = off.iter().flat_map(|&p| ac.carried(p)).collect();
    let mut pieces: Vec<Piece> = off
        .iter()
        .filter(|p| !carried.contains(p))
        .filter_map(|&part| {
            let with = ac.carried(part);
            let nodes = &visual.model.nodes;
            // What hangs from a node of the piece goes with it.
            let own = nodes.iter().enumerate().fold(Vec::new(), |mut own: Vec<bool>, (n, node)| {
                own.push(node.parent.is_some_and(|p| own[p]) || visual.parts[n].iter().any(|p| *p == part || with.contains(p)));
                own
            });
            let corners = own.iter().enumerate().filter(|(_, own)| **own).flat_map(|(n, _)| model::triangles(&visual.model, n).flatten().map(move |p| (n, p)));
            let (low, high) = corners.map(|(n, p)| placed[n].transform_point3(p).as_dvec3()).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
            let nodes = placed.iter().zip(&own).map(|(&at, &own)| if own { at } else { Mat4::ZERO }).collect();
            (low.x < high.x).then(|| Piece { part, nodes, middle: (low + high) / 2.0, half: (high - low) / 2.0 })
        })
        .collect();
    pieces.sort_by(|a, b| b.half.length().total_cmp(&a.half.length()));
    pieces
}

impl Piece {
    /// Where its middle is on the aircraft, ECEF, and its model's axes.
    pub fn on(&self, visual: &Visual, state: &State) -> (DVec3, DQuat) {
        let axes = state.att * model_to_body();
        (state.pos + axes * (self.middle - visual.cg.as_dvec3()), axes)
    }

    /// It with its middle at a place, turned.
    pub fn drawn(&self, middle: DVec3, axes: DQuat) -> Flyer {
        Flyer { pos: middle - axes * self.middle, rot: axes.as_quat(), nodes: self.nodes.clone(), enemy: false }
    }
}

/// Camera orientation looking from `eye` at `target`. A camera looks down
/// its -z axis with +y up.
fn look_at(eye: DVec3, target: DVec3, up: DVec3) -> DQuat {
    let forward = (target - eye).normalize();
    let right = forward.cross(up);
    let right = if right.length_squared() < 1e-10 {
        // Exactly overhead: use a local horizontal axis instead of a zero cross product.
        forward.cross(geodesy::local(eye).frame * DVec3::X).normalize()
    } else { right.normalize() };
    DQuat::from_mat3(&DMat3::from_cols(right, right.cross(forward), -forward))
}

/// The chase camera's place, in reaches of the aircraft (`Visual::reach`):
/// how far behind the centre of gravity it is, how far above it, and how
/// far above the centre of gravity the point it looks at is. The same
/// for every aircraft: the framing the 172S has always had, 11 m behind,
/// 3.5 m above and aiming 0.5 m up, with its reach of 5.957 m.
const CHASE_BEHIND: f64 = 11.0 / 5.957;
const CHASE_ABOVE: f64 = 3.5 / 5.957;
const CHASE_AIM: f64 = 0.5 / 5.957;

/// How much of the picture an aircraft that is to fill it takes, across
/// or up, whichever it fills first.
const FILLED: f64 = 0.9;

/// Every corner of the model with its nodes at `nodes`, in the model frame.
fn corners<'a>(model: &'a Model, nodes: &'a [Mat4]) -> impl Iterator<Item = DVec3> + 'a {
    (0..model.nodes.len()).flat_map(move |node| model::triangles(model, node).flatten().map(move |p| nodes[node].transform_point3(p).as_dvec3()))
}

/// Where a camera that faces along its -z axis stands for `points`, in
/// its axes, to be in the middle of the picture and fill `FILLED` of it.
/// `tan` is that of half its field of view, across and up.
///
/// A point is inside the picture's right edge if x - ex <= t (ez - z),
/// so the edge holds t ez + ex >= x + t z of every point, and the left
/// one t ez - ex >= -x + t z: the two greatest say where the eye is.
fn filling(points: impl Iterator<Item = DVec3>, tan: DVec2) -> DVec3 {
    let t = tan * FILLED;
    let none = DVec2::splat(f64::NEG_INFINITY);
    let (most, least) = points.fold((none, none), |(most, least), p| (most.max(p.truncate() + t * p.z), least.max(-p.truncate() + t * p.z)));
    ((most - least) / 2.0).extend(((most + least) / (2.0 * t)).max_element())
}

/// The box about the aircraft in a picture of `size`: left, bottom,
/// right and top, from -1 to 1 across and up it.
pub fn bounds(visual: &Visual, view: &View, size: (u32, u32)) -> [f64; 4] {
    let tan = (view.fov_y as f64 / 2.0).tan() * DVec2::new(size.0 as f64 / size.1 as f64, 1.0);
    let (rot, axes) = (view.camera_rot.as_dquat().conjugate(), view.aircraft_rot.as_dquat());
    let (low, high) = corners(&visual.model, &view.aircraft_nodes)
        .map(|p| rot * (view.aircraft_pos + axes * p - view.camera_pos))
        .map(|p| p.truncate() / (-p.z * tan))
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
    [low.x, low.y, high.x, high.y]
}

/// A camera's place, ECEF, or the one over it that is just above the ground.
fn over_ground(earth: &Earth, eye: DVec3) -> DVec3 {
    let at = geodesy::from_ecef(eye);
    let floor = (earth.ground)(at.lat, at.lon) + 0.3;
    if at.height < floor { geodesy::to_ecef(geodesy::Geodetic { height: floor, ..at }) } else { eye }
}

/// Where the chase camera stands for an `orbit` about the aircraft, north,
/// east and down, that is `at` a place: nearer than that where something
/// is behind it, and higher where it would come nearer than the
/// aircraft's `reach`, and never within half of that.
fn before_walls(stands: &[std::sync::Arc<sim::solid::Solid>], aim: DVec3, reach: f64, orbit: DVec3, at: impl Fn(DVec3) -> DVec3) -> DVec3 {
    let far = orbit.length();
    let level = DVec3::new(orbit.x, orbit.y, 0.0).normalize_or_zero();
    let steep = (-orbit.z).atan2(orbit.truncate().length());
    let mut best = (f64::NEG_INFINITY, aim);
    // Steps to straight up; the last is short of it, for `look_at`.
    for n in 0..5 {
        let angle = steep + (89.0f64.to_radians() - steep).max(0.0) * n as f64 / 4.0;
        let eye = at(if n == 0 { orbit } else { (level * angle.cos() - DVec3::Z * angle.sin()) * far });
        let room = sim::sight::room(stands, aim, eye);
        let whole = aim.distance(eye);
        if room >= whole {
            return eye;
        }
        if room > best.0 {
            best = (room, aim + (eye - aim) * (room.max(0.5 * reach) / whole).min(1.0));
        }
        if room >= reach {
            break;
        }
    }
    best.1
}

/// The pilot's eye from the centre of gravity, in the model's axes, m.
pub fn pilot(visual: &Visual) -> DVec3 {
    (visual.model.aircraft.pilot_eye - visual.cg).as_dvec3()
}

/// How far a head that looks far round leans, in the model's axes, m.
pub fn lean(flight: &Flight) -> DVec3 {
    flight.look.lock.map_or(DVec3::ZERO, |head| head.lean())
}

/// Where the camera is and which way it faces, in ECEF, for a picture of
/// `size` of the aircraft with its nodes at `nodes`.
fn camera(visual: &Visual, ac: &Aircraft, earth: &Earth, flight: &Flight, nodes: &[Mat4], size: (u32, u32)) -> (DVec3, DQuat, f32) {
    let state = &flight.state;
    let model_axes = state.att * model_to_body();
    match flight.camera {
        // A camera's axes are the model's: it looks along the nose.
        // In a wreck that sinks it stays over the water.
        Camera::Cockpit => (
            over_ground(earth, state.pos + model_axes * (pilot(visual) + lean(flight))),
            // From where the pilot looks at rest.
            model_axes * session::look::Look { cockpit: session::look::Offset { pitch: flight.look.cockpit.pitch - visual.model.aircraft.pilot_gaze as f64, ..flight.look.cockpit }, ..flight.look }.from_cockpit(),
            70f32.to_radians(),
        ),
        Camera::Observer => {
            let shot = flight.observer.unwrap_or_else(|| session::observer::Observer::start(ac, earth, flight));
            shot.view(earth, state.pos)
        }
        Camera::Chase => {
            // Behind and above, level with the horizon, never underground.
            // Every distance is in the aircraft's reach, so that any
            // aircraft fills the picture as any other does.
            let local = geodesy::local(state.pos);
            let r = visual.reach;
            let (behind, above) = (CHASE_BEHIND * r, (CHASE_ABOVE - CHASE_AIM) * r);
            // A start's distance and lens (`look`), the framing kept.
            // One placed for a picture can look straight down.
            let (scale, fov, steepest) = match flight.look.chase_lens {
                Some((distance, fov)) => (distance / behind.hypot(above), fov as f32, 89.9f64),
                None => (1.0, 55f32.to_radians(), if flight.look.chase_fit.is_some() { 89.9 } else { 80.0 }),
            };
            let orbit = flight.look.chase.orbit(flight.chase_heading, behind * scale, above * scale, steepest.to_radians());
            let up = local.frame * DVec3::NEG_Z;
            let aim = state.pos + up * (CHASE_AIM * r);
            let at = |orbit: DVec3| {
                let behind = local.offset(orbit + DVec3::new(0.0, 0.0, -CHASE_AIM * r));
                let floor = (earth.ground)(behind.lat, behind.lon) + 0.5;
                geodesy::to_ecef(geodesy::Geodetic {
                    height: behind.height.max(floor),
                    ..behind
                })
            };
            let eye = before_walls(earth.stands, aim, r, orbit, at);
            let rotation = look_at(eye, aim, up);
            // One that the aircraft fills the picture of keeps the
            // direction, and stands where it does.
            match flight.look.chase_fit {
                Some(fov) => {
                    let tan = (fov / 2.0).tan() * DVec2::new(size.0 as f64 / size.1 as f64, 1.0);
                    let seen = rotation.conjugate() * model_axes;
                    let place = filling(corners(&visual.model, nodes).map(|p| seen * (p - visual.cg.as_dvec3())), tan);
                    (state.pos + rotation * place, rotation, fov as f32)
                }
                None => (eye, rotation, fov),
            }
        }
    }
}

/// The luminance of the moonless night sky far from any town, cd/m²:
/// 22.0 visual magnitudes per square arcsecond at the zenith (Krisciunas
/// and Schaefer, PASP 103, 1033, 1991, from Garstang), converted by their
/// equation 1, L = 1.0848e5 * 10^(-0.4 V) cd/m². It is airglow and stars
/// too faint to be drawn, and is taken as the same everywhere, and grey.
const NIGHT_SKY: f64 = 1.0848e5 * 1.584_893_2e-9;

/// The sun, the moon and the stars as the renderer takes them, seen from
/// `camera` (ECEF) at `utc`, for a sun of `sun_illuminance` (lx at one
/// astronomical unit, outside the air).
pub struct Heavens {
    pub sun: Light,
    pub moon: Light,
    pub moon_disc: f32,
    pub night: Vec3,
    pub celestial: glam::Mat3,
}

pub fn heavens(utc: f64, camera: DVec3, sun_illuminance: Vec3, weather: &sim::atmosphere::Weather) -> Heavens {
    let sky = sky::sky(utc, camera);
    let local = geodesy::local(camera);
    let up = local.frame * DVec3::NEG_Z;
    // Refraction lifts both by the air at the camera.
    let air = weather.air(local.geodetic.height.max(-500.0));
    let lift = |dir: DVec3| {
        let elevation = dir.dot(up).clamp(-1.0, 1.0).asin();
        let level = dir - up * dir.dot(up);
        if level.length() < 1e-9 {
            return dir;
        }
        let raised = elevation + sky::refraction(elevation, air.pressure, air.temperature);
        level.normalize() * raised.cos() + up * raised.sin()
    };
    let sun_radius = sky::angular_radius(sky::SUN_RADIUS, sky.sun_distance);
    let moon_radius = sky::angular_radius(sky::MOON_RADIUS, sky.moon_distance);
    let uncovered = sky::sun_uncovered(sky.sun, sky.moon, sun_radius, moon_radius);
    let au = sky::sun::AU / sky.sun_distance;
    let sun_light = sun_illuminance * (au * au * uncovered) as f32;
    // Moonlight is sunlight, reflected: its colour is the sun's.
    let luminance = sun_illuminance.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let moon_light = sun_illuminance / luminance * sky::moon_illuminance(sky.moon_phase_angle, sky.moon_distance) as f32;
    let disc = moon_radius * moon_radius * std::f64::consts::FRAC_PI_2 * sky::lommel_seeliger(sky.moon_phase_angle);
    Heavens {
        sun: Light {
            direction: lift(sky.sun).as_vec3(),
            radius: sun_radius as f32,
            illuminance: sun_light,
        },
        moon: Light {
            direction: lift(sky.moon).as_vec3(),
            radius: moon_radius as f32,
            illuminance: moon_light,
        },
        moon_disc: (1.0 / disc.max(1e-12)) as f32,
        night: Vec3::splat(NIGHT_SKY as f32),
        celestial: sky.celestial_to_ecef.as_mat3(),
    }
}

/// How far each node of the model turns in an exposure of `exposure` s
/// ending now (`View::aircraft_sweep`): a propeller or a rotor as fast as
/// the simulation has it turning; nothing else is drawn blurred.
fn sweep(visual: &Visual, ac: &Aircraft, flight: &Flight, exposure: f64) -> Vec<f32> {
    visual
        .model
        .nodes
        .iter()
        .map(|node| match &node.articulation {
            Some(a) if a.kind == model::Kind::Spin => {
                let speed = match a.control.as_str() {
                    "propeller" => flight.state.propeller_speed(),
                    "main_rotor" => flight.state.rotors.speed,
                    "tail_rotor" => flight.state.rotors.speed * ac.helicopter.as_ref().map_or(0.0, |h| h.description.tail.gear),
                    _ => 0.0,
                };
                (speed * exposure) as f32
            }
            _ => 0.0,
        })
        .collect()
}

/// How far the blades of each node that is a rotor rise out of its plane
/// (`View::aircraft_cone`): a helicopter's main rotor's do.
fn cone(visual: &Visual, state: &State) -> Vec<f32> {
    let is_main = |node: &model::Node| node.articulation.as_ref().is_some_and(|a| a.control == "main_rotor");
    visual.model.nodes.iter().map(|node| if is_main(node) { state.rotors.coning.tan() as f32 } else { 0.0 }).collect()
}

/// The exposure of a usual photograph of a helicopter in flight, s: its
/// main rotor shows as a clear disc with the blades' streaks in it.
const PHOTOGRAPH: f64 = 1.0 / 125.0;

/// How dense the even disc under the main rotor's streaks is
/// (`View::aircraft_afterimage`): as dense at each radius as a blade's streak in
/// a photograph, all round, once the blades pass faster than the eye
/// follows. A propeller's blades pass more often than frames are drawn, and
/// blur into a disc without it.
fn afterimage(visual: &Visual, state: &State) -> Vec<f32> {
    let gain = |blades: u32| {
        let passes = blades as f64 * state.rotors.speed / std::f64::consts::TAU;
        let t = ((passes - 6.0) / 6.0).clamp(0.0, 1.0);
        if t > 0.0 { t * t * (3.0 - 2.0 * t) / (passes * PHOTOGRAPH) } else { 0.0 }
    };
    let is_main = |node: usize| visual.model.nodes[node].articulation.as_ref().is_some_and(|a| a.control == "main_rotor");
    let mut out = vec![0.0; visual.model.nodes.len()];
    visual.rotors.iter().filter(|r| is_main(r.node)).for_each(|r| out[r.node] = gain(r.blades) as f32);
    out
}

/// Where the first rotor's blades are in the picture, for a test to
/// look there: the middle of each blade at three quarters of its tip's
/// radius as it is at the middle of the exposure, and the middle of each
/// gap between two, in pixels of a picture `size` across from its top
/// left; with its speed, rev/min, and how far it turns in the exposure,
/// degrees. None for an aircraft without one.
pub fn blade_marks(visual: &Visual, view: &View, speed: f64, size: (u32, u32)) -> Option<serde_json::Value> {
    let rotor = visual.rotors.first()?;
    let node = view.aircraft_nodes.get(rotor.node)?;
    let sweep = view.aircraft_sweep.get(rotor.node).copied().unwrap_or(0.0);
    let r = 0.75 * rotor.tip;
    let at = ((r - rotor.root) / (rotor.tip - rotor.root) * model::BANDS as f32).floor() as usize;
    let band = rotor.bands[at.min(model::BANDS - 1)];
    let second = rotor.axis.cross(rotor.first);
    let tan = (view.fov_y / 2.0).tan();
    let aspect = size.0 as f32 / size.1 as f32;
    let pixel = |angle: f32| {
        let local = rotor.axis * (rotor.plane + band.offset) + (rotor.first * angle.cos() + second * angle.sin()) * r;
        let world = view.aircraft_pos + (view.aircraft_rot * node.transform_point3(local)).as_dvec3();
        let seen = view.camera_rot.conjugate() * (world - view.camera_pos).as_vec3();
        let ndc = (seen.x / (-seen.z * tan * aspect), seen.y / (-seen.z * tan));
        let round = |v: f32| (v * 10.0).round() / 10.0;
        [round((ndc.0 + 1.0) / 2.0 * size.0 as f32), round((1.0 - ndc.1) / 2.0 * size.1 as f32)]
    };
    let spacing = std::f32::consts::TAU / rotor.blades as f32;
    let middle = band.centre - sweep / 2.0;
    Some(serde_json::json!({
        "rpm": (speed * 60.0 / std::f64::consts::TAU * 10.0).round() / 10.0,
        "sweep": (sweep.to_degrees() * 100.0).round() / 100.0,
        "blades": (0..rotor.blades).map(|k| pixel(middle + k as f32 * spacing)).collect::<Vec<_>>(),
        "gaps": (0..rotor.blades).map(|k| pixel(middle + (k as f32 + 0.5) * spacing)).collect::<Vec<_>>(),
    }))
}

pub fn view(visual: &Visual, ac: &Aircraft, earth: &Earth, site: &Site, flight: &Flight, sun_illuminance: Vec3, exposure: f64, size: (u32, u32)) -> View {
    let aircraft_nodes = pose(visual, ac, &flight.state, &flight.controls, flight.rolled, &sim::ground::contact_depths(ac, earth, &flight.state));
    let (camera_pos, camera_rot, fov_y) = camera(visual, ac, earth, flight, &aircraft_nodes, size);
    // The simulation's position is the centre of gravity; the model's
    // origin is wherever the model and the loading say that is from.
    let model_axes = flight.state.att * model_to_body();
    let model_origin = flight.state.pos - model_axes * visual.cg.as_dvec3();
    let local = geodesy::local(camera_pos);
    let g = local.geodetic;
    let up = local.frame * DVec3::NEG_Z;

    // Ground patterns are laid out in the tangent plane at the airport.
    let pattern_east = site.frame * DVec3::Y;
    let pattern_north = site.frame * DVec3::X;
    let from_site = camera_pos - site.centre;

    let heavens = heavens(flight.utc, camera_pos, sun_illuminance, &earth.weather);
    // The aircraft's own lights, as its switches have them.
    let mut lamps = Vec::new();
    let mut spots = Vec::new();
    // Those on a part that has broken off went with it.
    let damage = &flight.state.damage;
    let on = |l: &&model::Light| damage.is_whole() || !damage.off(ac.part_at(model_to_body() * (l.position - visual.cg).as_dvec3()));
    crate::lights::aircraft(visual.model.aircraft.lights.iter().filter(on), flight.lights, model_origin, model_axes, camera_pos, flight.utc, &mut lamps, &mut spots);
    View {
        camera_pos,
        camera_rot: camera_rot.as_quat(),
        fov_y,
        aircraft_pos: model_origin,
        aircraft_rot: model_axes.as_quat(),
        aircraft_nodes,
        aircraft_sweep: sweep(visual, ac, flight, exposure),
        aircraft_cone: cone(visual, &flight.state),
        aircraft_afterimage: afterimage(visual, &flight.state),
        // The page says otherwise when asked to: `hide-aircraft`.
        aircraft_drawn: true,
        from_cockpit: matches!(flight.camera, Camera::Cockpit),
        sun: heavens.sun,
        moon: heavens.moon,
        moon_disc: heavens.moon_disc,
        night: heavens.night,
        wind: earth.weather.wind.truncate(),
        utc: flight.utc,
        celestial: heavens.celestial,
        // Set by the page, from the light meter: exposure.rs.
        ev100: 0.0,
        pale: flight.wreck.map_or(0.0, |wreck| wreck.pale() as f32),
        ground: Ground {
            up: up.as_vec3(),
            height: g.height - (earth.ground)(g.lat, g.lon),
            // Above mean sea level, EGM2008's: the sky's sea level.
            altitude: earth.altitude(g.lat, g.lon, g.height),
            // The sphere that best fits the ellipsoid here.
            radius: (meridian_radius(g.lat) * normal_radius(g.lat)).sqrt(),
            east: pattern_east.as_vec3(),
            north: pattern_north.as_vec3(),
            camera: DVec2::new(from_site.dot(pattern_east), from_site.dot(pattern_north)),
        },
        terrain: Vec::new(),
        ground_sunlit: 0.0,
        // Chosen by the page: landmarks.rs.
        landmarks: Vec::new(),
        casters: Vec::new(),
        cascaded: Default::default(),
        // Set by the page, from the weather: lib.rs.
        clouds: None,
        aircraft_cloud_light: 1.0,
        clouds_back_to_back: false,
        clouds_still: false,
        fight: None,
        rain: None,
        bridges: Vec::new(),
        bridge_casters: Vec::new(),
        bridge_cascaded: Default::default(),
        pavement: Vec::new(),
        // The world's are added by the page: lights.rs.
        lamps,
        spots,
        // The mean of the street lights' white and the land's other lamps.
        city_light: crate::roads::city_light(),
    }
}
