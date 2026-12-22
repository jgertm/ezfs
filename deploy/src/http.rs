//! HTTPS in the process: hyper over rustls, with the Mozilla roots of
//! webpki-roots, as deploy/load does. The tool runs the same on every
//! machine, whatever its curl, resolver and certificates.
//!
//! One client holds the connections of the whole process: a call reuses
//! a connection that an earlier call to the same host left open. It
//! speaks HTTP/1.1 only: over HTTP/2, data.ezfs.fly ends a connection
//! (GOAWAY) after some thousands of requests, and those in flight on it
//! fail. A call
//! runs up to `PARALLEL` of its requests at a time, because small
//! objects are held up by each request's round trip, not by the line.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream::{self, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

use crate::report::{Mark, say};

/// A part of a `multipart/form-data` body.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    /// A file's name, for a part that is a file.
    pub filename: Option<String>,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// What a request sends.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Empty,
    Bytes(Vec<u8>),
    Form(Vec<Part>),
}

/// One request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

/// One answer. `status` is 0 for a request that got no complete answer:
/// the connection failed or dropped, or the time ran out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    /// The first value of the header `name`, of any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// How many of one call's requests run at a time.
const PARALLEL: usize = 12;
/// The longest wait for a connection.
const CONNECT: Duration = Duration::from_secs(20);
/// The longest time a request takes, its body sent and its answer read.
const WHOLE: Duration = Duration::from_secs(600);
/// The boundary between the parts of a form. No part of this tool's
/// forms holds it: they are JSON, JavaScript and base64.
const BOUNDARY: &str = "ezfs-deploy-8e5c1f0a6b2d4c97";
/// What the requests say they come from.
const USER_AGENT: &str = "ezfs-deploy";

type Http = Client<hyper_rustls::HttpsConnector<HttpConnector>, Full<Bytes>>;

struct Shared {
    runtime: tokio::runtime::Runtime,
    client: Http,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        // ring needs no CMake, which aws-lc-rs does (deploy/load).
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .expect("ring has TLS 1.2 and 1.3")
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut connector = HttpConnector::new();
        connector.enforce_http(false);
        connector.set_connect_timeout(Some(CONNECT));
        let https = hyper_rustls::HttpsConnectorBuilder::new().with_tls_config(tls).https_or_http().enable_http1().wrap_connector(connector);
        let client = Client::builder(TokioExecutor::new()).pool_idle_timeout(Duration::from_secs(60)).build(https);
        Shared { runtime, client }
    })
}

/// A form's body.
pub fn form(parts: &[Part]) -> Vec<u8> {
    let mut body = vec![];
    for part in parts {
        let filename = part.filename.as_ref().map_or(String::new(), |f| format!("; filename=\"{f}\""));
        body.extend(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{}\"{filename}\r\nContent-Type: {}\r\n\r\n", part.name, part.content_type).as_bytes());
        body.extend(&part.bytes);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{BOUNDARY}--\r\n").as_bytes());
    body
}

async fn send(client: &Http, request: &Request) -> Result<Answer, String> {
    let mut builder = hyper::Request::builder().method(request.method.as_str()).uri(&request.url);
    // Cloudflare adds its Web Analytics script to a page asked for with
    // no Accept header, and the page's check then sees other bytes.
    for (name, value) in [("User-Agent", USER_AGENT), ("Accept", "*/*")] {
        if !request.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            builder = builder.header(name, value);
        }
    }
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let body = match &request.body {
        Body::Empty => vec![],
        Body::Bytes(bytes) => bytes.clone(),
        Body::Form(parts) => {
            builder = builder.header("Content-Type", format!("multipart/form-data; boundary={BOUNDARY}"));
            form(parts)
        }
    };
    let req = builder.body(Full::new(Bytes::from(body))).map_err(|e| e.to_string())?;
    let answer = tokio::time::timeout(WHOLE, async {
        let response = client.request(req).await.map_err(|e| format!("{e:?}"))?;
        let status = response.status().as_u16();
        let headers = response.headers().iter().map(|(n, v)| (n.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
        let body = response.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes().to_vec();
        Ok::<_, String>(Answer { status, headers, body })
    });
    answer.await.map_err(|_| format!("no answer in {} s", WHOLE.as_secs()))?
}

/// Sends the requests, up to `PARALLEL` at a time: their answers, in
/// the requests' order. A request with no answer says why on standard
/// error.
pub fn run(requests: &[Request]) -> Vec<Answer> {
    let Shared { runtime, client } = shared();
    let all = || {
        runtime.block_on(
            stream::iter(requests.iter().enumerate())
            .map(|(n, request)| async move {
                match send(client, request).await {
                    Ok(answer) => (n, answer),
                    Err(e) => {
                        say("network", Mark::Look, &format!("no answer: {} {}: {e}", request.method, request.url.split('?').next().unwrap_or("")));
                        (n, Answer::default())
                    }
                }
            })
            .buffer_unordered(PARALLEL)
            .collect::<Vec<(usize, Answer)>>(),
        )
    };
    // A caller on a runtime of its own (deploy/load) cannot block it:
    // the requests wait on a thread of their own.
    let answers = if tokio::runtime::Handle::try_current().is_ok() { std::thread::scope(|s| s.spawn(all).join().expect("the requests' thread")) } else { all() };
    let mut ordered = vec![Answer::default(); requests.len()];
    for (n, answer) in answers {
        ordered[n] = answer;
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// A server that answers each request only once `together`
    /// connections are open at the same time, or after two seconds of
    /// waiting for that, with how many there were, and with its body.
    fn answers_when_together(together: usize) -> u16 {
        use std::sync::{Condvar, Mutex};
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
                    let text = String::from_utf8_lossy(&head).to_lowercase();
                    let length: usize = text.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
                    let mut sent = vec![0; length];
                    stream.read_exact(&mut sent).unwrap();
                    let (count, all) = &*open;
                    *count.lock().unwrap() += 1;
                    all.notify_all();
                    let (seen, _) = all.wait_timeout_while(count.lock().unwrap(), Duration::from_secs(2), |n| *n < together).unwrap();
                    let body = format!("{} {}", *seen, String::from_utf8_lossy(&sent));
                    drop(seen);
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nX-Seen: yes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                });
            }
        });
        port
    }

    /// The requests of one call to one host run side by side from the
    /// start, and each answer comes back in its request's place.
    #[test]
    fn requests_to_one_host_run_side_by_side() {
        let port = answers_when_together(3);
        let requests: Vec<Request> = (0..3)
            .map(|n| Request { method: "PUT".into(), url: format!("http://127.0.0.1:{port}/{n}"), headers: vec![], body: Body::Bytes(format!("body {n}").into_bytes()) })
            .collect();
        let answers = run(&requests);
        assert_eq!(answers.iter().map(|a| a.status).collect::<Vec<_>>(), [200, 200, 200]);
        assert_eq!(answers.iter().map(|a| String::from_utf8_lossy(&a.body).into_owned()).collect::<Vec<_>>(), ["3 body 0", "3 body 1", "3 body 2"]);
        assert_eq!(answers[0].header("x-seen"), Some("yes"));
    }

    #[test]
    fn a_closed_port_gives_no_answer() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let answers = run(&[Request { method: "GET".into(), url: format!("http://127.0.0.1:{port}/"), headers: vec![], body: Body::Empty }]);
        assert_eq!(answers[0].status, 0);
    }

    #[test]
    fn a_forms_parts_are_named_and_typed() {
        let body = form(&[
            Part { name: "metadata".into(), filename: None, content_type: "application/json".into(), bytes: b"{}".to_vec() },
            Part { name: "worker.js".into(), filename: Some("worker.js".into()), content_type: "application/javascript+module".into(), bytes: b"x".to_vec() },
        ]);
        let text = String::from_utf8(body).unwrap();
        assert!(text.contains("name=\"metadata\"\r\nContent-Type: application/json\r\n\r\n{}\r\n"));
        assert!(text.contains("name=\"worker.js\"; filename=\"worker.js\"\r\nContent-Type: application/javascript+module\r\n\r\nx\r\n"));
        assert!(text.ends_with(&format!("--{BOUNDARY}--\r\n")));
    }
}
