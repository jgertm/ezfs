//! Pilot-relative panel dimensions are estimates. Ideal instruments use MSL
//! altitude and true heading. Sideslip approximates the inclinometer ball.
//! Conventions: FAA Pilot's Handbook of Aeronautical Knowledge, chapter 8.
use render::ui::Frame;
use sim::Telemetry;

type Color = [f32; 4];
const WHITE: Color = [0.91, 0.93, 0.89, 1.0];
const FACE: Color = [0.015, 0.019, 0.022, 1.0];
const GOLD: Color = [1.0, 0.66, 0.13, 1.0];
const SKY: Color = [0.12, 0.42, 0.7, 1.0];

use render::ui::Font as Face;

fn polar(x: f32, y: f32, radius: f32, degrees: f32) -> [f32; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    [x + radius * s, y - radius * c]
}

fn radial(f: &mut Frame, x: f32, y: f32, angle: f32, a: f32, b: f32, width: f32, color: Color) {
    f.line(polar(x, y, a, angle), polar(x, y, b, angle), width, color);
}

/// A circle's corners, as a polygon whose sides are within 0.01 panel
/// pixels of the circle.
fn circle(x: f32, y: f32, r: f32) -> Vec<[f32; 2]> {
    let n = (std::f32::consts::PI / (1. - 0.01 / r.max(0.02)).acos()).ceil().max(12.) as usize;
    (0..n).map(|i| polar(x, y, r, i as f32 * 360. / n as f32)).collect()
}

/// A convex polygon's part where `side` is not positive: Sutherland and
/// Hodgman's clip by one half-plane. The new corners lie on the
/// polygon's sides.
fn clip(corners: &[[f32; 2]], side: impl Fn([f32; 2]) -> f32) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for (i, &a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let (sa, sb) = (side(a), side(b));
        if sa <= 0. {
            out.push(a);
        }
        if (sa <= 0.) != (sb <= 0.) {
            let t = sa / (sa - sb);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

/// A round face, `colors[0]` above a horizon `pitch` panel pixels below
/// its centre and `colors[1]` below, turned by `bank`, in any attitude.
/// The face is one polygon in the lower colour. The upper colour is that
/// polygon cut by the horizon, over it. So the face has no seam and no
/// gap at any bank.
fn disc(f: &mut Frame, x: f32, y: f32, r: f32, pitch: f32, bank: f32, colors: [Color; 2]) {
    let face = circle(x, y, r);
    f.polygon(&face, colors[1]);
    if colors[0] != colors[1] {
        let (s, c) = bank.sin_cos();
        // How far below the horizon a point is, along the face's turned
        // vertical.
        let sky = clip(&face, |p| s * (p[0] - x) + c * (p[1] - y) - pitch);
        if sky.len() >= 3 {
            f.polygon(&sky, colors[0]);
        }
    }
}

fn airspeed_angle(knots: f32) -> f32 {
    // The mechanical ASI scale is not uniformly spaced near the lower arc.
    let angles = [-25., 5., 45., 80., 115., 160., 205., 245., 280., 310., 335.];
    let index = (knots.clamp(0., 200.) / 20.).min(9.9999);
    let low = index.floor() as usize;
    angles[low] + (angles[low + 1] - angles[low]) * index.fract()
}

/// A round scale: its first mark's angle, how far round it goes, the value
/// at its end, its numbered steps and its label.
#[derive(Clone, Copy)]
struct Dial {
    start: f32,
    sweep: f32,
    max: f32,
    steps: i32,
    label: &'static str,
}

impl Dial {
    fn angle(&self, fraction: f32) -> f32 {
        if self.label == "KNOTS" && self.max == 200. { airspeed_angle(fraction * self.max) } else { self.start + fraction * self.sweep }
    }

    fn pointer(&self, f: &mut Frame, x: f32, y: f32, value: f32) {
        pointer(f, x, y, self.angle(value / self.max), 39.);
    }
}

fn dial_scale(f: &mut Frame, x: f32, y: f32, dial: Dial) {
    let Dial { sweep, max, steps, label, .. } = dial;
    let angle = |fraction: f32| dial.angle(fraction);
    let first = if label == "KNOTS" && max == 200. { 4 } else { 0 };
    for i in first * 5..steps * 5 {
        if i % 5 != 0 {
            radial(
                f,
                x,
                y,
                angle(i as f32 / (steps * 5) as f32),
                45.,
                48.,
                0.65,
                WHITE,
            );
        }
    }
    for i in first..=steps {
        let k = i as f32 / steps as f32;
        let a = angle(k);
        radial(f, x, y, a, 43., 48., 2., WHITE);
        if (steps <= 10 || i % 2 == 0) && !(i == steps && sweep == 360.) {
            let [tx, ty] = polar(x, y, 34., a);
            Face::Dial.centered(f, tx, ty - 4., if max == 400. { 7.5 } else { 8.5 }, &format!("{:.0}", k * max), WHITE);
        }
    }
    if max == 400. {
        Face::Dial.centered(f, x, y + 13., 6., label, WHITE);
    } else {
        Face::Dial.centered(f, x, y - 16., 7., label, WHITE);
    }
}

// Retaining lips, bevels and fasteners use directional shading to show relief.
fn ring(f: &mut Frame, x: f32, y: f32, r: f32, width: f32, light: f32, shade: f32) {
    // Each sector shares its corners with the next: no gap between them.
    let (inner, outer) = (r - width * 0.5, r + width * 0.5);
    for n in 0..72 {
        let a = n as f32 * 5.;
        let value = light + shade * (a.to_radians() - 0.65).cos();
        f.polygon(
            &[polar(x, y, inner, a), polar(x, y, outer, a), polar(x, y, outer, a + 5.), polar(x, y, inner, a + 5.)],
            [value, value * 1.02, value * 1.04, 1.],
        );
    }
}

fn instrument_mount(f: &mut Frame, x: f32, y: f32) {
    ring(f, x + 0.7, y + 1.4, 51., 3.5, 0.005, 0.);
    ring(f, x, y, 50., 3.5, 0.075, 0.035);
    ring(f, x, y, 48., 1.2, 0.16, 0.07);
    ring(f, x, y, 46.8, 1.8, 0.025, -0.018);
    for dx in [-40., 40.] {
        for dy in [-40., 40.] {
            let (sx, sy) = (x + dx, y + dy);
            disc(f, sx, sy, 2.3, 0., 0., [[0.035, 0.038, 0.04, 1.]; 2]);
            f.line(
                [sx - 1.2, sy - 0.5],
                [sx + 1.2, sy - 0.5],
                1.6,
                [0.20, 0.21, 0.21, 1.],
            );
            f.line([sx - 1., sy - 0.6], [sx + 1., sy + 0.6], 0.7, FACE);
        }
    }
}

fn hand(f: &mut Frame, x: f32, y: f32, angle: f32, length: f32, width: f32, color: Color) {
    for n in 0..12 {
        let a = n as f32 / 12.;
        let b = (n + 1) as f32 / 12.;
        radial(
            f,
            x,
            y,
            angle,
            a * length,
            b * length,
            width * (1. - a).max(0.12),
            color,
        );
    }
}

fn pointer(f: &mut Frame, x: f32, y: f32, angle: f32, length: f32) {
    hand(f, x + 0.7, y + 1., angle, length, 3., [0., 0., 0., 1.]);
    hand(f, x, y, angle, length, 3., WHITE);
    radial(f, x, y, angle, -7., 0., 2., WHITE);
    disc(f, x + 0.5, y + 0.7, 3.2, 0., 0., [[0., 0., 0., 1.]; 2]);
    disc(f, x, y, 2.3, 0., 0., [[0.20, 0.21, 0.21, 1.]; 2]);
}

fn knob(f: &mut Frame, x: f32, y: f32) {
    disc(
        f,
        x + 0.7,
        y + 1.,
        5.,
        0.,
        0.,
        [[0.005, 0.006, 0.007, 1.]; 2],
    );
    disc(f, x, y, 4.2, 0., 0., [[0.10, 0.11, 0.11, 1.]; 2]);
    ring(f, x, y, 3.5, 1., 0.14, 0.06);
    for dx in [-1.5, 0., 1.5] {
        f.line([x + dx, y - 2.], [x + dx, y + 2.], 0.6, FACE);
    }
}

/// The 172's attitude drum: its sky and ground.
const DRUM_SKY: Color = [0.09, 0.28, 0.36, 1.];
const DRUM_GROUND: Color = [0.27, 0.18, 0.105, 1.];

fn analogue_attitude(f: &mut Frame, t: &Telemetry) {
    let (x, y, r) = (168., 60., 38.);
    let pitch = t.pitch.to_degrees() as f32 * r / 35.;
    let (sin, cos) = (t.roll as f32).sin_cos();
    let point = |u: f32, v: f32| [x + cos * u + sin * v, y - sin * u + cos * v];
    disc(
        f,
        x,
        y,
        r,
        pitch,
        t.roll as f32,
        [DRUM_SKY, DRUM_GROUND],
    );
    for deg in (-20_i32..=20).step_by(5) {
        let h = pitch - deg as f32 * r / 35.;
        if h.abs() > r - 3. {
            continue;
        }
        let w = if deg == 0 {
            (r * r - h * h).sqrt() - 1.
        } else if deg % 10 == 0 {
            12.
        } else {
            6.
        };
        f.line(
            point(-w, h),
            point(w, h),
            if deg == 0 { 1.3 } else { 0.8 },
            WHITE,
        );
    }
    // The recessed drum moves behind a separate bank-scale carrier.
    f.put_kept("bank scale", &[], |f| {
        ring(f, x, y, 40., 5., 0.035, -0.02);
        for a in [-60_f32, -30., -20., -10., 0., 10., 20., 30., 60.] {
            radial(f, x, y, a, if a.abs() % 30. == 0. { 39. } else { 42. }, 46., 1.2, WHITE);
        }
    });
    let tip = polar(x, y, 38., -t.roll.to_degrees() as f32);
    for a in [-4., 4.] {
        f.line(
            tip,
            polar(x, y, 32., a - t.roll.to_degrees() as f32),
            1.1,
            WHITE,
        );
    }
}

/// What stands still over the attitude drum and its bank pointer.
fn attitude_bridge(f: &mut Frame) {
    let (x, y) = (168., 60.);
    // Fixed aircraft bridge floats above the drum and casts a small shadow.
    for (dy, color) in [(1.4, [0., 0., 0., 1.]), (0., [0.89, 0.78, 0.48, 1.])] {
        for sign in [-1., 1.] {
            f.line(
                [x + sign * 24., y + dy],
                [x + sign * 7., y + dy],
                2.5,
                color,
            );
            f.line(
                [x + sign * 7., y + dy],
                [x + sign * 3., y + 3. + dy],
                1.5,
                color,
            );
        }
        f.line([x - 2., y + dy], [x + 2., y + dy], 2., color);
    }
    f.rect(x - 9., y + 28., 18., 13., FACE);
    Face::Dial.centered(f, x, y + 26., 3.5, "VACUUM", [0.35, 0.37, 0.35, 1.]);
}

/// The ball in its glass, centred on (`x`, `y`).
fn slip_glass(f: &mut Frame, x: f32, y: f32, beta: f32) {
    slip_tube(f, x, y);
    slip_ball(f, x, y, beta);
    slip_lines(f, x, y);
}

/// The height of the glass's middle, `u` right of its centre.
fn slip_curve(y: f32, u: f32) -> f32 {
    y - u * u * 0.012
}

fn slip_ball(f: &mut Frame, x: f32, y: f32, beta: f32) {
    let u = (beta * 100.).clamp(-20., 20.);
    disc(f, x + u, slip_curve(y, u), 3.5, 0., 0., [FACE; 2]);
}

fn slip_tube(f: &mut Frame, x: f32, y: f32) {
    let curve = |u: f32| slip_curve(y, u);
    // The tube and its shadow are each one band: no seam between the
    // pieces of the curve.
    let band = |f: &mut Frame, dy: f32, width: f32, color: Color| {
        let side = |sign: f32, u: i32| {
            let u = u as f32;
            let (nx, ny) = (0.024 * u, 1.);
            let k = sign * width * 0.5 / nx.hypot(ny);
            [x + u + k * nx, curve(u) + dy + k * ny]
        };
        let corners: Vec<_> = (-24..=24).map(|u| side(-1., u)).chain((-24..=24).rev().map(|u| side(1., u))).collect();
        f.polygon(&corners, color);
    };
    band(f, 1., 9., [0., 0., 0., 1.]);
    band(f, 0., 7., [0.40, 0.43, 0.39, 1.]);
}

/// The glass's edges and its two marks, over the ball.
fn slip_lines(f: &mut Frame, x: f32, y: f32) {
    let curve = |u: f32| slip_curve(y, u);
    for u in -24..24 {
        let (a, b) = (u as f32, (u + 1) as f32);
        for (dy, color) in [(-3.5, WHITE), (3.5, [0.22, 0.24, 0.22, 1.])] {
            f.line(
                [x + a, curve(a) + dy],
                [x + b, curve(b) + dy],
                0.7,
                color,
            );
        }
    }
    for u in [-5_f32, 5.] {
        f.line(
            [x + u, curve(u) - 4.],
            [x + u, curve(u) + 4.],
            0.8,
            WHITE,
        );
    }
}

fn heading_card(f: &mut Frame, x: f32, y: f32, heading: f32) {
    f.rotated([x, y], -heading.to_radians(), |card| {
        for n in 0..72 {
            let a = n as f32 * 5.;
            radial(
                card,
                x,
                y,
                a,
                if n % 2 == 0 { 40. } else { 44. },
                46.,
                if n % 2 == 0 { 1.2 } else { 0.7 },
                WHITE,
            );
            if n % 6 == 0 {
                let label = match n {
                    0 => "N".into(),
                    18 => "E".into(),
                    36 => "S".into(),
                    54 => "W".into(),
                    _ => format!("{}", n / 2),
                };
                card.rotated([x, y], a.to_radians(), |legend| {
                    Face::Dial.centered(legend, x, y - 40., 8.5, &label, WHITE);
                });
            }
        }
    });
    for (offset, color) in [(1., [0., 0., 0., 1.]), (0., WHITE)] {
        let points = [
            [0., -20.],
            [2., -5.],
            [17., 6.],
            [17., 10.],
            [2., 5.],
            [2., 15.],
            [8., 20.],
            [8., 22.],
            [0., 19.],
            [-8., 22.],
            [-8., 20.],
            [-2., 15.],
            [-2., 5.],
            [-17., 10.],
            [-17., 6.],
            [-2., -5.],
            [0., -20.],
        ];
        for edge in points.windows(2) {
            f.line(
                [x + edge[0][0] + offset, y + edge[0][1] + offset],
                [x + edge[1][0] + offset, y + edge[1][1] + offset],
                1.,
                color,
            );
        }
    }
    f.line([x, y - 47.], [x - 3., y - 42.], 1.4, GOLD);
    f.line([x - 3., y - 42.], [x + 3., y - 42.], 1.4, GOLD);
    f.line([x + 3., y - 42.], [x, y - 47.], 1.4, GOLD);
}

/// A band along a scale of `radius`, between two angles, degrees.
fn arc(f: &mut Frame, x: f32, y: f32, radius: f32, (from, to): (f32, f32), color: Color) {
    let n = ((to - from).abs() / 4.).ceil().max(1.) as i32;
    let at = |i: i32| polar(x, y, radius, from + (to - from) * i as f32 / n as f32);
    for i in 0..n {
        f.line(at(i), at(i + 1), 2.6, color);
    }
}

/// Where a turn needle points, degrees: 20 for a turn in two minutes.
fn turn_needle(t: &Telemetry, omega: glam::DVec3) -> f32 {
    let rate = (omega.y * t.roll.sin() + omega.z * t.roll.cos()) / t.pitch.cos().abs().max(0.01);
    (rate.to_degrees() as f32 / 3.).clamp(-2., 2.) * 20.
}

/// The scale of the Corsair's needle and ball turn indicator, under its needle.
fn corsair_turn_scale(f: &mut Frame) {
    for (angle, mark) in [(-20., "L"), (0., ""), (20., "R")] {
        radial(f, 60., 174., angle, 33., 41., 2., WHITE);
        let [x, y] = polar(60., 174., 41., angle * 2.);
        Face::Dial.centered(f, x, y - 4., 8., mark, WHITE);
    }
}

/// What the Corsair's turn needle and directional gyro have over them.
fn corsair_labels(f: &mut Frame) {
    disc(f, 60., 174., 4., 0., 0., [WHITE; 2]);
    Face::Dial.centered(f, 42., 159., 6., "2", WHITE);
    Face::Dial.centered(f, 78., 159., 6., "MIN", WHITE);
    Face::Dial.centered(f, 168., 139., 6., "DIRECTION", WHITE);
    knob(f, 168., 196.);
}

/// A heading on a horizontal drum in a window centred on (`x`, `y`).
fn drum(f: &mut Frame, x: f32, y: f32, heading: f32) {
    let (middle, top) = (x, y - 15.);
    f.rect(middle - 39., top, 78., 30., [0.055, 0.055, 0.048, 1.]);
    // Work in unwrapped five-degree divisions to scroll smoothly through north.
    let centre = heading / 5.;
    for i in centre.floor() as i32 - 6..=centre.ceil() as i32 + 6 {
        let x = middle + (i as f32 - centre) * 6.;
        if (x - middle).abs() > 38. {
            continue;
        }
        let major = i % 6 == 0;
        f.line([x, top + 1.], [x, top + if major { 10. } else { 6. }], 1., WHITE);
        if major && (x - middle).abs() < 32. {
            let label = match i.rem_euclid(72) {
                0 => "N".into(),
                18 => "E".into(),
                36 => "S".into(),
                54 => "W".into(),
                n => (n / 2).to_string(),
            };
            Face::Dial.centered(f, x, top + 13., 10., &label, WHITE);
        }
    }
    f.polygon(&[[middle - 4., top - 4.], [middle + 4., top - 4.], [middle, top + 5.]], GOLD);
}

/// An altimeter for a height, m, whose window is `window` right of its centre.
fn altimeter(f: &mut Frame, x: f32, y: f32, altitude: f64, window: f32) {
    altimeter_scale(f, x, y, window);
    altimeter_hands(f, x, y, altitude);
}

fn altimeter_scale(f: &mut Frame, x: f32, y: f32, window: f32) {
    for n in 0..50 {
        radial(
            f,
            x,
            y,
            n as f32 * 7.2,
            if n % 5 == 0 { 40. } else { 44. },
            46.,
            if n % 5 == 0 { 1.5 } else { 0.7 },
            WHITE,
        );
        if n % 5 == 0 {
            let [tx, ty] = polar(x, y, 34., n as f32 * 7.2);
            Face::Dial.centered(f, tx, ty - 4., 9., &format!("{}", n / 5), WHITE);
        }
    }
    Face::Dial.centered(f, x - 11., y - 12., 6., "ALT", WHITE);
    Face::Dial.centered(f, x, y + 17., 5., "FEET", WHITE);
    // Recessed standard-pressure reference, not an adjustable pressure control.
    let left = x + window;
    f.rect(left, y - 3., 19., 12., [0.003, 0.004, 0.004, 1.]);
    Face::Dial.centered(f, left + 9.5, y, 4.5, "29.92", WHITE);
    f.line([left, y - 3.], [left + 19., y - 3.], 1., [0.09, 0.10, 0.10, 1.]);
}

fn altimeter_hands(f: &mut Frame, x: f32, y: f32, altitude: f64) {
    let feet = (altitude * 3.28084) as f32;
    for (offset, color) in [(1., [0., 0., 0., 1.]), (0., WHITE)] {
        let (x, y, a) = (x + offset, y + offset, feet * 0.036);
        radial(f, x, y, a, 0., 13., 2., color);
        let [bx, by] = polar(x, y, 12., a);
        hand(f, bx, by, a, 13., 6., color);
    }
    let a = feet * 0.0036;
    radial(f, x, y, a, 0., 39., 0.65, WHITE);
    let tip = polar(x, y, 45., a);
    let left = polar(x, y, 39., a - 3.);
    let right = polar(x, y, 39., a + 3.);
    for (start, end) in [(tip, left), (left, right), (right, tip)] {
        f.line(start, end, 0.8, WHITE);
    }
    pointer(f, x, y, feet * 0.36, 38.);
}

/// A vertical speed indicator: `limit` marks each way, `increment` between
/// their figures, the unit under them, and thousands of feet a minute at the
/// ends; UP and DN are `side` left of its centre.
fn climb_dial(f: &mut Frame, x: f32, y: f32, climb: f64, scale: (i32, i32, &str, f32), side: f32) {
    climb_scale(f, x, y, scale, side);
    climb_hand(f, x, y, climb, scale.3);
}

fn climb_hand(f: &mut Frame, x: f32, y: f32, climb: f64, full_scale: f32) {
    let vsi = (climb * 196.8504 / 1000.) as f32;
    pointer(f, x, y, -90. + (vsi / full_scale).clamp(-1., 1.) * 160., 39.);
}

fn climb_scale(f: &mut Frame, x: f32, y: f32, (limit, increment, unit, _): (i32, i32, &str, f32), side: f32) {
    let step = 160. / limit as f32;
    for n in -limit..=limit {
        let a = -90. + n as f32 * step;
        radial(f, x, y, a, 42., 46., 1.5, WHITE);
        let [tx, ty] = polar(x, y, 32., a);
        Face::Dial.centered(f, tx, ty - 4., 8., &format!("{}", n.abs() * increment), WHITE);
    }
    Face::Dial.centered(f, x, y - 17., 6., "VSI", WHITE);
    Face::Dial.centered(f, x, y + 16., 5.5, unit, WHITE);
    Face::Dial.centered(f, x - side, y - 11., 4.5, "UP", WHITE);
    Face::Dial.centered(f, x - side, y + 10., 4.5, "DN", WHITE);
    for n in -5 * limit..=5 * limit {
        if n % 5 != 0 {
            radial(f, x, y, -90. + n as f32 * (step / 5.), 44., 46., 0.7, WHITE);
        }
    }
}

/// Where the six round instruments are.
const SIX: [(f32, f32); 6] = [(60., 60.), (168., 60.), (276., 60.), (60., 168.), (168., 168.), (276., 168.)];

/// Six round instruments. `marks` are the airspeed dial's of a light aircraft;
/// without them the dials are the Corsair's. What stands still is kept
/// (`Frame::put_kept`): what is under every hand, and what is over them. No
/// instrument reaches into another, so it may be drawn for all at once.
fn six_pack(f: &mut Frame, t: &Telemetry, omega: glam::DVec3, marks: Option<&AirspeedMarks>) {
    let corsair = marks.is_none();
    let speed = if corsair {
        Dial { start: -150., sweep: 300., max: 400., steps: 8, label: "KNOTS" }
    } else {
        Dial { start: -25., sweep: 350., max: 200., steps: 20, label: "KNOTS" }
    };
    // Give the Corsair room for its full-power climb.
    let climb = if corsair { (5_i32, 1, "1000 FPM", 5.) } else { (4, 5, "100 FPM", 2.) };
    let figures = marks.map_or([0; 5], |m| [m.white[0], m.white[1], m.green[0], m.green[1], m.red]);
    f.put_kept("six pack under", &figures, |f| {
        if corsair {
            corsair_board(f);
        }
        for (x, y) in SIX {
            disc(f, x, y, 52., 0., 0., [FACE; 2]);
        }
        dial_scale(f, 60., 60., speed);
        if let Some(marks) = marks {
            airspeed_arcs(f, marks);
        }
        altimeter_scale(f, 276., 60., if corsair { 8. } else { 17. });
        if corsair {
            corsair_turn_scale(f);
        } else {
            for a in [-110., -90., 90., 110.] {
                radial(f, 60., 158., a, 34., 43., 2., WHITE);
            }
            Face::Dial.centered(f, 60., 137., 6., "TURN", WHITE);
            Face::Dial.centered(f, 60., 173., 7., "2 MIN", WHITE);
        }
        slip_tube(f, 60., 193.);
        climb_scale(f, 276., 168., climb, if corsair { 20. } else { 31. });
    });
    speed.pointer(f, 60., 60., (t.ias * 1.943844).clamp(0., speed.max as f64) as f32);
    analogue_attitude(f, t);
    altimeter_hands(f, 276., 60., t.altitude);
    let bank = turn_needle(t, omega);
    let heading = t.heading.to_degrees() as f32;
    if corsair {
        radial(f, 60., 174., bank, -4., 38., 2.6, WHITE);
        drum(f, 168., 168., heading);
    } else {
        radial(f, 60., 158., 90. + bank, -30., 30., 2.7, WHITE);
        radial(f, 60., 158., bank, 0., 10., 2., WHITE);
        radial(f, 60., 158., 90. + bank, -6., 6., 4., WHITE);
        heading_card(f, 168., 168., heading);
    }
    slip_ball(f, 60., 193., t.beta as f32);
    climb_hand(f, 276., 168., t.vertical_speed, climb.3);
    f.put_kept("six pack over", &[u32::from(corsair)], |f| {
        attitude_bridge(f);
        if corsair {
            corsair_labels(f);
        }
        slip_lines(f, 60., 193.);
        for (x, y) in SIX {
            instrument_mount(f, x, y);
        }
        for (x, y) in [(24., 98.), (168., 102.), (238., 100.), (132., 208.)] {
            knob(f, x, y);
        }
    });
}

/// The arcs of a light aircraft's airspeed dial, and its red line.
fn airspeed_arcs(f: &mut Frame, marks: &AirspeedMarks) {
    for (low, high, r, color) in [
        (marks.white[0], marks.white[1], 42., WHITE),
        (marks.green[0], marks.green[1], 45., [0.16, 0.72, 0.34, 1.]),
        (marks.green[1], marks.red, 45., GOLD),
    ] {
        for k in low..high {
            f.line(polar(60., 60., r, airspeed_angle(k as f32)), polar(60., 60., r, airspeed_angle((k + 1) as f32)), 2., color);
        }
    }
    radial(f, 60., 60., airspeed_angle(marks.red as f32), 42., 47., 3., [0.95, 0.16, 0.12, 1.]);
}

/// The Corsair's board, and its rim.
fn corsair_board(f: &mut Frame) {
    let rim = [[-8., 66.], [0., 33.], [13., 14.], [34., 4.], [82., 0.],
               [254., 0.], [302., 4.], [323., 14.], [336., 33.], [344., 66.]];
    let mut outline = rim.to_vec();
    outline.extend([[344., 262.], [-8., 262.]]);
    f.polygon(&outline, [0.011, 0.015, 0.013, 1.]);
    for edge in rim.windows(2) {
        f.line(edge[0], edge[1], 4., [0.044, 0.049, 0.041, 1.]);
    }
}

// A path relative to this file: the same in the app and in its own test crate.
#[path = "instruments/helicopter.rs"]
mod helicopter;
#[path = "instruments/jet.rs"]
mod jet;
#[path = "instruments/light_glass.rs"]
mod light_glass;
#[path = "instruments/metric_fighter.rs"]
mod metric_fighter;
#[path = "instruments/pc21.rs"]
mod pc21;
#[path = "instruments/transport.rs"]
mod transport;

/// What the panel shows, and so which code draws it
/// (`draw`). An airframe file's `panel.kind` names one
/// in snake case. Each kind has fixed dial ranges, and all but the
/// airspeed marks of `SixPack` and `LightGlass` are fixed too: another aircraft may use a
/// kind only if they are also its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelKind {
    /// Six round instruments of a light aircraft, with a 200 kt airspeed
    /// dial that carries the panel's `airspeed` marks.
    SixPack,
    /// Six round instruments of a 1940s fighter: a 400 kt airspeed
    /// dial, a needle-and-ball turn indicator and a drum directional gyro.
    FighterSixPack,
    /// Three displays of a tandem turboprop trainer.
    Glass,
    /// Round instruments of a 1960s jet trainer: an 800 kt airspeed dial
    /// with a Mach window, and gauges for two engines.
    Jet,
    /// Five displays of a transport with two pilots and two turbofans.
    Transport,
    /// Two displays of a light aircraft with one piston engine. The speed
    /// tape carries the panel's `airspeed` marks.
    LightGlass,
    /// Six round instruments of a light helicopter with a piston engine, and
    /// its lamps. It has no attitude indicator. The panel's `helicopter` marks.
    Helicopter,
    /// Seven round instruments of a German fighter of 1940, with metric units.
    /// It has no attitude indicator. The panel's `metric_fighter` marks.
    MetricFighter,
}

/// The attitude indicator's face, for a test of what covers it.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct AttitudeFacePlace {
    /// The pilot's eye in the model's axes, m: the model's `pilot_eye`.
    pub eye: [f32; 3],
    /// The face's centre, panel pixels.
    pub centre: [f32; 2],
    /// The face's radius, panel pixels.
    pub radius: f32,
}

/// The marks of a light aircraft's airspeed dial (14 CFR 23.1545), knots
/// indicated. The yellow arc runs from the green one to the red line.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct AirspeedMarks {
    /// The flap range.
    pub white: [u32; 2],
    /// The normal range.
    pub green: [u32; 2],
    /// The never-exceed speed.
    pub red: u32,
}

/// A cockpit panel: an airframe file's `[panel]`, as the list of aircraft
/// has it (tools/aircraft/manifest.py).
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Panel {
    pub kind: PanelKind,
    /// Width and height, panel pixels.
    pub size: (u32, u32),
    /// The panel's centre in the model's axes, m.
    pub centre: [f32; 3],
    /// Metres for each panel pixel.
    pub scale: f32,
    /// None where the panel has no attitude indicator.
    pub face: Option<AttitudeFacePlace>,
    /// The marks of `PanelKind::Transport`, which has them always (tools/aircraft/manifest.py).
    pub transport: Option<transport::Marks>,
    /// The marks of `PanelKind::Helicopter`, which has them always.
    pub helicopter: Option<helicopter::Marks>,
    /// The marks of `PanelKind::MetricFighter`, which has them always.
    pub metric_fighter: Option<metric_fighter::Marks>,
    /// What the airspeed dial of a `SixPack` and the tape of a `LightGlass` are marked with.
    pub airspeed: Option<AirspeedMarks>,
}

/// What a display with a map says beside it (`draw`'s `map`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Page {
    /// The compass rose's range, nautical miles, and whether there is a
    /// longer and a shorter one.
    pub range: f64,
    pub longer: bool,
    pub shorter: bool,
    /// The track over the ground, true, rad; None at a standstill.
    pub track: Option<f64>,
    /// How far the end of the route's active leg is, m, and how long, s.
    pub next: Option<(f64, f64)>,
}

/// How wide a display's map is, panel pixels.
pub const MAP_WIDTH: f32 = pc21::MAP[2];

/// Where the display has something over its map: rectangles from the map's
/// corner, panel pixels, the last two only with a route.
pub const MAP_BOXES: [[f32; 4]; 7] = pc21::BOXES;

impl Panel {
    /// The rectangle of the panel (x, y, width, height, panel pixels) that a
    /// map has.
    pub fn map(&self) -> Option<[f32; 4]> {
        match self.kind {
            PanelKind::Glass => Some(pc21::MAP),
            PanelKind::SixPack | PanelKind::FighterSixPack | PanelKind::Jet | PanelKind::Transport | PanelKind::LightGlass | PanelKind::Helicopter | PanelKind::MetricFighter => None,
        }
    }
}

/// Draws the map on a rectangle (x, y, width, height, panel pixels) of a
/// panel's display, and says what goes beside it; None where there is none.
pub type Map<'a> = dyn FnMut(&mut Frame, [f32; 4]) -> Option<Page> + 'a;

/// What the displays show of the autopilot and the autothrottle: the words
/// of their modes, and the values selected.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Automatics {
    /// What fly now: the thrust, the bank and the climb; "" for none.
    pub modes: [&'static str; 3],
    /// What takes over by itself.
    pub armed: &'static str,
    /// The vertical mode does not do what is selected.
    pub short: bool,
    /// m/s indicated, m above sea level, and rad.
    pub speed: Option<f64>,
    pub altitude: Option<f64>,
    pub heading: Option<f64>,
}

impl Automatics {
    /// The words about (`x`, `y`), a column of `width` to each: green, white
    /// for what is armed, and amber.
    fn draw(&self, f: &mut Frame, x: f32, y: f32, width: f32, height: f32) {
        let [thrust, lateral, vertical] = self.modes;
        let vertical_color = if self.short { GOLD } else { transport::GREEN };
        for (i, (word, color)) in [(thrust, transport::GREEN), (lateral, transport::GREEN), (vertical, vertical_color), (self.armed, WHITE)].into_iter().enumerate() {
            if !word.is_empty() {
                transport::fitted(f, x + (i as f32 - 1.5) * width, y, width - 5., height, word, color);
            }
        }
    }
}

/// Draws an aircraft's cockpit panel.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    placed: &Panel,
    t: &Telemetry,
    automatics: &Automatics,
    drive: Option<&sim::telemetry::Drive>,
    omega: glam::DVec3,
    eye: glam::Vec3,
    rotation: glam::Quat,
    fov: f32,
    map: &mut Map,
) {
    let Panel { kind, size, scale, .. } = *placed;
    let origin = glam::Vec3::from_array(placed.centre);
    let mut panel = Frame::new(size, false);
    match kind {
        PanelKind::SixPack => six_pack(&mut panel, t, omega, Some(&placed.airspeed.expect("a six pack has airspeed marks"))),
        PanelKind::FighterSixPack => six_pack(&mut panel, t, omega, None),
        PanelKind::Glass => {
            // The rounded shroud in the tandem cockpit sits behind all three bezels.
            let (cx, half) = (113., 400.);
            for i in 0..24 {
                let y = i as f32 / 24.;
                let w = half * (1. - (1. - y) * (1. - y)).sqrt();
                panel.rect(
                    cx - w,
                    -24. + 2. * i as f32,
                    2. * w,
                    2.1,
                    [0.11, 0.12, 0.13, 1.],
                );
            }
            panel.rect(cx - half, 24., 2. * half, 490., [0.11, 0.12, 0.13, 1.]);
            // No map is made for a display that the picture does not show.
            let shows = frame.shows_panel(size, pc21::MAP, origin - eye, rotation, scale, fov);
            pc21::draw(&mut panel, t, automatics, &mut |f, rect| if shows { map(f, rect) } else { None });
        }
        PanelKind::Jet => jet::draw(&mut panel, t, omega),
        PanelKind::Transport => transport::draw(&mut panel, t, automatics, placed.transport.as_ref().expect("a transport's marks")),
        PanelKind::LightGlass => light_glass::draw(&mut panel, t, automatics, placed.airspeed.as_ref().expect("a light glass panel has airspeed marks")),
        PanelKind::Helicopter => helicopter::draw(&mut panel, t, drive.expect("a helicopter's drive"), placed.helicopter.as_ref().expect("a helicopter's marks")),
        PanelKind::MetricFighter => metric_fighter::draw(&mut panel, t, omega, drive.expect("a piston engine's drive"), placed.metric_fighter.as_ref().expect("a metric fighter's marks")),
    }
    frame.project_panel(panel, origin - eye, rotation, scale, fov);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An attitude face, for a test of what covers it: the aircraft, its
    /// pilot's eye (m, in the model's axes), the face's centre and radius in
    /// panel pixels, and its sky and ground colours.
    struct AttitudeFace {
        aircraft: String,
        panel: Panel,
        colors: [Color; 2],
    }

    /// The attitude face of each aircraft with a panel, from the build's list.
    fn faces() -> Vec<AttitudeFace> {
        #[derive(serde::Deserialize)]
        struct Entry {
            id: String,
            panel: Option<Panel>,
        }
        let list: Vec<Entry> = serde_json::from_str(&std::fs::read_to_string("assets/aircraft/aircraft.json").unwrap()).unwrap();
        let face = |aircraft: Entry| {
            let panel = aircraft.panel.filter(|panel| panel.face.is_some())?;
            let colors = match panel.kind {
                PanelKind::SixPack | PanelKind::FighterSixPack => [DRUM_SKY, DRUM_GROUND],
                PanelKind::Glass => [SKY, pc21::GROUND],
                PanelKind::Jet => jet::SPHERE,
                PanelKind::Transport | PanelKind::LightGlass => [SKY, transport::GROUND],
                PanelKind::Helicopter | PanelKind::MetricFighter => return None,
            };
            Some(AttitudeFace { aircraft: aircraft.id, panel, colors })
        };
        list.into_iter().filter_map(face).collect()
    }

    /// The cockpit camera's vertical field of view (`scene::camera`).
    const COCKPIT_FOV: f32 = 70. * std::f32::consts::PI / 180.;

    /// A picture's telemetry at `pitch` and `roll`, degrees, in level
    /// cruise.
    fn cruise(pitch: f64, roll: f64) -> Telemetry {
        Telemetry {
            lat: 0.,
            lon: 0.,
            ias: 60.,
            tas: 60.,
            mach: 0.2,
            altitude: 300.,
            height: 300.,
            vertical_speed: 0.,
            ground_speed: 60.,
            heading: 1.,
            pitch: pitch.to_radians(),
            roll: roll.to_radians(),
            alpha: 0.,
            beta: 0.,
            rpm: 2000.,
            jets: [None; sim::jet::MAX_JETS],
            flap: 0.,
            flap_angle: 0.,
            gear: None,
            airbrake: None,
            attached: 1.,
            stalled: false,
            on_ground: false,
            fuel: Default::default(),
            fuel_low: false,
            fuel_out: false,
            strain: Default::default(),
            aileron_trim: false,
            rudder_trim: false,
            rotor: None,
        }
    }

    impl AttitudeFace {
        fn place(&self) -> AttitudeFacePlace {
            self.panel.face.unwrap()
        }

        fn eye(&self) -> glam::Vec3 {
            glam::Vec3::from_array(self.place().eye)
        }

        /// The panel as the cockpit camera, looking ahead, draws it in a
        /// picture of `size` pixels, at `pitch` and `roll`, degrees.
        fn panel(&self, size: (u32, u32), pitch: f64, roll: f64) -> Frame {
            let mut frame = Frame::new(size, false);
            draw(&mut frame, &self.panel, &cruise(pitch, roll), &Automatics::default(), None, glam::DVec3::ZERO, self.eye(), glam::Quat::IDENTITY, COCKPIT_FOV, &mut |_, _| None);
            frame
        }

        /// Where that picture has a panel pixel, in device pixels: by the
        /// program's own projection.
        fn seen(&self, size: (u32, u32), at: [f32; 2]) -> [f64; 2] {
            let Panel { size: panel_size, scale, .. } = self.panel;
            let origin = glam::Vec3::from_array(self.panel.centre);
            let mut panel = Frame::new(panel_size, false);
            panel.rect(at[0], at[1], 0., 0., WHITE);
            let mut frame = Frame::new(size, false);
            frame.project_panel(panel, origin - self.eye(), glam::Quat::IDENTITY, scale, COCKPIT_FOV);
            let [x, y, w] = frame.triangles()[0].0[0];
            [((x / w + 1.) * 0.5 * size.0 as f32) as f64, ((1. - y / w) * 0.5 * size.1 as f32) as f64]
        }

        /// The face's centre and radius in that picture, device pixels.
        fn circle(&self, size: (u32, u32)) -> ([f64; 2], f64) {
            let centre = self.seen(size, self.place().centre);
            let edge = self.seen(size, [self.place().centre[0] + self.place().radius, self.place().centre[1]]);
            (centre, edge[0] - centre[0])
        }

        /// The device pixels whose centres are more than `inset` device
        /// pixels within the face's circle.
        fn pixels(&self, size: (u32, u32), inset: f64) -> Vec<[u32; 2]> {
            let (centre, radius) = self.circle(size);
            let radius = radius - inset;
            let (x0, x1) = ((centre[0] - radius).floor() as u32, (centre[0] + radius).ceil() as u32);
            let (y0, y1) = ((centre[1] - radius).floor() as u32, (centre[1] + radius).ceil() as u32);
            (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| [x, y]))
                .filter(|&[x, y]| (x as f64 + 0.5 - centre[0]).hypot(y as f64 + 0.5 - centre[1]) < radius)
                .collect()
        }
    }

    /// The Steam Deck's screen, and a television at 1080p and 4K.
    const SIZES: [(u32, u32); 3] = [(1280, 800), (1920, 1080), (3840, 2160)];

    /// A clip position in device pixels, snapped to the 1/256 pixel grid
    /// of a GPU's rasteriser.
    fn device(p: [f32; 3], size: (u32, u32)) -> [f64; 2] {
        let snap = |v: f32| (v as f64 * 256.).round() / 256.;
        [snap((p[0] / p[2] + 1.) * 0.5 * size.0 as f32), snap((1. - p[1] / p[2]) * 0.5 * size.1 as f32)]
    }

    /// The pixels of `face` that no sky or ground triangle covers, at
    /// `pitch` and `roll`, degrees. A pixel centre on a triangle's edge
    /// counts as covered: the GPU's fill rule gives it to one of the
    /// two triangles on a shared edge. `pixels` are the face's in a
    /// picture of `size`.
    fn gaps(face: &AttitudeFace, pixels: &[[u32; 2]], size: (u32, u32), pitch: f64, roll: f64) -> usize {
        let [left, top] = pixels.iter().fold([u32::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
        let side = pixels.iter().map(|p| (p[0] - left).max(p[1] - top)).max().unwrap() as i64 + 1;
        let (left, top) = (left as i64, top as i64);
        let mut covered = vec![false; (side * side) as usize];
        for (corners, color) in face.panel(size, pitch, roll).triangles() {
            if !face.colors.contains(&color) {
                continue;
            }
            let [a, b, c] = corners.map(|p| device(p, size));
            let edge = |p: [f64; 2], q: [f64; 2], s: [f64; 2]| (q[0] - p[0]) * (s[1] - p[1]) - (q[1] - p[1]) * (s[0] - p[0]);
            let area = edge(a, b, c);
            if area == 0. {
                continue;
            }
            let (x0, x1) = (a[0].min(b[0]).min(c[0]).floor() as i64, a[0].max(b[0]).max(c[0]).ceil() as i64);
            let (y0, y1) = (a[1].min(b[1]).min(c[1]).floor() as i64, a[1].max(b[1]).max(c[1]).ceil() as i64);
            for py in y0.max(top)..y1.min(top + side) {
                // Only the row's part between the triangle's edges, a pixel
                // wider: most of a thin triangle's box is outside it.
                let y = py as f64 + 0.5;
                let across = |p: [f64; 2], q: [f64; 2]| {
                    let v = (y - p[1]) / (q[1] - p[1]);
                    (0. ..=1.).contains(&v).then_some(p[0] + v * (q[0] - p[0]))
                };
                let (from, to) = [across(a, b), across(b, c), across(c, a)].into_iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, r), x| (l.min(x), r.max(x)));
                if from > to {
                    continue;
                }
                for px in x0.max(left).max(from as i64 - 1)..x1.min(left + side).min(to as i64 + 2) {
                    let s = [px as f64 + 0.5, py as f64 + 0.5];
                    if [edge(a, b, s), edge(b, c, s), edge(c, a, s)].iter().all(|e| e * area.signum() >= 0.) {
                        covered[((py - top) * side + px - left) as usize] = true;
                    }
                }
            }
        }
        pixels.iter().filter(|p| !covered[((p[1] as i64 - top) * side + p[0] as i64 - left) as usize]).count()
    }

    /// The attitude faces' sky and ground cover every device pixel of
    /// the face at every bank, each half degree, at a few pitches,
    /// upright and inverted, on the Deck's screen and on a television.
    #[test]
    fn attitude_fills_leave_no_gap() {
        let faces = faces();
        let cases: Vec<(&AttitudeFace, (u32, u32), f64)> =
            faces.iter().flat_map(|face| SIZES.into_iter().flat_map(move |size| [-60., -7.3, 0., 3.1, 45., 89.].map(|pitch| (face, size, pitch)))).collect();
        let found = laps::parallel::map_singly(&cases, |_, &(face, size, pitch)| {
            let pixels = face.pixels(size, 0.05);
            let (mut total, mut worst) = (0, (0, 0.));
            for step in -360..=360 {
                let roll = step as f64 * 0.5;
                let n = gaps(face, &pixels, size, pitch, roll);
                total += n;
                if n > worst.0 {
                    worst = (n, roll);
                }
            }
            (total > 0).then(|| format!("{} {}x{} pitch {pitch}: {total} gap pixels, most {} at bank {}", face.aircraft, size.0, size.1, worst.0, worst.1))
        });
        let found: Vec<String> = found.into_iter().flatten().collect();
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
