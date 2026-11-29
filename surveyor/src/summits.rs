//! Measure a campus of mapped buildings, observing domes, and lookout towers.
//! Use the same tangent plane for every part. Crop each point-cloud read to
//! the individual footprint so valleys between mountaintops cost nothing.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{
    mesh::material,
    osm::Extract,
    plan::{Plan, inside},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    name: String,
    #[arg(long)]
    attribution: String,
    #[arg(long, value_delimiter = ',')]
    hall: Vec<i64>,
    #[arg(long, value_delimiter = ',')]
    dome: Vec<i64>,
    /// LAS class of returns on the buildings in this survey.
    #[arg(long, default_value_t = lidar::class::BUILDING)]
    roof_class: u8,
    /// A stone lookout with an airway beacon above its octagonal roof.
    #[arg(long, requires = "lights")]
    lookout: Option<i64>,
    #[arg(long)]
    lights: Option<PathBuf>,
    /// Concrete tower with a raised antenna pedestal and structural bays.
    #[arg(long)]
    pedestal: Option<i64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
fn q(sample: impl Iterator<Item = f64>, f: f64) -> Result<f64, String> {
    let mut v: Vec<_> = sample.collect();
    if v.len() < 3 {
        return Err("insufficient returns for building section".into());
    }
    let k = ((v.len() - 1) as f64 * f).round() as usize;
    Ok(*v.select_nth_unstable_by(k, f64::total_cmp).1)
}
fn footprint(map: &Extract, id: i64) -> Result<Vec<(f64, f64)>, String> {
    let mut ring = map
        .way(id)
        .and_then(|w| map.line(w))
        .ok_or_else(|| format!("missing outline {id}"))?;
    if ring.len() < 4 || ring.pop() != ring.first().copied() {
        return Err(format!("open building {id}"));
    }
    Ok(ring)
}
fn save(path: &PathBuf, data: Value) -> Result<(), String> {
    fs::write(path, data.to_string()).map_err(|e| format!("{}: {e}", path.display()))
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let ways: Vec<_> = a
        .hall
        .iter()
        .chain(&a.dome)
        .chain(&a.lookout)
        .chain(&a.pedestal)
        .copied()
        .collect();
    let (lat, lon) = footprint(&map, *ways.first().ok_or("no buildings")?)?[0];
    let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
    let mut courses = vec![];
    let mut towers = vec![];
    let mut measured = vec![];
    let mut thickness = 0f64;
    for &id in &ways {
        let ring: Vec<_> = footprint(&map, id)?
            .into_iter()
            .map(|(lat, lon)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
            })
            .collect();
        let outline: Vec<_> = ring.iter().map(|p| p.to_array()).collect();
        let lo = ring.iter().copied().reduce(DVec2::min).unwrap();
        let hi = ring.iter().copied().reduce(DVec2::max).unwrap();
        let mut centre = (lo + hi) * 0.5;
        let cloud = lidar::within(
            &a.lidar,
            &plan,
            [lo.x - 6., lo.y - 6., hi.x + 6., hi.y + 6.],
            &a.geoid18,
        )?;
        if cloud.adjustment != datum::Nad83::Adjustment2011 {
            return Err(format!("unsupported horizontal datum in {}", cloud.crs));
        }
        let local = |r: &lidar::Return| {
            plan.of(geodesy::to_ecef(Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            }))
        };
        let ground: Vec<_> = cloud
            .returns
            .iter()
            .filter(|r| r.class == 2)
            .map(local)
            .filter(|p| {
                p.x >= lo.x - 4. && p.y >= lo.y - 4. && p.x <= hi.x + 4. && p.y <= hi.y + 4.
            })
            .map(|p| p.z)
            .collect();
        let foot = q(ground.iter().copied(), 0.05)?;
        let grade = q(ground.iter().copied(), 0.5)?;
        // The 2019 Diablo survey has ground and unclassified returns; the
        // summit is bare rock. Santa Clara's classified building returns
        // exclude trees near the buildings on Mount Hamilton.
        let class = a.roof_class;
        let pts: Vec<_> = cloud
            .returns
            .iter()
            .filter(|r| r.class == class)
            .map(local)
            .filter(|p| inside(&outline, p.truncate()))
            .collect();
        // The main hall outline can include a dome. Only its own roof
        // returns set the height of the adjoining rectilinear part.
        let inset_domes = if a.hall.contains(&id) {
            a.dome
                .iter()
                .map(|&d| -> Result<Vec<_>, String> {
                    Ok(footprint(&map, d)?
                        .into_iter()
                        .map(|(lat, lon)| {
                            plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                                .truncate()
                                .to_array()
                        })
                        .collect())
                })
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let roof = q(
            pts.iter()
                .filter(|p| !inset_domes.iter().any(|d| inside(d, p.truncate())))
                .map(|p| p.z),
            0.5,
        )?;
        let top = q(pts.iter().map(|p| p.z), 0.995)?;
        let mut radius = q(ring.iter().map(|p| p.distance(centre)), 0.5)?;
        if a.dome.contains(&id) {
            // A shutter occupies only a narrow azimuth. Use the midranges
            // of three cuts below the crown to locate the axis independently
            // of the registration of the mapped outline. Measure the shell
            // near its equator, where its diameter is greatest.
            let near: Vec<_> = cloud
                .returns
                .iter()
                .filter(|r| r.class == class)
                .map(local)
                .filter(|p| p.truncate().distance(centre) < 1.4 * radius)
                .collect();
            let mut axes = Vec::new();
            for drop in [0.25, 0.4, 0.55] {
                let cut: Vec<_> = near
                    .iter()
                    .filter(|p| (p.z - (top - drop * radius)).abs() < 0.07 * radius)
                    .collect();
                let mid = |direction: DVec2| -> Result<f64, String> {
                    let v = || cut.iter().map(|p| p.truncate().dot(direction));
                    Ok((q(v(), 0.01)? + q(v(), 0.99)?) * 0.5)
                };
                axes.push(DVec2::new(mid(DVec2::X)?, mid(DVec2::Y)?));
            }
            centre = DVec2::new(
                q(axes.iter().map(|p| p.x), 0.5)?,
                q(axes.iter().map(|p| p.y), 0.5)?,
            );
            let belt = near.iter().filter(|p| {
                p.z < top - radius * 0.75
                    && p.z > top - radius * 1.05
                    && p.truncate().distance(centre) < radius * 1.08
            });
            radius = q(belt.map(|p| p.truncate().distance(centre)), 0.8)?;
            // One metre concentric bands follow the metal shell. The median
            // rejects a narrow raised shutter. Keep the centre cap closed.
            let bands = radius.ceil() as usize;
            let mut profile = vec![];
            for j in (0..bands).rev() {
                let inside = near.iter().filter(|p| {
                    ((p.truncate().distance(centre) / radius * bands as f64).floor() as usize) == j
                });
                let z = q(inside.clone().map(|p| p.z), 0.5)?;
                let r = q(inside.map(|p| p.truncate().distance(centre)), 0.5)?;
                profile.push([r, z - foot]);
            }
            let mut surfaces = vec![(
                [radius, 0.],
                [radius, profile[0][1]],
                material::PALE_MASONRY,
            )];
            let mut last = [radius, profile[0][1]];
            for next in profile.into_iter().chain([[0., top - foot]]) {
                // White painted sheet exterior visible in UC’s Mount Hamilton photograph.
                const WHITE_DOME_SHEET: u8 = 58;
                surfaces.push((last, next, WHITE_DOME_SHEET));
                last = next;
            }
            towers.push(json!({"base":centre.extend(foot),"height":top-foot,"surfaces":surfaces,"struts":[]}));
        } else if Some(id) == a.lookout {
            // The densest horizontal layer in the upper half is the
            // observation tower roof. Returns above it locate the housing.
            let mut layers = std::collections::BTreeMap::<i64, usize>::new();
            for p in pts.iter().filter(|p| p.z > roof) {
                *layers.entry((p.z * 4.).round() as i64).or_default() += 1;
            }
            let level = *layers
                .iter()
                .max_by_key(|x| x.1)
                .ok_or("missing lookout roof")?
                .0 as f64
                / 4.;
            // The glass of the lookout returns few pulses between the
            // opaque sill and eave. Locate that band in the perimeter
            // profile rather than counting storeys.
            let mut facade: Vec<_> = pts
                .iter()
                .filter(|p| {
                    p.z < level && p.z > roof && p.truncate().distance(centre) > 0.75 * radius
                })
                .map(|p| p.z)
                .collect();
            facade.sort_unstable_by(f64::total_cmp);
            let glazing = facade
                .windows(2)
                .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
                .ok_or("no lookout facade")?;
            for (bottom, top, mat) in [
                (foot, glazing[0], material::PALE_MASONRY),
                (glazing[0], glazing[1], material::UNLIT_GLAZING),
                (glazing[1], level, material::PAINTED_METAL),
            ] {
                courses.push(json!({"outline":outline,"bottom":bottom,"top":top,"material":mat}));
            }
            let beacon: Vec<_> = pts.iter().filter(|p| p.z > level + 1.).collect();
            let xy = DVec2::new(
                q(beacon.iter().map(|p| p.x), 0.5)?,
                q(beacon.iter().map(|p| p.y), 0.5)?,
            );
            let crown = q(beacon.iter().map(|p| p.z), 0.95)?;
            let r = q(beacon.iter().map(|p| p.truncate().distance(xy)), 0.65)?;
            let focus = q(beacon.iter().map(|p| p.z), 0.5)?;
            // The rotating optic stands exposed above the pitched roof.
            // Keep the horizon through the optical centre open, as in the
            // ceremony photograph: elivermore.com/photos/diablo_beacon01.htm.
            let sill = q(beacon.iter().map(|p| p.z), 0.25)?;
            let cap = q(beacon.iter().map(|p| p.z), 0.8)?;
            let surfaces = [
                ([radius, 0.], [r, sill - level], material::PAINTED_METAL),
                (
                    [r, sill - level],
                    [0., sill - level],
                    material::PAINTED_METAL,
                ),
                (
                    [r * 0.5, cap - level],
                    [0., crown - level],
                    material::PAINTED_METAL,
                ),
            ];
            towers.push(json!({"base":xy.extend(level),"height":crown-level,"facets":8,"surfaces":surfaces,"struts":[]}));
            save(
                a.lights.as_ref().unwrap(),
                json!({"format":1,"name":"Mount Diablo memorial beacon","attribution":[a.attribution],"sources":["California State Parks and Save Mount Diablo, annual Pearl Harbor lighting"],"lights":[{"what":"historic airway beacon","ground":false,"mount":0,"facing":0,"phase":0,"at":plan.position(xy.extend(focus)),"fixture":{"kind":"memorial_airway"}}]}),
            )?;
        } else if Some(id) == a.pedestal {
            // Historic Structure Report (WJE, 2019), pp. 22–23. Four
            // 30-inch pilasters project 8 inches on each three-bay face.
            // The 39-inch roof pedestal is independent of the outer walls.
            // https://www.openspace.org/sites/default/files/20200212_RadarTowerWJE_Contract%20Amendment_R-20-19.pdf
            let u = (ring[1] - ring[0]).normalize();
            let v = u.perp();
            let slab: Vec<_> = cloud
                .returns
                .iter()
                .filter(|r| r.class == 6)
                .map(local)
                .filter(|p| (p.z - roof).abs() < 0.2 && p.truncate().distance(centre) < radius + 3.)
                .collect();
            let rect = |points: &[glam::DVec3]| -> Result<[DVec2; 4], String> {
                let limits = |axis: DVec2| -> Result<_, String> {
                    let values = || points.iter().map(|p| (p.truncate() - centre).dot(axis));
                    Ok((q(values(), 0.005)?, q(values(), 0.995)?))
                };
                let (x, xx) = limits(u)?;
                let (y, yy) = limits(v)?;
                Ok([[x, y], [xx, y], [xx, yy], [x, yy]].map(|[s, t]| centre + s * u + t * v))
            };
            let walls = rect(&slab)?;
            let raised: Vec<_> = pts
                .iter()
                .copied()
                .filter(|p| p.z > (roof + top) * 0.5)
                .collect();
            courses.push(
                json!({"outline":walls,"bottom":foot,"top":roof,"material":material::FORMED_CONCRETE}),
            );
            courses.push(json!({"outline":rect(&raised)?,"bottom":roof,"top":top,"material":material::FORMED_CONCRETE}));
            let width = 30. * 0.0254;
            let projection = 8. * 0.0254;
            for i in 0..4 {
                let start = walls[i];
                let end = walls[(i + 1) % 4];
                let along = (end - start).normalize();
                for bay in 0..=3 {
                    let c = start.lerp(end, bay as f64 / 3.);
                    let p = if bay == 0 {
                        c
                    } else {
                        c - along * (width / 2.)
                    };
                    let q = if bay == 3 { c } else { p + along * width };
                    let step = -along.perp() * projection;
                    courses.push(json!({"outline":[p,q,q+step,p+step],"bottom":foot,"top":roof,"opening":width,"material":material::FORMED_CONCRETE}));
                }
            }
        } else {
            // The summit museum with the beacon lookout has local stone walls.
            let wall = if a.lookout.is_some() { material::COLUSA_STONE } else { material::PALE_MASONRY };
            courses.push(json!({"outline":outline,"bottom":foot,"top":roof,"material":wall}));
        }
        thickness = thickness.max((hi - lo).min_element().min(top - foot));
        measured.push(json!({"way":id,"centre":centre,"mapped_extent":hi-lo,"grade":grade,"roof":roof,"top":top,"returns":pts.len(),"radius":radius}));
    }
    save(
        &a.out,
        json!({"name":a.name,"plan":plan,"attribution":a.attribution,"map_credit":map.attribution,"osm_ways":ways,"osm_relations":[],"courses":courses,"towers":towers,"thickness":thickness,"measurements":measured}),
    )
}
