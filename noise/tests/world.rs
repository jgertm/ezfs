//! The lattice on the earth: a field has no seam anywhere, a place has
//! one value whichever floating origin it is seen from, and the earth
//! turns up no cell that is not a cube like the rest.

use geodesy::Geodetic;
use glam::DVec3;
use noise::{CLOUD_SHAPE, GROUND_DETAIL, Key, Point, fractal, gradient, layered, surface, value, volume};

/// The fields a path is walked through: each kind of noise on each way
/// of placing a position, in cells of 500 m.
fn fields() -> Vec<(&'static str, Box<dyn Fn(DVec3) -> f64>)> {
    let key: Key = CLOUD_SHAPE.key();
    vec![
        ("value in the volume", Box::new(move |p| value(key, Point::new(volume(p, 500.0))))),
        ("gradient in the volume", Box::new(move |p| gradient(key, Point::new(volume(p, 500.0))))),
        ("fractal in the volume", Box::new(move |p| fractal(gradient, key, Point::new(volume(p, 500.0)), 4, 0.5))),
        ("value on the surface", Box::new(move |p| value(key, Point::new(surface(p, 500.0))))),
        ("gradient in layers", Box::new(move |p| gradient(key, Point::new(layered(p, 500.0, 100.0))))),
    ]
}

/// Walks from `from` to `to` in steps of about 5 cm, a ten-thousandth of
/// a cell, and holds every field to steps no larger than its slope
/// allows: a seam would be a step of a good part of the field's range.
/// The field must also change along the way, or the test shows nothing.
fn no_seam(what: &str, from: Geodetic, to: Geodetic) {
    let (a, b) = (geodesy::to_ecef(from), geodesy::to_ecef(to));
    let steps = ((b - a).length() / 0.05).ceil() as usize;
    for (name, field) in fields() {
        let (mut before, mut steepest) = (field(a), 0.0f64);
        let (mut least, mut most) = (before, before);
        for step in 1..=steps {
            let now = field(a.lerp(b, step as f64 / steps as f64));
            steepest = steepest.max((now - before).abs());
            (least, most) = (least.min(now), most.max(now));
            before = now;
        }
        // The steepest any of these fields is, over a ten-thousandth of
        // a cell (five times that in the layers, which are thinner).
        assert!(steepest < 5e-3, "{name} {what}: a step of {steepest}");
        assert!(most - least > 0.05, "{name} {what}: only {least} to {most}");
    }
}

#[test]
fn no_seam_at_the_antimeridian() {
    for lat in [0.0, 51.3, -77.0] {
        no_seam("across the antimeridian", Geodetic::from_degrees(lat, 179.99, 900.0), Geodetic::from_degrees(lat, -179.99, 1100.0));
    }
}

#[test]
fn no_seam_at_the_poles() {
    // Over each pole along a meridian and out along another.
    for lat in [89.99, -89.99] {
        no_seam("over the pole", Geodetic::from_degrees(lat, 10.0, 2000.0), Geodetic::from_degrees(lat, -150.0, 2300.0));
        no_seam("around the pole", Geodetic::from_degrees(lat, 0.0, 30.0), Geodetic::from_degrees(lat, 90.0, 30.0));
    }
}

/// The lattice's own faces are the planes between cells. The ones where
/// something changes are those through the earth's centre, where the
/// coordinates change sign: the prime meridian and 180° (y = 0), 90°
/// east and west (x = 0) and the equator (z = 0).
#[test]
fn no_seam_where_coordinates_change_sign() {
    no_seam("across the prime meridian", Geodetic::from_degrees(47.0, -0.01, 400.0), Geodetic::from_degrees(47.0, 0.01, 500.0));
    no_seam("across 90° east", Geodetic::from_degrees(-20.0, 89.99, 400.0), Geodetic::from_degrees(-20.0, 90.01, 500.0));
    no_seam("across the equator", Geodetic::from_degrees(-0.01, 33.0, 400.0), Geodetic::from_degrees(0.01, 33.0, 500.0));
    // All three at once never happens on the earth, but two do.
    no_seam("across the equator at the prime meridian", Geodetic::from_degrees(-0.01, -0.01, 0.0), Geodetic::from_degrees(0.01, 0.01, 90.0));
}

/// Cell numbers wrap at 32 bits, and a field goes on through the wrap.
#[test]
fn no_seam_where_cell_numbers_wrap() {
    let key = GROUND_DETAIL.key();
    for wrap in [2f64.powi(31), -(2f64.powi(31)), 2f64.powi(32)] {
        let at = |along: f64| gradient(key, Point::new([wrap + along, 0.4 + along, 77.7]));
        let mut before = at(-1.0);
        for step in 1..=20_000 {
            let now = at(-1.0 + step as f64 * 1e-4);
            assert!((now - before).abs() < 2e-3, "at {wrap}: a step of {}", now - before);
            before = now;
        }
    }
}

/// A place's field, worked out as a shader does: in f32, from the
/// floating origin's exact place and the offset from it.
fn seen_from(origin: DVec3, place: DVec3, cell: f64, field: impl Fn(Point<3>) -> f64) -> f64 {
    let anchor = Point::new(volume(origin, cell));
    // What the renderer sends, and what the shader has: f32.
    let frac = anchor.frac.map(|f| f as f32);
    let offset = (place - origin).as_vec3() / cell as f32;
    let along = [frac[0] + offset.x, frac[1] + offset.y, frac[2] + offset.z];
    let whole = along.map(f32::floor);
    let cell = std::array::from_fn(|axis| anchor.cell[axis].wrapping_add(whole[axis] as i32));
    let frac = std::array::from_fn(|axis| (along[axis] - whole[axis]) as f64);
    field(Point { cell, frac })
}

/// The same place seen from two floating origins, and worked out in f64
/// with no origin at all, has one value: the lattice is the earth's, not
/// the camera's.
#[test]
fn a_place_has_one_value_from_any_origin() {
    let key = GROUND_DETAIL.key();
    let field = |p: Point<3>| fractal(value, key, p, 3, 0.5);
    let unit = |i: u32, j: u32| noise::xxh32(9, &[i, j]) as f64 / 4_294_967_296.0;
    let (mut worst, mut differed) = (0.0f64, 0);
    for i in 0..20_000u32 {
        // Somewhere on the earth, cells of 2 m, and two origins within
        // 1.5 km of the place: 750 cells, where an f32 still holds a
        // ten-thousandth of a cell.
        let place = geodesy::to_ecef(Geodetic::from_degrees(unit(i, 0) * 180.0 - 90.0, unit(i, 1) * 360.0 - 180.0, unit(i, 2) * 9000.0));
        let origin = |n: u32| place + (DVec3::new(unit(i, n), unit(i, n + 1), unit(i, n + 2)) - 0.5) * 1700.0;
        let exact = field(Point::new(volume(place, 2.0)));
        let (a, b) = (seen_from(origin(3), place, 2.0, field), seen_from(origin(6), place, 2.0, field));
        worst = worst.max((a - b).abs()).max((a - exact).abs());
        differed += (a != b) as u32;
    }
    assert!(worst < 2e-3, "a place differs by {worst} between origins");
    // The test would pass on nothing if the origins did not matter.
    assert!(differed > 10_000);
}

/// Near a cell's face, a shader's rounding may put a place in the cell
/// on either side. It makes no difference: the face's lattice points are
/// the same whole numbers from both.
#[test]
fn either_side_of_a_face_is_the_same_place() {
    let key = GROUND_DETAIL.key();
    for field in [value::<3>, gradient::<3>] {
        let below = Point { cell: [7, -3, 12], frac: [1.0 - 1e-9, 0.25, 0.5] };
        let above = Point { cell: [8, -3, 12], frac: [0.0, 0.25, 0.5] };
        assert!((field(key, below) - field(key, above)).abs() < 1e-7);
    }
}

/// Every cell is a cube of the size asked for, wherever it is: the
/// lattice coordinates of two places differ by their distance in cells.
#[test]
fn cells_are_the_same_cubes_everywhere() {
    for (lat, lon) in [(0.0, 0.0), (90.0, 0.0), (-90.0, 0.0), (37.6, -122.4), (-45.0, 180.0), (89.9999, 179.9999)] {
        let at = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 1000.0));
        for step in [DVec3::X, DVec3::Y, DVec3::Z, DVec3::new(0.6, 0.0, -0.8)] {
            let (a, b) = (DVec3::from(volume(at, 250.0)), DVec3::from(volume(at + step * 1000.0, 250.0)));
            assert!(((b - a).length() - 4.0).abs() < 1e-9);
        }
        // The surface below is the same from any height.
        let (low, high) = (DVec3::from(surface(at, 250.0)), DVec3::from(surface(at + geodetic_up(lat, lon) * 9000.0, 250.0)));
        assert!((high - low).length() < 1e-6, "{lat} {lon}: {} cells apart", (high - low).length());
    }
}

/// The ellipsoid's normal at a latitude and longitude, degrees.
fn geodetic_up(lat: f64, lon: f64) -> DVec3 {
    let (lat, lon) = (lat.to_radians(), lon.to_radians());
    DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin())
}
