//! HTTPS through `curl`, as the keeper reaches vast.ai
//! (tools/keeper/src/vast.rs): `curl` is on every machine this runs on,
//! and with it this tool needs no TLS of its own. Everything secret
//! (the API token, a signature) reaches curl on its standard input as a
//! config file, never on its command line, where any user's `ps` would
//! show it. Many transfers go to one curl at a time, each with its own
//! options (`next`), so that thousands of files are not thousands of
//! processes.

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

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The config file for `transfers`: what curl reads on its standard input.
pub fn config(transfers: &[Transfer]) -> String {
    let mut config = String::new();
    for (n, t) in transfers.iter().enumerate() {
        if n > 0 {
            config += "next\n";
        }
        config += &format!("url = {}\nrequest = {}\noutput = {}\n", quoted(&t.url), quoted(&t.method), quoted(&t.output.to_string_lossy()));
        config += "silent\nshow-error\nwrite-out = \"%{http_code}\\n\"\nconnect-timeout = 20\nmax-time = 600\n";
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
    let statuses: Vec<u16> = String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().parse().unwrap_or(0)).collect();
    if statuses.len() != transfers.len() {
        return Err(format!(
            "curl answered {} of {} transfers: {}",
            statuses.len(),
            transfers.len(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(statuses)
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
    }
}
