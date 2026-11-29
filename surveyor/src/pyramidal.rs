//! A square-plan high-rise with a rectangular pair of projecting shafts.
//! Survey the four-sided envelope without rounding off its corners. The
//! mapped shaft way gives their orientation and separates roof returns.
use glam::{DVec2, DVec3};
use landmark::{mesh::material, plan::Plan};
use serde_json::{Value, json};

fn quantile(mut values: Vec<f64>, p: f64) -> Result<f64, String> {
    if values.is_empty() {
        return Err("empty pyramid section".into());
    }
    let i = ((values.len() - 1) as f64 * p).round() as usize;
    Ok(*values.select_nth_unstable_by(i, f64::total_cmp).1)
}

pub fn survey(
    plan: Plan,
    points: &[DVec3],
    base: f64,
    wing: &[DVec2],
    spire: f64,
) -> Result<(Vec<Value>, DVec3), String> {
    if wing.len() != 4 || points.len() < 100 {
        return Err("a mapped rectangular shaft and facade returns are required".into());
    }
    let edge = (0..4)
        .map(|i| wing[(i + 1) % 4] - wing[i])
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap();
    let axis = edge.normalize();
    let across = axis.perp();
    // The cluster in the last metre locates the cap. A handful of isolated
    // very high points cannot set the height of the whole building.
    let top = quantile(points.iter().map(|p| p.z).collect(), 0.99995)?;
    let cap: Vec<_> = points
        .iter()
        .filter(|p| p.z >= top - 1. && p.z <= top)
        .collect();
    let centre = DVec2::new(
        quantile(cap.iter().map(|p| p.x).collect(), 0.5)?,
        quantile(cap.iter().map(|p| p.y).collect(), 0.5)?,
    );
    let uv = |p: DVec2| {
        let d = p - centre;
        DVec2::new(d.dot(axis), d.dot(across))
    };
    let mapped: Vec<_> = wing.iter().map(|&p| uv(p)).collect();
    let lo = mapped
        .iter()
        .copied()
        .fold(DVec2::splat(f64::INFINITY), DVec2::min);
    let hi = mapped
        .iter()
        .copied()
        .fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max);
    let middle = (hi + lo) * 0.5;
    let half = (hi - lo) * 0.5;
    if !(half.x > half.y && half.y > 0. && (0.0..top - base).contains(&spire)) {
        return Err("invalid shaft or spire dimensions".into());
    }
    let local: Vec<_> = points
        .iter()
        .filter(|p| p.z >= base && p.z <= top)
        .map(|p| uv(p.truncate()).extend(p.z))
        .collect();
    // Five-metre elevation bands, each with at least twenty facade returns.
    // The L-infinity radius measures a square. Reject the shaft corridor
    // where its returns could bias the width of the main building.
    let mut bands = vec![Vec::new(); ((top - base) / 5.).floor() as usize + 1];
    for &p in &local {
        let a = p.truncate().abs();
        if (p.y - middle.y).abs() < half.y + 0.5 && (p.x - middle.x).abs() > half.x * 0.65 {
            continue;
        }
        bands[((p.z - base) / 5.) as usize].push((p.z, a.max_element()));
    }
    let mut section = Vec::new();
    for band in bands.iter().filter(|b| b.len() >= 20) {
        section.push((
            quantile(band.iter().map(|p| p.0).collect(), 0.5)?,
            quantile(band.iter().map(|p| p.1).collect(), 0.5)?,
        ));
    }
    if section.len() < 3 {
        return Err("unresolved pyramid facade".into());
    }
    let radius_at = |z: f64| {
        let i = section.partition_point(|(h, _)| *h < z);
        if i == 0 {
            return section[0].1;
        }
        if i == section.len() {
            return section[i - 1].1;
        }
        let (a, b) = section[i - 1];
        let (c, d) = section[i];
        b + (d - b) * (z - a) / (c - a)
    };
    let split = top - spire;
    let mut breaks = vec![base, split, top];
    breaks.extend(
        section
            .iter()
            .map(|(z, _)| *z)
            .filter(|z| *z > base && *z < top),
    );
    breaks.sort_by(f64::total_cmp);
    breaks.dedup();
    let rects = |a: f64, b: f64| -> Vec<_> {
        breaks
            .iter()
            .copied()
            .filter(|z| *z >= a && *z <= b)
            .map(|z| {
                let r = radius_at(z);
                (z, [r, r])
            })
            .collect()
    };
    let solid = |centre: DVec2, material: u8, sections: Vec<(f64, [f64; 2])>, cap: bool| json!({"centre":centre,"axis":axis,"material":material,"sections":sections,"cap":cap});
    let mut solids = vec![
        solid(centre, material::QUARTZ_WINDOWS, rects(base, split), false),
        solid(centre, material::LIT_ALUMINIUM, rects(split, top), true),
    ];
    // SHVO describes 48 floors and more than 3,000 pivot windows. Use
    // the elevation's regular pitch on the surveyed facade. The number of
    // windows on a floor falls with its perimeter (and the wings hide some).
    // https://www.shvo.com/portfolio/transamerica-pyramid-center/
    let storey = (split - base) / 48.;
    let perimeter_sum: f64 = (0..48).map(|i| 8. * radius_at(base + (i as f64 + 0.5) * storey)).sum();
    solids[0]["window_grid"] = json!([storey, perimeter_sum / 3678.]);
    // For each shaft, use just the points beyond the square facade, within
    // the mapped rectangle. Two strips of roof returns give its outward pitch.
    // Its buried inner end stays inside the main envelope throughout.
    for sign in [-1., 1.] {
        let exposed: Vec<_> = local
            .iter()
            .filter(|p| {
                (p.x - middle.x) * sign > 0.
                    && (p.x - middle.x).abs() <= half.x + 0.7
                    && (p.y - middle.y).abs() <= half.y + 0.7
                    && p.x.abs() > radius_at(p.z) + 0.65
            })
            .collect();
        let end = quantile(
            exposed.iter().map(|p| (p.x - middle.x) * sign).collect(),
            0.9,
        )?;
        // A roof is a concentration of returns, unlike isolated points
        // metres above it. Sample two one-metre strips across the roof and
        // fit its outward slope. The inner end is hidden by the spire.
        let roof_strip = |along: f64| -> Result<(f64, f64), String> {
            let mut layers = std::collections::BTreeMap::<i32, Vec<(f64, f64)>>::new();
            for p in &exposed {
                let u = (p.x - middle.x) * sign;
                if p.z > split && (u - along).abs() < 0.5 && (p.y - middle.y).abs() < half.y {
                    layers
                        .entry((p.z * 2.).floor() as i32)
                        .or_default()
                        .push((u, p.z));
                }
            }
            let layer = layers
                .values()
                .max_by_key(|v| v.len())
                .filter(|v| v.len() >= 12)
                .ok_or("insufficient roof returns on shaft")?;
            Ok((
                quantile(layer.iter().map(|p| p.0).collect(), 0.5)?,
                quantile(layer.iter().map(|p| p.1).collect(), 0.5)?,
            ))
        };
        let (u0, z0) = roof_strip(end * 0.6)?;
        let (u1, z1) = roof_strip(end * 0.94)?;
        let slope = (z1 - z0) / (u1 - u0);
        let roof_mid = z0 + slope * (end * 0.5 - u0);
        let emerge = section
            .iter()
            .find(|(_, r)| *r < end + sign * middle.x)
            .ok_or("shaft stays inside the facade")?
            .0;
        let foot = (emerge - 5.).max(base);
        if !(foot < roof_mid && roof_mid < top && slope.is_finite()) {
            return Err("unresolved shaft roof".into());
        }
        let offset = centre + axis * (middle.x + sign * end * 0.5) + across * middle.y;
        let mut shaft = solid(
            offset,
            material::WHITE_QUARTZ,
            vec![(foot, [end * 0.5, half.y]), (roof_mid, [end * 0.5, half.y])],
            true,
        );
        shaft["roof_slope"] = json!(sign * slope);
        solids.push(shaft);
    }
    Ok((solids, plan.position(centre.extend(top))))
}
