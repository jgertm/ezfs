//! Fit a flat playing surface over the ground the simulator actually draws.
//! A linear terrain triangle's highest point is one of its vertices. Include
//! the nodes of the field and the neighbouring cells that meet its boundary.
use geodesy::Geodetic;
use glam::DVec2;
use landmark::plan::Plan;
use landmark_ground::Ground;
use terrain::{GRID, TileId};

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
                .of_geodetic(Geodetic::from_degrees(ll.y, ll.x, h))
                .z;
            // Half the step the terrain's heights are held to there.
            let half = ground.finest(ll.y, ll.x).map_or(0.0, |tile| 0.5 * tile.step_metres());
            highest = highest.max(z + half);
        }
    }
    Ok(highest)
}

/// The ground that the page draws at a point of the plan, or `floor` outside
/// the terrain.
pub fn height(ground: &Ground, plan: &Plan, at: DVec2, floor: f64) -> f64 {
    let g = geodesy::from_ecef(plan.position(at.extend(floor)));
    let height = ground.height(g.lat.to_degrees(), g.lon.to_degrees());
    height.map_or(floor, |height| plan.of_geodetic(Geodetic { height, ..g }).z)
}

/// Compare the regional terrain triangles with the lidar, one vote for each
/// occupied square metre of playing surface. The median in a square rejects
/// sparse returns from people or equipment. Both heights use the survey plane.
pub fn terrain_error(
    ground: &Ground,
    plan: &Plan,
    turf: &[glam::DVec3],
) -> Result<serde_json::Value, String> {
    let mut cells = std::collections::BTreeMap::<(i32, i32), Vec<f64>>::new();
    for p in turf {
        let key = (p.x.floor() as i32, p.y.floor() as i32);
        let ll = geodesy::from_ecef(plan.position(*p));
        let height = ground
            .height(ll.lat.to_degrees(), ll.lon.to_degrees())
            .ok_or("playing field outside terrain")?;
        let terrain_z = plan.of_geodetic(Geodetic { height, ..ll }).z;
        cells.entry(key).or_default().push(terrain_z - p.z);
    }
    let mut errors = cells
        .into_values()
        .filter_map(|mut v| super::quantile(&mut v, 0.5))
        .collect::<Vec<_>>();
    errors.sort_by(f64::total_cmp);
    let q = |fraction: f64| errors[((errors.len() - 1) as f64 * fraction).round() as usize];
    Ok(
        serde_json::json!({"square_metres_sampled":errors.len(),"min":q(0.),"median":q(0.5),"p05":q(0.05),"p95":q(0.95),"max":q(1.)}),
    )
}
