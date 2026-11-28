use geodesy::{Geodetic, to_ecef};
use glam::DVec3;
use landmark::osm::Extract;
pub fn footprint_centre(map: &Extract, id: i64) -> Result<DVec3, String> {
    let outline = map
        .way(id)
        .and_then(|w| map.line(w))
        .ok_or_else(|| format!("missing outline {id}"))?;
    if outline.len() < 4 || outline.first() != outline.last() {
        return Err(format!("invalid outline {id}"));
    }
    let vertices = &outline[..outline.len() - 1];
    Ok(vertices
        .iter()
        .map(|&(a, b)| to_ecef(Geodetic::from_degrees(a, b, 0.)))
        .sum::<DVec3>()
        / vertices.len() as f64)
}
