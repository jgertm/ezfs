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
    let first = if label == "KNOTS" { 4 } else { 0 };
    for i in first * 5..steps * 5 {
        if i % 5 != 0 {
            radial(f, x, y, start + i as f32 * sweep / (steps * 5) as f32,
                45., 48., 0.65, WHITE);
        }
    }
    for i in first..=steps {
        let k = i as f32 / steps as f32;
        let a = start + k * sweep;
        radial(f, x, y, a, 43., 48., 2., WHITE);
        if (steps == 10 || i % 2 == 0) && !(i == steps && sweep == 360.) {
            let [tx, ty] = polar(x, y, 34., a);
            Face::Dial.centered(f, tx, ty - 3., 7., &format!("{:.0}", k * max), WHITE);
        }
    }
    Face::Dial.centered(f, x, y + 16., 7., label, WHITE);
    pointer(f, x, y, start + sweep * value / max, 39.);
}

// Concentric machined lips, a recessed face and four flush panel screws.
// Rings use a fixed segment count rather than additional filled discs.
fn instrument_mount(f: &mut Frame, x: f32, y: f32) {
    for (r, width, color) in [
        (51., 3., [0.006, 0.008, 0.009, 1.]),
        (49.5, 1.5, [0.20, 0.21, 0.21, 1.]),
        (48., 2., [0.055, 0.060, 0.063, 1.]),
    ] {
        for n in 0..64 {
            f.line(polar(x, y, r, n as f32 * 5.625),
                polar(x, y, r, (n + 1) as f32 * 5.625), width, color);
        }
    }
    for dx in [-40., 40.] {
        for dy in [-40., 40.] {
            let (sx, sy) = (x + dx, y + dy);
            f.line([sx - 1.5, sy], [sx + 1.5, sy], 3., [0.25, 0.26, 0.26, 1.]);
            f.line([sx - 1., sy - 0.7], [sx + 1., sy + 0.7], 0.6, FACE);
        }
    }
}

fn pointer(f: &mut Frame, x: f32, y: f32, angle: f32, length: f32) {
    radial(f, x, y, angle, -7., length * 0.72, 2.7, WHITE);
    radial(f, x, y, angle, length * 0.72, length, 1.2, WHITE);
    f.line([x - 2., y], [x + 2., y], 4., [0.31, 0.32, 0.31, 1.]);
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
    // 172S POH figure 2-1. Offset the flap range inside the normal arc.
    let speed_angle = |k: f32| -25. + 350. * k / 200.;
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
    attitude(f, 168., 60., 46., t);
    // Stationary bank reference and the mechanical adjustment housing.
    f.line([168., 20.], [165., 25.], 1., WHITE);
    f.line([165., 25.], [171., 25.], 1., WHITE);
    f.line([171., 25.], [168., 20.], 1., WHITE);
    f.rect(161., 93., 14., 9., FACE);
    let feet = (t.altitude * 3.28084) as f32;
    dial(
        f,
        276.,
        60.,
        0.,
        360.,
        10.,
        10,
        feet.rem_euclid(1000.) / 100.,
        "ALT FT",
    );
    radial(f, 276., 60., feet * 0.036, 0., 25., 5., WHITE);
    f.rect(262., 84., 28., 9., [0.065, 0.07, 0.07, 1.]);
    Face::Dial.centered(f, 276., 85., 6., &format!("{feet:.0}"), WHITE);

    let rate = (omega.y * t.roll.sin() + omega.z * t.roll.cos()) / t.pitch.cos().abs().max(0.01);
    let bank = (rate.to_degrees() as f32 / 3.).clamp(-2., 2.) * 20.;
    for a in [-110., -90., 90., 110.] {
        radial(f, 60., 158., a, 34., 43., 2., WHITE);
    }
    radial(f, 60., 158., 90. + bank, -30., 30., 4., WHITE);
    radial(f, 60., 158., bank, 0., 10., 3., WHITE);
    radial(f, 60., 158., 90. + bank, -6., 6., 6., WHITE);
    Face::Dial.centered(f, 60., 173., 7., "2 MIN", WHITE);
    Face::Dial.centered(f, 60., 138., 5., "TURN", WHITE);
    f.rect(36., 190., 48., 8., [0.50, 0.52, 0.47, 1.]);
    f.line([36., 190.], [84., 190.], 1., WHITE);
    f.line([36., 198.], [84., 198.], 1., WHITE);
    for x in [54., 66.] {
        f.line([x, 190.], [x, 198.], 1., WHITE);
    }
    disc(
        f,
        60. + (t.beta as f32 * 100.).clamp(-20., 20.),
        194.,
        4.,
        0.,
        0.,
        [FACE; 2],
    );

    let heading = t.heading.to_degrees() as f32;
    for n in 0..72 {
        if n % 2 != 0 {
            radial(f, 168., 168., n as f32 * 5. - heading, 44., 47., 0.7, WHITE);
        }
    }
    for n in 0..36 {
        let a = n as f32 * 10. - heading;
        radial(f, 168., 168., a, 42., 47., 2., WHITE);
        if n % 3 == 0 {
            let [x, y] = polar(168., 168., 32., a);
            Face::Dial.centered(f, x, y - 3., 8., &match n { 0 => "N".into(), 9 => "E".into(), 18 => "S".into(), 27 => "W".into(), _ => format!("{n}") }, WHITE);
        }
    }
    radial(f, 168., 168., 0., 39., 49., 4., GOLD);
    // Fixed miniature aircraft over the rotating compass card.
    f.line([168., 155.], [168., 184.], 2., WHITE);
    f.line([151., 168.], [185., 168.], 2., WHITE);
    f.line([161., 180.], [175., 180.], 2., WHITE);
    let vsi = (t.vertical_speed * 196.8504 / 1000.) as f32;
    for n in -4_i32..=4 {
        let a = -90. + n as f32 * 40.;
        radial(f, 276., 168., a, 42., 47., 2., WHITE);
        let [x, y] = polar(276., 168., 32., a);
        Face::Dial.centered(f, x, y - 3., 7., &format!("{}", n.abs() * 5), WHITE);
    }
    Face::Dial.centered(f, 276., 180., 5., "100 FT MIN", WHITE);
    Face::Dial.centered(f, 255., 154., 5., "UP", WHITE);
    Face::Dial.centered(f, 255., 179., 5., "DN", WHITE);
    for n in -20..=20 {
        if n % 5 != 0 {
            radial(f, 276., 168., -90. + n as f32 * 8., 44., 47., 0.7, WHITE);
        }
    }
    pointer(f, 276., 168., -90. + vsi.clamp(-2., 2.) * 80., 39.);
    for y in [60., 168.] {
        for x in [60., 168., 276.] {
            instrument_mount(f, x, y);
        }
    }
}

fn pfd(f: &mut Frame, t: &Telemetry) {
    // Three portrait LCDs. Each surround carries physical bezel keys.
    for x in [-245., 0., 245.] {
        f.rect(x - 5., -6., 236., 310., [0.055, 0.059, 0.064, 1.]);
        f.rect(x + 6., 6., 215., 285., FACE);
        for i in 0..5 {
            let y = 38. + 45. * i as f32;
            for edge in [x - 3., x + 223.] {
                f.rect(edge, y, 7., 13., [0.21, 0.22, 0.22, 1.]);
            }
        }
        if x != 0. {
            Face::Display.centered(f, x + 113., 130., 11., "MFD", WHITE);
            Face::Display.centered(f, x + 113., 149., 13., "INOP", GOLD);
        }
    }
    attitude(f, 113., 91., 67., t);
    for (x, value, step, label) in [
        (34., t.ias * 1.943844, 10., "KIAS"),
        (193., t.altitude * 3.28084, 100., "FT"),
    ] {
        Face::Display.centered(f, x, 17., 9., label, WHITE);
        for n in -2..=2 {
            let tick = (value / step).floor() + n as f64;
            let y = 91. + ((value / step - tick) * 26.) as f32;
            if y > 34. && y < 153. && tick >= 0. {
                Face::Display.centered(f, x, y - 4., 9., &format!("{:.0}", tick * step), WHITE);
            }
        }
        f.rect(x - 24., 82., 48., 18., FACE);
        Face::Display.centered(f, x, 85., 11., &format!("{value:.0}"), GOLD);
    }
    // Six-second altitude prediction, on the adjacent 100 ft tape scale.
    let climb = t.vertical_speed * 196.8504;
    f.line(
        [165., 91.],
        [165., 91. - (climb as f32 * 0.026).clamp(-60., 60.)],
        3.,
        [0.95, 0.25, 0.82, 1.],
    );
    Face::Display.centered(
        f,
        113.,
        162.,
        12.,
        &format!("HDG {:03} T", t.heading.to_degrees().round() as i32 % 360),
        WHITE,
    );
    Face::Display.centered(f, 113., 185., 10., &format!("VS {climb:+.0} FPM"), WHITE);
    // Heading-up compass rose. Only its upper arc is inside the display.
    let heading = t.heading.to_degrees() as f32;
    for deg in (0..360).step_by(5) {
        let a = (deg as f32 - heading + 180.).rem_euclid(360.) - 180.;
        if a.abs() > 61. {
            continue;
        }
        radial(
            f,
            113.,
            306.,
            a,
            92.,
            if deg % 10 == 0 { 100. } else { 96. },
            2.,
            WHITE,
        );
        if deg % 30 == 0 {
            let [x, y] = polar(113., 306., 80., a);
            Face::Display.centered(f, x, y - 4., 9., &format!("{:02}", deg / 10), WHITE);
        }
    }
    radial(f, 113., 306., 0., 102., 111., 3., GOLD);
}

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
        "pc21" => ((226, 300), glam::vec3(0., 1.005, 3.670), 0.00102),
        _ => return,
    };
    let mut panel = Frame::new(size, false);
    if id == "c172sp" {
        six_pack(&mut panel, t, omega);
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
        pfd(&mut panel, t);
    }
    frame.project_panel(panel, origin - eye, rotation, scale, fov);
}
