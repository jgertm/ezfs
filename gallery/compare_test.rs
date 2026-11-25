//! Checks one drawn scene: that it was drawn with the graphics API it
//! should have been, that it matches its reference picture, and that
//! drawing it is within the gallery's budget.
//!
//! The scene is drawn by a build action (`defs.bzl`); this only reads
//! the result. A scene that no longer matches is either a bug or an
//! intended change. For an intended change, look at the new picture
//! (`bazel-bin/gallery/<scene>.png`, or beside the old one with
//! `bazelisk run //gallery:compare -- --out <dir>`) and accept it with
//! `bazelisk run //gallery:accept`. Each renderer has references of its
//! own, `gallery/reference/<renderer>/`.

use std::{env, fs};

fn input(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"))
}

fn read_record(file: &str) -> gallery::Record {
    serde_json::from_str(&fs::read_to_string(file).expect("the record")).expect("a record")
}

fn record() -> gallery::Record {
    read_record(&input("RECORD"))
}

/// What drew the reference and what drew this, if they differ: pictures
/// differ between GPU models and between drivers, so that is the first
/// thing to know about a picture that differs.
fn drawn_elsewhere() -> String {
    let reference = input("REFERENCE_RECORD");
    if reference.is_empty() {
        return String::new();
    }
    let said = |drawn_on: Option<gallery::DrawnOn>| {
        drawn_on.map_or("something it does not record".to_string(), |drawn_on| drawn_on.to_string())
    };
    let (now, then) = (said(record().drawn_on), said(read_record(&reference).drawn_on));
    if now == then {
        format!("\nBoth were drawn on {now}.")
    } else {
        format!(
            "\nThis was drawn on {now},\nthe reference on {then}: a different GPU or driver alone changes pictures. \
             Accept the new ones only if they look right."
        )
    }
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
        "no reference picture of the {} renderer yet: look at {} and accept it with `bazelisk run //gallery:accept`",
        input("RENDERER"),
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
        "{:.2}% of pixels differ from {reference}.{} If the change is intended: bazelisk run //gallery:accept",
        share * 100.0,
        drawn_elsewhere()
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
