//! How a test of the native program starts it (`program`): on the GPU
//! worker's own Vulkan driver, or on SwiftShader with
//! `--renderer=software`; the libraries the program and the driver
//! load that a bare container may lack, each from Chrome's pinned ones
//! and only where the system has none. As tests/drawn.rs starts it.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn runfile(var: &str) -> PathBuf {
    let path = env::var(var).unwrap_or_else(|_| panic!("{var} is set by the build"));
    PathBuf::from(path)
}

/// Where the test writes what it leaves behind.
pub fn outputs() -> PathBuf {
    let dir = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map_or_else(env::temp_dir, PathBuf::from);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Whether the system has a library of that name where the dynamic
/// loader looks.
pub fn system_has(soname: &str) -> bool {
    ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"].iter().any(|dir| Path::new(dir).join(soname).exists())
}

/// The program, with what it needs to find the GPU: on SwiftShader,
/// SwiftShader's ICD and Chrome's loader; on the worker, the loader
/// and libudev only where the system lacks them.
pub fn program() -> Command {
    let mut command = Command::new(runfile("NATIVE"));
    command.current_dir(runfile("SITE"));
    let mut libraries = Vec::new();
    let renderer = env::var("RENDERER").unwrap_or_default();
    if renderer == "software" {
        // Chrome's files, where the loader is: SwiftShader and its ICD.
        let chrome = runfile("VULKAN_LOADER").parent().unwrap().to_path_buf();
        command.env("VK_ICD_FILENAMES", fs::canonicalize(chrome.join("vk_swiftshader_icd.json")).unwrap());
        libraries.push(fs::canonicalize(&chrome).unwrap());
    } else {
        assert!(env::var_os("EZFS_GPU_WORKER").is_some(), "the gpu renderer draws only on the GPU worker: build through bazelisk, or add --renderer=software");
        assert_eq!(env::var("EZFS_POOL").as_deref().unwrap_or("shared"), "shared", "the native program's test runs on the shared worker only");
    }
    // Each by its soname, which its file may not be called.
    let dir = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from).join("lib");
    fs::create_dir_all(&dir).unwrap();
    for shipped in env::var("LIBRARIES").unwrap().split_whitespace() {
        let bytes = fs::read(shipped).unwrap();
        let elf = goblin::elf::Elf::parse(&bytes).unwrap();
        let soname = elf.soname.unwrap_or_else(|| panic!("{shipped}: no soname")).to_string();
        if !system_has(&soname) {
            // Not among the outputs, which are sent back: a link is
            // not a file.
            let _ = fs::remove_file(dir.join(&soname));
            std::os::unix::fs::symlink(fs::canonicalize(shipped).unwrap(), dir.join(&soname)).unwrap();
            eprintln!("{soname}: the system has none; the shipped one");
        }
    }
    libraries.push(dir);
    if !libraries.is_empty() {
        let paths: Vec<String> = libraries.iter().map(|p| p.display().to_string()).collect();
        command.env("LD_LIBRARY_PATH", paths.join(":"));
    }
    command
}

/// Runs the program, and its standard error if it fails.
pub fn run(args: &[&str]) -> String {
    let output = program().args(args).output().expect("the program starts");
    let said = String::from_utf8_lossy(&output.stderr).lines().filter(|l| !l.contains("compiling shaders")).collect::<Vec<_>>().join("\n");
    assert!(output.status.success(), "{args:?} failed: {}\n{said}", output.status);
    eprintln!("{said}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

