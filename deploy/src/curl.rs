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

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// One request: its body from a file, its answer to a file.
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

/// The config file for `transfers`: what curl reads on its standard input.
pub fn config(transfers: &[Transfer]) -> String {
    let mut config = String::new();
    if transfers.len() > 1 {
        // Global: holds across every `next`.
        config += &format!("parallel\nparallel-max = {PARALLEL}\n");
    }
    for (n, t) in transfers.iter().enumerate() {
        if n > 0 {
            config += "next\n";
        }
        config += &format!("url = {}\nrequest = {}\noutput = {}\n", quoted(&t.url), quoted(&t.method), quoted(&t.output.to_string_lossy()));
        config += "silent\nshow-error\nwrite-out = \"%{urlnum} %{http_code} connected=%{time_connect} tls=%{time_appconnect} first-byte=%{time_starttransfer} total=%{time_total} ip=%{remote_ip} http=%{http_version}\\n\"\nconnect-timeout = 20\nmax-time = 600\n";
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
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    child.stdin.take().expect("piped").write_all(config(transfers).as_bytes()).map_err(|e| format!("curl: {e}"))?;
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
        for line in stdout.lines().filter(|l| l.split_whitespace().nth(1) == Some("000")).take(5) {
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
        *statuses.get_mut(n).ok_or_else(|| format!("curl numbered a transfer {n} of {transfers}"))? = Some(status.parse().unwrap_or(0));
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
        let config = config(&[t("https://a/1"), t("https://a/2")]);
        assert_eq!(config.matches("next\n").count(), 1);
        assert!(config.contains("header = \"Authorization: Bearer a\\\"b\"\n"));
        assert!(config.contains("data-binary = \"@/tmp/x\"\n"));
        assert!(config.starts_with("parallel\n"));
    }

    #[test]
    fn statuses_are_put_in_the_transfers_order() {
        assert_eq!(statuses("2 404\n0 200\n1 000\n", 3), Ok(vec![200, 0, 404]));
        assert!(statuses("0 200\n", 2).is_err());
        assert!(statuses("5 200\n", 2).is_err());
    }
}
