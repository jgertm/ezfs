//! What an ELF file needs to run on SteamOS 3.5 and later: the checks of
//! every program and library the Steam Deck's archives carry, the
//! bundle's (deck/tests/bundle.rs) and the native program's
//! (native/tests/archives.rs).

use std::collections::BTreeSet;

use goblin::elf::Elf;

/// The newest glibc an archive may need: SteamOS 3.5's, 2.37, the
/// oldest SteamOS 3 it is for. Valve's package mirror,
/// https://steamdeck-packages.steamos.cloud/archlinux-mirror/core-3.5/os/x86_64/,
/// has glibc-2.37-3; 3.6 has 2.39, 3.9, stable since 2026-10, 2.43.
pub const GLIBC: (u32, u32) = (2, 37);

/// The dynamic loader on x86-64 Linux, which SteamOS has, as every
/// glibc system does (the System V ABI's AMD64 supplement, "Program
/// Interpreter").
pub const INTERPRETER: &str = "/lib64/ld-linux-x86-64.so.2";

/// glibc's own libraries, which come from the system.
pub const GLIBC_LIBRARIES: &[&str] = &[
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

/// `GLIBC_2.37` as (2, 37).
pub fn glibc_version(name: &str) -> Option<(u32, u32)> {
    let mut parts = name.strip_prefix("GLIBC_")?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// What is wrong with an ELF file for SteamOS, and the glibc versions it
/// needs. A library it needs is had if it is glibc's or `had` says so.
pub fn check(bytes: &[u8], had: &dyn Fn(&str) -> bool) -> (Vec<String>, BTreeSet<(u32, u32)>) {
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
    for library in &elf.libraries {
        if !(GLIBC_LIBRARIES.contains(library) || had(library)) {
            wrong.push(format!("needs {library}, which is neither glibc's nor had"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glibc_versions_read() {
        assert_eq!(glibc_version("GLIBC_2.37"), Some((2, 37)));
        assert_eq!(glibc_version("GLIBC_2.2.5"), Some((2, 2)));
        assert_eq!(glibc_version("GCC_3.0"), None);
    }
}
