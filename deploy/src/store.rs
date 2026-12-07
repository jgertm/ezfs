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

/// An object as a listing gives it: its key and when it was put,
/// seconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Listed {
    pub key: String,
    pub modified: u64,
}

pub trait Bucket: Sync {
    /// Where it is, to say so.
    fn describe(&self) -> String;
    /// Every key under `prefix`.
    fn list(&self, prefix: &str) -> Result<Vec<String>, String>;
    /// Every object there is, in the order of the keys: what the sweep
    /// goes through (`publish::sweep`). A publish does not.
    fn list_all(&self) -> Result<Vec<Listed>, String>;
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

    fn list_all(&self) -> Result<Vec<Listed>, String> {
        let objects = self.root.join("objects");
        self.list("")?
            .into_iter()
            .map(|key| {
                let modified = fs::metadata(objects.join(&key)).and_then(|m| m.modified()).map_err(|e| format!("{key}: {e}"))?;
                Ok(Listed { key, modified: modified.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) })
            })
            .collect()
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
    /// `list_all` reads one page after another: to compare with the
    /// parts side by side (`sweep --serial`).
    pub serial: bool,
}

/// Where the keys are cut for `list_all`: 512 places, every eighth
/// string of three hexadecimal digits. An object's key begins with 16
/// digits of its SHA-256 (`release::object_key`), so the cuts share
/// the objects out evenly, some 600 to a part of 310,000, a page each.
pub fn cuts() -> Vec<String> {
    (0..512).map(|n| format!("{:03x}", n * 8)).collect()
}

/// The parts the cuts make of every key there could be, each after a
/// key and up to and with another: before the first cut, between two,
/// after the last. Whatever a key is, it is in one part and no other.
pub fn parts(cuts: &[String]) -> Vec<(Option<String>, Option<String>)> {
    let ends = || cuts.iter().cloned().map(Some);
    std::iter::once(None).chain(ends()).zip(ends().chain(std::iter::once(None))).collect()
}

/// The objects of one part, in pages: `page` is given the key to start
/// after or the token of the page before, and answers a page in the
/// keys' order with the token of the next, if there is one. It is asked
/// until a key is past the part's end.
pub fn part(after: Option<&str>, through: Option<&str>, mut page: impl FnMut(Option<&str>, Option<&str>) -> Result<(Vec<Listed>, Option<String>), String>) -> Result<Vec<Listed>, String> {
    let mut listed = vec![];
    let mut token: Option<String> = None;
    loop {
        let (objects, next) = page(if token.is_none() { after } else { None }, token.as_deref())?;
        let within = objects.iter().take_while(|o| through.is_none_or(|end| o.key.as_str() <= end)).count();
        let past = within < objects.len();
        listed.extend(objects.into_iter().take(within));
        match next {
            Some(next) if !past => token = Some(next),
            _ => return Ok(listed),
        }
    }
}

/// Seconds since 1970 of an S3 listing's time, `2026-12-07T07:39:24.123Z`.
fn modified(time: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| time.get(range)?.parse::<u64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    // Days since 1970-01-01 of a date of the Gregorian calendar, the
    // year taken to begin in March: Howard Hinnant, "chrono-Compatible
    // Low-Level Date Algorithms", days_from_civil,
    // https://howardhinnant.github.io/date_algorithms.html.
    let year = if month <= 2 { year.checked_sub(1)? } else { year };
    let era = year / 400;
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day.checked_sub(1)?;
    let days = era * 146097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    Some(days.checked_sub(719468)? * 86400 + hour * 3600 + minute * 60 + second)
}

/// The objects of an S3 listing's page.
fn contents(xml: &str) -> Result<Vec<Listed>, String> {
    xml.split("<Contents>")
        .skip(1)
        .map(|object| {
            let key = tags(object, "Key").into_iter().next().ok_or("a listed object has no key")?;
            let modified = tags(object, "LastModified").first().and_then(|time| modified(time)).ok_or(format!("{key}: listed without the time it was put"))?;
            Ok(Listed { key, modified })
        })
        .collect()
}

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

impl R2Bucket {
    /// A page of a listing (ListObjectsV2), up to 1,000 objects: those
    /// under `prefix`, after the key `after` or from where `token` says
    /// the page before ended, and the token of the next.
    fn page(&self, prefix: &str, after: Option<&str>, token: Option<&str>) -> Result<(Vec<Listed>, Option<String>), String> {
        let dir = self.fresh();
        let output = dir.join("list.xml");
        let mut query = vec![("list-type", "2"), ("max-keys", "1000"), ("prefix", prefix)];
        if let Some(token) = token {
            query.push(("continuation-token", token));
        } else if let Some(after) = after {
            query.push(("start-after", after));
        }
        let statuses = curl::run(&[self.transfer("GET", "", &query, &[], None, output.clone())]);
        let xml = fs::read_to_string(&output).unwrap_or_default();
        let _ = fs::remove_dir_all(&dir);
        check(&statuses?, &format!("listing {}", self.bucket), &[200]).map_err(|e| format!("{e}: {}", xml.chars().take(300).collect::<String>()))?;
        let more = tags(&xml, "IsTruncated").first().map(String::as_str) == Some("true");
        Ok((contents(&xml)?, tags(&xml, "NextContinuationToken").into_iter().next().filter(|_| more)))
    }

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
        Ok(part(None, None, |after, token| self.page(prefix, after, token))?.into_iter().map(|o| o.key).collect())
    }

    /// The parts side by side (`cuts`), on the pool's threads: a page is
    /// a call of about half a second whatever is in it, and one after
    /// another the pages of 310,000 objects take over two minutes.
    fn list_all(&self) -> Result<Vec<Listed>, String> {
        if self.serial {
            return part(None, None, |after, token| self.page("", after, token));
        }
        let parts = parts(&cuts());
        let listed = laps::parallel::map(&parts, |_, (after, through)| part(after.as_deref(), through.as_deref(), |after, token| self.page("", after, token)));
        Ok(listed.into_iter().collect::<Result<Vec<_>, String>>()?.concat())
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

    /// Whatever the keys are, the parts hold each of them once: the
    /// objects' own, a key that is a cut, keys before the first cut and
    /// after the last, and pages that end anywhere.
    #[test]
    fn the_parts_of_a_listing_hold_every_key_once() {
        let mut keys: Vec<String> = (0..4096u64).map(|n| format!("{:016x}/assets/terrain/{n}.ter", n.wrapping_mul(0x9e37_79b9_7f4a_7c15))).collect();
        keys.extend(["!", "008", "00800", "7ff", "800", "A/b", "_manifests/000000000001-b.json.gz", "ff8", "ff8/x", "fff/x", "g", "zz/\u{10ffff}"].map(String::from));
        keys.sort();
        keys.dedup();
        for size in [1, 7, 1000] {
            let mut calls = 0;
            let mut page = |after: Option<&str>, token: Option<&str>| {
                calls += 1;
                let from = match (token, after) {
                    (Some(token), _) => token.parse::<usize>().unwrap(),
                    (None, Some(after)) => keys.partition_point(|k| k.as_str() <= after),
                    (None, None) => 0,
                };
                let to = (from + size).min(keys.len());
                Ok((keys[from..to].iter().map(|k| Listed { key: k.clone(), modified: 0 }).collect(), (to < keys.len()).then(|| to.to_string())))
            };
            let mut listed: Vec<String> = vec![];
            for (after, through) in parts(&cuts()) {
                listed.extend(part(after.as_deref(), through.as_deref(), &mut page).unwrap().into_iter().map(|o| o.key));
            }
            assert_eq!(listed, keys, "pages of {size}");
            // A part asks for its own keys' pages and at most one more.
            assert!(calls <= keys.len() / size + 2 * 513, "{calls} calls for pages of {size}");
        }
        assert_eq!(parts(&cuts()).len(), 513);
    }

    #[test]
    fn a_listing_says_when_each_object_was_put() {
        let xml = "<ListBucketResult><Contents><Key>a</Key><LastModified>2026-12-07T07:39:24.123Z</LastModified></Contents><Contents><Key>b</Key><LastModified>1970-01-01T00:00:00.000Z</LastModified></Contents><Contents><Key>c</Key><LastModified>2000-02-29T23:59:59Z</LastModified></Contents></ListBucketResult>";
        // 2026-12-07 07:39:24 UTC is 1796629164 and 2000-02-29 23:59:59
        // is 951868799 (Python's datetime).
        assert_eq!(contents(xml), Ok(vec![Listed { key: "a".into(), modified: 1796629164 }, Listed { key: "b".into(), modified: 0 }, Listed { key: "c".into(), modified: 951868799 }]));
        assert!(contents("<Contents><Key>a</Key></Contents>").is_err());
    }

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
