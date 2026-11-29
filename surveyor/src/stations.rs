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
    island_edges: bool,
    roof_class: u8,
    depot_finish: Option<(u8, u8)>,
) -> Result<(), String> {
    let rel = s
        .map
        .relations
        .iter()
        .find(|r| r.id == area)
        .ok_or("unknown stop area")?;
    let mut platform_ids = vec![];
    let mut mapped = vec![];
    let mut closed = vec![];
    for member in rel
        .members
        .iter()
        .filter(|m| m.role == "platform" && m.kind == landmark::osm::Kind::Way)
    {
        let w = s.map.way(member.id).ok_or("missing mapped platform")?;
        let is_ring = w.nodes.first() == w.nodes.last();
        let coords = if is_ring {
            s.ring(&w.nodes, true)?
        } else {
            s.map
                .line(w)
                .ok_or("incomplete platform line")?
                .into_iter()
                .map(|(lat, lon)| {
                    s.plan
                        .of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                        .truncate()
                        .to_array()
                })
                .collect()
        };
        s.ways.insert(w.id);
        platform_ids.push(vec![w.id]);
        mapped.push(coords);
        closed.push(is_ring);
    }
    if mapped.is_empty() {
        return Err("stop area has no mapped platforms".into());
    }
    if island_edges {
        if closed != [false, false] {
            return Err("centre island needs two open boarding edges".into());
        }
        let second = mapped.pop().unwrap();
        mapped[0] = platforms::joined(std::mem::take(&mut mapped[0]), second);
        let id = platform_ids.pop().unwrap()[0];
        platform_ids[0].push(id);
        closed = vec![true];
    }
    let terminal = depot.map(|id| s.way(id)).transpose()?;
    let mut bounds = mapped.clone();
    bounds.extend(terminal.iter().cloned());
    // The width fitter needs returns on both sides of each unclosed line.
    for (line, closed) in mapped.iter().zip(&closed) {
        if !closed {
            bounds.push(line.iter().map(|p| [p[0] - 16., p[1] - 16.]).collect());
            bounds.push(line.iter().map(|p| [p[0] + 16., p[1] + 16.]).collect());
        }
    }
    let points = s.points(&bounds)?;
    let mut rings = vec![];
    for ((line, closed), ids) in mapped.into_iter().zip(closed).zip(&platform_ids) {
        rings.push(if closed {
            line
        } else {
            platforms::measured_outline(&line, &points)
                .map_err(|e| format!("platform {ids:?}: {e}"))?
        });
    }
    let mut canopies = vec![];
    for way in &s.map.ways {
        let t = &way.tags;
        if !(t.get("building").is_some_and(|v| v == "roof")
            || t.get("amenity").is_some_and(|v| v == "shelter"))
            || way.nodes.first() != way.nodes.last()
        {
            continue;
        }
        let footprint = s.ring(&way.nodes, true)?;
        let ct = building::shape::centroid(std::slice::from_ref(&footprint));
        if rel
            .members
            .iter()
            .any(|m| m.kind == landmark::osm::Kind::Way && m.id == way.id)
            || rings
                .iter()
                .any(|r| building::shape::contains(std::slice::from_ref(r), ct))
        {
            canopies.push((way.id, footprint));
        }
    }
    laps::lap("read station extent");
    let mut summary = vec![];
    let mut heads = vec![];
    let mut node_shelters = vec![];
    let mut unresolved_nodes = BTreeSet::new();
    for (ids, ring) in platform_ids.iter().zip(&rings) {
        let id = ids[0];
        let parts = std::slice::from_ref(ring);
        // Ground-class points supply the paved surface. A viaduct may be
        // classified as bridge deck; under a canopy its floor can also be
        // unclassified. Prefer the deck when it has echoes in this footprint.
        let deck = within(&points, parts, 17);
        let mut ground = within(&points, parts, 2);
        let unclassified = within(&points, parts, 1);
        if deck.len() > ground.len() && deck.len() >= 20 {
            ground = deck;
        }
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
            let select = |samples: &[DVec3]| -> Vec<DVec3> {
                samples
                    .iter()
                    .filter(|p| {
                        let x = (project(p.truncate()) - lo) / (hi - lo);
                        if right { x > 0.75 } else { x < 0.25 }
                    })
                    .copied()
                    .collect()
            };
            let mut pts = select(&ground);
            if pts.len() < 5 {
                pts = select(&unclassified);
                if pts.len() < 5 {
                    return Err(format!(
                        "unmeasured platform end on {id}, ground {}, unclassified {}",
                        ground.len(),
                        unclassified.len()
                    ));
                }
                // Low returns exclude benches and waiting shelters.
                let floor = heights(&pts, 0.2)?;
                pts.retain(|p| (p.z - floor).abs() < 0.15);
                if pts.len() < 5 {
                    return Err(format!("unresolved platform floor on {id}"));
                }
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
        let mut platform = band(
            level(parts, |p| z(p) - 1.),
            level(parts, z),
            material::FORMED_CONCRETE,
            Some(material::FORMED_CONCRETE),
        );
        // Keep the opposite boarding edges separated at coarse levels. Otherwise
        // a collapsed outline falls back to the full set of original vertices.
        let width = building::shape::area(parts) / (hi - lo);
        platform["outline_tolerance_limit"] = json!(width / 3.);
        s.shells.push(platform);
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
        for node in s
            .map
            .nodes
            .iter()
            .filter(|n| n.tags.get("amenity").is_some_and(|v| v == "shelter"))
        {
            let at = s
                .plan
                .of(geodesy::to_ecef(Geodetic::from_degrees(
                    node.lat, node.lon, 0.,
                )))
                .truncate();
            if !building::shape::contains(parts, at.to_array())
                || canopies
                    .iter()
                    .any(|(_, r)| building::shape::contains(std::slice::from_ref(r), at.to_array()))
            {
                continue;
            }
            if let Some((outline, top)) = platforms::shelter(at, dir, z(at), &points, roof_class) {
                node_shelters.push((node.id, outline, top));
            } else {
                unresolved_nodes.insert(node.id);
            }
        }
        let refs: Vec<_> = ids
            .iter()
            .filter_map(|id| s.map.way(*id)?.tags.get("ref"))
            .map(String::as_str)
            .collect();
        summary.push(json!({"id":id,"osm_ways":ids,"tracks":refs.join(";"),"length_m":hi-lo,"width_m":width,"end_z":[z0,z1]}));
    }
    let mut measured_canopies = Vec::new();
    let mut unresolved = Vec::new();
    for (canopy, ring) in &canopies {
        let r = std::slice::from_ref(ring);
        let returns = within(&points, r, roof_class);
        let z = if returns.len() >= 5 {
            heights(&returns, 0.5)?
        } else {
            let ground = within(&points, r, 2);
            let base = if ground.len() >= 5 {
                heights(&ground, 0.5)?
            } else {
                grade(&points)?
            };
            let overhead: Vec<_> = within(&points, r, 1)
                .into_iter()
                .filter(|p| p.z > base + 2.)
                .collect();
            let tagged = s
                .map
                .way(*canopy)
                .and_then(|w| w.tags.get("height"))
                .and_then(|v| v.parse::<f64>().ok());
            if overhead.len() >= 8 {
                let top = heights(&overhead, 0.75)?;
                if overhead.iter().filter(|p| (p.z - top).abs() < 0.35).count() * 2
                    >= overhead.len()
                {
                    top
                } else if let Some(h) = tagged {
                    base + h
                } else {
                    unresolved.push(*canopy);
                    continue;
                }
            } else if let Some(h) = tagged {
                base + h
            } else {
                unresolved.push(*canopy);
                continue;
            }
        };
        s.ways.insert(*canopy);
        measured_canopies.push(*canopy);
        // Sheet and fascia are represented by one 20 cm band. The interior
        // around the waiting passengers is open down to the measured platform.
        let mut shell = band(
            level(r, |_| z - 0.2),
            level(r, |_| z),
            material::CANOPY_METAL,
            Some(material::CANOPY_METAL),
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
    for (_, ring, top) in &node_shelters {
        let r = std::slice::from_ref(ring);
        let mut shell = band(
            level(r, |_| top - 0.2),
            level(r, |_| *top),
            material::CANOPY_METAL,
            Some(material::CANOPY_METAL),
        );
        let direction = axis(ring);
        let projected: Vec<_> = ring
            .iter()
            .map(|p| DVec2::from_array(*p).dot(direction))
            .collect();
        let length = projected.iter().copied().reduce(f64::max).unwrap()
            - projected.iter().copied().reduce(f64::min).unwrap();
        shell["max_tolerance"] = json!(building::shape::area(r) / length);
        s.shells.push(shell);
    }
    if let Some(ring) = terminal {
        let returns = within(&points, std::slice::from_ref(&ring), roof_class);
        // Measure grade at the depot itself. An elevated railway on the other
        // side of the station can be several metres above its forecourt.
        let adjacent: Vec<_> = points
            .iter()
            .filter(|(class, _)| *class == 2)
            .filter_map(|(_, p)| {
                let near = ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| {
                    let a = DVec2::from_array(*a);
                    let edge = DVec2::from_array(*b) - a;
                    let delta = p.truncate() - a;
                    let u = (delta.dot(edge) / edge.length_squared()).clamp(0., 1.);
                    (delta - u * edge).length_squared() <= 16.
                });
                near.then_some(p.z)
            })
            .collect();
        let base = q(adjacent, 0.5).map_err(|_| "missing ground at the depot")?;
        let brick_hall = depot_finish.is_some_and(|(w, _)| w == material::TAPESTRY_BRICK);
        let cell = if brick_hall { 1.5 } else { 3. };
        let mut sheet = roof_grid(&ring, &returns, base, "depot", 4., cell)?;
        if brick_hall {
            // California HSR cultural resources inventory 0497: three tall
            // glazed arches across the central three-storey hall, rectangular
            // casements in the lower wings. Find the hall's longitudinal
            // limits at the jump in median roof height, in sections along
            // the mapped depot. No windows on the blank short end walls.
            let axis = axis(&ring);
            let mut rows = BTreeMap::<i32, Vec<f64>>::new();
            for p in &returns {
                rows.entry((p.truncate().dot(axis) / cell).floor() as i32)
                    .or_default()
                    .push(p.z);
            }
            let rows = rows
                .into_iter()
                .map(|(i, z)| Ok((i, q(z, 0.5)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let mut heights: Vec<f64> = rows.iter().map(|r| r.1).collect();
            heights.sort_unstable_by(f64::total_cmp);
            // The largest gap above the median separates the high roof.
            let gap = heights[heights.len() / 2..]
                .windows(2)
                .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
                .ok_or("no measured hall roof")?;
            let high: Vec<_> = rows.iter().filter(|r| r.1 >= gap[1]).collect();
            let lo = high.first().ok_or("missing high hall")?.0 as f64 * cell;
            let hi = (high.last().unwrap().0 + 1) as f64 * cell;
            sheet["hall"] = json!({"axis":axis,"ends":[lo,hi]});
        }
        let way = s.map.way(depot.unwrap()).ok_or("missing depot")?;
        if way.tags.get("layer").is_some_and(|v| v == "1") {
            // Airborne lidar gives the roof of the elevated Millbrae concourse.
            // Without an underside elevation, leave the space below its roof open.
            sheet["roof_only"] = json!(true);
        }
        if let Some((wall, cap)) = depot_finish {
            sheet["wall_material"] = json!(wall);
            sheet["roof_material"] = json!(cap);
        }
        s.roofs.push(sheet);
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
    s.measurements = json!({"lamp_heads":heads.len(),"measured_mounts":measured.len(),"median_mount_m":local_mount,"stop_area":area,"platforms":summary,"canopy_ways":measured_canopies,"unresolved_canopy_ways":unresolved,"shelter_nodes":node_shelters.iter().map(|v|v.0).collect::<Vec<_>>(),"unresolved_shelter_nodes":unresolved_nodes,"depot_way":depot});
    Ok(())
}
