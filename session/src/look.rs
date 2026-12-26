//! Persistent, independent camera offsets. Angles in radians.
use crate::flight::Camera;
use crate::head::Head;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Offset {
    pub yaw: f64,
    pub pitch: f64,
}
impl Offset {
    /// Camera coordinates: +y up, looking along -z. Pan moves orientation
    /// only; callers keep the cockpit eye fixed.
    pub fn rotation(self) -> glam::DQuat {
        glam::DQuat::from_rotation_y(-self.yaw) * glam::DQuat::from_rotation_x(self.pitch)
    }
    /// Chase eye relative to the target, in north/east/down. Orbit keeps
    /// distance fixed; its elevation stays within `steepest`, radians, away
    /// from the look-at poles.
    pub fn orbit(self, heading: f64, behind: f64, above: f64, steepest: f64) -> glam::DVec3 {
        let distance = behind.hypot(above);
        let elevation =
            (above.atan2(behind) + self.pitch).clamp(-steepest, steepest);
        let (sin, cos) = (heading + self.yaw).sin_cos();
        glam::DVec3::new(
            -distance * elevation.cos() * cos,
            -distance * elevation.cos() * sin,
            -distance * elevation.sin(),
        )
    }
}
/// How fast the player's own look goes back to the locked view, 1/s.
const RETURNS: f64 = 5.0;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Look {
    /// The pilot's own look from the cockpit: from straight ahead or, with
    /// `lock`, from where that has the head.
    pub cockpit: Offset,
    pub chase: Offset,
    /// The chase camera's distance from the aircraft, m, and its lens,
    /// the vertical field of view, radians, where a start sets them
    /// (`chase`): a long lens from far back. The chase's own without.
    #[serde(default)]
    pub chase_lens: Option<(f64, f64)>,
    /// The lens alone, radians, for a chase camera that stands where the
    /// aircraft fills the picture (`chase=yaw,pitch,fit,lens`).
    #[serde(default)]
    pub chase_fit: Option<f64>,
    /// The cockpit camera keeps a target in view.
    #[serde(default)]
    pub lock: Option<Head>,
    /// A mouse or a finger holds the view.
    #[serde(skip)]
    pub held: bool,
}
impl Look {
    /// The cockpit camera's attitude in the model's axes.
    pub fn from_cockpit(&self) -> glam::DQuat {
        self.lock.map_or(glam::DQuat::IDENTITY, |head| head.att) * self.cockpit.rotation()
    }
    /// The cockpit camera locked on a target, from where it now looks.
    pub fn locked(self) -> Look {
        Look { lock: Some(Head::turned(self.cockpit)), cockpit: Offset::default(), ..self }
    }
    pub fn current(&self, camera: Camera) -> Offset {
        match camera {
            Camera::Cockpit => self.cockpit,
            Camera::Chase => self.chase,
            Camera::Observer => Offset::default(),
        }
    }
    pub fn recenter(&mut self, camera: Camera) {
        match camera {
            Camera::Cockpit => self.cockpit = Offset::default(),
            Camera::Chase => self.chase = Offset::default(),
            Camera::Observer => {},
        }
    }
    pub fn advance(&mut self, camera: Camera, inputs: &input::Inputs, dt: f64) {
        // Up looks up; the pad's tuning may turn it round
        // (`input::tuning`).
        let (x, down) = input::look(inputs);
        let y = -down;
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        // The pad's look speed (`input::tuning`), 1 unless set.
        let speed = inputs.pad.map_or(1.0, |pad| pad.tuning.look);
        self.turn(camera, x * 1.8 * speed * dt, y * 1.4 * speed * dt);
        // Let go, the locked view goes back to its target.
        if self.lock.is_some() && !self.held && (x, y) == (0.0, 0.0) {
            let left = (-RETURNS * dt).exp();
            let back = |v: f64| if v.abs() < 1e-3 { 0.0 } else { v * left };
            self.cockpit = Offset { yaw: back(self.cockpit.yaw), pitch: back(self.cockpit.pitch) };
        }
    }

    /// Turns the view by an angle, radians: yaw to the right and pitch
    /// up, as a drag on a touch screen asks (`input::touch::look`). The
    /// ground observer tracks the aircraft and is not turned.
    pub fn turn(&mut self, camera: Camera, yaw: f64, pitch: f64) {
        let offset = match camera {
            Camera::Cockpit => &mut self.cockpit,
            Camera::Chase => &mut self.chase,
            Camera::Observer => return,
        };
        if !(yaw.is_finite() && pitch.is_finite()) {
            return;
        }
        offset.yaw = (offset.yaw + yaw + std::f64::consts::PI)
            .rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        offset.pitch = (offset.pitch + pitch).clamp(-80f64.to_radians(), 80f64.to_radians());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_geometry_stays_on_orbit_and_pan_has_the_expected_sign() {
        let offset = Offset {
            yaw: std::f64::consts::FRAC_PI_2,
            pitch: 0.0,
        };
        let forward = offset.rotation() * glam::DVec3::NEG_Z;
        assert!((forward - glam::DVec3::X).length() < 1e-9);
        let up = Offset {
            yaw: 0.0,
            pitch: 0.5,
        }
        .rotation()
            * glam::DVec3::NEG_Z;
        assert!(up.y > 0.0);
        for pitch in [-100.0, -1.0, 0.0, 1.0, 100.0] {
            let orbit = Offset { yaw: 2.0, pitch }.orbit(0.5, 11.0, 3.0, 80f64.to_radians());
            assert!((orbit.length() - 11f64.hypot(3.0)).abs() < 1e-9);
            assert!(orbit.x.hypot(orbit.y) > 1.0);
        }
        let orbit = Offset::default().orbit(0.0, 11.0, 3.0, 80f64.to_radians());
        assert!((orbit - glam::DVec3::new(-11.0, 0.0, -3.0)).length() < 1e-9);
    }
    #[test]
    fn independent_persistent_inverted_bounded_and_recentered() {
        let mut look = Look::default();
        let pad = input::Pad {
            axes: vec![0.0, 0.0, 1.0, -1.0],
            ..Default::default()
        };
        let keys = input::Keys::new();
        let inputs = |pad| input::Inputs { keys: &keys, pad, pad_before: None, duty: Default::default() };
        for _ in 0..1000 {
            look.advance(Camera::Cockpit, &inputs(Some(&pad)), 0.1);
        }
        assert!(look.cockpit.yaw.abs() <= std::f64::consts::PI);
        assert_eq!(look.cockpit.pitch, 80f64.to_radians());
        assert_eq!(look.chase.pitch, 0.0);
        let yaw = look.cockpit.yaw;
        look.advance(Camera::Cockpit, &inputs(None), 1.0);
        assert_eq!(look.cockpit.yaw, yaw);
        look.recenter(Camera::Chase);
        assert_eq!(look.chase.yaw, 0.0);
        assert_eq!(look.cockpit.yaw, yaw);
    }
}
