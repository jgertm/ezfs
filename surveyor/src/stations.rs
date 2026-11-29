//! The stop area selects the operator's platforms. Roof ways sharing their
//! vertices, or standing inside them, are canopies. The headhouse is optional.
use super::*;
use landmark::mesh::material;
fn axis(r: &Ring) -> DVec2 {
    r.iter()
        .zip(r.iter().cycle().skip(1))
        .map(|(a, b)| DVec2::from_array(*b) - DVec2::from_array(*a))
        .max_by(|u, v| u.length_squared().total_cmp(&v.length_squared()))
        .unwrap()
        .normalize()
}
pub(super) fn station(
    s: &mut Survey,
    area: i64,
    depot: Option<i64>,
    light_file: &std::path::Path,
) -> Result<(), String> {
    let rel = s
        .map
        .relations
        .iter()
        .find(|r| r.id == area)
        .ok_or("unknown stop area")?;
    let mut platforms = vec![];
    let mut rings = vec![];
    for member in rel
        .members
        .iter()
        .filter(|m| m.role == "platform" && m.kind == landmark::osm::Kind::Way)
    {
        platforms.push(member.id);
        rings.push(s.way(member.id)?);
    }
    if rings.is_empty() {
        return Err("stop area has no mapped platform polygons".into());
    }
    let mut canopies = vec![];
    for way in &s.map.ways {
        if way.tags.get("building").is_none_or(|v| v != "roof") {
            continue;
        }
        let footprint = s.ring(&way.nodes, true)?;
        let ct = building::shape::centroid(std::slice::from_ref(&footprint));
        if rings
            .iter()
            .any(|p| building::shape::contains(std::slice::from_ref(p), ct))
        {
            canopies.push((way.id, footprint));
            s.ways.insert(way.id);
        }
    }
    let terminal = depot.map(|id| s.way(id)).transpose()?;
    let mut bounds = rings.clone();
    bounds.extend(terminal.iter().cloned());
    bounds.extend(canopies.iter().map(|v| v.1.clone()));
    let points = s.points(&bounds)?;
    laps::lap("read station extent");
    let mut summary = vec![];
    let mut heads = vec![];
    for (&id, ring) in platforms.iter().zip(&rings) {
        let parts = std::slice::from_ref(ring);
        let ground = within(&points, parts, 2);
        let dir = axis(ring);
        let project = |p: DVec2| p.dot(dir);
        let lo = ring
            .iter()
            .map(|v| project(DVec2::from_array(*v)))
            .reduce(f64::min)
            .unwrap();
        let hi = ring
            .iter()
            .map(|v| project(DVec2::from_array(*v)))
            .reduce(f64::max)
            .unwrap();
        // A long platform can follow the grade. Fit the two end quarters
        // independently, using medians to resist edge and track returns.
        let end = |right: bool| -> Result<(f64, f64), String> {
            let pts: Vec<_> = ground
                .iter()
                .filter(|p| {
                    let x = (project(p.truncate()) - lo) / (hi - lo);
                    if right { x > 0.75 } else { x < 0.25 }
                })
                .collect();
            if pts.len() < 5 {
                return Err(format!("unmeasured platform end on {id}"));
            }
            Ok((
                q(pts.iter().map(|p| project(p.truncate())).collect(), 0.5)?,
                q(pts.iter().map(|p| p.z).collect(), 0.5)?,
            ))
        };
        let (x0, z0) = end(false)?;
        let (x1, z1) = end(true)?;
        let z = |p: DVec2| z0 + (project(p) - x0) * (z1 - z0) / (x1 - x0);
        // Only the top is surveyed. Extend the vertical face into the ground.
        s.shells.push(band(
            level(parts, |p| z(p) - 1.),
            level(parts, z),
            material::CONCRETE,
            Some(material::CONCRETE),
        ));
        for n in s
            .map
            .nodes
            .iter()
            .filter(|n| n.tags.get("highway").is_some_and(|v| v == "street_lamp"))
        {
            let xy = s
                .plan
                .of(geodesy::to_ecef(Geodetic::from_degrees(n.lat, n.lon, 0.)))
                .truncate();
            if !building::shape::contains(parts, xy.to_array()) {
                continue;
            }
            let surface = z(xy);
            // Bay–Delta class 90 contains the steel pole, while class 14
            // overhead contact wires must not raise a platform lamp.
            let pole: Vec<_> = points
                .iter()
                .filter(|(k, p)| {
                    *k == 90 && p.truncate().distance_squared(xy) < 4. && p.z > surface + 2.
                })
                .map(|(_, p)| p.z - surface)
                .collect();
            let measured = (pole.len() >= 3).then(|| q(pole, 0.95)).transpose()?;
            heads.push((xy, surface, measured));
        }
        summary.push(json!({"id":id,"tracks":s.map.way(id).unwrap().tags.get("ref"),"length_m":hi-lo,"width_m":building::shape::area(parts)/(hi-lo),"end_z":[z0,z1]}));
    }
    for (_, ring) in &canopies {
        let r = std::slice::from_ref(ring);
        let returns = within(&points, r, 6);
        let z = heights(&returns, 0.5)?;
        // Sheet and fascia are represented by one 20 cm band. The interior
        // around the waiting passengers is open down to the measured platform.
        let mut shell = band(
            level(r, |_| z - 0.2),
            level(r, |_| z),
            material::PAINTED_METAL,
            Some(material::PAINTED_METAL),
        );
        let direction = axis(ring);
        let (lo, hi) = ring
            .iter()
            .map(|p| DVec2::from_array(*p).dot(direction))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        shell["max_tolerance"] = json!(building::shape::area(r) / (hi - lo));
        s.shells.push(shell);
    }
    if let Some(ring) = terminal {
        let returns = within(&points, std::slice::from_ref(&ring), 6);
        s.roofs
            .push(roof(&ring, &returns, grade(&points)?, "depot", 4.)?);
    }
    let measured: Vec<_> = heads.iter().filter_map(|h| h.2).collect();
    let local_mount = if measured.is_empty() {
        None
    } else {
        Some(q(measured.clone(), 0.5)?)
    };
    let design = road::lighting::lighting(road::Class::Street, road::Jurisdiction::UsCa)
        .ok_or("missing regional lamp design")?;
    let fixtures = heads
        .iter()
        .map(|(xy, z, h)| lights::Light {
            what: "platform LED".into(),
            at: s
                .plan
                .position(xy.extend(z + h.or(local_mount).unwrap_or(f64::from(design.mount))))
                .to_array(),
            ground: false,
            mount: 0.,
            facing: 0.,
            phase: 0.,
            fixture: lights::Fixture::Roadway {
                lumens: design.lumens(),
                kelvin: design.kelvin,
            },
        })
        .collect();
    let set=lights::Set{format:lights::FORMAT,name:s.name.clone(),attribution:vec![s.map.attribution.clone(),s.args.attribution.clone()],lights:fixtures,sources:vec!["Mapped platform lamps with pole-class elevations where measured; remaining mounts use the station median, or the regional street design if none is measured. Representative regional LED photometry.".into()]};
    fs::write(
        light_file,
        serde_json::to_vec(&set).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    s.measurements = json!({"lamp_heads":heads.len(),"measured_mounts":measured.len(),"median_mount_m":local_mount,"stop_area":area,"platforms":summary,"canopy_ways":canopies.iter().map(|v|v.0).collect::<Vec<_>>(),"depot_way":depot});
    Ok(())
}
