//! HTTPS through `curl`, as the keeper reaches vast.ai
//! (tools/keeper/src/vast.rs): `curl` is on every machine this runs on,
//! and with it this tool needs no TLS of its own. Everything secret
//! (the API token, a signature) reaches curl on its standard input as a
//! config file, never on its command line, where any user's `ps` would
//! show it. Many transfers go to one curl at a time, each with its own
//! options (`next`), so that thousands of files are not thousands of
//! processes; a curl runs up to `PARALLEL` of its transfers at a time,
//! because small objects are held up by each request's round trip, not
//! by the line.
//!
//! Each host is looked up once, by the system's resolver, and curl is
//! given its addresses (`resolve`). A curl's own lookups failed at once
//! ("Could not resolve host") for 898 of 114,768 puts on a BuildBuddy
//! runner, where about 100 transfers ran at a time.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// One request: its body from a file, its answer to a file.
#[derive(Clone)]
pub struct Transfer {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// The body: a file sent as it is.
    pub body: Option<PathBuf>,
    /// A multipart form's parts, each a curl `form` value (`name=<file;type=...`).
    pub form: Vec<String>,
    pub output: PathBuf,
}

/// How many of one curl's transfers run at a time.
const PARALLEL: usize = 12;

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A URL's host and port, for `resolve`: none for an address, which
/// needs no lookup.
fn host_port(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let default = match scheme {
        "https" => 443,
        "http" => 80,
        _ => return None,
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        _ => (authority, default),
    };
    if host.is_empty() || host.starts_with('[') || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    Some((host.to_string(), port))
}

/// The addresses of each host the transfers go to, as `resolve` takes
/// them (`a,b,[c]`). Each host is looked up once in the process. A
/// host that the lookup fails for is left to curl, whose error the put
/// then retries.
fn addresses(transfers: &[Transfer]) -> BTreeMap<(String, u16), String> {
    static KNOWN: std::sync::Mutex<BTreeMap<(String, u16), String>> = std::sync::Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().expect("not poisoned");
    for key in transfers.iter().filter_map(|t| host_port(&t.url)) {
        if known.contains_key(&key) {
            continue;
        }
        let Ok(found) = (key.0.as_str(), key.1).to_socket_addrs() else { continue };
        let mut ips: Vec<String> = found.map(|a| if a.is_ipv6() { format!("[{}]", a.ip()) } else { a.ip().to_string() }).collect();
        ips.dedup();
        if !ips.is_empty() {
            known.insert(key, ips.join(","));
        }
    }
    known.clone()
}

/// The config file for `transfers`: what curl reads on its standard
/// input. `addresses` are those of the hosts (`addresses`).
pub fn config(transfers: &[Transfer], addresses: &BTreeMap<(String, u16), String>) -> String {
    let mut config = String::new();
    if transfers.len() > 1 {
        // Global: holds across every `next`. `parallel-immediate`: each
        // transfer connects at once. Without it curl 8 holds every later
        // transfer to a host back until the first has ended, in case
        // its connection could carry them too (HTTP/2; R2's S3 endpoint
        // answers HTTP/1.1, which cannot), and counts that wait against
        // their `connect-timeout`: with a first transfer of over 20 s,
        // one build's list of 310,000 objects, the others ended with
        // "Operation timed out after 20002 milliseconds with 0 bytes
        // received", never having connected.
        config += &format!("parallel\nparallel-immediate\nparallel-max = {PARALLEL}\n");
    }
    for (n, t) in transfers.iter().enumerate() {
        if n > 0 {
            config += "next\n";
        }
        config += &format!("url = {}\nrequest = {}\noutput = {}\n", quoted(&t.url), quoted(&t.method), quoted(&t.output.to_string_lossy()));
        if let Some(ips) = host_port(&t.url).and_then(|key| addresses.get(&key).map(|ips| (key, ips))) {
            let ((host, port), ips) = ips;
            config += &format!("resolve = {}\n", quoted(&format!("{host}:{port}:{ips}")));
        }
        config += "silent\nshow-error\nwrite-out = \"%{urlnum} %{http_code} connected=%{time_connect} tls=%{time_appconnect} first-byte=%{time_starttransfer} total=%{time_total} ip=%{remote_ip} http=%{http_version} exit=%{exitcode}\\n\"\nconnect-timeout = 20\nmax-time = 600\n";
        for (name, value) in &t.headers {
            config += &format!("header = {}\n", quoted(&format!("{name}: {value}")));
        }
        if let Some(body) = &t.body {
            config += &format!("data-binary = {}\n", quoted(&format!("@{}", body.to_string_lossy())));
        }
        for part in &t.form {
            config += &format!("form = {}\n", quoted(part));
        }
    }
    config
}

/// Runs the transfers in one curl, in order: the status of each, 0 for
/// one that got no answer.
pub fn run(transfers: &[Transfer]) -> Result<Vec<u16>, String> {
    if transfers.is_empty() {
        return Ok(vec![]);
    }
    // The pinned curl that Bazel gives (deploy/BUILD.bazel), not the
    // host's: an older curl lacks the --write-out variables used here.
    let program = std::env::var_os("CURL").unwrap_or_else(|| "curl".into());
    let mut child = Command::new(program)
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    child.stdin.take().expect("piped").write_all(config(transfers, &addresses(transfers)).as_bytes()).map_err(|e| format!("curl: {e}"))?;
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let statuses = statuses(&stdout, transfers.len()).map_err(|e| format!("{e}: {}", stderr.trim()))?;
    // A transfer with no answer has no status to say why: curl said,
    // and its line says how far it got (connected, TLS, first byte) and
    // to which address.
    if statuses.contains(&0) {
        if !stderr.trim().is_empty() {
            eprintln!("{}", stderr.trim().lines().take(5).collect::<Vec<_>>().join("\n"));
        }
        for line in stdout.lines().filter(|l| l.split_whitespace().nth(1) == Some("000") || l.split_whitespace().any(|w| w.starts_with("exit=") && w != "exit=0")).take(5) {
            let n: usize = line.split_whitespace().next().and_then(|w| w.parse().ok()).unwrap_or(0);
            eprintln!("no answer: {} {}: {line}", transfers[n].method, transfers[n].url.split('?').next().unwrap_or(""));
        }
    }
    Ok(statuses)
}

/// Each transfer's status from curl's lines, `<transfer> <status>`, which
/// come in the order the transfers ended.
fn statuses(lines: &str, transfers: usize) -> Result<Vec<u16>, String> {
    let mut statuses: Vec<Option<u16>> = vec![None; transfers];
    for line in lines.lines() {
        let mut words = line.split_whitespace();
        let (Some(n), Some(status)) = (words.next().and_then(|w| w.parse::<usize>().ok()), words.next()) else {
            return Err(format!("curl said {line:?}"));
        };
        // A transfer curl ended in an error has no answer to trust, whatever
        // status came first: a body cut short has the status 200.
        let ended_well = words.clone().all(|w| w.strip_prefix("exit=").is_none_or(|code| code == "0"));
        *statuses.get_mut(n).ok_or_else(|| format!("curl numbered a transfer {n} of {transfers}"))? = Some(if ended_well { status.parse().unwrap_or(0) } else { 0 });
    }
    let answered = statuses.iter().flatten().count();
    if answered != transfers {
        return Err(format!("curl answered {answered} of {transfers} transfers"));
    }
    Ok(statuses.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_transfer_has_its_own_options_and_quotes_hold() {
        let t = |url: &str| Transfer {
            method: "PUT".into(),
            url: url.into(),
            headers: vec![("Authorization".into(), "Bearer a\"b".into())],
            body: Some("/tmp/x".into()),
            form: vec![],
            output: "/tmp/out".into(),
        };
        let addresses = BTreeMap::from([(("a".to_string(), 443), "192.0.2.1,[2001:db8::1]".to_string())]);
        let config = config(&[t("https://a/1"), t("https://a/2")], &addresses);
        assert_eq!(config.matches("next\n").count(), 1);
        assert_eq!(config.matches("resolve = \"a:443:192.0.2.1,[2001:db8::1]\"\n").count(), 2);
        assert!(config.contains("header = \"Authorization: Bearer a\\\"b\"\n"));
        assert!(config.contains("data-binary = \"@/tmp/x\"\n"));
        assert!(config.starts_with("parallel\nparallel-immediate\n"));
    }

    /// A server that answers each request only once `together`
    /// connections are open at the same time, or after two seconds of
    /// waiting for that, with how many there were.
    fn answers_when_together(together: usize) -> u16 {
        use std::io::Read;
        use std::sync::{Arc, Condvar, Mutex};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let open = Arc::new((Mutex::new(0usize), Condvar::new()));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, open) = (stream.unwrap(), open.clone());
                std::thread::spawn(move || {
                    let mut head = vec![];
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                        head.push(byte[0]);
                    }
                    let (count, all) = &*open;
                    *count.lock().unwrap() += 1;
                    all.notify_all();
                    let (seen, _) = all.wait_timeout_while(count.lock().unwrap(), std::time::Duration::from_secs(2), |n| *n < together).unwrap();
                    let body = seen.to_string();
                    drop(seen);
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                });
            }
        });
        port
    }

    /// The transfers of one curl to one host run side by side from the
    /// start: none waits for the first to end. (When they did, the ones
    /// behind a long first transfer timed out without connecting.)
    #[test]
    fn transfers_to_one_host_do_not_wait_for_the_first() {
        let port = answers_when_together(3);
        let dir = std::env::temp_dir().join(format!("ezfs-curl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let transfers: Vec<Transfer> = (0..3)
            .map(|n| Transfer { method: "GET".into(), url: format!("http://127.0.0.1:{port}/{n}"), headers: vec![], body: None, form: vec![], output: dir.join(format!("{n}")) })
            .collect();
        assert_eq!(run(&transfers), Ok(vec![200, 200, 200]));
        let together: Vec<String> = transfers.iter().map(|t| std::fs::read_to_string(&t.output).unwrap()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(together, ["3", "3", "3"], "how many transfers were connected when each was answered");
    }

    #[test]
    fn hosts_are_named_with_their_ports_and_addresses_are_not() {
        assert_eq!(host_port("https://x.r2.cloudflarestorage.com/b/k?x=1"), Some(("x.r2.cloudflarestorage.com".into(), 443)));
        assert_eq!(host_port("http://localhost:8765/"), Some(("localhost".into(), 8765)));
        assert_eq!(host_port("http://127.0.0.1:8765/"), None);
        assert_eq!(host_port("http://[::1]:8765/"), None);
        assert_eq!(host_port("https://a"), Some(("a".into(), 443)));
    }

    #[test]
    fn statuses_are_put_in_the_transfers_order() {
        assert_eq!(statuses("2 404\n0 200\n1 000\n", 3), Ok(vec![200, 0, 404]));
        assert_eq!(statuses("0 200 exit=0\n1 200 exit=18\n", 2), Ok(vec![200, 0]));
        assert!(statuses("0 200\n", 2).is_err());
        assert!(statuses("5 200\n", 2).is_err());
    }
}
