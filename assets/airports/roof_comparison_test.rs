//! NV5's San Francisco Baylands FOCUS on Accuracy report measured
//! 0.0345 m vertical RMSE for the ground LAS. Compare the actual model
//! heights, including the eave extrapolated from the interior cells.
use landmark::airport::Airport;

#[test]
fn masked_building_labels_recover_the_classified_roof() {
    for airport in ["kpao", "ksql"] {
        let read = |name: &str| {
            let path = format!("assets/airports/{airport}_{name}.airport.json");
            Airport::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
        };
        let reference = read("airport");
        let candidate = read("unclassified");
        assert_eq!(candidate.buildings.len(), reference.buildings.len());
        let mut accepted = 0;
        for (building, other) in reference.buildings.iter().zip(&candidate.buildings) {
            assert_eq!(building.way, other.way);
            assert!(other.unclassified_roof);
            if let Some(roof) = &other.roof {
                let known = building.roof.as_ref().expect("accepted without classified comparison");
                assert_eq!(roof.kind, known.kind, "{airport} way {}", building.way);
                for difference in [roof.top - known.top, roof.eave - known.eave] {
                    assert!(difference.abs() <= 0.0345, "{airport} way {} differs by {difference} m", building.way);
                }
                accepted += 1;
            }
        }
        assert!(accepted > 0, "{airport} has no comparable roofs");
    }
}
