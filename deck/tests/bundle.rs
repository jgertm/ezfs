//! The Steam Deck bundle as the user gets it (README, "Steam Deck"):
//! the tar unpacked into an empty directory.
//!
//! - Every ELF file in it runs on SteamOS 3.5 and later: x86-64, the
//!   standard dynamic loader, nothing of this machine's Nix store
//!   anywhere in it, no library looked for outside the bundle but by
//!   the system's own search, every library it needs either in the
//!   bundle or glibc's, and no glibc symbol newer than SteamOS 3.5's.
//! - Its launcher starts its server, opens Chrome on it, and stops the
//!   server when Chrome exits: Chrome a stand-in here
//!   (deck/tests/fake_chrome.rs), which has no window to open. Nothing
//!   is written into the bundle.
//! - Its Chrome starts here with its libraries as the launcher gives
//!   them (`--check`): this machine, NixOS, has none in the usual
//!   places, so all are the bundle's.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io};

use goblin::elf::Elf;
use serde_json::Value;

/// The newest glibc the bundle may need: SteamOS 3.5's, 2.37, the
/// oldest SteamOS 3 it is for. Valve's package mirror,
/// https://steamdeck-packages.steamos.cloud/archlinux-mirror/core-3.5/os/x86_64/,
/// has glibc-2.37-3; 3.6 has 2.39, 3.9, stable since 2026-10, 2.43.
const GLIBC: (u32, u32) = (2, 37);

/// The dynamic loader on x86-64 Linux, which SteamOS has, as every
/// glibc system does (the System V ABI's AMD64 supplement, "Program
/// Interpreter").
const INTERPRETER: &str = "/lib64/ld-linux-x86-64.so.2";

/// glibc's own libraries, which come from the system.
const GLIBC_LIBRARIES: &[&str] = &[
    "ld-linux-x86-64.so.2",
    "libc.so.6",
    "libm.so.6",
    "libdl.so.2",
    "libpthread.so.0",
    "librt.so.1",
    "libresolv.so.2",
    "libutil.so.1",
    "libanl.so.1",
];

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env::var_os("TEST_TMPDIR").expect("run by bazel")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every regular file under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let kind = fs::symlink_metadata(&path).unwrap().file_type();
        if kind.is_dir() {
            found.extend(files(&path));
        } else {
            assert!(kind.is_file(), "{}: not a regular file", path.display());
            found.push(path);
        }
    }
    found.sort();
    found
}

/// `GLIBC_2.37` as (2, 37).
fn glibc_version(name: &str) -> Option<(u32, u32)> {
    let mut parts = name.strip_prefix("GLIBC_")?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// What is wrong with an ELF file for SteamOS, and the glibc versions it needs.
fn check_elf(path: &Path, bytes: &[u8], bundled: &BTreeSet<String>) -> (Vec<String>, BTreeSet<(u32, u32)>) {
    let mut wrong = Vec::new();
    let mut needs = BTreeSet::new();
    let elf = match Elf::parse(bytes) {
        Ok(elf) => elf,
        Err(e) => return (vec![format!("not readable as ELF: {e}")], needs),
    };
    if !elf.is_64 || elf.header.e_machine != goblin::elf::header::EM_X86_64 {
        wrong.push(format!("not x86-64: machine {}", elf.header.e_machine));
    }
    if let Some(interpreter) = elf.interpreter
        && interpreter != INTERPRETER
    {
        wrong.push(format!("interpreter {interpreter}"));
    }
    for path in elf.rpaths.iter().chain(&elf.runpaths) {
        if path.split(':').any(|p| !p.starts_with("$ORIGIN")) {
            wrong.push(format!("looks for libraries in {path}"));
        }
    }
    if bytes.windows(b"/nix/store".len()).any(|w| w == b"/nix/store") {
        wrong.push("names /nix/store".into());
    }
    let beside: BTreeSet<String> = fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    for library in &elf.libraries {
        if !(GLIBC_LIBRARIES.contains(library) || bundled.contains(*library) || beside.contains(*library)) {
            wrong.push(format!("needs {library}, which is neither glibc's nor in the bundle"));
        }
    }
    if let Some(verneed) = &elf.verneed {
        for need in verneed.iter() {
            for aux in need.iter() {
                let Some(name) = elf.dynstrtab.get_at(aux.vna_name) else { continue };
                if name == "GLIBC_PRIVATE" {
                    wrong.push("needs GLIBC_PRIVATE".into());
                }
                if let Some(version) = glibc_version(name) {
                    needs.insert(version);
                }
            }
        }
    }
    if let Some(&newest) = needs.last()
        && newest > GLIBC
    {
        wrong.push(format!("needs GLIBC_{}.{}, newer than SteamOS 3.5's {}.{}", newest.0, newest.1, GLIBC.0, GLIBC.1));
    }
    (wrong, needs)
}

#[test]
fn the_unpacked_bundle_runs_on_steamos() {
    let tar = PathBuf::from(env::var("BUNDLE").expect("BUNDLE is set by the build"));
    let unpacked = scratch("unpacked");
    tar::Archive::new(fs::File::open(&tar).unwrap()).unpack(&unpacked).unwrap();
    let root = unpacked.join("flightsim-deck");
    let all = files(&unpacked);
    assert!(all.iter().all(|f| f.starts_with(&root)), "everything is in flightsim-deck/");
    for program in ["flightsim", "server/flightsim-server", "chrome/chrome", "README.txt"] {
        assert!(root.join(program).is_file(), "{program} is missing");
    }
    let bundled: BTreeSet<String> = fs::read_dir(root.join("lib")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();

    let mut wrong = Vec::new();
    let mut newest: Option<((u32, u32), PathBuf)> = None;
    let mut elves = 0;
    for file in &all {
        let mut head = [0u8; 4];
        let Ok(()) = io::Read::read_exact(&mut fs::File::open(file).unwrap(), &mut head) else { continue };
        if head != *b"\x7fELF" {
            continue;
        }
        elves += 1;
        let bytes = fs::read(file).unwrap();
        let (problems, needs) = check_elf(file, &bytes, &bundled);
        let relative = file.strip_prefix(&root).unwrap();
        wrong.extend(problems.into_iter().map(|p| format!("{}: {p}", relative.display())));
        if let Some(&version) = needs.last()
            && newest.as_ref().is_none_or(|(v, _)| version > *v)
        {
            newest = Some((version, relative.to_path_buf()));
        }
    }
    assert!(wrong.is_empty(), "not for SteamOS:\n{}", wrong.join("\n"));
    let (version, by) = newest.expect("something needs glibc");
    println!("{elves} ELF files; the newest glibc symbol needed is GLIBC_{}.{}, by {}", version.0, version.1, by.display());

    // The launcher, with a stand-in for Chrome.
    let before = files(&unpacked).len();
    let data = scratch("data");
    let out = data.join("fake-chrome.json");
    let fake = fs::canonicalize(env::var("FAKE_CHROME").unwrap()).unwrap();
    let status = Command::new(root.join("flightsim"))
        .args(["--data-dir"])
        .arg(&data)
        .arg("--chrome")
        .arg(&fake)
        .args(["--chrome-arg=--force-device-scale-factor=1.25"])
        .env("FAKE_CHROME_OUT", &out)
        .current_dir(&data)
        .status()
        .unwrap();
    assert!(status.success(), "the launcher: {status}");
    let seen: Value = serde_json::from_slice(&fs::read(&out).unwrap()).unwrap();
    for (path, code) in seen["fetched"].as_object().unwrap() {
        assert_eq!(code, "200", "{path}: {seen}");
    }
    let args: Vec<&str> = seen["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(args.iter().any(|a| a.starts_with("--app=http://127.0.0.1:") && a.ends_with("/?opt")), "{args:?}");
    assert!(args.contains(&format!("--user-data-dir={}", data.join("chrome").display()).as_str()), "{args:?}");
    assert!(args.contains(&"--kiosk") && args.contains(&"--enable-unsafe-webgpu"), "{args:?}");
    assert!(!args.iter().any(|a| a.contains("no-sandbox")), "{args:?}");
    assert_eq!(args.last(), Some(&"--force-device-scale-factor=1.25"));
    assert!(seen["ld_library_path"].as_str().unwrap().starts_with(data.join("lib").to_str().unwrap()), "{seen}");
    // Chrome gone, the server is too.
    let host = seen["host"].as_str().unwrap();
    assert!(std::net::TcpStream::connect(host).is_err(), "the server at {host} still answers");
    assert!(data.join("server.log").is_file() && data.join("chrome.log").is_file());
    assert_eq!(files(&unpacked).len(), before, "the launcher wrote into the bundle");

    // The bundle's own Chrome starts, on the bundle's libraries.
    let check = Command::new(root.join("flightsim")).arg("--check").arg("--data-dir").arg(&data).output().unwrap();
    let said = String::from_utf8_lossy(&check.stdout);
    println!("{said}{}", String::from_utf8_lossy(&check.stderr));
    assert!(check.status.success(), "--check: {}", check.status);
    assert!(said.contains("Google Chrome for Testing 158."), "{said}");
}
