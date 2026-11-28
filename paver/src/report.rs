//! What a build of the roads made: `<name>.report.json`, for the README
//! and the tests. A count, not something the page reads.

use std::collections::BTreeMap;

use road::{Jurisdiction, RoadTile};
use serde::Serialize;

use crate::osm::{Counts, Way, length};

#[derive(Serialize)]
pub struct Report {
    pub attribution: &'static str,
    /// When the OpenStreetMap file was cut, s since 1970.
    pub snapshot: i64,
    pub jurisdiction: &'static str,
    /// Ways drawn, by class.
    pub classes: BTreeMap<&'static str, ClassCount>,
    /// Ways of a drawn class left out, by why.
    pub omitted: BTreeMap<String, Omission>,
    /// Pieces of ways mapped as a landmark bridge that are drawn on
    /// the ground beyond its deck.
    pub landmark_ways: usize,
    /// Pieces of the map's other bridge ways drawn on the ground: off
    /// the decks made of them, or whole where no deck was; and how many
    /// decks were made.
    pub bridge_ways: usize,
    pub decks: usize,
    /// Tiles, by level.
    pub levels: BTreeMap<u8, LevelCount>,
    /// The light of the land: `land`.
    pub light: crate::land::Totals,
}

/// How much of a class there is, and how much of it has each number
/// from the data rather than from a rule.
#[derive(Default, Serialize)]
pub struct ClassCount {
    pub ways: u64,
    pub km: f64,
    pub width_tagged: u64,
    pub lanes_tagged: u64,
    pub surface_tagged: u64,
}

#[derive(Default, Serialize)]
pub struct Omission {
    pub ways: u64,
    pub km: f64,
}

#[derive(Default, Serialize)]
pub struct LevelCount {
    pub tiles: u64,
    /// Tiles with no line: there because a tile below them has one.
    pub empty: u64,
    pub lines: u64,
    pub points: u64,
    /// Areas of pavement and marks of paint: an airport's.
    pub areas: u64,
    pub marks: u64,
    /// File sizes, bytes.
    pub bytes: u64,
    pub largest: u64,
    /// The largest table for the shader that a tile carries, bytes.
    pub largest_table: u64,
    pub median: u64,
    pub ninety_fifth: u64,
}

impl Report {
    pub fn new(jurisdiction: Jurisdiction, snapshot: i64, counts: Counts, ways: &[Way], tiles: &[&RoadTile], files: &[Vec<u8>], tables: &[usize], light: crate::land::Totals) -> Report {
        let mut classes: BTreeMap<&'static str, ClassCount> = BTreeMap::new();
        for way in ways {
            let count = classes.entry(way.described.class.name()).or_default();
            count.ways += 1;
            count.km += length(&way.points) / 1000.0;
            count.width_tagged += way.described.basis.width as u64;
            count.lanes_tagged += way.described.basis.lanes as u64;
            count.surface_tagged += way.described.basis.surface as u64;
        }
        let mut levels: BTreeMap<u8, LevelCount> = BTreeMap::new();
        let mut sizes: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        for ((tile, file), &table) in tiles.iter().zip(files).zip(tables) {
            let count = levels.entry(tile.id.level).or_default();
            count.largest_table = count.largest_table.max(table as u64);
            count.tiles += 1;
            count.empty += (tile.lines.is_empty() && tile.areas.is_empty() && tile.marks.is_empty()) as u64;
            count.areas += tile.areas.len() as u64;
            count.marks += tile.marks.len() as u64;
            count.lines += tile.lines.len() as u64;
            count.points += tile.lines.iter().map(|line| line.points.len() as u64).sum::<u64>();
            count.bytes += file.len() as u64;
            sizes.entry(tile.id.level).or_default().push(file.len() as u64);
        }
        for (level, mut sizes) in sizes {
            sizes.sort_unstable();
            let count = levels.get_mut(&level).expect("counted above");
            count.largest = sizes[sizes.len() - 1];
            count.median = sizes[sizes.len() / 2];
            count.ninety_fifth = sizes[(sizes.len() * 95 / 100).min(sizes.len() - 1)];
        }
        Report {
            attribution: road::ATTRIBUTION,
            snapshot,
            jurisdiction: jurisdiction.code(),
            classes,
            omitted: counts
                .omitted
                .into_iter()
                .map(|(why, (ways, metres))| (format!("{why:?}").to_lowercase(), Omission { ways, km: metres / 1000.0 }))
                .collect(),
            landmark_ways: counts.landmark_ways,
            bridge_ways: counts.bridge_ways,
            decks: counts.decks,
            levels,
            light,
        }
    }
}
