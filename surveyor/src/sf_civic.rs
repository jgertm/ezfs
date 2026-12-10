//! Civic Center exterior surfaces from the Golden Gate lidar and the mapped building parts.
use super::*;
use landmark::mesh::material;

pub(super) fn hall(s: &mut Survey, building: i64, glass: bool) -> Result<(), String> {
    let outline = s.way(building)?;
    let rings = std::slice::from_ref(&outline);
    let cloud = s.points(rings)?;
    let base = grade(&cloud)?;
    // The 2010 Golden Gate survey uses class 4 for above-ground structures.
    let pts = within(&cloud, rings, 4);
    let samples = roof_samples(&outline, &pts, base)?;
    let upper = heights(&samples, 0.9)?;
    let roofs: Vec<_> = samples
        .iter()
        .copied()
        .filter(|p| p.z > base + 0.38 * (upper - base))
        .collect();
    let deck = heights(&roofs, 0.18)?;
    let bays = if building == 24446086 || glass {
        material::CIVIC_CASEMENT
    } else {
        material::CIVIC_ARCH
    };
    let height = deck - base;
    for (lo, hi, wall) in [
        (0., 0.22, material::CIVIC_GRANITE),
        (0.22, 0.83, bays),
        (0.83, 1., material::CIVIC_CASEMENT),
    ] {
        let mut shell = band(
            level(rings, |_| base + lo * height),
            level(rings, |_| base + hi * height),
            wall,
            (hi == 1.).then_some(material::METAL_ROOF),
        );
        if lo > 0. {
            shell["window_spacing"] =
                json!([4.2, if wall == material::CIVIC_ARCH { 9. } else { 5. }]);
        }
        if glass && hi == 0.83 {
            shell["glazed_front"] = json!(DVec2::ONE.normalize());
        }
        s.shells.push(shell);
    }
    terraces(s, &outline, &samples, deck, building)?;
    // OSM end nodes of the loggias on Van Ness Avenue, southwest to northwest.
    let front = match building {
        32865161 => Some([370199316, 370199317]),
        32865757 => Some([370204158, 370204161]),
        _ => None,
    };
    if let Some(ids) = front {
        let mut ends = [DVec2::ZERO; 2];
        for (end, id) in ends.iter_mut().zip(ids) {
            let n = s.map.node(id).ok_or("missing loggia end")?;
            *end = s
                .plan
                .of(geodesy::to_ecef(Geodetic::from_degrees(n.lat, n.lon, 0.)))
                .truncate();
        }
        let [start, end] = ends;
        let axis = (end - start).normalize();
        let length = end.distance(start);
        let near: Vec<_> = pts
            .iter()
            .filter(|p| {
                let d = p.truncate() - start;
                (0.0..length).contains(&d.dot(axis)) && d.dot(axis.perp()).abs() < 6.
            })
            .copied()
            .collect();
        let cornice = heights(&near, 0.85)? - base;
        // SF Landmark 84, p. 6: eight pairs of Doric columns frame seven arches.
        // https://sfplanninggis.org/docs/landmarks_and_districts/LM84.pdf
        let spacing = length / 8.;
        for i in 0..8 {
            for offset in [-0.13, 0.13] {
                let xy = start + axis * ((i as f64 + 0.5 + offset) * spacing) - axis.perp() * 0.75;
                shaft(
                    s,
                    xy,
                    spacing * 0.09,
                    base + cornice * 0.24,
                    base + cornice * 0.85,
                );
            }
        }
    }

    s.measurements = json!({"outline":outline,"grade":base,"height":heights(&pts,0.999)?-base});
    Ok(())
}

/// Group the echoes in cells aligned with the longest exterior wall. The
/// histogram supplies a common elevation for each group of level cells.
fn terraces(
    s: &mut Survey,
    outline: &Ring,
    pts: &[DVec3],
    deck: f64,
    building: i64,
) -> Result<(), String> {
    let axis = outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .map(|(a, b)| DVec2::from_array(*b) - DVec2::from_array(*a))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .ok_or("missing wall")?
        .normalize();
    let across = axis.perp();
    let pitch = 4.;
    let xy = |x: i32, y: i32| (axis * x as f64 + across * y as f64) * pitch;
    let mut cells = BTreeMap::<(i32, i32), Vec<f64>>::new();
    for p in pts {
        let v = p.truncate();
        cells
            .entry((
                (v.dot(axis) / pitch).floor() as i32,
                (v.dot(across) / pitch).floor() as i32,
            ))
            .or_default()
            .push(p.z);
    }
    if matches!(building, 25759141 | 32865746) {
        let threshold = if building == 25759141 {
            deck + 2.5
        } else {
            heights(pts, 0.55)? - 1.5
        };
        let raised: Vec<_> = pts.iter().copied().filter(|p| p.z > threshold).collect();
        let limits = |dir: DVec2| -> Result<(f64, f64), String> {
            let offsets: Vec<_> = raised.iter().map(|p| dir.dot(p.truncate())).collect();
            Ok((
                q(offsets.clone(), 0.025)? - pitch / 2.,
                q(offsets, 0.975)? + pitch / 2.,
            ))
        };
        let (u0, u1) = limits(axis)?;
        let (v0, v1) = limits(across)?;
        let center = axis * (u0 + u1) / 2. + across * (v0 + v1) / 2.;
        let radii = DVec2::new((u1 - u0) / 2., (v1 - v0) / 2.);
        let radial = |p: DVec2| {
            let d = p - center;
            (DVec2::new(axis.dot(d), across.dot(d)) / radii).length()
        };
        let mut profile = Vec::new();
        for (outer, inner) in [
            (1., 0.8),
            (0.78, 0.58),
            (0.55, 0.35),
            (0.32, 0.12),
            (0.10, 0.),
        ] {
            let z = raised
                .iter()
                .filter(|p| (inner..=outer).contains(&radial(p.truncate())))
                .map(|p| p.z)
                .collect::<Vec<_>>();
            if z.len() >= 3 {
                profile.push((outer, q(z, 0.5)?));
            }
        }
        let contour = |r: f64, h: f64| {
            vec![
                (0..16)
                    .map(|i| {
                        let a =
                            DVec2::from_angle(std::f64::consts::TAU * i as f64 / 16.) * radii * r;
                        (center + axis * a.x + across * a.y).extend(h)
                    })
                    .collect(),
            ]
        };
        if let Some(&(r, z)) = profile.first() {
            let mut skirt = band(
                contour(r, deck),
                contour(r, z),
                if building == 32865746 {
                    material::WHITE_QUARTZ
                } else {
                    material::CIVIC_GRANITE
                },
                None,
            );
            skirt["outline_tolerance_limit"] = json!(0.);
            skirt["preserve_small_faces"] = json!(true);
            s.shells.push(skirt);
            for (i, pair) in profile.windows(2).enumerate() {
                let [(r0, z0), (r1, z1)] = [pair[0], pair[1]];
                let mut panel = band(
                    contour(r0, z0),
                    contour(r1, z1),
                    material::METAL_ROOF,
                    (i + 2 == profile.len()).then_some(material::METAL_ROOF),
                );
                panel["preserve_small_faces"] = json!(true);
                panel["outline_tolerance_limit"] = json!(0.);
                s.shells.push(panel);
            }
            cells.retain(|&(x, y), _| radial((xy(x, y) + xy(x + 1, y + 1)) * 0.5) > 1.1);
        }
    }
    let mut bins = BTreeMap::<i32, Vec<f64>>::new();
    let mut tiles = BTreeMap::new();
    for ((x, y), zs) in cells {
        let z = q(zs, 0.5)?;
        if z < deck + 1.4
            || ![(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)]
                .into_iter()
                .all(|(i, j)| {
                    building::shape::contains(std::slice::from_ref(outline), xy(i, j).to_array())
                })
        {
            continue;
        }
        let k = ((z - deck) / 2.).round() as i32;
        bins.entry(k).or_default().push(z);
        tiles.insert((x, y), k);
    }
    let levels = bins
        .into_iter()
        .filter(|(_, v)| v.len() >= 5)
        .map(|(k, v)| Ok((k, q(v, 0.5)?)))
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    while let Some((&(x, y), &k)) = tiles.first_key_value() {
        let mut end = x + 1;
        while tiles.get(&(end, y)) == Some(&k) {
            end += 1;
        }
        let mut back = y + 1;
        while (x..end).all(|i| tiles.get(&(i, back)) == Some(&k)) {
            back += 1;
        }
        for i in x..end {
            for j in y..back {
                tiles.remove(&(i, j));
            }
        }
        let Some(&top) = levels.get(&k) else {
            continue;
        };
        if (end - x) * (back - y) < 3 {
            continue;
        }
        let corners = vec![
            vec![xy(x, y), xy(end, y), xy(end, back), xy(x, back)]
                .into_iter()
                .map(|p| p.to_array())
                .collect(),
        ];
        let mut shell = band(
            level(&corners, |_| deck),
            level(&corners, |_| top),
            material::CIVIC_GRANITE,
            Some(material::METAL_ROOF),
        );
        shell["max_tolerance"] = json!(((end - x).min(back - y) as f64 * pitch).min(12.8));
        s.shells.push(shell);
    }
    Ok(())
}

/// Keep roof returns inside the eave. Facade and pavement echoes at the
/// perimeter otherwise produce deep notches in an almost level parapet.
fn roof_samples(outline: &Ring, points: &[DVec3], base: f64) -> Result<Vec<DVec3>, String> {
    let mut cells = BTreeMap::<(i32, i32), Vec<f64>>::new();
    for p in points.iter().filter(|p| p.z > base + 2.) {
        let xy = p.truncate();
        let near_edge = outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .any(|(a, b)| {
                let a = DVec2::from_array(*a);
                let ab = DVec2::from_array(*b) - a;
                let t = ((xy - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0., 1.);
                xy.distance_squared(a + t * ab) < 2.25
            });
        if !near_edge {
            cells
                .entry(((xy.x / 3.).floor() as i32, (xy.y / 3.).floor() as i32))
                .or_default()
                .push(p.z);
        }
    }
    let tops = cells
        .into_iter()
        .map(|(k, v)| Ok((k, q(v, 0.85)?)))
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    let mut samples = Vec::with_capacity(tops.len());
    for &(x, y) in tops.keys() {
        let mut around = vec![];
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                if let Some(h) = tops.get(&(i, j)) {
                    around.push(*h);
                }
            }
        }
        samples.push(DVec3::new(
            (x as f64 + 0.5) * 3.,
            (y as f64 + 0.5) * 3.,
            q(around, 0.5)?,
        ));
    }
    Ok(samples)
}

// SF Planning's Civic Center Study, p. 23, puts the office wing at about 80 ft.
// https://archives.sfplanning.org/CivicCenterPublicRealmPlan/civiccentersf.org/wp-content/uploads/1994-Civic-Center-Study.pdf
const WING_HEIGHT: f64 = 80. * 0.3048;
pub(super) fn city_hall(s: &mut Survey, outline_id: i64, group: i64) -> Result<(), String> {
    use landmark::osm::Kind;
    let outline = s.relation(outline_id)?;
    let cloud = s.points(&outline)?;
    let base = grade(&cloud)?;
    let parts = s
        .map
        .relations
        .iter()
        .find(|r| r.id == group)
        .ok_or("missing City Hall group")?;
    s.relations.insert(group);
    for m in &parts.members {
        if m.role != "part" {
            continue;
        }
        let tags = match m.kind {
            Kind::Way => s.map.way(m.id).map(|w| &w.tags),
            Kind::Relation => s
                .map
                .relations
                .iter()
                .find(|r| r.id == m.id)
                .map(|r| &r.tags),
            _ => None,
        }
        .ok_or("missing City Hall part")?;
        let Some(height) = tags.get("height") else {
            continue;
        };
        let mut top: f64 = height.parse().map_err(|_| "invalid part height")?;
        let bottom: f64 = tags
            .get("min_height")
            .map(String::as_str)
            .unwrap_or("0")
            .parse()
            .map_err(|_| "invalid part base")?;
        // City Hall docent presentation, p. 6: the lantern rises 307 ft 6 in.
        // https://www.sf.gov/sites/default/files/2021-12/12746-DocentPresentation.pdf
        if m.id == 494810820 {
            top = 307.5 * 0.3048;
        }
        let shape = tags.get("roof:shape").map(String::as_str);
        let sections = if m.kind == Kind::Way {
            vec![vec![s.way(m.id)?]]
        } else {
            let rel = s
                .map
                .relations
                .iter()
                .find(|r| r.id == m.id)
                .ok_or("missing part relation")?;
            if rel.members.iter().any(|v| v.role == "inner") {
                vec![s.relation(m.id)?]
            } else {
                s.relations.insert(m.id);
                let mut ways = vec![];
                for w in rel.members.iter().filter(|v| v.role == "outer") {
                    s.ways.insert(w.id);
                    ways.push(s.map.way(w.id).ok_or("missing part contour")?.nodes.clone());
                }
                rings::rings_of(ways)
                    .into_iter()
                    .map(|r| Ok(vec![s.ring(&r, true)?]))
                    .collect::<Result<Vec<_>, String>>()?
            }
        };
        for mut rings in sections {
            // SEAONC gives 112 ft across the outer dome assembly. HABS CAL-1881
            // gives 86 ft at the springing line, 191 ft above grade.
            // https://legacy.seaonc.org/structure/sf-city-hall/
            // https://tile.loc.gov/storage-services/master/pnp/habshaer/ca/ca0600/ca0633/data/ca0633data.pdf
            if matches!(m.id, 494810790 | 494810785) {
                let radius = (building::shape::area(&rings) / std::f64::consts::PI).sqrt();
                let ct = DVec2::from_array(building::shape::centroid(&rings));
                let target = if m.id == 494810790 { 112. } else { 86. } * 0.3048 / 2.;
                for p in rings.iter_mut().flatten() {
                    *p = (ct + (DVec2::from_array(*p) - ct) * target / radius).to_array();
                }
            }
            let wing_level = |z: f64| if z <= 30. { z * WING_HEIGHT / 30. } else { z };
            let bottom = if m.id == 494810785 {
                191. * 0.3048
            } else {
                wing_level(bottom)
            };
            let top = if m.id == 494810841 {
                191. * 0.3048
            } else {
                wing_level(top)
            };
            let curved = shape == Some("dome");
            let pointed = shape == Some("pyramidal") && top > 80.;
            if curved || pointed {
                let ct = DVec2::from_array(building::shape::centroid(&rings));
                let mat = if pointed {
                    material::GOLD_FINISH
                } else {
                    material::CIVIC_COPPER
                };
                let steps = if curved { 8 } else { 1 };
                let rim = (building::shape::area(&rings) / std::f64::consts::PI).sqrt();
                let samples = within(&cloud, &rings, 4);
                let mut sections = vec![(1., base + bottom)];
                for i in 1..steps {
                    let angle = i as f64 / steps as f64 * std::f64::consts::FRAC_PI_2;
                    let (rise, radius) = angle.sin_cos();
                    let z = samples
                        .iter()
                        .filter(|p| {
                            (p.truncate().distance(ct) - radius * rim).abs() < 0.65
                                && (base + bottom..=base + top).contains(&p.z)
                        })
                        .map(|p| p.z)
                        .collect::<Vec<_>>();
                    // The small lantern has few echoes. Interpolate a round cap
                    // where the survey has fewer than three returns in an annulus.
                    let z = if z.len() >= 3 {
                        q(z, 0.5)?
                    } else {
                        base + bottom + (top - bottom) * rise
                    };
                    sections.push((radius, z.max(sections.last().unwrap().1)));
                }
                sections.push((0.012, base + top));
                let contour = |i: usize| {
                    let (radius, z) = sections[i];
                    vec![
                        rings[0]
                            .iter()
                            .map(|p| (ct + (DVec2::from_array(*p) - ct) * radius).extend(z))
                            .collect(),
                    ]
                };
                for i in 0..steps {
                    if m.id == 494810785 {
                        for j in (0..rings[0].len()).step_by(4) {
                            let rib = |tier: usize| {
                                let (r, z) = sections[tier];
                                let ray = DVec2::from_array(rings[0][j]) - ct;
                                let p = ct + ray * r;
                                let side = ray.normalize().perp() * 0.14;
                                let face = p + ray.normalize() * 0.12;
                                vec![vec![
                                    (p - side).extend(z),
                                    (face - side).extend(z + 0.07),
                                    (face + side).extend(z + 0.07),
                                    (p + side).extend(z),
                                ]]
                            };
                            let mut trim = band(rib(i), rib(i + 1), material::GOLD_FINISH, None);
                            trim["max_tolerance"] = json!(0.65);
                            trim["preserve_small_faces"] = json!(true);
                            s.shells.push(trim);
                        }
                    }
                    let mut skin = band(
                        contour(i),
                        contour(i + 1),
                        mat,
                        (i + 1 == steps).then_some(mat),
                    );
                    // Adjacent curved panels share a profile. Keep shallow panels
                    // at the springing line when their vertical rise is subpixel.
                    skin["preserve_small_faces"] = json!(true);
                    skin["outline_tolerance_limit"] = json!(1.4);
                    s.shells.push(skin);
                }
            } else {
                if m.id == 494810787 {
                    drum(s, &rings, base + bottom, base + top);
                    continue;
                }
                let mat = if bottom >= 74. {
                    material::GOLD_FINISH
                } else {
                    material::CIVIC_GRANITE
                };
                let shell = band(
                    level(&rings, |_| base + bottom),
                    level(&rings, |_| base + top),
                    mat,
                    Some(material::METAL_ROOF),
                );
                if m.id == 7445290 {
                    for (lo, hi, wall) in [
                        (0., 0.22, material::CIVIC_GRANITE),
                        (0.22, 0.80, material::CIVIC_ARCH),
                        (0.80, 1., material::CIVIC_CASEMENT),
                    ] {
                        let mut facade = band(
                            level(&rings, |_| base + bottom + (top - bottom) * lo),
                            level(&rings, |_| base + bottom + (top - bottom) * hi),
                            wall,
                            (hi == 1.).then_some(material::METAL_ROOF),
                        );
                        if lo > 0. {
                            facade["window_spacing"] = json!([4.8, 8.]);
                        }
                        s.shells.push(facade);
                    }
                    continue;
                }
                s.shells.push(shell);
            }
        }
    }
    distant_city_hall(s, &outline, base)?;
    s.measurements = json!({"outline":outline[0],"grade":base,"courts":outline.len()-1});
    Ok(())
}

fn drum(s: &mut Survey, rings: &[Ring], low: f64, high: f64) {
    let centre = DVec2::from_array(building::shape::centroid(rings));
    let radius = (building::shape::area(rings) / std::f64::consts::PI).sqrt();
    let inner = vec![
        rings[0]
            .iter()
            .map(|p| (centre + (DVec2::from_array(*p) - centre) * 0.89).to_array())
            .collect(),
    ];
    s.shells.push(band(
        level(&inner, |_| low),
        level(&inner, |_| high),
        material::CIVIC_GRANITE,
        None,
    ));
    // The City Hall Dome Virtual Tour counts 32 columns around the drum.
    // https://sfch.budryerson.com/sfch_dome.html
    for i in 0..32 {
        let pos = centre + radius * DVec2::from_angle(std::f64::consts::TAU * i as f64 / 32.);
        let width = radius * 0.038;
        shaft(s, pos, width, low, high);
    }
}

fn shaft(s: &mut Survey, centre: DVec2, radius: f64, low: f64, high: f64) {
    let ring = vec![
        (0..8)
            .map(|j| {
                (centre + radius * DVec2::from_angle(std::f64::consts::TAU * j as f64 / 8.))
                    .to_array()
            })
            .collect(),
    ];
    let mut shaft = band(
        level(&ring, |_| low),
        level(&ring, |_| high),
        material::CIVIC_GRANITE,
        None,
    );
    shaft["max_tolerance"] = json!(2. * radius);
    s.shells.push(shaft);
}

pub(super) fn plazas(
    s: &Survey,
    pavement: &std::path::Path,
    lights: &std::path::Path,
) -> Result<(), String> {
    let plazas = [s.mapped_relation(1735770)?, s.mapped_relation(1735771)?];
    let areas: Vec<_> = plazas
        .iter()
        .map(|r| json!({"kind":1,"outline":r[0],"holes":r[1..]}))
        .collect();
    let grade = s.measurements["grade"]
        .as_f64()
        .ok_or("missing surveyed grade")?;
    let p = json!({"plan":s.plan,"height":landmark::plan::height_of(s.plan.position(DVec3::Z * grade)),"areas":areas,"marks":[]});
    fs::write(pavement, p.to_string()).map_err(|e| e.to_string())?;
    let design = road::lighting::lighting(road::Class::Street, road::Jurisdiction::UsCa)
        .ok_or("no regional lamp design")?;
    let mut fixtures = vec![];
    for n in &s.map.nodes {
        if !n.tags.get("highway").is_some_and(|v| v == "street_lamp") {
            continue;
        }
        let at = geodesy::to_ecef(Geodetic::from_degrees(n.lat, n.lon, 0.));
        let xy = s.plan.of(at).truncate().to_array();
        if plazas
            .iter()
            .any(|r| building::shape::contains(&r[..1], xy))
        {
            fixtures.push(lights::Light {
                what: "plaza lamp".into(),
                at: at.to_array(),
                mount: design.mount,
                ground: true,
                facing: 0.,
                phase: 0.,
                fixture: lights::Fixture::Roadway {
                    lumens: design.lumens(),
                    kelvin: design.kelvin,
                },
            });
        }
    }
    // The lighting designer describes the dome's metal-halide illumination:
    // https://hlblighting.com/project/san-francisco-city-hall/
    // Model two representative rings of downlights at the mapped cornices.
    // The number and flux are visual estimates, not a luminaire inventory.
    for (way, count) in [(494810841, 8), (494810826, 4)] {
        let cornice = s.map.way(way).ok_or("missing cornice for dome lights")?;
        let ring = vec![s.ring(&cornice.nodes, true)?];
        let centre = DVec2::from_array(building::shape::centroid(&ring));
        let radius = (building::shape::area(&ring) / std::f64::consts::PI).sqrt();
        let elevation: f64 = cornice
            .tags
            .get("height")
            .ok_or("missing cornice height")?
            .parse()
            .map_err(|_| "invalid cornice height")?;
        for index in 0..count {
            let offset = DVec2::from_angle(std::f64::consts::TAU * index as f64 / count as f64);
            let pos = (centre + (radius + 0.8) * offset).extend(grade + elevation);
            fixtures.push(lights::Light {
                what: "architectural downlight".into(),
                at: s.plan.position(pos).to_array(),
                ground: false,
                mount: 0.,
                facing: 0.,
                phase: 0.,
                fixture: lights::Fixture::Roadway {
                    lumens: design.lumens(),
                    kelvin: design.kelvin,
                },
            });
        }
    }
    let facade = s.map.way(494810795).ok_or("missing City Hall facade")?;
    let ring = s.ring(&facade.nodes, true)?;
    let centre = DVec2::from_array(building::shape::centroid(std::slice::from_ref(&ring)));
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let (a, b) = (DVec2::from_array(*a), DVec2::from_array(*b));
        let count = (a.distance(b) / 15.).round() as usize;
        for i in 0..count {
            let p = a.lerp(b, (i as f64 + 0.5) / count as f64);
            let at = (p + 1.2 * (p - centre).normalize()).extend(grade + WING_HEIGHT - 0.2);
            fixtures.push(lights::Light {
                what: "facade wash".into(),
                at: s.plan.position(at).to_array(),
                mount: 0.,
                ground: false,
                facing: 0.,
                phase: 0.,
                fixture: lights::Fixture::Roadway {
                    lumens: design.lumens(),
                    kelvin: design.kelvin,
                },
            });
        }
    }
    let set = lights::Set {
        format: lights::FORMAT,
        name: "City Hall and Civic Center plazas".into(),
        attribution: vec![s.map.attribution.clone()],
        sources: vec!["Mapped plaza lamps and representative cornice downlights use the regional street fixture.".into()],
        lights: fixtures,
    };
    fs::write(lights, serde_json::to_vec(&set).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

/// Keep the courts, transept and continuous dome profile when the cornices merge.
fn distant_city_hall(s: &mut Survey, outline: &[Ring], base: f64) -> Result<(), String> {
    for shell in &mut s.shells {
        if shell.get("max_tolerance").is_none() {
            shell["max_tolerance"] = json!(3.2);
        }
    }
    let first = s.shells.len();
    let source = |id| s.map.way(id).ok_or("missing City Hall tier");
    let height = |id| -> Result<f64, String> {
        source(id)?
            .tags
            .get("height")
            .ok_or("missing City Hall tier height")?
            .parse()
            .map_err(|_| "invalid City Hall tier height".into())
    };
    let simplified = |rings: &[Ring]| {
        rings
            .iter()
            .filter_map(|r| building::shape::simplify(r, 2.))
            .collect::<Vec<_>>()
    };
    let block = simplified(outline);
    let eave = base + WING_HEIGHT;
    s.shells.push(band(
        level(&block, |_| base),
        level(&block, |_| eave),
        material::CIVIC_GRANITE,
        Some(material::METAL_ROOF),
    ));
    let transept = simplified(&[s.ring(&source(494810791)?.nodes, true)?]);
    let ridge = base + height(494810791)?;
    s.shells.push(band(
        level(&transept, |_| eave),
        level(&transept, |_| ridge),
        material::CIVIC_GRANITE,
        Some(material::METAL_ROOF),
    ));
    let drum = vec![s.ring(&source(494810785)?.nodes, true)?];
    let centre = DVec2::from_array(building::shape::centroid(&drum));
    let radius = 86. * 0.3048 / 2.;
    let spring = base + 191. * 0.3048;
    let crown = base + height(494810785)?;
    let lantern = base + height(494810839)?;
    // Use the highest near contour, including the published lantern height.
    let apex = s.shells[..first]
        .iter()
        .filter_map(|s| s["upper"][0][0][2].as_f64())
        .fold(f64::NEG_INFINITY, f64::max);
    let contour = |r: f64, z: f64| {
        vec![
            (0..8)
                .map(|j| {
                    (centre + radius * r * DVec2::from_angle(std::f64::consts::TAU * j as f64 / 8.))
                        .extend(z)
                })
                .collect(),
        ]
    };
    let sections = [
        (112. / 86., ridge, material::CIVIC_GRANITE),
        (1.12, spring, material::CIVIC_GRANITE),
        (1., spring, material::CIVIC_GRANITE),
        (
            0.72,
            spring + (crown - spring) * 0.40,
            material::CIVIC_COPPER,
        ),
        (0.38, crown, material::CIVIC_COPPER),
        (0.20, lantern, material::GOLD_FINISH),
        (0.12, apex - 4., material::CIVIC_COPPER),
        (0.01, apex, material::GOLD_FINISH),
    ];
    for pair in sections.windows(2) {
        let [(r0, z0, _), (r1, z1, mat)] = [pair[0], pair[1]];
        s.shells
            .push(band(contour(r0, z0), contour(r1, z1), mat, None));
    }
    for shell in &mut s.shells[first..] {
        shell["min_tolerance"] = json!(12.8);
        shell["outline_tolerance_limit"] = json!(0.);
        shell["preserve_small_faces"] = json!(true);
    }
    Ok(())
}
