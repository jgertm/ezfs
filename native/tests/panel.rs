//! The cockpit panels' attitude faces have no gap at any bank on a real
//! GPU: the native program's `--panel-sweep` draws each panel alone by
//! the overlay's own pipeline on the GPU worker's NVIDIA Vulkan driver,
//! at the Deck's screen size and at 1080p and 4K, and counts the face's
//! pixels that its sky and ground leave uncovered.
//!
//! Why on the GPU: `//app:instruments_unit_test` holds the same property
//! with a software rasteriser. Only a GPU shows how its own rasteriser
//! snaps and fills the triangles.
//!
//! `BANK_STEP` sets the degrees between banks: 2.5 by default, 0.5 for
//! the whole sweep. Each size's face, at its bank with the most gaps,
//! is kept with the test's outputs, its gaps magenta.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn runfile(var: &str) -> PathBuf {
    PathBuf::from(env::var(var).unwrap_or_else(|_| panic!("{var} is set by the build")))
}

/// Whether the system has a library of that name where the dynamic
/// loader looks.
fn system_has(soname: &str) -> bool {
    ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"].iter().any(|dir| Path::new(dir).join(soname).exists())
}

/// The program, with the shipped libraries the system lacks, each by
/// its soname; with `--renderer=software`, on SwiftShader.
fn program() -> Command {
    let mut command = Command::new(runfile("PROGRAM"));
    let dir = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from).join("lib");
    fs::create_dir_all(&dir).unwrap();
    let mut libraries = vec![dir.clone()];
    if env::var("RENDERER").as_deref() == Ok("software") {
        // SwiftShader and its ICD are beside Chrome's loader.
        let chrome = fs::canonicalize(runfile("VULKAN_LOADER").parent().unwrap()).unwrap();
        command.env("VK_ICD_FILENAMES", chrome.join("vk_swiftshader_icd.json"));
        libraries.push(chrome);
    } else {
        assert!(env::var_os("EZFS_GPU_WORKER").is_some(), "the gpu renderer draws only on the GPU worker: build through bazelisk, or add --renderer=software");
    }
    for shipped in env::var("LIBRARIES").unwrap().split_whitespace() {
        let bytes = fs::read(shipped).unwrap();
        let soname = goblin::elf::Elf::parse(&bytes).unwrap().soname.unwrap_or_else(|| panic!("{shipped}: no soname")).to_string();
        if !system_has(&soname) {
            let _ = fs::remove_file(dir.join(&soname));
            std::os::unix::fs::symlink(fs::canonicalize(shipped).unwrap(), dir.join(&soname)).unwrap();
        }
    }
    let paths: Vec<String> = libraries.iter().map(|p| p.display().to_string()).collect();
    command.env("LD_LIBRARY_PATH", paths.join(":"));
    command
}

#[test]
fn attitude_faces_have_no_gap_on_the_gpu() {
    let out = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map_or_else(env::temp_dir, PathBuf::from);
    let step = env::var("BANK_STEP").unwrap_or_else(|_| "2.5".into());
    let mut found = Vec::new();
    for aircraft in ["pc21", "c172sp"] {
        for size in ["1280x800", "1920x1080", "3840x2160"] {
            let output = program()
                .args(["--panel-sweep", aircraft, "--size", size, "--bank-step", &step, "--out"])
                .arg(&out)
                .output()
                .expect("the program starts");
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            assert!(output.status.success(), "{aircraft} {size}: {}", output.status);
            let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("a JSON report");
            println!("{report}");
            if report["gaps"].as_u64() != Some(0) {
                found.push(format!("{aircraft} {size}: {} gap pixels, most {}", report["gaps"], report["worst"]));
            }
        }
    }
    assert!(found.is_empty(), "the attitude faces have gaps:\n{}", found.join("\n"));
}
