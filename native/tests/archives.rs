//! The native program's archives as the user gets them (README,
//! "Native"), read without unpacking.
//!
//! - The Deck's: everything in flightsim-native/; the program, its
//!   README and the site; every ELF file in it for SteamOS, as the
//!   bundle's are (`steamos`), the one library it needs beyond glibc
//!   being the system's libudev (systemd's: every SteamOS has it).
//! - The Mac's: the same, with the program a Mach-O for Apple silicon,
//!   for macOS, linking only the system's libraries and frameworks, with
//!   a code signature whose every page's hash is right, as arm64 macOS
//!   requires of any program it runs. It has never run here: nothing
//!   here runs a Mac's program.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;
use std::{env, fs};

use goblin::mach::load_command::CommandVariant;
use goblin::mach::{Mach, MachO};
use sha2::{Digest, Sha256};

/// What the Deck's program may need beyond glibc: the system's libudev,
/// which SteamOS has from systemd, as every systemd system does.
const SYSTEM_LIBRARIES: &[&str] = &["libudev.so.1"];

/// What is in an archive: every regular file's path, and the bytes of
/// those that start with `magic`.
fn read(var: &str, magic: &[&[u8]]) -> (BTreeSet<String>, Vec<(String, Vec<u8>)>) {
    let path = PathBuf::from(env::var(var).unwrap_or_else(|_| panic!("{var} is set by the build")));
    let mut archive = tar::Archive::new(fs::File::open(&path).unwrap());
    let (mut paths, mut programs) = (BTreeSet::new(), Vec::new());
    for entry in archive.entries_with_seek().unwrap() {
        let mut entry = entry.unwrap();
        let name = entry.path().unwrap().to_string_lossy().into_owned();
        assert!(entry.header().entry_type().is_file(), "{name}: not a regular file");
        let mut head = [0u8; 4];
        if entry.read_exact(&mut head).is_ok() && magic.contains(&&head[..]) {
            let mut bytes = head.to_vec();
            entry.read_to_end(&mut bytes).unwrap();
            programs.push((name.clone(), bytes));
        }
        paths.insert(name);
    }
    (paths, programs)
}

fn laid_out(paths: &BTreeSet<String>, top: &str) {
    assert!(paths.iter().all(|p| p.starts_with(&format!("{top}/"))), "everything is in {top}/");
    for file in ["flightsim-native", "README.txt", "site/_main/native/site_tars.txt", "site/_main/gallery/scenes.json", "site/_main/web/terrain_world.tar"] {
        assert!(paths.contains(&format!("{top}/{file}")), "{file} is missing");
    }
}

#[test]
fn the_deck_s_archive_runs_on_steamos() {
    let (paths, elves) = read("DECK", &[b"\x7fELF"]);
    laid_out(&paths, "flightsim-native");
    let mut wrong = Vec::new();
    let mut newest = (0, 0);
    for (name, bytes) in &elves {
        let (problems, needs) = steamos::check(bytes, &|library| SYSTEM_LIBRARIES.contains(&library));
        wrong.extend(problems.into_iter().map(|p| format!("{name}: {p}")));
        newest = newest.max(needs.last().copied().unwrap_or_default());
    }
    assert!(wrong.is_empty(), "not for SteamOS:\n{}", wrong.join("\n"));
    assert_eq!(elves.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["flightsim-native/flightsim-native"]);
    println!("the newest glibc symbol needed is GLIBC_{}.{}", newest.0, newest.1);
}

/// `LC_BUILD_VERSION`'s platform for macOS (mach-o/loader.h, `PLATFORM_MACOS`).
const PLATFORM_MACOS: u32 = 1;

/// The code signature's blobs (Apple's `cs_blobs.h`): the embedded
/// signature, the code directory, and the hash type SHA-256.
const EMBEDDED_SIGNATURE: u32 = 0xfade_0cc0;
const CODE_DIRECTORY: u32 = 0xfade_0c02;
const SHA256: u8 = 2;
/// Flags of a code directory: ad hoc, and signed by the linker.
const ADHOC: u32 = 0x2;
const LINKER_SIGNED: u32 = 0x2_0000;

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

/// Checks a Mach-O's code signature: an embedded signature with a
/// code directory whose hash of every page of the file before it is
/// right. Returns its flags.
fn signature(file: &[u8], offset: usize, size: usize) -> u32 {
    let blob = &file[offset..offset + size];
    assert_eq!(be32(blob, 0), EMBEDDED_SIGNATURE, "an embedded signature");
    let count = be32(blob, 8) as usize;
    let directory = (0..count)
        .map(|i| be32(blob, 12 + 8 * i + 4) as usize)
        .find(|&at| be32(blob, at) == CODE_DIRECTORY)
        .expect("a code directory");
    let cd = &blob[directory..];
    let flags = be32(cd, 12);
    let hash_offset = be32(cd, 16) as usize;
    let code_slots = be32(cd, 28) as usize;
    let code_limit = be32(cd, 32) as usize;
    let (hash_size, hash_type, page_size) = (cd[36] as usize, cd[37], 1usize << cd[39]);
    assert_eq!((hash_type, hash_size), (SHA256, 32), "SHA-256 page hashes");
    assert_eq!(code_limit, offset, "the hashes cover the file up to the signature");
    assert_eq!(code_slots, code_limit.div_ceil(page_size));
    for slot in 0..code_slots {
        let page = &file[slot * page_size..((slot + 1) * page_size).min(code_limit)];
        let at = hash_offset + slot * hash_size;
        assert_eq!(&cd[at..at + hash_size], Sha256::digest(page).as_slice(), "page {slot}'s hash");
    }
    flags
}

#[test]
fn the_mac_s_archive_is_for_apple_silicon_and_signed() {
    let (paths, programs) = read("MAC", &[&[0xcf, 0xfa, 0xed, 0xfe]]);
    laid_out(&paths, "flightsim-native-mac");
    assert_eq!(programs.len(), 1, "one Mach-O: the program");
    let (_, bytes) = &programs[0];
    let Mach::Binary(macho) = Mach::parse(bytes).unwrap() else { panic!("not a fat binary") };
    let macho: MachO = macho;
    assert_eq!(macho.header.cputype(), goblin::mach::cputype::CPU_TYPE_ARM64, "Apple silicon");
    let mut signed = None;
    let mut platform = None;
    for command in &macho.load_commands {
        match command.command {
            CommandVariant::CodeSignature(sig) => signed = Some(signature(bytes, sig.dataoff as usize, sig.datasize as usize)),
            CommandVariant::BuildVersion(build) => platform = Some((build.platform, build.minos >> 16, (build.minos >> 8) & 0xff)),
            _ => {}
        }
    }
    let flags = signed.expect("a code signature: arm64 macOS runs nothing without one");
    assert!(flags & (ADHOC | LINKER_SIGNED) != 0, "signed ad hoc: flags {flags:#x}");
    let (platform, major, minor) = platform.expect("LC_BUILD_VERSION");
    assert_eq!(platform, PLATFORM_MACOS);
    assert!(major <= 26, "for macOS {major}.{minor} and later: the user's is 27");
    let libraries: Vec<&str> = macho.libs.iter().copied().filter(|l| *l != "self").collect();
    // dyld refuses a program that loads a library twice ("duplicate
    // linked dylib"): MODULE.bazel, objc-sys.
    let unique: BTreeSet<&str> = libraries.iter().copied().collect();
    assert_eq!(unique.len(), libraries.len(), "a library loaded twice: {libraries:?}");
    for library in &libraries {
        assert!(library.starts_with("/usr/lib/") || library.starts_with("/System/Library/Frameworks/"), "{library}: not the system's");
    }
    for framework in ["Metal", "QuartzCore", "AppKit"] {
        assert!(libraries.iter().any(|l| l.contains(&format!("/{framework}.framework/"))), "links {framework}");
    }
    println!("arm64, macOS {major}.{minor} and later, signed (flags {flags:#x}); links:\n{}", libraries.join("\n"));
}
