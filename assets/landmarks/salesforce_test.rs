//! The survey and every mesh the page receives against FAA DOF 06-038966
//! and Pelli Clarke & Partners' published 1,070 ft architectural height.
//! https://pcparch.com/work/salesforce-tower
use geodesy::Geodetic;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;

#[test]
fn the_tapered_tower_reaches_the_faa_obstacle_height() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let tower = index
        .landmarks
        .iter()
        .find(|l| l.name == "Salesforce Tower")
        .unwrap();
    let site = Plan::at(Geodetic::from_degrees(
        37. + 47. / 60. + 23.22 / 3600.,
        -(122. + 23. / 60. + 50.61 / 3600.),
        0.,
    ));
    // FAA horizontal code 5, 500 ft. The obstacle represents this building
    // at a point west of the surveyed footprint centre.
    assert!(site.of(tower.centre.into()).truncate().length() < 500. * 0.3048);
    assert!(
        tower
            .levels
            .windows(2)
            .all(|w| w[0].triangles > w[1].triangles && w[0].bytes > w[1].bytes)
    );
    for level in &tower.levels {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        let positions: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| site.of(mesh.origin + v.position.as_dvec3()))
            .collect();
        let lo = positions.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let hi = positions
            .iter()
            .map(|p| p.z)
            .fold(f64::NEG_INFINITY, f64::max);
        // The architect gives 326 metres to the nearest metre. The
        // terrain slopes across the building, affecting street elevation.
        assert!(
            (hi - lo - 1070. * 0.3048).abs() < 1.,
            "tower height {}",
            hi - lo
        );
        // The occupied curtain has continuous floor coordinates even in the
        // coarsest loft. The duplicated meridian closes on a whole bay.
        let glass: Vec<_> = mesh.vertices.iter().filter(|v|
            v.material == landmark::mesh::material::CURTAIN_WALL).collect();
        let floors = glass.iter().map(|v| v.texture[0]).fold(0f32, f32::max);
        assert!((floors * (14.75 * 0.3048) - (hi - lo - 150. * 0.3048) as f32).abs() < 0.02);
        let bays = glass.iter().map(|v| v.texture[1]).fold(0f32, f32::max);
        assert!(bays > 4. && bays.fract() == 0.);
        // The artist gives the lit crown as 150 ft. Verify the actual
        // emissive material extent after each level is encoded and read.
        let lowest_lit = mesh.vertices.iter().zip(&positions)
            .filter(|(vertex, _)| vertex.material == landmark::mesh::material::GLAZING)
            .map(|(_, position)| position.z).fold(f64::INFINITY, f64::min);
        assert!((hi - lowest_lit - 150. * 0.3048).abs() < 0.01);
        let width = |low, high| {
            let xs: Vec<_> = positions
                .iter()
                .filter(|p| p.z >= low && p.z <= high)
                .map(|p| p.x)
                .collect();
            xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - xs.iter().copied().fold(f64::INFINITY, f64::min)
        };
        assert!(width(hi - 1., hi) < width(lo, lo + 1.));
    }
}
