//! The two rooftop footway networks and the pedestrian spine of 1 Hacker Way.
use super::*;
use std::path::Path;

pub(super) fn site(
    a: &Args,
    plan: Plan,
    map: &Extract,
    roofs: &[Value],
    owned: &mut Vec<i64>,
    file: &Path,
) -> Result<Value, String> {
    let point = |(lat, lon)| {
        plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
            .truncate()
    };
    let polygon =
        |id| -> Result<Vec<DVec2>, String> { Ok(ring(map, id)?.into_iter().map(point).collect()) };
    let line = |id| -> Result<Vec<DVec2>, String> {
        Ok(map
            .way(id)
            .and_then(|w| map.line(w))
            .ok_or_else(|| format!("missing path {id}"))?
            .into_iter()
            .map(point)
            .collect())
    };
    let mut paths = vec![];
    for roof in &roofs[..2] {
        let outline: Vec<[f64; 2]> =
            serde_json::from_value(roof["outline"].clone()).map_err(|e| e.to_string())?;
        let mut walks = vec![];
        for w in &map.ways {
            if w.tags.get("layer").map(String::as_str) != Some("2")
                || w.tags.get("highway").map(String::as_str) != Some("footway")
                || w.tags.contains_key("bridge")
            {
                continue;
            }
            let walk = line(w.id)?;
            for pair in walk.windows(2) {
                if inside(&outline, (pair[0] + pair[1]) * 0.5) {
                    walks.push([pair[0], pair[1]]);
                }
            }
        }
        paths.push(walks);
    }
    let street = line(412698955)?;
    let square = polygon(379805308)?;
    let parking = [
        196617290, 196617292, 196617316, 196617326, 196617332, 385192754, 385192755, 385192756,
        385192757, 1043534462, 1043573008, 1046261508, 1046268895,
    ]
    .map(polygon)
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    // The regional ground texture has the lanes but the lot surface hides
    // them. Keep only the parts of parking aisles inside the mapped lots.
    let lots: Vec<Vec<_>> = parking
        .iter()
        .map(|r| r.iter().map(|p| p.to_array()).collect())
        .collect();
    let mut aisles = vec![];
    for w in &map.ways {
        if w.tags.get("service").map(String::as_str) != Some("parking_aisle") {
            continue;
        }
        for pair in line(w.id)?.windows(2) {
            if lots
                .iter()
                .any(|lot| inside(lot, (pair[0] + pair[1]) * 0.5))
            {
                aisles.push([pair[0], pair[1]]);
            }
        }
    }
    // Three OSM sections include the bend at 21.
    let mut link = line(1043584897)?;
    for id in [1392852596, 1392852595] {
        link.extend(line(id)?.into_iter().skip(1));
    }
    let shelter = polygon(951644976)?;
    owned.extend([951644976, 1042769444]);
    // Waymark WMTXVQ (2017), N 37° 28.939', W 122° 08.996'.
    // https://www.waymarking.com/waymarks/WMTXVQ_Facebook_Thumbs_Up_Sign_Menlo_Park_California
    // This is the historic sign, not the 2021 replacement:
    // https://www.almanacnews.com/news/2021/10/29/facebook-changes-its-name-to-meta/
    let sign = point((37. + 28.939 / 60., -(122. + 8.996 / 60.)));
    let grade = roofs[4]["base"].as_f64().ok_or("missing entrance grade")?;
    let design = road::lighting::lighting(road::Class::Street, road::Jurisdiction::UsCa)
        .ok_or("missing street lamp")?;
    let mut lights = vec![];
    let mut mounts = street
        .iter()
        .chain(parking.iter().flat_map(|r| r.iter().step_by(4)))
        .map(|p| (*p, grade + f64::from(design.mount)))
        .collect::<Vec<_>>();
    // Place the parking fixtures just inside the perimeter, below the
    // office soffit and in the open bands of the garage.
    for i in [0, 1, 3] {
        let roof = &roofs[i];
        let outline: Vec<[f64; 2]> =
            serde_json::from_value(roof["outline"].clone()).map_err(|e| e.to_string())?;
        let base = roof["base"].as_f64().ok_or("missing parking grade")?;
        for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
            let a = DVec2::from_array(*a);
            let b = DVec2::from_array(*b);
            let d = (b - a).normalize_or_zero().perp();
            let count = (a.distance(b) / 28.).ceil() as usize;
            for j in 0..count {
                let p = a.lerp(b, (j as f64 + 0.5) / count as f64);
                mounts.push((
                    if inside(&outline, p + d) {
                        p + d
                    } else {
                        p - d
                    },
                    base + 3.7,
                ));
            }
        }
    }
    for (p, z) in mounts {
        if lights
            .iter()
            .any(|(q, _): &(DVec2, lights::Light)| q.distance(p) < 20.)
        {
            continue;
        }
        lights.push((
            p,
            lights::Light {
                what: "Campus LED".into(),
                at: plan.position(p.extend(z)).to_array(),
                ground: false,
                mount: 0.,
                facing: 0.,
                phase: 0.,
                fixture: lights::Fixture::Roadway {
                    lumens: design.lumens(),
                    kelvin: design.kelvin,
                },
            },
        ));
    }
    let set = lights::Set {
        format: lights::FORMAT,
        name: a.name.clone(),
        attribution: vec![map.attribution.clone(), a.attribution.clone()],
        lights: lights.into_iter().map(|(_, l)| l).collect(),
        sources: vec!["Estimated mounts and California street photometry at the car parks and pedestrian street.".into()],
    };
    fs::write(file, serde_json::to_vec(&set).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(
        json!({ "paths":paths,"aisles":aisles,"street":street,"parking":parking,"square":square,"sign":sign,"link":link,"shelter":shelter }),
    )
}
