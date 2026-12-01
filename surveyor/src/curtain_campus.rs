//! Fit round-ended office footprints in the same local frame as the roofs.
use super::*;
use std::collections::BTreeMap;

#[derive(serde::Deserialize)]
struct Sections {
    floors: BTreeMap<i64, usize>,
    arcs: BTreeMap<i64, Vec<[usize; 2]>>,
}

fn circle(points: &[DVec2]) -> Result<DVec2, String> {
    let origin = centre(points);
    let mut normal = glam::DMat3::ZERO;
    let mut rhs = DVec3::ZERO;
    for &p in points {
        let d = p - origin;
        let row = (2. * d).extend(1.);
        normal += glam::DMat3::from_cols(row * row.x, row * row.y, row * row.z);
        rhs += row * d.length_squared();
    }
    let c = origin + (normal.inverse() * rhs).truncate();
    if !c.is_finite() {
        return Err("unresolved circular facade".into());
    }
    Ok(c)
}

// Separate contiguous upper roof plates before fitting their circular ends.
// A square metre votes once regardless of how many laser strips crossed it.
fn crowns(points: &[DVec3], eave: f64, top: f64) -> Vec<(DVec2, f64, f64)> {
    let mut cells = BTreeMap::<(i32, i32), f64>::new();
    for p in points.iter().filter(|p| p.z > (eave + top) * 0.5) {
        cells
            .entry((p.x.floor() as i32, p.y.floor() as i32))
            .and_modify(|h| *h = h.max(p.z))
            .or_insert(p.z);
    }
    let mut discs = Vec::new();
    while let Some((first, h)) = cells.pop_first() {
        let mut stack = vec![(first, h)];
        let mut positions = vec![];
        let mut heights = vec![];
        while let Some(((x, y), z)) = stack.pop() {
            positions.push(DVec2::new(x as f64 + 0.5, y as f64 + 0.5));
            heights.push(z);
            for n in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if let Some(h) = cells.remove(&n) {
                    stack.push((n, h));
                }
            }
        }
        // Distinguish the broad tower cap from minor rooftop equipment.
        if positions.len() < 100 {
            continue;
        }
        let c = centre(&positions);
        let radius = (positions.len() as f64 / std::f64::consts::PI).sqrt();
        discs.push((c, radius, q(heights.into_iter(), 0.5).unwrap()));
    }
    discs
}

pub(super) fn survey(s: &Site, out: &mut Value) -> Result<(), String> {
    let file = s.args.sections.as_ref().ok_or("missing facade sections")?;
    let cfg: Sections = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let rings = s
        .args
        .way
        .iter()
        .map(|&id| s.ring(id))
        .collect::<Result<Vec<_>, _>>()?;
    let bounds: Vec<_> = rings.iter().flatten().copied().collect();
    let points = s.points(&bounds, 12.)?;
    for (&id, ring) in s.args.way.iter().zip(rings) {
        let lo = ring.iter().copied().reduce(DVec2::min).unwrap() - 10.;
        let hi = ring.iter().copied().reduce(DVec2::max).unwrap() + 10.;
        let base = q(
            points
                .iter()
                .filter(|(k, p)| {
                    *k == 2 && p.truncate().cmpge(lo).all() && p.truncate().cmple(hi).all()
                })
                .map(|(_, p)| p.z),
            0.5,
        )?;
        // In NOAA 14673 the contiguous flat roof at 300 Oracle is split
        // between building (6) and transmission tower (15), including
        // the entire upper disc. Both appear in the same survey strip.
        // Restrict these classes to the mapped footprint for roof heights.
        let roof_classes = &[1, 6, 14, 15];
        let roof = local(&points, &ring, &[6]);
        let eave = q(roof.iter().map(|p| p.z), 0.5)?;
        // Record the centre of the main roof in the lidar frame. The canopy
        // footprint of a nearby annex must not pull the office into its yard.
        let deck: Vec<_> = points
            .iter()
            .filter_map(|(k, p)| {
                (roof_classes.contains(k)
                    && p.z >= eave - 1.5
                    && p.truncate().cmpge(lo).all()
                    && p.truncate().cmple(hi).all())
                .then_some(*p)
            })
            .collect();
        let mut shift = DVec2::ZERO;
        if cfg.arcs.contains_key(&id) {
            for axis in 0..2 {
                let low = q(deck.iter().map(|p| p[axis]), 0.002)?;
                let high = q(deck.iter().map(|p| p[axis]), 0.998)?;
                shift[axis] = (low + high - lo[axis] - hi[axis]) / 2.;
            }
            if shift.length() > 10. {
                return Err(format!("roof footprint does not match way {id}: {shift}"));
            }
        }
        let ring: Vec<_> = ring.iter().map(|p| *p + shift).collect();
        // Tall mechanical enclosures are partly unclassified in this cloud.
        let upper = local(&points, &ring, roof_classes);
        let top = q(upper.iter().map(|p| p.z), 0.995)?;
        let levels = *cfg.floors.get(&id).ok_or("missing floor inventory")?;
        let mut wall = glazed(&ring, base, eave, 68, [levels as f64, 3., 0.]);
        wall["roof_material"] = json!(material::CANOPY_METAL);
        let mut arcs = vec![];
        for &[start, end] in cfg.arcs.get(&id).into_iter().flatten() {
            let arc = ring.get(start..=end).ok_or("mapped arc vertices missing")?;
            arcs.push(json!([start, end, circle(arc)?]));
        }
        wall["arcs"] = json!(arcs);
        out["courses"].as_array_mut().unwrap().push(wall);
        if cfg.arcs.contains_key(&id) {
            for (centre, radius, z) in crowns(&upper, eave, top) {
                let h = z - eave;
                let mut cap = tower(
                    centre.extend(eave),
                    h,
                    vec![
                        edge([radius, 0.], [radius, h], 69),
                        edge([radius, h], [0., h], material::CANOPY_METAL),
                    ],
                );
                cap["max_tolerance"] = json!(h);
                out["towers"].as_array_mut().unwrap().push(cap);
            }
        }
        out["measurements"].as_array_mut().unwrap().push(json!({"way":id,"floors":levels,"roof_above_grade":eave-base,"top_above_grade":top-base,"roof_returns":roof.len(),"lidar_offset_m":shift}));
        out["thickness"] = json!(out["thickness"].as_f64().unwrap_or(0.).max(eave - base));
    }
    Ok(())
}
