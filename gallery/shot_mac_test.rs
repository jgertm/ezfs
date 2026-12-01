//! A view's picture as the user's Mac draws it (README, "The Mac
//! worker"), for `bazelisk run //gallery:mac -- shot <view>`: the page at
//! the user's canvas, 3024 by 1724 (a window of 1512 by 862 points at two
//! pixels a point), taken as the gallery's stills are (`gallery::draw`:
//! once the terrain is all there, two frames on), then with each of
//! `STEPS`, each a page loaded anew. The PNGs go to the test's outputs,
//! `shots/<n>.png`, in order: the plain view first.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

use serde_json::json;

const WIDTH: u32 = 1512;
const HEIGHT: u32 = 862;
const SCALE: f64 = 2.0;

#[test]
fn takes_the_views_picture_on_the_mac() {
    // The view's address without its `?`, and the settings to take it
    // with as well, `;`-separated.
    // Without `overdraw`, which counts the scene's shading in a pass of
    // its own: as flown, and as the gallery's pictures at this size are
    // (`samples_compared`, gallery/defs.bzl). With it, `samples=hybrid`
    // set in a scene never settled (2026-11-30).
    let query = env::var("QUERY").expect("QUERY, set by //gallery:mac -- shot").split('&').filter(|p| *p != "overdraw").collect::<Vec<_>>().join("&");
    let steps: Vec<String> = env::var("STEPS").unwrap_or_default().split(';').filter(|s| !s.is_empty()).map(String::from).collect();
    let out = PathBuf::from(env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel")).join("shots");
    fs::create_dir_all(&out).expect("the directory");
    let server = gallery::serve(Path::new(&env::var("SERVER").expect("SERVER")), &[]).expect("the server");
    let (mut chrome, gpu) = gallery::launch(WIDTH, HEIGHT, browser::Renderer::of_test().expect("a renderer")).expect("Chrome on the Mac's GPU");
    chrome
        .devtools("Emulation.setDeviceMetricsOverride", json!({"width": WIDTH, "height": HEIGHT, "deviceScaleFactor": SCALE, "mobile": false}))
        .expect("the window's scale");
    // A cloud view's picture takes minutes to complete at this size on
    // the Mac (gallery/scoreboard.json): five for any one answer.
    chrome.answer_within(Duration::from_secs(300)).expect("a timeout");
    println!("gpu: {gpu:?}");
    for (n, step) in std::iter::once(None).chain(steps.iter().map(Some)).enumerate() {
        // At the full size always: a view as flown (not `still`) would
        // otherwise choose its render scale from how fast frames come.
        let address = match step {
            None => format!("?{query}&scale=off"),
            Some(step) => format!("?{query}&scale=off&{step}"),
        };
        // Each a page loaded anew: nothing of the one before carried over.
        let picture = gallery::draw(&mut chrome, &server, &address).unwrap_or_else(|e| panic!("{address}: {e}"));
        let file = out.join(format!("{n}.png"));
        fs::write(&file, &picture.png).expect("the picture");
        println!("shot {n}: {} ({:.1} s): {}", step.map_or("plain", |s| s.as_str()), picture.seconds, file.display());
        // What the page says of itself as it was taken: its short flags.
        if let Ok(flags) = chrome.evaluate("Object.entries(document.body?.dataset ?? {}).filter(([, v]) => v.length < 200).map(([k, v]) => `${k}=${v}`).join('; ')") {
            println!("shot {n}: the page's flags: {}", flags.as_str().unwrap_or(""));
        }
    }
    browser::mac::say_measured();
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
}
