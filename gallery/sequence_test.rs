//! Scenes set one after another in one page, as the gallery's batches
//! set them (`gallery(sequences = ...)`): each is drawn, and settles, its
//! picture of more than one colour (the drawing refuses one that is
//! not). The drawing fails where a page never settles; this holds that
//! each picture is there.

use std::{env, fs};

#[test]
fn every_scene_of_a_sequence_is_drawn() {
    let pictures = env::var("PICTURES").expect("PICTURES is set by the build");
    let pngs: Vec<&str> = pictures.split(' ').filter(|p| p.ends_with(".png")).collect();
    assert!(!pngs.is_empty(), "no pictures in {pictures}");
    for png in pngs {
        let (width, pixels) = gallery::pixels(&fs::read(png).expect("the picture")).expect("a picture");
        assert!(width > 0 && pixels.windows(2).any(|pair| pair[0] != pair[1]), "{png}: one colour");
    }
}
