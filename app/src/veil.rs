//! What a hard turn does to the pilot's sight (`session::eyes`), as a veil
//! over the picture and the cockpit's panel, and under the displays. The
//! colour goes from the picture in the tone curve (`render::View::pale`).

use render::ui::Frame;
use session::eyes::Sight;
use session::flight::Camera;

use crate::App;

/// How much wider than high the view that is left is.
const WIDE: f32 = 1.3;

/// The veil's rings, each of `SPOKES` parts, from the clear middle to the full
/// dark, and one that ends outside any picture.
const RINGS: usize = 10;
const SPOKES: usize = 48;
const OUTSIDE: f32 = 8.0;

const BLACK: [f32; 3] = [0.0; 3];
const BLOOD: [f32; 3] = [0.5, 0.015, 0.01];

/// The sight in the view that is shown. A camera outside shows none of it in
/// free flight, and a weaker form in Air Combat.
pub(crate) fn sight(app: &App) -> Sight {
    let sight = app.flight.eyes.sight();
    match app.flight.camera {
        Camera::Cockpit => sight,
        _ if app.combat.is_some() => sight.outside(),
        _ => Sight::default(),
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rings about the middle of the picture: `cover` is how much of it they hide
/// at a distance from there, in half heights, and changes from `from` to `to`.
fn rings(frame: &mut Frame, color: [f32; 3], [from, to]: [f32; 2], cover: impl Fn(f32) -> f32) {
    let (w, h) = (frame.size.0 as f32 / 2.0, frame.size.1 as f32 / 2.0);
    let corner = |r: f32, spoke: usize| {
        let (sin, cos) = (spoke as f32 / SPOKES as f32 * std::f32::consts::TAU).sin_cos();
        ([w + r * WIDE * h * cos, h + r * h * sin], [color[0], color[1], color[2], cover(r)])
    };
    let radii: Vec<f32> = std::iter::once(0.0).chain((0..=RINGS).map(|n| mix(from, to, n as f32 / RINGS as f32))).chain([OUTSIDE]).collect();
    let quads = radii.windows(2).flat_map(|r| (0..SPOKES).map(move |n| (r[0], r[1], n)));
    frame.mesh(quads.flat_map(|(a, b, n)| {
        let [p, q, s, t] = [corner(a, n), corner(b, n), corner(a, n + 1), corner(b, n + 1)];
        [p, q, s, s, q, t]
    }));
}

/// Draws the veil of `sight` over what `frame` has, which loses its colour
/// too. Nothing where the sight is clear.
pub(crate) fn draw(frame: &mut Frame, sight: &Sight) {
    let [grey, tunnel, dark, red] = [sight.grey, sight.tunnel, sight.dark, sight.red].map(|x| x as f32);
    if grey > 0.0 {
        frame.drain(grey);
    }
    if red > 0.0 {
        rings(frame, BLOOD, [0.2, 1.5], |r| red * mix(0.35, 0.8, smooth(0.2, 1.5, r)));
    }
    if tunnel > 0.0 || dark > 0.0 {
        let clear = mix(1.4, 0.08, tunnel);
        let shut = clear + mix(0.9, 0.45, tunnel);
        let edge = smooth(0.0, 0.3, tunnel);
        rings(frame, BLACK, [clear, shut], |r| 1.0 - (1.0 - edge * smooth(clear, shut, r)) * (1.0 - dark));
    }
}
