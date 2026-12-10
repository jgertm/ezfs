//! Check the shipped meshes against the independently decoded regional footprints.
use building::shape;
use geodesy::{Geodetic, to_ecef};
use landmark::{
    mesh::{Model, material},
    plan::Plan,
};
use serde::Deserialize;
use std::{collections::HashSet, fs};
#[derive(Deserialize)]
struct Campus {
    name: String,
    buildings: Vec<Footprint>,
    area_m2: f64,
    bounds: [f64; 4],
}
#[derive(Deserialize)]
struct Footprint {
    source: i64,
    mapped_height: Option<f64>,
    rings: Vec<Vec<[f64; 2]>>,
    part: bool,
}

#[derive(Deserialize)]
struct Measurement {
    source: i64,
    base: f64,
    peak_eave: f64,
    median_roof: f64,
    mean_ground: f64,
    high_ground: f64,
    roof_navd88: f64,
    basis: String,
    pitched: bool,
    parking: bool,
    tiles: Vec<String>,
}
#[derive(Deserialize)]
struct Survey {
    shells: Vec<Shell>,
    measurements: Vec<Measurement>,
    osm_ways: Vec<i64>,
    osm_relations: Vec<i64>,
}

#[derive(Deserialize)]
struct Shell {
    lower: Vec<Vec<[f64; 3]>>,
    upper: Vec<Vec<[f64; 3]>>,
    max_tolerance: f64,
    cap: u8,
    facade: bool,
}
// Count occupied sample cells. A wing over a larger footprint counts once.
fn raster(rings: &[Vec<[f64; 2]>], out: &mut HashSet<(i32, i32)>) {
    const STEP: f64 = 3.;
    let extent = rings[0].iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    );
    for x in (extent[0] / STEP).floor() as i32..=(extent[2] / STEP).floor() as i32 {
        for y in (extent[1] / STEP).floor() as i32..=(extent[3] / STEP).floor() as i32 {
            if shape::contains(rings, [(x as f64 + 0.5) * STEP, (y as f64 + 0.5) * STEP]) {
                out.insert((x, y));
            }
        }
    }
}

#[test]
fn campus_footprints_and_level_costs() {
    let root = "assets/landmarks";
    let index = landmark::index::Index::from_json(
        &fs::read_to_string(format!("{root}/landmarks.json")).unwrap(),
    )
    .unwrap();
    let sites: Vec<Campus> =
        serde_json::from_slice(&fs::read(format!("{root}/hospital_footprints.json")).unwrap())
            .unwrap();
    assert_eq!(sites.len(), 17);
    let candidates: Vec<Campus> =
        serde_json::from_slice(&fs::read(format!("{root}/hospital_candidates.json")).unwrap())
            .unwrap();
    for name in [
        "University of California Medical Center",
        "UCSF Medical Center at Mission Bay",
        "San Francisco General Hospital",
        "CPMC Van Ness Campus",
        "Stanford Hospital",
        "John Muir Medical Center",
        "Highland Hospital",
    ] {
        assert!(
            candidates.iter().any(|c| c.name == name),
            "missing mapped campus {name}"
        );
    }
    let stanford = candidates
        .iter()
        .find(|c| c.name == "Stanford Hospital")
        .unwrap();
    assert!(stanford.buildings.len() >= 2 && stanford.area_m2 > 40000.);
    let mut checked_controls = HashSet::new();
    let mut height_mismatches = Vec::new();
    for (i, site) in sites.iter().enumerate() {
        assert!(site.area_m2 >= 5000.);
        let entry = index
            .landmarks
            .iter()
            .find(|e| e.name == site.name)
            .expect("campus in shipped index");
        assert_eq!(entry.levels.len(), 4);
        let [s, w, n, e] = site.bounds;
        let plan = Plan::at(Geodetic::from_degrees((s + n) / 2., (w + e) / 2., 0.));
        let mut expected = HashSet::new();
        for f in site.buildings.iter().filter(|f| !f.part) {
            let rings: Vec<_> = f
                .rings
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|p| {
                            plan.of(to_ecef(Geodetic::from_degrees(p[0], p[1], 0.)))
                                .truncate()
                                .to_array()
                        })
                        .collect()
                })
                .collect();
            raster(&rings, &mut expected);
        }
        let survey: Survey =
            serde_json::from_slice(&fs::read(format!("{root}/hospital_{i}.survey.json")).unwrap())
                .unwrap();
        if site.name == "Napa State Hospital" {
            assert!(
                survey.measurements.iter().any(|m| m.pitched),
                "no surveyed pitched roofs at Napa"
            );
        }
        if site.name == "Oakland Medical Center" {
            assert!(
                survey.measurements.iter().any(|m| m.parking),
                "no Oakland parking decks"
            );
        }
        for shell in &survey.shells {
            if shell.cap == material::CONCRETE {
                assert!(!shell.facade);
                let z = shell.upper[0][0][2];
                assert!(
                    shell
                        .upper
                        .iter()
                        .flatten()
                        .all(|p| (p[2] - z).abs() < 1e-6)
                );
            }
            // Raised terraces are the fine-only shells whose lower plane is another roof.
            let raised = shell.max_tolerance == 2.
                && survey
                    .measurements
                    .iter()
                    .all(|m| (m.base - shell.lower[0][0][2]).abs() > 0.001);
            if raised && shell.upper[0][0][2] - shell.lower[0][0][2] > 6. {
                let ring = &shell.upper[0];
                assert_eq!(ring.len(), 4);
                for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    assert!(
                        (a[0] - b[0]).hypot(a[1] - b[1]) >= 7.99,
                        "narrow raised terrace at {}",
                        site.name
                    );
                }
            }
        }
        let projected: Vec<_> = survey
            .shells
            .iter()
            .map(|s| {
                s.upper
                    .iter()
                    .map(|r| r.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            })
            .collect();
        for (k, shell) in survey.shells.iter().enumerate() {
            let ring = &projected[k][0];
            let thin = ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy);
                let range = ring
                    .iter()
                    .map(|p| p[0] * dy - p[1] * dx)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                        (lo.min(p), hi.max(p))
                    });
                len > 0. && range.1 - range.0 < 5.99 * len
            });
            if thin {
                let neighbour = survey
                    .shells
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| {
                        *j != k && shape::distance(&projected[k], &projected[*j]) <= 8.01
                    })
                    .map(|(_, s)| s.upper[0][0][2])
                    .fold(shell.lower[0][0][2] + 1., f64::max);
                assert!(
                    shell.upper[0][0][2] <= neighbour + 6.01,
                    "isolated narrow high roof at {}",
                    site.name
                );
            }
        }
        let measured: HashSet<_> = survey.measurements.iter().map(|m| m.source).collect();
        let owned: HashSet<_> = survey
            .osm_ways
            .iter()
            .map(|id| id * 4)
            .chain(survey.osm_relations.iter().map(|id| id * 4 + 1))
            .collect();
        assert_eq!(owned, measured);
        let mut errors = Vec::new();
        for m in &survey.measurements {
            assert_eq!(m.basis == "lidar", !m.tiles.is_empty());
            let footprint = site
                .buildings
                .iter()
                .find(|f| f.source == m.source)
                .expect("ownership on campus");
            let low = m.base + 1.; // One metre of skirt below terrain.
            let peak_agl = m.peak_eave - low;
            let main_msl = m.roof_navd88 - (m.peak_eave - m.median_roof);
            // Sources, feature matches, units and tolerances are in hospitals.md.
            let source = building::Source::from_code(m.source);
            let strong = match source {
                building::Source::Way(174609100) => {
                    assert!((peak_agl - 47. * 0.3048).abs() < 3.);
                    assert!((m.roof_navd88 - 82. * 0.3048).abs() < 3.);
                    true
                }
                building::Source::Relation(3830592) => {
                    assert!(
                        (m.roof_navd88 - 194.04).abs() < 5.,
                        "Parnassus peak {}",
                        m.roof_navd88
                    );
                    true
                }
                building::Source::Relation(1753562) => {
                    assert!(
                        (main_msl - (26.365 + 50. * 0.3048)).abs() < 3.,
                        "300 Pasteur main roof {main_msl}"
                    );
                    true
                }
                building::Source::Way(891732466) => {
                    assert!((m.roof_navd88 - 244. * 0.3048).abs() < 3.);
                    // FAA 06-038281 measures the obstacle top above this roof.
                    assert!((0. ..=10.).contains(&(269. * 0.3048 - m.roof_navd88)));
                    true
                }
                _ => false,
            };
            if strong {
                assert_eq!(m.basis, "lidar");
                checked_controls.insert(m.source);
            }
            if let Some(height) = footprint.mapped_height {
                let error = peak_agl - height;
                println!(
                    "{} {:?}: roof {:.2} m NAVD88, above perimeter low/mean/high {:.2}/{:.2}/{:.2} m, OSM {height} m, difference {error:+.2} m",
                    site.name,
                    m.source,
                    m.roof_navd88,
                    peak_agl,
                    m.peak_eave - m.mean_ground,
                    m.peak_eave - m.high_ground
                );
                if !strong {
                    errors.push(error.abs());
                }
            }
        }
        if !errors.is_empty() {
            errors.sort_by(f64::total_cmp);
            let median = errors[errors.len() / 2];
            if median >= 6. {
                height_mismatches.push(format!(
                    "{} differs by {median:.2} m across {} OSM height tags",
                    site.name,
                    errors.len()
                ));
            }
        }
        for (level, record) in entry.levels.iter().enumerate() {
            let bytes = fs::read(&record.path).unwrap();
            assert_eq!(bytes.len() as u64, record.bytes);
            let mesh = Model::decode(&bytes).unwrap().mesh();
            let triangles = mesh.indices.len() / 3;
            assert_eq!(triangles as u64, record.triangles);
            println!(
                "campus {i}, level {level}, {triangles} triangles, {} bytes",
                bytes.len()
            );
            let (tri_limit, byte_limit) = [
                (40000, 2000000),
                (20000, 1000000),
                (6000, 300000),
                (400, 8192),
            ][level];
            assert!(
                triangles > 0 && triangles <= tri_limit && bytes.len() <= byte_limit,
                "campus {i} level {level} cost {triangles} / {}",
                bytes.len()
            );
            let mut seen = HashSet::new();
            let mut steep_area = 0.;
            let mut roof_area = 0.;
            for triangle in mesh.indices.chunks_exact(3) {
                let finish = mesh.vertices[triangle[0] as usize].material;
                if !matches!(
                    finish,
                    material::LIGHT_MEMBRANE | material::ROOFING | material::CONCRETE
                ) {
                    continue;
                }
                let xyz: Vec<_> = triangle
                    .iter()
                    .map(|&j| plan.of(mesh.origin + mesh.vertices[j as usize].position.as_dvec3()))
                    .collect();
                let normal = (xyz[1] - xyz[0]).cross(xyz[2] - xyz[0]);
                let area = normal.length() * 0.5;
                if finish != material::ROOFING
                    && normal.z.abs() < normal.length() * 5f64.to_radians().cos()
                {
                    steep_area += area;
                }
                roof_area += area;
                let ring = triangle
                    .iter()
                    .map(|&j| {
                        plan.of(mesh.origin + mesh.vertices[j as usize].position.as_dvec3())
                            .truncate()
                            .to_array()
                    })
                    .collect();
                raster(&[ring], &mut seen);
            }
            assert!(
                steep_area < 0.005 * roof_area,
                "{} level {level}: steep roof area {steep_area}/{roof_area}",
                site.name
            );
            let overlap = expected.intersection(&seen).count() as f64;
            let covered = overlap / expected.len() as f64;
            // The decoded level may move an edge by its simplification tolerance.
            // Test position against a band of one quarter of that tolerance.
            let radius = (mesh.tolerance as f64 / 12.).round() as i32;
            let on_site = seen
                .iter()
                .filter(|&&(x, y)| {
                    (-radius..=radius).any(|dx| {
                        (-radius..=radius).any(|dy| {
                            dx * dx + dy * dy <= radius * radius
                                && expected.contains(&(x + dx, y + dy))
                        })
                    })
                })
                .count() as f64
                / seen.len() as f64;
            assert!(
                on_site > 0.75,
                "campus {i} level {level} has only {on_site:.2} of the roof over mapped buildings"
            );
            if level == 0 {
                let area_ratio = seen.len() as f64 / expected.len() as f64;
                assert!(
                    (0.85..=1.10).contains(&area_ratio),
                    "campus {i} footprint area ratio {area_ratio:.3}"
                );
                let centroid = |cells: &HashSet<(i32, i32)>| {
                    let (x, y) = cells.iter().fold((0i64, 0i64), |(sx, sy), &(x, y)| {
                        (sx + x as i64, sy + y as i64)
                    });
                    (
                        3. * x as f64 / cells.len() as f64,
                        3. * y as f64 / cells.len() as f64,
                    )
                };
                let (x, y) = centroid(&seen);
                let (reference_x, reference_y) = centroid(&expected);
                let displacement = (x - reference_x).hypot(y - reference_y);
                assert!(
                    displacement < 25.,
                    "campus {i} footprint centroid moved {displacement:.1} m"
                );
                assert!(
                    covered > 0.85,
                    "campus {i} covers {covered:.2} of the OSM footprint"
                );
            }
        }
    }
    assert!(
        height_mismatches.is_empty(),
        "{}",
        height_mismatches.join(", ")
    );
    assert_eq!(
        checked_controls.len(),
        4,
        "missing surveyed control building"
    );
}
