//! The Worker: its static assets (the page's files), its script
//! (deploy/worker/worker.js) and its bindings, deployed as one version
//! that goes live at once; and which version is live, to roll back to.
//!
//! On Cloudflare through its REST API (`Cloudflare`): the static assets
//! by "direct upload"
//! (https://developers.cloudflare.com/workers/static-assets/direct-upload/),
//! the script by `PUT /accounts/{account}/workers/scripts/{name}`, and a
//! roll back by a deployment of an earlier version at 100%. Or in a
//! directory standing in for it (`DirHost`): each version a directory of
//! its own, `live` naming the one served, which the tests' file server
//! serves (src/serve.rs).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::{Value, json};

use crate::curl::{self, Transfer};
use crate::release::{Release, sha256_hex};

/// What goes up: the release's assets (read from `apex`), its script,
/// and the script's bindings and the assets' settings.
pub struct Version<'a> {
    pub release: &'a Release,
    pub apex: &'a Path,
    pub script: &'a str,
    pub bindings: Value,
    pub assets_config: Value,
}

pub trait Host {
    fn describe(&self) -> String;
    /// Deploys the version: live once this returns. Its id.
    fn deploy(&self, version: &Version) -> Result<String, String>;
    /// The live version's id.
    fn live(&self) -> Result<Option<String>, String>;
    /// Makes an earlier version live again.
    fn roll_back(&self, id: &str) -> Result<(), String>;
}

/// A directory standing in for the Worker.
pub struct DirHost {
    pub root: PathBuf,
}

impl DirHost {
    /// The directory of the live version's assets.
    pub fn live_assets(root: &Path) -> Result<PathBuf, String> {
        let id = fs::read_to_string(root.join("live")).map_err(|e| format!("{}: nothing deployed: {e}", root.display()))?;
        Ok(root.join("versions").join(id.trim()).join("assets"))
    }
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            fs::create_dir_all(to).map_err(|e| e.to_string())?;
            fs::copy(&path, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        }
    }
    Ok(())
}

impl Host for DirHost {
    fn describe(&self) -> String {
        format!("the stand-in Worker {}", self.root.display())
    }

    fn deploy(&self, version: &Version) -> Result<String, String> {
        let identity = json!({
            "assets": version.release.assets.iter().map(|a| (&a.path, &a.sha256)).collect::<Vec<_>>(),
            "script": sha256_hex(version.script.as_bytes()),
            "bindings": version.bindings,
            "config": version.assets_config,
        });
        let id = sha256_hex(identity.to_string().as_bytes())[..16].to_string();
        let dir = self.root.join("versions").join(&id);
        let _ = fs::remove_dir_all(&dir);
        copy_tree(version.apex, &dir.join("assets"))?;
        fs::write(dir.join("worker.js"), version.script).map_err(|e| e.to_string())?;
        fs::write(dir.join("metadata.json"), serde_json::to_vec_pretty(&json!({"bindings": version.bindings, "assets": {"config": version.assets_config}})).expect("plain data"))
            .map_err(|e| e.to_string())?;
        fs::write(self.root.join("live"), &id).map_err(|e| e.to_string())?;
        Ok(id)
    }

    fn live(&self) -> Result<Option<String>, String> {
        Ok(fs::read_to_string(self.root.join("live")).ok().map(|s| s.trim().to_string()))
    }

    fn roll_back(&self, id: &str) -> Result<(), String> {
        if !self.root.join("versions").join(id).is_dir() {
            return Err(format!("no version {id} in {}", self.root.display()));
        }
        fs::write(self.root.join("live"), id).map_err(|e| e.to_string())
    }
}

/// A static asset's hash as the direct upload names it: the first 32
/// hex digits of the SHA-256 of its content in base64 followed by its
/// extension without the dot (the TypeScript example of the direct
/// upload's documentation, 2026-12-05).
pub fn asset_hash(content: &[u8], path: &str) -> String {
    let extension = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("");
    let text = base64::engine::general_purpose::STANDARD.encode(content) + extension;
    sha256_hex(text.as_bytes())[..32].to_string()
}

pub const API: &str = "https://api.cloudflare.com/client/v4";

/// The Worker on Cloudflare.
pub struct Cloudflare {
    pub account: String,
    pub token: String,
    pub script: String,
    pub scratch: PathBuf,
}

impl Cloudflare {
    fn scratch(&self, name: &str) -> PathBuf {
        let _ = fs::create_dir_all(&self.scratch);
        self.scratch.join(name)
    }

    /// A call to the API: its JSON answer, or why it failed.
    pub fn call(&self, method: &str, path: &str, body: Option<&Value>, form: Vec<String>, bearer: Option<&str>) -> Result<Value, String> {
        let output = self.scratch("answer.json");
        let mut headers = vec![("Authorization".to_string(), format!("Bearer {}", bearer.unwrap_or(&self.token)))];
        let body_file = match body {
            Some(body) => {
                let file = self.scratch("body.json");
                fs::write(&file, body.to_string()).map_err(|e| e.to_string())?;
                headers.push(("Content-Type".into(), "application/json".into()));
                Some(file)
            }
            None => None,
        };
        let url = if path.starts_with("https://") { path.to_string() } else { format!("{API}{path}") };
        let status = curl::run(&[Transfer { method: method.into(), url, headers, body: body_file, form, output: output.clone() }])?[0];
        let answer: Value = serde_json::from_slice(&fs::read(&output).unwrap_or_default()).unwrap_or(Value::Null);
        if !(200..300).contains(&status) || answer["success"] == json!(false) {
            return Err(format!("{method} {path}: HTTP {status}: {}", answer["errors"]));
        }
        Ok(answer)
    }

    fn scripts(&self) -> String {
        format!("/accounts/{}/workers/scripts/{}", self.account, self.script)
    }
}

impl Host for Cloudflare {
    fn describe(&self) -> String {
        format!("the Worker {}", self.script)
    }

    fn deploy(&self, version: &Version) -> Result<String, String> {
        // The manifest: every asset by its hash.
        let mut by_hash: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
        let mut manifest = serde_json::Map::new();
        for asset in &version.release.assets {
            let file = version.apex.join(&asset.path);
            let content = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let hash = asset_hash(&content, &asset.path);
            manifest.insert(format!("/{}", asset.path), json!({"hash": hash, "size": content.len()}));
            by_hash.insert(hash, (file, asset.content_type.clone()));
        }
        let session = self.call("POST", &format!("{}/assets-upload-session", self.scripts()), Some(&json!({"manifest": manifest})), vec![], None)?;
        let mut jwt = session["result"]["jwt"].as_str().ok_or("no upload token")?.to_string();
        // Only what Cloudflare lacks, in the batches it asks for.
        let buckets: Vec<Vec<String>> = serde_json::from_value(session["result"]["buckets"].clone()).unwrap_or_default();
        for (n, bucket) in buckets.iter().enumerate() {
            let mut form = vec![];
            for (m, hash) in bucket.iter().enumerate() {
                let (file, content_type) = by_hash.get(hash).ok_or_else(|| format!("Cloudflare asks for {hash}, which is not in the manifest"))?;
                let encoded = self.scratch(&format!("asset-{n}-{m}.b64"));
                let content = fs::read(file).map_err(|e| e.to_string())?;
                fs::write(&encoded, base64::engine::general_purpose::STANDARD.encode(content)).map_err(|e| e.to_string())?;
                form.push(format!("{hash}=<{};type={content_type}", encoded.display()));
            }
            let answer = self.call("POST", &format!("/accounts/{}/workers/assets/upload?base64=true", self.account), None, form, Some(&jwt.clone()))?;
            if let Some(done) = answer["result"]["jwt"].as_str() {
                jwt = done.to_string();
            }
        }
        // The script, with the assets' completion token: live once this
        // returns.
        let metadata = json!({
            "main_module": "worker.js",
            "compatibility_date": crate::COMPATIBILITY_DATE,
            "bindings": version.bindings,
            "assets": {"jwt": jwt, "config": version.assets_config},
        });
        let meta_file = self.scratch("metadata.json");
        fs::write(&meta_file, metadata.to_string()).map_err(|e| e.to_string())?;
        let script_file = self.scratch("worker.js");
        fs::write(&script_file, version.script).map_err(|e| e.to_string())?;
        self.call(
            "PUT",
            &self.scripts(),
            None,
            vec![
                format!("metadata=<{};type=application/json", meta_file.display()),
                format!("worker.js=@{};type=application/javascript+module;filename=worker.js", script_file.display()),
            ],
            None,
        )?;
        self.live()?.ok_or_else(|| "the script went up, and no version of it is deployed".to_string())
    }

    fn live(&self) -> Result<Option<String>, String> {
        match self.call("GET", &format!("{}/deployments", self.scripts()), None, vec![], None) {
            Ok(answer) => Ok(answer["result"]["deployments"][0]["versions"][0]["version_id"].as_str().map(str::to_string)),
            // Before the first deployment there is no Worker, and so
            // nothing live: Cloudflare's error 10007, "This Worker does
            // not exist on your account".
            Err(e) if e.contains("\"code\":10007") => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn roll_back(&self, id: &str) -> Result<(), String> {
        let body = json!({"strategy": "percentage", "versions": [{"percentage": 100, "version_id": id}]});
        self.call("POST", &format!("{}/deployments", self.scripts()), Some(&body), vec![], None).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The documentation's example, reproduced in Python:
    /// `hashlib.sha256((base64.b64encode(b"<h1>hi</h1>").decode() + "html").encode()).hexdigest()[:32]`.
    #[test]
    fn an_assets_hash_is_the_direct_uploads() {
        assert_eq!(asset_hash(b"<h1>hi</h1>", "/index.html"), "81f20b8a74d6ef9cdfa6039a9db5e33a");
    }
}
