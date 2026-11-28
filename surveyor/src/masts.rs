use geodesy::Geodetic;
use glam::DVec3;
use landmark::osm::Extract;
use mast_description::{Array, Mast, Plan};
use std::path::{Path, PathBuf};

// A horizontal slice of a three-legged mast. The most distant pair
// and the point furthest from their line give the triangle's corners.
fn corners(points: &[DVec3], z: f64) -> Result<[DVec3; 3], String> {
    let slice: Vec<_> = points.iter().copied().filter(|p| (p.z - z).abs() < 1.0).collect();
    if slice.len() < 3 {
        return Err(format!("too few mast returns at {z}"));
    }
    let far = |from: DVec3| {
        *slice.iter().max_by(|a, b| a.truncate().distance_squared(from.truncate()).total_cmp(&b.truncate().distance_squared(from.truncate()))).unwrap()
    };
    let a = far(slice[0]);
    let b = far(a);
    let area = |p: DVec3| (b - a).truncate().perp_dot((p - a).truncate()).abs();
    let c = *slice.iter().max_by(|a, b| area(**a).total_cmp(&area(**b))).unwrap();
    if area(c) == 0.0 {
        return Err("mast section is collinear".into());
    }
    Ok([a, b, c])
}

pub fn measure(name: String, osm: &Extract, nodes: &[i64], obstacles: &[String], paths: &[PathBuf], geoid: &Path) -> Result<Array, String> {
    if nodes.len() != obstacles.len() || nodes.is_empty() {
        return Err("each mast needs a map node and obstacle number".into());
    }
    let sites = nodes
        .iter()
        .map(|id| {
            let n = osm.nodes.iter().find(|n| n.id == *id).ok_or(format!("missing mast node {id}"))?;
            Ok(Geodetic::from_degrees(n.lat, n.lon, 0.0))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let plan = Plan::at(sites[0]);
    // Enclose a single mast as well as an array in a nonzero survey strip.
    let mut line = sites.clone();
    if line.len() == 1 {
        let mut end = line[0];
        end.lat += 1e-6;
        line.push(end);
    }
    let survey = super::lidar::near(paths, &line, 25.0, geoid)?;
    laps::lap("read mast lidar");
    // Convert each relevant return once, regardless of the number of masts.
    let (tower_returns, ground_returns): (Vec<_>, Vec<_>) = survey
        .returns
        .iter()
        .filter(|r| r.class == 15 || r.class == super::lidar::class::GROUND)
        .map(|r| (r.class, plan.of(geodesy::to_ecef(Geodetic { lat: r.lat, lon: r.lon, height: r.height }))))
        .partition(|(class, _)| *class == 15);
    let masts = laps::parallel::map(&sites, |i, site| {
        let id = &obstacles[i];
        let centre = plan.of(geodesy::to_ecef(*site)).truncate();
        // LAS 1.4, table 17: class 15 is a transmission tower.
        let points: Vec<_> = tower_returns.iter().map(|(_, p)| *p).filter(|p| p.truncate().distance(centre) < 20.0).collect();
        if points.is_empty() {
            return Err(format!("{id}: no tower returns"));
        }
        let foot = points.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let top = points.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
        let low = corners(&points, foot + (top - foot) * 0.1)?;
        let high = corners(&points, foot + (top - foot) * 0.7)?;
        // Pair corresponding legs by the least total sideways travel.
        let permutations = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
        let travel = |p: &[usize; 3]| (0..3).map(|i| low[i].truncate().distance_squared(high[p[i]].truncate())).sum::<f64>();
        let order = permutations.iter().min_by(|a, b| travel(a).total_cmp(&travel(b))).unwrap();
        let mut ground: Vec<_> = ground_returns.iter().map(|(_, p)| p).filter(|p| p.truncate().distance(centre) < 8.0).map(|p| p.z).collect();
        if ground.is_empty() {
            return Err(format!("{id}: no ground returns beneath mast"));
        }
        ground.sort_by(f64::total_cmp);
        let ground = ground[ground.len() / 2];
        if ground >= foot {
            return Err(format!("{id}: tower returns at or below the measured ground"));
        }
        Ok(Mast { obstacle: id.clone(), ground, foot, top, sections: [low.map(|p| p.to_array()), order.map(|i| high[i].to_array())] })
    })
    .into_iter()
    .collect::<Result<_, String>>()?;
    laps::lap("fit lattice mast sections");
    Ok(Array { name, attribution: osm.attribution.clone(), plan, masts })
}
