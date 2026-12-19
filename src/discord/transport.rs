//! Platform specific way of reaching Discord's local RPC socket.

use std::collections::VecDeque;
use std::fmt;
use std::net::TcpStream;
use std::sync::mpsc;
use std::time::Duration;

use super::protocol::{Frame, FrameError, read_frame};

/// The number of `discord-ipc-{n}` endpoints Discord may listen on.
pub const ENDPOINT_COUNT: u8 = 10;

/// A live connection to the Discord IPC socket.
///
/// Incoming frames are read on a background thread so that waiting for a
/// reply can time out without relying on platform specific socket timeouts.
pub struct Transport {
    inner: Box<dyn IoStream>,
    incoming: mpsc::Receiver<Result<Frame, FrameError>>,
    queued: VecDeque<Frame>,
    endpoint: String,
}

/// Minimal bidirectional byte stream.
pub trait IoStream: std::io::Read + std::io::Write + Send {
    /// Duplicate the underlying socket handle for the reader thread.
    fn try_clone_stream(&self) -> std::io::Result<Box<dyn IoStream>>;
}

impl IoStream for TcpStream {
    fn try_clone_stream(&self) -> std::io::Result<Box<dyn IoStream>> {
        Ok(Box::new(self.try_clone()?))
    }
}

impl Transport {
    /// Environment variable that overrides endpoint discovery, used by the
    /// integration tests and for debugging against a mock Discord peer.
    pub const ENDPOINT_OVERRIDE: &'static str = "GAMEVEIL_IPC_ENDPOINT";

    /// Connect to the first available Discord IPC endpoint and start the
    /// reader thread.
    ///
    /// Returns `Ok(None)` when Discord does not appear to be running, and
    /// `Err` when a socket was found but could not be used.
    ///
    /// If [`Transport::ENDPOINT_OVERRIDE`] is set, that endpoint is used
    /// instead of scanning for Discord.
    pub fn connect() -> Result<Option<Transport>, TransportError> {
        if let Some(spec) =
            std::env::var_os(Self::ENDPOINT_OVERRIDE).filter(|value| !value.is_empty())
        {
            let spec = spec.to_string_lossy().trim().to_string();
            return Ok(Some(Self::connect_override(&spec)?));
        }
        let Some((endpoint, inner)) = imp::connect()? else {
            return Ok(None);
        };
        Self::finish(endpoint, Box::new(inner))
    }

    /// Connect to an explicit endpoint instead of scanning for Discord.
    ///
    /// `tcp://host:port` speaks the RPC protocol over a TCP socket; anything
    /// else is treated as the path of a platform IPC socket or named pipe.
    fn connect_override(spec: &str) -> Result<Transport, TransportError> {
        let (endpoint, inner): (String, Box<dyn IoStream>) =
            if let Some(addr) = spec.strip_prefix("tcp://") {
                let stream = TcpStream::connect(addr).map_err(TransportError::Io)?;
                let _ = stream.set_nodelay(true);
                (spec.to_string(), Box::new(stream))
            } else {
                let stream = imp::connect_path(spec)?;
                (spec.to_string(), Box::new(stream))
            };
        Self::finish(endpoint, inner)?.ok_or(TransportError::NoEndpoint)
    }

    fn finish(
        endpoint: String,
        inner: Box<dyn IoStream>,
    ) -> Result<Option<Transport>, TransportError> {
        let read_half = inner.try_clone_stream()?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("gameveil-ipc-reader".into())
            .spawn(move || {
                let mut reader = read_half;
                loop {
                    match read_frame(&mut reader) {
                        Ok(frame) => {
                            if tx.send(Ok(frame)).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(Err(err));
                            break;
                        }
                    }
                }
            })
            .map_err(TransportError::Io)?;
        Ok(Some(Transport {
            inner,
            incoming: rx,
            queued: VecDeque::new(),
            endpoint,
        }))
    }

    /// The endpoint this connection uses, e.g. `discord-ipc-0`.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Write a complete frame. Discord expects each frame in a single write.
    pub fn send(&mut self, opcode: u32, payload: &str) -> Result<(), FrameError> {
        let bytes = super::protocol::encode(opcode, payload);
        self.inner.write_all(&bytes).map_err(FrameError::Io)
    }

    /// Read the next frame, waiting at most `timeout`.
    ///
    /// Returns `Ok(None)` on timeout and `Err` when the connection is gone.
    pub fn recv_timeout(&mut self, timeout: Duration) -> Result<Option<Frame>, FrameError> {
        if let Some(frame) = self.queued.pop_front() {
            return Ok(Some(frame));
        }
        match self.incoming.recv_timeout(timeout) {
            Ok(Ok(frame)) => Ok(Some(frame)),
            Ok(Err(err)) => Err(err),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(FrameError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "Discord closed the IPC connection",
            ))),
        }
    }

    /// Put a frame back so the next `recv_timeout` returns it again.
    pub fn push_back(&mut self, frame: Frame) {
        self.queued.push_front(frame);
    }

    /// Build a transport connected to an in-memory fake Discord peer instead
    /// of the real socket. Used by the protocol tests.
    #[cfg(test)]
    pub(crate) fn fake() -> (Transport, FakeDiscord) {
        let (frame_tx, frame_rx) = mpsc::channel();
        let (out_tx, out_rx) = mpsc::channel();
        let transport = Transport {
            inner: Box::new(SinkStream(out_tx)),
            incoming: frame_rx,
            queued: VecDeque::new(),
            endpoint: "fake".into(),
        };
        (transport, FakeDiscord { frame_tx, out_rx })
    }
}

/// A fake Discord peer for tests: records the frames the client sends and
/// lets the test queue frames for the client to receive.
#[cfg(test)]
pub(crate) struct FakeDiscord {
    frame_tx: mpsc::Sender<Result<Frame, FrameError>>,
    out_rx: mpsc::Receiver<Vec<u8>>,
}

#[cfg(test)]
impl FakeDiscord {
    /// Send a frame to the client.
    pub fn send(&self, opcode: u32, payload: impl Into<String>) {
        let _ = self.frame_tx.send(Ok(Frame::new(opcode, payload.into())));
    }

    /// Close the connection from the server side.
    pub fn disconnect(&self) {
        let _ = self.frame_tx.send(Err(FrameError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "peer closed",
        ))));
    }

    /// Receive the next frame written by the client, waiting up to 5 seconds.
    pub fn recv(&self) -> Frame {
        let bytes = self
            .out_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("client did not send a frame");
        let mut cursor = std::io::Cursor::new(bytes);
        read_frame(&mut cursor).expect("client sent a malformed frame")
    }
}

#[cfg(test)]
struct SinkStream(mpsc::Sender<Vec<u8>>);

#[cfg(test)]
impl std::io::Read for SinkStream {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

#[cfg(test)]
impl std::io::Write for SinkStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = self.0.send(buf.to_vec());
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
impl IoStream for SinkStream {
    fn try_clone_stream(&self) -> std::io::Result<Box<dyn IoStream>> {
        Err(std::io::Error::other("fake stream cannot be cloned"))
    }
}

/// Errors that can happen while looking for or using the IPC socket.
#[derive(Debug)]
pub enum TransportError {
    /// No Discord IPC endpoint is available (Discord is not running).
    NoEndpoint,
    /// The socket exists but could not be opened.
    BusyOrDenied,
    /// A socket level error.
    Io(std::io::Error),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::NoEndpoint => f.write_str(
                "no Discord IPC endpoint was found (is the Discord desktop app running?)",
            ),
            TransportError::BusyOrDenied => {
                f.write_str("a Discord IPC endpoint exists but could not be opened")
            }
            TransportError::Io(err) => write!(f, "IPC socket error: {err}"),
        }
    }
}

impl std::error::Error for TransportError {}

impl From<std::io::Error> for TransportError {
    fn from(err: std::io::Error) -> Self {
        TransportError::Io(err)
    }
}

#[cfg(unix)]
mod imp {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    use super::{ENDPOINT_COUNT, TransportError};

    pub(super) struct Stream(UnixStream);

    impl Stream {
        pub(super) fn try_clone(&self) -> std::io::Result<Stream> {
            Ok(Stream(self.0.try_clone()?))
        }
    }

    impl super::IoStream for Stream {
        fn try_clone_stream(&self) -> std::io::Result<Box<dyn super::IoStream>> {
            Ok(Box::new(self.try_clone()?))
        }
    }

    impl Read for Stream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }

    /// Connect to an explicit socket path (used by `GAMEVEIL_IPC_ENDPOINT`).
    pub(super) fn connect_path(path: &str) -> Result<Stream, TransportError> {
        match UnixStream::connect(path) {
            Ok(stream) => Ok(Stream(stream)),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                Err(TransportError::BusyOrDenied)
            }
            Err(err) => Err(TransportError::Io(err)),
        }
    }

    pub(super) fn connect() -> Result<Option<(String, Stream)>, TransportError> {
        // Discord resolves the socket directory in this order on Linux/macOS.
        let mut dirs: Vec<PathBuf> = Vec::new();
        for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Some(value) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                dirs.push(PathBuf::from(value));
            }
        }
        dirs.push(PathBuf::from("/tmp"));
        // Snap-packaged Discord uses its own private runtime directory.
        dirs.push(PathBuf::from("/run/user/0/snap.discord"));
        if let Some(home) = std::env::var_os("HOME") {
            // Flatpak Discord (com.discordapp.Discord) runs in its own sandbox and
            // exposes its socket through the host's XDG runtime directory under
            // the ".flatpak" symlink.
            dirs.push(PathBuf::from(home).join(".flatpak/run/com.discordapp.Discord"));
        }

        for dir in dirs {
            for n in 0..ENDPOINT_COUNT {
                let name = format!("discord-ipc-{n}");
                let path = dir.join(&name);
                if !path.exists() {
                    continue;
                }
                match UnixStream::connect(&path) {
                    Ok(stream) => return Ok(Some((name, Stream(stream)))),
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        return Err(TransportError::BusyOrDenied);
                    }
                    // Stale socket or a sandbox that hides the path: keep looking.
                    Err(_) => continue,
                }
            }
        }
        Ok(None)
    }
}

#[cfg(windows)]
mod imp {
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    use super::{ENDPOINT_COUNT, TransportError};

    /// `GENERIC_READ | GENERIC_WRITE`, the access Discord's RPC server expects.
    const GENERIC_READ_WRITE: u32 = 0x8000_0000 | 0x4000_0000;

    /// A Windows named pipe opened with read/write access.
    pub(super) struct Stream(File);

    impl Stream {
        pub(super) fn try_clone(&self) -> std::io::Result<Stream> {
            Ok(Stream(self.0.try_clone()?))
        }
    }

    impl super::IoStream for Stream {
        fn try_clone_stream(&self) -> std::io::Result<Box<dyn super::IoStream>> {
            Ok(Box::new(self.try_clone()?))
        }
    }

    impl Read for Stream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }

    /// Open the named pipe for `name` in `dir` (the pipe namespace prefix).
    ///
    /// `FILE_FLAG_OVERLAPPED` is deliberately not used: the reader runs on a
    /// dedicated thread and blocking reads are fine.
    fn open_pipe(prefix: &str, name: &str, wait: Duration) -> std::io::Result<File> {
        let path = format!(r"{prefix}{name}");
        // `CreateFileW` reports ERROR_PIPE_BUSY while another instance of the
        // pipe is being created; retry for a short while before giving up,
        // which mirrors discord-rpc's WaitNamedPipe behaviour.
        let deadline = Instant::now() + wait;
        loop {
            let result = OpenOptions::new()
                .read(true)
                .write(true)
                .access_mode(GENERIC_READ_WRITE)
                .open(&path);
            match result {
                Ok(file) => return Ok(file),
                Err(err) if Instant::now() < deadline && is_pipe_busy(&err) => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// True if the error is `ERROR_PIPE_BUSY` (231), meaning the pipe exists
    /// but all of its instances are busy.
    fn is_pipe_busy(err: &std::io::Error) -> bool {
        err.raw_os_error() == Some(231)
    }

    /// Open an explicit pipe path (used by `GAMEVEIL_IPC_ENDPOINT`).
    ///
    /// A bare pipe name such as `discord-ipc-1` is resolved inside the pipe
    /// namespace; full paths like `\\.\pipe\name` are used as given.
    pub(super) fn connect_path(path: &str) -> Result<Stream, TransportError> {
        let full = if path.starts_with(r"\\") {
            path.to_string()
        } else {
            format!(r"\\?\pipe\{path}")
        };
        match OpenOptions::new()
            .read(true)
            .write(true)
            .access_mode(GENERIC_READ_WRITE)
            .open(&full)
        {
            Ok(file) => Ok(Stream(file)),
            Err(err) if is_pipe_busy(&err) => Err(TransportError::BusyOrDenied),
            Err(err) => Err(TransportError::Io(err)),
        }
    }

    pub(super) fn connect() -> Result<Option<(String, Stream)>, TransportError> {
        for n in 0..ENDPOINT_COUNT {
            let name = format!("discord-ipc-{n}");
            match open_pipe(r"\\?\pipe\", &name, Duration::from_millis(750)) {
                Ok(file) => return Ok(Some((name, Stream(file)))),
                Err(err) if is_pipe_busy(&err) => return Err(TransportError::BusyOrDenied),
                // FILE_NOT_FOUND: no Discord on this endpoint; try the next one.
                Err(_) => continue,
            }
        }
        Ok(None)
    }
}
