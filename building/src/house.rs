//! Conservative house rules run while surveying, before height settlement.
//! No style is inferred for unclassified imagery, building parts or a
//! mapped roof. Dimensions and a neighbourhood preference choose the
//! family; source IDs vary pitch without depending on input order.

use crate::{Kind, Roof, record::Footprint, shape::Plane};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Row,
    Cottage,
    Bungalow,
    Ranch,
    Courtyard,
    Hip,
}

pub fn family(f: &Footprint) -> Option<Family> {
    if f.kind != Kind::House
        || f.part
        || f.structure
        || f.roof_known
        || f.roof_height.is_some()
        || f.roof_levels.is_some()
    {
        return None;
    }
    let plane = Plane::new(f.rings[0][0]);
    let ring: Vec<_> = f.rings[0].iter().map(|&p| plane.to_plane(p)).collect();
    let (i, _) = (0..ring.len())
        .map(|i| {
            let p = ring[i];
            let q = ring[(i + 1) % ring.len()];
            (i, (q[0] - p[0]).hypot(q[1] - p[1]))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let a = ring[i];
    let b = ring[(i + 1) % ring.len()];
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    if length < 1.0 {
        return None;
    }
    let axis = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in &ring {
        let q = [
            p[0] * axis[0] + p[1] * axis[1],
            -p[0] * axis[1] + p[1] * axis[0],
        ];
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let mut sides = [hi[0] - lo[0], hi[1] - lo[1]];
    sides.sort_by(f64::total_cmp);
    let [short, long] = sides;
    if short < 3.0
        || long > 40.0
        || crate::shape::area(&[ring.clone()]) > 650.0
        || f.height.is_some_and(|h| h > 12.0)
        || f.levels.is_some_and(|l| l > 3.0)
    {
        return None;
    }
    if f.rings.len() > 1 {
        return Some(Family::Courtyard);
    }
    let local: Vec<_> = ring.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
    if crate::mesh::wings(&local).is_some() {
        return Some(Family::Ranch);
    }
    if ring.len() != 4 || crate::mesh::rectangle(&local).is_none() {
        return None;
    }
    if short < 9.0 && long / short > 1.8 {
        return Some(Family::Row);
    }
    if long / short < 1.3 {
        return Some(Family::Hip);
    }
    // A 250 m ECEF cell gives nearby compatible footprints a shared preference.
    let p = f.rings[0][0];
    let ecef = geodesy::to_ecef(geodesy::Geodetic::from_degrees(p[0], p[1], 0.0));
    let cell = noise::volume(ecef, 250.0).map(f64::floor);
    let preference = noise::value(noise::HOUSE_FORM.key(), noise::Point::new(cell));
    Some(if preference < 0.5 {
        Family::Bungalow
    } else {
        Family::Cottage
    })
}

pub fn roof(f: &Footprint) -> Roof {
    match family(f) {
        Some(Family::Row | Family::Courtyard) => Roof::Flat,
        Some(Family::Hip) => Roof::Hipped,
        Some(_) => Roof::Gabled,
        None => f.roof,
    }
}

pub fn pitch(f: &Footprint) -> f64 {
    let p = f.rings[0][0];
    let ecef = geodesy::to_ecef(geodesy::Geodetic::from_degrees(p[0], p[1], 0.0));
    let varied = noise::value(
        noise::HOUSE_FORM.key().epoch(f.source.code()),
        noise::Point::new(noise::volume(ecef, 1.0)),
    );
    match family(f) {
        Some(Family::Bungalow | Family::Ranch) => 0.25 + varied * 0.1,
        Some(Family::Cottage) => 0.5 + varied * 0.2,
        Some(Family::Hip) => 0.35 + varied * 0.15,
        _ => crate::rules::PITCH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    fn footprint(ring: &[[f64; 2]]) -> Footprint {
        let plane = Plane::new([37.75, -122.48]);
        Footprint {
            source: Source::Way(17),
            kind: Kind::House,
            roof: Roof::Flat,
            roof_known: false,
            rings: vec![ring.iter().map(|&p| plane.from_plane(p)).collect()],
            height: None,
            levels: None,
            roof_height: None,
            roof_levels: None,
            part: false,
            structure: false,
            style: Default::default(),
        }
    }
    #[test]
    fn complete_blocks_survive_tiles_and_keep_distant_meshes_simple() {
        use crate::{Basis, Building, lod, mesh, tile};
        let shapes = [
            vec![[0., 0.], [7., 0.], [7., 20.], [0., 20.]],
            vec![[0., 0.], [14., 0.], [14., 9.], [0., 9.]],
            vec![
                [0., 0.],
                [20., 0.],
                [20., 7.],
                [8., 7.],
                [8., 16.],
                [0., 16.],
            ],
        ];
        let origin = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.75, -122.48, 0.));
        for shape in shapes {
            let mut buildings = Vec::new();
            for n in 0..24 {
                let shifted: Vec<_> = shape
                    .iter()
                    .map(|p| [p[0] + (n % 12) as f64 * 25., p[1] + (n / 12) as f64 * 40.])
                    .collect();
                let mut f = footprint(&shifted);
                f.source = Source::Way(n);
                let r = roof(&f);
                buildings.push(Building {
                    source: f.source,
                    kind: f.kind,
                    roof: r,
                    rings: f.rings.clone(),
                    base: 0.,
                    height: 5.,
                    rise: if r == Roof::Flat { 0. } else { 2. },
                    basis: Basis::Rule,
                    commercial: false,
                    style: f.style,
                });
            }
            let refs: Vec<_> = buildings.iter().collect();
            for level in [lod::LEAF_LEVEL, lod::ROOFS] {
                let parts: Vec<_> = lod::individuals(level, &refs, origin)
                    .into_iter()
                    .map(|p| p.0)
                    .collect();
                let id = terrain::TileId::containing(level, 37.75, -122.48);
                let tile = tile::Tile {
                    id,
                    children: vec![],
                    origin,
                    tolerance: lod::tolerance(level) as f32,
                    window_scale: 1.,
                    inherited: vec![None; parts.len()],
                    look_from: vec![tile::LookFrom::Held(None); parts.len()],
                    parts,
                    far: vec![],
                };
                let read = tile::Tile::decode(&tile.encode(), id, None).unwrap();
                let triangles: usize = read
                    .parts
                    .iter()
                    .map(|p| mesh::mesh(p, origin).indices.len() / 3)
                    .sum();
                assert_eq!(read.parts.len(), 24);
                assert!(triangles < 24 * 180);
                eprintln!(
                    "house block {} corners, level {level}: {triangles} triangles",
                    shape.len()
                );
            }
            let items: Vec<_> = buildings.iter().map(lod::Item::of).collect();
            let merged = lod::blocks(&items, lod::tolerance(lod::BLOCKS));
            assert!(
                lod::parts(lod::BLOCKS, &merged, origin)
                    .iter()
                    .all(|p| p.roof == Roof::Flat && p.rise == 0.)
            );
        }
    }

    #[test]
    fn conservative_families_and_explicit_evidence() {
        let mut row = footprint(&[[0., 0.], [7., 0.], [7., 20.], [0., 20.]]);
        assert_eq!(family(&row), Some(Family::Row));
        assert_eq!(roof(&row), Roof::Flat);
        let mut hip = footprint(&[[0., 0.], [10., 0.], [10., 11.], [0., 11.]]);
        assert_eq!(roof(&hip), Roof::Hipped);
        hip.roof_known = true;
        assert_eq!(roof(&hip), Roof::Flat);
        row.kind = Kind::Other;
        assert_eq!(family(&row), None);
        row.kind = Kind::House;
        row.part = true;
        assert_eq!(family(&row), None);
        let ranch = footprint(&[
            [0., 0.],
            [20., 0.],
            [20., 7.],
            [8., 7.],
            [8., 16.],
            [0., 16.],
        ]);
        assert_eq!(family(&ranch), Some(Family::Ranch));
        assert_eq!(roof(&ranch), Roof::Gabled);
        assert!((0.25..=0.35).contains(&pitch(&ranch)));
        let bytes = crate::record::encode_footprints(&[ranch.clone()]);
        let read = crate::record::decode_footprints(&bytes).unwrap();
        assert!(!read[0].roof_known);
        assert_eq!(roof(&read[0]), roof(&ranch));
        assert_eq!(pitch(&read[0]), pitch(&ranch));
    }
}
