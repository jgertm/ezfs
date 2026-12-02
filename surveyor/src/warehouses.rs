//! Ground mapped warehouse outlines without changing terrain or road pavement.
//! Heights without a mapped tag and the facade sign are explicitly illustrative.
use clap::Parser;
use geodesy::{Geodetic, to_ecef};
use glam::DVec2;
use landmark_format::plan::Plan;
use landmark_ground::Ground;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    inventory: PathBuf,
    #[arg(long)]
    id: String,
    #[arg(long, num_args=1.., required=true)]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    out: PathBuf,
}
fn shell(
    ring: &[DVec2],
    bottom: f64,
    top: f64,
    wall: u8,
    cap: Option<u8>,
    limit: Option<f64>,
) -> Value {
    json!({"lower":[ring.iter().map(|p|[p.x,p.y,bottom]).collect::<Vec<_>>()],
           "upper":[ring.iter().map(|p|[p.x,p.y,top]).collect::<Vec<_>>()],
           "wall":wall,"cap":cap,"max_tolerance":limit,"outline_tolerance_limit":0.3})
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a = Args::parse();
    let source: Value = serde_json::from_slice(&fs::read(a.inventory)?)?;
    let w = source["warehouses"]
        .as_array()
        .ok_or("missing inventory")?
        .iter()
        .find(|w| w["id"].as_str() == Some(&a.id))
        .ok_or("warehouse id absent")?;
    let fp = &w["footprint"];
    let points: Vec<[f64; 2]> = serde_json::from_value(fp["outline"].clone())?;
    if points.len() < 4 || points.first() != points.last() {
        return Err("footprint must be closed".into());
    }
    // Use the footprint, not the locator pin, as the frame's centre.
    let count = (points.len() - 1) as f64;
    let lon = points[..points.len() - 1].iter().map(|p| p[0]).sum::<f64>() / count;
    let lat = points[..points.len() - 1].iter().map(|p| p[1]).sum::<f64>() / count;
    let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
    let ground = Ground::new(&a.terrain, 13)?;
    let mut base = f64::NEG_INFINITY;
    let mut bottom = f64::INFINITY;
    for p in &points {
        let h = ground
            .height(p[1], p[0])
            .ok_or("warehouse outside terrain")?;
        base = base.max(h);
        bottom = bottom.min(h);
    }
    // The complete mapped outline is retained, including loading/tire annexes.
    let mut ring: Vec<DVec2> = points[..points.len() - 1]
        .iter()
        .map(|p| {
            plan.of(to_ecef(Geodetic::from_degrees(p[1], p[0], 0.)))
                .truncate()
        })
        .collect();
    let area: f64 = ring
        .iter()
        .enumerate()
        .map(|(i, p)| p.perp_dot(ring[(i + 1) % ring.len()]))
        .sum();
    if area < 0. {
        ring.reverse();
    }
    let height = fp["height_m"].as_f64().ok_or("missing height")?;
    if !(4.0..30.0).contains(&height) {
        return Err("invalid warehouse height".into());
    }
    let top = base + height;
    // Pale warehouse skin; SF's mapped roof is a parking deck.
    let roof = if a.id == "144" { 0 } else { 43 };
    let mut shells = vec![shell(&ring, bottom - 4., top, 49, Some(roof), None)];
    let front: [f64; 2] = serde_json::from_value(w["front"].clone())?;
    let front = plan
        .of(to_ecef(Geodetic::from_degrees(front[1], front[0], 0.)))
        .truncate();
    // Pick a substantial facade near the entrance/parking. A short loading
    // notch must not accidentally receive the entire wordmark.
    let (p, q) = ring
        .iter()
        .enumerate()
        .filter_map(|(i, &p)| {
            let q = ring[(i + 1) % ring.len()];
            (p.distance(q) > 35.).then_some((p, q))
        })
        .min_by(|(p, q), (r, s)| {
            let distance = |p: DVec2, q: DVec2| {
                let d = q - p;
                front.distance_squared(
                    p + d * ((front - p).dot(d) / d.length_squared()).clamp(0., 1.),
                )
            };
            distance(*p, *q).total_cmp(&distance(*r, *s))
        })
        .ok_or("no substantial facade")?;
    let along = (q - p).normalize();
    let outward = DVec2::new(along.y, -along.x);
    let centre = (p + q) * 0.5 + outward * 0.08;
    let width = 28_f64.min(p.distance(q) * 0.5);
    let rect = |left: f64, right: f64, depth: f64| {
        vec![
            centre + along * left + outward * depth,
            centre + along * right + outward * depth,
            centre + along * right,
            centre + along * left,
        ]
    };
    // The recognizable wordmark: bold slanted red COSTCO, blue WHOLESALE
    // and three blue bars. Hand-built vector strokes, with no raster or font
    // download. All strokes share one feature's LOD cutoff.
    let logo_shell = |ring: &[DVec2], low, high, material| {
        let mut value = shell(ring, low, high, material, Some(material), Some(2.));
        value["preserve_small_faces"] = json!(true);
        value
    };
    shells.push(logo_shell(
        &rect(-width / 2. - 0.6, width / 2. + 1.2, 0.10),
        top - 5.5,
        top - 0.5,
        11,
    ));
    let glyph = |ch| -> [u8; 7] {
        match ch {
            'C' => [15, 24, 16, 16, 16, 24, 15],
            'O' => [14, 27, 17, 17, 17, 27, 14],
            'S' => [15, 24, 16, 14, 1, 3, 30],
            'T' => [31, 31, 4, 4, 4, 4, 4],
            'W' => [17, 17, 17, 21, 21, 31, 10],
            'H' => [17, 17, 17, 31, 17, 17, 17],
            'L' => [16, 16, 16, 16, 16, 16, 31],
            'E' => [31, 16, 16, 30, 16, 16, 31],
            'A' => [14, 17, 17, 31, 17, 17, 17],
            _ => unreachable!(),
        }
    };
    for (text, left, text_width, upper, row_height, material) in [
        ("COSTCO", -width / 2., width, top - 0.9, 0.43, 72),
        (
            "WHOLESALE",
            -width / 2. + width * 0.25,
            width * 0.75,
            top - 4.0,
            0.18,
            73,
        ),
    ] {
        let unit = text_width / (text.len() * 6 - 1) as f64;
        for (letter, ch) in text.chars().enumerate() {
            for (y, bits) in glyph(ch).into_iter().enumerate() {
                let mut x = 0;
                while x < 5 {
                    if bits & (1 << (4 - x)) == 0 {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    x += 1;
                    while x < 5 && bits & (1 << (4 - x)) != 0 {
                        x += 1;
                    }
                    let slant = (6 - y) as f64 * row_height * 0.28;
                    let l = left + (letter * 6 + start) as f64 * unit + slant;
                    let r = left + (letter * 6 + x) as f64 * unit + slant;
                    let mut outline = rect(l, r, 0.04);
                    for p in &mut outline {
                        *p += outward * 0.14;
                    }
                    let z = upper - y as f64 * row_height;
                    shells.push(logo_shell(&outline, z - row_height, z, material));
                }
            }
        }
    }
    for row in 0..3 {
        let z = top - 4.1 - row as f64 * 0.44;
        let mut outline = rect(-width / 2., -width / 2. + width * 0.21, 0.04);
        for p in &mut outline {
            *p += outward * 0.14;
        }
        shells.push(logo_shell(&outline, z - 0.22, z, 73));
    }
    let ways = fp["osm_way"].as_i64().into_iter().collect::<Vec<_>>();
    let result = json!({"name":format!("Costco {} #{}",w["name"].as_str().unwrap(),a.id),
        "attribution":[source["map_licence"],format!("Costco warehouse directory verified {}",source["checked"].as_str().unwrap())],
        "plan":plan,"roofs":[],"shells":shells,"osm_ways":ways,"osm_relations":[],
        "measurements":{"source":fp,"base_ellipsoid_m":base,"height_m":height,"front_source":w["front_source"]}});
    fs::write(a.out, serde_json::to_vec(&result)?)?;
    Ok(())
}
