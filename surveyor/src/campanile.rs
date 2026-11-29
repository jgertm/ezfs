//! Measure the mapped tiers of a campanile, its open belfry and the
//! profile of the tiled dome and lantern. All elevations are plan-local.
use glam::{DVec2, DVec3};
use landmark::{mesh::material, osm::Extract, plan::{Plan, inside}};
use serde_json::{Value, json};

fn percentile(mut values: Vec<f64>, p: f64) -> Result<f64, String> {
    if values.is_empty() {
        return Err("empty campanile section".into());
    }
    values.sort_unstable_by(f64::total_cmp);
    Ok(values[((values.len() - 1) as f64 * p).round() as usize])
}

pub fn survey(
    map: &Extract,
    owned: &[i64],
    plan: Plan,
    cloud: &[DVec3],
    base: f64,
) -> Result<(Value, DVec3), String> {
    let stone = material::BUFF_STUCCO;
    let tile = material::CLAY_TILE;
    let height = percentile(cloud.iter().map(|p| p.z).collect(), 0.9999)? - base;
    let tips: Vec<_> = cloud.iter().filter(|p| p.z >= base + height - 1.).collect();
    let centre = tips.iter().map(|p| p.truncate()).sum::<DVec2>() / tips.len() as f64;
    let mut parts = Vec::new();
    for id in &owned[1..] {
        let w = map.way(*id).ok_or("missing mapped tier")?;
        let h = w
            .tags
            .get("height")
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or("mapped tier needs height")?;
        let mut line = map.line(w).ok_or("open tower part")?;
        line.pop();
        let poly: Vec<_> = line
            .into_iter()
            .map(|(lat, lon)| {
                plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                    lat, lon, 0.,
                )))
                .truncate()
                .to_array()
            })
            .collect();
        parts.push((h, poly));
    }
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The highest straight-sided octagon supports the dome and lantern.
    let bell = parts
        .iter()
        .rposition(|(_, p)| p.len() == 8)
        .ok_or("missing octagonal belfry")?;
    let outline = &parts[bell].1;
    let middle = outline.iter().map(|&p| DVec2::from_array(p)).sum::<DVec2>() / 8.;
    let poly: Vec<_> = outline
        .iter()
        .map(|&p| DVec2::from_array(p) + centre - middle)
        .collect();
    let sides: Vec<_> = poly
        .iter()
        .copied()
        .zip(poly.iter().copied().cycle().skip(1))
        .collect();
    // Inside a 0.75 m strip about the mapped face, a clear opening has
    // returns at the jambs on both sides and few at its centre. Pool the
    // eight equivalent faces to compensate for the oblique flight lines.
    let mut rows = vec![Vec::new(); height.ceil() as usize];
    for p in cloud {
        let h = p.z - base;
        if !(0.64 * height..0.86 * height).contains(&h) {
            continue;
        }
        for &(a, b) in &sides {
            let d = b - a;
            let v = p.truncate() - a;
            let t = v.dot(d) / d.length_squared();
            let depth = v.perp_dot(d) / d.length();
            if (0.0..1.).contains(&t) && depth.abs() < 0.75 {
                rows[h as usize].push((t, depth, d.length()));
            }
        }
    }
    let mut runs = Vec::<(usize, usize)>::new();
    for (i, v) in rows.iter().enumerate() {
        let counts = |lo: f64, hi: f64| v.iter().filter(|(t, _, _)| (lo..hi).contains(t)).count();
        let jambs = counts(0.15, 0.4).min(counts(0.6, 0.85));
        if jambs >= 3 && counts(0.43, 0.57) * 2 < jambs {
            if let Some(last) = runs.last_mut()
                && last.1 == i
            {
                last.1 += 1;
            } else {
                runs.push((i, i + 1));
            }
        }
    }
    let (lo, hi) = runs
        .into_iter()
        .max_by_key(|(a, b)| b - a)
        .filter(|(a, b)| b - a >= 2)
        .ok_or("no continuous open belfry in lidar")?;
    let samples = rows[lo..hi].iter().flatten();
    let gap = percentile(
        samples
            .clone()
            .map(|(t, _, l)| 2. * (t - 0.5).abs() * l)
            .collect(),
        0.1,
    )?;
    let depths = samples.map(|(_, d, _)| *d).collect::<Vec<_>>();
    let wall = percentile(depths.clone(), 0.9)? - percentile(depths, 0.1)?;
    let sill = base + lo as f64;
    let lintel = base + hi as f64;
    let spring = lintel - gap / 2.;
    let mut courses = Vec::new();
    let mut arches = Vec::new();
    for (i, (h, poly)) in parts[..bell].iter().enumerate() {
        // Prefer roof returns outside the taller parts. The modal 0.25 m
        // height bin rejects trees, parapets, and points on vertical walls.
        let mut bins = std::collections::BTreeMap::<i32, Vec<f64>>::new();
        for p in cloud.iter().filter(|p| {
            (p.z - base - h).abs() < 5.
                && inside(poly, p.truncate())
                && !parts[i + 1..].iter().any(|(_, q)| inside(q, p.truncate()))
        }) {
            bins.entry((p.z * 4.).round() as i32).or_default().push(p.z);
        }
        let (top, source) = match bins
            .into_values()
            .max_by_key(Vec::len)
            .filter(|v| v.len() >= 4)
        {
            Some(points) => (percentile(points, 0.5)?.min(sill), "lidar"),
            None => (base + h, "mapped height"),
        };
        let mut course = json!({"outline":poly,"bottom":base,"top":top,"material":stone,"height_source":source});
        if i + 1 == bell {
            // Three paired openings at the head of each tall face, as shown
            // in the university architect's elevation photograph. Heights
            // and spacing follow the surveyed shaft and mapped face width.
            // https://architectplanning.stanford.edu/hoover-tower
            course["material"] = json!(material::CAMPANILE_FACE);
            course["window_grid"] = json!([1., 1., 3.]);
        }
        courses.push(course);
    }
    // The raised platform ends at the sill of the eight arched openings.
    let below = parts[..bell]
        .iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .ok_or("missing shaft")?;
    let shaft_top = courses.last().unwrap()["top"].as_f64().unwrap();
    if shaft_top < sill {
        courses.push(json!({"outline":below.1,"bottom":shaft_top,"top":sill,"material":stone}));
    }
    for &(a, b) in &sides {
        let axis = (b - a).normalize();
        let cross = axis.perp() * wall / 2.;
        let jamb = (b.distance(a) - gap) / 2.;
        for (p, d) in [(a, axis), (b, -axis)] {
            let outline = [
                p + cross,
                p + cross + d * jamb,
                p - cross + d * jamb,
                p - cross,
            ];
            courses.push(json!({"outline":outline,"bottom":sill,"top":spring,"opening":gap,"material":stone}));
        }
        arches.push(json!({"from":a,"to":b,"width":wall,"clear":gap,"spring":spring,"crown":lintel+0.25,"material":stone}));
    }
    let r = poly.iter().map(|p| p.distance(centre)).sum::<f64>() / 8.;
    let mut radii = vec![[r, lintel - base]];
    // Horizontal sections through the cupola, with the height and radius
    // of the lantern measured independently of the larger shell below.
    for i in hi..height.ceil() as usize {
        let z = base + i as f64;
        let samples = cloud
            .iter()
            .filter(|p| (z..z + 1.).contains(&p.z))
            .map(|p| p.truncate().distance(centre))
            .filter(|x| *x < r + 1.)
            .collect::<Vec<_>>();
        if samples.len() >= 4 {
            radii.push([percentile(samples, 0.85)?, (i as f64 + 0.5).min(height)]);
        }
    }
    radii.push([0., height]);
    let drum = radii
        .iter()
        .find(|p| p[0] < r * 0.9)
        .ok_or("missing dome")?[1];
    let lantern = radii
        .iter()
        .find(|p| p[1] > drum && p[0] < r * 0.3)
        .ok_or("missing lantern")?[1];
    let surfaces = radii
        .windows(2)
        .map(|w| {
            let z = w[0][1];
            (
                w[0],
                w[1],
                if (drum..lantern).contains(&z) {
                    tile
                } else {
                    stone
                },
            )
        })
        .collect::<Vec<_>>();
    let towers = [
        json!({"base":centre.extend(base),"height":height,"surfaces":surfaces,"openings":[[r,lo,hi,gap,stone]],"struts":[]}),
    ];
    eprintln!(
        "Belfry: {} arches, {:.2} m clear, sill {:.2} m and arch top {:.2} m above ground",
        arches.len(),
        gap,
        sill - base,
        lintel - base
    );
    Ok((
        json!({"plan":plan,"ground":base,"height":height,"towers":towers,"courses":courses,"arches":arches}),
        plan.position(centre.extend(base + height)),
    ))
}
