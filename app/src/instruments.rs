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
const GROUND: Color = [0.47, 0.24, 0.09, 1.0];

use render::ui::Font as Face;

fn polar(x: f32, y: f32, radius: f32, degrees: f32) -> [f32; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    [x + radius * s, y - radius * c]
}

fn radial(f: &mut Frame, x: f32, y: f32, angle: f32, a: f32, b: f32, width: f32, color: Color) {
    f.line(polar(x, y, a, angle), polar(x, y, b, angle), width, color);
}

// Parallel chords bound the horizon to its circular aperture, including inverted flight.
fn disc(f: &mut Frame, x: f32, y: f32, r: f32, pitch: f32, bank: f32, colors: [Color; 2]) {
    let (s, c) = bank.sin_cos();
    for row in -(r as i32)..r as i32 {
        let h = row as f32 + 0.5;
        let w = (r * r - h * h).max(0.).sqrt();
        let at = |u: f32| [x + c * u + s * h, y - s * u + c * h];
        f.line(at(-w), at(w), 1.15, colors[usize::from(h > pitch)]);
    }
}

fn attitude(f: &mut Frame, x: f32, y: f32, r: f32, t: &Telemetry) {
    let pitch = t.pitch.to_degrees() as f32 * r / 35.;
    disc(f, x, y, r, pitch, t.roll as f32, [SKY, GROUND]);
    let (s, c) = (t.roll as f32).sin_cos();
    for deg in [-20, -10, 0, 10, 20] {
        let h = pitch - deg as f32 * r / 35.;
        if h.abs() > r * 0.91 {
            continue;
        }
        let w = if deg == 0 {
            (r * r - h * h).sqrt()
        } else {
            r * 0.23
        };
        f.line(
            [x - c * w + s * h, y + s * w + c * h],
            [x + c * w + s * h, y - s * w + c * h],
            2.,
            WHITE,
        );
    }
    for angle in [-60., -30., -20., -10., 0., 10., 20., 30., 60.] {
        radial(
            f,
            x,
            y,
            angle - t.roll.to_degrees() as f32,
            r - 5.,
            r,
            1.5,
            WHITE,
        );
    }
    radial(f, x, y, 0., r - 10., r - 6., 3., GOLD);
    for sign in [-1., 1.] {
        f.line([x + sign * r * 0.48, y], [x + sign * r * 0.10, y], 3., GOLD);
    }
    f.rect(x - 2., y - 2., 4., 4., GOLD);
}

fn airspeed_angle(knots: f32) -> f32 {
    // The mechanical ASI scale is not uniformly spaced near the lower arc.
    let angles = [-25., 5., 45., 80., 115., 160., 205., 245., 280., 310., 335.];
    let index = (knots.clamp(0., 200.) / 20.).min(9.9999);
    let low = index.floor() as usize;
    angles[low] + (angles[low + 1] - angles[low]) * index.fract()
}

fn dial(
    f: &mut Frame,
    x: f32,
    y: f32,
    start: f32,
    sweep: f32,
    max: f32,
    steps: i32,
    value: f32,
    label: &str,
) {
    let angle = |fraction: f32| {
        if label == "KNOTS" {
            airspeed_angle(fraction * max)
        } else {
            start + fraction * sweep
        }
    };
    let first = if label == "KNOTS" { 4 } else { 0 };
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
        if (steps == 10 || i % 2 == 0) && !(i == steps && sweep == 360.) {
            let [tx, ty] = polar(x, y, 34., a);
            Face::Dial.centered(f, tx, ty - 4., 8.5, &format!("{:.0}", k * max), WHITE);
        }
    }
    Face::Dial.centered(f, x, y - 16., 7., label, WHITE);
    pointer(f, x, y, angle(value / max), 39.);
}

// Retaining lips, bevels and fasteners use directional shading to show relief.
fn ring(f: &mut Frame, x: f32, y: f32, r: f32, width: f32, light: f32, shade: f32) {
    for n in 0..72 {
        let a = n as f32 * 5.;
        let value = light + shade * (a.to_radians() - 0.65).cos();
        f.line(
            polar(x, y, r, a),
            polar(x, y, r, a + 5.),
            width,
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
        [[0.09, 0.28, 0.36, 1.], [0.27, 0.18, 0.105, 1.]],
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
    ring(f, x, y, 40., 5., 0.035, -0.02);
    for a in [-60_f32, -30., -20., -10., 0., 10., 20., 30., 60.] {
        radial(
            f,
            x,
            y,
            a,
            if a.abs() % 30. == 0. { 39. } else { 42. },
            46.,
            1.2,
            WHITE,
        );
    }
    let tip = polar(x, y, 38., -t.roll.to_degrees() as f32);
    for a in [-4., 4.] {
        f.line(
            tip,
            polar(x, y, 32., a - t.roll.to_degrees() as f32),
            1.1,
            WHITE,
        );
    }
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
    Face::Dial.centered(f, x, y + 30., 3.5, "VACUUM", [0.35, 0.37, 0.35, 1.]);
}

fn slip_glass(f: &mut Frame, beta: f32) {
    let curve = |u: f32| 193. - u * u * 0.012;
    for u in -24..24 {
        let (a, b) = (u as f32, (u + 1) as f32);
        f.line(
            [60. + a, curve(a) + 1.],
            [60. + b, curve(b) + 1.],
            9.,
            [0., 0., 0., 1.],
        );
        f.line(
            [60. + a, curve(a)],
            [60. + b, curve(b)],
            7.,
            [0.40, 0.43, 0.39, 1.],
        );
    }
    let u = (beta * 100.).clamp(-20., 20.);
    disc(f, 60. + u, curve(u), 3.5, 0., 0., [FACE; 2]);
    for u in -24..24 {
        let (a, b) = (u as f32, (u + 1) as f32);
        for (dy, color) in [(-3.5, WHITE), (3.5, [0.22, 0.24, 0.22, 1.])] {
            f.line(
                [60. + a, curve(a) + dy],
                [60. + b, curve(b) + dy],
                0.7,
                color,
            );
        }
    }
    for u in [-5_f32, 5.] {
        f.line(
            [60. + u, curve(u) - 4.],
            [60. + u, curve(u) + 4.],
            0.8,
            WHITE,
        );
    }
}

fn heading_card(f: &mut Frame, heading: f32) {
    f.rotated([168., 168.], -heading.to_radians(), |card| {
        for n in 0..72 {
            let a = n as f32 * 5.;
            radial(
                card,
                168.,
                168.,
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
                card.rotated([168., 168.], a.to_radians(), |legend| {
                    Face::Dial.centered(legend, 168., 128., 8.5, &label, WHITE);
                });
            }
        }
    });
    for (offset, color) in [(1., [0., 0., 0., 1.]), (0., WHITE)] {
        let points = [
            [168., 148.],
            [170., 163.],
            [185., 174.],
            [185., 178.],
            [170., 173.],
            [170., 183.],
            [176., 188.],
            [176., 190.],
            [168., 187.],
            [160., 190.],
            [160., 188.],
            [166., 183.],
            [166., 173.],
            [151., 178.],
            [151., 174.],
            [166., 163.],
            [168., 148.],
        ];
        for edge in points.windows(2) {
            f.line(
                [edge[0][0] + offset, edge[0][1] + offset],
                [edge[1][0] + offset, edge[1][1] + offset],
                1.,
                color,
            );
        }
    }
    f.line([168., 121.], [165., 126.], 1.4, GOLD);
    f.line([165., 126.], [171., 126.], 1.4, GOLD);
    f.line([171., 126.], [168., 121.], 1.4, GOLD);
}

fn six_pack(f: &mut Frame, t: &Telemetry, omega: glam::DVec3) {
    for y in [60., 168.] {
        for x in [60., 168., 276.] {
            disc(f, x, y, 52., 0., 0., [FACE; 2]);
        }
    }
    dial(
        f,
        60.,
        60.,
        -25.,
        350.,
        200.,
        20,
        (t.ias * 1.943844).clamp(0., 200.) as f32,
        "KNOTS",
    );
    let speed_angle = airspeed_angle;
    for (low, high, r, color) in [
        (40, 85, 42., WHITE),
        (48, 129, 45., [0.16, 0.72, 0.34, 1.]),
        (129, 163, 45., GOLD),
    ] {
        for k in low..high {
            f.line(
                polar(60., 60., r, speed_angle(k as f32)),
                polar(60., 60., r, speed_angle((k + 1) as f32)),
                2.,
                color,
            );
        }
    }
    radial(
        f,
        60.,
        60.,
        speed_angle(163.),
        42.,
        47.,
        3.,
        [0.95, 0.16, 0.12, 1.],
    );
    analogue_attitude(f, t);
    let feet = (t.altitude * 3.28084) as f32;
    for n in 0..50 {
        radial(
            f,
            276.,
            60.,
            n as f32 * 7.2,
            if n % 5 == 0 { 40. } else { 44. },
            46.,
            if n % 5 == 0 { 1.5 } else { 0.7 },
            WHITE,
        );
        if n % 5 == 0 {
            let [x, y] = polar(276., 60., 34., n as f32 * 7.2);
            Face::Dial.centered(f, x, y - 4., 9., &format!("{}", n / 5), WHITE);
        }
    }
    Face::Dial.centered(f, 265., 48., 6., "ALT", WHITE);
    Face::Dial.centered(f, 276., 77., 5., "FEET", WHITE);
    // Recessed standard-pressure reference, not an adjustable pressure control.
    f.rect(293., 57., 19., 12., [0.003, 0.004, 0.004, 1.]);
    Face::Dial.centered(f, 302.5, 60., 4.5, "29.92", WHITE);
    f.line([293., 57.], [312., 57.], 1., [0.09, 0.10, 0.10, 1.]);
    for (offset, color) in [(1., [0., 0., 0., 1.]), (0., WHITE)] {
        let (x, y, a) = (276. + offset, 60. + offset, feet * 0.036);
        radial(f, x, y, a, 0., 13., 2., color);
        let [bx, by] = polar(x, y, 12., a);
        hand(f, bx, by, a, 13., 6., color);
    }
    let a = feet * 0.0036;
    radial(f, 276., 60., a, 0., 39., 0.65, WHITE);
    let tip = polar(276., 60., 45., a);
    let left = polar(276., 60., 39., a - 3.);
    let right = polar(276., 60., 39., a + 3.);
    for (start, end) in [(tip, left), (left, right), (right, tip)] {
        f.line(start, end, 0.8, WHITE);
    }
    pointer(f, 276., 60., feet * 0.36, 38.);
    let rate = (omega.y * t.roll.sin() + omega.z * t.roll.cos()) / t.pitch.cos().abs().max(0.01);
    let bank = (rate.to_degrees() as f32 / 3.).clamp(-2., 2.) * 20.;
    for a in [-110., -90., 90., 110.] {
        radial(f, 60., 158., a, 34., 43., 2., WHITE);
    }
    radial(f, 60., 158., 90. + bank, -30., 30., 2.7, WHITE);
    radial(f, 60., 158., bank, 0., 10., 2., WHITE);
    radial(f, 60., 158., 90. + bank, -6., 6., 4., WHITE);
    Face::Dial.centered(f, 60., 137., 6., "TURN", WHITE);
    Face::Dial.centered(f, 60., 173., 7., "2 MIN", WHITE);
    slip_glass(f, t.beta as f32);
    heading_card(f, t.heading.to_degrees() as f32);
    let vsi = (t.vertical_speed * 196.8504 / 1000.) as f32;
    for n in -4_i32..=4 {
        let a = -90. + n as f32 * 40.;
        radial(f, 276., 168., a, 42., 46., 1.5, WHITE);
        let [x, y] = polar(276., 168., 32., a);
        Face::Dial.centered(f, x, y - 4., 8., &format!("{}", n.abs() * 5), WHITE);
    }
    Face::Dial.centered(f, 276., 151., 6., "VSI", WHITE);
    Face::Dial.centered(f, 276., 184., 5.5, "100 FPM", WHITE);
    Face::Dial.centered(f, 245., 157., 4.5, "UP", WHITE);
    Face::Dial.centered(f, 245., 178., 4.5, "DN", WHITE);
    for n in -20..=20 {
        if n % 5 != 0 {
            radial(f, 276., 168., -90. + n as f32 * 8., 44., 46., 0.7, WHITE);
        }
    }
    pointer(f, 276., 168., -90. + vsi.clamp(-2., 2.) * 80., 39.);
    for y in [60., 168.] {
        for x in [60., 168., 276.] {
            instrument_mount(f, x, y);
        }
    }
    for (x, y) in [(24., 98.), (168., 102.), (238., 100.), (132., 208.)] {
        knob(f, x, y);
    }
}

mod pc21;

pub fn draw(
    frame: &mut Frame,
    id: &str,
    t: &Telemetry,
    omega: glam::DVec3,
    eye: glam::Vec3,
    rotation: glam::Quat,
    fov: f32,
) {
    let (size, origin, scale) = match id {
        "c172sp" => ((336, 228), glam::vec3(-9.47, 4.85, 13.57) * 0.0254, 0.00118),
        "f5n" => ((320, 150), glam::vec3(0., 0.79, 3.46), 0.0015),
        "pc21" => ((226, 300), glam::vec3(0., 1.005, 3.670), 0.00102),
        _ => return,
    };
    let mut panel = Frame::new(size, false);
    if id == "c172sp" {
        six_pack(&mut panel, t, omega);
    } else if id == "f5n" {
        panel.rect(-4., -4., 328., 158., [0.12, 0.14, 0.15, 1.]);
        panel.rect(0., 0., 320., 150., FACE);
        pc21::attitude(&mut panel, 160., 68., 50., t);
        for (x, y, label, value) in [
            (52., 18., "KIAS", t.ias * 1.94384),
            (268., 18., "FT MSL", t.altitude / 0.3048),
            (52., 79., "HDG", t.heading.to_degrees()),
            (268., 79., "RPM PCT", 100. * t.jet_spool.unwrap_or(0.)),
        ] {
            Face::Display.centered(&mut panel, x, y, 10., label, WHITE);
            Face::Display.centered(&mut panel, x, y + 15., 19., &format!("{value:.0}"), WHITE);
        }
    } else {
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
        pc21::draw(&mut panel, t);
    }
    frame.project_panel(panel, origin - eye, rotation, scale, fov);
}
