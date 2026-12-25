//! One file is found in a tar of a day's traces, made as the archive has
//! them: in no order, with other folders about them.

use std::ops::Range;

use made_archive::archive;
use recording::archive::{Map, Next, next};

/// The file, the bytes read for it and the rounds that took.
fn find(tar: &[u8], map: &mut Map, icao: &str) -> (Option<Range<u64>>, u64, usize) {
    let mut read = 0;
    for round in 0..200 {
        match next(map, icao) {
            Next::Found(at) => return (Some(at), read, round),
            Next::Absent => return (None, read, round),
            Next::Read(parts) => {
                assert!(parts.len() <= 16, "{} parts at once", parts.len());
                for part in parts {
                    assert!(part.start % 512 == 0 && part.end <= tar.len() as u64 && part.start < part.end, "{part:?}");
                    read += part.end - part.start;
                    map.learn(part.start, &tar[part.start as usize..part.end as usize]);
                }
            }
        }
    }
    panic!("{icao}: the search does not end");
}

#[test]
fn a_file_is_found_with_little_read() {
    let (tar, all) = archive(48, 60);
    let whole = tar.len() as u64;
    // Each on its own, from every part of the archive.
    for icao in all.iter().step_by(311) {
        let (at, read, rounds) = find(&tar, &mut Map::new(whole), icao);
        let at = at.unwrap_or_else(|| panic!("{icao} is not found"));
        assert!(tar[at.start as usize..at.end as usize].starts_with(icao.as_bytes()));
        assert!(read < whole / 4 && rounds <= 12, "{icao}: {read} of {whole} bytes in {rounds} rounds");
    }
    // One after another in one map: each reads less, a second time nothing.
    let map = &mut Map::new(whole);
    let first: u64 = all.iter().step_by(97).map(|icao| find(&tar, map, icao).1).sum();
    assert!(first < whole, "{first} of {whole}");
    assert_eq!(find(&tar, map, &all[97]).1, 0);
}

#[test]
fn what_is_not_there_is_known_after_its_folder() {
    let (tar, _) = archive(48, 60);
    let map = &mut Map::new(tar.len() as u64);
    // A folder that is there, without the file; then one that is not.
    let (at, read, _) = find(&tar, map, "ffff10");
    assert!(at.is_none() && read < tar.len() as u64 / 4, "{read}");
    assert_eq!(find(&tar, map, "ffffff").0, None);
    for nothing in ["", "x", "zz"] {
        assert_eq!(next(map, nothing), Next::Absent);
    }
}

#[test]
fn a_damaged_or_empty_archive_ends_the_search() {
    assert_eq!(next(&Map::new(0), "abcdef"), Next::Absent);
    let junk = vec![0x41; 3_000_000];
    assert_eq!(find(&junk, &mut Map::new(junk.len() as u64), "abcdef").0, None);
}
