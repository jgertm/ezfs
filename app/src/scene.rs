//! From simulation state to what the renderer draws.
//!
//! The simulation works in NED world and FRD body axes. The renderer is
//! y up: x east, y up, z south, with body x right, y up, z back. One axis
//! mapping converts both.

use glam::{DQuat, DVec3, Mat3, Quat, Vec3};
use render::{Cuboid, View};
use serde::Deserialize;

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

fn position(v: DVec3) -> DVec3 {
    DVec3::new(v.y, -v.z, -v.x)
}

fn rotation(q: DQuat) -> Quat {
    Quat::from_xyzw(q.y as f32, -q.z as f32, -q.x as f32, q.w as f32)
}

pub fn cuboids(visual: &Visual) -> Vec<Cuboid> {
    visual
        .boxes
        .iter()
        .map(|b| Cuboid {
            center: position(b.center).as_vec3(),
            half: DVec3::new(b.size.y, b.size.z, b.size.x).as_vec3() / 2.0,
            color: b.color,
        })
        .collect()
}

/// Camera orientation looking from `eye` at `target`, with the world's
/// up as up.
fn look_at(eye: DVec3, target: DVec3) -> Quat {
    let forward = (target - eye).as_vec3().normalize();
    let right = forward.cross(Vec3::Y).normalize();
    Quat::from_mat3(&Mat3::from_cols(right, right.cross(forward), -forward))
}

pub fn view(visual: &Visual, flight: &Flight) -> View {
    let aircraft_pos = position(flight.state.pos);
    let aircraft_rot = rotation(flight.state.att);
    let (camera_pos, camera_rot, fov_y) = match flight.camera {
        Camera::Cockpit => (
            aircraft_pos + (aircraft_rot * position(visual.pilot_eye).as_vec3()).as_dvec3(),
            aircraft_rot,
            70f32.to_radians(),
        ),
        Camera::Chase => {
            // Behind and above, level with the horizon.
            let (sin, cos) = flight.chase_heading.sin_cos();
            let behind = position(DVec3::new(-cos, -sin, 0.0));
            let eye = aircraft_pos + behind * 13.0 + DVec3::Y * 3.0;
            let eye = DVec3::new(eye.x, eye.y.max(0.5), eye.z);
            (eye, look_at(eye, aircraft_pos + DVec3::Y), 55f32.to_radians())
        }
    };
    View {
        camera_pos,
        camera_rot,
        fov_y,
        aircraft_pos,
        aircraft_rot,
        sun_dir: Vec3::new(0.35, 0.7, 0.6).normalize(),
    }
}
