//! Draws every scene and compares it with its picture in
//! gallery/reference/.
//!
//! This is the end-to-end test of rendering: the real page, in a real
//! browser, on Chrome's WebGPU. A scene that no longer matches is either
//! a bug or an intended change; for an intended change, look at the new
//! picture and accept it with `bazelisk run //gallery:render`.
//!
//! What was drawn is kept in bazel-testlogs/gallery/reference_test/
//! test.outputs/.

use std::path::Path;
use std::{env, fs};

/// The largest share of differing pixels that still counts as the same
/// picture. Above zero because Chrome's software rasteriser is not
/// bit-exact across machines.
const SAME: f64 = 0.002;

#[test]
fn scenes_match_their_references() {
    let scenes = gallery::scenes(&fs::read_to_string("gallery/scenes.toml").expect("scenes"))
        .expect("valid scenes");
    let server = gallery::serve().expect("the dev server");
    let mut chrome = browser::Chrome::launch(gallery::WIDTH, gallery::HEIGHT, browser::Graphics::WebGpu)
        .expect("Chrome");
    let outputs = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR");

    let mut failures = Vec::new();
    for scene in &scenes {
        let picture = gallery::draw(&mut chrome, &server, scene)
            .unwrap_or_else(|e| panic!("{}: {e}", scene.name));
        if let Some(dir) = &outputs {
            fs::write(Path::new(dir).join(format!("{}.png", scene.name)), &picture.png)
                .expect("saved");
        }
        if picture.backend != "WebGPU" {
            failures.push(format!("{}: drawn with {}", scene.name, picture.backend));
        }
        let verdict = fs::read(format!("gallery/reference/{}.png", scene.name))
            .map_err(|_| "has no reference picture".to_string())
            .and_then(|reference| gallery::difference(&reference, &picture.png));
        match verdict {
            Ok(share) if share <= SAME => {}
            Ok(share) => failures.push(format!(
                "{}: {:.2}% of pixels differ from the reference",
                scene.name,
                share * 100.0
            )),
            Err(e) => failures.push(format!("{}: {e}", scene.name)),
        }
    }
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "{problems:#?}");
    assert!(
        failures.is_empty(),
        "{}\nIf the change is intended: bazelisk run //gallery:render",
        failures.join("\n")
    );
}
