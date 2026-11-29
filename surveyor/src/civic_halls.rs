//! Fit a transverse section to each straight wing. Wall stations supply the
//! longitudinal bearing; roof heights come from the median in transverse bins.
use super::*;
fn bearing(r: &[DVec2]) -> DVec2 {
    let (a, b) = r
        .iter()
        .zip(r.iter().cycle().skip(1))
        .max_by(|(a, b), (c, d)| a.distance(**b).total_cmp(&c.distance(**d)))
        .unwrap();
    (*b - *a).normalize()
}
fn rect(start: DVec2, end: DVec2, w: f64) -> Vec<DVec2> {
    let n = (end - start).normalize().perp() * w;
    vec![start - n, end - n, end + n, start + n]
}
fn arcade(out: &mut Value, start: DVec2, end: DVec2, spacing: f64, z: f64, rise: f64, finish: u8) {
    let n = (end.distance(start) / spacing).round().max(1.) as usize;
    let span = start.distance(end) / n as f64;
    let clear = (span * 0.86).min(rise * 1.8);
    for i in 0..n {
        out["arches"].as_array_mut().unwrap().push(json!({"from":start.lerp(end,i as f64/n as f64),"to":start.lerp(end,(i+1) as f64/n as f64),"width":0.8,"max_tolerance":2.0,"clear":clear,"spring":z,"crown":z+rise,"material":finish}));
    }
}
fn profile(points: &[DVec3], start: DVec2, end: DVec2, half: f64) -> Result<Vec<[f64; 2]>, String> {
    let axis = (end - start).normalize();
    let len = end.distance(start);
    let mut bins = vec![vec![]; 13];
    for p in points {
        let v = p.truncate() - start;
        let t = v.dot(axis) / len;
        let u = v.dot(axis.perp()) / half;
        if (0.15..0.85).contains(&t) && u.abs() <= 1. {
            bins[((u + 1.) * 6.).round() as usize].push(p.z)
        }
    }
    bins.iter()
        .enumerate()
        .map(|(i, b)| Ok([(i as f64 / 6. - 1.) * half, q(b.iter().copied(), 0.55)?]))
        .collect()
}
pub(super) fn marin(s: &Site, out: &mut Value) -> Result<(), String> {
    let main = s.ring(s.args.way[0])?;
    let pts = s.points(&main, 4.)?;
    let buildings = local(&pts, &main, &[6]);
    let spire = s.ring(s.args.way[1])?;
    let tip = local(&pts, &spire, &[15]);
    let top = q(tip.iter().map(|p| p.z), 0.99)?;
    let tip_xy = tip
        .iter()
        .filter(|p| p.z > top - 2.)
        .map(|p| p.truncate())
        .collect::<Vec<_>>();
    if tip_xy.is_empty() {
        return Err("missing spire returns".into());
    }
    let sp = centre(&spire);
    // Tall roof returns in the library's neighbourhood locate its crown.
    let near: Vec<_> = buildings
        .iter()
        .filter(|p| p.truncate().distance(sp) < 45.)
        .collect();
    let crown = q(near.iter().map(|p| p.z), 0.999)?;
    let cap: Vec<_> = near.iter().filter(|p| p.z > crown - 0.65).collect();
    let dome = cap.iter().map(|p| p.truncate()).sum::<DVec2>() / cap.len() as f64;
    // The county quotes an 80-foot central dome. On the *outside* the roof
    // continues much farther. Measure the abrupt fall from the outer lip to
    // the terrace below, in one-metre annuli around the lidar crown.
    let roof: Vec<_> = buildings
        .iter()
        .filter(|p| p.truncate().distance(dome) < 33.)
        .collect();
    let radial = (0..=32)
        .map(|r| {
            q(
                roof.iter()
                    .filter(|p| (p.truncate().distance(dome) - r as f64).abs() < 0.6)
                    .map(|p| p.z),
                0.5,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rim = (12..30)
        .max_by(|&i, &j| (radial[i] - radial[i + 1]).total_cmp(&(radial[j] - radial[j + 1])))
        .unwrap();
    let r = rim as f64;
    let curve = (0..=rim)
        .step_by(2)
        .chain(std::iter::once(rim).filter(|_| rim % 2 != 0))
        .map(|i| [i as f64, radial[i]])
        .collect::<Vec<_>>();
    let dome_base = curve.last().unwrap()[1];
    let mut edges = vec![edge(
        [r, 0.],
        [r, (dome_base - 2.) - grade(&pts)?],
        material::BUFF_STUCCO,
    )];
    let base = grade(&pts)?;
    edges.push(edge(
        [r, (dome_base - 2.) - base],
        [r, dome_base - base],
        material::SKY_BLUE_ROOF,
    ));
    for pair in curve.windows(2) {
        edges.push(edge(
            [pair[1][0], pair[1][1] - base],
            [pair[0][0], pair[0][1] - base],
            material::SKY_BLUE_ROOF,
        ))
    }
    let mut towers = vec![tower(dome.extend(base), crown - base, edges)];
    let sp_base = q(
        pts.iter()
            .filter(|(k, p)| *k == 2 && p.truncate().distance(sp) < 30.)
            .map(|(_, p)| p.z),
        0.5,
    )?;
    // The very thin finial has no lidar return at its mapped tip. Use
    // the mapped height for the final part of the spire; retain the
    // highest observed steel for a separate check in the survey output.
    let measured_spire = top - sp_base;
    let mapped_spire = s
        .map
        .way(s.args.way[1])
        .unwrap()
        .tags
        .get("height")
        .ok_or("no mapped spire height")?
        .parse::<f64>()
        .map_err(|e| e.to_string())?;
    let top = sp_base + mapped_spire.max(measured_spire);
    let rad = q(spire.iter().map(|p| p.distance(sp)), 0.5)?;
    let mut mast = tower(
        sp.extend(sp_base),
        top - sp_base,
        vec![edge([rad, 0.], [0., top - sp_base], material::GOLD_FINISH)],
    );
    mast["facets"] = json!(spire.len());
    towers.push(mast);
    out["towers"] = json!(towers);
    let mut wings = vec![];
    let mut roofs = vec![];
    // Both wings are straight. Derive their bearings from their longest
    // corresponding mapped side, independently above and below the rotunda.
    for north in [false, true] {
        let ends = main
            .iter()
            .zip(main.iter().cycle().skip(1))
            .filter(|(a, b)| (((a.y + b.y) / 2.) > dome.y) == north)
            .max_by(|(a, b), (c, d)| a.distance(**b).total_cmp(&c.distance(**d)))
            .unwrap();
        let mut axis = (*ends.1 - *ends.0).normalize();
        if (axis.y > 0.) != north {
            axis = -axis
        }
        let long = q(main.iter().map(|p| (*p - dome).dot(axis)), 1.)?;
        let edges: Vec<_> = main
            .iter()
            .filter(|p| ((**p - dome).dot(axis) / long) > 0.2)
            .map(|p| (*p - dome).dot(axis.perp()))
            .collect();
        let lo = q(edges.iter().copied(), 0.09)?;
        let hi = q(edges.iter().copied(), 0.91)?;
        let half = (hi - lo) / 2.;
        let start = dome + axis.perp() * ((hi + lo) / 2.);
        let end = start + axis * long;
        let section = profile(&buildings, start, end, half)?;
        let eave = section[0][1].min(section[12][1]);
        roofs.push(json!({"start":start,"end":end,"profile":section,"bottom":eave-0.6,"material":material::SKY_BLUE_ROOF,"skylight":true}));
        // Recess the glass behind both horizontal galleries. A representative
        // bay rhythm is derived from storey height. Exact bay widths vary.
        let levels = if north { 3 } else { 4 };
        let grade = q(
            pts.iter()
                .filter(|(k, p)| *k == 2 && (p.truncate() - start).dot(axis) > 0.)
                .map(|(_, p)| p.z),
            0.25,
        )?;
        let storey = (eave - grade) / levels as f64;
        out["courses"].as_array_mut().unwrap().push(glazed(
            &rect(start, end, half - 2.),
            grade,
            eave - 0.6,
            material::ARCADE_GLASS,
            [levels as f64, storey * 1.8, 0.],
        ));
        for sign in [-1., 1.] {
            let shift = sign * axis.perp() * half;
            for f in 0..levels {
                let z = grade + storey * f as f64;
                arcade(
                    out,
                    start + shift,
                    end + shift,
                    storey * 1.8,
                    z,
                    storey,
                    material::BUFF_STUCCO,
                );
            }
        }
        wings.push(json!({"length":long,"width":2.*half,"eave":eave}));
    }
    out["vaults"] = json!(roofs);
    out["measurements"] = json!([{"spire_height":top-sp_base,"spire_lidar_height":measured_spire,"spire_offset":centre(&tip_xy).distance(sp),"dome_diameter":2.*r,"wings":wings}]);
    Ok(())
}
pub(super) fn ferry(s: &Site, out: &mut Value) -> Result<(), String> {
    let main = s.ring(s.args.way[0])?;
    let pts = s.points(&main, 3.)?;
    let ground = grade(&pts)?;
    let hall = s.ring(s.args.way[1])?;
    let roofs = local(&pts, &hall, &[6]);
    let eave = q(roofs.iter().map(|p| p.z), 0.5)?;
    let c = centre(&hall);
    let axis = bearing(&hall);
    let span = |n: DVec2| -> Result<(f64, f64), String> {
        Ok((
            q(hall.iter().map(|p| (*p - c).dot(n)), 0.)?,
            q(hall.iter().map(|p| (*p - c).dot(n)), 1.)?,
        ))
    };
    let (a, b) = span(axis)?;
    let (left, right) = span(axis.perp())?;
    let line = c + axis.perp() * (left + right) / 2.;
    let (start, end) = (line + axis * a, line + axis * b);
    let half = (right - left) / 2.;
    let core: Vec<_> = hall
        .iter()
        .map(|p| {
            let across = (*p - line).dot(axis.perp());
            *p - axis.perp() * across * 0.08
        })
        .collect();
    out["courses"] = json!([
        glazed(
            &core,
            ground,
            eave,
            material::ARCADE_GLASS,
            [2., (b - a) / 22., 0.]
        ),
        course(&hall, eave - 1.1, eave, material::COLUSA_STONE)
    ]);
    // The skylit nave lies above the main cornice. Fit its roof inside the hall.
    let section = profile(&roofs, start, end, half * 0.80)?;
    out["vaults"] = json!([{"start":start,"end":end,"profile":section,"bottom":eave-0.5,"skylight":true,"skylight_material":material::UNLIT_GLAZING,"material":material::METAL_ROOF}]);
    for sign in [-1., 1.] {
        let shift = axis.perp() * half * sign;
        arcade(
            out,
            start + shift,
            end + shift,
            (b - a) / 22.,
            ground + 1.,
            (eave - ground) * 0.70,
            material::COLUSA_STONE,
        );
    }
    let mut tiers = vec![];
    let mut towers = vec![];
    let mut below = eave;
    for (i, &id) in s.args.way[2..].iter().enumerate() {
        let ring = s.ring(id)?;
        let ct = centre(&ring);
        let height = s
            .map
            .way(id)
            .unwrap()
            .tags
            .get("height")
            .ok_or("missing tower tier height")?
            .trim_end_matches('m')
            .trim()
            .parse::<f64>()
            .map_err(|e| e.to_string())?;
        // The map separates the clock stage, lantern, cupola and flagstaff.
        // Use the mapped steps, constrained to the measured top of the staff.
        let high = if i + 3 == s.args.way.len() {
            q(local(&pts, &ring, &[15]).iter().map(|p| p.z), 0.99)?
        } else {
            ground + height
        };
        out["courses"].as_array_mut().unwrap().push(course(
            &ring,
            below,
            high,
            if i >= 4 {
                material::GALVANIZED_STEEL
            } else {
                material::COLUSA_STONE
            },
        ));
        if i == 0 {
            // Four dials, 22 ft across (Port Commission, July 2024).
            // https://www.sfport.com/media/9505/download
            let r = 22. * 0.3048 / 2.;
            for (&p, &v) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let mid = (p + v) / 2.;
                let axis = (mid - ct).normalize().extend(0.);
                let mut face = tower(
                    (mid.extend(high - r - 0.8)) + axis * 0.12,
                    2. * r,
                    vec![
                        edge([r, 0.], [r * 0.86, 0.], material::PAINTED_STEEL),
                        edge([r * 0.86, 0.], [0., 0.], material::FLOODLIT_CONCRETE),
                    ],
                );
                face["axis"] = json!(axis);
                towers.push(face);
            }
        }
        tiers.push(high - ground);
        below = high;
    }
    out["towers"] = json!(towers);
    out["measurements"] = json!([{"hall_length":b-a,"hall_width":right-left,"tiers_above_grade":tiers,"clock_diameter":22.*0.3048}]);
    out["thickness"] = json!(below - ground);
    Ok(())
}
