//! Platform specific way of reaching Discord's local RPC socket.

use std::collections::VecDeque;
use std::fmt;
use std::net::TcpStream;
use std::sync::mpsc;
use std::thread::JoinHandle;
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
    reader: Option<JoinHandle<()>>,
}

/// Minimal bidirectional byte stream.
pub trait IoStream: std::io::Read + std::io::Write + Send {
    /// Duplicate the underlying socket handle for the reader thread.
    fn try_clone_stream(&self) -> std::io::Result<Box<dyn IoStream>>;

    /// Abort pending I/O so the reader thread can exit when the transport is
    /// dropped. Must be safe to call while another thread is blocked reading.
    fn shutdown(&self);
}

impl IoStream for TcpStream {
    fn try_clone_stream(&self) -> std::io::Result<Box<dyn IoStream>> {
        Ok(Box::new(self.try_clone()?))
    }

    fn shutdown(&self) {
        let _ = TcpStream::shutdown(self, std::net::Shutdown::Both);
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
        let reader = std::thread::Builder::new()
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
            reader: Some(reader),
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
            reader: None,
        };
        (transport, FakeDiscord { frame_tx, out_rx })
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        // Wake the reader thread (cancelling an overlapped read on Windows or
        // shutting down the Unix socket) and wait for it to release its cloned
        // handle. Without this, a transport dropped after an error or timeout
        // would leak both a thread and an open Discord IPC connection.
        self.inner.shutdown();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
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

    fn shutdown(&self) {}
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

        fn shutdown(&self) {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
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
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                Err(TransportError::BusyOrDenied)
            }
            Err(err) => Err(TransportError::Io(err)),
        }
    }

    pub(super) fn connect() -> Result<Option<(String, Stream)>, TransportError> {
        // Discord resolves the socket directory in this order on Linux/macOS.
        let mut roots: Vec<PathBuf> = Vec::new();
        for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Some(value) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                roots.push(PathBuf::from(value));
            }
        }
        roots.push(PathBuf::from("/tmp"));
        let mut dirs: Vec<PathBuf> = Vec::new();
        for root in &roots {
            dirs.push(root.clone());
            // Snap-packaged Discord exposes its socket inside snap.discord.
            dirs.push(root.join("snap.discord"));
            // Flatpak Discord (com.discordapp.Discord) exposes its socket in
            // its per-app XDG runtime directory.
            dirs.push(root.join("app/com.discordapp.Discord"));
        }
        // Keep the historical root/per-user locations as fallbacks.
        dirs.push(PathBuf::from("/run/user/0/snap.discord"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".flatpak/run/com.discordapp.Discord"));
        }

        let mut denied = false;
        for dir in dirs {
            for n in 0..ENDPOINT_COUNT {
                let name = format!("discord-ipc-{n}");
                let path = dir.join(&name);
                if !path.exists() {
                    continue;
                }
                match UnixStream::connect(&path) {
                    Ok(stream) => return Ok(Some((name, Stream(stream)))),
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::PermissionDenied
                        ) =>
                    {
                        if err.kind() == std::io::ErrorKind::PermissionDenied {
                            denied = true;
                        } else {
                            return Err(TransportError::BusyOrDenied);
                        }
                    }
                    // Stale socket or a sandbox that hides the path: keep looking.
                    Err(_) => continue,
                }
            }
        }
        if denied {
            Err(TransportError::BusyOrDenied)
        } else {
            Ok(None)
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
    use std::ptr;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    };

    use super::{ENDPOINT_COUNT, TransportError};

    /// How long a frame write may block before the IPC connection is
    /// considered dead. Keeps a stalled Discord pipe from freezing the worker.
    const WRITE_TIMEOUT: Duration = Duration::from_secs(8);

    /// A Windows named pipe opened for overlapped read/write access.
    ///
    /// Discord's pipe handle is synchronous unless `FILE_FLAG_OVERLAPPED` is
    /// passed to `CreateFile`, and Windows serializes synchronous I/O on the
    /// same file object. A dedicated reader thread blocked in `ReadFile`
    /// would therefore block every `WriteFile` from the main thread, which
    /// made GameVeil hang forever on the first command after the handshake.
    /// Overlapped operations let the reader wait while frames are written.
    pub(super) struct Stream {
        file: Arc<File>,
        /// Signalled by `shutdown` so a reader that is between overlapped
        /// reads notices the cancellation instead of issuing a fresh ReadFile
        /// after `CancelIoEx` already ran.
        cancel: Arc<Event>,
    }

    impl Stream {
        fn new(file: File) -> io::Result<Self> {
            Ok(Self {
                file: Arc::new(file),
                cancel: Arc::new(Event::new()?),
            })
        }

        fn handle(&self) -> HANDLE {
            self.file.as_raw_handle() as HANDLE
        }
    }

    impl Clone for Stream {
        fn clone(&self) -> Self {
            Self {
                file: Arc::clone(&self.file),
                cancel: Arc::clone(&self.cancel),
            }
        }
    }

    impl super::IoStream for Stream {
        fn try_clone_stream(&self) -> io::Result<Box<dyn super::IoStream>> {
            Ok(Box::new(self.clone()))
        }

        fn shutdown(&self) {
            // SAFETY: the event and pipe handles are valid while `self` is
            // alive. Signalling the event covers the race where the reader has
            // not yet issued ReadFile; CancelIoEx aborts a read already pending.
            unsafe {
                SetEvent(self.cancel.0);
                CancelIoEx(self.handle(), ptr::null());
            }
        }
    }

    /// A manual-reset Windows event used to wait for one overlapped operation.
    struct Event(HANDLE);

    impl Event {
        fn new() -> io::Result<Self> {
            // SAFETY: null attributes/name create an unnamed manual-reset event.
            let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(handle))
        }
    }

    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: the handle was created by `CreateEventW` and is owned here.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    // SAFETY: an event HANDLE is an opaque kernel object handle. The Win32
    // event APIs (SetEvent, WaitForSingleObject/WaitForMultipleObjects) are
    // thread-safe, and CloseHandle only runs when the last Arc reference drops.
    unsafe impl Send for Event {}
    unsafe impl Sync for Event {}

    impl Read for Stream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            // SAFETY: `cancel.0` is a valid event handle.
            if unsafe { WaitForSingleObject(self.cancel.0, 0) } == WAIT_OBJECT_0 {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "IPC transport was shut down",
                ));
            }
            let event = Event::new()?;
            let mut overlapped = OVERLAPPED {
                hEvent: event.0,
                ..OVERLAPPED::default()
            };
            let mut bytes_read = 0u32;
            let len = buf.len().min(u32::MAX as usize) as u32;
            // SAFETY: `buf` is valid for `len` bytes and `overlapped` stays
            // alive until the operation has completed.
            let result = unsafe {
                ReadFile(
                    self.handle(),
                    buf.as_mut_ptr(),
                    len,
                    &mut bytes_read,
                    &mut overlapped,
                )
            };
            if result == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(err);
                }
                // Wait for either read completion or shutdown. The shutdown
                // event closes the race where CancelIoEx ran just before this
                // ReadFile became pending.
                let handles = [event.0, self.cancel.0];
                // SAFETY: both handles are valid and `handles` outlives the call.
                let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) };
                let cancelled = wait == WAIT_OBJECT_0 + 1;
                if cancelled {
                    // SAFETY: the handle and overlapped structure are alive.
                    unsafe {
                        CancelIoEx(self.handle(), &overlapped);
                    }
                } else if wait != WAIT_OBJECT_0 {
                    let wait_error = io::Error::last_os_error();
                    // Wait failed; cancel and wait for completion before the
                    // stack OVERLAPPED and buffer go out of scope.
                    // SAFETY: the handle and overlapped structure are alive.
                    unsafe {
                        CancelIoEx(self.handle(), &overlapped);
                    }
                    let mut transferred = 0u32;
                    // SAFETY: waiting for the pending read to finish/cancel.
                    unsafe {
                        GetOverlappedResult(self.handle(), &overlapped, &mut transferred, 1);
                    }
                    return Err(wait_error);
                }
                let mut transferred = 0u32;
                // SAFETY: the operation has completed or was cancelled; this
                // call also reaps a cancelled operation before returning.
                let finished =
                    unsafe { GetOverlappedResult(self.handle(), &overlapped, &mut transferred, 1) };
                if cancelled {
                    return Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "IPC transport was shut down",
                    ));
                }
                if finished == 0 {
                    return Err(io::Error::last_os_error());
                }
                return Ok(transferred as usize);
            }
            Ok(bytes_read as usize)
        }
    }

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            let event = Event::new()?;
            let mut overlapped = OVERLAPPED {
                hEvent: event.0,
                ..OVERLAPPED::default()
            };
            let mut bytes_written = 0u32;
            let len = buf.len().min(u32::MAX as usize) as u32;
            // SAFETY: `buf` is valid for `len` bytes and `overlapped` stays
            // alive until the operation has completed or been cancelled.
            let result = unsafe {
                WriteFile(
                    self.handle(),
                    buf.as_ptr(),
                    len,
                    &mut bytes_written,
                    &mut overlapped,
                )
            };
            if result == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(err);
                }
                let timeout_ms = WRITE_TIMEOUT.as_millis().min(u32::MAX as u128) as u32;
                // SAFETY: `event.0` is a valid event handle.
                let wait = unsafe { WaitForSingleObject(event.0, timeout_ms) };
                if wait != WAIT_OBJECT_0 {
                    let wait_error = (wait != WAIT_TIMEOUT).then(io::Error::last_os_error);
                    // Cancel the pending write and always wait for the kernel to
                    // release the OVERLAPPED and buffer before returning, even
                    // when the cancel races with completion. Otherwise the stack
                    // data could be reused while the I/O is still pending.
                    // SAFETY: the handle and overlapped structure are alive.
                    unsafe {
                        CancelIoEx(self.handle(), &overlapped);
                    }
                    let mut transferred = 0u32;
                    // SAFETY: waiting for completion/cancellation of the I/O.
                    let finished = unsafe {
                        GetOverlappedResult(self.handle(), &overlapped, &mut transferred, 1)
                    };
                    if wait == WAIT_TIMEOUT {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "timed out writing to the Discord IPC pipe",
                        ));
                    }
                    if finished != 0 {
                        return Ok(transferred as usize);
                    }
                    return Err(wait_error.unwrap_or_else(io::Error::last_os_error));
                }
                let mut transferred = 0u32;
                // SAFETY: the event signalled that the write completed.
                let finished =
                    unsafe { GetOverlappedResult(self.handle(), &overlapped, &mut transferred, 1) };
                if finished == 0 {
                    return Err(io::Error::last_os_error());
                }
                return Ok(transferred as usize);
            }
            Ok(bytes_written as usize)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn open_file(path: &str) -> io::Result<File> {
        let wide: Vec<u16> = OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `handle` is a valid owned handle returned by CreateFileW.
        Ok(unsafe { File::from_raw_handle(handle as RawHandle) })
    }

    /// Open the named pipe for `name` in `dir` (the pipe namespace prefix).
    fn open_pipe(prefix: &str, name: &str, wait: Duration) -> io::Result<Stream> {
        let path = format!(r"{prefix}{name}");
        // `CreateFileW` reports ERROR_PIPE_BUSY while another instance of the
        // pipe is being created; retry for a short while before giving up,
        // which mirrors discord-rpc's WaitNamedPipe behaviour.
        let deadline = Instant::now() + wait;
        loop {
            match open_file(&path) {
                Ok(file) => return Stream::new(file),
                Err(err) if Instant::now() < deadline && is_pipe_busy(&err) => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// True if the error is `ERROR_PIPE_BUSY` (231), meaning the pipe exists
    /// but all of its instances are busy.
    fn is_pipe_busy(err: &io::Error) -> bool {
        err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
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
        match open_file(&full) {
            Ok(file) => Stream::new(file).map_err(TransportError::Io),
            Err(err) if is_pipe_busy(&err) => Err(TransportError::BusyOrDenied),
            Err(err) => Err(TransportError::Io(err)),
        }
    }

    pub(super) fn connect() -> Result<Option<(String, Stream)>, TransportError> {
        for n in 0..ENDPOINT_COUNT {
            let name = format!("discord-ipc-{n}");
            match open_pipe(r"\\?\pipe\", &name, Duration::from_millis(750)) {
                Ok(stream) => return Ok(Some((name, stream))),
                Err(err) if is_pipe_busy(&err) => return Err(TransportError::BusyOrDenied),
                // FILE_NOT_FOUND: no Discord on this endpoint; try the next one.
                Err(_) => continue,
            }
        }
        Ok(None)
    }
}
