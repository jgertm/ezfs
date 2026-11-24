//! Checks one drawn scene: that it was drawn with the graphics API it
//! should have been, and that it matches its reference picture.
//!
//! The scene is drawn by a build action (`defs.bzl`); this only reads
//! the result. A scene that no longer matches is either a bug or an
//! intended change. For an intended change, look at the new picture
//! (`bazel-bin/gallery/<scene>.png`) and accept it with
//! `bazelisk run //gallery:accept`.

use std::{env, fs};

/// The largest share of differing pixels that still counts as the same
/// picture. Above zero because Chrome's software rasteriser is not
/// bit-exact across machines, and WebGL2 differs from WebGPU at a few
/// pixels on the edges of triangles.
const SAME: f64 = 0.002;

fn input(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"))
}

#[test]
fn drawn_with_the_right_graphics() {
    let stats: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(input("STATS")).expect("the record")).expect("JSON");
    assert_eq!(stats["backend"], input("BACKEND").as_str());
}

#[test]
fn matches_its_reference() {
    let reference = input("REFERENCE");
    assert!(
        !reference.is_empty(),
        "no reference picture yet: look at {} and accept it with `bazelisk run //gallery:accept`",
        input("PICTURE")
    );
    let share = gallery::difference(
        &fs::read(&reference).expect("the reference picture"),
        &fs::read(input("PICTURE")).expect("the picture"),
    )
    .expect("comparable pictures");
    println!("{:.3}% of pixels differ", share * 100.0);
    assert!(
        share <= SAME,
        "{:.2}% of pixels differ from {reference}. If the change is intended: bazelisk run //gallery:accept",
        share * 100.0
    );
}
