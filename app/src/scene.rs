//! From simulation state to what the renderer draws.
//!
//! Both work in ECEF. The simulation's body axes are FRD (forward, right,
//! down); the renderer's are x right, y up, z back.

use glam::{DMat3, DQuat, DVec2, DVec3, Vec3};
use render::{Cuboid, Ground, Runway, View};
use serde::Deserialize;
use sim::Earth;
use sim::geodesy::{self, meridian_radius, normal_radius};

use crate::airport::Site;
use crate::flight::{Camera, Flight};

/// The `[visual]` table of an aircraft file.
#[derive(Clone, Debug, Deserialize)]
pub struct Visual {
    pub pilot_eye: DVec3,
    pub boxes: Vec<VisualBox>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct VisualBox {
    pub center: DVec3,
    pub size: DVec3,
    pub color: Vec3,
}

#[derive(Deserialize)]
struct AircraftFile {
    visual: Visual,
}

impl Visual {
    pub fn from_toml(text: &str) -> Result<Visual, toml::de::Error> {
        toml::from_str::<AircraftFile>(text).map(|file| file.visual)
    }
}

/// An FRD vector in the renderer's body axes.
fn to_render_body(v: DVec3) -> DVec3 {
    DVec3::new(v.y, -v.z, -v.x)
}

/// Rotates the renderer's body axes into FRD.
fn render_body_to_frd() -> DQuat {
    DQuat::from_mat3(&DMat3::from_cols(DVec3::Y, DVec3::NEG_Z, DVec3::NEG_X))
}

pub fn cuboids(visual: &Visual) -> Vec<Cuboid> {
    visual
        .boxes
        .iter()
        .map(|b| Cuboid {
            center: to_render_body(b.center).as_vec3(),
            half: DVec3::new(b.size.y, b.size.z, b.size.x).as_vec3() / 2.0,
            color: b.color,
        })
        .collect()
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
    match flight.camera {
        Camera::Cockpit => (
            state.pos + state.att * visual.pilot_eye,
            state.att * render_body_to_frd(),
            70f32.to_radians(),
        ),
        Camera::Chase => {
            // Behind and above, level with the horizon, never underground.
            let local = geodesy::local(state.pos);
            let (sin, cos) = flight.chase_heading.sin_cos();
            let behind = local.offset(DVec3::new(-13.0 * cos, -13.0 * sin, -3.0));
            let floor = (earth.ground)(behind.lat, behind.lon) + 0.5;
            let eye = geodesy::to_ecef(geodesy::Geodetic {
                height: behind.height.max(floor),
                ..behind
            });
            let up = local.frame * DVec3::NEG_Z;
            (eye, look_at(eye, state.pos + up, up), 55f32.to_radians())
        }
    }
}

pub fn view(visual: &Visual, earth: &Earth, site: &Site, flight: &Flight) -> View {
    let (camera_pos, camera_rot, fov_y) = camera(visual, earth, flight);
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
        aircraft_pos: flight.state.pos,
        aircraft_rot: (flight.state.att * render_body_to_frd()).as_quat(),
        // The sun stays put in the local sky: mid-morning, to the south-east.
        sun_dir: (east * 0.35 + up * 0.7 - north * 0.6).normalize().as_vec3(),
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
    }
}
