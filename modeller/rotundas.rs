//! Writes the indexed mesh levels of a campus of circular buildings.
mod terraces;
use clap::Parser;
use landmark_format::index::{self, Entry, Level};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Makes circular building meshes from a lidar survey")]
struct Cli {
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, value_delimiter = ',', required = true)]
    tolerances: Vec<f64>,
    #[arg(long, value_delimiter = ',', required = true)]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',', required = true)]
    path: Vec<String>,
}

fn main() -> Result<(), String> {
    let Cli {
        survey,
        entry,
        tolerances,
        out,
        path,
    } = Cli::parse();
    let array: Campus = serde_json::from_slice(
        &fs::read(&survey).map_err(|e| format!("{}: {e}", survey.display()))?,
    )
    .map_err(|e| e.to_string())?;
    if tolerances.len() != out.len()
        || out.len() != path.len()
        || tolerances[0] <= 0.0
        || tolerances.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(
            "building levels need increasing positive tolerances and matching output paths".into(),
        );
    }
    let results = laps::parallel::map(&tolerances, |i, &tolerance| -> Result<_, String> {
        let mut m = model(&array, tolerance);
        for course in &array.courses {
            terraces::add(&mut m, array.plan, course)?;
        }
        for roof in &array.vaults {
            terraces::vault(&mut m, array.plan, roof)?;
        }
        for (min, max, course) in &array.course_levels {
            if tolerance >= *min && tolerance < *max {
                terraces::add(&mut m, array.plan, course)?;
            }
        }
        for shaft in &array.shafts {
            terraces::shaft(&mut m, array.plan, shaft)?;
        }
        for arch in &array.arches {
            terraces::arch(&mut m, array.plan, arch)?;
        }
        let mut model = landmark_format::occlusion::bake(&m);
        let mut placement_list = Vec::new();
        if !array.columns.is_empty() {
            let frame =
                glam::DMat3::from_cols(array.plan.east(), array.plan.north(), array.plan.up());
            let rotation = glam::DQuat::from_mat3(&frame).as_quat().normalize();
            for &[x, y, z, r, h] in &array.columns {
                placement_list.push(landmark_format::mesh::Placement {
                    translation: (array.plan.position(DVec3::new(x, y, z)) - array.plan.origin())
                        .as_vec3(),
                    rotation,
                    scale: glam::Vec3::new(r as f32, r as f32, h as f32),
                });
            }
        }
        model.origin = array.plan.origin();
        let group = landmark_format::mesh::PlacedLevel {
            model,
            placements: placement_list,
        };
        let bytes = group.encode()?;
        fs::write(&out[i], &bytes).map_err(|e| e.to_string())?;
        let mesh = group.model.mesh();
        let level = Level {
            tolerance,
            path: path[i].clone(),
            bytes: bytes.len() as u64,
            inflated: u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as u64 + 8,
            digest: index::digest(&bytes),
            triangles: mesh.indices.len() as u64 / 3 * group.placements.len().max(1) as u64,
            pavement: None,
        };
        Ok((level, mesh, group.placements))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("model and bake circular buildings");
    let (mut low, mut high) = (
        glam::DVec3::splat(f64::INFINITY),
        glam::DVec3::splat(f64::NEG_INFINITY),
    );
    for (_, mesh, placements) in &results {
        for v in &mesh.vertices {
            let mut include = |p| {
                let local = array.plan.of(mesh.origin + p);
                low = low.min(local);
                high = high.max(local);
            };
            if placements.is_empty() {
                include(v.position.as_dvec3());
            } else {
                for placement in placements {
                    include(placement.point(v.position).as_dvec3());
                }
            }
        }
    }
    let centre = array.plan.position((low + high) / 2.0);
    let extent = (high - low) / 2.0;
    let radius = extent.length();
    let tile = index::owner(centre, radius);
    let thickness = array
        .roofs
        .iter()
        .map(|r| r.top - r.ground)
        .chain(array.towers.iter().map(|t| t.height))
        // Individual shafts disappear when their diameter falls below a pixel.
        .chain(array.columns.iter().map(|c| 2. * c[3]))
        .fold(array.thickness, f64::max);
    let entry_data = Entry {
        name: array.name,
        attribution: vec![array.attribution, array.map_credit],
        centre: centre.to_array(),
        half: [
            array.plan.east() * extent.x,
            array.plan.north() * extent.y,
            array.plan.up() * extent.z,
        ]
        .map(|v| v.to_array()),
        radius,
        thickness,
        tile: [tile.level as u32, tile.x, tile.y],
        levels: results.into_iter().map(|(level, _, _)| level).collect(),
        lights: None,
    };
    let mut json = serde_json::to_string_pretty(&entry_data).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(&entry, json).map_err(|e| format!("{}: {e}", entry.display()))
}

use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, material},
    plan::Plan,
};
use rotunda::{Edge, revolve};
use serde::Deserialize;

#[derive(Deserialize)]
struct Roof {
    xy: DVec2,
    inner: f64,
    outer: f64,
    ground: f64,
    top: f64,
    profile: Vec<[f64; 2]>,
}
#[derive(Deserialize)]
struct Campus {
    /// Surveyed visible width for low decks and horizontal courses.
    #[serde(default)]
    thickness: f64,
    name: String,
    attribution: String,
    plan: Plan,
    #[serde(default)]
    towers: Vec<Tower>,
    #[serde(default)]
    roofs: Vec<Roof>,
    #[serde(default)]
    trees: Vec<[f64; 5]>,
    #[serde(default)]
    pond: Vec<DVec2>,
    #[serde(default)]
    courses: Vec<terraces::Course>,
    #[serde(default)]
    columns: Vec<[f64; 5]>,
    #[serde(default)]
    course_levels: Vec<(f64, f64, terraces::Course)>,
    #[serde(default)]
    arches: Vec<terraces::Arch>,
    #[serde(default)]
    shafts: Vec<terraces::Shaft>,
    #[serde(default)]
    vaults: Vec<terraces::Vault>,
    map_credit: String,
}

#[derive(Deserialize)]
struct Tower {
    base: DVec3,
    height: f64,
    facets: Option<usize>,
    /// Direction of the axis of revolution in local east, north and up.
    axis: Option<DVec3>,
    /// Use a continuous skin when its open grid falls below this tolerance.
    skin_tolerance: Option<f64>,
    max_tolerance: Option<f64>,
    surfaces: Vec<([f64; 2], [f64; 2], u8)>,
    /// Close a tier only when its openings are below this level’s tolerance.
    #[serde(default)]
    openings: Vec<(f64, f64, f64, f64, u8)>,
    /// Endpoints, width and the largest tolerance that resolves the member.
    struts: Vec<(DVec3, DVec3, f64, f64)>,
}

fn model(campus: &Campus, tolerance: f64) -> Model {
    let mut m = Model {
        origin: campus.plan.origin(),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let edge = |from, to, material| Edge { from, to, material };
    for r in &campus.roofs {
        let h = r.top - r.ground;
        let mut section = Vec::new();
        if r.inner > 0. {
            // Four glazed floors behind pale sunshades. The solar array is represented
            // on the surveyed roof with its sharply pitched edges exposed (Foster + Partners,
            // Apple Campus 2, roof-level plan A2-07).

            let outer_height = r.profile.last().unwrap()[1] - r.ground;
            let inner_height = r.profile.first().unwrap()[1] - r.ground;
            for (radius, sign, facade_height) in
                [(r.outer, 1., outer_height), (r.inner, -1., inner_height)]
            {
                for floor in 0..4 {
                    let z = facade_height * floor as f64 / 4.;
                    let next = facade_height * (floor + 1) as f64 / 4.;
                    let wall = radius - sign * 1.8;
                    for (a, b, mat) in [
                        ([wall, z], [wall, next - 0.3], material::CAMPUS_GLASS),
                        (
                            [wall, next - 0.3],
                            [radius, next - 0.3],
                            material::PAINTED_METAL,
                        ),
                        (
                            [radius, next - 0.3],
                            [radius, next],
                            material::PAINTED_METAL,
                        ),
                        ([radius, next], [wall, next], material::PAINTED_METAL),
                    ] {
                        section.push(if sign > 0. {
                            edge(a, b, mat)
                        } else {
                            edge(b, a, mat)
                        });
                    }
                }
            }
            let mut roof = vec![[r.inner, inner_height]];
            roof.extend(r.profile.iter().map(|p| [p[0], p[1] - r.ground]));
            roof.push([r.outer, outer_height]);
            for w in roof.windows(2) {
                let slope = (w[1][1] - w[0][1]).abs() / (w[1][0] - w[0][0]);
                let mat = if slope > 0.25 || w[0][0] == r.inner || w[1][0] == r.outer {
                    material::PAINTED_METAL
                } else {
                    material::PHOTOVOLTAIC
                };
                section.push(edge(w[1], w[0], mat));
            }
            section.push(edge([r.inner, 0.], [0., 0.], material::FILL));
        } else {
            // The theater engineers publish the glazing diameter and height:
            // https://www.eocengineers.com/projects/steve-jobs-theater-293/
            let wall = 20.5;
            section.extend([
                edge([wall, 0.], [wall, 7.], material::THEATER_GLASS),
                edge([wall, 7.], [r.outer, 7.], material::PAINTED_METAL),
                edge([r.outer, 7.], [0., h], material::PAINTED_METAL),
            ]);
        }
        revolve(&mut m, &campus.plan, r.xy.extend(r.ground), &section);
        // The last section occupies the same position as the first, but its
        // glass is at the end of a full turn in the unwrapped facade.
        let last = m.sweeps.last_mut().unwrap().rings.last_mut().unwrap();
        last.along = std::f32::consts::TAU * last.half[0];
    }
    // Duck Pond is mapped as a nearly circular body of water. Preserve its
    // mapped centre and area; the terrain supplies its surroundings.
    if !campus.pond.is_empty() {
        let shore = &campus.pond;
        let area = shore.windows(2).map(|w| w[0].perp_dot(w[1])).sum::<f64>() / 2.;
        let centre = shore
            .windows(2)
            .map(|w| (w[0] + w[1]) * w[0].perp_dot(w[1]))
            .sum::<DVec2>()
            / (6. * area);
        let radius = (area.abs() / std::f64::consts::PI).sqrt();
        revolve(
            &mut m,
            &campus.plan,
            centre.extend(campus.roofs[0].ground),
            &[edge([radius, 0.05], [0., 0.05], material::POND)],
        );
    }
    for &[x, y, z, h, r] in &campus.trees {
        if r < tolerance {
            continue;
        }
        let section = [
            edge([0., 0.], [r, h / 2.], material::FOLIAGE),
            edge([r, h / 2.], [0., h], material::FOLIAGE),
        ];
        revolve(&mut m, &campus.plan, DVec3::new(x, y, z), &section);
    }
    if !campus.columns.is_empty() {
        // Bake the shared column with local Z vertical before placing it in the survey frame.
        let pole = Plan {
            origin: [0., 0., geodesy::WGS84.a * (1.0 - geodesy::WGS84.f)],
            east: [1., 0., 0.],
            north: [0., 1., 0.],
            up: [0., 0., 1.],
        };
        m.origin = pole.origin();
        let section = [
            edge([1., 0.], [1., 1.], material::BUFF_STONE),
            edge([1., 1.], [0., 1.], material::BUFF_STONE),
        ];
        let max_radius = campus.columns.iter().map(|c| c[3]).fold(0., f64::max);
        let sides = (std::f64::consts::PI / (1. - (tolerance / max_radius).min(1.)).acos())
            .ceil()
            .max(4.) as usize;
        rotunda::revolve_faceted(&mut m, &pole, DVec3::ZERO, &section, sides);
    }
    for t in &campus.towers {
        if t.max_tolerance.is_some_and(|h| tolerance >= h) {
            continue;
        }
        let mut section: Vec<_> = t
            .surfaces
            .iter()
            .filter(|_| t.skin_tolerance.is_none_or(|cut| tolerance >= cut))
            .map(|&(a, b, mat)| edge(a, b, mat))
            .collect();
        section.extend(
            t.openings
                .iter()
                .filter(|o| o.3 <= tolerance)
                .map(|&(r, low, high, _, mat)| edge([r, low], [r, high], mat)),
        );
        let (frame, base) = if let Some(axis) = t.axis {
            let rotation = glam::DQuat::from_rotation_arc(DVec3::Z, axis.normalize());
            let world =
                glam::DMat3::from_cols(campus.plan.east(), campus.plan.north(), campus.plan.up());
            (
                Plan {
                    origin: campus.plan.position(t.base).to_array(),
                    east: (world * (rotation * DVec3::X)).to_array(),
                    north: (world * (rotation * DVec3::Y)).to_array(),
                    up: (world * (rotation * DVec3::Z)).to_array(),
                },
                DVec3::ZERO,
            )
        } else {
            (campus.plan, t.base)
        };
        if section.is_empty() {
            // The resolved wire grid supplies this tower’s surface.
        } else if let Some(facets) = t.facets {
            rotunda::revolve_faceted(&mut m, &frame, base, &section, facets);
        } else {
            revolve(&mut m, &frame, base, &section);
        }
        let mut member = gantry::members(
            &mut m,
            campus.plan.east(),
            campus.plan.up(),
            tolerance,
            material::PAINTED_METAL,
        );
        for &(start, end, width, separation) in &t.struts {
            let a = campus.plan.position(t.base + start);
            let b = campus.plan.position(t.base + end);
            if separation >= tolerance && a.distance(b) >= tolerance {
                member(a, b, width, width);
            }
        }
    }
    m
}
