//! The files sent to the page against Oakland's FY26 port inventory,
//! its Outer Harbor wharf plans, and the published raised height of its
//! three OICT ZPMC cranes. Inspects transformed geometry at every level.
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::PlacedLevel, plan::Plan};
use std::fs;

#[test]
fn shipside_gantries_and_working_wharves() {
    let survey: serde_json::Value =
        delivered::json("oakland.survey.json");
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    let cranes = survey["cranes"].as_array().unwrap();
    // Maritime Operations FY 2026 budget summary, page 16, 33 gantry cranes.
    // https://www.portofoakland.com/wp-content/uploads/2025/07/FY-2026-Port-of-Oakland-Budget-Summary-Secured.pdf
    assert_eq!(cranes.len(), 33);
    // Oakland Seaport facilities: four at Everport (Nutter), ten at OICT
    // and four at Matson. The physical berth faces 35–38 and 55–59 are
    // 2,157 and 6,000 feet (BCDC Bay Area Seaport Forecast, 2019–2050).
    // A mooring dolphin beyond Everport's quay is separately listed.
    // https://www.oaklandseaport.com/facilities/seaport-facilities
    // https://bcdc.ca.gov/wp-content/uploads/sites/354/2023/09/2019-2050-Bay-Area-Seaport-Forecast.pdf
    for (berth, count) in [
        ("Nutter", 4),
        ("Oakland International Container Terminal", 10),
        ("Matson", 4),
    ] {
        assert_eq!(cranes.iter().filter(|c| c["berth"] == berth).count(), count);
    }
    for (berth, feet) in [
        ("Nutter", 2157.),
        ("Oakland International Container Terminal", 6000.),
    ] {
        let b = survey["berths"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["berth"] == berth)
            .unwrap();
        let measured = b["length"].as_f64().unwrap();
        // Mapped endpoints are the apron corners, within half a percent
        // of the published usable berthing length between them.
        assert!(
            (measured / (feet * 0.3048) - 1.).abs() < 0.005,
            "{berth} {measured}"
        );
    }
    let yards = landmark::pavement::Pavement::from_json(
        &fs::read_to_string("assets/landmarks/oakland.pavement.json").unwrap(),
    )
    .unwrap();
    assert_eq!(yards.areas.len(), 3, "contiguous terminal yards");
    let surveyed_area: f64 = yards
        .areas
        .iter()
        .map(|a| {
            landmark::pavement::twice_area(&a.outline)
                + a.holes
                    .iter()
                    .map(|h| landmark::pavement::twice_area(h))
                    .sum::<f64>()
        })
        .sum::<f64>()
        / 2.;
    assert!(
        (surveyed_area / 1e6 - 3.21).abs() < 0.01,
        "mapped terminal acreage"
    );
    let frames = delivered::landmark("Port of Oakland crane portals");
    let booms = delivered::landmark("Port of Oakland crane booms");
    let wharves = delivered::landmark("Port of Oakland working wharves");
    for group in [&frames, &booms, &wharves] {
        for l in &group.levels {
            let bytes = fs::read(&l.path).unwrap();
            let set = PlacedLevel::decode(&bytes).unwrap();
            let mesh = set.model.mesh();
            let n = set.placements.len().max(1);
            assert_eq!(
                l.inflated,
                8 + u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as u64
            );
            assert_eq!(l.triangles, mesh.indices.len() as u64 * n as u64 / 3);
            assert_eq!(bytes.len() as u64, l.bytes);
            if group.name == frames.name {
                assert_eq!(n, 33);
            }
            let c = DVec3::from_array(group.centre);
            for p in &set.placements {
                for v in &mesh.vertices {
                    let at = mesh.origin + p.point(v.position).as_dvec3();
                    assert!(at.distance(c) <= group.radius + 0.01);
                }
            }
            eprintln!(
                "{} tol {} copies {} vertices {} indices {} fetched {} prototype {}",
                group.name,
                l.tolerance,
                n,
                mesh.vertices.len(),
                mesh.indices.len(),
                l.bytes,
                set.model.encode().len()
            );
        }
    }
    // Port published 372 feet at a 45-degree lift. Two of the tall OICT
    // machines were caught in that attitude. Compare their modelled tips
    // directly, within the envelope of the girder and tip sheaves.
    // https://www.portofoakland.com/building-giant-cranes
    let set = PlacedLevel::decode(&fs::read(&booms.levels[0].path).unwrap()).unwrap();
    let mesh = set.model.mesh();
    let mut seen = 0;
    for c in cranes
        .iter()
        .filter(|c| c["berth"] == "Oakland International Container Terminal")
    {
        let Some(t) = c["tip"].as_array() else {
            continue;
        };
        let (run, rise) = (t[0].as_f64().unwrap(), t[1].as_f64().unwrap());
        if (rise.atan2(run).to_degrees() - 45.).abs() > 2. || c["runway"].as_f64().unwrap() < 60. {
            continue;
        }
        let base = DVec3::from_array(serde_json::from_value(c["at"].clone()).unwrap());
        let max = set
            .placements
            .iter()
            .filter(|q| {
                (plan.of(mesh.origin + q.translation.as_dvec3()) - base)
                    .truncate()
                    .length()
                    < 12.
            })
            .flat_map(|q| {
                mesh.vertices
                    .iter()
                    .map(|v| plan.of(mesh.origin + q.point(v.position).as_dvec3()).z - base.z)
            })
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((max - 372. * 0.3048).abs() < 5., "{max} m at the boom tip");
        seen += 1;
    }
    assert_eq!(seen, 2);
    // Grant cover sheet gives this point inside Berths 24–26. The working
    // apron must come within one rail gauge of the independent project point.
    // https://www.portofoakland.com/wp-content/uploads/2024/12/Narrative_PortOakland_PIDP_20240510.pdf
    let check = plan
        .of(geodesy::to_ecef(Geodetic::from_degrees(
            37.81308, -122.31953, 0.,
        )))
        .truncate();
    let set = PlacedLevel::decode(&fs::read(&wharves.levels[0].path).unwrap()).unwrap();
    let near = set
        .model
        .sweeps
        .iter()
        .filter(|s| s.reach > 0.)
        .map(|s| {
            let a = plan
                .of(set.model.origin + s.rings[0].anchor.as_dvec3())
                .truncate();
            let b = plan
                .of(set.model.origin + s.rings[1].anchor.as_dvec3())
                .truncate();
            let d = b - a;
            check.distance(a + d * ((check - a).dot(d) / d.length_squared()).clamp(0., 1.))
        })
        .fold(f64::INFINITY, f64::min);
    assert!(near < 30.48, "project point is {near} m from the wharf");
}

/// Produce the ordinary single-crane representation of exactly the same
/// indexed frame and boom sections. Reuse equal cross sections, as LMK1
/// ordinarily does. The GPU arenas use 64-byte vertices and u32 indices.
#[test]
fn thirty_cranes_share_geometry_in_the_colour_and_shadow_arenas() {
    use landmark::mesh::{Model, Placement};
    fn append(mesh: &mut Model, prototype: &Model, placement: Placement, foot: glam::Vec3) {
        for sweep in &prototype.sweeps {
            let mut sweep = sweep.clone();
            let template = &prototype.templates[sweep.template as usize];
            let slot = mesh
                .templates
                .iter()
                .position(|t| t == template)
                .unwrap_or_else(|| {
                    mesh.templates.push(template.clone());
                    mesh.templates.len() - 1
                });
            sweep.template = slot as u16;
            let axis = sweep.rings[0].up.cross(sweep.rings[0].right);
            let axial_scale = (placement.scale * axis).length();
            sweep.reach *= axial_scale;
            for ring in &mut sweep.rings {
                ring.anchor = placement.point(ring.anchor) - foot;
                let r = placement.scale * ring.right;
                let u = placement.scale * ring.up;
                ring.half[0] *= r.length();
                ring.half[1] *= u.length();
                ring.right = placement.rotation * r.normalize();
                ring.up = placement.rotation * u.normalize();
                ring.along *= axial_scale;
            }
            mesh.sweeps.push(sweep);
        }
    }
    let read = |kind: &str| {
        PlacedLevel::decode(&fs::read(format!("assets/landmarks/oakland_{kind}.0.lmk")).unwrap())
            .unwrap()
    };
    let frames = read("frames");
    let booms = read("booms");
    let mut parts = vec![Vec::new(); frames.placements.len()];
    let up = Plan::at(geodesy::from_ecef(frames.model.origin))
        .up()
        .as_vec3();
    for &boom in &booms.placements {
        let (n, _) = frames
            .placements
            .iter()
            .enumerate()
            .map(|(n, f)| {
                let d = boom.translation - f.translation;
                (n, (d - up * d.dot(up)).length_squared())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        parts[n].push(boom);
    }
    let geometry = |m: &Model| {
        let v = m.mesh();
        64 * v.vertices.len() + 4 * v.indices.len()
    };
    let mut distinct = 0;
    let mut separate_wire = 0;
    let mut separate_geometry = 0;
    let mut shared_frames = Vec::new();
    let mut shared_booms = Vec::new();
    for (&frame, jib) in frames
        .placements
        .iter()
        .zip(parts)
        .filter(|(_, p)| !p.is_empty())
        .take(30)
    {
        let mut mesh = Model {
            origin: frames.model.origin + frame.translation.as_dvec3(),
            tolerance: frames.model.tolerance,
            lines: vec![],
            templates: vec![],
            sweeps: vec![],
        };
        append(&mut mesh, &frames.model, frame, frame.translation);
        for &beam in &jib {
            append(&mut mesh, &booms.model, beam, frame.translation);
        }
        separate_wire += mesh.encode().len();
        separate_geometry += geometry(&mesh);
        shared_frames.push(frame);
        shared_booms.extend(jib);
        distinct += 1;
    }
    assert_eq!(distinct, 30);
    let shared_bytes = |m: Model, p: Vec<Placement>| {
        // Four padding rows precede each instance buffer for the cascades.
        let held = geometry(&m) + (4 + p.len()) * 44;
        let wire = PlacedLevel {
            model: m,
            faces: Default::default(),
            placements: p,
        }
        .encode()
        .unwrap()
        .len();
        (wire, held)
    };
    let f = shared_bytes(frames.model, shared_frames);
    let b = shared_bytes(booms.model, shared_booms);
    let wire = f.0 + b.0;
    let held = f.1 + b.1;
    assert!(wire < separate_wire && held < separate_geometry);
    eprintln!(
        "30 whole cranes: shared {wire} fetched {held} vertex/index/placement bytes; separate {separate_wire} fetched {separate_geometry} vertex/index bytes"
    );
}

#[test]
fn container_storage_stays_in_terminal_yards_at_each_level() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let yards = landmark::pavement::Pavement::from_json(
        &fs::read_to_string("assets/landmarks/oakland.pavement.json").unwrap(),
    )
    .unwrap();
    let entries: Vec<_> = index
        .landmarks
        .iter()
        .filter(|e| e.name.ends_with("container storage yards"))
        .collect();
    assert_eq!(entries.len(), 10);
    let near: u64 = entries.iter().map(|e| e.levels[0].triangles).sum();
    let far: u64 = entries.iter().map(|e| e.levels[1].triangles).sum();
    assert!(near > 100_000 && near < 200_000);
    assert!(far < near / 2);
    let joined: u64 = entries.iter().map(|e| e.levels[2].triangles).sum();
    assert!(joined < far / 6, "{joined} triangles of joined blocks, {far} of stacks");
    for entry in entries {
        assert_eq!(entry.levels.len(), 3);
        assert_eq!(index.shadow_levels[&entry.levels[0].path], 1, "aggregate shadow caster");
        assert_eq!(index.shadow_max_texel[&entry.levels[0].path], 3. * 2.438);

        for level in &entry.levels {
            let bytes = fs::read(&level.path).unwrap();
            assert_eq!(landmark::index::digest(&bytes), level.digest);
            let group = PlacedLevel::decode(&bytes).unwrap();
            assert!(group.placements.is_empty());
            assert!(
                group.model.templates.len() <= 8,
                "shared container profiles"
            );
            let mesh = group.model.mesh();
            let mut colors = std::collections::BTreeSet::new();
            for v in &mesh.vertices {
                colors.insert(v.material);
                let p = yards
                    .plan
                    .of(mesh.origin + v.position.as_dvec3())
                    .truncate();
                assert!(
                    yards
                        .areas
                        .iter()
                        .any(|a| landmark::airport::inside(&a.outline, p)
                            && a.holes.iter().all(|h| !landmark::airport::inside(h, p))),
                    "container outside terminal pavement: {p:?}"
                );
            }
            if level.path == entry.levels[2].path {
                assert_eq!(colors, [landmark::mesh::material::MIXED_CONTAINERS].into_iter().collect());
            } else {
                assert_eq!(colors, [80, 81, 82, 83].into_iter().collect());
            }
        }
    }
}
