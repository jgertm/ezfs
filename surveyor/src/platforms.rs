//! Close a pair of mapped boarding edges, or measure a line-only platform
//! across the track from the lidar. All distances are in the station's ENU frame.
use super::*;

pub(super) fn joined(mut a: Ring, mut b: Ring) -> Ring {
    let start = DVec2::from_array(a[0]);
    if start.distance(DVec2::from_array(b[0]))
        < start.distance(DVec2::from_array(*b.last().unwrap()))
    {
        b.reverse();
    }
    a.extend(b);
    anticlockwise(a)
}

fn anticlockwise(mut r: Ring) -> Ring {
    if building::shape::signed_area2(&r) < 0. {
        r.reverse();
    }
    r
}

/// Offset the mapped centreline along the angle bisector at each vertex.
/// Widths can differ to the left and right of a roughly mapped line.
fn offset(line: &[DVec2], width: f64) -> impl Iterator<Item = [f64; 2]> + '_ {
    line.iter().enumerate().map(move |(i, &p)| {
        let before = i.checked_sub(1).and_then(|j| (p - line[j]).try_normalize());
        let after = line.get(i + 1).and_then(|q| (*q - p).try_normalize());
        let tangent = before.or(after).unwrap();
        let middle = (tangent + after.unwrap_or(tangent)).normalize();
        (p + width * middle.perp() / middle.dot(tangent)).to_array()
    })
}

pub(super) fn measured_outline(line: &Ring, cloud: &[(u8, DVec3)]) -> Result<Ring, String> {
    let line: Vec<_> = line.iter().copied().map(DVec2::from_array).collect();
    let mut sections = Vec::new();
    let mut length = 0.;
    for seg in line.windows(2) {
        let delta = seg[1] - seg[0];
        if let Some(direction) = delta.try_normalize() {
            sections.push((seg[0], direction, delta.length(), length));
            length += delta.length();
        }
    }
    if sections.is_empty() {
        return Err("platform without a usable alignment".into());
    }
    // Twelve sections through the middle 80% of the platform. Reference
    // each section to its own surface so the longitudinal grade cancels.
    // Half-metre bins resolve the change from the paved top to the ballast.
    const R: usize = 32;
    let mut grid: Vec<Vec<Vec<f64>>> = vec![vec![vec![]; R * 2 + 1]; 12];
    for &(class, p) in cloud {
        if !matches!(class, 1 | 2 | 11 | 17) {
            continue;
        }
        let xy = p.truncate();
        let mut best = (f64::INFINITY, 0., 0.);
        for &(start, t, len, along) in &sections {
            let v = xy - start;
            let u = v.dot(t).clamp(0., len);
            let dist = (v - t * u).length_squared();
            if dist < best.0 {
                best = (dist, along + u, t.perp_dot(v));
            }
        }
        let (dist, along, side) = best;
        if dist > 256. || !(0.1..0.9).contains(&(along / length)) {
            continue;
        }
        let i = ((along / length - 0.1) * 15.) as usize;
        let j = (side * 2.).round() as isize + R as isize;
        grid[i.min(11)][j as usize].push(p.z);
    }
    let mut sides = [Vec::new(), Vec::new()];
    for row in grid {
        let z: Vec<_> = row
            .into_iter()
            .map(|samples| (samples.len() >= 4).then(|| q(samples, 0.5).unwrap()))
            .collect();
        let Some(centre) = z[R] else {
            continue;
        };
        for (i, sign) in [-1isize, 1].into_iter().enumerate() {
            let edge = (1..R).find(|&j| {
                [j, j + 1].iter().all(|k| {
                    let ix = (R as isize + sign * *k as isize) as usize;
                    z[ix].is_some_and(|h| (h - centre).abs() > 0.12)
                })
            });
            if let Some(n) = edge {
                sides[i].push((n as f64 - 0.5) * 0.5);
            }
        }
    }
    // Require an independently detected edge on each side in at least
    // one quarter of the sections. A missing edge does not supply a width.
    if sides.iter().any(|v| v.len() < 3) {
        return Err(format!(
            "unresolved platform sides in {:?} of 12 sections",
            sides.each_ref().map(Vec::len)
        ));
    }
    let [a, b] = sides;
    let left = q(b, 0.5)?;
    let right = q(a, 0.5)?;
    let mut outline: Ring = offset(&line, left).collect();
    let mut opposite: Ring = offset(&line, -right).collect();
    opposite.reverse();
    outline.extend(opposite);
    Ok(anticlockwise(outline))
}

/// A shelter mapped as a point has no width in the map. Find the contiguous
/// patch of overhead returns nearest that point, in the platform's frame.
/// Reject an edge cut by the 10 m search radius, sparse patches and trees.
pub(super) fn shelter(
    at: DVec2,
    along: DVec2,
    floor: f64,
    cloud: &[(u8, DVec3)],
    roof_class: u8,
) -> Option<(Ring, f64)> {
    let mut cells = BTreeMap::<(i32, i32), Vec<DVec3>>::new();
    for &(class, p) in cloud {
        let d = p.truncate() - at;
        if d.length_squared() > 100.
            || !(1.9..6.).contains(&(p.z - floor))
            || !(class == roof_class || class == 1)
        {
            continue;
        }
        let local = DVec3::new(d.dot(along), along.perp_dot(d), p.z);
        cells
            .entry((local.x.floor() as i32, local.y.floor() as i32))
            .or_default()
            .push(local);
    }
    let seed = *cells
        .keys()
        .min_by_key(|&&(x, y)| (2 * x + 1).pow(2) + (2 * y + 1).pow(2))?;
    if (2 * seed.0 + 1).pow(2) + (2 * seed.1 + 1).pow(2) > 36 {
        return None;
    }
    let mut stack = vec![seed];
    let mut roof = vec![];
    while let Some((x, y)) = stack.pop() {
        if let Some(mut values) = cells.remove(&(x, y)) {
            roof.append(&mut values);
            stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
    }
    if roof.len() < 8 || roof.iter().any(|p| p.truncate().length() > 9.) {
        return None;
    }
    let top = heights(&roof, 0.5).ok()?;
    if roof.iter().filter(|p| (p.z - top).abs() < 0.45).count() * 4 < roof.len() * 3 {
        return None;
    }
    roof.retain(|p| (p.z - top).abs() < 0.45);
    let bounds = |coord: fn(&DVec3) -> f64| {
        let v: Vec<_> = roof.iter().map(coord).collect();
        (q(v.clone(), 0.02).unwrap(), q(v, 0.98).unwrap())
    };
    let (a, b) = bounds(|p| p.x);
    let (c, d) = bounds(|p| p.y);
    if (b - a).min(d - c) < 0.8 {
        return None;
    }
    Some((
        [(a, c), (b, c), (b, d), (a, d)]
            .map(|(u, v)| (at + along * u + along.perp() * v).to_array())
            .to_vec(),
        top,
    ))
}
