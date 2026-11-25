//! Bazel's remote executor, as Bazel sees it: gRPC over HTTP/2 without
//! TLS, on the loopback interface.
//!
//! `GetCapabilities` is answered here (`capabilities.rs`). Every other
//! call is real remote work: the keeper rents a worker if it has none,
//! and passes the call through the tunnel to NativeLink unchanged,
//! request and response streamed, trailers and all. If no worker can be
//! had, the call fails with `UNAVAILABLE` and a message saying why and
//! what to do instead.

use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::client::conn::http2::SendRequest;
use hyper::header::{CONTENT_TYPE, HeaderValue};
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::net::{TcpListener, TcpStream};

use crate::Keeper;
use crate::capabilities;

type Body = BoxBody<Bytes, hyper::Error>;

const GET_CAPABILITIES: &str = "/build.bazel.remote.execution.v2.Capabilities/GetCapabilities";

/// HTTP/2 flow-control windows. The defaults, 64 KiB, would hold an
/// upload through the tunnel to a window per round trip.
const STREAM_WINDOW: u32 = 8 << 20;
const CONNECTION_WINDOW: u32 = 32 << 20;

/// gRPC's status codes: https://grpc.github.io/grpc/core/md_doc_statuscodes.html
pub const UNAVAILABLE: u16 = 14;

/// A response that is only a gRPC status, as "Trailers-Only".
fn status(code: u16, message: &str) -> Response<Body> {
    // grpc-message is percent-encoded UTF-8.
    let encoded: String = message
        .bytes()
        .map(|b| match b {
            b' '..=b'~' if b != b'%' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    let mut response = Response::new(Empty::new().map_err(|never| match never {}).boxed());
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc"));
    headers.insert("grpc-status", HeaderValue::from(code));
    headers.insert("grpc-message", HeaderValue::from_str(&encoded).unwrap_or(HeaderValue::from_static("")));
    response
}

fn capabilities() -> Response<Body> {
    let message = capabilities::frame(&capabilities::server_capabilities());
    let trailers = {
        let mut trailers = hyper::HeaderMap::new();
        trailers.insert("grpc-status", HeaderValue::from_static("0"));
        trailers
    };
    let body = Full::new(Bytes::from(message))
        .with_trailers(async move { Some(Ok(trailers)) })
        .map_err(|never| match never {})
        .boxed();
    let mut response = Response::new(body);
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc"));
    response
}

async fn handle(keeper: Arc<Keeper>, request: Request<Incoming>) -> Result<Response<Body>, Infallible> {
    let method = request.uri().path().to_string();
    keeper.journal(&method);
    if method == GET_CAPABILITIES {
        return Ok(capabilities());
    }
    // Held until the response has been sent in full: the worker is busy.
    let busy = keeper.busy();
    let connections = match keeper.worker().await {
        Ok(connections) => connections,
        Err(why) => return Ok(status(UNAVAILABLE, &why)),
    };
    match forward(&connections, request).await {
        Ok(response) => Ok(response.map(|body| {
            body.map_frame(move |frame| {
                let _ = &busy;
                frame
            })
            .boxed()
        })),
        Err(e) => {
            keeper.lost(&e);
            Ok(status(UNAVAILABLE, &format!("flightsim keeper: the GPU worker did not answer: {e}")))
        }
    }
}

/// HTTP/2 connections to NativeLink, used in turn. Each is a channel of
/// its own through the SSH tunnel, and SSH limits how much each channel
/// has in flight: several carry an upload faster than one.
pub struct Connections {
    ports: Vec<u16>,
    open: tokio::sync::Mutex<Vec<Option<SendRequest<Incoming>>>>,
    next: std::sync::atomic::AtomicUsize,
}

/// Connections to keep open, spread over the tunnels.
const CONNECTIONS: usize = 16;

impl Connections {
    pub fn new(ports: Vec<u16>) -> Connections {
        Connections {
            ports,
            open: tokio::sync::Mutex::new((0..CONNECTIONS).map(|_| None).collect()),
            next: Default::default(),
        }
    }

    async fn sender(&self) -> Result<(SendRequest<Incoming>, u16), String> {
        let slot = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % CONNECTIONS;
        let port = self.ports[slot % self.ports.len()];
        let mut open = self.open.lock().await;
        if let Some(sender) = &open[slot]
            && !sender.is_closed()
        {
            return Ok((sender.clone(), port));
        }
        let stream = TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| e.to_string())?;
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        let (sender, connection) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
            .initial_stream_window_size(STREAM_WINDOW)
            .initial_connection_window_size(CONNECTION_WINDOW)
            .handshake(TokioIo::new(stream))
            .await
            .map_err(|e| e.to_string())?;
        tokio::spawn(connection);
        open[slot] = Some(sender.clone());
        Ok((sender, port))
    }
}

/// Passes one call to NativeLink at the local end of the tunnel.
async fn forward(connections: &Connections, request: Request<Incoming>) -> Result<Response<Incoming>, String> {
    let (mut sender, port) = connections.sender().await?;
    sender.ready().await.map_err(|e| e.to_string())?;
    let (mut parts, body) = request.into_parts();
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    parts.uri = format!("http://127.0.0.1:{port}{path}").parse().map_err(|e: hyper::http::uri::InvalidUri| e.to_string())?;
    sender.send_request(Request::from_parts(parts, body)).await.map_err(|e| e.to_string())
}

/// Whether NativeLink answers through the tunnel at `port`: its own
/// capabilities, with gRPC status 0.
pub async fn answers(port: u16) -> bool {
    let call = async {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        let (mut sender, connection) =
            hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(stream)).await.ok()?;
        tokio::spawn(connection);
        let request = Request::post(format!("http://127.0.0.1:{port}{GET_CAPABILITIES}"))
            .header(CONTENT_TYPE, "application/grpc")
            .header("te", "trailers")
            .body(Full::new(Bytes::from(capabilities::frame(&[]))))
            .ok()?;
        let response = sender.send_request(request).await.ok()?;
        let in_headers = response.headers().get("grpc-status").cloned();
        let collected = response.into_body().collect().await.ok()?;
        let code = in_headers.or_else(|| collected.trailers().and_then(|t| t.get("grpc-status").cloned()))?;
        Some(code == "0")
    };
    matches!(tokio::time::timeout(std::time::Duration::from_secs(10), call).await, Ok(Some(true)))
}

/// Serves Bazel on `listener` for ever.
pub async fn serve(listener: TcpListener, keeper: Arc<Keeper>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let _ = stream.set_nodelay(true);
        let keeper = keeper.clone();
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |request| handle(keeper.clone(), request));
            let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                .initial_stream_window_size(STREAM_WINDOW)
                .initial_connection_window_size(CONNECTION_WINDOW)
                .max_concurrent_streams(1000)
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
}
