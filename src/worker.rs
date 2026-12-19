//! Background presence worker.
//!
//! The GUI never talks to Discord directly. It owns a [`WorkerHandle`] and
//! sends commands; the worker thread owns the IPC connection, keeps it alive
//! (with automatic reconnects while a client id is selected), sends activities
//! and reports outcomes as [`WorkerEvent`]s.
//!
//! Keeping the socket on its own thread means a slow or absent Discord can
//! never freeze the UI.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::discord::activity::Activity;
use crate::discord::{RpcClient, RpcFailure};

/// First reconnect delay after a failure.
const RETRY_INITIAL: Duration = Duration::from_secs(2);
/// Upper bound for the exponential reconnect backoff.
const RETRY_MAX: Duration = Duration::from_secs(15);
/// How often the worker checks a live connection for a server-side close.
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// What the worker is currently doing, as far as the UI is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// Not connected and not trying to be.
    Disconnected,
    /// A connection attempt is in flight.
    Connecting,
    /// Connected to Discord and ready to show an activity.
    Connected {
        client_id: String,
        username: Option<String>,
        endpoint: String,
    },
    /// The last attempt failed. `retrying` is true when another attempt is
    /// scheduled automatically.
    Error { message: String, retrying: bool },
}

impl ConnectionState {
    pub fn is_connected(&self) -> bool {
        matches!(self, ConnectionState::Connected { .. })
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, ConnectionState::Connecting)
    }
}

/// Events sent from the worker to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerEvent {
    State(ConnectionState),
    Applied {
        request_id: u64,
        client_id: String,
    },
    ApplyFailed {
        request_id: u64,
        message: String,
        retryable: bool,
        connection_lost: bool,
    },
    Cleared {
        request_id: u64,
    },
    ClearFailed {
        request_id: u64,
        message: String,
        retryable: bool,
        connection_lost: bool,
    },
}

/// Commands sent from the UI to the worker.
#[derive(Debug)]
enum Command {
    Connect {
        client_id: String,
    },
    Disconnect,
    Apply {
        request_id: u64,
        client_id: String,
        // Boxed to keep the command channel small (an Activity is much larger
        // than the other commands).
        activity: Box<Activity>,
    },
    Clear {
        request_id: u64,
    },
    Shutdown,
}

/// A cloneable handle for sending commands to the worker thread.
#[derive(Debug, Clone)]
pub struct WorkerHandle {
    tx: Sender<Command>,
}

impl WorkerHandle {
    /// Connect (or switch) to the Discord application `client_id`.
    pub fn connect(&self, client_id: impl Into<String>) {
        let _ = self.tx.send(Command::Connect {
            client_id: client_id.into(),
        });
    }

    /// Disconnect, clearing the current activity first.
    pub fn disconnect(&self) {
        let _ = self.tx.send(Command::Disconnect);
    }

    /// Show `activity`. Connects first when necessary.
    pub fn apply(&self, request_id: u64, client_id: impl Into<String>, activity: Activity) {
        let _ = self.tx.send(Command::Apply {
            request_id,
            client_id: client_id.into(),
            activity: Box::new(activity),
        });
    }

    /// Clear the current activity and close the connection.
    pub fn clear(&self, request_id: u64) {
        let _ = self.tx.send(Command::Clear { request_id });
    }

    /// Clear the activity and stop the worker thread.
    pub fn shutdown(&self) {
        let _ = self.tx.send(Command::Shutdown);
    }
}

/// Start the worker thread. `notify` is called after each event is queued so
/// that a GUI can request a repaint without polling.
pub fn spawn<F>(notify: F) -> (WorkerHandle, Receiver<WorkerEvent>)
where
    F: Fn() + Send + 'static,
{
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let handle = WorkerHandle { tx: cmd_tx };
    let _ = std::thread::Builder::new()
        .name("gameveil-presence".into())
        .spawn(move || {
            let mut worker = Worker {
                rx: cmd_rx,
                tx: event_tx,
                notify: Box::new(notify),
                client: None,
                state: ConnectionState::Disconnected,
                desired: None,
                retry_at: None,
                backoff: RETRY_INITIAL,
            };
            worker.run();
        });
    (handle, event_rx)
}

/// A running worker. `run` owns the state machine.
struct Worker {
    rx: Receiver<Command>,
    tx: Sender<WorkerEvent>,
    notify: Box<dyn Fn() + Send>,
    client: Option<RpcClient>,
    state: ConnectionState,
    /// The client id we want to be connected with, if any.
    desired: Option<String>,
    /// When the next automatic reconnect attempt is due.
    retry_at: Option<Instant>,
    backoff: Duration,
}

impl Worker {
    fn run(&mut self) {
        loop {
            if self.client.is_none() {
                self.maybe_reconnect();
            }
            if let Some(client) = self.client.as_mut() {
                if let Err(failure) = client.check_connection() {
                    self.connection_lost(failure);
                }
            }

            let timeout = self.next_timeout();
            match self.rx.recv_timeout(timeout) {
                Ok(Command::Shutdown) => {
                    self.close_current();
                    self.state = ConnectionState::Disconnected;
                    // Emit unconditionally so a GUI waiting for clean shutdown
                    // does not have to time out when no connection was open.
                    self.emit(WorkerEvent::State(ConnectionState::Disconnected));
                    break;
                }
                Ok(command) => self.handle_command(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.close_current();
                    break;
                }
            }
        }
    }

    fn emit(&self, event: WorkerEvent) {
        if self.tx.send(event).is_ok() {
            (self.notify)();
        }
    }

    fn set_state(&mut self, state: ConnectionState) {
        if self.state != state {
            self.state = state.clone();
            self.emit(WorkerEvent::State(state));
        }
    }

    fn next_timeout(&self) -> Duration {
        if self.client.is_some() {
            return POLL_INTERVAL;
        }
        if self.desired.is_some() {
            return match self.retry_at {
                Some(at) => at.saturating_duration_since(Instant::now()),
                None => Duration::ZERO,
            };
        }
        // Nothing to do until the next command arrives.
        Duration::from_secs(3600)
    }

    /// Try to connect when a client id is desired and the backoff has elapsed.
    fn maybe_reconnect(&mut self) {
        let Some(client_id) = self.desired.clone() else {
            return;
        };
        if let Some(at) = self.retry_at {
            if Instant::now() < at {
                return;
            }
        }
        self.set_state(ConnectionState::Connecting);
        match RpcClient::connect(&client_id) {
            Ok(client) => {
                let state = ConnectionState::Connected {
                    client_id: client.client_id().to_string(),
                    username: client.ready().username.clone(),
                    endpoint: client.endpoint().to_string(),
                };
                self.client = Some(client);
                self.retry_at = None;
                self.backoff = RETRY_INITIAL;
                self.set_state(state);
            }
            Err(failure) => {
                self.connect_failed(failure);
            }
        }
    }

    /// Handle a failed connection attempt, scheduling a retry when useful.
    fn connect_failed(&mut self, failure: RpcFailure) -> RpcFailure {
        let message = failure.to_string();
        if failure.retryable() && self.desired.is_some() {
            self.set_state(ConnectionState::Error {
                message,
                retrying: true,
            });
            self.retry_at = Some(Instant::now() + self.backoff);
            self.backoff = (self.backoff * 2).min(RETRY_MAX);
        } else {
            // Retrying with the same client id would fail the same way.
            self.desired = None;
            self.retry_at = None;
            self.set_state(ConnectionState::Error {
                message,
                retrying: false,
            });
        }
        failure
    }

    /// Make sure we are connected with `client_id`, connecting or switching
    /// applications if needed.
    fn ensure_connected(&mut self, client_id: &str) -> Result<(), RpcFailure> {
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.client_id() == client_id)
        {
            return Ok(());
        }
        // Switching applications: clear the old presence and drop the old
        // connection before performing the handshake for the new one.
        if let Some(mut old) = self.client.take() {
            let _ = old.clear_activity();
            old.close();
        }
        self.desired = Some(client_id.to_string());
        self.retry_at = None;
        self.backoff = RETRY_INITIAL;
        self.set_state(ConnectionState::Connecting);
        match RpcClient::connect(client_id) {
            Ok(client) => {
                let state = ConnectionState::Connected {
                    client_id: client.client_id().to_string(),
                    username: client.ready().username.clone(),
                    endpoint: client.endpoint().to_string(),
                };
                self.client = Some(client);
                self.retry_at = None;
                self.set_state(state);
                Ok(())
            }
            Err(failure) => Err(self.connect_failed(failure)),
        }
    }

    /// React to a connection that broke after it had been established.
    fn connection_lost(&mut self, failure: RpcFailure) {
        self.client = None;
        let message = failure.to_string();
        if failure.retryable() && self.desired.is_some() {
            self.retry_at = Some(Instant::now() + self.backoff);
            self.backoff = (self.backoff * 2).min(RETRY_MAX);
            self.set_state(ConnectionState::Error {
                message,
                retrying: true,
            });
        } else {
            if !failure.retryable() {
                self.desired = None;
            }
            self.retry_at = None;
            self.set_state(ConnectionState::Error {
                message,
                retrying: false,
            });
        }
    }

    fn close_current(&mut self) {
        if let Some(mut client) = self.client.take() {
            let _ = client.clear_activity();
            client.close();
        }
        self.desired = None;
        self.retry_at = None;
        self.backoff = RETRY_INITIAL;
    }

    fn handle_command(&mut self, command: Command) {
        match command {
            Command::Connect { client_id } => {
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.client_id() == client_id)
                {
                    return;
                }
                if let Some(mut old) = self.client.take() {
                    let _ = old.clear_activity();
                    old.close();
                }
                self.desired = Some(client_id);
                self.retry_at = None;
                self.backoff = RETRY_INITIAL;
                self.set_state(ConnectionState::Connecting);
            }
            Command::Disconnect => {
                self.close_current();
                self.set_state(ConnectionState::Disconnected);
            }
            Command::Apply {
                request_id,
                client_id,
                activity,
            } => self.apply(request_id, &client_id, *activity),
            Command::Clear { request_id } => self.clear(request_id),
            Command::Shutdown => {}
        }
    }

    fn apply(&mut self, request_id: u64, client_id: &str, activity: Activity) {
        if let Err(failure) = self.ensure_connected(client_id) {
            self.emit(WorkerEvent::ApplyFailed {
                request_id,
                message: failure.to_string(),
                retryable: failure.retryable(),
                connection_lost: failure.connection_lost,
            });
            return;
        }

        let result = match self.client.as_mut() {
            Some(client) => client.set_activity(&activity),
            None => Err(RpcFailure {
                kind: crate::discord::RpcErrorKind::Disconnected(
                    "connection was closed before the activity could be sent".into(),
                ),
                connection_lost: true,
            }),
        };
        match result {
            Ok(()) => self.emit(WorkerEvent::Applied {
                request_id,
                client_id: client_id.to_string(),
            }),
            Err(failure) => {
                let retryable = failure.retryable();
                let connection_lost = failure.connection_lost;
                let message = failure.to_string();
                if connection_lost {
                    self.connection_lost(failure);
                } else {
                    // Discord rejected the command or did not answer in time
                    // while the connection stayed open. A previous activity may
                    // still be showing, so drop the connection (Discord clears
                    // the presence when the IPC session ends) and stop trying
                    // to keep this client id connected in the background.
                    if let Some(mut client) = self.client.take() {
                        client.close();
                    }
                    self.desired = None;
                    self.retry_at = None;
                    self.backoff = RETRY_INITIAL;
                    self.set_state(ConnectionState::Disconnected);
                }
                self.emit(WorkerEvent::ApplyFailed {
                    request_id,
                    message,
                    retryable,
                    connection_lost,
                });
            }
        }
    }

    fn clear(&mut self, request_id: u64) {
        // Stopping is final: forget the desired client id so a broken
        // connection is not re-established in the background.
        self.desired = None;
        self.retry_at = None;
        self.backoff = RETRY_INITIAL;

        let Some(mut client) = self.client.take() else {
            self.set_state(ConnectionState::Disconnected);
            self.emit(WorkerEvent::Cleared { request_id });
            return;
        };
        match client.clear_activity() {
            Ok(()) => {
                client.close();
                self.emit(WorkerEvent::Cleared { request_id });
                self.set_state(ConnectionState::Disconnected);
            }
            Err(failure) => {
                // `client` is dropped here, closing the socket. Report the
                // failure but do not reconnect: the user asked to stop.
                let retryable = failure.retryable();
                let connection_lost = failure.connection_lost;
                let message = failure.to_string();
                self.connection_lost(failure);
                self.emit(WorkerEvent::ClearFailed {
                    request_id,
                    message,
                    retryable,
                    connection_lost,
                });
            }
        }
    }
}

/// Poll events without blocking. Returns an empty vector when there are none.
pub fn drain_events(rx: &Receiver<WorkerEvent>) -> Vec<WorkerEvent> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_handle_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<WorkerHandle>();
    }

    #[test]
    fn connection_state_helpers() {
        assert!(!ConnectionState::Disconnected.is_connected());
        assert!(
            ConnectionState::Connected {
                client_id: "1".into(),
                username: None,
                endpoint: "discord-ipc-0".into()
            }
            .is_connected()
        );
        assert!(ConnectionState::Connecting.is_busy());
    }
}
