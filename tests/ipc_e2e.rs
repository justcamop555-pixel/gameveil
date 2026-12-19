//! End-to-end tests for the presence worker.
//!
//! The worker talks to a mock Discord peer over TCP (via the
//! `GAMEVEIL_IPC_ENDPOINT` override), so these tests exercise the real
//! transport, handshake, activity payloads, worker state machine and cleanup
//! without needing Discord installed.

use std::ffi::OsString;
use std::io::{self, Write};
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
    /// Accept the handshake but reject every `SET_ACTIVITY` with an ERROR event.
    RejectPayload,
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
    fn start(mode: Mode) -> Self {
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
                        handle_discord_connection(stream, &mode, &thread_log);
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

fn handle_discord_connection(mut stream: TcpStream, mode: &Mode, log: &Arc<Mutex<DiscordLog>>) {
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
                "cdn_host": "cdn.discordapp.com",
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
                    if matches!(mode, Mode::RejectPayload) {
                        let error = json!({
                            "cmd": "SET_ACTIVITY",
                            "evt": "ERROR",
                            "nonce": nonce,
                            "data": {"code": 4000, "message": "Invalid Payload"}
                        });
                        if write_frame(&mut stream, OP_FRAME, &error.to_string()).is_err() {
                            break;
                        }
                        continue;
                    }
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
fn worker_goes_live_sends_external_urls_and_clears() {
    let _lock = env_lock();
    let discord = MockDiscord::start(Mode::Accept);
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    let image_url = "https://example.com/image.png".to_string();
    let activity = Activity {
        details: Some("Mocking Discord".into()),
        state: Some("In a test".into()),
        large_image: Some(image_url.clone()),
        large_text: Some("A test image".into()),
        small_image: Some(image_url.clone()),
        small_text: Some("Same image in both slots".into()),
        ..Activity::default()
    };

    handle.apply(7, CLIENT_ID, activity);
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
        }) => {
            assert_eq!(*request_id, 7);
            assert_eq!(client_id, CLIENT_ID);
        }
        other => panic!("expected Applied, got {other:?} (events: {events:?})"),
    }

    // External image URLs are sent to Discord as-is; Discord's desktop client
    // uploads them to its media proxy.
    let activity_sent = {
        let log = discord.log();
        assert_eq!(log.connections, 1, "worker should keep a single connection");
        assert_eq!(log.client_ids, vec![CLIENT_ID.to_string()]);
        assert_eq!(log.activities.len(), 1);
        log.activities[0].clone().expect("activity should be set")
    };
    assert_eq!(activity_sent["details"], "Mocking Discord");
    assert_eq!(activity_sent["state"], "In a test");
    assert_eq!(activity_sent["assets"]["large_image"], image_url);
    assert_eq!(activity_sent["assets"]["large_text"], "A test image");
    assert_eq!(activity_sent["assets"]["small_image"], image_url);
    assert_eq!(
        activity_sent["assets"]["small_text"],
        "Same image in both slots"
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
fn clear_queued_behind_an_apply_still_stops() {
    let _lock = env_lock();
    let discord = MockDiscord::start(Mode::Accept);
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    // Simulates pressing Stop while "Applying…" is still shown: the worker
    // processes the apply and the queued clear in order.
    handle.apply(1, CLIENT_ID, sample_activity());
    handle.clear(2);

    let events = pump(&rx, Duration::from_secs(5), |event| {
        matches!(
            event,
            WorkerEvent::Cleared { .. } | WorkerEvent::ClearFailed { .. }
        )
    });
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkerEvent::Cleared { request_id: 2 })),
        "queued clear should succeed: {events:?}"
    );
    let log = discord.log();
    assert_eq!(log.activities.len(), 2, "apply followed by clear");
    assert!(log.activities[0].is_some());
    assert_eq!(log.activities[1], None);
    drop(log);

    shutdown_worker(&handle, &rx);
}

#[test]
fn worker_closes_the_session_after_a_rejected_apply() {
    let _lock = env_lock();
    let discord = MockDiscord::start(Mode::RejectPayload);
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    handle.apply(1, CLIENT_ID, sample_activity());
    let events = pump(&rx, Duration::from_secs(5), is_applied);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkerEvent::State(ConnectionState::Disconnected))),
        "worker should close the session after a non-connection failure: {events:?}"
    );
    match events.last() {
        Some(WorkerEvent::ApplyFailed {
            request_id,
            retryable,
            connection_lost,
            ..
        }) => {
            assert_eq!(*request_id, 1);
            assert!(!retryable);
            assert!(!connection_lost);
        }
        other => panic!("expected ApplyFailed, got {other:?} (events: {events:?})"),
    }

    // The worker must not reconnect in the background after the GUI gave up.
    std::thread::sleep(Duration::from_millis(2400));
    assert_eq!(
        discord.log().connections,
        1,
        "rejected apply should not leave a background reconnect"
    );
    shutdown_worker(&handle, &rx);
}

#[test]
fn worker_stops_after_invalid_client_id() {
    let _lock = env_lock();
    let discord = MockDiscord::start(Mode::RejectInvalidClient);
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    handle.apply(1, CLIENT_ID, sample_activity());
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
    let discord = MockDiscord::start(Mode::DropFirstThenAccept);
    let _env = EndpointGuard::set(&discord.addr);

    let (handle, rx) = worker::spawn(|| {});
    let started = Instant::now();
    handle.apply(1, CLIENT_ID, sample_activity());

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
    handle.apply(2, CLIENT_ID, sample_activity());
    let third = pump(&rx, Duration::from_secs(5), is_applied);
    assert!(
        third.iter().any(|event| matches!(
            event,
            WorkerEvent::Applied { request_id: 2, client_id } if client_id == CLIENT_ID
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
