//! Buckets: R2 through its S3-compatible API, or a directory standing in
//! for one (`--dry-run`, and the tests).
//!
//! A directory bucket keeps each object's bytes at `objects/<key>` and
//! how it is served at `meta/<key>.json` (`Meta`), which the tests' file
//! server (src/serve.rs) serves it with, as R2's custom domain serves an
//! object with the type and caching it was put with.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::curl::{self, Transfer};
use crate::sigv4::{self, Credentials};

/// How an object is served.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Meta {
    pub content_type: String,
    pub cache_control: String,
}

/// An object to put: its key, its bytes and how it is served.
pub struct Put {
    pub key: String,
    pub bytes: Vec<u8>,
    pub meta: Meta,
}

pub trait Bucket: Sync {
    /// Where it is, to say so.
    fn describe(&self) -> String;
    /// Every key under `prefix`.
    fn list(&self, prefix: &str) -> Result<Vec<String>, String>;
    fn put(&self, objects: &[Put]) -> Result<(), String>;
    /// Each object's bytes, or none where there is no such object.
    fn get(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String>;
    fn delete(&self, keys: &[String]) -> Result<(), String>;
}

/// A directory standing in for a bucket.
pub struct DirBucket {
    pub root: PathBuf,
}

impl DirBucket {
    /// Where an object's bytes are, and how it is served.
    pub fn paths(root: &Path, key: &str) -> Result<(PathBuf, PathBuf), String> {
        if key.is_empty() || key.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
            return Err(format!("{key:?}: not a key"));
        }
        Ok((root.join("objects").join(key), root.join("meta").join(format!("{key}.json"))))
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(path.parent().expect("a file's directory")).map_err(|e| format!("{}: {e}", path.display()))?;
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

impl Bucket for DirBucket {
    fn describe(&self) -> String {
        format!("the stand-in bucket {}", self.root.display())
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
        let objects = self.root.join("objects");
        let mut keys = vec![];
        let mut stack = vec![objects.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Some(key) = path.strip_prefix(&objects).ok().and_then(Path::to_str) {
                    if key.starts_with(prefix) {
                        keys.push(key.to_string());
                    }
                }
            }
        }
        keys.sort();
        Ok(keys)
    }

    fn put(&self, objects: &[Put]) -> Result<(), String> {
        for object in objects {
            let (bytes, meta) = Self::paths(&self.root, &object.key)?;
            write(&bytes, &object.bytes)?;
            write(&meta, &serde_json::to_vec(&object.meta).expect("plain data"))?;
        }
        Ok(())
    }

    fn get(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        keys.iter().map(|key| Ok(fs::read(Self::paths(&self.root, key)?.0).ok())).collect()
    }

    fn delete(&self, keys: &[String]) -> Result<(), String> {
        for key in keys {
            let (bytes, meta) = Self::paths(&self.root, key)?;
            let _ = fs::remove_file(bytes);
            let _ = fs::remove_file(meta);
        }
        Ok(())
    }
}

/// An R2 bucket, through the S3-compatible API at
/// `https://<account>.r2.cloudflarestorage.com`, region `auto`
/// (https://developers.cloudflare.com/r2/api/s3/api/).
pub struct R2Bucket {
    pub account: String,
    pub bucket: String,
    pub access_key: String,
    pub secret: String,
    /// Where curl's bodies and answers go meanwhile.
    pub scratch: PathBuf,
}

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

impl R2Bucket {
    fn host(&self) -> String {
        format!("{}.r2.cloudflarestorage.com", self.account)
    }

    fn transfer(&self, method: &str, key: &str, query: &[(&str, &str)], headers: &[(&str, &str)], body: Option<(PathBuf, String)>, output: PathBuf) -> Transfer {
        let path = format!("/{}/{}", self.bucket, sigv4::encode(key, true)).trim_end_matches('/').to_string();
        let path = if key.is_empty() { format!("/{}", self.bucket) } else { path };
        let payload = body.as_ref().map_or(EMPTY_SHA256.to_string(), |(_, sha)| sha.clone());
        let time = sigv4::amz_time(SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_secs());
        let host = self.host();
        let signed = sigv4::sign(
            &Credentials { access_key: &self.access_key, secret: &self.secret, region: "auto" },
            &sigv4::Request { method, host: &host, path: &path, query, headers, payload_sha256: &payload, time: &time },
        );
        let query: String = query.iter().map(|(k, v)| format!("{}={}", sigv4::encode(k, false), sigv4::encode(v, false))).collect::<Vec<_>>().join("&");
        Transfer {
            method: method.into(),
            url: format!("https://{host}{path}{}{query}", if query.is_empty() { "" } else { "?" }),
            headers: signed.into_iter().filter(|(n, _)| n != "host").collect(),
            body: body.map(|(path, _)| path),
            form: vec![],
            output,
        }
    }

    /// A directory of this call's own for its bodies and answers: calls
    /// run on many threads at once, and one's files must not be
    /// another's. The caller removes it.
    fn fresh(&self) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = self.scratch.join(format!("call-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::create_dir_all(&dir);
        dir
    }
}

/// The text of each `<tag>` in an S3 XML answer, unescaped.
fn tags<'a>(xml: &'a str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    xml.split(&open)
        .skip(1)
        .filter_map(|rest| rest.split_once(&close).map(|(text, _)| text))
        .map(|text| text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
        .collect()
}

fn check(statuses: &[u16], what: &str, ok: &[u16]) -> Result<(), String> {
    let bad: Vec<String> = statuses.iter().enumerate().filter(|(_, s)| !ok.contains(s)).map(|(n, s)| format!("#{n}: HTTP {s}")).collect();
    if bad.is_empty() { Ok(()) } else { Err(format!("{what}: {} failed ({})", bad.len(), bad.iter().take(5).cloned().collect::<Vec<_>>().join(", "))) }
}

impl Bucket for R2Bucket {
    fn describe(&self) -> String {
        format!("the R2 bucket {}", self.bucket)
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
        let mut keys = vec![];
        let mut token: Option<String> = None;
        let dir = self.fresh();
        loop {
            let output = dir.join("list.xml");
            let mut query = vec![("list-type", "2"), ("max-keys", "1000"), ("prefix", prefix)];
            if let Some(token) = &token {
                query.push(("continuation-token", token));
            }
            let statuses = curl::run(&[self.transfer("GET", "", &query, &[], None, output.clone())])?;
            let xml = fs::read_to_string(&output).unwrap_or_default();
            check(&statuses, &format!("listing {}", self.bucket), &[200]).map_err(|e| format!("{e}: {}", xml.chars().take(300).collect::<String>()))?;
            keys.extend(tags(&xml, "Key"));
            token = tags(&xml, "NextContinuationToken").into_iter().next();
            if token.is_none() || tags(&xml, "IsTruncated").first().map(String::as_str) != Some("true") {
                break;
            }
        }
        let _ = fs::remove_dir_all(&dir);
        Ok(keys)
    }

    fn put(&self, objects: &[Put]) -> Result<(), String> {
        let mut transfers = vec![];
        let dir = self.fresh();
        for (n, object) in objects.iter().enumerate() {
            let body = dir.join(format!("put-{n}"));
            fs::write(&body, &object.bytes).map_err(|e| e.to_string())?;
            let sha = crate::release::sha256_hex(&object.bytes);
            let headers = [("Content-Type", object.meta.content_type.as_str()), ("Cache-Control", object.meta.cache_control.as_str())];
            transfers.push(self.transfer("PUT", &object.key, &[], &headers, Some((body, sha)), dir.join(format!("put-{n}.out"))));
        }
        let statuses = curl::run(&transfers);
        // What R2 said of the first it refused, before its answer goes.
        let said = statuses.as_ref().ok().and_then(|s| s.iter().position(|s| *s != 200)).and_then(|n| fs::read_to_string(dir.join(format!("put-{n}.out"))).ok()).unwrap_or_default();
        let _ = fs::remove_dir_all(&dir);
        check(&statuses?, &format!("putting objects into {}", self.bucket), &[200]).map_err(|e| format!("{e}: {}", said.chars().take(300).collect::<String>()))
    }

    fn get(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        let dir = self.fresh();
        let transfers: Vec<Transfer> = keys.iter().enumerate().map(|(n, key)| self.transfer("GET", key, &[], &[], None, dir.join(format!("get-{n}")))).collect();
        let statuses = curl::run(&transfers);
        let got = statuses.as_ref().ok().map(|statuses| statuses.iter().zip(&transfers).map(|(&s, t)| if s == 200 { fs::read(&t.output).ok() } else { None }).collect::<Vec<_>>());
        let _ = fs::remove_dir_all(&dir);
        check(&statuses?, &format!("getting objects of {}", self.bucket), &[200, 404])?;
        Ok(got.expect("the statuses were"))
    }

    fn delete(&self, keys: &[String]) -> Result<(), String> {
        let dir = self.fresh();
        let transfers: Vec<Transfer> = keys.iter().enumerate().map(|(n, key)| self.transfer("DELETE", key, &[], &[], None, dir.join(format!("delete-{n}")))).collect();
        let statuses = curl::run(&transfers);
        let _ = fs::remove_dir_all(&dir);
        check(&statuses?, &format!("deleting objects of {}", self.bucket), &[204, 200])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_s3_listing_is_read() {
        let xml = "<ListBucketResult><IsTruncated>true</IsTruncated><Contents><Key>a/b&amp;c</Key></Contents><Contents><Key>d</Key></Contents><NextContinuationToken>t1</NextContinuationToken></ListBucketResult>";
        assert_eq!(tags(xml, "Key"), ["a/b&c", "d"]);
        assert_eq!(tags(xml, "NextContinuationToken"), ["t1"]);
    }

    #[test]
    fn a_directory_bucket_keeps_objects_and_refuses_paths_out_of_it() {
        let root = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("bucket");
        let bucket = DirBucket { root: root.clone() };
        let meta = Meta { content_type: "application/octet-stream".into(), cache_control: "immutable".into() };
        bucket.put(&[Put { key: "ab/c/d.ter".into(), bytes: b"x".to_vec(), meta: meta.clone() }]).unwrap();
        assert_eq!(bucket.list("").unwrap(), ["ab/c/d.ter"]);
        assert_eq!(bucket.list("zz").unwrap(), Vec::<String>::new());
        assert_eq!(bucket.get(&["ab/c/d.ter".into(), "nope".into()]).unwrap(), [Some(b"x".to_vec()), None]);
        assert!(bucket.put(&[Put { key: "../x".into(), bytes: vec![], meta }]).is_err());
        bucket.delete(&["ab/c/d.ter".into()]).unwrap();
        assert!(bucket.list("").unwrap().is_empty());
    }
}
