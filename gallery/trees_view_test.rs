//! Draws a view of trees, and checks that it has some. The picture is for a
//! person: `trees_views` in BUILD.bazel lists the places. A browser test,
//! because the picture needs a GPU.
use std::{env, fs, path::Path};

#[test]
fn a_view_has_its_trees() {
    let out = env::var("TEST_UNDECLARED_OUTPUTS_DIR").unwrap();
    let server = gallery::serve(Path::new(&env::var("SERVER").unwrap()), &[]).unwrap();
    let mut chrome = browser::Chrome::launch(1280, 800).unwrap();
    let view = env::var("VIEW").unwrap();
    let query = format!("?paused&bare&hide-aircraft&camera=cockpit&still&pixels=1280x800&clouds=&marine=none&date=2026-06-15&time=20:10&{view}");
    let picture = gallery::draw(&mut chrome, &server, &query).unwrap();
    fs::write(Path::new(&out).join("view.png"), picture.png).unwrap();
    for pass in &picture.counts.passes {
        println!("{}: {} triangles, {} draws", pass.name, pass.triangles, pass.draw_calls);
    }
    let plants = picture.counts.triangles();
    let bare = gallery::draw_next(&mut chrome, &server, &format!("{query}&vegetation=none")).unwrap().counts.triangles();
    println!("{plants} triangles, {bare} without vegetation");
    assert!(plants > bare + 20_000);
}
