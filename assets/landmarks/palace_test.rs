//! The delivered Palace against the National Register nomination, section 7.
//! https://npgallery.nps.gov/GetAsset/51817f34-fdb5-4b0f-b8cd-f7561356cc1e
use landmark::{mesh::PlacedLevel, plan::Plan};
use std::fs;
use terrain::Surface as _;
#[test]
fn the_open_rotunda_and_its_lagoon() {
    let palace = delivered::landmark("Palace of Fine Arts");
    let survey: serde_json::Value = delivered::json("palace.survey.json");
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    let centre = survey["towers"][0]["base"].as_array().unwrap();
    let (x, y) = (centre[0].as_f64().unwrap(), centre[1].as_f64().unwrap());
    // HABS CA-1909 gives a catalog position for the monument.
    // https://www.loc.gov/pictures/item/ca0686/
    let habs = Plan::at(geodesy::Geodetic::from_degrees(37.802897, -122.448414, 0.0));
    let floor = survey["floor"].as_f64().unwrap();
    // The published dimensions are the floor-to-apex height and overall
    // rotunda diameter. The mapped shell seats inside the octagonal attic.
    let diameter = survey["pier_diameter"].as_f64().unwrap();
    assert!(
        (diameter - 160. * 0.3048).abs() < 2.,
        "pier circle {diameter} m"
    );
    for level in &palace.levels {
        let mesh = delivered::mesh(level);
        let pts: Vec<_> = delivered::points(&mesh, &plan).collect();
        let cap = pts.iter().max_by(|a, b| a.z.total_cmp(&b.z)).unwrap();
        assert!(
            (cap.z - floor - 162. * 0.3048).abs() < 1.5,
            "apex {} m",
            cap.z - floor
        );
        let offset = habs.of(plan.position(*cap)).truncate().length();
        assert!(offset < 5., "HABS to crown {offset} m");
        assert!((cap.x - x).hypot(cap.y - y) < 2., "apex outside rotunda");
        assert!(
            pts.iter()
                .all(|p| (p.x - x).hypot(p.y - y) > 10. || p.z > floor + 15.),
            "solid wall in open central court"
        );
    }
    let columns = delivered::landmark("Palace of Fine Arts columns");
    for level in &columns.levels {
        let group = PlacedLevel::decode(&fs::read(&level.path).unwrap()).unwrap();
        assert_eq!(
            group.placements.len(),
            80,
            "24 shafts at the rotunda and 14 groups of four along the colonnades"
        );
    }
    // Opposite sides of the mapped shore, in the regional terrain the page reads.
    let lake = (37.80337, -122.4480);
    let land = (37.80292, -122.4484);
    let id = terrain::TileId::containing(13, lake.0, lake.1);
    let b = id.ancestor(8);
    let tile = terrain::decode(
        &fs::read(format!(
            "assets/terrain/bay_area_8_{}_{}/13/{}/{}.ter",
            b.x, b.y, id.x, id.y
        ))
        .unwrap(),
    )
    .unwrap();
    assert!(tile.water(lake.0, lake.1) > 0.95 && tile.water(land.0, land.1) < 0.05);
}
