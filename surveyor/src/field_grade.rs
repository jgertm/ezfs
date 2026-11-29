//! Fit a flat playing surface over the ground the simulator actually draws.
//! A linear terrain triangle's highest point is one of its vertices. Include
//! the nodes of the field and the neighbouring cells that meet its boundary.
use geodesy::Geodetic;
use glam::DVec2;
use landmark::plan::Plan;
use landmark_ground::Ground;
use terrain::{GRID, QUANTUM, TileId};

pub fn field_plane(
    ground: &Ground,
    plan: &Plan,
    opening: &[DVec2],
    measured: f64,
) -> Result<f64, String> {
    let step = TileId::size_at(ground.leaf_level()) / (GRID - 1) as f64;
    let grid = opening
        .iter()
        .map(|p| {
            let g = geodesy::from_ecef(plan.position(p.extend(measured)));
            DVec2::new(g.lon.to_degrees(), g.lat.to_degrees()) / step
        })
        .collect::<Vec<_>>();
    let ring = grid.iter().map(|p| p.to_array()).collect::<Vec<_>>();
    let low = grid
        .iter()
        .copied()
        .reduce(DVec2::min)
        .ok_or("empty stadium opening")?
        .floor()
        .as_ivec2();
    let high = grid
        .iter()
        .copied()
        .reduce(DVec2::max)
        .unwrap()
        .ceil()
        .as_ivec2();
    let mut highest = measured;
    for y in low.y..=high.y {
        for x in low.x..=high.x {
            let uv = DVec2::new(x as f64, y as f64);
            // All four corners of a cell that meets an edge are within
            // its diagonal of that edge, even at a corner of the park.
            if !landmark::plan::inside(&ring, uv)
                && !grid
                    .iter()
                    .zip(grid.iter().cycle().skip(1))
                    .any(|(&a, &b)| {
                        let d = b - a;
                        let t = ((uv - a).dot(d) / d.length_squared()).clamp(0., 1.);
                        uv.distance_squared(a + t * d) <= 2.
                    })
            {
                continue;
            }
            let ll = uv * step;
            let h = ground
                .height(ll.y, ll.x)
                .ok_or("stadium field outside terrain")?;
            let z = plan
                .of(geodesy::to_ecef(Geodetic::from_degrees(ll.y, ll.x, h)))
                .z;
            highest = highest.max(z + QUANTUM * 0.5);
        }
    }
    Ok(highest)
}
