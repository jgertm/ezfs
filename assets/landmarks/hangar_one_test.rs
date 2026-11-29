//! Historic American Engineering Record CA-335, exterior plate and dimensions.
//! https://historicproperties.arc.nasa.gov/downloads/hangar1_haer_ca335.pdf
use landmark::{index::Index, mesh::Model};
use std::fs;

#[test]
fn airship_hangar_matches_the_engineering_record() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Hangar 1")
        .unwrap();
    // The catalogue point for HAER CA-335-A is inside the shell.
    // https://www.loc.gov/pictures/item/ca3437/
    let reference = geodesy::Geodetic::from_degrees(37.412941, -122.054093, 0.);
    let local = landmark::plan::Plan::at(reference);
    assert!(local.of(entry.centre()).truncate().length() < 15.);
    for level in &entry.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let roof = &model.sweeps[0].rings;
        let length = roof[0].anchor.distance(roof.last().unwrap().anchor) as f64;
        let width = f64::from(roof.iter().map(|r| r.half[0] * 2.).fold(0., f32::max));
        let rise = f64::from(roof.iter().map(|r| r.half[1]).fold(0., f32::max));
        eprintln!(
            "{} m LOD: {length:.2} by {width:.2}, rise {rise:.2} m",
            level.tolerance
        );
        // The map includes the door tracks. NASA reports 211 ft exterior
        // height above the plaza and HAER 198 ft to the ridgebeam.
        // https://www.nasa.gov/wp-content/uploads/2024/04/environmental-resources-document.pdf
        assert!((length - 1133. * 0.3048).abs() < 4.);
        assert!((width - 308. * 0.3048).abs() < 3.);
        assert!((rise - 211. * 0.3048).abs() < 1.);
        assert!(
            roof[0].half[0] < width as f32 / 3. && roof.last().unwrap().half[0] < width as f32 / 3.
        );
    }
}
