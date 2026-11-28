//! Check the delivered meshes against the operator's 2020 aerial property
//! map, the historic arena height, and the mapped federal place name.
use geodesy::Geodetic;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;

#[test]
fn the_three_halls_cover_the_surveyed_arena() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let arena = index
        .landmarks
        .iter()
        .find(|a| a.name == "Cow Palace")
        .unwrap();
    // US Board on Geographic Names, Cow Palace (GNIS 221708). This
    // point identifies the building and lies in its northern half.
    let site = Plan::at(Geodetic::from_degrees(37.707222, -122.419167, 0.));
    for level in &arena.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let mesh = model.mesh();
        let points: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| site.of(mesh.origin + v.position.as_dvec3()))
            .collect();
        let extremes = |values: Vec<f64>| {
            values
                .into_iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                    (lo.min(v), hi.max(v))
                })
        };
        let (low, high) = extremes(points.iter().map(|p| p.z).collect());
        // The Pontiac Press, 17 August 1956, reports 104 ft from the arena
        // floor to the roof. Ground outside is a proxy for the arena floor.
        assert!(
            (high - low - 104. * 0.3048).abs() < 2.,
            "roof rises {} m",
            high - low
        );
        let (west, east) = extremes(points.iter().map(|p| p.x).collect());
        let (south, north) = extremes(points.iter().map(|p| p.y).collect());
        assert!(west < 0. && east > 0. && south < 0. && north > 0.);
        // The operator's aerial map (2020), relative to its 660-foot
        // dimension (about 360 pixels at 1,800 pixels page height), measures
        // about 180 m across all three halls and
        // 125 m along the vault. Allow 5% for obliquity and roof overhangs.
        // https://www.cowpalace.com/wp-content/uploads/2024/05/Cow_Palace_Aerial_Map.pdf
        let ring = &model.sweeps[3];
        let length = (ring.rings[1].anchor - ring.rings[0].anchor).length();
        let width_range = extremes(
            mesh.vertices
                .iter()
                .map(|v| v.position.dot(ring.rings[0].right) as f64)
                .collect(),
        );
        // The venue gives the open side halls as 345 feet long. Each
        // end estimate trims one percent and the survey's horizontal
        // accuracy is 1 m at each end.
        // https://www.cowpalace.com/wp-content/uploads/2024/07/COPY_CP_Tech_Pack_2025_Rates.pdf
        for side in [&model.sweeps[0], &model.sweeps[6]] {
            let measured = side.rings[0].anchor.distance(side.rings[1].anchor);
            let published = 345. * 0.3048;
            assert!(
                (measured - published).abs() < 0.02 * published + 2.,
                "side hall {measured}"
            );
        }
        assert!((length - 125.).abs() < 6.25, "length {length}");
        assert!(
            (width_range.1 - width_range.0 - 180.).abs() < 9.,
            "width {:?}",
            width_range
        );
    }
}
