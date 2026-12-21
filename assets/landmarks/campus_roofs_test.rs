//! Check the measurements against independent descriptions, and the
//! triangulated surfaces and ownership that the two streaming pipelines use.
use glam::{DVec2, DVec3};
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::{Plan, inside},
};
use serde_json::Value;
use std::fs;
fn data(path: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{path}")).unwrap()).unwrap()
}
fn survey(id: &str) -> Value {
    data(&format!("{id}.survey.json"))
}
fn outline(roof: &Value) -> Vec<[f64; 2]> {
    serde_json::from_value(roof["outline"].clone()).unwrap()
}
fn distance_to_outline(s: &Value, roof: &Value, lat: f64, lon: f64) -> f64 {
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let p = plan
        .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
            lat, lon, 0.,
        )))
        .truncate();
    let ring = outline(roof);
    if inside(&ring, p) {
        0.
    } else {
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| {
                let a = DVec2::from_array(*a);
                let d = DVec2::from_array(*b) - a;
                p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.))
            })
            .fold(f64::INFINITY, f64::min)
    }
}
fn faa_position(s: &Value, roof: &Value, lat: f64, lon: f64, agl_ft: f64, horizontal_ft: f64) {
    // DOF horizontal accuracy codes 2 and 4 give 50 and 250 ft.
    let distance = distance_to_outline(s, roof, lat, lon);
    assert!(
        distance <= horizontal_ft * 0.3048,
        "FAA point is {distance} m from building"
    );
    let maximum = roof["surface"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c[2].as_f64().unwrap() * 0.01)
        .fold(f64::NEG_INFINITY, f64::max);
    let measured = maximum - roof["base"].as_f64().unwrap();
    assert!(
        (measured - agl_ft * 0.3048).abs() < 2.,
        "FAA height {agl_ft} ft, measured {measured:.2} m"
    );
}
fn area(v: &Value) -> f64 {
    let ring: Vec<[f64; 2]> = serde_json::from_value(v.clone()).unwrap();
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        .abs()
        * 0.5
}
#[test]
fn nvidia_roof_glazing_and_voyager_height() {
    let s = survey("nvidia");
    let roofs = s["roofs"].as_array().unwrap();
    assert_eq!(roofs.len(), 2);
    // FAA DOF 06-230263, unlit building, WGS84, 108 ft AGL.
    faa_position(
        &s,
        &roofs[1],
        37. + 22. / 60. + 21.78 / 3600.,
        -(121. + 58. / 60. + 0.03 / 3600.),
        108.,
        250.,
    );
    // NVIDIA's Endeavor fact sheet specifies 245 nine-foot triangular
    // skylights plus the central atrium. IMEG counted 260 on Voyager.
    // https://imegcorp.com/project/new-corporate-office-building/
    for (roof, published) in roofs.iter().zip([246usize, 260]) {
        let count = roof["windows"].as_array().unwrap().len();
        assert!(
            count.abs_diff(published) * 20 < published,
            "{count} resolved glazing patches vs {published} windows"
        );
    }
    let mut areas: Vec<_> = roofs[0]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(area)
        .collect();
    areas.sort_by(f64::total_cmp);
    let equivalent = (4. * areas[areas.len() / 2] / 3f64.sqrt()).sqrt();
    // Edge recovery is limited by the 0.6 m reflectance pixel.
    assert!((equivalent - 9. * 0.3048).abs() < 0.6);
    // Skylights, pale faceted sheets, and both states of the facade.
    delivered("nvidia", &[material::GLAZING, 58, 61, 62]);
}
#[test]
fn meta_planted_roofs() {
    let s = survey("meta");
    let r = &s["roofs"];
    // CMG Landscape Architecture's nine-acre roof for MPK 20, and Meta's
    // 3.6 planted acres for MPK 21. The latter's mapped park perimeter
    // includes paths, structures and hardscape.
    // https://asla-ncc.org/portfolio-items/facebook-mpk20/
    // https://about.fb.com/news/2018/09/expanding-our-home-in-menlo-park/
    // California DTSC's published point for the west campus lies on MPK 20.
    // https://ceqanet.lci.ca.gov/2012082027
    assert_eq!(distance_to_outline(&s, &r[0], 37.481056, -122.153732), 0.);
    let acre = 4046.8564224;
    assert!((area(&r[0]["garden"]) / acre - 9.).abs() < 0.5);
    let covers = r[1]["canopy"].as_array().unwrap().len() as f64 * 4.;
    assert!(covers < 3.6 * acre && 3.6 * acre < area(&r[1]["garden"]));
    // MPK 21 is the westward extension on the owner's campus plan.
    let west = |v: &Value| {
        outline(v)
            .iter()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min)
    };
    assert!(west(&r[1]) < west(&r[0]));
    delivered(
        "meta",
        &[
            material::FOLIAGE,
            57,
            material::PHOTOVOLTAIC,
            material::GLAZING,
            73, // Blue sign enamel
            material::TERRACOTTA,
            material::GALVANIZED_STEEL,
        ],
    );
}
#[test]
fn shoreline_twin_peaks_and_span() {
    let s = survey("shoreline");
    let r = &s["roofs"][0];
    let ring = outline(r);
    let span = ring
        .iter()
        .flat_map(|&a| {
            ring.iter()
                .map(move |&b| DVec2::from_array(a).distance(DVec2::from_array(b)))
        })
        .fold(0., f64::max);
    // The renovation architect describes a 460 ft span. OSM traces the
    // fabric's projecting tips at the corners of the four-sided canopy.
    // https://www.hellermanus.com/shoreline-amphitheatre
    assert!((span - 460. * 0.3048).abs() < 7.);
    // USGS GNIS 1828478 locates the outdoor venue on the audience lawn.
    // The canopy stands within one roof span of the listed site position.
    // https://edits.nationalmap.gov/apps/gaz-domestic/public/summary/1828478
    assert!(distance_to_outline(&s, r, 37.427717, -122.081629) < span);
    let collars = r["collars"].as_array().unwrap();
    assert_eq!(collars.len(), 2);
    let peak = |c: &Value| {
        c[1].as_array().unwrap().last().unwrap()[0]
            .as_f64()
            .unwrap()
    };
    assert!((peak(&collars[0]) - peak(&collars[1])).abs() < 2.);
    assert_eq!(r["seating"].as_array().unwrap().len(), 5);
    delivered(
        "shoreline",
        &[
            material::AVIATION_WHITE,
            material::AVIATION_ORANGE,
            material::LIGHT_MEMBRANE,
            material::RED_SEATING,
        ],
    );
}
#[test]
fn ames_inlet_and_obstacle() {
    let s = survey("ames");
    let r = &s["roofs"][0];
    assert_eq!(s["roofs"][1]["way"], 41841254);
    assert_eq!(s["roofs"][1]["kind"], "metal_shell");
    // DOF 06-025926, verified building, 167 ft above ground. NASA Ames
    // gives the exterior aperture as 360 x 130 ft. The test-section sizes
    // in the name would produce an opening less than a quarter its area.
    // https://ntrs.nasa.gov/citations/20190000815
    faa_position(
        &s,
        r,
        37. + 25. / 60. + 2.90 / 3600.,
        -(122. + 3. / 60. + 51. / 3600.),
        167.,
        50.,
    );
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let mesh = Model::decode(&fs::read("assets/landmarks/ames.0.lmk").unwrap())
        .unwrap()
        .mesh();
    let points: Vec<_> = mesh
        .vertices
        .iter()
        .filter(|v| v.material == material::ROOFING)
        .map(|v| plan.of(mesh.origin + v.position.as_dvec3()))
        .collect();
    let dir = (DVec3::X + DVec3::Y).normalize();
    let span = |axis: DVec3| {
        let a = points.iter().map(|p| p.dot(axis));
        a.clone().fold(f64::NEG_INFINITY, f64::max) - a.fold(f64::INFINITY, f64::min)
    };
    // First half of each grille pitch is metal; only the dark half is
    // counted here. Allow one pitch at the edge of the material.
    assert!(
        (span(dir) - 360. * 0.3048).abs() < 1.2,
        "opening width {}",
        span(dir)
    );
    assert!((span(DVec3::Z) - 130. * 0.3048).abs() < 0.02);
    delivered(
        "ames",
        &[
            material::ARENA_CLADDING,
            material::GALVANIZED_STEEL,
            material::PALE_MASONRY,
            material::ROOFING,
        ],
    );
}
fn delivered(id: &str, materials: &[u8]) {
    let s = survey(id);
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == s["name"].as_str().unwrap())
        .unwrap();
    let owned = data(&format!("{id}.ownership.json"));
    for way in s["osm_ways"].as_array().unwrap() {
        assert!(owned["osm_ways"].as_array().unwrap().contains(way));
    }
    for (i, level) in entry.levels.iter().enumerate() {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        if i == 0 {
            for &m in materials {
                assert!(
                    mesh.vertices.iter().any(|v| v.material == m),
                    "{id} missing finish {m}"
                );
            }
        }
    }
    assert!(entry.levels.last().unwrap().triangles * 5 < entry.levels[0].triangles);
}

#[test]
fn meta_decks_and_courts() {
    let s = survey("meta");
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let mesh = Model::decode(&fs::read("assets/landmarks/meta.0.lmk").unwrap())
        .unwrap()
        .mesh();
    let vertices: Vec<_> = mesh
        .vertices
        .iter()
        .map(|v| {
            (
                v.material,
                plan.of(mesh.origin + v.position.as_dvec3()),
                v.texture,
            )
        })
        .collect();
    // OSM way, main roof z in the MPK 20 tangent frame. SF Bay-Delta
    // 2025 class 6, 2 m cells. Allow 0.5 m for the roof slope and parapet,
    // and one cell horizontally for the simplification of the mapped eave.
    for (way, z, finish) in [
        (385196106, -15.5, material::CANOPY_METAL),
        (601936948, -15.3, material::CANOPY_METAL),
        (744433471, -7.9, material::CANOPY_METAL),
        (744433472, -5.7, material::PHOTOVOLTAIC),
        (149388080, -19.8, material::CIVIC_COPPER),
        (28571492, -23.3, material::CIVIC_COPPER),
        (28571486, -16.2, material::REGIONAL_ROOF + 1),
        (28571487, -16.1, material::REGIONAL_ROOF + 1),
        (149388083, -19.8, material::CIVIC_COPPER),
        (28571488, -16.1, material::REGIONAL_ROOF + 1),
        (28571490, -16.1, material::REGIONAL_ROOF + 1),
        (28571489, -19.8, material::CIVIC_COPPER),
        (149394973, -23.8, material::REGIONAL_ROOF + 1),
    ] {
        let roof = s["roofs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["way"] == way)
            .unwrap();
        let ring = outline(roof);
        let corners = ring
            .iter()
            .filter(|&&p| {
                vertices.iter().any(|(m, v, _)| {
                    *m == finish
                        && (v.z - z).abs() < 0.5
                        && v.truncate().distance(DVec2::from_array(p)) < 2.
                })
            })
            .count();
        assert!(corners >= 4, "only {corners} measured corners on {way}");
    }
    // OSM Hacker Square (379805308). Preserve every mapped corner
    // within 10 cm for the local mesh encoding.
    let plaza: Vec<DVec2> = serde_json::from_value(s["campus"]["square"].clone()).unwrap();
    assert_eq!(plaza.len(), 6);
    for corner in plaza {
        assert!(
            vertices
                .iter()
                .any(|(m, p, _)| *m == material::TERRACOTTA && p.truncate().distance(corner) < 0.1)
        );
    }
    // OSM layer-2 footways. A path edge lies within half the estimated
    // 2.6 m width plus 10 cm of the centreline. Allow up to 10% of the
    // mapped segments to cross court openings.
    for paths in s["campus"]["paths"].as_array().unwrap() {
        let segments: Vec<[DVec2; 2]> = serde_json::from_value(paths.clone()).unwrap();
        let covered = segments
            .iter()
            .filter(|pair| {
                pair.iter().all(|end| {
                    vertices.iter().any(|(m, p, _)| {
                        *m == material::BUFF_STONE
                            && p.z > -16.
                            && p.truncate().distance(*end) < 1.4
                    })
                })
            })
            .count();
        assert!(covered * 10 >= segments.len() * 9 && covered > 0);
    }
    // Forell/Elsesser describes bridges to the garage at three
    // levels. Count distinct deck elevations to 10 cm at the gap.
    // https://forell.com/projects/facebook-mpk-22
    let mut bridges = vertices
        .iter()
        .filter(|(m, p, _)| {
            *m == material::CONCRETE && p.x > -990. && p.x < -945. && p.y > 65. && p.y < 80.
        })
        .map(|(_, p, _)| (p.z * 10.).round() as i32)
        .collect::<Vec<_>>();
    bridges.sort();
    bridges.dedup();
    assert_eq!(bridges.len(), 3);
    // Historic waymark WMTXVQ. Allow 5 m for handheld GPS and the sign width.
    // https://www.waymarking.com/waymarks/WMTXVQ_Facebook_Thumbs_Up_Sign_Menlo_Park_California
    let sign = plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
        37.482317,
        -122.149933,
        0.,
    )));
    assert!(
        vertices
            .iter()
            .any(|(m, p, _)| *m == 73 && p.truncate().distance(sign.truncate()) < 5.)
    );
    // OSM solar way 951644974. SF Bay-Delta class 6 median z -8.36 m.
    // Allow 0.6 m for the panel stand and one 2 m cell at the edge.
    assert!(vertices.iter().any(|(m, p, _)| *m == material::PHOTOVOLTAIC
        && (p.x + 659.).abs() < 2.
        && (p.z + 8.36).abs() < 0.6));
    // MPK 21, recessed court. The class-6 floor at the centre is about 9 m
    // below the garden. Allow a metre for the stepped floor and a 2 m
    // cell on each side of the sampled cross-section.
    assert!(vertices.iter().any(|(m, p, _)| *m == material::BUFF_STONE
        && (p.x + 480.).abs() < 38.
        && (p.y + 25.).abs() < 18.
        && (p.z + 24.8).abs() < 1.));
    // ASLA-NCC, MPK 20: grade parking. Allow at least 3 m of clear
    // height at both sites and check that the piers reach below grade.
    for roof in &s["roofs"].as_array().unwrap()[..2] {
        let base = roof["base"].as_f64().unwrap();
        let ring = outline(roof);
        assert!(
            vertices
                .iter()
                .any(|(m, p, _)| *m == material::FORMED_CONCRETE
                    && p.z < base
                    && inside(&ring, p.truncate()))
        );
        assert!(
            !vertices
                .iter()
                .any(|(m, p, _)| *m == 68 && p.z < base + 3. && inside(&ring, p.truncate()))
        );
    }
    // Truebeck, MPK 22. Four window courses, and seven raised deck
    // edges above the partial basement. Count whole courses exactly.
    // https://www.truebeck.com/project/facebook-mpk-22/
    assert!(mesh.indices.chunks_exact(3).any(|t| {
        let tri = [t[0], t[1], t[2]].map(|i| vertices[i as usize]);
        tri[0].0 == 68 && tri[0].1.x < -730. && (tri[0].2[0] - tri[2].2[0]).abs() == 4.
    }));
    let mut lips: Vec<_> = vertices
        .iter()
        .filter(|(m, p, _)| *m == material::CONCRETE && p.x < -1000.)
        .map(|(_, p, _)| (p.z * 10.).round() as i32)
        .collect();
    lips.sort();
    lips.dedup();
    assert_eq!(lips.len(), 14);
}

// Intersect the delivered triangles with a vertical line in the same
// tangent plane as the survey. Ignore vertical glazing and tree crowns.
fn roof_spots(id: &str, finishes: &[u8], samples: &[[f64; 3]], tolerance: f64) {
    let plan: Plan = serde_json::from_value(survey(id)["plan"].clone()).unwrap();
    let mesh = Model::decode(&fs::read(format!("assets/landmarks/{id}.0.lmk")).unwrap())
        .unwrap()
        .mesh();
    for &[x, y, z] in samples {
        let p = DVec2::new(x, y);
        let height = mesh
            .indices
            .chunks_exact(3)
            .filter_map(|t| {
                if !finishes.contains(&mesh.vertices[t[0] as usize].material) {
                    return None;
                }
                let [a, b, c] = [t[0], t[1], t[2]]
                    .map(|k| plan.of(mesh.origin + mesh.vertices[k as usize].position.as_dvec3()));
                let (u, v, w) = (b - a, c - a, p - a.truncate());
                let det = u.truncate().perp_dot(v.truncate());
                let s = w.perp_dot(v.truncate()) / det;
                let t = u.truncate().perp_dot(w) / det;
                (s >= -1e-5 && t >= -1e-5 && s + t <= 1.00001).then_some(a.z + s * u.z + t * v.z)
            })
            .max_by(f64::total_cmp)
            .unwrap_or(f64::NEG_INFINITY);
        assert!(
            (height - z).abs() < tolerance,
            "{id} at {p}: {height} m vs {z} m"
        );
    }
}

#[test]
fn charleston_east() {
    // SF Bay-Delta tile 10139788, class 6. From the central peak towards
    // Shoreline Boulevard. Allow 3 m for the 4 m mesh and the glass break.
    delivered(
        "charleston",
        &[material::DRAGONSCALE, material::CAMPUS_CURTAIN],
    );
    roof_spots(
        "charleston",
        &[material::DRAGONSCALE],
        &[[-3., -13., 4.08], [31., -13., -2.05], [61., -13., -7.85]],
        3.,
    );
}

#[test]
fn bay_view() {
    // SF Bay-Delta tile 10539788. Both office ridges and their east
    // slopes, then the event centre at 300 Bay View Drive. Allow 3 m
    // for mesh interpolation beside the clerestories.
    delivered(
        "bay_view",
        &[material::DRAGONSCALE, material::CAMPUS_CURTAIN],
    );
    roof_spots(
        "bay_view",
        &[material::DRAGONSCALE],
        &[
            [-15., 3., 15.39],
            [21., 3., 5.31],
            [-45., -185., 8.43],
            [-9., -185., -3.52],
            [129., -95., -10.96],
        ],
        3.,
    );
}

#[test]
fn caribbean() {
    // SF Bay-Delta tile 11939768. Sample each planted ramp from the
    // high south side down to grade. Allow one 2 m cell of vertical
    // error for plants and the path across a slope.
    delivered(
        "caribbean",
        &[
            57,
            material::CAMPUS_CURTAIN,
            material::PALE_MASONRY,
            material::FOLIAGE,
        ],
    );
    roof_spots(
        "caribbean",
        &[57, material::PALE_MASONRY],
        &[
            [-7., -29., -5.54],
            [-3., -9., -11.03],
            [3., 13., -16.19],
            [9., 33., -21.14],
            [15., 53., -26.48],
            [243., -97., -6.],
            [249., -75., -11.16],
            [255., -55., -16.12],
            [261., -35., -21.16],
            [265., -13., -26.21],
        ],
        2.,
    );
}

#[test]
fn googleplex() {
    delivered(
        "googleplex",
        &[material::PHOTOVOLTAIC, 58, material::CAMPUS_CURTAIN],
    );
    let s = survey("googleplex");
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let mesh = Model::decode(&fs::read("assets/landmarks/googleplex.0.lmk").unwrap())
        .unwrap()
        .mesh();
    // OSM ways 24443262 and 189864547. Preserve the pedestrian plaza
    // and volleyball court corners to 10 cm after mesh encoding.
    for (key, finish) in [
        ("plaza", material::TERRACOTTA),
        ("sand", material::BUFF_STONE),
    ] {
        let corners: Vec<DVec2> = serde_json::from_value(s["courtyard"][key].clone()).unwrap();
        for corner in corners {
            assert!(mesh.vertices.iter().any(|v| {
                v.material == finish
                    && plan
                        .of(mesh.origin + v.position.as_dvec3())
                        .truncate()
                        .distance(corner)
                        < 0.1
            }));
        }
    }
    // OSM roof arrays on buildings 40 through 43. Check each mapped
    // perimeter within 10 cm of the mesh. The median class 6 roof
    // heights on 09939788 and 10139788 allow 2 m for rooftop plant.
    for (i, (way, arrays, z)) in [
        (23733663, 4, -13.87),
        (23733659, 6, -9.32),
        (23733661, 1, -11.45),
        (23733664, 8, -13.88),
    ]
    .into_iter()
    .enumerate()
    {
        let r = &s["roofs"][i];
        assert_eq!(r["way"], way);
        let solar: Vec<Vec<DVec2>> = serde_json::from_value(r["solar"].clone()).unwrap();
        assert_eq!(solar.len(), arrays);
        let boundary = outline(r);
        let mut heights = vec![];
        let mut panels = vec![];
        for v in &mesh.vertices {
            let p = plan.of(mesh.origin + v.position.as_dvec3());
            if v.material == material::PHOTOVOLTAIC {
                panels.push(p.truncate());
            }
            if matches!(v.material, material::PHOTOVOLTAIC | 58) && inside(&boundary, p.truncate())
            {
                heights.push(p.z);
            }
        }
        for p in solar.iter().flatten() {
            assert!(panels.iter().any(|q| p.distance(*q) < 0.1), "{way} at {p}");
        }
        heights.sort_by(f64::total_cmp);
        let h = heights[heights.len() / 2];
        assert!((h - z).abs() < 2., "{way}: {h} m vs {z} m");
    }
}
