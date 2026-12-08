//! Bazel's remote executor, as Bazel sees it: gRPC over HTTP/2 without
//! TLS, on the loopback interface.
//!
//! `GetCapabilities` is answered here (`capabilities.rs`). Every other
//! call is real remote work, for the pool its `x-ezfs-pool` header
//! names (`pool.rs`), `shared` without one: the keeper rents that pool's
//! worker if it has none, and passes the call through the tunnel to its
//! NativeLink unchanged, request and response streamed, trailers and
//! all. It reads the operations that come back on `Execute` and
//! `WaitExecution` to follow each action. If no worker can be had, the
//! call fails with `UNAVAILABLE` and a message saying why and what to do
//! instead; if the worker goes away during a call, the call ends with
//! `UNAVAILABLE` too, and Bazel tries again, on the next worker.

use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::client::conn::http2::SendRequest;
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderValue};
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::net::{TcpListener, TcpStream};

use crate::capabilities;
use crate::pool::{self, Kind, Watched};
use crate::track;
use crate::Keeper;

type Body = BoxBody<Bytes, hyper::Error>;

const GET_CAPABILITIES: &str = "/build.bazel.remote.execution.v2.Capabilities/GetCapabilities";
/// The header tools/bazel adds: the checkout a build is of, for the journal.
const CHECKOUT: &str = "x-ezfs-checkout";
/// The calls whose responses are the operations of an action.
const EXECUTE: [&str; 2] =
    ["/build.bazel.remote.execution.v2.Execution/Execute", "/build.bazel.remote.execution.v2.Execution/WaitExecution"];

/// HTTP/2 flow-control windows. The defaults, 64 KiB, would hold an
/// upload through the tunnel to a window per round trip.
const STREAM_WINDOW: u32 = 8 << 20;
const CONNECTION_WINDOW: u32 = 32 << 20;

/// gRPC's status codes: https://grpc.github.io/grpc/core/md_doc_statuscodes.html
pub const UNAVAILABLE: u16 = 14;
pub const INVALID_ARGUMENT: u16 = 3;
pub const FAILED_PRECONDITION: u16 = 9;

/// `grpc-message` is percent-encoded UTF-8.
pub fn grpc_message(message: &str) -> HeaderValue {
    let encoded: String = message
        .bytes()
        .map(|b| match b {
            b' '..=b'~' if b != b'%' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    HeaderValue::from_str(&encoded).unwrap_or(HeaderValue::from_static(""))
}

/// A response that is only a gRPC status, as "Trailers-Only".
fn status(code: u16, message: &str) -> Response<Body> {
    let mut response = Response::new(Empty::new().map_err(|never| match never {}).boxed());
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc"));
    headers.insert("grpc-status", HeaderValue::from(code));
    headers.insert("grpc-message", grpc_message(message));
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
    let named = request.headers().get(pool::HEADER).map(|value| value.to_str().unwrap_or("?").to_string());
    let kind = match named.as_deref().map(Kind::named) {
        None => Kind::Shared,
        Some(Some(kind)) => kind,
        Some(None) => {
            return Ok(status(
                INVALID_ARGUMENT,
                &format!("ezfs keeper: no pool is called {:?}: shared, bench or mac", named.unwrap_or_default()),
            ));
        }
    };
    let pool = keeper.pool(kind).clone();
    // Held until the response has been sent in full: the worker is busy.
    let busy = pool.busy();
    let connections = match pool.worker().await {
        Ok(connections) => connections,
        // The Mac not there is not for Bazel to try again: it fails the
        // action at once, with the message.
        Err(why) => return Ok(status(if kind == Kind::Mac { FAILED_PRECONDITION } else { UNAVAILABLE }, &why)),
    };
    let metadata = EXECUTE.contains(&method.as_str()).then(|| {
        let mut metadata = track::metadata(request.headers().get(track::METADATA_HEADER).map(|value| value.as_bytes()));
        metadata.checkout = request.headers().get(CHECKOUT).and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
        metadata
    });
    // An action of the gallery is asked for behind the tests: Bazel
    // gives a build one priority, and the keeper sees which action a
    // call is for.
    let behind = metadata.as_ref().filter(|_| kind == Kind::Shared && method == EXECUTE[0]).and_then(|metadata| track::priority(&metadata.mnemonic));
    let request = match behind {
        Some(priority) => {
            let (mut parts, body) = request.into_parts();
            let asked = match body.collect().await {
                Ok(asked) => asked.to_bytes(),
                Err(e) => return Ok(status(UNAVAILABLE, &format!("ezfs keeper: the call was not read: {e}"))),
            };
            let asked = track::with_priority(&asked, priority).map_or(asked, Bytes::from);
            parts.headers.remove(CONTENT_LENGTH);
            Request::from_parts(parts, Full::new(asked).map_err(|never| match never {}).boxed())
        }
        None => request.map(|body| body.boxed()),
    };
    let tracked = metadata.map(|metadata| pool.begin(&metadata));
    match forward(&connections, request).await {
        Ok(response) => {
            let closed = connections.closed();
            Ok(response.map(|body| Watched::new(body, busy, tracked, closed).boxed()))
        }
        Err(e) => {
            pool.lost(&e);
            Ok(status(UNAVAILABLE, &format!("ezfs keeper: the GPU worker did not answer: {e}")))
        }
    }
}

/// HTTP/2 connections to NativeLink, used in turn. Each is a channel of
/// its own through the SSH tunnel, and SSH limits how much each channel
/// has in flight: several carry an upload faster than one.
pub struct Connections {
    ports: Vec<u16>,
    open: tokio::sync::Mutex<Vec<Option<SendRequest<Body>>>>,
    next: std::sync::atomic::AtomicUsize,
    /// Turns true when the pool gives the worker back.
    closed: tokio::sync::watch::Sender<bool>,
}

/// Connections to keep open, spread over the tunnels.
const CONNECTIONS: usize = 16;

impl Connections {
    pub fn new(ports: Vec<u16>) -> Connections {
        Connections {
            ports,
            open: tokio::sync::Mutex::new((0..CONNECTIONS).map(|_| None).collect()),
            next: Default::default(),
            closed: tokio::sync::watch::channel(false).0,
        }
    }

    /// The worker has been given back: the calls in flight to it end.
    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    /// Resolves once `close` has been called.
    pub fn closed(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        let mut receiver = self.closed.subscribe();
        Box::pin(async move {
            if receiver.wait_for(|closed| *closed).await.is_err() {
                // Dropped without being closed: nothing to end.
                std::future::pending::<()>().await;
            }
        })
    }

    async fn sender(&self) -> Result<(SendRequest<Body>, u16), String> {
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
async fn forward(connections: &Connections, request: Request<Body>) -> Result<Response<Incoming>, String> {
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

/// Serves Bazel on `listener` until the task is aborted. Once `drain`
/// turns true, every connection is told to go away (HTTP/2 GOAWAY):
/// the calls on it finish, and Bazel makes new ones on a new connection,
/// to the next keeper.
pub async fn serve(listener: TcpListener, keeper: Arc<Keeper>, drain: tokio::sync::watch::Receiver<bool>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let _ = stream.set_nodelay(true);
        let keeper = keeper.clone();
        let mut drain = drain.clone();
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |request| handle(keeper.clone(), request));
            let connection = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                .initial_stream_window_size(STREAM_WINDOW)
                .initial_connection_window_size(CONNECTION_WINDOW)
                .max_concurrent_streams(1000)
                .serve_connection(TokioIo::new(stream), service);
            tokio::pin!(connection);
            let mut draining = false;
            loop {
                tokio::select! {
                    _ = connection.as_mut() => break,
                    _ = drain.wait_for(|drain| *drain), if !draining => {
                        draining = true;
                        connection.as_mut().graceful_shutdown();
                    }
                }
            }
        });
    }
}
