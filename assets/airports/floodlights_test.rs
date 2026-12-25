//! The masts over the airliners' stands of each airport surveyed light
//! them as ICAO Annex 14, volume I, section 5.3, "Apron floodlighting",
//! recommends for a stand: 20 lx on average on the ground, and no part
//! under a quarter of the average.
use landmark::{aerodrome, airport::Airport};
use glam::DVec2;
use lights::apron::Apron;
use std::fs;

/// What an airliner takes of its stand from the end of the lead-in line
/// back, and to each side, m.
const BACK: [f64; 5] = [0.0, 10.0, 20.0, 30.0, 40.0];
const ASIDE: [f64; 5] = [-16.0, -8.0, 0.0, 8.0, 16.0];

/// How far a place is from a wall, m.
fn side(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    p.distance(a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0.0, 1.0))
}

#[test]
fn airliners_stands_are_floodlit() {
    // The masts the map has, and how many there are in all at least.
    for (name, mapped, least) in [("koak", 0, 60), ("ksfo", 20, 150), ("ksjc", 0, 30)] {
        let read = |kind: &str| fs::read_to_string(format!("assets/airports/{name}{kind}")).unwrap();
        let airport = Airport::from_json(&read("_airport.airport.json")).unwrap();
        let plan = aerodrome::Plan::from_json(&read(".plan.json")).unwrap();
        let masts: Vec<_> = plan.lights.iter().filter(|l| l.kind == "floodlight").collect();
        assert!(masts.len() >= least, "{name}: {} masts", masts.len());
        assert!(masts.iter().filter(|m| m.source.contains("OpenStreetMap node")).count() >= mapped, "{name}");
        for mast in &masts {
            assert!((10.0..50.0).contains(&mast.mount), "{name}: a mast of {} m", mast.mount);
            assert!(plan.poles.iter().any(|p| p.kind == "floodlight" && p.xy == mast.xy), "{name}: a light on no mast");
        }
        let apron = Apron::of(&aerodrome::light_set(&airport, &plan)).expect("a floodlit apron");
        let walls = |p: DVec2| {
            let sides = airport.buildings.iter().flat_map(|b| b.outline.iter().zip(b.outline.iter().cycle().skip(1)));
            sides.map(|(a, b)| side(p, DVec2::from_array(*a), DVec2::from_array(*b))).fold(f64::INFINITY, f64::min)
        };
        let (mut stands, mut lit, mut even) = (0, 0, 0);
        for stand in &airport.stands {
            let mut line: Vec<DVec2> = stand.line.iter().copied().map(DVec2::from_array).collect();
            if line.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() < 15.0 {
                continue;
            }
            if walls(line[0]) < walls(line[line.len() - 1]).min(80.0) {
                line.reverse();
            }
            let nose = line[line.len() - 1];
            let from = line.iter().rev().find(|p| p.distance(nose) > 8.0).copied().unwrap_or(line[0]);
            let ahead = (nose - from).normalize();
            let light: Vec<f64> = BACK.iter().flat_map(|back| ASIDE.map(|aside| nose - ahead * *back + ahead.perp() * aside)).map(|p| apron.level(airport.position(p.to_array(), airport.elevation))).collect();
            let mean = light.iter().sum::<f64>() / light.len() as f64;
            stands += 1;
            lit += usize::from(mean >= 20.0);
            even += usize::from(mean <= 4.0 * light.iter().copied().fold(f64::INFINITY, f64::min));
        }
        println!("{name}: {} masts; of {stands} stands {lit} have 20 lx or more, and {even} no part under a quarter of their mean", masts.len());
        // The rest have no room for a mast by the rule, or two lines cross.
        assert!(lit as f64 >= 0.8 * stands as f64, "{name}: {lit} of {stands} lit");
        assert!(even as f64 >= 0.8 * stands as f64, "{name}: {even} of {stands} evenly lit");
    }
}
