//! Publishing a release: the data bucket given what it lacks, the
//! Worker deployed, the live site checked against the release, the
//! deployment recorded; a roll back to the deployment before; and the
//! telemetry pulled down. Every remote call is through a `Bucket` or a
//! `Host`, which `--dry-run` makes directories (store.rs, host.rs).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::host::{DirHost, Host, Version};
use crate::release::{Entry, Release, Source, sha256_hex};
use crate::store::{Bucket, DirBucket, Meta, Put};

/// What the Worker runs first for, before the static assets: telemetry,
/// and what the page asks for by its build (worker/worker.js).
pub const RUN_FIRST: [&str; 4] = ["/telemetry", "/app/*", "/web/*", "/sound/*"];
/// Where the bucket keeps each deployed build's list of objects.
pub const MANIFESTS: &str = "_manifests/";
/// An object is the same bytes for good: it is named by them.
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// An object larger than this is put and checked alone, bytes.
pub const LARGE: u64 = 8 << 20;

/// Telemetry: the bucket's rate limits by the client's address.
pub const RECORDS_A_MINUTE: u32 = 300;
pub const SESSIONS_A_MINUTE: u32 = 6;

/// How a release goes up: the Worker's bindings and the assets' settings.
pub fn version<'a>(release: &'a Release, apex: &'a Path, script: &'a str, telemetry_bucket: &str) -> Version<'a> {
    let bindings = json!([
        {"type": "assets", "name": "ASSETS"},
        {"type": "plain_text", "name": "BUILD", "text": release.build},
        {"type": "plain_text", "name": "HEADERS", "text": serde_json::to_string(&release.headers).expect("plain data")},
        {"type": "r2_bucket", "name": "TELEMETRY", "bucket_name": telemetry_bucket},
        {"type": "ratelimit", "name": "RECORDS", "namespace_id": "1001", "simple": {"limit": RECORDS_A_MINUTE, "period": 60}},
        {"type": "ratelimit", "name": "SESSIONS", "namespace_id": "1002", "simple": {"limit": SESSIONS_A_MINUTE, "period": 60}},
    ]);
    let assets_config = json!({
        "html_handling": "auto-trailing-slash",
        "not_found_handling": "none",
        "run_worker_first": RUN_FIRST,
        "_headers": release.headers_file,
    });
    Version { release, apex, script, bindings, assets_config }
}

/// The bytes of a file of the release, from the runfiles (`site`) or
/// the release's `apex/`.
pub fn bytes(entry: &Entry, site: &Path, apex: &Path) -> Result<Vec<u8>, String> {
    let read = |path: PathBuf| fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
    match &entry.source {
        Source::Apex(path) => read(apex.join(path)),
        Source::File(path) => read(site.join(path)),
        Source::Tar(tar, offset, length) => {
            site::read_at(&(std::sync::Arc::new(site.join(tar)), *offset, *length as usize)).map_err(|e| format!("{tar} at {offset}: {e}"))
        }
    }
}

/// One deployment, as recorded here (`<state>/deployments/`) and named
/// by the tag `web-deployed`.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Deployment {
    pub build: String,
    /// The commit it was built from, and whether the tree had changes.
    pub commit: String,
    pub dirty: bool,
    /// When, seconds since 1970.
    pub time: u64,
    /// The Worker's version.
    pub version: String,
    /// The version live before this one.
    pub previous: Option<String>,
    /// For a roll back, the deployment it went back to.
    pub rolled_back_to: Option<String>,
    /// The bucket's list of this build's objects.
    pub manifest: String,
    pub assets: Vec<(String, String)>,
    pub objects: usize,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_secs()
}

/// What `publish` does besides the remote calls: where it records, and
/// what it is told.
pub struct Publishing<'a> {
    pub release: &'a Release,
    pub site: &'a Path,
    pub apex: &'a Path,
    pub script: &'a str,
    pub telemetry_bucket: &'a str,
    pub commit: String,
    pub dirty: bool,
    /// Builds whose objects are kept, this one among them.
    pub keep: usize,
    /// Every object's bytes checked, or this many of them.
    pub check_objects: Option<usize>,
    pub state: &'a Path,
}

/// The header that names the build a site serves, and the one releases
/// made before the project was renamed ezfs (2026-12-05) send: a
/// rollback to one of those must still find its build.
pub const BUILD_HEADERS: [&str; 2] = ["X-Ezfs-Build", "X-Flightsim-Build"];

/// Checks what is served: a file's bytes for each path, or none.
pub trait Served: Sync {
    fn describe(&self) -> String;
    /// The build the site says it serves (`X-Ezfs-Build` of `/`, or a
    /// release's from before the rename: `BUILD_HEADERS`).
    fn build(&self) -> Result<Option<String>, String>;
    fn assets(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, String>;
    fn objects(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String>;
    /// What else a live site is checked for: its Worker's answers.
    fn smoke(&self, _release: &Release) -> Result<Vec<String>, String> {
        Ok(vec![])
    }
}

/// What the stand-in serves: the live version's assets and the bucket's
/// objects.
pub struct StandIn<'a> {
    pub host: &'a DirHost,
    pub bucket: &'a DirBucket,
}

impl Served for StandIn<'_> {
    fn describe(&self) -> String {
        format!("the stand-in {}", self.host.root.parent().unwrap_or(Path::new("")).display())
    }

    fn build(&self) -> Result<Option<String>, String> {
        let headers = fs::read_to_string(DirHost::live_assets(&self.host.root)?.join("_headers")).map_err(|e| e.to_string())?;
        Ok(headers.lines().find_map(|l| BUILD_HEADERS.iter().find_map(|h| l.trim().strip_prefix(h)?.strip_prefix(": "))).map(str::to_string))
    }

    fn assets(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        let dir = DirHost::live_assets(&self.host.root)?;
        Ok(paths.iter().map(|p| fs::read(dir.join(p)).ok()).collect())
    }

    fn objects(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.bucket.get(keys)
    }
}

/// The release's assets that are not what is served.
fn assets_wrong(served: &dyn Served, release: &Release) -> Result<Vec<String>, String> {
    let mut wrong = vec![];
    for chunk in release.assets.chunks(200) {
        let got = served.assets(&chunk.iter().map(|e| e.path.clone()).collect::<Vec<_>>())?;
        for (entry, got) in chunk.iter().zip(got) {
            match got {
                None => wrong.push(format!("asset {}: missing", entry.path)),
                Some(bytes) if sha256_hex(&bytes) != entry.sha256 => wrong.push(format!("asset {}: other bytes", entry.path)),
                Some(_) => {}
            }
        }
    }
    Ok(wrong)
}

/// Compares what is served with the release: every asset, and every
/// object or `check_objects` of them chosen across the list. The
/// differences, none if it is the release.
pub fn check(served: &dyn Served, release: &Release, check_objects: Option<usize>) -> Result<Vec<String>, String> {
    let mut wrong = vec![];
    match served.build()? {
        Some(build) if build == release.build => {}
        other => wrong.push(format!("/ says build {other:?}, the release is {}", release.build)),
    }
    let compare = |entries: &[&Entry], got: Vec<Option<Vec<u8>>>, wrong: &mut Vec<String>, what: &str| {
        for (entry, got) in entries.iter().zip(got) {
            match got {
                None => wrong.push(format!("{what} {}: missing", entry.path)),
                Some(bytes) if sha256_hex(&bytes) != entry.sha256 => wrong.push(format!("{what} {}: other bytes", entry.path)),
                Some(_) => {}
            }
        }
    };
    wrong.extend(assets_wrong(served, release)?);
    // A sample of the site's objects, or all; and every one of the Deck's
    // download, whose parts a Deck checks whole (`deck` in release.rs).
    let step = check_objects.map_or(1, |n| (release.objects.len() / n.max(1)).max(1));
    let deck = |o: &Entry| o.path.split_once('/').is_some_and(|(_, rest)| rest.starts_with(crate::release::DECK));
    let objects: Vec<&Entry> = release.objects.iter().enumerate().filter(|(n, o)| n % step == 0 || deck(o)).map(|(_, o)| o).collect();
    let (large, small): (Vec<&Entry>, Vec<&Entry>) = objects.iter().partition(|o| o.size > LARGE);
    let batches: Vec<&[&Entry]> = small.chunks(200).chain(large.chunks(2)).collect();
    let progress = Progress::new("checked on the live site", objects.len(), 0);
    let results = laps::parallel::map(&batches, |_, chunk| {
        let checked = served.objects(&chunk.iter().map(|e| e.path.clone()).collect::<Vec<_>>()).map(|got| {
            let mut wrong = vec![];
            compare(chunk, got, &mut wrong, "object");
            wrong
        });
        progress.add(chunk.len(), 0);
        checked
    });
    for result in results {
        wrong.extend(result?);
    }
    wrong.extend(served.smoke(release)?);
    Ok(wrong)
}

/// How far a long step is, said every few seconds: how many of its
/// things are done, their bytes, the rate and what is left at it.
pub struct Progress {
    what: &'static str,
    things: u64,
    bytes: u64,
    done: AtomicU64,
    done_bytes: AtomicU64,
    began: Instant,
    said: Mutex<Instant>,
}

/// How often a step says how far it is.
const SAY_EVERY: Duration = Duration::from_secs(5);

impl Progress {
    pub fn new(what: &'static str, things: usize, bytes: u64) -> Progress {
        let now = Instant::now();
        Progress { what, things: things as u64, bytes, done: AtomicU64::new(0), done_bytes: AtomicU64::new(0), began: now, said: Mutex::new(now) }
    }

    /// `things` more are done, of `bytes` bytes.
    pub fn add(&self, things: usize, bytes: u64) {
        let done = self.done.fetch_add(things as u64, Ordering::Relaxed) + things as u64;
        let done_bytes = self.done_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let mut said = self.said.lock().expect("no panic holds it");
        if said.elapsed() < SAY_EVERY && done < self.things {
            return;
        }
        *said = Instant::now();
        println!("{}", line(self.what, done, self.things, done_bytes, self.bytes, self.began.elapsed().as_secs_f64()));
    }
}

/// A line of progress: `done` of `things` after `seconds`.
fn line(what: &str, done: u64, things: u64, done_bytes: u64, bytes: u64, seconds: f64) -> String {
    let rate = done as f64 / seconds.max(1e-3);
    let left = (things.saturating_sub(done)) as f64 / rate.max(1e-9);
    let size = if bytes > 0 { format!(", {:.1} of {:.1} MB", done_bytes as f64 / 1e6, bytes as f64 / 1e6) } else { String::new() };
    let left = if done >= things {
        format!("in {:.0} s", seconds)
    } else if left >= 90.0 {
        format!("about {:.0} min left", left / 60.0)
    } else {
        format!("about {:.0} s left", left)
    };
    format!("{what}: {done} of {things}{size}, {rate:.0} a second, {left}")
}

/// The deployments recorded, oldest first.
pub fn deployments(state: &Path) -> Vec<(PathBuf, Deployment)> {
    let mut found: Vec<(PathBuf, Deployment)> = fs::read_dir(state.join("deployments"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let deployment = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
            Some((path, deployment))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn record(state: &Path, deployment: &Deployment) -> Result<PathBuf, String> {
    let dir = state.join("deployments");
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let n = deployments(state).len();
    let path = dir.join(format!("{n:05}-{}-{}.json", deployment.time, deployment.build));
    fs::write(&path, serde_json::to_vec_pretty(deployment).expect("plain data")).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Uploads what the bucket lacks, deploys the Worker, checks the site,
/// rolls back if it is not the release, removes the objects no kept
/// build names, and records the deployment.
pub fn publish(p: &Publishing, bucket: &dyn Bucket, host: &dyn Host, served: &dyn Served) -> Result<Deployment, String> {
    let release = p.release;
    // 1. The objects the bucket lacks.
    // Each step says how long it took: a publish is minutes, and which
    // step they are in was not known (2026-12-07).
    println!("listing {}", bucket.describe());
    let step = Instant::now();
    let present: BTreeSet<String> = bucket.list("")?.into_iter().collect();
    println!("listed {} objects in {:.0} s", present.len(), step.elapsed().as_secs_f64());
    let missing: Vec<&Entry> = release.objects.iter().filter(|o| !present.contains(&o.path)).collect();
    let bytes_missing: u64 = missing.iter().map(|o| o.size).sum();
    println!("{} of {} objects to put into {} ({:.1} MB)", missing.len(), release.objects.len(), bucket.describe(), bytes_missing as f64 / 1e6);
    // The Deck's chunks, up to 64 MiB each, are put one to a call: a
    // batch is held in memory whole.
    let (large, small): (Vec<&Entry>, Vec<&Entry>) = missing.iter().partition(|o| o.size > LARGE);
    let batches: Vec<&[&Entry]> = small.chunks(64).chain(large.chunks(1)).collect();
    let progress = Progress::new("put", missing.len(), bytes_missing);
    let results = laps::parallel::map(&batches, |_, batch| -> Result<(), String> {
        let puts = batch
            .iter()
            .map(|o| {
                Ok(Put {
                    key: o.path.clone(),
                    bytes: bytes(o, p.site, p.apex)?,
                    meta: Meta { content_type: o.content_type.clone(), cache_control: IMMUTABLE.into() },
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        bucket.put(&puts)?;
        progress.add(batch.len(), batch.iter().map(|o| o.size).sum());
        Ok(())
    });
    results.into_iter().collect::<Result<Vec<()>, String>>()?;
    // This build's list of objects, which keeps them while it is kept.
    let time = now();
    let manifest = format!("{MANIFESTS}{time:012}-{}.json", release.build);
    let keys: Vec<&str> = release.objects.iter().map(|o| o.path.as_str()).collect();
    bucket.put(&[Put {
        key: manifest.clone(),
        bytes: serde_json::to_vec(&json!({"build": release.build, "time": time, "keys": keys})).expect("plain data"),
        meta: Meta { content_type: "application/json".into(), cache_control: "no-store".into() },
    }])?;

    // 2. The Worker: live at once.
    println!("deploying {}", host.describe());
    let step = Instant::now();
    let previous = host.live()?;
    let version = host.deploy(&version(release, p.apex, p.script, p.telemetry_bucket))?;
    println!("{} is live: version {version}, after {:.0} s", host.describe(), step.elapsed().as_secs_f64());

    // 3. What is served is the release, or the version before goes back.
    // A new version takes a moment to be what every edge serves, and
    // the Worker says its build before the assets are the new ones (on
    // 2026-12-07 `/` said the build at once and `app_bg.wasm` was still
    // the old one): the site is checked once it says this build and
    // serves its assets, or as it is after a minute of not.
    let began = Instant::now();
    let arrived = || served.build().ok().flatten().as_deref() == Some(release.build.as_str()) && assets_wrong(served, release).is_ok_and(|wrong| wrong.is_empty());
    while !arrived() && began.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_secs(2));
    }
    println!("checking {} ({:.0} s after the deployment)", served.describe(), began.elapsed().as_secs_f64());
    let mut wrong = check(served, release, p.check_objects)?;
    // Cloudflare's edges take the new version one after another: on
    // 2026-12-07 `/` said the old build again 10 s after it had said the
    // new one, three assets were the old version's and an object just
    // put was not there yet, and a good release was rolled back. What
    // differs is looked at again, for a minute at most; only what still
    // differs then is wrong.
    let differed = Instant::now();
    while !wrong.is_empty() && differed.elapsed() < Duration::from_secs(60) {
        println!("{} differs in {} places {:.0} s after the deployment, {}: looking again", served.describe(), wrong.len(), began.elapsed().as_secs_f64(), wrong[0]);
        std::thread::sleep(Duration::from_secs(15));
        wrong = check(served, release, p.check_objects)?;
    }
    if !wrong.is_empty() {
        let back = match &previous {
            Some(previous) => {
                host.roll_back(previous)?;
                format!("rolled back to version {previous}")
            }
            None => "and there is no version before it to roll back to".into(),
        };
        return Err(format!("{} does not serve the release, {back}:\n  {}", served.describe(), wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n  ")));
    }
    println!("{} serves the release: {} assets and {} objects checked, the Deck's download's among them", served.describe(), release.assets.len(), p.check_objects.unwrap_or(release.objects.len()).min(release.objects.len()));

    // 4. Objects no kept build names go.
    let step = Instant::now();
    let gone = collect(bucket, p.keep)?;
    println!("looked for objects no kept build names in {:.0} s: {gone} removed", step.elapsed().as_secs_f64());

    let deployment = Deployment {
        build: release.build.clone(),
        commit: p.commit.clone(),
        dirty: p.dirty,
        time,
        version,
        previous,
        rolled_back_to: None,
        manifest,
        assets: release.assets.iter().map(|a| (a.path.clone(), a.sha256.clone())).collect(),
        objects: release.objects.len(),
    };
    let path = record(p.state, &deployment)?;
    println!("recorded in {}", path.display());
    Ok(deployment)
}

/// The build a manifest's key says it is of: `_manifests/<time>-<build>.json`.
fn manifest_build(key: &str) -> &str {
    let name = key.strip_prefix(MANIFESTS).unwrap_or(key);
    let build = name.split_once('-').map_or(name, |(_, build)| build);
    build.strip_suffix(".json").unwrap_or(build)
}

/// Removes the objects that none of the newest `keep` builds' manifests
/// names, and the manifests of older builds: a page of a build kept
/// finds every file it asks for by digest. A build published more than
/// once (a publish made again after it failed late, or the same code
/// with other data) has a manifest for each time and counts once:
/// counted by manifest, three publishes of one build left `keep = 3`
/// keeping that build alone. Every manifest of a kept build is read; an
/// earlier one that names nothing the build's newest does not is that
/// publish made again, and goes.
pub fn collect(bucket: &dyn Bucket, keep: usize) -> Result<usize, String> {
    let mut manifests = bucket.list(MANIFESTS)?;
    manifests.sort();
    let mut builds: Vec<&str> = vec![];
    for key in manifests.iter().rev() {
        let build = manifest_build(key);
        if !builds.contains(&build) && builds.len() < keep.max(1) {
            builds.push(build);
        }
    }
    // Newest first, so that a build's newest manifest is met before its others.
    let read: Vec<String> = manifests.iter().rev().filter(|key| builds.contains(&manifest_build(key))).cloned().collect();
    let mut kept: Vec<String> = vec![];
    let mut named: BTreeSet<String> = BTreeSet::new();
    let mut newest: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (key, bytes) in read.iter().zip(bucket.get(&read)?) {
        let bytes = bytes.ok_or_else(|| format!("{key}: gone"))?;
        let manifest: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{key}: {e}"))?;
        let keys: BTreeSet<String> = manifest["keys"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).collect();
        match newest.get(manifest_build(key)) {
            Some(newest) if keys.is_subset(newest) => continue,
            Some(_) => {}
            None => {
                newest.insert(manifest_build(key), keys.clone());
            }
        }
        kept.push(key.clone());
        named.extend(keys);
    }
    let gone: Vec<String> = bucket
        .list("")?
        .into_iter()
        .filter(|key| if key.starts_with(MANIFESTS) { !kept.contains(key) } else { !named.contains(key) })
        .collect();
    for chunk in gone.chunks(200) {
        bucket.delete(chunk)?;
    }
    if !gone.is_empty() {
        println!("removed {} objects no kept build names (the newest {keep} builds are kept: {})", gone.len(), builds.join(", "));
    }
    Ok(gone.len())
}

/// Makes the deployment before the last one live again, checks that the
/// site says its build, and records the roll back. Its objects are still
/// in the bucket while `keep` is 2 or more.
pub fn roll_back(state: &Path, host: &dyn Host, served: &dyn Served) -> Result<Deployment, String> {
    let all = deployments(state);
    let live = host.live()?.ok_or("nothing is deployed")?;
    let current = all.iter().rev().find(|(_, d)| d.version == live).ok_or_else(|| format!("version {live} is live, and no deployment recorded here made it"))?;
    let before = all
        .iter()
        .rev()
        .find(|(_, d)| d.version != live && d.time <= current.1.time && d.rolled_back_to.is_none())
        .or_else(|| all.iter().rev().find(|(_, d)| d.version != live))
        .ok_or("no deployment before the live one is recorded")?;
    host.roll_back(&before.1.version)?;
    match served.build()? {
        Some(build) if build == before.1.build => {}
        other => return Err(format!("rolled back to version {}, and / says build {other:?}, not {}", before.1.version, before.1.build)),
    }
    let deployment = Deployment { time: now(), previous: Some(live), rolled_back_to: Some(before.0.display().to_string()), ..before.1.clone() };
    record(state, &deployment)?;
    println!("rolled back to build {} (version {}), from {}", deployment.build, deployment.version, before.0.display());
    Ok(deployment)
}

/// The most a session's telemetry file grows to: the server's
/// `TELEMETRY_CAP` (server/src/main.rs).
pub const TELEMETRY_CAP: u64 = 50 << 20;

/// Pulls every session's records from the telemetry bucket into `dir`,
/// one file a session as the server writes them, so that
/// `//tools/telemetry` reads them: each record checked as the server
/// checks it, in the order of `n`, merged with what the file has. The
/// records pulled are removed from the bucket unless `keep_remote`.
pub fn pull_telemetry(bucket: &dyn Bucket, dir: &Path, keep_remote: bool) -> Result<(usize, usize), String> {
    let keys = bucket.list("t/")?;
    let mut sessions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in keys {
        if let Some(session) = key.split('/').nth(1) {
            sessions.entry(session.to_string()).or_default().push(key);
        }
    }
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (mut kept, mut dropped) = (0, 0);
    for (session, keys) in &sessions {
        let mut records: BTreeMap<u64, telemetry::Record> = BTreeMap::new();
        for chunk in keys.chunks(200) {
            for bytes in bucket.get(chunk)?.into_iter().flatten() {
                match std::str::from_utf8(&bytes).map_err(|e| e.to_string()).and_then(telemetry::Record::from_json) {
                    Ok(record) if record.session == *session => {
                        records.insert(record.n, record);
                    }
                    _ => dropped += 1,
                }
            }
        }
        let Some(first) = records.values().next() else { continue };
        let file = dir.join(telemetry::file_name(first.started, session));
        for line in fs::read_to_string(&file).unwrap_or_default().lines() {
            if let Ok(record) = telemetry::Record::from_json(line) {
                records.entry(record.n).or_insert(record);
            }
        }
        let mut text = String::new();
        for record in records.values() {
            let line = serde_json::to_string(record).map_err(|e| e.to_string())? + "\n";
            if (text.len() + line.len()) as u64 > TELEMETRY_CAP {
                break;
            }
            text += &line;
            kept += 1;
        }
        fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("{}: {} records", file.display(), records.len());
        if !keep_remote {
            for chunk in keys.chunks(200) {
                bucket.delete(chunk)?;
            }
        }
    }
    Ok((kept, dropped))
}

#[cfg(test)]
mod tests {
    #[test]
    fn progress_says_how_far_how_fast_and_what_is_left() {
        assert_eq!(super::line("put", 1000, 5000, 10_000_000, 50_000_000, 10.0), "put: 1000 of 5000, 10.0 of 50.0 MB, 100 a second, about 40 s left");
        assert_eq!(super::line("put", 1000, 100_000, 0, 0, 10.0), "put: 1000 of 100000, 100 a second, about 16 min left");
        assert_eq!(super::line("put", 5000, 5000, 0, 0, 50.0), "put: 5000 of 5000, 100 a second, in 50 s");
    }
}
