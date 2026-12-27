//! The swap between processes, as on the Deck but for the window and the
//! GPU: a program that flies is asked for another, and that one flies on. One
//! that is broken leaves the first in flight.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const QUERY: &str = "?lat=37.55&lon=-122.2&agl=1500&heading=300&date=2026-04-20&time=17:30&detail=0.25&landmarks=off&lamps=off&shadows=off&casters=off&buildings=none&roads=off";

/// What a program said it did: its process, the word and the flight.
type Said = (u32, String, Value);

struct Flying {
    first: Child,
    dir: PathBuf,
}

impl Flying {
    fn start(name: &str) -> Flying {
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let first = Command::new(flier()).args(["--query", QUERY, "--socket"]).arg(socket(name)).arg("--says").arg(dir.join("says")).stdin(Stdio::null()).spawn().unwrap();
        let flying = Flying { first, dir };
        flying.until("it flies", |said| said.iter().any(|s| s.1 == "flies"));
        flying
    }

    fn said(&self) -> Vec<Said> {
        let text = std::fs::read_to_string(self.dir.join("says")).unwrap_or_default();
        let whole = |line: &str| {
            let mut words = line.splitn(3, ' ');
            Some((words.next()?.parse().ok()?, words.next()?.to_string(), serde_json::from_str(words.next()?).ok()?))
        };
        text.lines().filter_map(whole).collect()
    }

    fn until(&self, what: &str, done: impl Fn(&[Said]) -> bool) -> Vec<Said> {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(60) {
            let said = self.said();
            if done(&said) {
                return said;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{what}: {:?}", self.said().iter().map(|s| (s.0, &s.1)).collect::<Vec<_>>());
    }

    /// Asks for `program`, and gives all of the answer.
    fn ask(&self, program: &Path) -> Vec<String> {
        let mut asked = UnixStream::connect(socket(self.name())).unwrap();
        asked.set_read_timeout(Some(Duration::from_secs(90))).unwrap();
        writeln!(asked, "{}", program.display()).unwrap();
        BufReader::new(asked).lines().map(|line| line.expect("an answer")).collect()
    }

    fn name(&self) -> &str {
        self.dir.file_name().unwrap().to_str().unwrap()
    }

    /// Flights for a second more: `id` flies, and gets somewhere.
    fn flies_on(&self, id: u32) {
        let from = self.said().len();
        let said = self.until("it flies on", |said| said[from..].iter().filter(|s| s.0 == id && s.1 == "flies").count() >= 2);
        let at: Vec<f64> = said[from..].iter().filter(|s| s.0 == id && s.1 == "flies").map(|s| utc(&s.2)).collect();
        assert!(at[1] > at[0], "{at:?}");
    }
}

impl Drop for Flying {
    fn drop(&mut self) {
        let _ = self.first.kill();
        let _ = self.first.wait();
        // The last to fly is nobody's child: it is known by what it said.
        if let Some((id, ..)) = self.said().last() {
            let _ = Command::new("kill").arg(id.to_string()).stderr(Stdio::null()).status();
        }
        let _ = std::fs::remove_file(socket(self.name()));
    }
}

fn utc(kept: &Value) -> f64 {
    kept["flight"]["utc"].as_f64().or(kept["utc"].as_f64()).expect("a flight's time")
}

fn flier() -> PathBuf {
    std::env::current_dir().unwrap().join(std::env::var_os("FLIER").unwrap())
}

fn socket(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ezfs-{name}-{}", std::process::id()))
}

/// A new version that is this shell script.
fn broken(dir: &Path, script: &str) -> PathBuf {
    let path = dir.join("broken");
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn a_new_program_flies_on_and_can_be_followed_itself() {
    let mut flying = Flying::start("on");
    assert_eq!(std::fs::metadata(socket("on")).unwrap().permissions().mode() & 0o777, 0o600, "nobody else's to ask");
    let first = flying.first.id();
    let answer = flying.ask(&flier());
    eprintln!("{answer:?}");
    assert!(answer.last().unwrap().starts_with("swapped in "), "{answer:?}");
    assert!(flying.first.wait().unwrap().success());
    let said = flying.until("the new one is on its own", |said| said.iter().any(|s| s.1 == format!("follows-{first}")));
    let of = |what: &str| said.iter().find(|s| s.1 == what).unwrap_or_else(|| panic!("no {what}"));
    assert_eq!(of("took").2, of("gone").2, "the same flight");
    let second = of("took").0;
    assert_ne!(second, first);
    flying.flies_on(second);
    // And again, from the program that took it over.
    let answer = flying.ask(&flier());
    assert!(answer.last().unwrap().starts_with("swapped in "), "{answer:?}");
    let said = flying.until("the third is on its own", |said| said.iter().any(|s| s.1 == format!("follows-{second}")));
    flying.flies_on(said.last().unwrap().0);
}

/// Asks for each of `broken` programs, a name, a shell script and whether it
/// comes to have the flight: the first program flies on after each, and can
/// still be asked for one that works.
fn stays(name: &str, broken_ones: &[(&str, &str, bool)]) {
    let flying = Flying::start(name);
    let first = flying.first.id();
    for &(what, script, held) in broken_ones {
        let before = flying.said().len();
        let answer = flying.ask(&broken(&flying.dir, script));
        assert!(answer.last().unwrap().starts_with("failed: "), "{what}: {answer:?}");
        flying.flies_on(first);
        let said = &flying.said()[before..];
        assert!(said.iter().all(|s| s.0 == first), "{what}");
        let count = |word: &str| said.iter().filter(|s| s.1 == word).count();
        assert_eq!((count("held"), count("released")), (usize::from(held), usize::from(held)), "{what}");
    }
    let answer = flying.ask(&flier());
    assert!(answer.last().unwrap().starts_with("swapped in "), "{answer:?}");
}

#[test]
fn a_new_program_that_does_not_load_leaves_the_flight_where_it_is() {
    stays(
        "loads",
        &[
            ("ends at once", "exit 1", false),
            ("says why", "echo 'failed no GPU'; exec sleep 100", false),
            ("says nothing of sense", "head -c 100000 /dev/urandom; echo", false),
        ],
    );
}

#[test]
fn a_new_program_that_does_not_draw_leaves_the_flight_where_it_is() {
    stays(
        "draws",
        &[
            ("ends with the flight", "echo ready; while read -r word rest; do [ \"$word\" = take ] && exit 1; done", true),
            ("never draws", "echo ready; exec sleep 100", true),
        ],
    );
}

#[test]
fn a_program_that_is_not_there_leaves_the_flight_where_it_is() {
    let flying = Flying::start("none");
    let answer = flying.ask(Path::new("/nowhere/ezfs-native"));
    assert!(answer.last().unwrap().starts_with("failed: "), "{answer:?}");
    flying.flies_on(flying.first.id());
}
