//! Nothing in the repository is dead: every source that `//tools/dead_code`
//! gets from the packages that have Rust code.

use std::path::Path;

use dead_code::{Dead, File, Language, dead, names};

fn gather(directory: &Path, files: &mut Vec<File>) {
    for entry in std::fs::read_dir(directory).expect("the runfiles").map(|e| e.expect("an entry").path()) {
        let path = entry.strip_prefix(".").expect("below the root").to_str().expect("UTF-8").to_string();
        if entry.is_dir() {
            gather(&entry, files);
        } else if Language::of(&path).is_some() || path.ends_with(".bazel") || path.ends_with(".bzl") {
            files.push(File { text: std::fs::read_to_string(&entry).expect(&path), path });
        }
    }
}

/// `noise::wgsl` writes the keys of all the streams, and a test of that
/// crate requires each of them in the shader.
fn generated(dead: &Dead) -> bool {
    dead.path == "render/shaders/noise.wgsl" && dead.what.starts_with("const NOISE_")
}

#[test]
fn nothing_is_dead() {
    let mut files = Vec::new();
    gather(Path::new("."), &mut files);
    // The check has read the sources, and not an empty directory.
    for path in ["app/src/lib.rs", "render/shaders/common.wgsl", "tools/rust/hermetic_math.rs"] {
        assert!(files.iter().any(|f| f.path == path), "{path} is not among the {} files", files.len());
    }
    // It has not taken the rest of a shader for the body of one function.
    for file in files.iter().filter(|f| f.path.ends_with(".wgsl")) {
        let names = names(file);
        for line in file.text.lines() {
            let mut words = line.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            if let (Some("fn" | "struct" | "const" | "alias"), Some(name)) = (words.next(), words.next()) {
                assert!(names.contains(name), "{}: the check does not see {name}", file.path);
            }
        }
    }
    let dead = dead(&files);
    let lines: Vec<String> = dead.iter().filter(|d| !generated(d)).map(|d| d.to_string()).collect();
    assert!(lines.is_empty(), "delete this, or see tools/dead_code/README.md:\n{}\n", lines.join("\n"));
}
