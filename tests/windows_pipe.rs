//! Regression test for the Windows named-pipe transport.
//!
//! Discord's IPC socket is a Windows named pipe. Before GameVeil opened the
//! pipe with `FILE_FLAG_OVERLAPPED`, Windows serialized the blocking read on
//! the reader thread with writes from the worker thread, so the first
//! `SET_ACTIVITY` after the handshake deadlocked and the GUI stayed on
//! "Applying…" forever. TCP-based tests cannot catch that, so this test uses a
//! real local named pipe as a mock Discord peer.

#![cfg(windows)]

use std::ffi::OsStr;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gameveil::discord::RpcClient;
use gameveil::discord::activity::Activity;
use gameveil::discord::protocol::{OP_CLOSE, OP_FRAME, OP_HANDSHAKE, read_frame, write_frame};
use gameveil::discord::transport::Transport;
use gameveil::worker::{self, ConnectionState, WorkerEvent};
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

const CLIENT_ID: &str = "1300000000000000100";

// The endpoint override is process-global, so tests in this binary take turns.
static ENV_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct ServerLog {
    client_ids: Vec<String>,
    activities: Vec<Option<Value>>,
}

/// Restores the endpoint override when dropped.
struct EndpointGuard {
    previous: Option<std::ffi::OsString>,
}

impl EndpointGuard {
    fn set(path: &str) -> Self {
        let previous = std::env::var_os(Transport::ENDPOINT_OVERRIDE);
        // SAFETY: this test binary contains only this one test, and the worker
        // thread that reads the variable is spawned after it is set.
        unsafe {
            std::env::set_var(Transport::ENDPOINT_OVERRIDE, path);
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

fn pump(
    rx: &mpsc::Receiver<WorkerEvent>,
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
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    events
}

/// A tiny mock Discord server on a real Windows named pipe.
fn spawn_pipe_server(
    pipe_name: String,
    log: Arc<Mutex<ServerLog>>,
) -> (mpsc::Receiver<()>, std::thread::JoinHandle<()>) {
    let (ready_tx, ready_rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let wide: Vec<u16> = OsStr::new(&pipe_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 string; null security
        // attributes select the default descriptor.
        let pipe: HANDLE = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(pipe, INVALID_HANDLE_VALUE, "CreateNamedPipeW failed");
        let _ = ready_tx.send(());
        // SAFETY: the handle is valid and owned by this thread from here on.
        let mut file = unsafe { File::from_raw_handle(pipe as RawHandle) };
        // SAFETY: blocking ConnectNamedPipe is fine on this dedicated thread.
        // ERROR_PIPE_CONNECTED (535) is returned if the client connected first.
        unsafe {
            ConnectNamedPipe(pipe, std::ptr::null_mut());
        }

        let Ok(handshake) = read_frame(&mut file) else {
            return;
        };
        if handshake.opcode != OP_HANDSHAKE {
            return;
        }
        let handshake_json: Value = handshake.json().unwrap_or(Value::Null);
        let client_id = handshake_json
            .get("client_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        log.lock().unwrap().client_ids.push(client_id);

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
                    "username": "pipeuser",
                    "discriminator": "0",
                    "avatar": null
                }
            }
        });
        if write_frame(&mut file, OP_FRAME, &ready.to_string()).is_err() {
            return;
        }

        while let Ok(frame) = read_frame(&mut file) {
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
                        log.lock().unwrap().activities.push(activity);
                        let response = json!({"cmd": "SET_ACTIVITY", "data": null, "nonce": nonce});
                        if write_frame(&mut file, OP_FRAME, &response.to_string()).is_err() {
                            break;
                        }
                    }
                }
                OP_CLOSE => break,
                _ => {}
            }
        }
    });
    (ready_rx, handle)
}

#[test]
fn worker_talks_to_discord_over_a_named_pipe() {
    let _lock = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let pipe_name = format!(
        r"\\.\pipe\gameveil-test-{}-{}",
        std::process::id(),
        gameveil::profile::unix_ms()
    );
    let log = Arc::new(Mutex::new(ServerLog::default()));
    let (ready_rx, server) = spawn_pipe_server(pipe_name.clone(), Arc::clone(&log));
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("mock pipe server did not start");
    let _env = EndpointGuard::set(&pipe_name);

    let (handle, rx) = worker::spawn(|| {});
    let image_url = "https://example.com/pipe.png".to_string();
    let activity = Activity {
        details: Some("Named pipe test".into()),
        state: Some("Overlapped I/O".into()),
        large_image: Some(image_url.clone()),
        ..Activity::default()
    };

    handle.apply(1, CLIENT_ID, activity);
    let events = pump(&rx, Duration::from_secs(5), |event| {
        matches!(
            event,
            WorkerEvent::Applied { .. } | WorkerEvent::ApplyFailed { .. }
        )
    });
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkerEvent::Applied { request_id: 1, .. })),
        "SET_ACTIVITY should succeed over a Windows named pipe: {events:?}"
    );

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
        "clear should succeed over a Windows named pipe: {events:?}"
    );

    handle.shutdown();
    pump(&rx, Duration::from_secs(5), |event| {
        matches!(event, WorkerEvent::State(ConnectionState::Disconnected))
    });
    server.join().expect("mock pipe server panicked");

    let log = log.lock().unwrap();
    assert_eq!(log.client_ids, vec![CLIENT_ID.to_string()]);
    assert_eq!(log.activities.len(), 2);
    let sent = log.activities[0].clone().expect("activity payload");
    assert_eq!(sent["details"], "Named pipe test");
    assert_eq!(sent["assets"]["large_image"], image_url);
    assert_eq!(log.activities[1], None, "stop should send null activity");
}

fn spawn_closing_pipe_server(
    pipe_name: String,
) -> (
    mpsc::Receiver<()>,
    mpsc::Receiver<()>,
    std::thread::JoinHandle<()>,
) {
    let (ready_tx, ready_rx) = mpsc::channel();
    let (closed_tx, closed_rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let wide: Vec<u16> = OsStr::new(&pipe_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 string.
        let pipe: HANDLE = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(pipe, INVALID_HANDLE_VALUE, "CreateNamedPipeW failed");
        let _ = ready_tx.send(());
        // SAFETY: the handle is valid and owned by this thread from here on.
        let mut file = unsafe { File::from_raw_handle(pipe as RawHandle) };
        // SAFETY: blocking ConnectNamedPipe is fine on this dedicated thread.
        unsafe {
            ConnectNamedPipe(pipe, std::ptr::null_mut());
        }
        let Ok(handshake) = read_frame(&mut file) else {
            return;
        };
        if handshake.opcode != OP_HANDSHAKE {
            return;
        }
        let ready = json!({
            "cmd": "DISPATCH",
            "evt": "READY",
            "data": {
                "v": 1,
                "config": {"cdn_host": "cdn.discordapp.com"},
                "user": {"id": "900000000000000001", "username": "pipeuser"}
            }
        });
        if write_frame(&mut file, OP_FRAME, &ready.to_string()).is_err() {
            return;
        }
        // Wait for the client to close the pipe (or send OP_CLOSE).
        loop {
            match read_frame(&mut file) {
                Ok(frame) if frame.opcode == OP_CLOSE => break,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = closed_tx.send(());
    });
    (ready_rx, closed_rx, handle)
}

#[test]
fn dropping_a_client_closes_the_named_pipe() {
    let _lock = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let pipe_name = format!(
        r"\\.\pipe\gameveil-drop-{}-{}",
        std::process::id(),
        gameveil::profile::unix_ms()
    );
    let (ready_rx, closed_rx, server) = spawn_closing_pipe_server(pipe_name.clone());
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("mock pipe server did not start");
    let _env = EndpointGuard::set(&pipe_name);

    let client = RpcClient::connect(CLIENT_ID).expect("handshake over named pipe");
    assert_eq!(client.ready().username.as_deref(), Some("pipeuser"));
    // Dropping without calling close() must still cancel the reader thread and
    // release the pipe handle instead of leaking them.
    drop(client);
    closed_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("dropping the client should close the named pipe");
    server.join().expect("mock pipe server panicked");
}
