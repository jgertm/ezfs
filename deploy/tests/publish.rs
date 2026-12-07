//! Publishing, end to end, against the stand-in: a small site laid out
//! by the release step itself, published, published again with a tile
//! changed (only that tile goes up; the build before keeps its objects),
//! and again (the oldest build's objects go), rolled back, and checked
//! when the bucket has lost an object; and telemetry pulled down into
//! the server's files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use deploy::host::{DirHost, Host};
use deploy::publish::{self, Publishing, Served, StandIn};
use deploy::release::{Release, object_key, sha256_hex};
use deploy::store::{Bucket, DirBucket, Meta, Put};
use serde_json::json;

fn tmp() -> PathBuf {
    PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel"))
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A tar of one file, as the site's tars are.
fn tar(path: &str, content: &[u8]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(content.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder.append_data(&mut header, path, content).unwrap();
    builder.into_inner().unwrap()
}

const PAGE: &str = "<!doctype html><meta name=\"ezfs-data\" content=\"\"><script type=\"module\">start();</script>";

/// Lays out version `n` of a small site, with the tool as the build
/// runs it: the page's -c opt code, an index, a tile in a tar.
fn release(site: &Path, n: u32) -> (Release, PathBuf) {
    write(&site.join("app/opt/app.js"), b"code");
    write(&site.join("app/opt/app_bg.wasm"), b"\0asm");
    write(&site.join("app/app/app.js"), b"development code");
    write(&site.join("assets/terrain/terrain.json"), br#"{"format": 3, "sets": []}"#);
    write(&site.join("assets/land/land.json"), br#"{"format": 3, "sets": []}"#);
    write(&site.join("assets/sky/atmosphere.json"), format!("{{\"n\": {n}}}").as_bytes());
    write(&site.join("web/tiles.tar"), &tar("assets/terrain/0/0.ter", format!("tile {n}").as_bytes()));
    let out = tmp().join(format!("release-{n}"));
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).unwrap();
    write(&out.join("index.html"), PAGE.as_bytes());
    write(&out.join("build.txt"), format!("build{n:011}\n").as_bytes());
    write(&out.join("robots.txt"), b"User-agent: *\n");
    let files: Vec<serde_json::Value> = ["app/opt/app.js", "app/opt/app_bg.wasm", "app/app/app.js", "assets/land/land.json", "assets/sky/atmosphere.json", "assets/terrain/terrain.json"]
        .iter()
        .map(|f| json!({"short": f, "src": site.join(f)}))
        .collect();
    let inputs = json!({
        "files": files,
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
    (serde_json::from_slice(&fs::read(out.join("release.json")).unwrap()).unwrap(), out.join("apex"))
}

fn publish(site: &Path, release: &Release, apex: &Path, bucket: &DirBucket, host: &DirHost, state: &Path) -> publish::Deployment {
    let p = Publishing {
        release,
        site,
        apex,
        script: "export default {}",
        telemetry_bucket: "telemetry",
        commit: "0123".into(),
        dirty: false,
        keep: 2,
        check_objects: None,
        state,
    };
    publish::publish(&p, bucket, host, &StandIn { host, bucket }).unwrap()
}

#[test]
fn a_release_goes_up_only_what_changed_and_comes_back() {
    let site = tmp().join("site");
    let stand_in = tmp().join("stand-in");
    let bucket = DirBucket { root: stand_in.join("r2/data") };
    let host = DirHost { root: stand_in.join("worker") };
    let state = stand_in.join("state");

    let (one, apex) = release(&site, 1);
    // The release: the -c opt code at the page's address, the
    // development code left out, the page told its data origin, and
    // every file an object named by its digest.
    let assets: Vec<&str> = one.assets.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(assets, ["app/app/app.js", "app/app/app_bg.wasm", "assets/land/land.json", "assets/sky/atmosphere.json", "assets/terrain/terrain.json", "index.html", "robots.txt", "web/build.txt", "web/index.html"]);
    assert_eq!(fs::read(apex.join("app/app/app.js")).unwrap(), b"code");
    assert!(fs::read_to_string(apex.join("index.html")).unwrap().contains("content=\"https://data.example\""));
    let headers = fs::read_to_string(apex.join("_headers")).unwrap();
    assert!(headers.contains("X-Ezfs-Build: build00000000001"), "{headers}");
    assert!(headers.contains("connect-src 'self' https://data.example"), "{headers}");
    assert!(headers.contains("/app/app/app_bg.wasm\n  X-Uncompressed-Length: 4\n"), "{headers}");
    let tile = object_key("assets/terrain/0/0.ter", &sha256_hex(b"tile 1"));
    assert!(one.objects.iter().any(|o| o.path == tile), "{:?}", one.objects);

    let first = publish(&site, &one, &apex, &bucket, &host, &state);
    let after_one = bucket.list("").unwrap();
    assert_eq!(bucket.get(&[tile.clone()]).unwrap()[0].as_deref(), Some(&b"tile 1"[..]));

    // A tile and the atmosphere changed: they go up, the
    // first build's stay for its pages.
    let (two, apex) = release(&site, 2);
    let second = publish(&site, &two, &apex, &bucket, &host, &state);
    assert_ne!(first.version, second.version);
    let after_two = bucket.list("").unwrap();
    let added: Vec<&String> = after_two.iter().filter(|k| !after_one.contains(k)).collect();
    // The tile, the index and the build's manifest; the page's code is
    // the same bytes, the same object.
    assert_eq!(added.len(), 3, "{added:?}");
    assert!(after_two.contains(&tile), "the first build's tile is kept");

    // A third: the first build's objects go, the second's stay.
    let (three, apex) = release(&site, 3);
    publish(&site, &three, &apex, &bucket, &host, &state);
    let after_three = bucket.list("").unwrap();
    assert!(!after_three.contains(&tile), "the first build's tile is gone");
    assert!(after_three.contains(&object_key("assets/terrain/0/0.ter", &sha256_hex(b"tile 2"))));

    // The third published again, as after a publish that failed late:
    // a second list for the same build. The second build is still the
    // one before it, and its objects stay; of the third's two lists the
    // earlier, which names nothing the later does not, goes.
    let third = bucket.list(publish::MANIFESTS).unwrap().into_iter().find(|k| k.ends_with("-build00000000003.json")).unwrap();
    let again = format!("{}{:012}-build00000000003.json", publish::MANIFESTS, publish::now() + 1);
    let list = bucket.get(&[third.clone()]).unwrap().remove(0).unwrap();
    bucket.put(&[Put { key: again.clone(), bytes: list, meta: Meta { content_type: "application/json".into(), cache_control: "no-store".into() } }]).unwrap();
    assert_eq!(publish::collect(&bucket, 2), Ok(1));
    let after_again = bucket.list("").unwrap();
    assert!(after_again.contains(&object_key("assets/terrain/0/0.ter", &sha256_hex(b"tile 2"))), "the second build's tile is kept");
    assert!(after_again.contains(&again) && !after_again.contains(&third), "{after_again:?}");

    // Rolled back: the second build is live.
    let back = publish::roll_back(&state, &host, &StandIn { host: &host, bucket: &bucket }).unwrap();
    assert_eq!(back.build, "build00000000002");
    assert_eq!(host.live().unwrap().as_deref(), Some(second.version.as_str()));
    assert_eq!(fs::read_to_string(DirHost::live_assets(&host.root).unwrap().join("web/build.txt")).unwrap(), "build00000000002\n");

    // A release from before the rename to ezfs names its build in
    // `X-Flightsim-Build`; a rollback to one finds it all the same.
    let live = DirHost::live_assets(&host.root).unwrap().join("_headers");
    let renamed = fs::read_to_string(&live).unwrap();
    fs::write(&live, renamed.replace("X-Ezfs-Build", "X-Flightsim-Build")).unwrap();
    assert_eq!(StandIn { host: &host, bucket: &bucket }.build().unwrap().as_deref(), Some("build00000000002"));
    fs::write(&live, renamed).unwrap();

    // A bucket that has lost an object is found out.
    let lost = two.objects[0].path.clone();
    bucket.delete(&[lost.clone()]).unwrap();
    let wrong = publish::check(&StandIn { host: &host, bucket: &bucket }, &two, None).unwrap();
    assert_eq!(wrong, [format!("object {lost}: missing")]);
}

#[test]
fn telemetry_is_pulled_into_the_servers_files() {
    let bucket = DirBucket { root: tmp().join("telemetry-bucket") };
    let session = telemetry::session_id("a start");
    let record = |n: u64| {
        let body = if n == 0 { telemetry::Body::Start(telemetry::Start::default()) } else { telemetry::Body::Second(telemetry::Second::default()) };
        telemetry::Record { format: telemetry::FORMAT, session: session.clone(), started: 1_795_958_495_123.0, n, time: n as f64 * 1000.0, body }
    };
    let meta = Meta { content_type: "application/json".into(), cache_control: "no-store".into() };
    let mut puts: Vec<Put> = [2, 0, 1]
        .iter()
        .map(|&n| Put { key: format!("t/{session}/{n:08}"), bytes: serde_json::to_vec(&record(n)).unwrap(), meta: meta.clone() })
        .collect();
    puts.push(Put { key: format!("t/{session}/00000003"), bytes: b"{\"not\": \"a record\"}".to_vec(), meta: meta.clone() });
    bucket.put(&puts).unwrap();
    let dir = tmp().join("telemetry");
    let (kept, dropped) = publish::pull_telemetry(&bucket, &dir, false).unwrap();
    assert_eq!((kept, dropped), (3, 1));
    let file = dir.join(telemetry::file_name(1_795_958_495_123.0, &session));
    let lines: Vec<telemetry::Record> = fs::read_to_string(&file).unwrap().lines().map(|l| telemetry::Record::from_json(l).unwrap()).collect();
    assert_eq!(lines.iter().map(|r| r.n).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(lines[0], record(0));
    assert!(bucket.list("t/").unwrap().is_empty(), "pulled records leave the bucket");
}
