//! Checks one drawn scene: that it was drawn with the graphics API it
//! should have been, that it matches its reference picture, and that
//! drawing it is within the gallery's budget.
//!
//! The scene is drawn by a build action (`defs.bzl`); this only reads
//! the result. A scene that no longer matches is either a bug or an
//! intended change. For an intended change, look at the new picture
//! (`bazel-bin/gallery/<scene>.png`, or beside the old one with
//! `bazelisk run //gallery:compare -- --out <dir>`) and accept it with
//! `bazelisk run //gallery:accept`.

use std::{env, fs};

fn input(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"))
}

fn record() -> gallery::Record {
    serde_json::from_str(&fs::read_to_string(input("RECORD")).expect("the record")).expect("a record")
}

#[test]
fn drawn_with_the_right_graphics() {
    assert_eq!(record().backend, input("BACKEND"));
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
        share <= gallery::SAME,
        "{:.2}% of pixels differ from {reference}. If the change is intended: bazelisk run //gallery:accept",
        share * 100.0
    );
}

/// The budget is the one of `gallery/BUILD.bazel`, where a comment says
/// how to raise it.
#[test]
fn within_budget() {
    let budget: gallery::Budget = serde_json::from_str(&input("BUDGET")).expect("a budget");
    let check = gallery::check(&record(), &budget);
    for note in &check.notes {
        println!("note: {note}");
    }
    assert!(
        check.over.is_empty(),
        "over budget:\n  {}\nIf the scene is meant to cost this, raise the budget in gallery/BUILD.bazel.",
        check.over.join("\n  ")
    );
}
