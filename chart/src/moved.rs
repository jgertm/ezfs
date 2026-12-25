//! A map that the player has moved: a view of another place than the
//! aircraft's, or of another width, as pure functions. The view stays the
//! aircraft's own as far as its heading goes, which is carried over the
//! ground to the place in the middle (`Transform::new`): the map does not
//! turn as it is dragged, at a pole neither.

use crate::{Transform, View};

/// The narrowest and the widest map, nautical miles across: a runway of
/// 1 km over half of it, and the whole of a terminal area. Choices.
pub const LEAST_NM: f64 = 1.0;
pub const MOST_NM: f64 = 80.0;

impl View {
    /// The place drawn at the map's anchor (`Transform::centre`), degrees:
    /// the aircraft's, until the map is moved.
    pub fn middle(&self) -> [f64; 2] {
        self.at.unwrap_or([self.lat, self.lon])
    }

    /// The map moved so that `place`, degrees, is at the pixel `at`.
    pub fn holding(&self, place: [f64; 2], at: [f32; 2]) -> View {
        (0..4).fold(View { at: Some(self.middle()), ..*self }, |view, _| {
            // How far the place is from where it is to be, on the plane at
            // the middle: the middle goes as far. The plane there is
            // another, so again; the error is a millionth each time.
            let t = Transform::new(&view);
            let is = t.plane.project(place[0], place[1]);
            let [e, n] = t.metres(at);
            View { at: Some(t.plane.unproject(is.x - e, is.y - n)), ..view }
        })
    }

    /// The map `factor` times as large, the place at the pixel `at` kept
    /// there, as far as the widths allow.
    pub fn zoomed(&self, at: [f32; 2], factor: f64) -> View {
        let width_nm = (self.width_nm / factor).clamp(LEAST_NM, MOST_NM);
        if width_nm == self.width_nm {
            return *self;
        }
        let place = Transform::new(self).place(at);
        View { width_nm, ..*self }.holding(place, at)
    }

    /// The map taken at the pixel `from` and put down at `to`.
    pub fn dragged(&self, from: [f32; 2], to: [f32; 2]) -> View {
        self.holding(Transform::new(self).place(from), to)
    }
}
