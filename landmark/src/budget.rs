//! What one landmark may cost the page, checked when the list of
//! landmarks is built (`modeller index`): a landmark over its budget
//! fails the build with its name, the measure and the budget, whether or
//! not a gallery scene sees it.
//!
//! # The measures
//!
//! - `triangles`: of each level, its mesh's and its pavement's, finest
//!   first. A level of `TRIANGLES[k]` is held to the k-th budget; the
//!   levels past the last are held to the last.
//! - `draws`: the draws the landmark adds to a frame that has each of its
//!   parts at one level: one for its mesh, one for each chunk of its
//!   pavement (`paving::Paving::chunks`), and one for an airport's far
//!   field. A chunk whose squares are at several levels takes more.
//!   Its shadow casters are left out: how many cascades a landmark
//!   falls in depends on the view.
//! - `bytes`: of its largest level as the page holds it, the mesh and
//!   the pavement inflated.
//! - `lights`: how many lights it has.
//!
//! # The budgets
//!
//! `BUDGET` is set from the 14,185 landmarks of the Bay Area
//! (2026-12-11): each limit sits an eighth or more above the costliest
//! landmark that is no outlier, but for the draws, which Travis Air
//! Force Base reaches. An outlier is named in `EXCEPTIONS`
//! with a budget of its own and the reason. Add a landmark that does not
//! fit to it only with a reason; first make the landmark cheaper.

use crate::index::Entry;

/// What one landmark may cost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// Triangles of each level, finest first; the last for any coarser.
    pub triangles: &'static [u64],
    pub draws: u64,
    pub bytes: u64,
    pub lights: u64,
}

/// Every landmark's but the exceptions'.
pub const BUDGET: Budget = Budget {
    // The finest levels: 40,810 at Apple Park and 39,343 at the Colma
    // cemeteries, the most. The second: 39,343 at Colma, whose finest
    // and second levels are the same mesh. The third: 26,384 on the Bay
    // Bridge's western crossing. The fourth: 3,000 on the Dumbarton
    // Bridge.
    triangles: &[50_000, 45_000, 30_000, 6_000, 3_000],
    // 9 at Travis Air Force Base: the mesh, a
    // draw for each chunk of pavement, and the far field. One for most
    // landmarks.
    draws: 9,
    // 3.8 MB at San Carlos airport, 3.5 at Palo Alto's.
    bytes: 4 << 20,
    // 727 at Oakland airport, 521 at Travis, 400 on the Bay Bridge's
    // suspension span.
    lights: 1000,
};

/// A landmark with a budget of its own: `name` is the landmark's name,
/// or, ending in `*`, the start of the names of a set of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exception {
    pub name: &'static str,
    pub budget: Budget,
}

/// The outliers, each with today's cost and some room.
pub const EXCEPTIONS: &[Exception] = &[
    // San Francisco International: 6.4 km by 4 km of pavement at a
    // tolerance of 0.1 m, 528,800 triangles in its finest level and 34 MB
    // as the page holds it; ten draws; 1,443 lights,
    // 211 of them masts of floodlights over its stands.
    Exception {
        name: "SAN FRANCISCO INTL airport",
        budget: Budget { triangles: &[560_000, 370_000, 230_000, 68_000, 24_000], draws: 11, bytes: 37 << 20, lights: 1550 },
    },
    // Oakland: 3.9 km² of pavement on two fields at a tolerance of 0.1 m,
    // 386,800 triangles in its finest level and 25 MB as the page holds it.
    Exception {
        name: "OAKLAND SAN FRANCISCO BAY airport",
        budget: Budget { triangles: &[410_000, 300_000, 190_000, 62_000, 15_000], draws: 9, bytes: 27 << 20, lights: 1400 },
    },
    // San José International: 3.4 km by 1 km, two runways with taxiways on
    // both sides, 1.92 km² of pavement at a tolerance of 0.1 m: 188,422
    // triangles in its finest level, and 11.4 MB as the page holds it.
    Exception {
        name: "MINETA SAN JOSE INTL airport",
        budget: Budget { triangles: &[200_000, 130_000, 64_000, 20_000, 10_000], bytes: 12 << 20, ..BUDGET },
    },
    // San Carlos and Palo Alto airports: their pavement's paint is in
    // the gallery's runway scenes, at a tolerance of 0.1 m: 69,072 and
    // 61,600 triangles in their finest levels.
    Exception {
        name: "SAN CARLOS airport",
        budget: Budget { triangles: &[76_000, 45_000, 30_000, 6_000, 3_000], ..BUDGET },
    },
    Exception {
        name: "PALO ALTO airport",
        budget: Budget { triangles: &[68_000, 45_000, 30_000, 6_000, 3_000], ..BUDGET },
    },
    // The closed airfield at Alameda Point: 1.9 km² of pavement, whose
    // finest level is cut along the terrain's lattice of 10 m: 127,000
    // triangles in its finest level and 65,000 in its second, and 6.7 MB
    // as the page holds it.
    Exception {
        name: "Naval Air Station Alameda",
        budget: Budget { triangles: &[130_000, 66_000, 30_000, 9_500, 3_000], bytes: 8 << 20, ..BUDGET },
    },
    // The region's trees, cut into tiles of 1/128 degree (22,426 of
    // them, `TILES` in landmark/vegetation/main.rs): a tile, not a
    // landmark. Its generator caps a tile at 163,840 triangles in the
    // finest level and 81,920 in the second.
    Exception {
        name: "Bay Area trees *",
        budget: Budget { triangles: &[180_000, 90_000, 30_000, 6_000, 3_000], ..BUDGET },
    },
    // San Francisco's street trees: 15 bands of species, cut into 94
    // tiles of 1/128 degree. 39,000 triangles in the densest.
    Exception {
        name: "SF street trees *",
        budget: Budget { triangles: &[82_000, 45_000, 30_000, 6_000, 3_000], ..BUDGET },
    },
];

/// The budget of the landmark called `name`.
pub fn of(name: &str) -> (Budget, Option<&'static str>) {
    let matched = |exception: &&Exception| match exception.name.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => name == exception.name,
    };
    match EXCEPTIONS.iter().find(matched) {
        Some(exception) => (exception.budget, Some(exception.name)),
        None => (BUDGET, None),
    }
}

/// What a landmark costs, by the measures of `Budget`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    pub triangles: Vec<u64>,
    pub draws: u64,
    pub bytes: u64,
    pub lights: u64,
}

/// The cost of `entry`. `chunks` gives the number of chunks of the
/// pavement served at a path.
pub fn cost(entry: &Entry, chunks: impl Fn(&str) -> Result<u64, String>) -> Result<Cost, String> {
    let mut pavement_draws = 0;
    let mut far = false;
    for paved in entry.levels.iter().filter_map(|level| level.pavement.as_ref()) {
        pavement_draws = pavement_draws.max(chunks(&paved.path)?);
        far |= paved.far.is_some();
    }
    Ok(Cost {
        triangles: entry.levels.iter().map(|level| level.triangles + level.pavement.as_ref().map_or(0, |p| p.triangles)).collect(),
        draws: 1 + pavement_draws + u64::from(far),
        bytes: entry.levels.iter().map(|level| level.inflated + level.pavement.as_ref().map_or(0, |p| p.inflated)).max().unwrap_or(0),
        lights: entry.lights.as_ref().map_or(0, |lights| lights.count),
    })
}

/// What of `cost` is over `budget`, a line each: the landmark's name,
/// the measure, the cost and the budget.
pub fn over(name: &str, cost: &Cost, budget: &Budget) -> Vec<String> {
    let mut over = Vec::new();
    let mut held = |measure: String, value: u64, most: u64| {
        if value > most {
            over.push(format!("{name}: {measure} {value}, over its budget of {most}"));
        }
    };
    for (k, &triangles) in cost.triangles.iter().enumerate() {
        let most = budget.triangles[k.min(budget.triangles.len() - 1)];
        held(format!("triangles of level {k}"), triangles, most);
    }
    held("draws in view".into(), cost.draws, budget.draws);
    held("bytes of its largest level".into(), cost.bytes, budget.bytes);
    held("lights".into(), cost.lights, budget.lights);
    over
}

/// Holds every landmark to its budget. An error lists each landmark over
/// budget, and says where the budgets are.
pub fn check(entries: &[Entry], chunks: impl Fn(&str) -> Result<u64, String>) -> Result<(), String> {
    let mut over_budget = Vec::new();
    for entry in entries {
        let (budget, _) = of(&entry.name);
        over_budget.extend(over(&entry.name, &cost(entry, &chunks)?, &budget));
    }
    if over_budget.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} over budget (landmark/src/budget.rs):\n  {}\nMake the landmark cheaper, or give it an exception there with its reason.",
        if over_budget.len() == 1 { "a landmark is".to_string() } else { format!("{} measures of landmarks are", over_budget.len()) },
        over_budget.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Level, Paved};

    fn level(triangles: u64, inflated: u64) -> Level {
        Level { tolerance: 0.0, path: format!("a.{triangles}.lmk"), bytes: inflated / 2, inflated, digest: String::new(), triangles, pavement: None }
    }

    fn entry(name: &str, levels: Vec<Level>) -> Entry {
        Entry { name: name.into(), attribution: vec![], centre: [0.0; 3], half: [[0.0; 3]; 3], radius: 1.0, thickness: 1.0, tile: [0, 0, 0], levels, lights: None, copies: None }
    }

    fn none(_: &str) -> Result<u64, String> {
        Ok(0)
    }

    #[test]
    fn a_landmark_within_its_budget_passes() {
        assert_eq!(check(&[entry("a tower", vec![level(50_000, 1000), level(30_000, 500), level(100, 10)])], none), Ok(()));
    }

    #[test]
    fn each_measure_over_names_the_landmark_the_measure_and_the_budget() {
        let mut heavy = entry("a tower", vec![level(50_001, 5 << 20), level(10, 10), level(10, 10), level(10, 10), level(3_001, 10), level(3_002, 10)]);
        heavy.lights = Some(crate::index::Lights { path: String::new(), bytes: 0, digest: String::new(), count: 1001, centre: [0.0; 3], radius: 0.0, landmark: None });
        heavy.levels[0].pavement = Some(Paved { path: "a.pav".into(), bytes: 0, inflated: 0, digest: String::new(), triangles: 0, far: None });
        let error = check(&[heavy], |path| if path == "a.pav" { Ok(9) } else { Err(path.into()) }).unwrap_err();
        for line in [
            "a tower: triangles of level 0 50001, over its budget of 50000",
            "a tower: triangles of level 4 3001, over its budget of 3000",
            "a tower: triangles of level 5 3002, over its budget of 3000",
            "a tower: draws in view 10, over its budget of 9",
            "a tower: bytes of its largest level 5242880, over its budget of 4194304",
            "a tower: lights 1001, over its budget of 1000",
        ] {
            assert!(error.contains(line), "{line} in {error}");
        }
    }

    #[test]
    fn an_exception_is_by_name_or_by_the_start_of_names() {
        assert_eq!(of("SAN FRANCISCO INTL airport").1, Some("SAN FRANCISCO INTL airport"));
        assert_eq!(of("Bay Area trees 1184_-3892_0_0").1, Some("Bay Area trees *"));
        assert_eq!(of("SAN FRANCISCO INTL airport 2"), (BUDGET, None));
        assert_eq!(check(&[entry("Bay Area trees 1_2_0_0", vec![level(163_840, 10)])], none), Ok(()));
    }

    #[test]
    fn every_exception_is_above_the_ordinary_budget_somewhere() {
        for exception in EXCEPTIONS {
            let b = exception.budget;
            let more = b.draws > BUDGET.draws || b.bytes > BUDGET.bytes || b.lights > BUDGET.lights || b.triangles.iter().zip(BUDGET.triangles).any(|(a, b)| a > b);
            assert!(more, "{} needs no exception", exception.name);
        }
    }
}
