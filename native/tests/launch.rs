//! How a test of the native program starts it (`program`): on
//! SwiftShader, with the libraries the program loads that the system may
//! lack, each from Chrome's pinned ones and only where the system has
//! none.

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

/// The program, with what it needs to find SwiftShader: its ICD and
/// Chrome's Vulkan loader.
pub fn program() -> Command {
    started(&runfile("NATIVE"), &runfile("SITE"))
}

/// The program `file`, run in `dir`.
pub fn started(file: &Path, dir: &Path) -> Command {
    let mut command = Command::new(file);
    command.current_dir(dir);
    // Chrome's files, where the loader is: SwiftShader and its ICD.
    let chrome = fs::canonicalize(runfile("VULKAN_LOADER").parent().unwrap()).unwrap();
    command.env("VK_ICD_FILENAMES", fs::canonicalize(chrome.join("vk_swiftshader_icd.json")).unwrap());
    let mut libraries = vec![chrome];
    // Each by its soname, which its file may not be called.
    let dir = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from).join("lib");
    fs::create_dir_all(&dir).unwrap();
    for shipped in env::var("LIBRARIES").unwrap().split_whitespace() {
        let bytes = fs::read(shipped).unwrap();
        let elf = goblin::elf::Elf::parse(&bytes).unwrap();
        let soname = elf.soname.unwrap_or_else(|| panic!("{shipped}: no soname")).to_string();
        if !system_has(&soname) {
            // Not among the outputs, which are sent back: a link is
            // not a file. One there already stays: a program started
            // before may be about to load it.
            let (file, link) = (fs::canonicalize(shipped).unwrap(), dir.join(&soname));
            match std::os::unix::fs::symlink(&file, &link) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => assert_eq!(fs::read_link(&link).unwrap(), file, "{soname}"),
                made => made.unwrap(),
            }
            eprintln!("{soname}: the system has none; the shipped one");
        }
    }
    libraries.push(dir);
    let paths: Vec<String> = libraries.iter().map(|p| p.display().to_string()).collect();
    command.env("LD_LIBRARY_PATH", paths.join(":"));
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

