//! Exterior of a long building whose plan or roof elevation varies along its ridge.
use super::quantile;
use glam::{DVec2, DVec3};
use serde_json::{Value, json};

pub fn survey(
    polygon: &[[f64; 2]],
    points: &[(u8, DVec3)],
    spacing: f64,
    surface: &str,
    eastward_grade: Option<f64>,
) -> Result<Value, String> {
    let poly: Vec<_> = polygon.iter().copied().map(DVec2::from_array).collect();
    let axis = poly
        .iter()
        .zip(poly.iter().cycle().skip(1))
        .map(|(a, b)| *b - *a)
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .ok_or("empty hall")?
        .normalize();
    let across = DVec2::new(axis.y, -axis.x);
    let uv: Vec<_> = poly.iter().map(|p| [p.dot(axis), p.dot(across)]).collect();
    let lo = uv.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let hi = uv.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let n = ((hi - lo) / spacing).ceil() as usize;
    let step = (hi - lo) / n as f64;
    let mut rows = Vec::new();
    for i in 0..n {
        let s = lo + (i as f64 + 0.5) * step;
        let mut cuts: Vec<_> = uv
            .iter()
            .zip(uv.iter().cycle().skip(1))
            .filter(|(a, b)| (a[0] > s) != (b[0] > s))
            .map(|(a, b)| a[1] + (b[1] - a[1]) * (s - a[0]) / (b[0] - a[0]))
            .collect();
        cuts.sort_by(f64::total_cmp);
        rows.push([
            *cuts.first().ok_or("empty roof section")?,
            *cuts.last().unwrap(),
        ]);
    }
    let mut ground = vec![Vec::new(); n];
    let mut roof = vec![Vec::new(); n];
    let mut section = vec![Vec::new(); 21];
    for &(class, p) in points {
        let s = p.truncate().dot(axis);
        let t = p.truncate().dot(across);
        if !(lo..hi).contains(&s) {
            continue;
        }
        let i = ((s - lo) / step) as usize;
        let [a, b] = rows[i];
        if class == 2 && (a - 10.0..b + 10.).contains(&t) {
            ground[i].push(p.z);
        }
        // The Bay–Delta classification splits the restored airship shell
        // among building, unclassified and wire/tower. These returns
        // follow the same continuous exterior within the mapped outline.
        let shell_return = class == 6 || (surface == "metal_sides" && matches!(class, 1 | 14 | 15));
        if !shell_return || !(a..b).contains(&t) {
            continue;
        }
        roof[i].push(p.z);
        if (n / 3..2 * n / 3).contains(&i) {
            let k = (((t - a) / (b - a) * 20.).round() as usize).min(20);
            section[k].push((i, p.z));
        }
    }
    let observed: Vec<_> = ground
        .iter_mut()
        .enumerate()
        .filter(|(_, v)| v.len() >= 4)
        .map(|(i, v)| (i, quantile(v, 0.5)))
        .collect();
    if observed.is_empty() {
        return Err("no measured ground beside hall".into());
    }
    // Interpolate between measured stations. Beyond the survey boundary
    // only a published longitudinal grade may extend the measurement.
    let height_at = |measured: &[(usize, f64)], i: usize| -> Result<f64, String> {
        let right = measured.partition_point(|&(j, _)| j < i);
        if let Some(&(j, h)) = measured.get(right)
            && j == i
        {
            return Ok(h);
        }
        if right > 0 && right < measured.len() {
            let (a, za) = measured[right - 1];
            let (b, zb) = measured[right];
            return Ok(za + (zb - za) * (i - a) as f64 / (b - a) as f64);
        }
        let (j, h) = if right == 0 {
            measured[0]
        } else {
            measured[right - 1]
        };
        if i.abs_diff(j) > 1 && eastward_grade.is_none() {
            return Err(format!("station {i} beyond surveyed extent (nearest {j})"));
        }
        Ok(h + (i as f64 - j as f64) * step * axis.x.signum() * eastward_grade.unwrap_or(0.))
    };
    let base: Vec<_> = (0..n)
        .map(|i| height_at(&observed, i))
        .collect::<Result<_, _>>()?;
    let measured: Vec<_> = roof
        .iter_mut()
        .enumerate()
        .filter(|(_, v)| v.len() >= 5)
        .map(|(i, v)| (i, quantile(v, 0.97)))
        .collect();
    if measured.len() < n / 2 {
        return Err(format!(
            "only {} of {n} roof stations measured",
            measured.len()
        ));
    }
    let mut profile = Vec::new();
    for (k, samples) in section.iter().enumerate() {
        let mut z: Vec<_> = samples.iter().map(|&(i, h)| h - base[i]).collect();
        if z.len() >= 5 {
            profile.push([k as f64 / 10. - 1., quantile(&mut z, 0.65)]);
        }
    }
    if profile.len() < 3 {
        return Err("insufficient transverse roof samples".into());
    }
    // The vault template computes normals and chord error in metres.
    // Scale its reference section to physical width before it is baked.
    let mut widths: Vec<_> = rows.iter().map(|w| (w[1] - w[0]) / 2.).collect();
    let half_width = quantile(&mut widths, 0.5);
    for p in &mut profile {
        p[0] *= half_width;
    }
    let crest = profile.iter().map(|p| p[1]).fold(0., f64::max);
    if crest <= 0. {
        return Err("roof must stand above ground".into());
    }
    let mut stations = Vec::new();
    for i in 0..n {
        let [a, b] = rows[i];
        let p = axis * (lo + (i as f64 + 0.5) * step) + across * ((a + b) / 2.);
        let top = height_at(&measured, i)?;
        stations.push([p.x, p.y, base[i], (b - a) / 2., (top - base[i]) / crest]);
    }
    // Close the final half-bin at each mapped end.
    let mut first = stations[0];
    let mut last = stations[n - 1];
    first[0] -= axis.x * step / 2.;
    first[1] -= axis.y * step / 2.;
    last[0] += axis.x * step / 2.;
    last[1] += axis.y * step / 2.;
    stations.insert(0, first);
    stations.push(last);
    Ok(
        json!({"ends":[[first[0],first[1]],[last[0],last[1]]],"base":first[2],"section":profile,"stations":stations,"roof_surface":surface,"surveyed_roof_stations":measured.len(),"total_stations":n,"first_roof_station":measured[0].0,"last_roof_station":measured.last().unwrap().0,"eastward_grade":eastward_grade}),
    )
}
