//! `bazelisk run //deploy -- <command>`: the public site on Cloudflare
//! (deploy/README.md).
//!
//!     publish [--dry-run]       the release up, checked, recorded
//!     rollback [--dry-run]      the deployment before, live again
//!     pull-telemetry [--dry-run] sessions into ~/.local/state/ezfs/telemetry
//!     check-token               what the API token may do
//!     release ...               the build step that lays the release out
//!
//! `--dry-run` does everything but the remote calls, against directories
//! standing in for the bucket and the Worker (`--stand-in`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::{Args, Parser, Subcommand};
use deploy::curl::{self, Transfer};
use deploy::host::{Cloudflare, DirHost};
use deploy::publish::{self, Publishing, Served, StandIn};
use deploy::release::{self, Release, sha256_hex};
use deploy::store::{Bucket, DirBucket, R2Bucket};

#[derive(Parser)]
#[command(about = "The public site on Cloudflare: publish, roll back, pull telemetry")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Lays the release out: a build step (deploy/release.bzl)
    Release(ReleaseArgs),
    /// Puts what the data bucket lacks, deploys the Worker, checks the
    /// live site against the release (rolling back if it differs),
    /// removes objects no kept build names, records the deployment and
    /// tags the commit `web-deployed`
    Publish(PublishArgs),
    /// Says whether the release serves each address the page asks its
    /// site for, as a publish checks before it puts anything. Changes
    /// nothing
    Served(ServedArgs),
    /// Makes the deployment before the live one live again
    Rollback(Target),
    /// Checks the live site against the release of the deployment
    /// recorded last, and records it as verified: for a publish that
    /// did not reach the site for its check. Changes nothing else
    Verify(VerifyArgs),
    /// Pulls telemetry's sessions down, in the server's files
    PullTelemetry(PullArgs),
    /// Says whether the API token has the permissions publishing needs
    CheckToken(Target),
    /// Lists the whole data bucket and compares it with the kept
    /// builds' lists of objects, which a publish goes by without
    /// listing: says what no kept build names (strays, left by a publish
    /// that ended early) and what one names that is not there
    /// (missing: `publish --list` puts it again). Changes nothing
    /// unless told to `--remove`
    Sweep(SweepArgs),
}

#[derive(Args)]
struct ServedArgs {
    /// release.json; by default the release built with this tool
    #[arg(long)]
    release: Option<PathBuf>,
    /// The addresses the page asks its site for, a line each
    /// (//app:asked_addresses); by default those built with this tool
    #[arg(long)]
    asked: Option<PathBuf>,
}

/// Holds the release to what the page asks for (app/headless/asked.rs):
/// an error unless it serves each address of the list.
fn served(release: &Release, asked: Option<&Path>) -> Result<(), String> {
    let asked = asked.map(Path::to_path_buf).or_else(|| std::env::var_os("ASKED").map(PathBuf::from)).ok_or("no list of what the page asks for: --asked, or ASKED")?;
    let list = fs::read_to_string(&asked).map_err(|e| format!("{}: {e}", asked.display()))?;
    let addresses: Vec<&str> = list.lines().filter(|line| !line.is_empty()).collect();
    if addresses.is_empty() {
        return Err(format!("{}: no address", asked.display()));
    }
    let unserved = release::unserved(release, addresses.iter().copied());
    if !unserved.is_empty() {
        let some = unserved.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
        return Err(format!("the release does not serve {} of the {} addresses the page asks for: {some}", unserved.len(), addresses.len()));
    }
    println!("the release serves the {} addresses the page asks for", addresses.len());
    Ok(())
}

#[derive(Args)]
struct ReleaseArgs {
    /// The site's files and tars, JSON (deploy/release.bzl)
    #[arg(long)]
    inputs: PathBuf,
    /// The page, stamped with the build of the -c opt code
    #[arg(long)]
    index: PathBuf,
    /// That build's id
    #[arg(long)]
    build: PathBuf,
    #[arg(long)]
    robots: PathBuf,
    /// Where the page fetches what it asks for by digest
    #[arg(long)]
    data_origin: String,
    /// The Worker's static assets: a directory
    #[arg(long)]
    apex: PathBuf,
    /// release.json
    #[arg(long)]
    out: PathBuf,
    /// The Deck's download (deck/src/parts.rs): its site/ and objects/
    #[arg(long)]
    deck: Option<PathBuf>,
    /// The download's path in the runfiles, where publish reads it
    #[arg(long)]
    deck_short: Option<String>,
    /// The most static assets the release may have
    #[arg(long, default_value_t = release::FREE_ASSET_FILES)]
    max_assets: usize,
}

#[derive(Args, Clone)]
struct Target {
    /// Everything but the remote calls, against directories standing in
    /// for the bucket and the Worker
    #[arg(long)]
    dry_run: bool,
    /// The stand-in's directory
    #[arg(long, default_value = "~/.local/state/ezfs/deploy/stand-in")]
    stand_in: String,
    /// The site's origin, which is checked after a deployment
    #[arg(long, default_value = "https://ezfs.fly")]
    site_origin: String,
    /// The Worker
    #[arg(long, default_value = "ezfs")]
    worker: String,
    /// The bucket of the site's data, behind the data origin
    #[arg(long, default_value = "ezfs-data")]
    data_bucket: String,
    /// The bucket telemetry is kept in
    #[arg(long, default_value = "ezfs-telemetry")]
    telemetry_bucket: String,
    /// Where the account's id and API token are, when CLOUDFLARE_ACCOUNT_ID
    /// and CLOUDFLARE_API_TOKEN are not set: `cloudflare_account_id`,
    /// `cloudflare_api_token`
    #[arg(long, default_value = "~/.config/ezfs")]
    config: String,
    /// Where this machine keeps copies of the manifests. The deployments
    /// are recorded in the data bucket.
    #[arg(long, default_value = "~/.local/state/ezfs/deploy")]
    state: String,
}

#[derive(Args)]
struct PublishArgs {
    #[command(flatten)]
    target: Target,
    /// release.json; by default the release built with this tool
    #[arg(long)]
    release: Option<PathBuf>,
    /// The addresses the page asks its site for, a line each
    /// (//app:asked_addresses); by default those built with this tool
    #[arg(long)]
    asked: Option<PathBuf>,
    /// How many builds' objects the bucket keeps, this one's among them:
    /// a page of each still finds its files
    #[arg(long, default_value_t = 3)]
    keep: usize,
    /// Check this many objects of the live site, spread over the list,
    /// rather than every one
    #[arg(long)]
    check_objects: Option<usize>,
    /// Check every file of the live site, not only those no verified
    /// deployment served
    #[arg(long)]
    check_all: bool,
    /// Publish from a tree with changes not committed
    #[arg(long)]
    allow_dirty: bool,
    /// Find what the bucket has by listing it, not from the kept
    /// builds' lists of objects: for a bucket `sweep` says has lost
    /// objects they name
    #[arg(long)]
    list: bool,
}

#[derive(Args)]
struct VerifyArgs {
    #[command(flatten)]
    target: Target,
    /// release.json; by default the release built with this tool
    #[arg(long)]
    release: Option<PathBuf>,
    /// Check this many objects of the live site, as for `publish`
    #[arg(long)]
    check_objects: Option<usize>,
    /// Check every file of the live site, not only those the publish
    /// was to check
    #[arg(long)]
    check_all: bool,
}

#[derive(Args)]
struct SweepArgs {
    #[command(flatten)]
    target: Target,
    /// How many builds' objects the bucket keeps, as for `publish`
    #[arg(long, default_value_t = 3)]
    keep: usize,
    /// Remove the strays
    #[arg(long)]
    remove: bool,
    /// Leave strays put within this many minutes: a publish under way
    /// has put its objects and not yet written its list
    #[arg(long, default_value_t = 60)]
    spare_minutes: u64,
    /// List a page after another, not in parts side by side: to compare
    #[arg(long)]
    serial: bool,
}

#[derive(Args)]
struct PullArgs {
    #[command(flatten)]
    target: Target,
    /// Where the sessions' files go
    #[arg(long, default_value = "~/.local/state/ezfs/telemetry")]
    dir: String,
    /// Leave the records in the bucket
    #[arg(long)]
    keep_remote: bool,
}

fn home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(path),
    }
}

/// The account's id and API token. The token is never printed.
struct Credentials {
    account: String,
    token: String,
}

/// Each from its environment variable, as a CI runner gives it, or
/// else from its file in `config`.
fn credentials(config: &Path) -> Result<Credentials, String> {
    let read = |variable: &str, name: &str| {
        if let Some(value) = std::env::var(variable).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
            return Ok(value);
        }
        let path = config.join(name);
        fs::read_to_string(&path).map(|s| s.trim().to_string()).map_err(|e| format!("no {variable}, and {}: {e} (deploy/README.md, Credentials)", path.display()))
    };
    Ok(Credentials { account: read("CLOUDFLARE_ACCOUNT_ID", "cloudflare_account_id")?, token: read("CLOUDFLARE_API_TOKEN", "cloudflare_api_token")? })
}

/// Moves the records this machine kept before they went to the bucket.
fn import_records(state: &Path, bucket: &dyn Bucket) -> Result<(), String> {
    let moved = publish::import_records(state, bucket)?;
    if moved > 0 {
        println!("moved {moved} deployment records from {} to {}", state.join("deployments").display(), bucket.describe());
    }
    Ok(())
}

/// The permission groups publishing needs, by the API's names
/// (https://developers.cloudflare.com/fundamentals/api/reference/permissions/),
/// and what for.
const NEEDED: [(&str, &str); 2] = [
    ("Workers Scripts Write", "the Worker's script, static assets and deployments"),
    ("Workers R2 Storage Write", "the buckets' objects, through R2's S3 API"),
];

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ezfs-deploy-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Checks the token, and says what it lacks: its own permissions where
/// it may read them (`Account API Tokens Read`), and otherwise a call
/// each of the needed ones allows. Its id, which with the SHA-256 of
/// the token is its S3 key pair
/// (https://developers.cloudflare.com/r2/api/tokens/).
fn check_token(c: &Credentials, data_bucket: &str) -> Result<String, String> {
    let api = Cloudflare { account: c.account.clone(), token: c.token.clone(), script: String::new(), scratch: scratch() };
    let verified = api.call("GET", &format!("/accounts/{}/tokens/verify", c.account), None, vec![], None)?;
    let id = verified["result"]["id"].as_str().ok_or("the token has no id")?.to_string();
    if verified["result"]["status"] != "active" {
        return Err(format!("the token is {}", verified["result"]["status"]));
    }
    let mut missing = vec![];
    match api.call("GET", &format!("/accounts/{}/tokens/{id}", c.account), None, vec![], None) {
        Ok(token) => {
            let has: Vec<String> = token["result"]["policies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["effect"] == "allow")
                .flat_map(|p| p["permission_groups"].as_array().cloned().unwrap_or_default())
                .filter_map(|g| g["name"].as_str().map(str::to_string))
                .collect();
            for (group, why) in NEEDED {
                let edit = group.replace(" Write", " Edit");
                if !has.iter().any(|h| h == group || *h == edit) {
                    missing.push(format!("{group} ({why})"));
                }
            }
        }
        Err(_) => {
            println!("the token may not read its own permissions (Account API Tokens Read): trying a call each needs instead, which can show only that it may read");
            if api.call("GET", &format!("/accounts/{}/workers/scripts", c.account), None, vec![], None).is_err() {
                missing.push(format!("{} ({})", NEEDED[0].0, NEEDED[0].1));
            }
            let bucket = r2(c, &id, data_bucket);
            if bucket.list(publish::MANIFESTS).is_err() {
                missing.push(format!("{} ({})", NEEDED[1].0, NEEDED[1].1));
            }
        }
    }
    if missing.is_empty() {
        println!("the token has what publishing needs");
        Ok(id)
    } else {
        Err(format!("the token lacks: {}", missing.join("; ")))
    }
}

fn r2(c: &Credentials, token_id: &str, bucket: &str) -> R2Bucket {
    R2Bucket::new(&c.account, bucket, token_id.into(), sha256_hex(c.token.as_bytes()), scratch())
}

/// The stand-in's bucket and Worker.
fn stand_in(target: &Target, bucket: &str) -> (DirBucket, DirHost) {
    let root = home(&target.stand_in);
    (DirBucket { root: root.join("r2").join(bucket) }, DirHost { root: root.join("worker") })
}

/// The live site, over HTTPS as a browser asks for it.
struct Live {
    site: String,
    data: String,
}

impl Live {
    fn get(&self, urls: &[(String, Vec<(String, String)>)]) -> Result<Vec<(u16, Option<Vec<u8>>)>, String> {
        // A directory of this call's own: the objects are checked on
        // many threads at once.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = scratch().join(format!("live-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let transfers: Vec<Transfer> = urls
            .iter()
            .enumerate()
            .map(|(n, (url, headers))| Transfer { method: "GET".into(), url: url.clone(), headers: headers.clone(), body: None, form: vec![], output: dir.join(format!("got-{n}")) })
            .collect();
        // A transfer with no answer says nothing of the release: it is
        // asked again, and a site that still does not answer is an error,
        // not a missing file.
        let mut statuses = curl::run(&transfers);
        for _ in 0..3 {
            let Ok(now) = statuses.as_mut() else { break };
            let again: Vec<usize> = (0..now.len()).filter(|&n| now[n] == 0).collect();
            if again.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
            match curl::run(&again.iter().map(|&n| transfers[n].clone()).collect::<Vec<_>>()) {
                Ok(retried) => again.iter().zip(retried).for_each(|(&n, s)| now[n] = s),
                Err(e) => statuses = Err(e),
            }
        }
        let got = statuses.as_ref().ok().map(|statuses| statuses.iter().zip(&transfers).map(|(&s, t)| (s, if s == 200 { fs::read(&t.output).ok() } else { None })).collect::<Vec<_>>());
        let _ = fs::remove_dir_all(&dir);
        let statuses = statuses?;
        if let Some(n) = statuses.iter().position(|&s| s == 0) {
            return Err(format!("{} gave no answer, asked four times: the site cannot be checked from here", transfers[n].url));
        }
        Ok(got.expect("the statuses were"))
    }

    fn header(&self, url: &str, name: &str, headers: &[&str]) -> Result<Option<String>, String> {
        let mut command = Command::new("curl");
        command.args(["--silent", "--show-error", "--head", url]);
        for h in headers {
            command.args(["--header", h]);
        }
        let out = command.output().map_err(|e| format!("curl: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(text.lines().find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string())))
    }
}

impl Served for Live {
    fn describe(&self) -> String {
        self.site.clone()
    }

    fn build(&self) -> Result<Option<String>, String> {
        let root = format!("{}/", self.site);
        for name in publish::BUILD_HEADERS {
            if let Some(build) = self.header(&root, name, &[])? {
                return Ok(Some(build));
            }
        }
        Ok(None)
    }

    fn assets(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        // A directory's `index.html` is served at the directory, and
        // asked for by its own name is redirected there (the Worker's
        // `html_handling`, "auto-trailing-slash").
        let url = |p: &String| format!("{}/{}", self.site, p.strip_suffix("index.html").unwrap_or(p));
        Ok(self.get(&paths.iter().map(|p| (url(p), vec![])).collect::<Vec<_>>())?.into_iter().map(|(_, b)| b).collect())
    }

    fn objects(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        Ok(self.get(&keys.iter().map(|k| (format!("{}/{k}", self.data), vec![])).collect::<Vec<_>>())?.into_iter().map(|(_, b)| b).collect())
    }

    /// The page's first requests as a browser makes them: its code by
    /// its build, and by another (409); the data origin's answer to the
    /// page's origin (CORS); the headers; telemetry refusing what is not
    /// a record.
    fn smoke(&self, release: &Release) -> Result<Vec<String>, String> {
        let mut wrong = vec![];
        let code = |build: &str| (format!("{}/app/app/app.js?build={build}", self.site), vec![]);
        let got = self.get(&[code(&release.build), code("0000000000000000")])?;
        if got[0].0 != 200 {
            wrong.push(format!("the page's code by its build: HTTP {}", got[0].0));
        }
        if got[1].0 != 409 {
            wrong.push(format!("the page's code by another build: HTTP {}, not 409", got[1].0));
        }
        let csp = self.header(&format!("{}/", self.site), "content-security-policy", &[])?;
        if csp.as_deref() != release.headers.iter().find(|(n, _)| n == "Content-Security-Policy").map(|(_, v)| v.as_str()) {
            wrong.push(format!("/ has another Content-Security-Policy: {csp:?}"));
        }
        if let Some(object) = release.objects.iter().find(|o| o.path.ends_with(".ter")) {
            let origin = format!("Origin: {}", self.site);
            let allowed = self.header(&format!("{}/{}", self.data, object.path), "access-control-allow-origin", &[&origin])?;
            if allowed.as_deref() != Some(self.site.as_str()) && allowed.as_deref() != Some("*") {
                wrong.push(format!("the data origin does not allow the site's (CORS): {allowed:?}"));
            }
        }
        let dir = scratch();
        let body = dir.join("not-a-record.json");
        fs::write(&body, "{}").map_err(|e| e.to_string())?;
        let status = curl::run(&[Transfer {
            method: "POST".into(),
            url: format!("{}/telemetry", self.site),
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: Some(body),
            form: vec![],
            output: dir.join("telemetry-answer"),
        }])?[0];
        if status != 400 {
            wrong.push(format!("telemetry took what is not a record: HTTP {status}, not 400"));
        }
        Ok(wrong)
    }
}

/// The checkout `bazel run` was started in: its commit, and whether its
/// tree has changes.
fn commit() -> Result<(PathBuf, String, bool), String> {
    let dir = PathBuf::from(std::env::var_os("BUILD_WORKSPACE_DIRECTORY").ok_or("run me with `bazelisk run //deploy -- ...`")?);
    let git = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("git").arg("-C").arg(&dir).args(args).output().map_err(|e| format!("git: {e}"))?;
        if !out.status.success() {
            return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    Ok((dir.clone(), git(&["rev-parse", "HEAD"])?, !git(&["status", "--porcelain"])?.is_empty()))
}

/// The release and its files, as this tool's runfiles have them.
fn built_release(path: Option<&Path>) -> Result<(Release, PathBuf), String> {
    let path = path.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(std::env::var("RELEASE").unwrap_or_else(|_| "deploy/release.json".into())));
    let release: Release = serde_json::from_slice(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))?;
    let apex = path.parent().unwrap_or(Path::new("")).join("apex");
    Ok((release, apex))
}

fn script() -> Result<String, String> {
    let path = std::env::var("WORKER").unwrap_or_else(|_| "deploy/worker/worker.js".into());
    fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Commands::Release(a) => {
            let inputs: release::Inputs = serde_json::from_slice(&fs::read(&a.inputs).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let deck = match (&a.deck, &a.deck_short) {
                (Some(dir), Some(short)) => Some((dir.as_path(), short.as_str())),
                (None, None) => None,
                _ => return Err("--deck and --deck-short go together".into()),
            };
            let made = release::make(&inputs, &a.index, &a.build, &a.robots, &a.data_origin, &a.apex, a.max_assets, deck)?;
            println!("release {}: {} assets, {} objects", made.build, made.assets.len(), made.objects.len());
            fs::write(&a.out, serde_json::to_vec(&made).expect("plain data")).map_err(|e| e.to_string())
        }
        Commands::Served(a) => served(&built_release(a.release.as_deref())?.0, a.asked.as_deref()),
        Commands::Publish(a) => {
            let (release, apex) = built_release(a.release.as_deref())?;
            // Nothing goes up unless the release serves what the page
            // asks for.
            served(&release, a.asked.as_deref())?;
            let (checkout, commit, dirty) = commit()?;
            if dirty && !a.allow_dirty && !a.target.dry_run {
                return Err("the tree has changes not committed: commit them, or --allow-dirty".into());
            }
            let script = script()?;
            let site = std::env::current_dir().map_err(|e| e.to_string())?;
            let state = if a.target.dry_run { home(&a.target.stand_in).join("state") } else { home(&a.target.state) };
            let publishing = Publishing {
                release: &release,
                site: &site,
                apex: &apex,
                script: &script,
                telemetry_bucket: &a.target.telemetry_bucket,
                commit: commit.clone(),
                dirty,
                keep: a.keep,
                check_objects: a.check_objects,
                check_all: a.check_all,
                list: a.list,
                settle: publish::Settle::default(),
                state: &state,
            };
            let deployment = if a.target.dry_run {
                let (bucket, host) = stand_in(&a.target, &a.target.data_bucket);
                import_records(&state, &bucket)?;
                publish::publish(&publishing, &bucket, &host, &StandIn { host: &host, bucket: &bucket })?
            } else {
                let c = credentials(&home(&a.target.config))?;
                let id = check_token(&c, &a.target.data_bucket)?;
                let host = Cloudflare { account: c.account.clone(), token: c.token.clone(), script: a.target.worker.clone(), scratch: scratch() };
                let live = Live { site: a.target.site_origin.clone(), data: release.data_origin.clone() };
                let bucket = r2(&c, &id, &a.target.data_bucket);
                import_records(&state, &bucket)?;
                publish::publish(&publishing, &bucket, &host, &live)?
            };
            tag(&checkout, &deployment, a.target.dry_run)?;
            verified(&deployment)
        }
        Commands::Verify(a) => {
            let (release, _) = built_release(a.release.as_deref())?;
            let deployment = if a.target.dry_run {
                let (bucket, host) = stand_in(&a.target, &a.target.data_bucket);
                import_records(&home(&a.target.stand_in).join("state"), &bucket)?;
                publish::verify(&bucket, &StandIn { host: &host, bucket: &bucket }, &release, a.check_objects, a.check_all, publish::Settle::default())?
            } else {
                let c = credentials(&home(&a.target.config))?;
                let id = check_token(&c, &a.target.data_bucket)?;
                let bucket = r2(&c, &id, &a.target.data_bucket);
                import_records(&home(&a.target.state), &bucket)?;
                let live = Live { site: a.target.site_origin.clone(), data: release.data_origin.clone() };
                publish::verify(&bucket, &live, &release, a.check_objects, a.check_all, publish::Settle::default())?
            };
            verified(&deployment)?;
            println!("{} serves build {}, whole", a.target.site_origin, deployment.build);
            Ok(())
        }
        Commands::Rollback(t) => {
            let (checkout, _, _) = commit()?;
            let deployment = if t.dry_run {
                let (bucket, host) = stand_in(&t, &t.data_bucket);
                import_records(&home(&t.stand_in).join("state"), &bucket)?;
                publish::roll_back(&bucket, &host, &StandIn { host: &host, bucket: &bucket })?
            } else {
                let c = credentials(&home(&t.config))?;
                let id = check_token(&c, &t.data_bucket)?;
                let host = Cloudflare { account: c.account.clone(), token: c.token.clone(), script: t.worker.clone(), scratch: scratch() };
                let bucket = r2(&c, &id, &t.data_bucket);
                import_records(&home(&t.state), &bucket)?;
                publish::roll_back(&bucket, &host, &Live { site: t.site_origin.clone(), data: String::new() })?
            };
            tag(&checkout, &deployment, t.dry_run)?;
            verified(&deployment)
        }
        Commands::PullTelemetry(a) => {
            let (kept, dropped) = if a.target.dry_run {
                let (bucket, _) = stand_in(&a.target, &a.target.telemetry_bucket);
                publish::pull_telemetry(&bucket, &home(&a.dir), a.keep_remote)?
            } else {
                let c = credentials(&home(&a.target.config))?;
                let id = check_token(&c, &a.target.data_bucket)?;
                publish::pull_telemetry(&r2(&c, &id, &a.target.telemetry_bucket), &home(&a.dir), a.keep_remote)?
            };
            println!("{kept} records kept, {dropped} dropped as not records");
            Ok(())
        }
        Commands::Sweep(a) => {
            let spare = std::time::Duration::from_secs(a.spare_minutes * 60);
            let swept = if a.target.dry_run {
                let (bucket, _) = stand_in(&a.target, &a.target.data_bucket);
                publish::sweep(&bucket, &home(&a.target.stand_in).join("state"), a.keep, spare, a.remove)?
            } else {
                let c = credentials(&home(&a.target.config))?;
                let id = check_token(&c, &a.target.data_bucket)?;
                let bucket = R2Bucket { serial: a.serial, ..r2(&c, &id, &a.target.data_bucket) };
                publish::sweep(&bucket, &home(&a.target.state), a.keep, spare, a.remove)?
            };
            println!("{} objects: {} strays ({}), {} more put within {} minutes and left", swept.listed, swept.strays.len(), if a.remove { "removed" } else { "--remove removes them" }, swept.young, a.spare_minutes);
            for key in swept.strays.iter().take(10) {
                println!("  stray: {key}");
            }
            if swept.missing.is_empty() {
                println!("every object the kept builds name is there");
                Ok(())
            } else {
                Err(format!("the bucket lacks {} objects the kept builds name, {} among them: `publish --list` puts them again", swept.missing.len(), swept.missing[0]))
            }
        }
        Commands::CheckToken(t) => check_token(&credentials(&home(&t.config))?, &t.data_bucket).map(|_| ()),
    }
}

/// Tags the deployed commit `web-deployed`; a dry run says what it would.
fn tag(checkout: &Path, deployment: &publish::Deployment, dry_run: bool) -> Result<(), String> {
    let args = ["tag", "-f", "-m", &format!("web: build {} (Worker version {})", deployment.build, deployment.version), "web-deployed", &deployment.commit];
    if dry_run {
        println!("dry run: would run git {}", args.join(" "));
        return Ok(());
    }
    let status = Command::new("git").arg("-C").arg(checkout).args(args).status().map_err(|e| format!("git: {e}"))?;
    if !status.success() {
        return Err("git tag web-deployed failed".into());
    }
    if deployment.dirty {
        println!("tagged web-deployed at {}, which the deployed tree had changes beside", deployment.commit);
    }
    Ok(())
}

/// A deployment that is live and was not checked whole is an error
/// that says so: its record names what the site was not reached for.
fn verified(deployment: &publish::Deployment) -> Result<(), String> {
    match deployment.unverified.as_slice() {
        [] => Ok(()),
        [first, ..] => Err(format!(
            "build {} is live (version {}) and NOT VERIFIED: the site was not reached for {} parts of the check, the first {first}. It is recorded so. `verify` checks it again",
            deployment.build,
            deployment.version,
            deployment.unverified.len()
        )),
    }
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("deploy: {e}");
        std::process::exit(1);
    }
}

