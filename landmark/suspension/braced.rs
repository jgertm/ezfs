//! A pair of parallel main cables carried on battered, cross-braced towers.
//! Each measured span has its own cable parabola. Its endpoint at the saddle
//! is known independently of whether the lidar reached that high.
use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Design {
    name: String,
    attribution: Vec<String>,
    towers: [i64; 4],
    obstacles: [Option<String>; 4],
    /// Distances from each tower to its adjacent supports, metres.
    side_span: f64,
    inner_rise: f64,
    anchorage: i64,
    housing_length: f64,
    housing_height: f64,
    housing_width: f64,
    cable_entry: f64,
    spacing: f64,
    shaft: [f64; 2],
    base_spacing: f64,
    saddle_rise: f64,
    surveyed_crown: usize,
    /// Lower and upper joints of each X panel, as fractions of base-to-saddle height.
    panels: Vec<[f64; 2]>,
    brace_width: f64,
    lintel_depth: f64,
    diameter: f64,
    hanger_diameter: f64,
    pitch: f64,
    truss_depth: f64,
    truss_member: f64,
    lamp_rise: [f64; 2],
    fixture: lights::Fixture,
    pier_size: [[f64; 2]; 2],
    plate_to_low_water: f64,
    portal: Portal,
}
#[derive(Deserialize)]
struct Portal {
    width: f64,
    rise: f64,
    wall: f64,
    rib: f64,
}
#[derive(Deserialize)]
struct Survey {
    profile: Vec<[f64; 3]>,
    pier: [[[f64; 3]; 2]; 2],
    edges: Vec<[f64; 3]>,
    heads: Vec<[f64; 3]>,
    portals: [[f64; 3]; 2],
    deck_separation: f64,
}
struct Cable {
    station: f64,
    saddle: f64,
    sign: f64,
    length: f64,
    slope: f64,
    curvature: f64,
}
impl Cable {
    fn height(&self, x: f64) -> f64 {
        self.saddle + self.slope * x + self.curvature * x * x
    }
}

/// Deterministic two-point consensus with the saddle fixed. Small station
/// bins can contain trucks, lights or upper-truss returns in place of the
/// cable. Count agreement within one cable diameter, then refit by least
/// squares to the agreeing bins. Require observations across the span.
fn cable(
    station: f64,
    saddle: f64,
    span: f64,
    edge: &[[f64; 2]],
    diameter: f64,
) -> Result<Cable, String> {
    let sign = span.signum();
    let mut points: Vec<_> = edge
        .iter()
        .filter_map(|p| {
            let x = (p[0] - station) * sign;
            (x > 10. && x < span.abs()).then_some([x, p[1] - saddle])
        })
        .collect();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut best = (0, 0., 0.);
    for (i, &[x, y]) in points.iter().enumerate().step_by(2) {
        for &[v, w] in points[i + 1..].iter().step_by(2) {
            if v - x < span.abs() * 0.15 {
                continue;
            }
            let c = (w / v - y / x) / (v - x);
            let m = y / x - c * x;
            if c <= 0. || m >= 0. {
                continue;
            }
            let count = points
                .iter()
                .filter(|&&[x, y]| (y - x * (m + c * x)).abs() < diameter)
                .count();
            if count > best.0 {
                best = (count, m, c);
            }
        }
    }
    let (_, m, c) = best;
    let mut sums = [0.; 5];
    let mut end = 0f64;
    for &[x, y] in &points {
        if (y - x * (m + c * x)).abs() >= diameter {
            continue;
        }
        end = end.max(x);
        for (a, b) in sums
            .iter_mut()
            .zip([x * x, x.powi(3), x.powi(4), x * y, x * x * y])
        {
            *a += b;
        }
    }
    let [xx, xxx, xxxx, xy, xxy] = sums;
    let det = xx * xxxx - xxx * xxx;
    if best.0 < 8 || end < span.abs() * 0.4 || det <= 0. {
        return Err(format!(
            "insufficient cable at {station} towards {span}: {} matching bins",
            best.0
        ));
    }
    // Retain the designed end if a return lies in its last 5 m bin.
    if span.abs() - end < 5. {
        end = span.abs();
    }
    eprintln!(
        "tower station {station:.1}: {}/{} bins agree, {end:.1} of {:.1} m",
        best.0,
        points.len(),
        span.abs()
    );
    Ok(Cable {
        station,
        saddle,
        sign,
        length: end,
        slope: (xy * xxxx - xxy * xxx) / det,
        curvature: (xxy * xx - xy * xxx) / det,
    })
}

pub(super) fn build(args: Args, map: Extract, d: Design) -> Result<(), String> {
    let survey: Survey = serde_json::from_str(&read(&args.profile)?).map_err(|e| e.to_string())?;
    let centres = d
        .towers
        .map(|id| footprint_centre(&map, id))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let plan = Plan::at(geodesy::from_ecef(centres[0]));
    let along = plan.of(centres[3]).truncate().normalize();
    let right = DVec2::new(along.y, -along.x);
    let local = |[a, b, h]: [f64; 3]| plan.of(earth(a, b, h));
    let stations = |points: &[[f64; 3]]| {
        let mut q: Vec<_> = points
            .iter()
            .map(|&p| {
                let v = local(p);
                [v.truncate().dot(along), v.z]
            })
            .collect();
        q.sort_by(|a, b| a[0].total_cmp(&b[0]));
        q
    };
    let outer_caps = survey.pier.map(|v| local(v[0]).z);
    let measured = survey
        .pier
        .get(d.surveyed_crown)
        .ok_or("missing measured crown")?;
    let crown = local(measured[1]).z - local(measured[0]).z;
    let towers: Vec<_> = centres
        .iter()
        .map(|&c| plan.of(c).truncate().dot(along))
        .collect();
    // Interpolate the actual ellipsoid heights of the caps, then put each
    // result back in the common tangent frame (including Earth's curvature).
    let caps = std::array::from_fn::<_, 4, _>(|i| {
        let fraction = towers[i] / towers[3];
        let h = survey.pier[0][0][2] + fraction * (survey.pier[1][0][2] - survey.pier[0][0][2]);
        let g = geodesy::from_ecef(centres[i]);
        match i {
            0 => outer_caps[0],
            3 => outer_caps[1],
            _ => plan.of(geodesy::to_ecef(Geodetic { height: h, ..g })).z,
        }
    });
    let rises = [0., d.inner_rise, d.inner_rise, 0.];
    let b = Bridge {
        plan,
        along,
        right,
        towers,
        tops: (0..4).map(|i| caps[i] + crown + rises[i]).collect(),
        deck: stations(&survey.profile),
        parts: vec![],
        osm_ways: d.towers.into_iter().chain([d.anchorage]).collect(),
    };
    b.write_ownership(&args.ownership)?;
    let anchor = plan
        .of(footprint_centre(&map, d.anchorage)?)
        .truncate()
        .dot(along);
    let outline = map
        .line(map.way(d.anchorage).unwrap())
        .ok_or("incomplete anchorage")?;
    let extent = |axis: DVec2| {
        let q = outline
            .iter()
            .map(|&(a, b)| local([a, b, 0.]).truncate().dot(axis));
        q.clone().fold(f64::NEG_INFINITY, f64::max) - q.fold(f64::INFINITY, f64::min)
    };
    let anchor_size = [extent(right), extent(along)];
    let edge = stations(&survey.edges);
    let saddle = |i: usize| caps[i] + d.saddle_rise + rises[i];
    let mut cables = Vec::new();
    for (outer, inner, sign) in [(0, 1, 1.), (3, 2, -1.)] {
        let s = b.towers[outer];
        let mut outside = cable(s, saddle(outer), -sign * d.side_span, &edge, d.diameter)?;
        outside.length = d.side_span;
        let main_length = (b.towers[inner] - s).abs();
        let mut main = cable(s, saddle(outer), sign * main_length, &edge, d.diameter)?;
        // Refit to the observed inliers with both mapped saddle ends fixed.
        let chord = (saddle(inner) - saddle(outer)) / main_length;
        let (mut xy, mut xx) = (0., 0.);
        for &[at, z] in &edge {
            let x = (at - s) * sign;
            if x > 10. && x < main_length && (z - main.height(x)).abs() < d.diameter {
                let basis = x * (x - main_length);
                xy += basis * (z - saddle(outer) - chord * x);
                xx += basis * basis;
            }
        }
        if xx == 0. {
            return Err("no observations for constrained main cable".into());
        }
        main.curvature = xy / xx;
        main.length = main_length;
        main.slope = chord - main.curvature * main_length;
        let tie = anchor - sign * d.housing_length / 2.;
        let len = (tie - b.towers[inner]).abs();
        let tie_z = b.road(anchor) - survey.deck_separation + d.cable_entry;
        let inside = Cable {
            station: b.towers[inner],
            saddle: saddle(inner),
            sign,
            length: len,
            slope: (tie_z - saddle(inner)) / len - outside.curvature * len,
            curvature: outside.curvature,
        };
        cables.extend([outside, main, inside]);
    }
    let mut positions = BTreeMap::new();
    for (i, id) in d.obstacles.iter().enumerate() {
        if let Some(id) = id {
            positions.insert(id, b.point(b.towers[i], 0., b.tops[i]).to_array());
        }
    }
    if let Some(path) = &args.summary {
        let towers: Vec<_>=(0..4).map(|i| serde_json::json!({"way":d.towers[i],
            "cap_source":if i==0 || i==3 {"2010 lidar"} else {"HAER common plate elevation interpolated between measured outer caps"},
            "crown_source":match i {0=>"2010 lidar",3=>"HAER matching outer tower above measured cap",_=>"HAER 44 ft taller above plate"},
            "crown_ellipsoid_m":geodesy::from_ecef(b.point(b.towers[i],0.,b.tops[i])).height})).collect();
        write(path,serde_json::json!({"towers":towers,"anchorage":{"way":d.anchorage,"source":"OSM footprint, OPAC Fig. 1 and HAER steel hood elevation"}}).to_string())?;
    }
    write(
        &args.positions,
        serde_json::to_vec(&positions).map_err(|e| e.to_string())?,
    )?;
    laps::lap("fit measured suspension cables");
    let mut lamps = vec![];
    let mut last = [f64::NEG_INFINITY; 2];
    for q in &survey.heads {
        let p = local(*q);
        let s = p.truncate().dot(along);
        if !cables
            .iter()
            .any(|c| (0.0..=c.length).contains(&((s - c.station) * c.sign)))
        {
            continue;
        }
        let dz = p.z - b.road(s);
        let side = (p.truncate().dot(right) > 0.) as usize;
        if (d.lamp_rise[0]..=d.lamp_rise[1]).contains(&dz) && s - last[side] > 4. {
            lamps.push(lights::Light {
                what: "roadway".into(),
                at: plan.position(p).to_array(),
                ground: false,
                mount: 0.,
                facing: 0.,
                phase: 0.,
                fixture: d.fixture,
            });
            last[side] = s;
        }
    }
    // Both rows have enough measured consecutive stations to recover the
    // regular pitch. Fill only missing stations between two observed heads.
    let measured_lamps = lamps.len();
    for side in [false, true] {
        let mut row: Vec<_> = lamps[..measured_lamps]
            .iter()
            .filter_map(|lamp| {
                let p = plan.of(DVec3::from_array(lamp.at));
                let x = p.truncate().dot(right);
                let s = p.truncate().dot(along);
                ((x > 0.) == side).then_some((s, x, p.z - b.road(s)))
            })
            .collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        if row.len() < 3 {
            continue;
        }
        let mut gaps: Vec<_> = row.windows(2).map(|w| w[1].0 - w[0].0).collect();
        gaps.sort_by(f64::total_cmp);
        let pitch = gaps[gaps.len() / 2];
        for pair in row.windows(2) {
            let [a, z] = [pair[0], pair[1]];
            let intervals = ((z.0 - a.0) / pitch).round() as usize;
            for i in 1..intervals {
                let f = i as f64 / intervals as f64;
                let s = a.0 + (z.0 - a.0) * f;
                let at = b.point(s, a.1 + (z.1 - a.1) * f, b.road(s) + a.2 + (z.2 - a.2) * f);
                let mut lamp = lamps[0].clone();
                lamp.at = at.to_array();
                lamps.push(lamp);
            }
        }
    }
    eprintln!(
        "{measured_lamps} surveyed roadway heads, {} inferred in gaps",
        lamps.len() - measured_lamps
    );
    let mut attribution = vec![map.attribution];
    attribution.extend(d.attribution.iter().cloned());
    let set=lights::Set{format:lights::FORMAT,name:d.name.clone(),attribution,lights:lamps,
        sources:vec!["2010 lidar returns on the inboard ends of the roadway light arms; missing stations interpolated at each row’s median observed spacing. The regional FAA set supplies the verified tower beacons.".into()]};
    let portals = survey.portals.map(|[lat, lon, h]| earth(lat, lon, h));
    finish(args, plan, set, |t| {
        let mut m = model(&b, &d, &caps, &cables, t);
        let axis = plan.east() * right.x + plan.north() * right.y;
        let floor = b.road(anchor) - survey.deck_separation;
        member(
            &mut m,
            axis,
            b.point(anchor, 0., caps[0] - d.plate_to_low_water),
            b.point(anchor, 0., floor - 2.12),
            anchor_size[0],
            anchor_size[1],
            true,
            true,
        );
        for side in [-1., 1.] {
            let x = side * d.spacing / 2.;
            member(
                &mut m,
                axis,
                b.point(anchor, x, floor - 2.12),
                b.point(anchor, x, floor + d.housing_height),
                d.housing_width,
                d.housing_length,
                false,
                true,
            );
        }
        for i in 0..2 {
            portal(
                &mut m,
                &d.portal,
                portals[i],
                portals[1 - i],
                survey.deck_separation,
                t,
            );
        }
        m
    })
}

fn model(b: &Bridge, d: &Design, caps: &[f64; 4], cables: &[Cable], t: f64) -> Model {
    let mut model = empty(b, material::GALVANIZED_STEEL, t);
    let transverse = b.plan.east() * b.right.x + b.plan.north() * b.right.y;
    let longitudinal = b.plan.east() * b.along.x + b.plan.north() * b.along.y;
    for (i, &s) in b.towers.iter().enumerate() {
        let cap = caps[i];
        let [w, l] = d.pier_size[usize::from(i >= 2)];
        member(
            &mut model,
            transverse,
            b.point(s, 0., cap - d.plate_to_low_water),
            b.point(s, 0., cap),
            w,
            l,
            true,
            true,
        );
        let rise = d.saddle_rise + if i == 1 || i == 2 { d.inner_rise } else { 0. };
        let saddle = cap + rise;
        let x = |z: f64| {
            (d.base_spacing + (d.spacing - d.base_spacing) * ((z - cap) / rise).clamp(0., 1.)) / 2.
        };
        let mut beam =
            |a: DVec3, z: DVec3, w, h, axis| member(&mut model, axis, a, z, w, h, false, true);
        for side in [-1., 1.] {
            beam(
                b.point(s, side * x(cap), cap),
                b.point(s, side * x(saddle), b.tops[i]),
                d.shaft[0],
                d.shaft[1],
                transverse,
            );
        }
        // Flat faces of the upper strut and the diagonals lie in the tower plane.
        let lintel = b.tops[i] - d.lintel_depth / 2.;
        beam(
            b.point(s, -x(lintel), lintel),
            b.point(s, x(lintel), lintel),
            d.shaft[1],
            d.lintel_depth,
            longitudinal,
        );
        if t < d.spacing / 2. {
            for &[lo, hi] in &d.panels {
                let z0 = cap + lo * rise;
                let z1 = cap + hi * rise;
                for side in [-1., 1.] {
                    beam(
                        b.point(s, side * x(z0), z0),
                        b.point(s, -side * x(z1), z1),
                        d.brace_width,
                        d.brace_width,
                        longitudinal,
                    );
                }
            }
        }
    }
    for c in cables {
        let n = (c.length * (c.curvature / (4. * t)).sqrt()).ceil().max(1.) as usize;
        for side in [-1., 1.] {
            let x = side * d.spacing / 2.;
            let point = |h: f64| b.point(c.station + h * c.sign, x, c.height(h));
            for i in 0..n {
                let a = c.length * i as f64 / n as f64;
                let z = c.length * (i + 1) as f64 / n as f64;
                member(
                    &mut model,
                    transverse,
                    point(a),
                    point(z),
                    d.diameter,
                    d.diameter,
                    false,
                    false,
                );
            }
            if t * 2. < d.pitch {
                let panels = (c.length / d.pitch).round().max(1.) as usize;
                let pitch = c.length / panels as f64;
                for i in 1..=panels {
                    let h = i as f64 * pitch;
                    let s = c.station + c.sign * h;
                    let previous = s - c.sign * pitch;
                    // Top chord at the upper slab. The bottom chord and
                    // diagonals enclose both roadways carried in the bridge tiles.
                    let bottom = |at| b.point(at, x, b.road(at) - d.truss_depth);
                    let top = |at| b.point(at, x, b.road(at));
                    let web = if i % 2 == 0 {
                        (bottom(previous), top(s))
                    } else {
                        (top(previous), bottom(s))
                    };
                    for (a, z) in [
                        (bottom(previous), bottom(s)),
                        (top(previous), top(s)),
                        (bottom(s), top(s)),
                        web,
                    ] {
                        member(
                            &mut model,
                            transverse,
                            a,
                            z,
                            d.truss_member,
                            d.truss_member,
                            false,
                            false,
                        );
                    }
                    if c.height(h) > b.road(s) + d.diameter {
                        member(
                            &mut model,
                            transverse,
                            b.point(s, x, b.road(s)),
                            point(h),
                            d.hanger_diameter,
                            d.hanger_diameter,
                            false,
                            false,
                        );
                    }
                }
            }
        }
    }
    model
}

/// Rib and jambs of a segmental arch. The render terrain carries the island.
fn portal(m: &mut Model, d: &Portal, road: DVec3, other: DVec3, drop: f64, t: f64) {
    let up = Plan::at(geodesy::from_ecef(road)).up();
    let axis = (other - road).reject_from_normalized(up).normalize();
    let right = axis.cross(up).normalize();
    let spring = road + up * (d.wall - drop);
    let radius = d.width * d.width / (8. * d.rise) + d.rise / 2.;
    let angle = (d.width / (2. * radius)).asin();
    // The published dimensions describe the inside face. Place the member
    // centre half a rib thickness outside this clear opening.
    let centre = spring - up * (radius - d.rise);
    let point = |a: f64| centre + (right * a.sin() + up * a.cos()) * (radius + d.rib / 2.);
    for sign in [-1., 1.] {
        let top = point(sign * angle);
        member(m, axis, top - up * d.wall, top, d.rib, d.rib, true, true);
    }
    let count = ((2. * angle) / (2. * (1. - (t / radius).min(1.)).acos()))
        .ceil()
        .max(2.) as usize;
    for i in 0..count {
        let a = |n: usize| angle * (2. * n as f64 / count as f64 - 1.);
        member(
            m,
            axis,
            point(a(i)),
            point(a(i + 1)),
            d.rib,
            d.rib,
            true,
            true,
        );
    }
}
