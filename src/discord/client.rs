//! A small, hand-written Discord RPC (IPC) client.

use std::fmt;
use std::time::Duration;

use serde_json::Value;

use super::activity::Activity;
use super::protocol::{
    Frame, FrameError, OP_CLOSE, OP_FRAME, OP_HANDSHAKE, OP_PING, OP_PONG, RpcError,
    handshake_payload, set_activity_payload,
};
use super::transport::{Transport, TransportError};

/// How long to wait for Discord's `READY` after the handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long to wait for the response to a command.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(8);

/// Everything that can go wrong while talking to Discord.
#[derive(Debug)]
pub enum RpcErrorKind {
    /// Discord is not running (no IPC endpoint).
    NotRunning,
    /// The socket could not be opened.
    Transport(TransportError),
    /// The connection was closed or broke mid-request.
    Disconnected(String),
    /// Discord answered with an `ERROR` event.
    Rpc(RpcError),
    /// Discord closed the connection with a close frame.
    Closed(RpcError),
    /// Discord did not answer within the timeout.
    Timeout,
    /// Discord sent something unexpected.
    Unexpected(String),
}

#[derive(Debug)]
pub struct RpcFailure {
    pub kind: RpcErrorKind,
    /// Whether the connection is still usable after this failure.
    pub connection_lost: bool,
}

impl RpcFailure {
    fn lost(kind: RpcErrorKind) -> Self {
        Self {
            kind,
            connection_lost: true,
        }
    }

    fn alive(kind: RpcErrorKind) -> Self {
        Self {
            kind,
            connection_lost: false,
        }
    }

    /// Whether trying again shortly might succeed.
    ///
    /// Client mistakes (an invalid Application ID, an unsupported RPC version,
    /// an invalid payload, ...) fail the same way on every attempt, so the
    /// worker stops instead of looping forever. Transport problems, timeouts,
    /// server-side errors and rate limits are worth retrying.
    pub fn retryable(&self) -> bool {
        match &self.kind {
            // Error events in the 4xxx range describe a bad request.
            RpcErrorKind::Rpc(err) => !(4000..=4999).contains(&err.code),
            // Close codes are a different table. 4002 (rate limited) and
            // 1000/1006 (normal/unexpected close) are worth retrying.
            RpcErrorKind::Closed(err) => {
                !matches!(err.code, 1003 | 4000 | 4001 | 4003 | 4004 | 4005)
            }
            _ => true,
        }
    }
}

impl fmt::Display for RpcFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            RpcErrorKind::NotRunning => {
                f.write_str("Discord desktop app is not running (no IPC socket found)")
            }
            RpcErrorKind::Transport(TransportError::NoEndpoint) => {
                f.write_str("Discord desktop app is not running (no IPC socket found)")
            }
            RpcErrorKind::Transport(err) => write!(f, "{err}"),
            RpcErrorKind::Disconnected(msg) => write!(f, "connection to Discord lost: {msg}"),
            RpcErrorKind::Rpc(err) => f.write_str(&err.explanation()),
            RpcErrorKind::Closed(err) => f.write_str(&err.close_explanation()),
            RpcErrorKind::Timeout => f.write_str(
                "Discord did not respond in time (check that the Application ID belongs to a real application)",
            ),
            RpcErrorKind::Unexpected(msg) => write!(f, "unexpected response from Discord: {msg}"),
        }
    }
}

impl std::error::Error for RpcFailure {}

/// Result of a successful handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// Username of the locally logged in Discord user, when provided.
    pub username: Option<String>,
    /// Discord user id, when provided.
    pub user_id: Option<String>,
    /// CDN host for external images (`cdn.discordapp.com`).
    pub cdn_host: String,
}

/// A connected and handshaken Discord RPC session.
pub struct RpcClient {
    transport: Transport,
    client_id: String,
    nonce_counter: u64,
    pub ready: Ready,
}

impl RpcClient {
    /// Connect to Discord and perform the handshake with `client_id`.
    pub fn connect(client_id: &str) -> Result<RpcClient, RpcFailure> {
        let transport = Transport::connect().map_err(|err| match err {
            TransportError::NoEndpoint => RpcFailure::lost(RpcErrorKind::NotRunning),
            other => RpcFailure::lost(RpcErrorKind::Transport(other)),
        })?;
        let Some(transport) = transport else {
            return Err(RpcFailure::lost(RpcErrorKind::NotRunning));
        };
        Self::from_transport(transport, client_id)
    }

    fn from_transport(transport: Transport, client_id: &str) -> Result<RpcClient, RpcFailure> {
        let mut client = RpcClient {
            transport,
            client_id: client_id.to_string(),
            nonce_counter: 0,
            ready: Ready {
                username: None,
                user_id: None,
                cdn_host: "cdn.discordapp.com".into(),
            },
        };
        let ready = client.handshake()?;
        client.ready = ready;
        Ok(client)
    }

    /// The name of the IPC endpoint in use, e.g. `discord-ipc-0`.
    pub fn endpoint(&self) -> &str {
        self.transport.endpoint()
    }

    /// Information from Discord's `READY` event.
    pub fn ready(&self) -> &Ready {
        &self.ready
    }

    /// The client id this session was opened with.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    fn handshake(&mut self) -> Result<Ready, RpcFailure> {
        let payload = handshake_payload(&self.client_id);
        self.transport
            .send(OP_HANDSHAKE, &payload)
            .map_err(|err| RpcFailure::lost(self.frame_error(err)))?;

        let deadline = std::time::Instant::now() + HANDSHAKE_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let Some(frame) = self.recv(remaining)? else {
                return Err(RpcFailure::lost(RpcErrorKind::Timeout));
            };
            match frame.opcode {
                OP_FRAME => {
                    let json = frame.json().map_err(|_| {
                        RpcFailure::lost(RpcErrorKind::Unexpected(frame.payload.clone()))
                    })?;
                    if let Some(err) = error_event(&json) {
                        return Err(RpcFailure::lost(RpcErrorKind::Rpc(err)));
                    }
                    match json.get("evt").and_then(Value::as_str) {
                        Some("READY") => return Ok(parse_ready(&json)),
                        other => {
                            return Err(RpcFailure::lost(RpcErrorKind::Unexpected(format!(
                                "expected READY, got {other:?}"
                            ))));
                        }
                    }
                }
                OP_CLOSE => return Err(RpcFailure::lost(self.close_error(&frame.payload))),
                OP_PING => self.answer_ping(&frame.payload)?,
                OP_PONG => continue,
                other => {
                    return Err(RpcFailure::lost(RpcErrorKind::Unexpected(format!(
                        "frame with opcode {other} during handshake"
                    ))));
                }
            }
        }
    }

    /// Send `SET_ACTIVITY` with the given activity and wait for the reply.
    pub fn set_activity(&mut self, activity: &Activity) -> Result<(), RpcFailure> {
        let nonce = self.next_nonce();
        let payload = set_activity_payload(std::process::id(), activity.to_json(), &nonce);
        self.command(&payload, Some(&nonce))
    }

    /// Clear the activity (`SET_ACTIVITY` with a null activity).
    pub fn clear_activity(&mut self) -> Result<(), RpcFailure> {
        let nonce = self.next_nonce();
        let payload = set_activity_payload(std::process::id(), None, &nonce);
        self.command(&payload, Some(&nonce))
    }

    /// Check for connection loss (or a server ping) without blocking.
    ///
    /// Any frames that are not connection-control traffic are ignored; they
    /// are either late replies to a timed-out command or events we did not
    /// subscribe to.
    pub fn check_connection(&mut self) -> Result<(), RpcFailure> {
        loop {
            match self.transport.recv_timeout(Duration::ZERO) {
                Ok(Some(frame)) => match frame.opcode {
                    OP_PING => self.answer_ping(&frame.payload)?,
                    OP_CLOSE => return Err(RpcFailure::lost(self.close_error(&frame.payload))),
                    _ => continue,
                },
                Ok(None) => return Ok(()),
                Err(err) => return Err(RpcFailure::lost(self.frame_error(err))),
            }
        }
    }

    /// Politely close the connection (opcode 2). The socket is released when
    /// the client is dropped.
    pub fn close(&mut self) {
        let _ = self.transport.send(OP_CLOSE, "{}");
    }

    /// Send a command frame and wait until its response arrives.
    fn command(&mut self, payload: &str, nonce: Option<&str>) -> Result<(), RpcFailure> {
        self.transport
            .send(OP_FRAME, payload)
            .map_err(|err| RpcFailure::lost(self.frame_error(err)))?;

        let deadline = std::time::Instant::now() + RESPONSE_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let Some(frame) = self.recv(remaining)? else {
                return Err(RpcFailure::alive(RpcErrorKind::Timeout));
            };
            match frame.opcode {
                OP_FRAME => {
                    let json = match frame.json() {
                        Ok(json) => json,
                        Err(_) => continue,
                    };
                    let response_nonce = json.get("nonce").and_then(Value::as_str);
                    // Ignore unrelated dispatches (events we did not subscribe to)
                    // unless they are errors that cannot be tied to a nonce.
                    if let Some(wanted) = nonce {
                        match response_nonce {
                            Some(got) if got != wanted => continue,
                            None if json.get("evt").and_then(Value::as_str) != Some("ERROR") => {
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Some(err) = error_event(&json) {
                        return Err(RpcFailure::alive(RpcErrorKind::Rpc(err)));
                    }
                    return Ok(());
                }
                OP_CLOSE => return Err(RpcFailure::lost(self.close_error(&frame.payload))),
                OP_PING => self.answer_ping(&frame.payload)?,
                OP_PONG => continue,
                _ => continue,
            }
        }
    }

    fn answer_ping(&mut self, payload: &str) -> Result<(), RpcFailure> {
        self.transport
            .send(OP_PONG, payload)
            .map_err(|err| RpcFailure::lost(self.frame_error(err)))
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<Frame>, RpcFailure> {
        match self.transport.recv_timeout(timeout) {
            Ok(frame) => Ok(frame),
            Err(err) => Err(RpcFailure::lost(self.frame_error(err))),
        }
    }

    fn frame_error(&self, err: FrameError) -> RpcErrorKind {
        match err {
            FrameError::Io(io) => RpcErrorKind::Disconnected(io.to_string()),
            other => RpcErrorKind::Unexpected(other.to_string()),
        }
    }

    fn close_error(&self, payload: &str) -> RpcErrorKind {
        let json: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
        RpcErrorKind::Closed(RpcError {
            code: json.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: json
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
                .to_string(),
        })
    }

    fn next_nonce(&mut self) -> String {
        self.nonce_counter += 1;
        let mut random = [0u8; 4];
        let _ = getrandom::fill(&mut random);
        format!(
            "gameveil-{:x}-{:x}",
            self.nonce_counter,
            u32::from_be_bytes(random)
        )
    }
}

/// Return the error contained in an `ERROR` event, if `json` is one.
fn error_event(json: &Value) -> Option<RpcError> {
    if json.get("evt").and_then(Value::as_str) != Some("ERROR") {
        return None;
    }
    let data = json.get("data").unwrap_or(&Value::Null);
    Some(RpcError {
        code: data.get("code").and_then(Value::as_i64).unwrap_or(0),
        message: data
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error")
            .to_string(),
    })
}

fn parse_ready(json: &Value) -> Ready {
    let data = json.get("data").unwrap_or(&Value::Null);
    let user = data.get("user").unwrap_or(&Value::Null);
    let cdn_host = data
        .get("config")
        .and_then(|c| c.get("cdn_host"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("cdn.discordapp.com")
        .trim_start_matches("//")
        .trim_end_matches('/')
        .to_string();
    Ready {
        username: user
            .get("username")
            .and_then(Value::as_str)
            .map(str::to_string),
        user_id: user.get("id").and_then(Value::as_str).map(str::to_string),
        cdn_host,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    use crate::discord::protocol::{OP_FRAME, OP_PONG};
    use crate::discord::transport::{FakeDiscord, Transport};

    const CLIENT_ID: &str = "123456789012345678";

    fn ready_event() -> String {
        json!({
            "cmd": "DISPATCH",
            "data": {
                "v": 1,
                "config": {"cdn_host": "cdn.discordapp.com"},
                "user": {"id": "1", "username": "Tester"}
            },
            "evt": "READY"
        })
        .to_string()
    }

    fn ok_response(nonce: &str) -> String {
        json!({
            "cmd": "SET_ACTIVITY",
            "data": {"name": "Game", "type": 0},
            "nonce": nonce
        })
        .to_string()
    }

    /// Start a handshake against a fake peer. `respond` runs on a helper
    /// thread while the client blocks waiting for the reply.
    fn handshake(
        respond: impl FnOnce(FakeDiscord) + Send + 'static,
    ) -> Result<RpcClient, RpcFailure> {
        let (transport, fake) = Transport::fake();
        let responder = std::thread::spawn(move || respond(fake));
        let result = RpcClient::from_transport(transport, CLIENT_ID);
        responder.join().expect("responder thread panicked");
        result
    }

    /// Handshake successfully and give the fake peer back to the test.
    fn connected() -> (RpcClient, FakeDiscord) {
        let (transport, fake) = Transport::fake();
        let (back_tx, back_rx) = std::sync::mpsc::channel();
        let responder = std::thread::spawn(move || {
            fake.recv();
            fake.send(OP_FRAME, ready_event());
            back_tx.send(fake).ok();
        });
        let client = RpcClient::from_transport(transport, CLIENT_ID).expect("handshake failed");
        let fake = back_rx.recv().expect("peer was not returned");
        responder.join().unwrap();
        (client, fake)
    }

    #[test]
    fn handshake_sends_version_and_client_id() {
        let client = handshake(|fake| {
            let frame = fake.recv();
            assert_eq!(frame.opcode, OP_HANDSHAKE);
            let json = frame.json().unwrap();
            assert_eq!(json["v"], 1);
            assert_eq!(json["client_id"], CLIENT_ID);
            fake.send(OP_FRAME, ready_event());
        })
        .expect("handshake should succeed");
        assert_eq!(client.ready().username.as_deref(), Some("Tester"));
        assert_eq!(client.ready().cdn_host, "cdn.discordapp.com");
    }

    #[test]
    fn handshake_rejected_with_error_event() {
        let err = handshake(|fake| {
            fake.recv();
            fake.send(
                OP_FRAME,
                json!({
                    "cmd": "DISPATCH",
                    "evt": "ERROR",
                    "data": {"code": 4007, "message": "Invalid Client ID"}
                })
                .to_string(),
            );
        })
        .err()
        .expect("handshake should fail");
        assert!(matches!(&err.kind, RpcErrorKind::Rpc(e) if e.code == 4007));
        assert!(err.connection_lost);
        assert!(!err.retryable());
        assert!(err.to_string().to_lowercase().contains("client id"));
    }

    #[test]
    fn handshake_closed_with_close_frame() {
        let err = handshake(|fake| {
            fake.recv();
            fake.send(
                OP_CLOSE,
                json!({"code": 4000, "message": "Invalid Client ID"}).to_string(),
            );
        })
        .err()
        .unwrap();
        assert!(matches!(&err.kind, RpcErrorKind::Closed(e) if e.code == 4000));
        assert!(err.connection_lost);
        // Close code 4000 means "invalid client ID": never worth retrying.
        assert!(!err.retryable());
        let message = err.to_string();
        assert!(message.contains("Invalid Client ID"), "{message}");
        assert!(message.contains("Application ID was rejected"), "{message}");
    }

    #[test]
    fn handshake_disconnect_is_reported() {
        let err = handshake(|fake| {
            fake.recv();
            fake.disconnect();
        })
        .err()
        .unwrap();
        assert!(matches!(err.kind, RpcErrorKind::Disconnected(_)));
        assert!(err.connection_lost);
        assert!(err.retryable());
    }

    #[test]
    fn ping_is_answered_with_pong_while_waiting() {
        let (mut client, fake) = connected();
        let responder = std::thread::spawn(move || {
            let frame = fake.recv();
            assert_eq!(frame.opcode, OP_FRAME);
            let json = frame.json().unwrap();
            let nonce = json["nonce"].as_str().unwrap().to_string();
            // Answer a ping with the same payload first; it must not be
            // mistaken for the command response.
            fake.send(OP_PING, r#"{"ping":1}"#);
            let pong = fake.recv();
            assert_eq!(pong.opcode, OP_PONG);
            assert_eq!(pong.payload, r#"{"ping":1}"#);
            fake.send(OP_FRAME, ok_response(&nonce));
        });
        client
            .set_activity(&Activity {
                details: Some("Testing".into()),
                ..Activity::default()
            })
            .expect("set_activity should succeed");
        responder.join().unwrap();
    }

    #[test]
    fn set_activity_payload_contains_activity_and_pid() {
        let (mut client, fake) = connected();
        let responder = std::thread::spawn(move || {
            let frame = fake.recv();
            let json = frame.json().unwrap();
            assert_eq!(json["cmd"], "SET_ACTIVITY");
            assert_eq!(json["args"]["pid"], std::process::id());
            assert_eq!(json["args"]["activity"]["details"], "Testing");
            assert_eq!(json["args"]["activity"]["state"], "Ongoing");
            let nonce = json["nonce"].as_str().unwrap().to_string();
            fake.send(OP_FRAME, ok_response(&nonce));
        });
        let activity = Activity {
            details: Some("Testing".into()),
            state: Some("Ongoing".into()),
            ..Activity::default()
        };
        client
            .set_activity(&activity)
            .expect("set_activity should succeed");
        responder.join().unwrap();
    }

    #[test]
    fn clear_activity_sends_null_activity() {
        let (mut client, fake) = connected();
        let responder = std::thread::spawn(move || {
            let frame = fake.recv();
            let json = frame.json().unwrap();
            assert_eq!(json["cmd"], "SET_ACTIVITY");
            assert!(json["args"]["activity"].is_null());
            let nonce = json["nonce"].as_str().unwrap().to_string();
            fake.send(OP_FRAME, ok_response(&nonce));
        });
        client.clear_activity().expect("clear should succeed");
        responder.join().unwrap();
    }

    #[test]
    fn unrelated_messages_are_ignored_until_nonce_matches() {
        let (mut client, fake) = connected();
        let responder = std::thread::spawn(move || {
            let frame = fake.recv();
            let nonce = frame.json().unwrap()["nonce"].as_str().unwrap().to_string();
            fake.send(
                OP_FRAME,
                json!({"cmd": "DISPATCH", "evt": "SOMETHING_ELSE", "nonce": "other"}).to_string(),
            );
            fake.send(
                OP_FRAME,
                json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": "other",
                       "data": {"code": 4002, "message": "stale"}})
                .to_string(),
            );
            fake.send(OP_FRAME, ok_response(&nonce));
        });
        client
            .clear_activity()
            .expect("stale messages should be ignored");
        responder.join().unwrap();
    }

    #[test]
    fn activity_error_for_our_nonce_is_returned() {
        let (mut client, fake) = connected();
        let responder = std::thread::spawn(move || {
            let frame = fake.recv();
            let nonce = frame.json().unwrap()["nonce"].as_str().unwrap().to_string();
            fake.send(
                OP_FRAME,
                json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": nonce,
                       "data": {"code": 4000, "message": "Invalid Payload"}})
                .to_string(),
            );
        });
        let err = client
            .set_activity(&Activity {
                details: Some("x".into()),
                ..Activity::default()
            })
            .unwrap_err();
        assert!(matches!(&err.kind, RpcErrorKind::Rpc(e) if e.code == 4000));
        assert!(!err.connection_lost);
        assert!(!err.retryable());
        responder.join().unwrap();
    }

    #[test]
    fn disconnection_while_waiting_for_response() {
        let (mut client, fake) = connected();
        let responder = std::thread::spawn(move || {
            fake.recv();
            fake.disconnect();
        });
        let err = client.clear_activity().unwrap_err();
        assert!(matches!(err.kind, RpcErrorKind::Disconnected(_)));
        assert!(err.connection_lost);
        responder.join().unwrap();
    }

    #[test]
    fn no_reply_times_out_without_losing_the_connection() {
        let (mut client, _fake) = connected();
        let started = std::time::Instant::now();
        let err = client.clear_activity().unwrap_err();
        assert!(matches!(err.kind, RpcErrorKind::Timeout));
        assert!(!err.connection_lost);
        assert!(started.elapsed() >= RESPONSE_TIMEOUT - Duration::from_millis(50));
    }

    #[test]
    fn parses_ready_event() {
        let json = json!({
            "cmd": "DISPATCH",
            "data": {
                "v": 1,
                "config": {"cdn_host": "cdn.discordapp.com", "api_endpoint": "//discord.com/api", "environment": "production"},
                "user": {"id": "53908232506183680", "username": "Mason", "discriminator": "1337", "avatar": null}
            },
            "evt": "READY"
        });
        let ready = parse_ready(&json);
        assert_eq!(ready.username.as_deref(), Some("Mason"));
        assert_eq!(ready.user_id.as_deref(), Some("53908232506183680"));
        assert_eq!(ready.cdn_host, "cdn.discordapp.com");
    }

    #[test]
    fn ready_without_config_uses_default_cdn() {
        let ready = parse_ready(&json!({"cmd": "DISPATCH", "evt": "READY", "data": {}}));
        assert_eq!(ready.cdn_host, "cdn.discordapp.com");
        assert_eq!(ready.username, None);
    }

    #[test]
    fn detects_error_events() {
        let json = json!({
            "cmd": "SET_ACTIVITY",
            "data": {"code": 4000, "message": "Invalid Client ID"},
            "evt": "ERROR",
            "nonce": "abc"
        });
        let err = error_event(&json).unwrap();
        assert_eq!(err.code, 4000);
        assert_eq!(err.message, "Invalid Client ID");
        assert!(error_event(&json!({"cmd": "SET_ACTIVITY"})).is_none());
    }

    #[test]
    fn retryable_classification() {
        // Error event 4000 = invalid payload: retrying the same request fails.
        let bad_payload = RpcFailure::alive(RpcErrorKind::Rpc(RpcError {
            code: 4000,
            message: "Invalid Payload".into(),
        }));
        assert!(!bad_payload.retryable());

        // Close frame 4000 = invalid client ID: permanent for this app ID.
        let bad_client = RpcFailure::lost(RpcErrorKind::Closed(RpcError {
            code: 4000,
            message: "Invalid Client ID".into(),
        }));
        assert!(!bad_client.retryable());

        // Close frame 4002 = rate limited; close 1006 = abnormal close.
        for code in [4002, 1006] {
            let closed = RpcFailure::lost(RpcErrorKind::Closed(RpcError {
                code,
                message: String::new(),
            }));
            assert!(closed.retryable(), "close code {code} should be retryable");
        }

        // Rate limits and service hiccups reported as error events recover.
        let rate_limited = RpcFailure::alive(RpcErrorKind::Rpc(RpcError {
            code: 5011,
            message: "You are being rate limited.".into(),
        }));
        assert!(rate_limited.retryable());

        let not_running = RpcFailure::lost(RpcErrorKind::NotRunning);
        assert!(not_running.retryable());
        assert!(RpcFailure::lost(RpcErrorKind::Timeout).retryable());
    }
}
