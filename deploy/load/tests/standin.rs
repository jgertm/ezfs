//! The load generator against the stand-in, no network: a small site
//! laid out by the release step itself, served by `//deploy:serve` as
//! Cloudflare would (static assets with their headers, the data origin
//! with CORS), flown by three players from a small recording; and a run
//! against a site that is not this machine's refused, before anything
//! is sent, when its estimate is over the day's budget.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn tmp() -> PathBuf {
    PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel"))
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn tar(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, content) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, path, content.as_slice()).unwrap();
    }
    builder.into_inner().unwrap()
}

const PAGE: &str = "<!doctype html><meta name=\"ezfs-data\" content=\"\"><meta name=\"ezfs-commit\" content=\"\"><script type=\"module\">start();</script>";

/// A small site, laid out: its release.json.
fn release(site: &Path) -> Value {
    let files = [
        ("app/opt/app.js", b"code".to_vec()),
        ("app/opt/app_bg.wasm", vec![7; 50_000]),
        ("assets/terrain/terrain.json", br#"{"format": 3, "sets": []}"#.to_vec()),
        ("assets/land/land.json", br#"{"format": 3, "sets": []}"#.to_vec()),
        ("assets/sky/atmosphere.json", b"{}".to_vec()),
        ("web/commit.txt", b"0123abcde\n".to_vec()),
        ("web/manifest.webmanifest", b"{}".to_vec()),
        ("web/sound.js", b"sound".to_vec()),
        ("web/sound-worklet.js", b"worklet".to_vec()),
        ("sound/sound.wasm", b"\0asm".to_vec()),
    ];
    for (path, bytes) in &files {
        write(&site.join(path), bytes);
    }
    write(&site.join("web/tiles.tar"), &tar(&[("assets/terrain/0/0.ter", vec![1; 30_000]), ("assets/terrain/0/1.ter", vec![2; 20_000])]));
    let out = tmp().join("release");
    write(&out.join("index.html"), PAGE.as_bytes());
    write(&out.join("build.txt"), b"build0000000001\n");
    write(&out.join("robots.txt"), b"User-agent: *\n");
    let inputs = json!({
        "files": files.iter().map(|(f, _)| json!({"short": f, "src": site.join(f)})).collect::<Vec<_>>(),
        "tars": [{"short": "web/tiles.tar", "src": site.join("web/tiles.tar")}],
    });
    write(&out.join("inputs.json"), inputs.to_string().as_bytes());
    let status = Command::new(std::env::var("LAY_OUT").unwrap())
        .args(["release", "--data-origin", "https://data.example", "--max-assets", "100"])
        .arg("--inputs").arg(out.join("inputs.json"))
        .arg("--index").arg(out.join("index.html"))
        .arg("--build").arg(out.join("build.txt"))
        .arg("--robots").arg(out.join("robots.txt"))
        .arg("--apex").arg(out.join("apex"))
        .arg("--out").arg(out.join("release.json"))
        .status()
        .unwrap();
    assert!(status.success());
    serde_json::from_slice(&fs::read(out.join("release.json")).unwrap()).unwrap()
}

/// The stand-in, and its two ports.
fn serve(site: &Path) -> (std::process::Child, u16, u16) {
    let mut child = Command::new(std::env::var("SERVE").unwrap())
        .args(["0", "--address", "127.0.0.1", "--data-port", "0"])
        .arg("--release").arg(tmp().join("release/release.json"))
        .arg("--site").arg(site)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    // "ezfs at http://localhost:<port>/ (the release <b>, its data on port <port>)"
    let port = line.split("localhost:").nth(1).and_then(|r| r.split('/').next()).and_then(|p| p.parse().ok()).expect(&line);
    let data = line.trim().trim_end_matches(')').rsplit(' ').next().and_then(|p| p.parse().ok()).expect(&line);
    (child, port, data)
}

fn load(args: &[&str]) -> std::process::Output {
    let out = Command::new(std::env::var("LOAD").unwrap()).args(args).output().unwrap();
    println!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    out
}

#[test]
fn players_fly_the_recording_against_the_stand_in_and_a_run_over_budget_is_refused() {
    let site = tmp().join("site");
    let release = release(&site);
    let key = |file: &str| release["objects"].as_array().unwrap().iter().map(|o| o["path"].as_str().unwrap()).find(|k| k.ends_with(file)).unwrap().to_string();
    let (tile0, tile1) = (key("0/0.ter"), key("0/1.ter"));
    let v = |k: &str| format!("/{}?v={}", k.split_once('/').unwrap().1, k.split_once('/').unwrap().0);
    // What a page asked //server:opt for: three of the first load, one in flight.
    let recording = json!({"settled": 5, "entries": [
        ["/web/sound.js?build=old", 0.1, 5, 5],
        ["/app/opt/app.js?build=old", 0.1, 4, 4],
        ["/app/opt/app_bg.wasm?build=old", 0.2, 50000, 50000],
        ["/assets/sky/atmosphere.json", 0.2, 2, 2],
        [v(&tile0), 0.3, 30000, 30000],
        [v(&tile1), 1.0, 20000, 20000],
    ]});
    let recording_file = tmp().join("fetches.json");
    write(&recording_file, recording.to_string().as_bytes());
    let (mut server, port, data) = serve(&site);
    let report = tmp().join("report.json");
    let ledger = tmp().join("ledger.jsonl");
    let (site_origin, data_origin) = (format!("http://localhost:{port}"), format!("http://localhost:{data}"));
    let out = load(&[
        "fly", "--players", "3", "--ramp", "0.5", "--minutes", "1", "--max-mbps", "0",
        "--site", &site_origin, "--data", &data_origin,
        "--recording", recording_file.to_str().unwrap(),
        "--out", report.to_str().unwrap(), "--ledger", ledger.to_str().unwrap(),
    ]);
    server.kill().unwrap();
    assert!(out.status.success());
    let r: Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    let s = &r["summary"];
    // Each: the page, the manifest, six recorded, the sound's two.
    assert_eq!(s["requests"], 30);
    assert_eq!(s["players"], 3);
    assert_eq!(s["errors"], 0);
    assert_eq!(r["build"], "build0000000001", "the build the stand-in serves, not the recording's");
    for kind in ["page", "code", "named", "object"] {
        let k = &s["by_kind"][kind];
        assert_eq!(k["statuses"].as_object().unwrap().keys().collect::<Vec<_>>(), ["200"], "{kind}: {k}");
    }
    assert_eq!(s["by_kind"]["object"]["requests"], 6);
    assert_eq!(s["by_kind"]["object"]["bytes"], 3 * 50_000);
    // The Worker's script would have run for the manifest, the code
    // and the sound's: six a player.
    assert_eq!(s["by_kind"]["code"]["requests"], 18);
    assert_eq!(s["consumed"]["worker_requests"], 18.0);
    assert_eq!(s["first_load"]["n"], 3);
    let samples = r["samples"].as_array().unwrap();
    assert!(samples.iter().any(|x| x["path"] == "/app/app/app_bg.wasm?build=build0000000001"));
    assert!(!ledger.exists(), "the stand-in is not budgeted");

    // A run of the live site's size, refused before anything is sent:
    // the hosts do not exist, and nothing is asked of them.
    let out = load(&[
        "start", "--players", "5000",
        "--site", "https://ezfs.invalid", "--data", "https://data.ezfs.invalid",
        "--recording", recording_file.to_str().unwrap(),
        "--ledger", ledger.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("over the day's budget") && said.contains("Worker requests"), "{said}");
    assert!(!ledger.exists(), "a refused run is not written down");
}
