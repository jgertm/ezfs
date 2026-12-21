//! Checks one drawn scene: that it matches its reference picture, and
//! that drawing it is within the gallery's budget, its device's memory
//! and the counts of its accepted record.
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
fn matches_its_reference() {
    let reference = input("REFERENCE");
    assert!(
        !reference.is_empty(),
        "no reference picture of the {} renderer yet: look at {} and accept it with `bazelisk run //gallery:accept`",
        input("RENDERER"),
        input("PICTURE")
    );
    let difference = gallery::difference(
        &fs::read(&reference).expect("the reference picture"),
        &fs::read(input("PICTURE")).expect("the picture"),
    )
    .expect("comparable pictures");
    println!("{difference}");
    // A driver changes the settled exposure of a still by up to 0.02 EV
    // in some scenes, and other pictures not at all. A picture of
    // another driver is not compared, whether it agrees or not.
    let reference_record = input("REFERENCE_RECORD");
    if let (Some(now), Some(then)) = (record().drawn_on, (!reference_record.is_empty()).then(|| read_record(&reference_record).drawn_on).flatten()) {
        assert!(
            now.same_driver(&then),
            "DRIVER MISMATCH, not a picture failure: this was drawn with driver {}, the references with driver {}.\n\
             Do not accept this picture. The keeper rents only the references' driver (DRIVER in tools/keeper/src/main.rs). \
             Find the worker's driver with `bazelisk run //tools/keeper -- status`.\n\
             To move the references to a new driver: accept all scenes on it, then set DRIVER and raise GENERATION.\n\
             For information only: {difference}.",
            now.driver,
            then.driver
        );
    }
    assert!(
        difference.same(),
        "{difference}, against {reference}.{} If the change is intended: bazelisk run //gallery:accept",
        drawn_elsewhere()
    );
}

/// The budget is the one of `gallery/BUILD.bazel`. The counts are held
/// to the record accepted with the reference (`gallery::GROWTH`), the
/// memory to the scene's device class (`//render:devices`).
#[test]
fn within_budget() {
    let budget: gallery::Budget = serde_json::from_str(&input("BUDGET")).expect("a budget");
    let devices: Vec<gallery::Device> = serde_json::from_str(&fs::read_to_string(input("DEVICES")).expect("the devices")).expect("devices");
    // A new scene has no accepted record yet.
    let reference = input("REFERENCE_RECORD");
    let accepted = (!reference.is_empty()).then(|| read_record(&reference));
    let check = gallery::check(&record(), &budget, accepted.as_ref(), &devices);
    for note in &check.notes {
        println!("note: {note}");
    }
    assert!(
        check.over.is_empty(),
        "over budget:\n  {}\nIf the scene is meant to cost this: for a count, look at the picture and accept it with \
         `bazelisk run //gallery:accept -- --scenes <scene>`, which records the new counts; for a limit, change it in \
         gallery/BUILD.bazel, or render/src/memory.rs for a device's memory, and say in the commit what the extra buys.",
        check.over.join("\n  ")
    );
}
