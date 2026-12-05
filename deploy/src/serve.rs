//! A plain file server standing in for Cloudflare, for the tests: no
//! logic of the site's. On one port the Worker's static assets as the
//! release lays them out, each with the headers its `_headers` gives
//! (`/` is `index.html`, as the assets' `auto-trailing-slash` serves
//! it); on another the data origin, each object of the release by its
//! key with its type and caching, and the CORS headers R2's custom
//! domain sends the site's origin. What the Worker's script answers
//! (telemetry, a build's code refused) is not here: its test is
//! tests/worker.rs.
//!
//!     serve 0 --address 127.0.0.1 --release release.json --data-port 47912 --allow-origin http://localhost:<port>

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use clap::Parser;
use deploy::publish::{IMMUTABLE, bytes};
use deploy::release::{Entry, Release};

#[derive(Parser)]
#[command(about = "Serves a release as Cloudflare would: static assets with their _headers, and the data bucket")]
struct Cli {
    /// Port of the static assets; 0 for any free one, which is printed
    port: u16,
    #[arg(long, default_value = "127.0.0.1")]
    address: std::net::IpAddr,
    /// The release: its `apex/` beside it is served on `port`, its
    /// objects on `data_port`
    #[arg(long)]
    release: PathBuf,
    /// Where the site's files are that the objects' bytes come from
    #[arg(long, default_value = ".")]
    site: PathBuf,
    /// Port of the data origin; 0 for any free one, which is printed
    #[arg(long)]
    data_port: u16,
    /// The origin the data origin allows (CORS); by default the assets'
    #[arg(long)]
    allow_origin: Option<String>,
}

/// `_headers`: each rule a path pattern (one `*` at most) and headers.
fn rules(file: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut rules: Vec<(String, Vec<(String, String)>)> = vec![];
    for line in file.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            rules.push((line.trim().to_string(), vec![]));
        } else if let (Some(rule), Some((name, value))) = (rules.last_mut(), line.trim().split_once(':')) {
            rule.1.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    rules
}

fn matches(pattern: &str, path: &str) -> bool {
    match pattern.split_once('*') {
        Some((before, after)) => path.len() >= before.len() + after.len() && path.starts_with(before) && path.ends_with(after),
        None => pattern == path,
    }
}

struct Site {
    apex: PathBuf,
    rules: Vec<(String, Vec<(String, String)>)>,
    objects: BTreeMap<String, Entry>,
    site: PathBuf,
    allow: String,
}

fn with(mut response: Response, headers: &[(String, String)]) -> Response {
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name.as_str()), HeaderValue::try_from(value.as_str())) {
            response.headers_mut().append(name, value);
        }
    }
    response
}

async fn asset(State(site): State<Arc<Site>>, uri: Uri) -> Response {
    let path = match uri.path() {
        "/" => "/index.html",
        path => path,
    };
    let relative = path.trim_start_matches('/');
    if relative.split('/').any(|p| p.is_empty() || p == ".." || p == ".") || relative == "_headers" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(body) = tokio::fs::read(site.apex.join(relative)).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers: Vec<(String, String)> = site.rules.iter().filter(|(p, _)| matches(p, path)).flat_map(|(_, h)| h.clone()).collect();
    let content_type = site::content_type(Path::new(relative));
    with(([("content-type", content_type)], body).into_response(), &headers)
}

async fn object(State(site): State<Arc<Site>>, uri: Uri, request: HeaderMap) -> Response {
    let Some(entry) = site.objects.get(uri.path().trim_start_matches('/')) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(body) = bytes(entry, &site.site, &site.apex) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut headers = vec![("Content-Type".to_string(), entry.content_type.clone()), ("Cache-Control".to_string(), IMMUTABLE.to_string())];
    if request.get("origin").and_then(|o| o.to_str().ok()) == Some(site.allow.as_str()) {
        headers.push(("Access-Control-Allow-Origin".into(), site.allow.clone()));
        headers.push(("Vary".into(), "Origin".into()));
    }
    with(body.into_response(), &headers)
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> std::io::Result<()> {
    let cli = Cli::parse();
    let release: Release = serde_json::from_slice(&std::fs::read(&cli.release)?).map_err(std::io::Error::other)?;
    let apex = cli.release.parent().unwrap_or(Path::new("")).join("apex");
    let rules = rules(&std::fs::read_to_string(apex.join("_headers"))?);
    let listener = tokio::net::TcpListener::bind((cli.address, cli.port)).await?;
    let port = listener.local_addr()?.port();
    let data = tokio::net::TcpListener::bind((cli.address, cli.data_port)).await?;
    let data_port = data.local_addr()?.port();
    let site = Arc::new(Site {
        apex,
        rules,
        objects: release.objects.iter().map(|o| (o.path.clone(), o.clone())).collect(),
        site: cli.site,
        allow: cli.allow_origin.unwrap_or_else(|| format!("http://localhost:{port}")),
    });
    // What gallery::serve waits for.
    println!("ezfs at http://localhost:{port}/ (the release {}, its data on port {data_port})", release.build);
    let assets = axum::serve(listener, Router::new().fallback(asset).with_state(site.clone()));
    let objects = axum::serve(data, Router::new().fallback(object).with_state(site));
    tokio::try_join!(async { assets.await }, async { objects.await })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_rules_are_read_and_matched_as_cloudflares() {
        let rules = rules("/*\n  X-A: 1\n  Content-Security-Policy: default-src 'none'; img-src data:\n/app/app/app_bg.wasm\n  X-B: 2\n");
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].1[1], ("Content-Security-Policy".into(), "default-src 'none'; img-src data:".into()));
        assert!(matches("/*", "/web/index.html"));
        assert!(matches("/app/*.wasm", "/app/app/app_bg.wasm"));
        assert!(!matches("/app/app/app_bg.wasm", "/app/app/app.js"));
    }
}
