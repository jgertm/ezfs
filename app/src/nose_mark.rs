//! Where the nose is while the locked view looks away from it: a small
//! attitude face at the foot of the picture, with an arrow on its rim that
//! points to the nose, the speed on its left and the altitude on its right.

use glam::{DVec3, Vec2};
use render::ui::{Font, Frame};
use sim::Telemetry;

use crate::App;
use crate::air_combat::{INK, SHADE};

/// How far the view is turned from the nose where the mark begins to show,
/// and where it is all there, degrees.
const FROM: f64 = 35.0;
const THERE: f64 = 50.0;

/// The face's radius, in pixels of the font, and how far it moves for a
/// radian of pitch, in radii.
const RADIUS: f32 = 14.0;
const PITCH: f32 = 1.2;

/// The sky is blue and the ground brown, as on the panels' attitude faces.
const SKY: [f32; 4] = [0.16, 0.48, 0.78, 0.8];
const GROUND: [f32; 4] = [0.33, 0.20, 0.09, 0.85];

/// How much of the mark is there, 0 to 1, and which way the nose is in the
/// picture, right and down.
fn shown(app: &App) -> Option<(f32, Vec2)> {
    app.combat.as_ref().filter(|c| c.over.is_none() && app.pause.is_none())?;
    app.flight.look.lock.filter(|_| app.flight.camera == session::flight::Camera::Cockpit)?;
    let nose = app.flight.look.from_cockpit().conjugate() * DVec3::NEG_Z;
    let off = nose.angle_between(DVec3::NEG_Z).to_degrees();
    let there = ((off - FROM) / (THERE - FROM)).clamp(0.0, 1.0);
    (there > 0.0).then(|| (there as f32, Vec2::new(nose.x as f32, -nose.y as f32).normalize_or(Vec2::Y)))
}

pub(crate) fn draw(app: &App, t: &Telemetry, frame: &mut Frame) {
    let Some((there, way)) = shown(app) else { return };
    let (w, h, ts) = (frame.size.0 as f32, frame.size.1 as f32, frame.text_size);
    let u = ts / 8.0;
    let r = RADIUS * u;
    let foot = crate::touch::layout(app).map_or(h - 24.0 * u, |l| l.panel().bottom as f32 * w / l.width as f32);
    let at = Vec2::new(w / 2.0, foot - r - 20.0 * u);
    let faint = |c: [f32; 4]| [c[0], c[1], c[2], c[3] * there];

    // The face: the sky, and the ground under the horizon.
    let (sin, cos) = (t.roll as f32).sin_cos();
    let (along, below) = (Vec2::new(cos, -sin), Vec2::new(sin, cos));
    let rim = |from: f32, to: f32| (0..=24).map(move |i| {
        let (s, c) = (from + (to - from) * i as f32 / 24.0).sin_cos();
        (at + (along * c + below * s) * r).to_array()
    });
    let sinks = (PITCH * t.pitch as f32).clamp(-0.85, 0.85);
    let edge = sinks.asin();
    frame.polygon(&rim(0.0, std::f32::consts::TAU).skip(1).collect::<Vec<_>>(), faint(SKY));
    frame.polygon(&rim(edge, std::f32::consts::PI - edge).collect::<Vec<_>>(), faint(GROUND));
    let half = (1.0 - sinks * sinks).sqrt() * r;
    let middle = at + below * sinks * r;
    frame.smooth_line((middle - along * half).to_array(), (middle + along * half).to_array(), u, faint(INK));
    // The aircraft's wings, which stay.
    for side in [-1.0, 1.0] {
        let wing = |x: f32| (at + Vec2::X * side * x * r).to_array();
        frame.smooth_line(wing(0.25), wing(0.7), 3.5 * u, faint(SHADE));
        frame.smooth_line(wing(0.25), wing(0.7), 1.5 * u, faint(INK));
    }

    // The way to the nose.
    let corner = |out: f32, side: f32| (at + way * (r + out * u) + way.perp() * side * u).to_array();
    frame.polygon(&[corner(18.0, 0.0), corner(1.0, 6.0), corner(1.0, -6.0)], faint(SHADE));
    frame.polygon(&[corner(14.0, 0.0), corner(2.0, 4.0), corner(2.0, -4.0)], faint(INK));

    let speed = format!("{:.0} KT", t.ias / 0.514_444);
    let height = format!("{:.0} FT", (t.altitude / 0.3048 / 10.0).round() * 10.0);
    let clear = r + 22.0 * u;
    let mut text = |x: f32, text: &str| {
        let (x, y) = (x.round(), (at.y - ts / 2.0).round());
        frame.text(x + u, y + u, ts, text, faint(SHADE));
        frame.text(x, y, ts, text, faint(INK));
    };
    text(at.x - clear - Font::DepartureMono.width(&speed, ts), &speed);
    text(at.x + clear, &height);
}
