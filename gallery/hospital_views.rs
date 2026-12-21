//! Draw the same two views for each campus selected by the build, by day
//! and at midnight after the new moon of 2026 June 15.
use building::shape::{self, Plane};
use serde::Deserialize;
use std::{env, fs, path::Path};

#[derive(Deserialize)]
struct Campus {
    buildings: Vec<Building>,
}
#[derive(Deserialize)]
struct Building {
    rings: Vec<Vec<[f64; 2]>>,
}
#[test]
fn draw_campuses() {
    let sites: Vec<Campus> =
        serde_json::from_slice(&fs::read(env::var("CAMPUSES").unwrap()).unwrap()).unwrap();
    let out = env::var("TEST_UNDECLARED_OUTPUTS_DIR").unwrap();
    let server = gallery::serve(Path::new(&env::var("SERVER").unwrap()), &[]).unwrap();
    let mut chrome =
        browser::Chrome::launch(960, 640, browser::Renderer::of_test().unwrap()).unwrap();
    let shard: usize = env::var("TEST_SHARD_INDEX")
        .unwrap_or_else(|_| "0".into())
        .parse()
        .unwrap();
    let shards: usize = env::var("TEST_TOTAL_SHARDS")
        .unwrap_or_else(|_| "1".into())
        .parse()
        .unwrap();
    if let Ok(status) = env::var("TEST_SHARD_STATUS_FILE") {
        fs::write(status, "").unwrap();
    }
    for (slot, site) in sites.iter().enumerate().skip(shard).step_by(shards) {
        // Frame the largest mapped roof. The middle of a distributed campus
        // can be a field several hundred metres from the nearest building.
        let plane = Plane::new(site.buildings[0].rings[0][0]);
        let rings = site
            .buildings
            .iter()
            .map(|b| {
                b.rings
                    .iter()
                    .map(|ring| ring.iter().map(|&p| plane.to_plane(p)).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            })
            .max_by(|a, b| shape::area(a).total_cmp(&shape::area(b)))
            .unwrap();
        let centre = shape::centroid(&rings);
        let target = if shape::contains(&rings, centre) {
            centre
        } else {
            let points: Vec<_> = rings.iter().flatten().collect();
            shape::triangulate(&rings)
                .unwrap()
                .chunks_exact(3)
                .map(|t| {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| points[i as usize]);
                    [(a[0] + b[0] + c[0]) / 3., (a[1] + b[1] + c[1]) / 3.]
                })
                .min_by(|a, b| {
                    let d = |p: [f64; 2]| (p[0] - centre[0]).hypot(p[1] - centre[1]);
                    d(*a).total_cmp(&d(*b))
                })
                .unwrap()
        };
        let [lat, lon] = plane.from_plane(target);
        let mut first = slot == shard;
        for ((range, pitch), (when, name)) in [(300., -54f64), (5000., -20f64)]
            .into_iter()
            .flat_map(|view| [(view, ("date=2026-04-20&time=17:30", "")), (view, ("date=2026-06-15&time=07:00", "-night"))])
        {
            let angle = pitch.to_radians();
            let agl = -angle.sin() * range;
            let eye_lat = lat
                - (angle.cos() * range / geodesy::meridian_radius(lat.to_radians())).to_degrees();
            let query = format!(
                "?paused&bare&hide-aircraft&{when}&camera=cockpit&still&pixels=960x640&lat={eye_lat}&lon={lon}&heading=0&agl={agl}&pitch={pitch}"
            );
            let shot = if std::mem::take(&mut first) {
                gallery::draw(&mut chrome, &server, &query)
            } else {
                gallery::draw_next(&mut chrome, &server, &query)
            }
            .unwrap();
            fs::write(
                Path::new(&out).join(format!("campus-{slot:02}-{range:.0}m{name}.png")),
                shot.png,
            )
            .unwrap();
        }
    }
}
