//! `//gallery:accept -- --scenes` takes the scenes named and leaves every
//! other reference as it was. Two references stand in for drawn
//! pictures; the workspace's references are those two swapped, so both
//! differ from what was "drawn".

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn accept(workspace: &Path, args: &[&str], files: &[PathBuf]) -> std::process::Output {
    Command::new(env::var("ACCEPT").expect("set by the build"))
        .env("BUILD_WORKSPACE_DIRECTORY", workspace)
        .args(["--renderer", "gpu"])
        .args(args)
        .args(files)
        .output()
        .expect("accept runs")
}

#[test]
fn takes_only_the_scenes_named() {
    let drawn: Vec<PathBuf> = env::var("PICTURES").expect("set by the build").split(' ').map(PathBuf::from).collect();
    let read = |scene: &str, ext: &str| {
        fs::read(drawn.iter().find(|p| p.ends_with(format!("{scene}.{ext}"))).expect("a drawn file")).unwrap()
    };
    let workspace = PathBuf::from(env::var("TEST_TMPDIR").expect("set by bazel")).join("workspace");
    let reference = workspace.join("gallery/reference/gpu");
    fs::create_dir_all(&reference).unwrap();
    let swapped = [("alcatraz", "bay-noon"), ("bay-noon", "alcatraz")];
    for (scene, other) in swapped {
        fs::write(reference.join(format!("{scene}.png")), read(other, "png")).unwrap();
        fs::write(reference.join(format!("{scene}.json")), "{}").unwrap();
    }
    // Alcatraz's accepted record is bay-noon's, so its counts change.
    fs::write(reference.join("alcatraz.json"), read("bay-noon", "json")).unwrap();
    let index = workspace.join("index.html");
    fs::write(&index, "<p>the page</p>").unwrap();
    let mut files = drawn.clone();
    files.push(index);

    let refused = accept(&workspace, &["--scenes", "alcatraz,no-such-scene"], &files);
    assert!(!refused.status.success(), "an unknown scene is refused");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("no-such-scene"));
    assert_eq!(fs::read(reference.join("alcatraz.png")).unwrap(), read("bay-noon", "png"), "nothing is written when refused");

    let taken = accept(&workspace, &["--scenes", "alcatraz"], &files);
    assert!(taken.status.success(), "{}", String::from_utf8_lossy(&taken.stderr));
    // The table of changed counts names the scene and each count's change.
    let said = String::from_utf8_lossy(&taken.stdout);
    let line = said.lines().find(|line| line.starts_with("alcatraz ") && line.contains(" -> ")).unwrap_or_else(|| panic!("no change of alcatraz's counts in:\n{said}"));
    assert!(line.contains("triangles") && line.contains('%'), "{line}");
    assert_eq!(fs::read(reference.join("alcatraz.png")).unwrap(), read("alcatraz", "png"));
    assert_eq!(fs::read(reference.join("alcatraz.json")).unwrap(), read("alcatraz", "json"));
    assert_eq!(fs::read(reference.join("bay-noon.png")).unwrap(), read("alcatraz", "png"), "unlisted picture untouched");
    assert_eq!(fs::read_to_string(reference.join("bay-noon.json")).unwrap(), "{}", "unlisted record untouched");
    assert!(reference.join("index.html").exists(), "the page is taken");
}
