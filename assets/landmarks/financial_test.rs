//! The delivered district against the regional OSM extract. The architectural
//! heights are from the table and photographs at
//! https://en.wikipedia.org/wiki/List_of_tallest_buildings_in_San_Francisco
//! The two middle Embarcadero towers use their OSM height tags.
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{index::Index, mesh::Model, osm::Extract, plan::Plan};
use std::{fs, sync::OnceLock};

struct District {
    map: Extract,
    meshes: Vec<landmark::mesh::Mesh>,
}

fn check(way: i64, height: f64) {
    static DISTRICT: OnceLock<District> = OnceLock::new();
    let d = DISTRICT.get_or_init(|| {
        let map = Extract::from_json(
            &fs::read_to_string("assets/landmarks/financial_map.osm.json").unwrap(),
        )
        .unwrap();
        let index =
            Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap())
                .unwrap();
        let entry = index
            .landmarks
            .iter()
            .find(|e| e.name == "San Francisco Financial District")
            .unwrap();
        assert!(
            entry
                .levels
                .windows(2)
                .all(|w| w[0].triangles > w[1].triangles)
        );
        assert_eq!(
            index.shadow_levels.get(&entry.levels[0].path),
            Some(&(entry.levels.len() - 1))
        );
        let meshes = entry
            .levels
            .iter()
            .map(|l| {
                let model = Model::decode(&fs::read(&l.path).unwrap()).unwrap();
                assert!(
                    model.sweeps.iter().all(|s| s.reach > 0.),
                    "zero span makes a bay transparent at eye level"
                );
                model.mesh()
            })
            .collect();
        District { map, meshes }
    });
    let mut outline = d.map.line(d.map.way(way).unwrap()).unwrap();
    outline.pop();
    let (lat, lon) = outline[0];
    let frame = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
    let mut low = DVec2::splat(f64::INFINITY);
    let mut high = -low;
    for (lat, lon) in outline {
        let p = frame
            .of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
            .truncate();
        low = low.min(p);
        high = high.max(p);
    }
    for (i, m) in d.meshes.iter().enumerate() {
        let mut lo = glam::DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for v in &m.vertices {
            let p = frame.of(m.origin + v.position.as_dvec3());
            if p.truncate().cmpge(low - 4.).all() && p.truncate().cmple(high + 4.).all() {
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        // Adjacent parapets and the site slope can move the measured extremes.
        let size = hi - lo;
        assert!(
            (size.z - height).abs() < height * 0.06,
            "{way} level {i}: {} m vs {height}",
            size.z
        );
        let offset = ((lo + hi).truncate() - low - high) * 0.5;
        assert!(offset.length() < 10., "{way} level {i}: offset {offset}");
        let ratio = size.truncate() / (high - low);
        assert!(
            ratio.min_element() > 0.65 && ratio.max_element() < 1.25,
            "{way} level {i}: footprint ratio {ratio}"
        );
    }
}

macro_rules! towers {
    ($($test:ident: $id:literal, $height:literal;)*) => {$(#[test] fn $test(){check($id,$height);})*};
}

towers! {
    california_555: 288511106, 237.4;
    fremont_181: 445566153, 246.9;
    california_345: 588355355, 211.8;
    california_101: 1279505488, 183.;
    millennium: 72963089, 196.6;
    rincon_south: 944990390, 184.4;
    harrison: 944990391, 165.;
    salesforce_west: 288716396, 183.;
    embarcadero_one: 32612608, 173.4;
    embarcadero_two: 32612520, 130.;
    embarcadero_three: 32612538, 130.;
    embarcadero_four: 616812910, 173.7;
    montgomery_44: 32963370, 172.3;
    market_425: 32946526, 159.7;
    spear: 132238423, 172.;
    bush_333: 132125167, 150.9;
    sansome_one: 32963344, 168.;
    california_50: 32612484, 148.4;
    park_tower: 611390934, 184.5;
    avery: 945194177, 188.4;
    front_one: 148710877, 164.;
}
