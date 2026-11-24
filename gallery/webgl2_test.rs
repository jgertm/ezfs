//! Draws one scene in a Chrome without WebGPU and compares it with the
//! picture WebGPU drew.
//!
//! WebGL2 is the fallback: the same renderer and the same shaders, with
//! depth kept another way (`render/src/gpu.rs`). This checks that the
//! fallback is taken, that it draws, and that it draws the same picture.
//!
//! What was drawn is kept in bazel-testlogs/gallery/webgl2_test/
//! test.outputs/.

use std::path::Path;
use std::{env, fs};

/// The scene: the aircraft close up on the runway, with its shadow.
const SCENE: &str = "kpao-runway";

/// The largest share of differing pixels that still counts as the same
/// picture: the bound the reference test has. The two paths differ at a
/// few pixels on the edges of triangles, 0.02% of the picture when this
/// was written.
const SAME: f64 = 0.002;

#[test]
fn webgl2_draws_what_webgpu_draws() {
    let scenes = gallery::scenes(&fs::read_to_string("gallery/scenes.toml").expect("scenes"))
        .expect("valid scenes");
    let scene = scenes.iter().find(|scene| scene.name == SCENE).expect("the scene");
    let server = gallery::serve().expect("the dev server");
    let mut chrome = browser::Chrome::launch(gallery::WIDTH, gallery::HEIGHT, browser::Graphics::WebGl2)
        .expect("Chrome");

    let picture = gallery::draw(&mut chrome, &server, scene).expect("the scene drawn");
    if let Some(dir) = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR") {
        fs::write(Path::new(&dir).join(format!("{SCENE}.png")), &picture.png).expect("saved");
    }
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(picture.backend, "WebGL2");

    let reference = fs::read(format!("gallery/reference/{SCENE}.png")).expect("the reference picture");
    let share = gallery::difference(&reference, &picture.png).expect("comparable pictures");
    println!("{:.3}% of pixels differ from WebGPU's", share * 100.0);
    assert!(
        share <= SAME,
        "{:.2}% of pixels differ from the picture WebGPU drew",
        share * 100.0
    );
}
