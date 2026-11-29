use super::*;
use landmark::mesh::material;

pub(super) fn living(s: &mut Survey, building: i64, garden: i64) -> Result<(), String> {
    let outline = s.way(building)?;
    let greens = s.relation(garden)?;
    let exterior = std::slice::from_ref(&outline);
    let returns = s.samples(exterior, |k, p, i| (k, p, i))?;
    let base = q(
        returns
            .iter()
            .filter(|(k, _, _)| *k == 2)
            .map(|(_, p, _)| p.z)
            .collect(),
        0.5,
    )?;
    // The Golden Gate survey put the above-ground museum surfaces in class 4.
    let mut raster = skylights::Raster::default();
    let mut pts = vec![];
    for (k, p, i) in returns {
        if k == 4 && building::shape::contains(exterior, p.truncate().to_array()) {
            raster.add(p.truncate(), i);
            pts.push(p);
        }
    }
    let mut sheet = roof(&outline, &pts, base, "living", 4.)?;
    // Circular vents on the raised hills give weak or missing echoes.
    // Require a compact footprint above the main roof. This keeps seams
    // and the broad glass piazza out of the individual skylight fit.
    let roof_z = heights(&pts, 0.5)?;
    let mut vents = vec![];
    for component in raster.windows(&greens[0]) {
        let centre = component.iter().sum::<DVec2>() / component.len() as f64;
        let coords: Ring = component.iter().map(|p| p.to_array()).collect();
        let area = building::shape::area(&[coords]);
        let radius = (area / std::f64::consts::PI).sqrt();
        if radius < 0.55
            || radius > 1.5
            || component.iter().any(|p| p.distance(centre) > radius * 1.8)
            || !building::shape::contains(&greens, centre.to_array())
        {
            continue;
        }
        let surround: Vec<_> = pts
            .iter()
            .filter(|p| p.truncate().distance_squared(centre) < 9.)
            .map(|p| p.z)
            .collect();
        if surround.len() >= 4 && q(surround, 0.5)? > roof_z + 1. {
            vents.push(
                (0..8)
                    .map(|k| {
                        centre + radius * DVec2::from_angle(k as f64 * std::f64::consts::TAU / 8.)
                    })
                    .collect::<Vec<_>>(),
            );
        }
    }
    sheet["windows"] = json!(vents);
    sheet["garden"] = json!(greens[0]);
    sheet["garden_holes"] = json!(greens[1..]);
    s.measurements = json!({"skylight_candidates":vents.len(),"planted_plan_m2":building::shape::area(&greens),"roof_height_m":heights(&pts,0.998)?-base});
    s.roofs.push(sheet);
    Ok(())
}

pub(super) fn tower(s: &mut Survey, building: i64, shaft: i64) -> Result<(), String> {
    let hall = s.relation(building)?;
    let foot = s.way(shaft)?;
    let pts = s.points(&hall)?;
    let base = grade(&pts)?;
    let roof = heights(&within(&pts, &hall, 4), 0.5)?;
    let mut parts = vec![];
    for w in &s.map.ways {
        if !w.tags.contains_key("building:part") || !w.tags.contains_key("min_height") {
            continue;
        }
        let ring = s.ring(&w.nodes, true)?;
        let ct = building::shape::centroid(std::slice::from_ref(&ring));
        if !building::shape::contains(std::slice::from_ref(&foot), ct) {
            continue;
        }
        let height = w
            .tags
            .get("height")
            .ok_or("tower section without upper height")?
            .parse::<f64>()
            .map_err(|e| e.to_string())?;
        s.ways.insert(w.id);
        parts.push((height, ring));
    }
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (highest, top) = parts.last().ok_or("missing mapped tower sections")?;
    let corners: Vec<_> = top.iter().copied().map(DVec2::from_array).collect();
    let ct = corners.iter().sum::<DVec2>() / corners.len() as f64;
    let radius = corners
        .iter()
        .map(|p| p.distance(ct))
        .reduce(f64::max)
        .unwrap();
    let tower_pts: Vec<_> = pts
        .iter()
        .copied()
        .filter(|(_, p)| p.truncate().distance(ct) <= radius * 1.5)
        .collect();
    let crown = within(&tower_pts, std::slice::from_ref(top), 4);
    let apex = heights(&crown, 0.99)?;
    // Compare the crown's independent echo centre with the mapped top.
    // Use the whole lidar window, so a horizontal offset can fail the check.
    let crest: Vec<_> = tower_pts
        .iter()
        .filter(|(k, p)| *k == 4 && (p.z - apex).abs() < 0.4)
        .map(|(_, p)| p.truncate())
        .collect();
    if crest.is_empty() {
        return Err("missing crown echoes".into());
    }
    let echo = crest.iter().sum::<DVec2>() / crest.len() as f64;
    let end = *highest;
    let copper = material::WEATHERED_COPPER;
    s.shells.push(band(
        level(&hall, |_| base),
        level(&hall, |_| roof),
        copper,
        Some(copper),
    ));
    // Align the four vertices of each floor with the previous floor. Anchor
    // the vertical scale at the measured hall roof and the measured parapet.
    // The mapped upper outline is shifted toward the concourse. Register
    // the tower in plan using BOTH pairs of opposite sides. The roof deck
    // lies below the parapet, so use all echoes in the mapped top storey
    // for its extent. The topmost echo band alone biases it to one side.
    let storey = parts.iter().rev().nth(1).ok_or("missing upper storey")?.0;
    let bottom_tag = s
        .map
        .ways
        .iter()
        .filter(|w| s.ways.contains(&w.id))
        .filter_map(|w| w.tags.get("min_height")?.parse::<f64>().ok())
        .reduce(f64::min)
        .ok_or("no floor heights")?;
    let storey_z = roof + (storey - bottom_tag) / (end - bottom_tag) * (apex - roof);
    let top_returns: Vec<_> = tower_pts
        .iter()
        .filter(|(k, p)| *k == 4 && p.z >= storey_z && p.z <= apex + 0.5)
        .map(|(_, p)| p.truncate())
        .collect();
    if corners.len() != 4 || top_returns.len() < 20 {
        return Err("unresolved tower crown".into());
    }
    let n0 = (corners[1] - corners[0]).normalize().perp();
    let n1 = (corners[2] - corners[1]).normalize().perp();
    let displacement = |normal: DVec2| -> Result<f64, String> {
        let coords: Vec<_> = top_returns.iter().map(|v| v.dot(normal)).collect();
        Ok(0.5 * (q(coords.clone(), 0.01)? + q(coords, 0.99)?) - ct.dot(normal))
    };
    let shift = glam::DMat2::from_cols(n0, n1).transpose().inverse()
        * DVec2::new(displacement(n0)?, displacement(n1)?);
    for (_, r) in &mut parts {
        for p in r {
            *p = (DVec2::from_array(*p) + shift).to_array();
        }
    }
    let glass = parts
        .iter()
        .rev()
        .nth(1)
        .ok_or("missing observation storey")?
        .0;
    let mut previous = parts[0].1.clone();
    let mut z = roof;
    let mut previous_rings = vec![previous.clone()];
    s.shells.push(band(
        level(&previous_rings, |_| base),
        level(&previous_rings, |_| z),
        copper,
        None,
    ));
    let bottom = bottom_tag;
    for (h, mut ring) in parts {
        if ring.len() != previous.len() {
            return Err("incompatible tower floors".into());
        }
        let n = ring.len();
        let shift = (0..n)
            .min_by(|a, b| {
                let dist = |i: usize| {
                    previous
                        .iter()
                        .enumerate()
                        .map(|(j, p)| {
                            DVec2::from_array(*p)
                                .distance_squared(DVec2::from_array(ring[(i + j) % n]))
                        })
                        .sum::<f64>()
                };
                dist(*a).total_cmp(&dist(*b))
            })
            .unwrap();
        ring.rotate_left(shift);
        let next = roof + (h - bottom) / (end - bottom) * (apex - roof);
        let upper = vec![ring.clone()];
        let mat = if h == glass {
            material::UNLIT_GLAZING
        } else {
            copper
        };
        s.shells.push(band(
            level(&previous_rings, |_| z),
            level(&upper, |_| next),
            mat,
            (h == end).then_some(copper),
        ));
        previous = ring;
        previous_rings = upper;
        z = next;
    }
    s.measurements = json!({"height_m":apex-base,"hall_height_m":roof-base,"mapped_top_m":end,"mapped_top":previous,"mapped_registration_m":shift,"crown_echo_xy":echo,"courtyards":hall.len()-1});
    Ok(())
}
