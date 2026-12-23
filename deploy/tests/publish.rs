//! Publishing, end to end, against the stand-in: a small site laid out
//! by the release step itself, published, published again with a tile
//! changed (only that tile goes up; the build before keeps its objects),
//! and again (the oldest build's objects go), rolled back, and checked
//! when the bucket has lost an object; the check of only what no
//! verified deployment served; publishes that end early, and
//! the sweep after them; a site that takes a moment to serve the
//! release; puts that R2 answers with a 5xx, sent again; and telemetry
//! pulled down into the server's files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deploy::host::{DirHost, Host};
use deploy::publish::{self, Publishing, Served, Settle, StandIn};
use deploy::release::{Release, object_key, sha256_hex};
use deploy::store::{Bucket, DirBucket, Listed, Meta, Put, R2Bucket};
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

const PAGE: &str = "<!doctype html><meta name=\"ezfs-data\" content=\"\"><meta name=\"ezfs-commit\" content=\"\"><script type=\"module\">start();</script>";

/// Lays out version `n` of a small site, with the tool as the build
/// runs it: the page's -c opt code, an index, a tile in a tar.
fn release(site: &Path, n: u32) -> (Release, PathBuf) {
    write(&site.join("app/opt/app.js"), b"code");
    write(&site.join("app/opt/app_bg.wasm"), b"\0asm");
    write(&site.join("app/app/app.js"), b"development code");
    write(&site.join("assets/terrain/terrain.json"), br#"{"format": 3, "sets": []}"#);
    write(&site.join("assets/land/land.json"), br#"{"format": 3, "sets": []}"#);
    write(&site.join("assets/sky/atmosphere.json"), format!("{{\"n\": {n}}}").as_bytes());
    write(&site.join("web/commit.txt"), format!("commit{n}\n").as_bytes());
    write(&site.join("web/tiles.tar"), &tar("assets/terrain/0/0.ter", format!("tile {n}").as_bytes()));
    // Beside the site: each test lays out its own.
    let out = site.with_file_name(format!("release-{n}"));
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).unwrap();
    write(&out.join("index.html"), PAGE.as_bytes());
    write(&out.join("build.txt"), format!("build{n:011}\n").as_bytes());
    write(&out.join("robots.txt"), b"User-agent: *\n");
    let files: Vec<serde_json::Value> = ["app/opt/app.js", "app/opt/app_bg.wasm", "app/app/app.js", "assets/land/land.json", "assets/sky/atmosphere.json", "assets/terrain/terrain.json", "web/commit.txt"]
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

/// The stand-in bucket, which a publish may not list, and which can be
/// made to fail as a publish that ends early finds it: at a put of a
/// key under `no_put`, or at any delete of an object (not a manifest).
struct Watched<'a> {
    bucket: &'a DirBucket,
    no_put: &'a str,
    no_delete: bool,
}

impl<'a> Watched<'a> {
    fn whole(bucket: &'a DirBucket) -> Watched<'a> {
        Watched { bucket, no_put: "\0", no_delete: false }
    }
}

impl Bucket for Watched<'_> {
    fn describe(&self) -> String {
        self.bucket.describe()
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
        // The builds' lists and the deployments' records: a few keys each.
        if prefix != publish::MANIFESTS && prefix != publish::DEPLOYMENTS {
            return Err(format!("a publish listed the bucket under {prefix:?}"));
        }
        self.bucket.list(prefix)
    }

    fn list_all(&self) -> Result<Vec<Listed>, String> {
        Err("a publish listed the whole bucket".into())
    }

    fn put(&self, objects: &[Put]) -> Result<(), String> {
        match objects.iter().find(|o| o.key.starts_with(self.no_put)) {
            Some(object) => Err(format!("{}: the put failed", object.key)),
            None => self.bucket.put(objects),
        }
    }

    fn get(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.bucket.get(keys)
    }

    fn delete(&self, keys: &[String]) -> Result<(), String> {
        match keys.iter().find(|key| self.no_delete && !key.starts_with(publish::MANIFESTS)) {
            Some(key) => Err(format!("{key}: the delete failed")),
            None => self.bucket.delete(keys),
        }
    }
}

/// A site that serves none of its objects the first `absent` times it
/// is asked for any, as an edge that has not yet taken the deployment;
/// or, with `fails`, that is not reached for them those times.
struct Late<'a> {
    site: StandIn<'a>,
    absent: AtomicUsize,
    asked: AtomicUsize,
    fails: bool,
}

impl Served for Late<'_> {
    fn describe(&self) -> String {
        self.site.describe()
    }

    fn build(&self) -> Result<Option<String>, String> {
        self.site.build()
    }

    fn assets(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.site.assets(paths)
    }

    fn objects(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if self.absent.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
            return if self.fails { Err("Connection timed out after 20001 ms".into()) } else { Ok(keys.iter().map(|_| None).collect()) };
        }
        self.site.objects(keys)
    }
}

fn publishing<'a>(site: &'a Path, release: &'a Release, apex: &'a Path, state: &'a Path) -> Publishing<'a> {
    Publishing {
        release,
        site,
        apex,
        script: "export default {}",
        telemetry_bucket: "telemetry",
        commit: "0123".into(),
        dirty: false,
        keep: 2,
        check_objects: None,
        check_all: false,
        list: false,
        // A site that differs is looked at again at once here, for a
        // third of a second at most.
        settle: Settle { wait: Duration::from_millis(300), poll: Duration::from_millis(5), again: Duration::from_millis(20) },
        state,
    }
}

/// Publishes to the stand-in, through a bucket that fails if the
/// publish lists it.
fn publish(site: &Path, release: &Release, apex: &Path, bucket: &DirBucket, host: &DirHost, state: &Path) -> publish::Deployment {
    publish::publish(&publishing(site, release, apex, state), &Watched::whole(bucket), host, &StandIn { host, bucket }).unwrap()
}

/// The whole of the bucket compared with the kept builds' lists, with
/// nothing spared for being young and nothing removed.
fn swept(bucket: &DirBucket, state: &Path) -> publish::Swept {
    publish::sweep(bucket, state, 2, Duration::ZERO, false).unwrap()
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
    assert!(fs::read_to_string(apex.join("index.html")).unwrap().contains("<meta name=\"ezfs-commit\" content=\"commit1\">"));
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
    // The tile, the index, the build's manifest and the record of its
    // deployment; the page's code is the same bytes, the same object.
    assert_eq!(added.len(), 4, "{added:?}");
    assert_eq!(added.iter().filter(|k| k.starts_with(publish::DEPLOYMENTS)).count(), 1, "{added:?}");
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
    let third = bucket.list(publish::MANIFESTS).unwrap().into_iter().find(|k| k.ends_with("-build00000000003.json.gz")).unwrap();
    let again = publish::manifest_key(publish::now() + 1, "build00000000003");
    let list = bucket.get(&[third.clone()]).unwrap().remove(0).unwrap();
    bucket.put(&[Put { key: again.clone(), bytes: list, meta: Meta { content_type: "application/json".into(), cache_control: "no-store".into() } }]).unwrap();
    assert_eq!(publish::collect(&Watched::whole(&bucket), &state, 2).map(|c| c.lists + c.objects), Ok(1));
    let after_again = bucket.list("").unwrap();
    assert!(after_again.contains(&object_key("assets/terrain/0/0.ter", &sha256_hex(b"tile 2"))), "the second build's tile is kept");
    assert!(after_again.contains(&again) && !after_again.contains(&third), "{after_again:?}");

    // Rolled back: the second build is live.
    let back = publish::roll_back(&bucket, &host, &StandIn { host: &host, bucket: &bucket }).unwrap();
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

    // A bucket that has lost an object is found out: by the check of
    // what is served, and by the sweep, which compares the bucket with
    // the lists a publish goes by. The roll back added its record.
    assert_eq!(swept(&bucket, &state), publish::Swept { listed: after_again.len() + 1, ..Default::default() });
    let lost = two.objects[0].path.clone();
    bucket.delete(&[lost.clone()]).unwrap();
    let looked = publish::check(&StandIn { host: &host, bucket: &bucket }, &two, None);
    assert_eq!(looked, publish::Looked { wrong: vec![format!("object {lost}: missing")], unreached: vec![] });
    assert_eq!(swept(&bucket, &state).missing, [lost.clone()]);
    // A publish goes by the lists, which name it: it is not put again.
    // Told to check every file, it finds the site without it, and the
    // version before goes back.
    let (two, apex) = release(&site, 2);
    let live = host.live().unwrap();
    let all = Publishing { check_all: true, ..publishing(&site, &two, &apex, &state) };
    let failed = publish::publish(&all, &Watched::whole(&bucket), &host, &StandIn { host: &host, bucket: &bucket }).unwrap_err();
    assert!(failed.contains(&format!("object {lost}: missing")) && failed.contains("rolled back"), "{failed}");
    assert_eq!(host.live().unwrap(), live);
    // Told to list the bucket, it puts what is not there.
    let listing = Publishing { list: true, ..publishing(&site, &two, &apex, &state) };
    publish::publish(&listing, &bucket, &host, &StandIn { host: &host, bucket: &bucket }).unwrap();
    assert_eq!(swept(&bucket, &state).missing, [""; 0]);
}

/// A publish checks on the live site only the files that no verified
/// deployment served: the objects it put and the assets that changed.
/// One served before and lost since is the sweep's, or `check_all`'s.
#[test]
fn a_publish_checks_only_what_no_verified_deployment_served() {
    let site = tmp().join("fresh/site");
    let stand_in = tmp().join("fresh/stand-in");
    let bucket = DirBucket { root: stand_in.join("r2/data") };
    let host = DirHost { root: stand_in.join("worker") };
    let state = stand_in.join("state");
    let (one, apex) = release(&site, 1);
    let first = publish(&site, &one, &apex, &bucket, &host, &state);
    let all = |r: &Release| publish::Fresh { assets: r.assets.iter().map(|a| a.path.clone()).collect(), objects: r.objects.iter().map(|o| o.path.clone()).collect() };
    assert_eq!(first.fresh, Some(all(&one)), "the first checks every file");

    let (two, apex) = release(&site, 2);
    let changed = |a: &[deploy::release::Entry], b: &[deploy::release::Entry]| -> Vec<String> {
        b.iter().filter(|e| !a.iter().any(|f| f.path == e.path && f.sha256 == e.sha256)).map(|e| e.path.clone()).collect()
    };
    let second = publish(&site, &two, &apex, &bucket, &host, &state);
    let fresh = second.fresh.clone().unwrap();
    assert_eq!(fresh, publish::Fresh { assets: changed(&one.assets, &two.assets), objects: changed(&one.objects, &two.objects) });
    assert!(!fresh.objects.is_empty() && fresh.objects.len() < two.objects.len(), "{fresh:?}");
    assert!(fresh.assets.contains(&"web/build.txt".to_string()) && fresh.assets.len() < two.assets.len(), "{fresh:?}");

    // An object served before and lost since is not looked at again.
    let (three, apex) = release(&site, 3);
    let old = three.objects.iter().find(|o| two.objects.iter().any(|t| t.path == o.path)).unwrap().path.clone();
    bucket.delete(&[old.clone()]).unwrap();
    let third = publish(&site, &three, &apex, &bucket, &host, &state);
    assert!(!third.fresh.unwrap().objects.contains(&old));
    // Told to check every file, it finds it, and the version before
    // goes back.
    let (three, apex) = release(&site, 3);
    let live = host.live().unwrap();
    let everything = Publishing { check_all: true, ..publishing(&site, &three, &apex, &state) };
    let failed = publish::publish(&everything, &Watched::whole(&bucket), &host, &StandIn { host: &host, bucket: &bucket }).unwrap_err();
    assert!(failed.contains(&format!("object {old}: missing")) && failed.contains("rolled back"), "{failed}");
    assert_eq!(host.live().unwrap(), live);
    // Told to list the bucket, it puts the object again, and looks at it.
    let listing = Publishing { list: true, ..publishing(&site, &three, &apex, &state) };
    let again = publish::publish(&listing, &bucket, &host, &StandIn { host: &host, bucket: &bucket }).unwrap();
    assert!(again.fresh.unwrap().objects.contains(&old));

    // A deployment checked by a sample, or not reached, vouches for
    // nothing: the next publish looks at its files again.
    let (four, apex) = release(&site, 4);
    let sampled = Publishing { check_objects: Some(1), ..publishing(&site, &four, &apex, &state) };
    publish::publish(&sampled, &Watched::whole(&bucket), &host, &StandIn { host: &host, bucket: &bucket }).unwrap();
    let again = publish(&site, &four, &apex, &bucket, &host, &state);
    let four_new = changed(&three.objects, &four.objects);
    assert!(!four_new.is_empty() && four_new.iter().all(|k| again.fresh.as_ref().unwrap().objects.contains(k)), "{:?}", again.fresh);
    // Checked whole, it does: the same build published once more
    // looks at nothing new.
    let once_more = publish(&site, &four, &apex, &bucket, &host, &state);
    assert_eq!(once_more.fresh.unwrap().objects, [""; 0]);
}

/// Publishes that end early leave the bucket with everything the kept
/// builds name, and what they leave besides is what the sweep finds.
#[test]
fn a_publish_that_ends_early_loses_nothing_and_its_leavings_are_swept() {
    let site = tmp().join("early/site");
    let stand_in = tmp().join("early/stand-in");
    let bucket = DirBucket { root: stand_in.join("r2/data") };
    let host = DirHost { root: stand_in.join("worker") };
    let state = stand_in.join("state");
    let served = StandIn { host: &host, bucket: &bucket };
    let (one, apex) = release(&site, 1);
    publish(&site, &one, &apex, &bucket, &host, &state);
    let after_one = bucket.list("").unwrap();

    // The second ends when its list of objects is to be written: its
    // objects are there, no list names them, the first is still live.
    let (two, apex) = release(&site, 2);
    let no_list = Watched { no_put: publish::MANIFESTS, ..Watched::whole(&bucket) };
    let failed = publish::publish(&publishing(&site, &two, &apex, &state), &no_list, &host, &served).unwrap_err();
    assert!(failed.contains("the put failed"), "{failed}");
    assert_eq!(served.build().unwrap().as_deref(), Some("build00000000001"));
    let tile_two = object_key("assets/terrain/0/0.ter", &sha256_hex(b"tile 2"));
    let found = swept(&bucket, &state);
    assert_eq!((found.strays.len(), found.missing.len()), (2, 0), "{found:?}");
    assert!(found.strays.contains(&tile_two), "{found:?}");
    // Put a moment ago, they are what a publish under way looks like,
    // and a sweep that spares the young leaves them.
    let sparing = publish::sweep(&bucket, &state, 2, Duration::from_secs(3600), true).unwrap();
    assert_eq!((sparing.strays.len(), sparing.young, sparing.removed), (0, 2, 0));
    // Made again, it puts them again, names them and records itself.
    publish(&site, &two, &apex, &bucket, &host, &state);
    assert_eq!(swept(&bucket, &state), publish::Swept { listed: after_one.len() + 4, ..Default::default() });

    // The third ends while it removes the first build's objects: the
    // first's list went before them, so no list names what is gone.
    let (three, apex) = release(&site, 3);
    let no_delete = Watched { no_delete: true, ..Watched::whole(&bucket) };
    let failed = publish::publish(&publishing(&site, &three, &apex, &state), &no_delete, &host, &served).unwrap_err();
    assert!(failed.contains("the delete failed"), "{failed}");
    assert_eq!(served.build().unwrap().as_deref(), Some("build00000000003"));
    let tile_one = object_key("assets/terrain/0/0.ter", &sha256_hex(b"tile 1"));
    let manifests = bucket.list(publish::MANIFESTS).unwrap();
    assert!(manifests.iter().all(|m| !m.contains("build00000000001")), "{manifests:?}");
    let found = swept(&bucket, &state);
    assert_eq!(found.missing.len(), 0, "{found:?}");
    assert!(found.strays.contains(&tile_one), "{found:?}");
    // The sweep removes what the publish did not get to.
    let removed = publish::sweep(&bucket, &state, 2, Duration::ZERO, true).unwrap();
    assert_eq!(removed.removed, found.strays.len());
    assert!(!bucket.list("").unwrap().contains(&tile_one));
    assert_eq!(swept(&bucket, &state), publish::Swept { listed: found.listed - found.strays.len(), ..Default::default() });
    // And the second build's pages still find their files.
    assert_eq!(publish::check(&StandIn { host: &host, bucket: &bucket }, &three, None), publish::Looked::default());
    assert!(two.objects.iter().all(|o| bucket.get(&[o.path.clone()]).unwrap()[0].is_some()));
}

/// The edges take a deployment one after another: a site that differs
/// at first and then serves the release is the release, and one that
/// goes on differing is rolled back.
#[test]
fn a_site_that_differs_for_a_moment_is_looked_at_again_before_it_is_rolled_back() {
    let site = tmp().join("late/site");
    let stand_in = tmp().join("late/stand-in");
    let bucket = DirBucket { root: stand_in.join("r2/data") };
    let host = DirHost { root: stand_in.join("worker") };
    let state = stand_in.join("state");
    let (one, apex) = release(&site, 1);
    let first = publish(&site, &one, &apex, &bucket, &host, &state);

    // Twice without its objects, then with them: published.
    let (two, apex) = release(&site, 2);
    let late = Late { site: StandIn { host: &host, bucket: &bucket }, absent: AtomicUsize::new(2), asked: AtomicUsize::new(0), fails: false };
    let second = publish::publish(&publishing(&site, &two, &apex, &state), &Watched::whole(&bucket), &host, &late).unwrap();
    assert_eq!(late.asked.load(Ordering::Relaxed), 3);
    assert_eq!(host.live().unwrap().as_deref(), Some(second.version.as_str()));

    // Never with them: the version before goes back, and the
    // deployment is not recorded.
    let (three, apex) = release(&site, 3);
    let never = Late { site: StandIn { host: &host, bucket: &bucket }, absent: AtomicUsize::new(usize::MAX), asked: AtomicUsize::new(0), fails: false };
    let failed = publish::publish(&publishing(&site, &three, &apex, &state), &Watched::whole(&bucket), &host, &never).unwrap_err();
    assert!(failed.contains("rolled back") && failed.contains("missing"), "{failed}");
    assert!(never.asked.load(Ordering::Relaxed) > 2, "it was looked at again");
    assert_eq!(host.live().unwrap().as_deref(), Some(second.version.as_str()));
    assert_ne!(first.version, second.version);
    assert_eq!(publish::deployments(&bucket).unwrap().len(), 2);
}

/// A request that fails says nothing of the release. A site not reached
/// at first and then reached is the release. One never reached stays
/// live and is recorded as not verified, until a check reaches it.
#[test]
fn a_site_that_is_not_reached_is_asked_again_and_is_not_rolled_back() {
    let site = tmp().join("unreached/site");
    let stand_in = tmp().join("unreached/stand-in");
    let bucket = DirBucket { root: stand_in.join("r2/data") };
    let host = DirHost { root: stand_in.join("worker") };
    let state = stand_in.join("state");
    let (one, apex) = release(&site, 1);
    publish(&site, &one, &apex, &bucket, &host, &state);

    // Twice not reached, then reached: published and verified.
    let (two, apex) = release(&site, 2);
    let late = Late { site: StandIn { host: &host, bucket: &bucket }, absent: AtomicUsize::new(2), asked: AtomicUsize::new(0), fails: true };
    let second = publish::publish(&publishing(&site, &two, &apex, &state), &Watched::whole(&bucket), &host, &late).unwrap();
    assert_eq!(late.asked.load(Ordering::Relaxed), 3);
    assert_eq!(second.unverified, [""; 0]);

    // Never reached: the version stays live, and its record says what
    // was not checked.
    let (three, apex) = release(&site, 3);
    let never = Late { site: StandIn { host: &host, bucket: &bucket }, absent: AtomicUsize::new(usize::MAX), asked: AtomicUsize::new(0), fails: true };
    let third = publish::publish(&publishing(&site, &three, &apex, &state), &Watched::whole(&bucket), &host, &never).unwrap();
    assert!(never.asked.load(Ordering::Relaxed) > 2, "it was asked again");
    assert_eq!(host.live().unwrap().as_deref(), Some(third.version.as_str()));
    assert_eq!(third.unverified.len(), 1, "{:?}", third.unverified);
    assert!(third.unverified[0].contains("objects") && third.unverified[0].contains("timed out"), "{:?}", third.unverified);
    assert_eq!(publish::deployments(&bucket).unwrap().last().unwrap().1.unverified, third.unverified);

    // A check that finds another release does not touch the record.
    let settle = publishing(&site, &three, &apex, &state).settle;
    let reached = StandIn { host: &host, bucket: &bucket };
    assert!(publish::verify(&bucket, &reached, &two, None, false, settle).unwrap_err().contains("recorded last"));
    // A site still not reached stays not verified.
    assert_eq!(publish::verify(&bucket, &never, &three, None, false, settle).unwrap().unverified, third.unverified);
    // Reached, it is verified, and the record says so.
    assert_eq!(publish::verify(&bucket, &reached, &three, None, false, settle).unwrap().unverified, [""; 0]);
    assert_eq!(publish::deployments(&bucket).unwrap().last().unwrap().1.unverified, [""; 0]);
    assert_eq!(publish::deployments(&bucket).unwrap().len(), 3);

    // Reached and found to differ in what the publish was to check, the
    // check says what differs.
    let lost = third.fresh.as_ref().unwrap().objects[0].clone();
    bucket.delete(&[lost]).unwrap();
    assert!(publish::verify(&bucket, &reached, &three, None, false, settle).unwrap_err().contains("missing"));
}

/// Records a machine kept before they went to the bucket move there
/// once, oldest first, without those the bucket already has.
#[test]
fn records_kept_on_a_machine_move_to_the_bucket() {
    let site = tmp().join("import/site");
    let stand_in = tmp().join("import/stand-in");
    let bucket = DirBucket { root: stand_in.join("r2/data") };
    let host = DirHost { root: stand_in.join("worker") };
    let state = stand_in.join("state");
    let (one, apex) = release(&site, 1);
    let published = publish(&site, &one, &apex, &bucket, &host, &state);

    // The same deployment, and one older, as files of the old place.
    let old = state.join("deployments");
    fs::create_dir_all(&old).unwrap();
    let older = publish::Deployment { time: published.time - 100, build: "build00000000000".into(), version: "v0".into(), ..published.clone() };
    fs::write(old.join("00000-1-build00000000000.json"), serde_json::to_vec(&older).unwrap()).unwrap();
    fs::write(old.join("00001-2-build00000000001.json"), serde_json::to_vec(&published).unwrap()).unwrap();

    assert_eq!(publish::import_records(&state, &bucket), Ok(1));
    assert!(!old.exists(), "the old place is empty and gone");
    let builds: Vec<String> = publish::deployments(&bucket).unwrap().into_iter().map(|(_, d)| d.build).collect();
    assert_eq!(builds, ["build00000000000", "build00000000001"]);
    assert_eq!(publish::import_records(&state, &bucket), Ok(0));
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

/// A stand-in for R2's S3 API, for puts only: each `PUT /<bucket>/<key>`
/// goes into a directory bucket, but a put of a key that ends with a
/// fault's suffix first gets the fault's statuses, one to a request, 0
/// for a connection closed with no answer. It counts each fault's
/// requests.
struct S3 {
    port: u16,
    asked: Arc<Mutex<Vec<(String, VecDeque<u16>, usize)>>>,
}

impl S3 {
    fn start(bucket: DirBucket, faults: &[(&str, &[u16])]) -> S3 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(faults.iter().map(|(suffix, statuses)| (suffix.to_string(), statuses.iter().copied().collect(), 0)).collect::<Vec<_>>()));
        let (faults, bucket) = (asked.clone(), Arc::new(bucket));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (stream, faults, bucket) = (stream.unwrap(), faults.clone(), bucket.clone());
                std::thread::spawn(move || S3::answer(stream, &faults, &bucket));
            }
        });
        S3 { port, asked }
    }

    fn answer(mut stream: std::net::TcpStream, faults: &Mutex<Vec<(String, VecDeque<u16>, usize)>>, bucket: &DirBucket) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let path = line.split_whitespace().nth(1).unwrap().to_string();
        let mut headers = vec![];
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
        let header = |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
        if header("expect").is_some() {
            stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
        }
        let mut body = vec![0; header("content-length").map_or(0, |l| l.parse().unwrap())];
        reader.read_exact(&mut body).unwrap();
        let key = path.splitn(3, '/').nth(2).unwrap().to_string();
        let fault = faults.lock().unwrap().iter_mut().find(|(suffix, _, _)| key.ends_with(suffix.as_str())).and_then(|(_, statuses, asked)| {
            *asked += 1;
            statuses.pop_front()
        });
        let (status, answer) = match fault {
            // The connection closes with no answer.
            Some(0) => return,
            Some(status) => (status, format!("<Error><Code>Fault{status}</Code></Error>")),
            None => {
                let meta = Meta { content_type: header("content-type").unwrap(), cache_control: header("cache-control").unwrap() };
                bucket.put(&[Put { key, bytes: body, meta }]).unwrap();
                (200, String::new())
            }
        };
        let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
    }

    /// How many puts of the fault's key it was asked for.
    fn asked(&self, suffix: &str) -> usize {
        self.asked.lock().unwrap().iter().find(|(s, _, _)| s == suffix).unwrap().2
    }
}

/// A bucket that puts through R2's S3 API to `s3`, and does the rest
/// in the directory bucket the stand-in puts into.
struct Through<'a> {
    r2: R2Bucket,
    bucket: &'a DirBucket,
}

impl<'a> Through<'a> {
    fn new(s3: &S3, bucket: &'a DirBucket) -> Through<'a> {
        let r2 = R2Bucket {
            endpoint: format!("http://127.0.0.1:{}", s3.port),
            bucket: "data".into(),
            access_key: "key".into(),
            secret: "secret".into(),
            serial: false,
            // As `store::PAUSES` grows, in a test's time.
            pauses: vec![Duration::from_millis(10), Duration::from_millis(40), Duration::from_millis(160)],
            retried: Default::default(),
        };
        Through { r2, bucket }
    }
}

impl Bucket for Through<'_> {
    fn describe(&self) -> String {
        self.r2.describe()
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
        self.bucket.list(prefix)
    }

    fn list_all(&self) -> Result<Vec<Listed>, String> {
        self.bucket.list_all()
    }

    fn put(&self, objects: &[Put]) -> Result<(), String> {
        self.r2.put(objects)
    }

    fn retries(&self) -> Vec<String> {
        self.r2.retries()
    }

    fn get(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.bucket.get(keys)
    }

    fn delete(&self, keys: &[String]) -> Result<(), String> {
        self.bucket.delete(keys)
    }
}

/// A put that R2 answers with a 5xx, or does not answer, is sent again,
/// alone, up to three times; one it refuses with a 4xx, or that fails a
/// fourth time, fails the publish with its key and what R2 said.
#[test]
fn a_put_that_r2_answers_with_a_5xx_is_sent_again_three_times() {
    const TILE: &str = "assets/terrain/0/0.ter";
    let publish_with = |name: &str, faults: &[(&str, &[u16])]| {
        let root = tmp().join(name);
        let bucket = DirBucket { root: root.join("stand-in/r2/data") };
        let host = DirHost { root: root.join("stand-in/worker") };
        let (one, apex) = release(&root.join("site"), 1);
        let s3 = S3::start(DirBucket { root: bucket.root.clone() }, faults);
        let through = Through::new(&s3, &bucket);
        let state = root.join("stand-in/state");
        let published = publish::publish(&publishing(&root.join("site"), &one, &apex, &state), &through, &host, &StandIn { host: &host, bucket: &bucket });
        (published, through.retries(), s3, bucket)
    };

    // Twice HTTP 503, then 200: the publish succeeds, after two
    // retries of that object alone.
    let (published, retries, s3, bucket) = publish_with("retry-503", &[(TILE, &[503, 503])]);
    published.unwrap();
    assert_eq!(s3.asked(TILE), 3);
    assert_eq!(retries.len(), 2, "{retries:?}");
    let tile = object_key(TILE, &sha256_hex(b"tile 1"));
    assert_eq!(retries[0], format!("putting {tile} into data: HTTP 503, retry 1 of 3"));
    assert_eq!(retries[1], format!("putting {tile} into data: HTTP 503, retry 2 of 3"));
    assert_eq!(bucket.get(&[tile.clone()]).unwrap()[0].as_deref(), Some(&b"tile 1"[..]));

    // A connection closed with no answer is sent again too.
    let (published, retries, s3, _) = publish_with("retry-dropped", &[(TILE, &[0])]);
    published.unwrap();
    assert_eq!((s3.asked(TILE), retries.len()), (2, 1), "{retries:?}");
    assert!(retries[0].ends_with("no answer, retry 1 of 3"), "{retries:?}");

    // HTTP 500 four times: three retries, then the publish fails with
    // the key, the status and R2's answer, and puts no manifest.
    let (published, retries, s3, bucket) = publish_with("retry-500", &[(TILE, &[500, 500, 500, 500])]);
    let failed = published.unwrap_err();
    assert_eq!(s3.asked(TILE), 4);
    assert_eq!(retries.len(), 3, "{retries:?}");
    assert!(failed.contains(&format!("{tile}: HTTP 500 after 3 retries")) && failed.contains("Fault500"), "{failed}");
    assert!(bucket.list(publish::MANIFESTS).unwrap().is_empty());

    // HTTP 403 fails at once.
    let (published, retries, s3, _) = publish_with("retry-403", &[(TILE, &[403])]);
    let failed = published.unwrap_err();
    assert_eq!(s3.asked(TILE), 1);
    assert!(retries.is_empty(), "{retries:?}");
    assert!(failed.contains(&format!("{tile}: HTTP 403)")) && failed.contains("Fault403"), "{failed}");
}
