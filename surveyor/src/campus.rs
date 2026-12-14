//! Estimate campus lights along mapped walks and access lanes. The roof
//! gardens have no mapped paths. Keep the lamps at ground level.
use super::*;

pub(super) fn lamps(
    a: &Args,
    map: &Extract,
    plan: Plan,
    roofs: &[Value],
    file: &std::path::Path,
) -> Result<(), String> {
    let design = road::lighting::lighting(road::Class::Street, road::Jurisdiction::UsCa)
        .ok_or("missing street lamp")?;
    let mut mounts = vec![];
    let buildings: Vec<(Vec<[f64; 2]>, f64)> = roofs
        .iter()
        .map(|roof| {
            let ring =
                serde_json::from_value(roof["outline"].clone()).map_err(|e| e.to_string())?;
            let base = roof["base"].as_f64().ok_or("missing grade")?;
            Ok::<_, String>((ring, base))
        })
        .collect::<Result<_, _>>()?;
    for way in &map.ways {
        if !matches!(
            way.tags.get("highway").map(String::as_str),
            Some("footway" | "path" | "cycleway" | "service")
        ) {
            continue;
        }
        let Some(line) = map.line(way) else { continue };
        for (lat, lon) in line {
            let p = plan
                .of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                .truncate();
            if buildings.iter().any(|(ring, _)| inside(ring, p)) {
                continue;
            }
            let near = buildings.iter().find(|(ring, _)| {
                ring.iter()
                    .zip(ring.iter().cycle().skip(1))
                    .any(|(&a, &b)| {
                        let a = DVec2::from_array(a);
                        let d = DVec2::from_array(b) - a;
                        let q = a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.);
                        p.distance_squared(q) < 30. * 30.
                    })
            });
            if let Some((_, base)) = near {
                if mounts
                    .iter()
                    .all(|(q, _): &(DVec2, f64)| p.distance_squared(*q) > 32. * 32.)
                {
                    mounts.push((p, *base));
                }
            }
        }
    }
    let lights = mounts
        .into_iter()
        .map(|(p, base)| lights::Light {
            what: "Campus LED".into(),
            at: plan
                .position(p.extend(base + f64::from(design.mount)))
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
    let set = lights::Set {
        format: lights::FORMAT,
        name: a.name.clone(),
        attribution: vec![map.attribution.clone(), a.attribution.clone()],
        lights,
        sources: vec![
            "Estimated mounts on mapped campus paths with California street photometry.".into(),
        ],
    };
    fs::write(file, serde_json::to_vec(&set).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

// The pedestrian plaza and sand court occupy the two open spaces between
// 40 and 43 and between 41 and 42. Only keep paths across the courtyard.
pub(super) fn courtyard(map: &Extract, plan: Plan) -> Result<Value, String> {
    let local = |(lat, lon)| {
        plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
            .truncate()
    };
    let polygon = |way| -> Result<Vec<DVec2>, String> {
        Ok(ring(map, way)?.into_iter().map(local).collect())
    };
    let plaza = polygon(24443262)?;
    let sand = polygon(189864547)?;
    let mut walks = vec![];
    for id in [
        24443351, 24443355, 546725596, 546725597, 546725599, 546725600, 546725602,
    ] {
        let line = map
            .way(id)
            .and_then(|w| map.line(w))
            .ok_or_else(|| format!("missing courtyard walk {id}"))?;
        for pair in line.windows(2) {
            let a = local(pair[0]);
            let b = local(pair[1]);
            if a.distance(b) > 0.1 {
                walks.push([a, b]);
            }
        }
    }
    Ok(json!({"sand":sand,"plaza":plaza,"walks":walks}))
}
