//! What of a tile is in the picture: groups of trees and cells of
//! buildings, each by a sphere about it.
//!
//! They are judged from the camera on a grid of `STEP` m and with its turn
//! in steps of `TURN` of a quaternion's parts, with spheres grown by what
//! that can be off. So they are chosen anew, and what is drawn is copied
//! together, only every few frames; and the choice is the same wherever the
//! camera came from.

use glam::{DVec3, Quat, Vec3, Vec4};

const STEP: f64 = 32.0;
const TURN: f32 = 1.0 / 64.0;
/// How far the camera can be from the grid, m: half a cube's diagonal.
pub const STEP_OFF: f32 = 28.0;
/// How far a line of sight can be from the turn's, rad: twice half a step
/// in each of four parts.
const TURN_OFF: f32 = 2.0 * TURN;

/// A camera on the grid and its picture: the angles about `turn` of half
/// its width and height as tangents, and the size of a pixel, rad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub camera: DVec3,
    pub turn: Quat,
    pub tan: [f32; 2],
    pub pixel: f32,
}

/// The point of the grid nearest a camera: within `STEP_OFF`.
pub fn on_grid(camera: DVec3) -> DVec3 {
    (camera / STEP).round() * STEP
}

impl Eye {
    pub fn new(camera: DVec3, turn: Quat, fov_y: f32, picture: (u32, u32)) -> Eye {
        // A quaternion and its negative are one turn.
        let turn = Vec4::from(turn) * if turn.w < 0.0 { -1.0 } else { 1.0 };
        let tan_y = (fov_y * 0.5).tan();
        Eye {
            camera: on_grid(camera),
            turn: Quat::from_vec4((turn / TURN).round() * TURN).normalize(),
            tan: [tan_y * picture.0 as f32 / picture.1 as f32, tan_y],
            pixel: 2.0 * tan_y / picture.1 as f32,
        }
    }

    /// Whether anything in the sphere about `centre`, from the grid's
    /// camera, can be in the picture; or within two pixels of it, which a
    /// thing thinner than a pixel can be widened by.
    pub fn sees(&self, centre: Vec3, radius: f32) -> bool {
        let radius = radius + STEP_OFF + (2.0 * self.pixel + TURN_OFF) * centre.length();
        let at = self.turn.conjugate() * centre;
        let [x, y] = self.tan;
        [Vec3::new(1.0, 0.0, -x), Vec3::new(-1.0, 0.0, -x), Vec3::new(0.0, 1.0, -y), Vec3::new(0.0, -1.0, -y)]
            .iter()
            .all(|plane| plane.dot(at) + radius * plane.length() >= 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever is in the picture of a camera is seen from the grid.
    #[test]
    fn the_grid_sees_all_that_the_camera_sees() {
        // An even spread of cameras, turns and points, by the golden ratio's
        // powers for a sequence of ten numbers.
        let share = |n: u32, k: i32| (f64::from(n) * 1.070_7f64.powi(-k)).fract() as f32;
        let mut inside = 0;
        for n in 1..200_000u32 {
            let s = |k| share(n, k);
            let camera = DVec3::new(-2.7e6, -4.2e6, 3.9e6) + Vec3::new(s(1), s(2), s(3)).as_dvec3() * 1e4;
            let turn = Quat::from_vec4(Vec4::new(s(4), s(5), s(6), s(7)) * 2.0 - 1.0).normalize();
            let fov_y = 0.2 + 1.2 * s(8);
            let eye = Eye::new(camera, turn, fov_y, (1280, 720));
            // A point in the camera's own picture.
            let depth = 1.0 + 2e4 * s(9) * s(9);
            let own = Vec3::new((2.0 * s(10) - 1.0) * (fov_y * 0.5).tan() * 1280.0 / 720.0, (2.0 * s(1) - 1.0) * (fov_y * 0.5).tan(), -1.0) * depth;
            let point = camera + (turn * own).as_dvec3();
            assert!(eye.sees((point - eye.camera).as_vec3(), 0.0), "{n}: {own} from {camera} turned {turn}");
            // And what is well behind it is not.
            inside += u32::from(eye.sees((camera - (turn * own).as_dvec3() - eye.camera).as_vec3(), 0.0) && depth > 500.0);
        }
        assert_eq!(inside, 0, "points behind the camera seen");
    }
}
