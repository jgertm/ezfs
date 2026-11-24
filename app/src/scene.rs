//! From simulation state to what the renderer draws.
//!
//! Both work in ECEF. The simulation's body axes are FRD (forward, right,
//! down) from the centre of gravity; the model's, which the renderer
//! draws, are x right, y up, z back from the manufacturer's datum.

use glam::{DMat3, DQuat, DVec2, DVec3, Mat4, Vec3};
use model::{Articulation, Leg, Model};
use render::{Ground, Runway, View};
use sim::geodesy::{self, meridian_radius, normal_radius};
use sim::{Aircraft, Earth};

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
}

/// A point in the simulation's body axes, in the model frame.
fn body_to_model(model: &Model, point: DVec3) -> Vec3 {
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
                rolls.then(|| to_model.w_axis.y - model.aircraft.ground_y)
            })
            .collect();
        Visual {
            legs: model::legs(&model, &Vec::from_iter(ac.contacts.iter().map(|k| body_to_model(&model, k.pos)))),
            model,
            wheel_radius,
        }
    }
}

/// Rotates the model's axes into the simulation's body axes.
fn model_to_body() -> DQuat {
    DQuat::from_mat3(&DMat3::from_cols(DVec3::Y, DVec3::NEG_Z, DVec3::NEG_X))
}

/// Where each node of the model is, from the state of the flight.
///
/// These are the inputs of `assets/aircraft/README.md` that the
/// simulation has something to say about; a node driven by any other
/// stays as it was drawn. The simulation's signs for the three primary
/// surfaces are the model's (`sim/src/aero.rs`). Legs follow the flight
/// model's springs, whatever their inputs are called.
fn pose(visual: &Visual, ac: &Aircraft, earth: &Earth, flight: &Flight) -> Vec<Mat4> {
    let c = &flight.controls;
    let depths = sim::ground::contact_depths(ac, earth, &flight.state);
    let leg = |node: usize| visual.legs.iter().find(|leg| leg.node == node);
    // The pedals turn the nose wheel through part of its travel only.
    let steering = c.yaw.clamp(-1.0, 1.0) * ac.contacts.iter().map(|k| k.steer_max).fold(0.0, f64::max);
    model::pose(&visual.model, |node, a: &Articulation| {
        if let Some(leg) = leg(node) {
            return leg.input(depths.get(leg.contact).copied().unwrap_or(0.0) as f32);
        }
        let value = match a.control.as_str() {
            // The elevator is where the flight model's hinge moments
            // have put it, as a fraction of its travel that way.
            "elevator" => {
                let angle = flight.state.elevator;
                if angle > 0.0 { angle / a.max as f64 } else { -angle / a.min as f64 }
            }
            "flap" => flight.state.flap,
            "aileron" => c.roll.clamp(-1.0, 1.0),
            "rudder" => -c.yaw.clamp(-1.0, 1.0),
            // Nose-up trim holds the elevator up with the tab down.
            "elevator_trim" => c.trim.clamp(-1.0, 1.0),
            "nose_wheel_steering" if a.max > 0.0 => steering / a.max as f64,
            "propeller" => flight.propeller,
            "wheel" => visual.wheel_radius[node].map_or(0.0, |radius| flight.rolled / radius as f64),
            _ => 0.0,
        };
        value as f32
    })
}

/// Camera orientation looking from `eye` at `target`. A camera looks down
/// its -z axis with +y up.
fn look_at(eye: DVec3, target: DVec3, up: DVec3) -> DQuat {
    let forward = (target - eye).normalize();
    let right = forward.cross(up).normalize();
    DQuat::from_mat3(&DMat3::from_cols(right, right.cross(forward), -forward))
}

/// Where the camera is and which way it faces, in ECEF.
fn camera(visual: &Visual, earth: &Earth, flight: &Flight) -> (DVec3, DQuat, f32) {
    let state = &flight.state;
    let aircraft = &visual.model.aircraft;
    let model_axes = state.att * model_to_body();
    match flight.camera {
        // A camera's axes are the model's: it looks along the nose.
        Camera::Cockpit => (
            state.pos + model_axes * (aircraft.pilot_eye - aircraft.reference_cg).as_dvec3(),
            model_axes,
            70f32.to_radians(),
        ),
        Camera::Chase => {
            // Behind and above, level with the horizon, never underground.
            let local = geodesy::local(state.pos);
            let (sin, cos) = flight.chase_heading.sin_cos();
            let behind = local.offset(DVec3::new(-11.0 * cos, -11.0 * sin, -3.5));
            let floor = (earth.ground)(behind.lat, behind.lon) + 0.5;
            let eye = geodesy::to_ecef(geodesy::Geodetic {
                height: behind.height.max(floor),
                ..behind
            });
            let up = local.frame * DVec3::NEG_Z;
            (eye, look_at(eye, state.pos + up * 0.5, up), 55f32.to_radians())
        }
    }
}

/// The camera's exposure, as an exposure value at ISO 100, for the one
/// time of day there is: a clear day with the sun well up.
///
/// A camera set by the sunny 16 rule, f/16 at 1/100 s and ISO 100, shows
/// a luminance of 3,900 cd/m² as middle grey, 0.18 of the display's
/// white. That is the standard output sensitivity of ISO 12232: an
/// exposure of 10 / S lx s gives middle grey, and a luminance L exposes
/// the sensor to 0.65 L t / N². The tone curve of
/// render/shaders/tonemap.wgsl gives 0.18 for 0.26, so the exposure that
/// does the same here is 0.26 / 3,900 per cd/m², which `render::exposure`
/// gives for this value.
/// Fixed until the renderer meters the scene itself.
const DAYLIGHT_EV100: f32 = 13.6;

pub fn view(visual: &Visual, ac: &Aircraft, earth: &Earth, site: &Site, flight: &Flight) -> View {
    let (camera_pos, camera_rot, fov_y) = camera(visual, earth, flight);
    // The simulation's position is the centre of gravity; the model's
    // origin is wherever the model says that is from.
    let model_axes = flight.state.att * model_to_body();
    let model_origin = flight.state.pos - model_axes * visual.model.aircraft.reference_cg.as_dvec3();
    let local = geodesy::local(camera_pos);
    let g = local.geodetic;
    let north = local.frame * DVec3::X;
    let east = local.frame * DVec3::Y;
    let up = local.frame * DVec3::NEG_Z;

    // Ground patterns are laid out in the tangent plane at the airport.
    let pattern_east = site.frame * DVec3::Y;
    let pattern_north = site.frame * DVec3::X;
    let from_site = camera_pos - site.centre;

    View {
        camera_pos,
        camera_rot: camera_rot.as_quat(),
        fov_y,
        aircraft_pos: model_origin,
        aircraft_rot: model_axes.as_quat(),
        aircraft_nodes: pose(visual, ac, earth, flight),
        // The sun stays put in the local sky: mid-morning, to the south-east
        // and 45° up, which the sunlight in render/shaders/common.wgsl is for.
        sun_dir: (east * 0.35 + up * 0.7 - north * 0.6).normalize().as_vec3(),
        ev100: DAYLIGHT_EV100,
        ground: Ground {
            up: up.as_vec3(),
            height: g.height - (earth.ground)(g.lat, g.lon),
            // The sphere that best fits the ellipsoid here.
            radius: (meridian_radius(g.lat) * normal_radius(g.lat)).sqrt(),
            east: pattern_east.as_vec3(),
            north: pattern_north.as_vec3(),
            camera: DVec2::new(from_site.dot(pattern_east), from_site.dot(pattern_north)),
            runway: Runway {
                heading: site.heading,
                length: site.length,
                width: site.width,
            },
        },
        terrain: Vec::new(),
    }
}
