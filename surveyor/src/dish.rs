//! A tilted paraboloid fitted to the envelope of the surveyed reflector.
//! SRI's independently published 150-foot diameter is checked in the built-data test.
use super::*;
pub(super) fn survey(site: &Site, out: &mut Value) -> Result<(), String> {
    let ring = site.ring(site.args.way[0])?;
    let pts = site.points(&ring, 9.)?;
    let base = grade(&pts)?;
    let pivot = centre(&ring);
    let steel: Vec<_> = pts
        .iter()
        .filter(|(c, p)| *c == 1 && p.truncate().distance(pivot) < 30. && p.z > base + 12.)
        .map(|(_, p)| *p)
        .collect();
    let mut sectors: Vec<Vec<DVec3>> = vec![vec![]; 48];
    // Re-centre on the paired outer edges before fitting the rim plane.
    let xy = DVec2::new(
        (q(steel.iter().map(|p| p.x), 0.002)? + q(steel.iter().map(|p| p.x), 0.998)?) / 2.,
        (q(steel.iter().map(|p| p.y), 0.002)? + q(steel.iter().map(|p| p.y), 0.998)?) / 2.,
    );
    for &p in &steel {
        let v = p.truncate() - xy;
        let i = (v.y.atan2(v.x).rem_euclid(std::f64::consts::TAU) * 48. / std::f64::consts::TAU)
            as usize;
        sectors[i % 48].push(p)
    }
    let mut rim = vec![];
    for sec in &sectors {
        let r = q(sec.iter().map(|p| p.truncate().distance(xy)), 0.985)?;
        let near = sec
            .iter()
            .filter(|p| (p.truncate().distance(xy) - r).abs() < 0.45)
            .collect::<Vec<_>>();
        rim.push(DVec3::new(
            q(near.iter().map(|p| p.x), 0.5)?,
            q(near.iter().map(|p| p.y), 0.5)?,
            q(near.iter().map(|p| p.z), 0.5)?,
        ));
    }
    let mid = rim.iter().copied().sum::<DVec3>() / rim.len() as f64;
    let (mut xx, mut yy, mut xy, mut xz, mut yz) = (0., 0., 0., 0., 0.);
    for p in &rim {
        let v = *p - mid;
        xx += v.x * v.x;
        yy += v.y * v.y;
        xy += v.x * v.y;
        xz += v.x * v.z;
        yz += v.y * v.z;
    }
    let det = xx * yy - xy * xy;
    if det <= 0. {
        return Err("singular reflector rim".into());
    }
    let axis = DVec3::new((xy * yz - yy * xz) / det, (xy * xz - xx * yz) / det, 1.).normalize();
    let radius = q(
        rim.iter()
            .map(|p| (*p - mid).reject_from_normalized(axis).length()),
        0.5,
    )?;
    let sag = -q(
        steel
            .iter()
            .map(|p| *p - mid)
            .filter(|v| v.reject_from_normalized(axis).length() < radius * 0.15)
            .map(|v| v.dot(axis)),
        0.5,
    )?;
    if !(0. ..radius).contains(&sag) {
        return Err(format!("unresolved bowl sag {sag}"));
    }
    let vertex = mid - axis * sag;
    let mut surfaces = vec![];
    for i in 0..12 {
        let profile = |i| {
            let f = i as f64 / 12.;
            [f * radius, sag * f * f]
        };
        surfaces.push(edge(profile(i + 1), profile(i), material::PAINTED_METAL));
        surfaces.push(edge(profile(i), profile(i + 1), material::GALVANIZED_STEEL));
    }
    let mut bowl = tower(vertex, 2. * radius, surfaces);
    bowl["skin_tolerance"] = json!(1.6);
    bowl["axis"] = json!(axis);
    let top = q(steel.iter().map(|p| p.z), 0.9996)?;
    let high: Vec<_> = steel.iter().filter(|p| p.z > top - 1.).collect();
    let feed = high.iter().map(|p| p.truncate()).sum::<DVec2>() / high.len() as f64;
    let head = feed.extend(top) - vertex;
    let mut struts = vec![];
    // Three idealised feed stays and an open steel mount. The survey resolves
    // the feed tip and footing envelope, but not individual member thickness.
    let rot = glam::DQuat::from_rotation_arc(DVec3::Z, axis);
    for i in 0..3 {
        let dir = DVec2::from_angle(std::f64::consts::TAU * i as f64 / 3.);
        struts.push(json!([
            rot * (dir * radius).extend(sag),
            head,
            0.30,
            radius
        ]));
    }
    let foot: Vec<_> = pts
        .iter()
        .filter(|(k, p)| {
            *k == 1 && (p.z - base - 5.).abs() < 0.8 && p.truncate().distance(pivot) < radius
        })
        .map(|(_, p)| *p)
        .collect();
    let mount = q(foot.iter().map(|p| p.truncate().distance(pivot)), 0.8)?;
    for sign in [-1., 1.] {
        for end in [-1., 1.] {
            struts.push(json!([
                (pivot + DVec2::new(sign * mount, end * mount * 0.5)).extend(base) - vertex,
                rot * DVec3::new(sign * radius * 0.42, 0., sag * 0.18),
                1.1,
                radius
            ]));
        }
    }
    // SRI’s exterior photograph resolves a coarse wire grid inside the
    // reflector. Use four representative hoops and radial ribs while the
    // grid resolves. Survey returns locate the surface, not the fine wires.
    let sectors = 32;
    let rim_point = |i: usize, fraction: f64| {
        let direction = DVec2::from_angle(std::f64::consts::TAU * i as f64 / sectors as f64);
        rot * (direction * radius * fraction).extend(sag * fraction * fraction)
    };
    for i in 0..sectors {
        for j in 1..=4 {
            let f = j as f64 / 4.;
            let p = rim_point(i, f);
            struts.push(json!([p, rim_point(i + 1, f), 0.19, 1.5]));
            struts.push(json!([p, rim_point(i, f - 0.25), 0.20, 1.5]));
        }
    }
    bowl["struts"] = json!(struts);
    out["towers"] = json!([bowl]);
    out["measurements"] = json!([{"rim_offset":mid.truncate().distance(pivot),"diameter":radius*2.,"sag":sag,"axis":axis,"tip_above_grade":top-base}]);
    Ok(())
}
