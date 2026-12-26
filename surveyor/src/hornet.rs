//! USS Hornet (CVS-12) at Pier 3, as she lies in the survey: the flight
//! deck, its paint, the island, the mast, the radars and the aircraft on
//! deck from the returns, and the hull, which the pulses do not see, from
//! her published dimensions.
//!
//! The ship's frame: metres forward of the middle of the flight deck, to
//! port, and above the water.
use crate::{Sample, ribbons, stacked_roofs};
use glam::{DVec2, DVec3};
use landmark::{airport::{area, borders, inside, simplified}, mesh::material};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use stacked_roofs::Frame;

/// Finishes (render/shaders/materials.wgsl).
const HAZE_GREY: u8 = material::HAZE_GREY;
const FLIGHT_DECK: u8 = material::FLIGHT_DECK;
const BLACK: u8 = 107;
const AIRCRAFT: u8 = 53;

const FOOT: f64 = 0.3048;
/// Of the SCB-125 ships: the length on the water and the hull's beam.
/// National Historic Landmark nomination of USS Hornet, section 7
/// (https://npgallery.nps.gov/NRHP/GetAsset/NHLS/91002065_text), and
/// https://ibiblio.org/hyperwar/OnlineLibrary/photos/usnshtp/cv/scb125cl.htm.
const WATERLINE: f64 = 820. * FOOT;
const BEAM: f64 = 103. * FOOT;
/// The flight deck's plating and beams, and the gallery deck hung below it.
const DECK_EDGE: f64 = 1.2;
const GALLERY: f64 = 5.5;

fn median(mut v: Vec<f64>) -> Result<f64, String> {
    if v.is_empty() { return Err("no returns to measure".into()); }
    let n = v.len() / 2;
    Ok(*v.select_nth_unstable_by(n, f64::total_cmp).1)
}

/// Half the hull's breadth as a share of its beam, `x` of the way from the
/// stern to the stem. `fullness` 0 is the waterline and 1 the hull under
/// the flight deck: a fine entrance below, an enclosed bow above.
fn breadth(x: f64, fullness: f64) -> f64 {
    let bow = ((1. - x) / (0.36 - 0.16 * fullness)).min(1.);
    let stern = (x / 0.24).min(1.);
    let entrance = 0.62 * fullness + (1. - 0.62 * fullness) * (1. - (1. - bow).powi(2));
    let transom = 0.55 + 0.25 * fullness;
    entrance * (transom + (1. - transom) * (1. - (1. - stern).powi(2)))
}

struct Ship {
    frame: Frame,
    water: f64,
    shells: Vec<Value>,
}
impl Ship {
    fn at(&self, p: DVec3) -> [f64; 3] {
        self.frame.at(p.truncate()).extend(p.z + self.water).to_array()
    }
    fn ring(&self, ring: &[DVec3]) -> Vec<[f64; 3]> {
        ring.iter().map(|p| self.at(*p)).collect()
    }
    fn band(&mut self, lower: &[DVec3], upper: &[DVec3], wall: u8, cap: Option<u8>, least: Option<f64>) {
        self.shells.push(json!({"lower": [self.ring(lower)], "upper": [self.ring(upper)], "wall": wall, "cap": cap, "outline_tolerance_limit": 0.5, "max_tolerance": least}));
    }
    /// A square bar from one point to another.
    fn bar(&mut self, a: DVec3, b: DVec3, size: [f64; 2], material: u8, least: f64) {
        let along = (b - a).normalize();
        let side = if along.z.abs() > 0.9 { DVec3::X } else { DVec3::Z }.cross(along).normalize();
        let up = along.cross(side);
        let end = |p: DVec3, k: f64| [-side - up, side - up, side + up, up - side].map(|d| p + d * k / 2.).to_vec();
        self.shells.push(json!({"lower": [self.ring(&end(a, size[0]))], "upper": [self.ring(&end(b, size[1]))], "wall": material, "cap": null, "max_tolerance": least, "preserve_small_faces": true, "outline_tolerance_limit": 0.}));
    }
}

/// The way a cloud goes, seen from above, its middle and its reach along that.
fn line(points: &[DVec3]) -> (DVec3, DVec2, f64) {
    let mean = points.iter().sum::<DVec3>() / points.len() as f64;
    let (mut xx, mut xy, mut yy) = (0., 0., 0.);
    for p in points {
        let d = *p - mean;
        xx += d.x * d.x;
        xy += d.x * d.y;
        yy += d.y * d.y;
    }
    let along = DVec2::from_angle(0.5 * (2. * xy).atan2(xx - yy));
    let mut reach: Vec<f64> = points.iter().map(|p| (*p - mean).truncate().dot(along).abs()).collect();
    let n = (reach.len() - 1) * 97 / 100;
    (mean, along, *reach.select_nth_unstable_by(n, f64::total_cmp).1)
}

/// A line of paint on the flight deck.
#[derive(serde::Deserialize)]
pub struct Line {
    finish: u8,
    width: f64,
    line: Vec<DVec2>,
}

pub fn measure(samples: &[Sample], frame: Frame, paint: &[Line]) -> Result<(Vec<Value>, Value), String> {
    // The water beside her.
    let water = median(samples.iter().filter(|s| s.class == 9).map(|s| s.at.z).collect())?;
    let points: Vec<DVec3> = samples.iter().filter(|s| s.class != 9).map(|s| frame.of(s.at.truncate()).extend(s.at.z - water)).collect();
    let mut ship = Ship { frame, water, shells: Vec::new() };

    // The deck's sheer: a line through the middle of each tenth of it.
    let sheer: Vec<(f64, f64)> = (-12..13).filter_map(|n| {
        let s = n as f64 * 10.;
        median(points.iter().filter(|p| (p.x - s).abs() < 5. && (-6.0..0.).contains(&p.y) && (15.0..19.5).contains(&p.z)).map(|p| p.z).collect()).ok().map(|z| (s, z))
    }).collect();
    let deck = |s: f64| {
        let n = sheer.partition_point(|v| v.0 < s).clamp(1, sheer.len() - 1);
        let (a, b) = (sheer[n - 1], sheer[n]);
        a.1 + (b.1 - a.1) * ((s - a.0) / (b.0 - a.0)).clamp(0., 1.)
    };

    // Its outline: the cells with returns at its height, and those
    // under the island and the aircraft.
    let cell = 0.5;
    let (lo, columns, rows) = (DVec2::new(-150., -40.), 600usize, 160usize);
    let mut mask = vec![false; columns * rows];
    for p in &points {
        let q = ((p.truncate() - lo) / cell).floor();
        if q.x >= 0. && q.y >= 0. && q.x < columns as f64 && q.y < rows as f64 && (-0.7..if p.y > -19.5 { 7. } else { 0.7 }).contains(&(p.z - deck(p.x))) {
            mask[q.y as usize * columns + q.x as usize] = true;
        }
    }
    let spread = |mask: &[bool], to: bool, k: i64| -> Vec<bool> {
        (0..mask.len()).map(|n| {
            let (c, r) = ((n % columns) as i64, (n / columns) as i64);
            (-k..=k).any(|dr| (-k..=k).any(|dc| {
                let (c, r) = (c + dc, r + dr);
                c >= 0 && r >= 0 && c < columns as i64 && r < rows as i64 && mask[r as usize * columns + c as usize] == to
            })) == to
        }).collect()
    };
    let mask = spread(&spread(&mask, true, 2), false, 2);
    // Worn back and grown again, so that the brows and the pier's cranes
    // that touch her at the deck's height are not part of it.
    let mask = spread(&spread(&mask, false, 6), true, 6);
    let outline = borders(columns, rows, |c, r| c >= 0 && r >= 0 && c < columns as i64 && r < rows as i64 && mask[r as usize * columns + c as usize])
        .into_iter()
        .map(|ring| {
            let corner = |(c, r): (i64, i64)| lo + DVec2::new(c as f64, r as f64) * cell;
            let points: Vec<DVec2> = (0..ring.len()).map(|n| (corner(ring[n]) + corner(ring[(n + 1) % ring.len()])) / 2.).collect();
            simplified(&points, 0.6)
        })
        .max_by(|a, b| {
            let size = |r: &Vec<DVec2>| area(&r.iter().map(|p| p.to_array()).collect::<Vec<_>>());
            size(a).total_cmp(&size(b))
        })
        .ok_or("no flight deck")?;
    let (aft, fore) = crate::lidar::range(outline.iter().map(|p| p.x));
    // The forward deck lies evenly over the hull.
    let forward: Vec<f64> = points.iter().filter(|p| (90.0..120.).contains(&p.x) && (p.z - deck(p.x)).abs() < 0.4).map(|p| p.y).collect();
    let end = |q: f64| { let mut v = forward.clone(); let n = ((v.len() - 1) as f64 * q) as usize; *v.select_nth_unstable_by(n, f64::total_cmp).1 };
    let (starboard, port) = (end(0.01), end(0.99));
    let centre = (starboard + port) / 2.;

    // The hull. Her stem rakes aft from the deck's round-down and her
    // counter forward from its after end.
    let overhang = (fore - aft) - WATERLINE;
    let (stern, stem) = (aft + 0.38 * overhang, fore - 0.62 * overhang);
    let section = |z: f64, share: f64| -> Vec<DVec3> {
        let (a, b) = (stern - 0.30 * overhang * share, stem + 0.55 * overhang * share.powf(1.4));
        const N: usize = 26;
        // Closer together at the ends, where she is round.
        let half: Vec<(f64, f64)> = (0..=N).map(|n| {
            let x = (1. - (std::f64::consts::PI * n as f64 / N as f64).cos()) / 2.;
            (a + (b - a) * x, breadth(x, share) * BEAM / 2.)
        }).collect();
        half.iter().map(|&(s, h)| DVec3::new(s, centre - h.max(0.25), z)).chain(half.iter().rev().map(|&(s, h)| DVec3::new(s, centre + h.max(0.25), z))).collect()
    };
    let under = deck(0.) - GALLERY;
    let levels = [(-4., 0.), (0.7, 0.), (0.45 * under, 0.30), (0.75 * under, 0.68), (under, 0.92), (deck(0.) - DECK_EDGE, 1.)];
    for (k, pair) in levels.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]].map(|(z, share)| section(z, share));
        ship.band(&a, &b, if k == 0 { BLACK } else { HAZE_GREY }, None, None);
    }

    // The deck, and below it the gallery that narrows to the hull.
    let mut edge: Vec<DVec2> = Vec::new();
    for (n, &a) in outline.iter().enumerate() {
        let b = outline[(n + 1) % outline.len()];
        let k = (a.distance(b) / 12.).ceil().max(1.) as usize;
        edge.extend((0..k).map(|i| a.lerp(b, i as f64 / k as f64)));
    }
    let hull = |p: DVec2, z: f64| {
        let ring = section(z, 0.92);
        let (a, b) = (ring[0].x, ring[26].x);
        let s = p.x.clamp(a, b);
        let half = breadth((s - a) / (b - a), 0.92) * BEAM / 2.;
        DVec3::new(s, centre + (p.y - centre).clamp(-half, half), z)
    };
    let ring = |down: f64| edge.iter().map(|p| p.extend(deck(p.x) - down)).collect::<Vec<_>>();
    let foot: Vec<_> = edge.iter().map(|&p| hull(p, under)).collect();
    ship.band(&foot, &ring(DECK_EDGE + 1.3), HAZE_GREY, None, None);
    ship.band(&ring(DECK_EDGE + 1.3), &ring(0.), HAZE_GREY, Some(FLIGHT_DECK), None);
    // Without the deck's edge there is a gap between the hull and the deck.
    if let Some(edge) = ship.shells.last_mut() {
        edge["preserve_small_faces"] = true.into();
    }

    // The island, without what stands on its masts.
    let on = |p: &DVec3| p.z - deck(p.x);
    let above: Vec<DVec3> = points.iter().copied().filter(|p| inside(&outline.iter().map(|p| p.to_array()).collect::<Vec<_>>(), p.truncate()) || (p.y < 0. && p.y > -32.)).collect();
    let dome = DVec2::new(-4.5, -16.);
    let is_island = |p: &DVec3| (-9.0..38.).contains(&p.x) && (-23.0..-8.).contains(&p.y);
    let island: Vec<DVec3> = above.iter().copied().filter(|p| is_island(p) && on(p) > 2.2 && on(p) < 21. && p.truncate().distance(dome) > 4.2).collect();
    let own = Frame { origin: DVec2::ZERO, along: DVec2::X };
    let base = deck(14.);
    let parts = stacked_roofs::measure(&island, base, &stacked_roofs::Scale { cell: 0.4, step: 0.5, least: 4., core: 0., tolerance: 0.5 });
    if parts.is_empty() { return Err("no island".into()); }
    let whole = Frame { origin: frame.origin, along: frame.along };
    let mut highest = 0f64;
    for part in &parts {
        highest = highest.max(part.top);
        let mut raised = part.shell(&whole, HAZE_GREY, HAZE_GREY);
        for key in ["lower", "upper"] {
            for ring in raised[key].as_array_mut().unwrap() {
                for p in ring.as_array_mut().unwrap() { p[2] = json!(p[2].as_f64().unwrap() + water); }
            }
        }
        ship.shells.push(raised);
    }
    // The bridges' windows: a course below the roof of each bridge deck.
    for mut pane in ribbons(&parts, &own, |bottom, t, _| if t.area > 12. && t.top > base + 10. && t.top < base + 17. && t.top - bottom > 2. { vec![[t.top - 1.7, t.top - 0.6]] } else { vec![] }, 2.5, [1.1, 1.1]) {
        for key in ["lower", "upper"] {
            for p in pane[key][0].as_array_mut().unwrap() {
                let q = DVec3::new(p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap());
                *p = json!(ship.at(q));
            }
        }
        ship.shells.push(pane);
    }

    // The radome of the carrier-controlled approach radar, aft of it.
    let cap: Vec<DVec3> = above.iter().copied().filter(|p| p.truncate().distance(dome) < 4.2 && on(p) > 8.).collect();
    let crown = cap.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
    let circle = |r: f64, z: f64| (0..16).map(|n| (dome + DVec2::from_angle(n as f64 * std::f64::consts::TAU / 16.) * r).extend(z)).collect::<Vec<_>>();
    let radius = 3.5;
    ship.band(&circle(1.2, crown - 8.5), &circle(radius, crown - 6.3), HAZE_GREY, None, None);
    let mut course = [(radius, crown - 6.3)].into_iter().chain((0..5).map(|n| {
        let a = n as f64 * std::f64::consts::FRAC_PI_2 / 5.;
        (radius * a.cos(), crown - radius + radius * a.sin())
    })).chain([(0.05, crown)]);
    let mut last = course.next().unwrap();
    for next in course {
        ship.band(&circle(last.0, last.1), &circle(next.0, next.1), HAZE_GREY, None, None);
        last = next;
    }

    // The mast, its yards and the aerials: the returns over the island by
    // height.
    let aloft: Vec<DVec3> = above.iter().copied().filter(|p| is_island(p) || ((-9.0..38.).contains(&p.x) && p.y > -32. && p.y < 2.)).filter(|p| p.z > highest).collect();
    let peak = aloft.iter().map(|p| p.z).fold(0., f64::max);
    let foot = {
        let high: Vec<DVec3> = aloft.iter().copied().filter(|p| p.z > peak - 3.).collect();
        (high.iter().sum::<DVec3>() / high.len() as f64).truncate()
    };
    ship.bar(foot.extend(highest - 6.), foot.extend(peak), [1.5, 0.5], BLACK, 3.);
    let mut yards = Vec::new();
    // Half-metre layers that reach far from the mast, the longest first.
    let mut layers: BTreeMap<i64, Vec<DVec3>> = BTreeMap::new();
    for p in aloft.iter().filter(|p| p.truncate().distance(foot) < 14. && p.z > highest + 7.) { layers.entry((p.z / 1.2).floor() as i64).or_default().push(*p); }
    let mut spans: Vec<(f64, DVec3, DVec2)> = layers.values().filter(|l| l.len() > 12).map(|l| { let (m, a, r) = line(l); (r, m, a) }).filter(|v| v.0 > 3.).collect();
    spans.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (reach, middle, along) in spans {
        if yards.iter().any(|(_, m, _): &(f64, DVec3, DVec2)| (m.z - middle.z).abs() < 2.6) { continue; }
        let (a, b) = ((foot - along * reach).extend(middle.z), (foot + along * reach).extend(middle.z));
        ship.bar(a, b, [0.45; 2], BLACK, 2.);
        yards.push((reach, middle, along));
    }

    // The air search radar's lattice, abaft the mast, and the height
    // finder's dish, forward of it. Where each is, the survey says.
    let near = |s: std::ops::Range<f64>, z: std::ops::Range<f64>| aloft.iter().copied().filter(|p| s.contains(&p.x) && z.contains(&(p.z - base)) && p.truncate().distance(foot) > 2.).collect::<Vec<_>>();
    let lattice = near(8.0..17., 24.0..29.);
    let mut radars = Vec::new();
    if lattice.len() > 30 {
        let (middle, along, reach) = line(&lattice);
        let (low, high) = crate::lidar::range(lattice.iter().map(|p| p.z));
        for n in 0..4 {
            let z = low + (high - low) * n as f64 / 3.;
            ship.bar((middle.truncate() - along * reach).extend(z), (middle.truncate() + along * reach).extend(z), [0.22; 2], BLACK, 1.);
        }
        for n in 0..=10 {
            let p = middle.truncate() + along * reach * (n as f64 / 5. - 1.);
            ship.bar(p.extend(low), p.extend(high), [0.16; 2], BLACK, 1.);
        }
        ship.bar(middle.truncate().extend(highest - 2.), middle.truncate().extend(low), [0.9, 0.7], BLACK, 2.);
        radars.push(json!({"name": "air search", "middle": middle.to_array(), "half_length": reach, "height": high - low}));
    }
    let dish = near(18.0..25., 20.0..27.);
    if dish.len() > 20 {
        let (middle, _, _) = line(&dish);
        // AN/SPS-30: a reflector 12 ft across. It looks forward.
        let r = 6. * FOOT;
        let plate = |r: f64, x: f64| (0..12).map(|n| { let a = n as f64 * std::f64::consts::TAU / 12.; middle + DVec3::new(x, r * a.cos(), r * a.sin()) }).collect::<Vec<_>>();
        for (a, b) in [(plate(r, 0.6), plate(0.05, 0.)), (plate(0.05, -0.15), plate(r, 0.6))] { 
            ship.shells.push(json!({"lower": [ship.ring(&a)], "upper": [ship.ring(&b)], "wall": BLACK, "cap": null, "max_tolerance": 2., "preserve_small_faces": true, "outline_tolerance_limit": 0.}));
        }
        ship.bar(middle, middle + DVec3::X * 3.5, [0.5, 0.4], BLACK, 1.);
        ship.bar(middle.truncate().extend(highest - 3.), middle, [1.2, 0.8], BLACK, 2.);
        radars.push(json!({"name": "height finder", "middle": middle.to_array()}));
    }

    // The aircraft on deck: groups of returns that stand on it, each in
    // the outline the survey sees.
    let ring: Vec<[f64; 2]> = outline.iter().map(|p| p.to_array()).collect();
    let parked: Vec<DVec3> = above.iter().copied().filter(|p| on(p) > 0.9 && on(p) < 7. && !(is_island(p)) && p.y > centre - 14.5 && inside(&ring, p.truncate())).collect();
    let mut bins: BTreeMap<(i64, i64), Vec<DVec3>> = BTreeMap::new();
    for p in &parked { bins.entry(((p.x / 1.).floor() as i64, (p.y / 1.).floor() as i64)).or_default().push(*p); }
    let mut aircraft = Vec::new();
    while let Some(start) = bins.keys().next().copied() {
        let mut queue = vec![start];
        let mut group = bins.remove(&start).unwrap();
        while let Some((x, y)) = queue.pop() {
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let k = (x + dx, y + dy);
                if let Some(more) = bins.remove(&k) { group.extend(more); queue.push(k); }
            }
        }
        let (middle, along, reach) = line(&group);
        if group.len() < 250 || !(4.0..14.).contains(&reach) { continue; }
        let level = deck(middle.x);
        let own = Frame { origin: middle.truncate(), along };
        let local: Vec<DVec3> = group.iter().map(|p| own.of(p.truncate()).extend(p.z)).collect();
        let parts = stacked_roofs::measure(&local, level + 0.9, &stacked_roofs::Scale { cell: 0.4, step: 0.4, least: 1.5, core: 0., tolerance: 0.35 });
        for part in &parts {
            let rings = |z: f64| part.rings.iter().map(|r| r.iter().map(|q| ship.at(own.at(*q).extend(z))).collect::<Vec<_>>()).collect::<Vec<_>>();
            let (low, high) = (rings(part.bottom), rings(part.top));
            ship.shells.push(json!({"lower": low, "upper": high, "wall": AIRCRAFT, "cap": AIRCRAFT, "max_tolerance": 3., "outline_tolerance_limit": 0.4}));
        }
        aircraft.push(json!({"middle": middle.to_array(), "half_length": reach, "returns": group.len()}));
    }

    // The deck's paint.
    for line in paint {
        for pair in line.line.windows(2) {
            let along = (pair[1] - pair[0]).normalize();
            let side = along.perp() * line.width / 2.;
            // A joint is as full as the line is wide.
            let more = along * if line.line.len() > 2 { line.width / 3. } else { 0. };
            let (a, b) = (pair[0] - more, pair[1] + more);
            // In lengths that follow the deck's sheer.
            let steps = (a.distance(b) / 20.).ceil() as usize;
            for n in 0..steps {
                let (p, q) = (a.lerp(b, n as f64 / steps as f64), a.lerp(b, (n + 1) as f64 / steps as f64));
                let corners = [p - side, q - side, q + side, p + side];
                // The survey's deck ends short of the line where a sponson does.
                if !corners.iter().all(|p| inside(&ring, *p)) { continue; }
                let ring: Vec<DVec3> = corners.iter().map(|p| p.extend(deck(p.x) + 0.05)).collect();
                ship.shells.push(json!({"lower": [ship.ring(&ring)], "upper": [ship.ring(&ring)], "wall": line.finish, "cap": line.finish, "max_tolerance": if line.width > 0.8 { 1. } else { 0.3 }, "outline_tolerance_limit": 0.}));
            }
        }
    }
    let measured = json!({
        "water_ellipsoid_m": water, "deck_above_water_m": sheer, "length_m": fore - aft,
        "outline": ring, "forward_deck_m": [starboard, port], "mast_top_m": peak, "island_parts": parts.len(),
        "yards": yards.iter().map(|(r, m, a)| json!([r, m.z, a.to_array()])).collect::<Vec<_>>(),
        "radars": radars, "radome_top_m": crown, "aircraft": aircraft,
    });
    Ok((ship.shells, measured))
}
