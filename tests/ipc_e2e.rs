//! End-to-end tests for the presence worker.
//!
//! The worker talks to a mock Discord peer over TCP (via the
//! `GAMEVEIL_IPC_ENDPOINT` override) and to a mock media proxy over HTTP, so
//! these tests exercise the real transport, handshake, image upload, worker
//! state machine and cleanup without needing Discord installed.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gameveil::discord::activity::Activity;
use gameveil::discord::protocol::{
    OP_CLOSE, OP_FRAME, OP_HANDSHAKE, OP_PING, OP_PONG, read_frame, write_frame,
};
use gameveil::discord::transport::Transport;
use gameveil::worker::{self, ConnectionState, WorkerEvent, WorkerHandle};
use serde_json::{Value, json};

const CLIENT_ID: &str = "1300000000000000100";
const ASSET_PATH: &str = "mp:mock/uploaded.png";

// The endpoint override is process-global, so tests in this binary take turns.
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Sets `GAMEVEIL_IPC_ENDPOINT` for as long as it is alive.
struct EndpointGuard {
    previous: Option<OsString>,
}

impl EndpointGuard {
    fn set(addr: &str) -> Self {
        let previous = std::env::var_os(Transport::ENDPOINT_OVERRIDE);
        // SAFETY: every test in this binary holds `ENV_LOCK` while the
        // variable is set, and the worker threads that read it run only
        // inside that critical section.
        unsafe {
            std::env::set_var(Transport::ENDPOINT_OVERRIDE, format!("tcp://{addr}"));
        }
        Self { previous }
    }
}

impl Drop for EndpointGuard {
    fn drop(&mut self) {
        // SAFETY: see `EndpointGuard::set`.
        unsafe {
            match self.previous.take() {
                Some(value) => std::env::set_var(Transport::ENDPOINT_OVERRIDE, value),
                None => std::env::remove_var(Transport::ENDPOINT_OVERRIDE),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Mock Discord peer (RPC over TCP)
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum Mode {
    /// Complete the handshake and answer commands.
    Accept,
    /// Read the handshake, then close the connection with code 4000.
    RejectInvalidClient,
    /// Drop the first connection without answering, then behave normally.
    DropFirstThenAccept,
}

#[derive(Default)]
struct DiscordLog {
    connections: usize,
    client_ids: Vec<String>,
    /// One entry per `SET_ACTIVITY`: `None` is a clear (`activity: null`).
    activities: Vec<Option<Value>>,
}

struct MockDiscord {
    addr: String,
    log: Arc<Mutex<DiscordLog>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockDiscord {
    fn start(mode: Mode, cdn_host: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock Discord");
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let log = Arc::new(Mutex::new(DiscordLog::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_log = Arc::clone(&log);
        let thread_stop = Arc::clone(&stop);

        let thread = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        // Accepted sockets inherit non-blocking mode on Windows.
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_nodelay(true);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        handle_discord_connection(stream, &mode, &cdn_host, &thread_log);
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            log,
            stop,
            thread: Some(thread),
        }
    }

    fn log(&self) -> MutexGuard<'_, DiscordLog> {
        self.log.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Drop for MockDiscord {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn handle_discord_connection(
    mut stream: TcpStream,
    mode: &Mode,
    cdn_host: &str,
    log: &Arc<Mutex<DiscordLog>>,
) {
    let connection_number = {
        let mut log = log.lock().unwrap_or_else(|p| p.into_inner());
        log.connections += 1;
        log.connections
    };

    let handshake = match read_frame(&mut stream) {
        Ok(frame) if frame.opcode == OP_HANDSHAKE => frame,
        _ => return,
    };
    let handshake_json: Value = handshake.json().unwrap_or(Value::Null);
    let client_id = handshake_json
        .get("client_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    log.lock()
        .unwrap_or_else(|p| p.into_inner())
        .client_ids
        .push(client_id.clone());

    if matches!(mode, Mode::DropFirstThenAccept) && connection_number == 1 {
        // Close without answering: the client sees a dropped connection.
        return;
    }

    if matches!(mode, Mode::RejectInvalidClient) {
        let close = json!({"code": 4000, "message": "Invalid Client ID"}).to_string();
        let _ = write_frame(&mut stream, OP_CLOSE, &close);
        let _ = stream.flush();
        return;
    }

    let ready = json!({
        "cmd": "DISPATCH",
        "evt": "READY",
        "data": {
            "v": 1,
            "config": {
                "cdn_host": cdn_host,
                "api_endpoint": "//discord.com/api",
                "environment": "production"
            },
            "user": {
                "id": "900000000000000001",
                "username": "mockuser",
                "discriminator": "0",
                "global_name": "Mock User",
                "avatar": null
            }
        }
    });
    if write_frame(&mut stream, OP_FRAME, &ready.to_string()).is_err() {
        return;
    }
    while let Ok(frame) = read_frame(&mut stream) {
        match frame.opcode {
            OP_FRAME => {
                let Ok(request) = frame.json() else { continue };
                let cmd = request.get("cmd").and_then(Value::as_str).unwrap_or("");
                let nonce = request
                    .get("nonce")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if cmd == "SET_ACTIVITY" {
                    let activity = match request.pointer("/args/activity") {
                        Some(Value::Null) | None => None,
                        Some(value) => Some(value.clone()),
                    };
                    log.lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .activities
                        .push(activity);
                    let response = json!({"cmd": "SET_ACTIVITY", "data": null, "nonce": nonce});
                    if write_frame(&mut stream, OP_FRAME, &response.to_string()).is_err() {
                        break;
                    }
                }
            }
            OP_PING => {
                if write_frame(&mut stream, OP_PONG, &frame.payload).is_err() {
                    break;
                }
            }
            OP_CLOSE => break,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Mock media proxy + image host (HTTP)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct HttpRecord {
    method: String,
    path: String,
    headers: HashMap<String, String>,
}

/// Method, path, headers and body of an HTTP request.
type HttpRequestParts = (String, String, HashMap<String, String>, Vec<u8>);

struct MockHttp {
    base: String,
    records: Arc<Mutex<Vec<HttpRecord>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockHttp {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock HTTP");
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let records = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_records = Arc::clone(&records);
        let thread_stop = Arc::clone(&stop);

        let thread = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        // Accepted sockets inherit non-blocking mode on Windows.
                        let _ = stream.set_nonblocking(false);
                        handle_http_connection(stream, &thread_records);
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base,
            records,
            stop,
            thread: Some(thread),
        }
    }

    fn records(&self) -> Vec<HttpRecord> {
        self.records
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl Drop for MockHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn handle_http_connection(stream: TcpStream, records: &Arc<Mutex<Vec<HttpRecord>>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut stream = stream;
    let Ok((method, path, headers, body)) = read_http_request(&mut stream) else {
        return;
    };
    records
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(HttpRecord {
            method: method.clone(),
            path: path.clone(),
            headers,
        });

    match (method.as_str(), path.as_str()) {
        ("GET", "/image.png") => {
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            png.extend_from_slice(b"mock image payload for gameveil tests");
            respond(&mut stream, 200, "OK", "image/png", &png);
        }
        ("POST", "/external-assets") => match validate_upload(&body) {
            Ok(()) => {
                let response = json!({"external_asset_path": ASSET_PATH}).to_string();
                respond(
                    &mut stream,
                    200,
                    "OK",
                    "application/json",
                    response.as_bytes(),
                );
            }
            Err(problem) => {
                let message = json!({"message": problem}).to_string();
                respond(
                    &mut stream,
                    400,
                    "Bad Request",
                    "application/json",
                    message.as_bytes(),
                );
            }
        },
        _ => respond(&mut stream, 404, "Not Found", "text/plain", b"not found"),
    }
}

/// Check the multipart upload the way Discord's media proxy would: the client
/// id and a 32 character hex hash must be present, followed by a file part.
fn validate_upload(body: &[u8]) -> Result<(), String> {
    let text = String::from_utf8_lossy(body);
    if !text.contains("name=\"client_id\"") {
        return Err("missing client_id field".into());
    }
    let client_id = multipart_text_field(&text, "client_id")
        .ok_or_else(|| "client_id field has no value".to_string())?;
    if client_id != CLIENT_ID {
        return Err(format!("unexpected client_id {client_id:?}"));
    }
    let hash =
        multipart_text_field(&text, "hash").ok_or_else(|| "hash field has no value".to_string())?;
    if hash.len() != 32 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("unexpected hash {hash:?}"));
    }
    if !text.contains("name=\"file\"") || !text.contains("filename=\"image.png\"") {
        return Err("missing image file part".into());
    }
    if !text.contains("Content-Type: image/png") {
        return Err("image file part has the wrong content type".into());
    }
    if !text.contains("mock image payload for gameveil tests") {
        return Err("uploaded bytes do not match the downloaded image".into());
    }
    Ok(())
}

fn multipart_text_field<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let marker = format!("name=\"{name}\"");
    let start = body.find(&marker)? + marker.len();
    let rest = &body[start..];
    let value_start = rest.find("\r\n\r\n")? + 4;
    let rest = &rest[value_start..];
    let value_end = rest.find("\r\n").unwrap_or(rest.len());
    Some(&rest[..value_end])
}

fn respond(stream: &mut TcpStream, status: u16, reason: &str, content_type: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn read_http_request(stream: &mut TcpStream) -> io::Result<HttpRequestParts> {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte)?;
        raw.push(byte[0]);
        if raw.len() > 64 * 1024 {
            return Err(io::Error::other("HTTP headers too large"));
        }
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let body = if headers
        .get("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"))
    {
        read_chunked_body(stream)?
    } else {
        let len = headers
            .get("content-length")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body)?;
        body
    };
    Ok((method, path, headers, body))
}

fn read_line(stream: &mut TcpStream) -> io::Result<String> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte)?;
        line.push(byte[0]);
        if line.ends_with(b"\r\n") || line.len() > 4096 {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&line).to_string())
}

fn read_chunked_body(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let size_line = read_line(stream)?;
        let size_text = size_line.trim().split(';').next().unwrap_or("0");
        let size = usize::from_str_radix(size_text, 16).unwrap_or(0);
        if size == 0 {
            // Consume optional trailers up to the empty line.
            loop {
                let trailer = read_line(stream)?;
                if trailer == "\r\n" || trailer.is_empty() {
                    break;
                }
            }
            break;
        }
        let mut chunk = vec![0u8; size];
        stream.read_exact(&mut chunk)?;
        body.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        stream.read_exact(&mut crlf)?;
    }
    Ok(body)
}

// ---------------------------------------------------------------------------
// Worker helpers
// ---------------------------------------------------------------------------

fn pump(
    rx: &Receiver<WorkerEvent>,
    timeout: Duration,
    mut done: impl FnMut(&WorkerEvent) -> bool,
) -> Vec<WorkerEvent> {
    let deadline = Instant::now() + timeout;
    let mut events = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(event) => {
                let finished = done(&event);
                events.push(event);
                if finished {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    events
}

fn is_applied(event: &WorkerEvent) -> bool {
    matches!(
        event,
        WorkerEvent::Applied { .. } | WorkerEvent::ApplyFailed { .. }
    )
}

fn is_cleared(event: &WorkerEvent) -> bool {
    matches!(
        event,
        WorkerEvent::Cleared { .. } | WorkerEvent::ClearFailed { .. }
    )
}

fn shutdown_worker(handle: &WorkerHandle, rx: &Receiver<WorkerEvent>) {
    handle.shutdown();
    pump(rx, Duration::from_secs(5), |event| {
        matches!(event, WorkerEvent::State(ConnectionState::Disconnected))
    });
}

fn sample_activity() -> Activity {
    Activity {
        details: Some("Mocking Discord".into()),
        state: Some("In a test".into()),
        ..Activity::default()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn worker_goes_live_uploads_images_and_clears() {
    let _lock = env_lock();
    let http = MockHttp::start();
    let discord = MockDiscord::start(Mode::Accept, http.base.clone());
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    let image_url = format!("{}/image.png", http.base);
    let activity = Activity {
        details: Some("Mocking Discord".into()),
        state: Some("In a test".into()),
        large_image: Some(image_url.clone()),
        large_text: Some("A test image".into()),
        small_image: Some(image_url.clone()),
        small_text: Some("Same image, uploaded once".into()),
        ..Activity::default()
    };

    handle.apply(7, CLIENT_ID, activity, true);
    let events = pump(&rx, Duration::from_secs(8), is_applied);

    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkerEvent::State(ConnectionState::Connecting))),
        "worker should announce the connection attempt: {events:?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            WorkerEvent::State(ConnectionState::Connected { client_id, username, endpoint })
                if client_id == CLIENT_ID
                    && username.as_deref() == Some("mockuser")
                    && endpoint.starts_with("tcp://")
        )),
        "worker should report the connected account: {events:?}"
    );
    match events.last() {
        Some(WorkerEvent::Applied {
            request_id,
            client_id,
            warnings,
        }) => {
            assert_eq!(*request_id, 7);
            assert_eq!(client_id, CLIENT_ID);
            assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        }
        other => panic!("expected Applied, got {other:?} (events: {events:?})"),
    }

    // The activity that reached Discord has proxy paths, not original URLs.
    let activity_sent = {
        let log = discord.log();
        assert_eq!(log.connections, 1, "worker should keep a single connection");
        assert_eq!(log.client_ids, vec![CLIENT_ID.to_string()]);
        assert_eq!(log.activities.len(), 1);
        log.activities[0].clone().expect("activity should be set")
    };
    assert_eq!(activity_sent["details"], "Mocking Discord");
    assert_eq!(activity_sent["state"], "In a test");
    assert_eq!(activity_sent["assets"]["large_image"], ASSET_PATH);
    assert_eq!(activity_sent["assets"]["large_text"], "A test image");
    assert_eq!(activity_sent["assets"]["small_image"], ASSET_PATH);
    assert_eq!(
        activity_sent["assets"]["small_text"],
        "Same image, uploaded once"
    );

    // The same URL in both slots is downloaded and uploaded only once.
    let records = http.records();
    let downloads: Vec<_> = records.iter().filter(|r| r.path == "/image.png").collect();
    let uploads: Vec<_> = records
        .iter()
        .filter(|r| r.path == "/external-assets")
        .collect();
    assert_eq!(downloads.len(), 1, "image should be downloaded once");
    assert_eq!(downloads[0].method, "GET");
    assert_eq!(uploads.len(), 1, "image should be uploaded once");
    assert_eq!(uploads[0].method, "POST");
    assert!(
        uploads[0]
            .headers
            .get("content-type")
            .is_some_and(|value| value.starts_with("multipart/form-data")),
        "upload should be multipart: {:?}",
        uploads[0].headers
    );

    // Clearing sends `activity: null`.
    handle.clear(8);
    let events = pump(&rx, Duration::from_secs(5), is_cleared);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkerEvent::Cleared { request_id: 8 })),
        "worker should confirm the clear: {events:?}"
    );
    {
        let log = discord.log();
        assert_eq!(log.activities.len(), 2);
        assert_eq!(log.activities[1], None, "clear should send a null activity");
    }

    shutdown_worker(&handle, &rx);
}

#[test]
fn worker_reports_image_failures_as_warnings_and_keeps_the_url() {
    let _lock = env_lock();
    let http = MockHttp::start();
    // Point the media proxy at a port that is not listening so the upload fails.
    let discord = MockDiscord::start(Mode::Accept, "http://127.0.0.1:1".into());
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    let image_url = format!("{}/image.png", http.base);
    let activity = Activity {
        details: Some("Fallback test".into()),
        large_image: Some(image_url.clone()),
        ..Activity::default()
    };

    handle.apply(11, CLIENT_ID, activity, true);
    let events = pump(&rx, Duration::from_secs(8), is_applied);
    match events.last() {
        Some(WorkerEvent::Applied {
            request_id,
            warnings,
            ..
        }) => {
            assert_eq!(*request_id, 11);
            assert_eq!(warnings.len(), 1, "expected one warning: {warnings:?}");
            assert!(warnings[0].contains("Large image"), "{warnings:?}");
            assert!(warnings[0].contains("original URL"), "{warnings:?}");
        }
        other => panic!("expected Applied with warnings, got {other:?} (events: {events:?})"),
    }

    let activity_sent = discord.log().activities[0].clone().expect("activity");
    assert_eq!(
        activity_sent["assets"]["large_image"], image_url,
        "failed uploads should fall back to the original URL"
    );
    assert_eq!(
        http.records()
            .iter()
            .filter(|r| r.path == "/image.png")
            .count(),
        1
    );

    shutdown_worker(&handle, &rx);
}

#[test]
fn worker_stops_after_invalid_client_id() {
    let _lock = env_lock();
    let discord = MockDiscord::start(Mode::RejectInvalidClient, "cdn.discordapp.com".into());
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    handle.apply(1, CLIENT_ID, sample_activity(), false);
    let events = pump(&rx, Duration::from_secs(4), is_applied);

    assert!(
        events.iter().any(|event| matches!(
            event,
            WorkerEvent::State(ConnectionState::Error {
                retrying: false,
                ..
            })
        )),
        "invalid client ID should not be retried: {events:?}"
    );
    match events.last() {
        Some(WorkerEvent::ApplyFailed {
            request_id,
            message,
            retryable,
            connection_lost,
        }) => {
            assert_eq!(*request_id, 1);
            assert!(!retryable);
            assert!(connection_lost);
            assert!(message.contains("Invalid Client ID"), "{message}");
            assert!(message.contains("Application ID was rejected"), "{message}");
        }
        other => panic!("expected ApplyFailed, got {other:?} (events: {events:?})"),
    }

    // With automatic retries (which would start after two seconds), a second
    // connection would appear; a permanent failure must not reconnect.
    std::thread::sleep(Duration::from_millis(2400));
    let log = discord.log();
    assert_eq!(
        log.connections, 1,
        "worker must not retry an invalid client ID"
    );
    assert!(log.activities.is_empty(), "nothing should be sent");
    drop(log);

    shutdown_worker(&handle, &rx);
}

#[test]
fn worker_retries_after_a_dropped_connection() {
    let _lock = env_lock();
    let discord = MockDiscord::start(Mode::DropFirstThenAccept, "cdn.discordapp.com".into());
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    let started = Instant::now();
    handle.apply(1, CLIENT_ID, sample_activity(), false);

    // First attempt: the mock drops the connection during the handshake.
    let first = pump(&rx, Duration::from_secs(5), is_applied);
    match first.last() {
        Some(WorkerEvent::ApplyFailed {
            request_id,
            retryable,
            connection_lost,
            ..
        }) => {
            assert_eq!(*request_id, 1);
            assert!(retryable, "a dropped connection is retryable");
            assert!(connection_lost);
        }
        other => panic!("expected a retryable failure, got {other:?} (events: {first:?})"),
    }
    assert!(
        first.iter().any(|event| matches!(
            event,
            WorkerEvent::State(ConnectionState::Error { retrying: true, .. })
        )),
        "worker should schedule a retry: {first:?}"
    );

    // The worker reconnects on its own after the backoff (2 seconds).
    let second = pump(&rx, Duration::from_secs(6), |event| {
        matches!(event, WorkerEvent::State(ConnectionState::Connected { .. }))
    });
    assert!(
        second.iter().any(|event| matches!(
            event,
            WorkerEvent::State(ConnectionState::Connected { client_id, .. }) if client_id == CLIENT_ID
        )),
        "worker should reconnect automatically: {second:?}"
    );
    let reconnect_delay = started.elapsed();
    assert!(
        reconnect_delay >= Duration::from_millis(1700),
        "retry should wait for the backoff, took {reconnect_delay:?}"
    );

    // The GUI resends the activity once it sees Connected; do the same here.
    handle.apply(2, CLIENT_ID, sample_activity(), false);
    let third = pump(&rx, Duration::from_secs(5), is_applied);
    assert!(
        third.iter().any(|event| matches!(
            event,
            WorkerEvent::Applied { request_id: 2, client_id, warnings } if client_id == CLIENT_ID && warnings.is_empty()
        )),
        "second apply should succeed: {third:?}"
    );

    let log = discord.log();
    assert_eq!(
        log.connections, 2,
        "one dropped + one successful connection"
    );
    assert_eq!(log.client_ids, vec![CLIENT_ID.to_string(); 2]);
    assert_eq!(log.activities.len(), 1);
    assert_eq!(
        log.activities[0].as_ref().unwrap()["details"],
        "Mocking Discord"
    );
    drop(log);

    shutdown_worker(&handle, &rx);
}
