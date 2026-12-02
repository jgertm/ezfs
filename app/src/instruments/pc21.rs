//! Presentation based on the Curtiss-Wright PC-21 cockpit photograph.
//! Retains ideal IAS, MSL altitude, true heading and vertical speed.
use super::{Color, FACE, Face, GOLD, WHITE, disc, polar, radial};
use render::ui::Frame;
use sim::Telemetry;

const CYAN: Color = [0.24, 0.68, 0.62, 1.];
const INK: Color = [0.82, 0.85, 0.78, 1.];

fn scale(f: &mut Frame, x: f32, y: f32, value: f32, maximum: f32, label: &str) {
    let major = if label == "FT" { 4 } else { 5 };
    let divisor = if label == "FT" { 100. } else { 1. };
    for n in 0..=20 {
        let a = -140. + n as f32 * 14.;
        radial(
            f,
            x,
            y,
            a,
            if n % major == 0 { 19. } else { 22. },
            24.,
            0.9,
            WHITE,
        );
        if n % major == 0 {
            let [tx, ty] = polar(x, y, 16., a);
            Face::Display.centered(
                f,
                tx,
                ty - 3.,
                6.,
                &format!("{:.0}", maximum * n as f32 / (20. * divisor)),
                INK,
            );
        }
    }
    radial(
        f,
        x,
        y,
        -140. + 280. * value.clamp(0., maximum) / maximum,
        6.,
        21.,
        1.2,
        WHITE,
    );
    f.rect(x - 18., y - 6., 36., 13., FACE);
    for sign in [-1., 1.] {
        f.line([x + sign * 18., y - 6.], [x + sign * 18., y + 7.], 0.7, INK);
    }
    Face::Display.centered(f, x, y - 3.5, 7.5, &format!("{value:.0}"), WHITE);
    Face::Display.centered(f, x, y + 12., 6., label, CYAN);
}

fn attitude(f: &mut Frame, x: f32, y: f32, r: f32, t: &Telemetry) {
    let pitch = t.pitch.to_degrees() as f32 * r / 35.;
    disc(
        f,
        x,
        y,
        r,
        pitch,
        t.roll as f32,
        [super::SKY, [0.32, 0.23, 0.11, 1.]],
    );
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
            1.,
            INK,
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
            0.8,
            INK,
        );
    }
    radial(f, x, y, 0., r - 10., r - 6., 1.6, GOLD);
    for sign in [-1., 1.] {
        f.line(
            [x + sign * r * 0.48, y],
            [x + sign * r * 0.10, y],
            1.6,
            GOLD,
        );
    }
    f.rect(x - 2., y - 2., 3., 3., GOLD);
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry) {
    // Portrait 6 x 8 inch screens, recessed glass, bevelled surrounds,
    // top/bottom softkeys and tall side keys visible in the supplier photo.
    for x in [-245., 0., 245.] {
        f.rect(x - 7., -8., 240., 316., [0.025, 0.029, 0.032, 1.]);
        f.rect(x - 5., -6., 236., 312., [0.19, 0.20, 0.21, 1.]);
        f.rect(x - 3., -4., 232., 308., [0.075, 0.080, 0.085, 1.]);
        f.rect(x + 10., 12., 206., 275., [0.007, 0.011, 0.010, 1.]);
        for i in 0..6 {
            for edge in [x - 1., x + 220.] {
                let y = 38. + 40. * i as f32;
                f.rect(edge, y, 7., 16., [0.025, 0.029, 0.032, 1.]);
                f.line(
                    [edge + 1., y + 2.],
                    [edge + 5., y + 2.],
                    0.8,
                    [0.32, 0.34, 0.35, 1.],
                );
                f.line([edge + 2., y + 8.], [edge + 5., y + 8.], 1., WHITE);
            }
        }
        for i in 0..5 {
            for y in [0., 293.] {
                let bx = x + 29. + i as f32 * 39.;
                f.rect(bx, y, 10., 8., [0.025, 0.029, 0.032, 1.]);
                f.line([bx + 5., y + 2.], [bx + 5., y + 6.], 0.8, WHITE);
            }
        }
        for sx in [x + 1., x + 225.] {
            for sy in [0., 298.] {
                disc(f, sx, sy, 2.5, 0., 0., [[0.38, 0.40, 0.41, 1.]; 2]);
                f.line([sx - 1.5, sy], [sx + 1.5, sy], 0.7, FACE);
            }
        }
        if x != 0. {
            Face::Display.centered(f, x + 113., 130., 8., "MFD", [0.48, 0.53, 0.52, 1.]);
            Face::Display.centered(f, x + 113., 146., 10., "INOP", GOLD);
        }
    }
    // Knurled lower bezel controls remain decorative, like the softkeys.
    for x in [-245., 0., 245.] {
        for (kx, ky, radius) in [(x + 16., 295., 5.), (x + 41., 300., 7.)] {
            disc(f, kx, ky, radius + 1., 0., 0., [[0.24, 0.25, 0.25, 1.]; 2]);
            disc(f, kx, ky, radius, 0., 0., [[0.055, 0.061, 0.064, 1.]; 2]);
            for a in (0..360).step_by(30) {
                radial(f, kx, ky, a as f32, radius - 1.4, radius, 0.65, INK);
            }
            radial(f, kx, ky, -20., 1., radius - 1., 0.9, INK);
        }
    }
    // Round electronic attitude and round flight scales, as photographed.
    attitude(f, 113., 80., 52., t);
    let (s, c) = (t.roll as f32).sin_cos();
    for deg in [-20., -10., 10., 20.] {
        let h = (t.pitch.to_degrees() as f32 - deg) * 52. / 35.;
        if h.abs() < 44. {
            for sign in [-1., 1.] {
                Face::Display.centered(
                    f,
                    113. + c * sign * 22. + s * h,
                    77. - s * sign * 22. + c * h,
                    6.,
                    &format!("{:.0}", deg.abs()),
                    WHITE,
                );
            }
        }
    }
    scale(f, 37., 85., (t.ias * 1.943844) as f32, 400., "KIAS");
    // Altimeter pointer repeats each thousand feet; the window remains MSL feet.
    let feet = (t.altitude * 3.28084) as f32;
    scale(f, 189., 76., feet.rem_euclid(1000.), 1000., "FT");
    f.rect(169., 71., 40., 12., FACE);
    Face::Display.centered(f, 189., 73., 7.5, &format!("{feet:.0}"), WHITE);
    let climb = (t.vertical_speed * 196.8504) as f32;
    Face::Display.centered(f, 184., 139., 6., "VS FPM", CYAN);
    Face::Display.centered(f, 184., 151., 7., &format!("{climb:+.0}"), WHITE);
    f.line(
        [213., 80.],
        [213., 80. - (climb * 0.026).clamp(-55., 55.)],
        2.,
        [0.95, 0.25, 0.82, 1.],
    );
    let heading = t.heading.to_degrees() as f32;
    Face::Display.centered(f, 113., 146., 6., "HDG T", CYAN);
    f.rect(98., 157., 30., 12., [0.12, 0.14, 0.14, 1.]);
    Face::Display.centered(
        f,
        113.,
        159.,
        8.,
        &format!("{:03}", heading.round() as i32 % 360),
        WHITE,
    );
    for deg in (0..360).step_by(5) {
        let a = deg as f32 - heading;
        radial(
            f,
            113.,
            222.,
            a,
            if deg % 10 == 0 { 49. } else { 53. },
            56.,
            0.75,
            WHITE,
        );
        if deg % 30 == 0 {
            let [x, y] = polar(113., 222., 42., a);
            let label = match deg {
                0 => "N".into(),
                90 => "E".into(),
                180 => "S".into(),
                270 => "W".into(),
                _ => format!("{}", deg / 10),
            };
            Face::Display.centered(f, x, y - 3.5, 7., &label, WHITE);
        }
    }
    radial(f, 113., 222., 0., 57., 62., 1.5, GOLD);
    f.line([113., 208.], [113., 239.], 1.5, INK);
    f.line([99., 224.], [127., 224.], 1.5, INK);
    f.line([108., 235.], [118., 235.], 1.5, INK);
    for a in (0..360).step_by(10) {
        radial(f, 113., 222., a as f32, 29., 29.7, 0.65, INK);
    }
}
