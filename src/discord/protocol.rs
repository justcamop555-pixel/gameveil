//! Discord IPC wire format.
//!
//! Every message is a frame: an 8 byte little-endian header (opcode, length)
//! followed by a UTF-8 JSON payload.
//!
//! ```text
//! [opcode: u32 le][length: u32 le][json payload: length bytes]
//! ```

use std::fmt;
use std::io;

/// Frame opcodes as listed in the Discord RPC documentation.
pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

pub const HEADER_LEN: usize = 8;

/// Upper bound for a single incoming frame. Discord frames are small (a few
/// KiB); anything larger means the stream is corrupt and we should not try to
/// allocate it.
pub const MAX_FRAME_LEN: usize = 1024 * 1024;

#[derive(Debug)]
pub enum FrameError {
    /// I/O error while reading or writing; includes unexpected end of stream.
    Io(io::Error),
    /// The header announced a payload larger than [`MAX_FRAME_LEN`].
    TooLarge(u32),
    /// The payload was not valid UTF-8.
    Encoding,
}

impl FrameError {
    /// True when the error means the connection is gone.
    pub fn is_disconnect(&self) -> bool {
        matches!(self, FrameError::Io(_))
    }
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Io(err) => write!(f, "IPC I/O error: {err}"),
            FrameError::TooLarge(len) => {
                write!(f, "IPC frame of {len} bytes exceeds the limit")
            }
            FrameError::Encoding => f.write_str("IPC payload is not valid UTF-8"),
        }
    }
}

impl std::error::Error for FrameError {}

impl From<io::Error> for FrameError {
    fn from(err: io::Error) -> Self {
        FrameError::Io(err)
    }
}

/// A decoded frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub opcode: u32,
    pub payload: String,
}

impl Frame {
    pub fn new(opcode: u32, payload: impl Into<String>) -> Self {
        Self {
            opcode,
            payload: payload.into(),
        }
    }

    /// Parse the payload as JSON.
    pub fn json(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::from_str(&self.payload)
    }
}

/// Encode a frame into its wire representation.
pub fn encode(opcode: u32, payload: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload.as_bytes());
    out
}

/// Decode the 8 byte header into `(opcode, payload_len)`.
pub fn decode_header(header: &[u8; HEADER_LEN]) -> (u32, u32) {
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    (opcode, len)
}

/// Read one frame from `reader`.
pub fn read_frame<R: io::Read>(reader: &mut R) -> Result<Frame, FrameError> {
    let mut header = [0u8; HEADER_LEN];
    reader.read_exact(&mut header)?;
    let (opcode, len) = decode_header(&header);
    let len = len as usize;
    if len > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge(len as u32));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    let payload = String::from_utf8(payload).map_err(|_| FrameError::Encoding)?;
    Ok(Frame { opcode, payload })
}

/// Write one frame to `writer` as a single buffer (Discord expects the whole
/// frame to arrive in one write).
pub fn write_frame<W: io::Write>(writer: &mut W, opcode: u32, payload: &str) -> io::Result<()> {
    let bytes = encode(opcode, payload);
    writer.write_all(&bytes)?;
    writer.flush()
}

/// Build the JSON payload of a handshake command.
pub fn handshake_payload(client_id: &str) -> String {
    serde_json::json!({ "v": 1, "client_id": client_id }).to_string()
}

/// Build a `SET_ACTIVITY` command payload.
///
/// `activity` of `None` clears the presence.
pub fn set_activity_payload(pid: u32, activity: Option<serde_json::Value>, nonce: &str) -> String {
    let mut args = serde_json::Map::new();
    args.insert("pid".into(), serde_json::json!(pid));
    match activity {
        Some(activity) => {
            args.insert("activity".into(), activity);
        }
        None => {
            args.insert("activity".into(), serde_json::Value::Null);
        }
    }
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": serde_json::Value::Object(args),
        "nonce": nonce,
    })
    .to_string()
}

/// Errors reported by Discord inside an `ERROR` event or a `CLOSE` frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    /// Human friendly explanation for an `ERROR` event (a command failed).
    ///
    /// The hints follow the error table used by Discord's RPC libraries.
    pub fn explanation(&self) -> String {
        let hint = match self.code {
            1000 => "Discord reported an unknown error. Try again.",
            1001 => "Discord is temporarily unavailable. Try again in a moment.",
            1002 => "Discord aborted the request. Try again.",
            4000 => "Discord rejected the payload. Check details, images, party size and buttons.",
            4002 => "Discord did not recognise the command.",
            4004 => "Discord did not recognise the event.",
            4006 => "This command is not permitted for the connection.",
            4007 => "The client ID is missing or invalid.",
            4008 => "This origin is not allowed to use RPC.",
            4009 => "The OAuth2 token was rejected.",
            5011 => "Discord rate-limited this request. Wait a moment and try again.",
            _ => "",
        };
        format_rpc_error("Discord error", self, hint)
    }

    /// Human friendly explanation for a `CLOSE` frame (the connection ended).
    ///
    /// Close frames use a different set of codes than `ERROR` events: for
    /// example close code 4000 means "invalid client ID".
    pub fn close_explanation(&self) -> String {
        let hint = match self.code {
            1000 => "the connection was closed normally",
            1003 => "the message was not supported",
            1006 => "the connection closed unexpectedly",
            4000 => {
                "the Application ID was rejected. Check that it belongs to a real Discord application"
            }
            4001 => "this origin is not allowed to use RPC",
            4002 => "you are being rate limited. Wait a moment and try again",
            4003 => "the OAuth2 token was revoked",
            4004 => "the RPC version is not supported",
            4005 => "the encoding is not supported",
            _ => "",
        };
        format_rpc_error("Discord closed the connection", self, hint)
    }
}

fn format_rpc_error(prefix: &str, err: &RpcError, hint: &str) -> String {
    match (err.message.is_empty(), hint.is_empty()) {
        (true, true) => format!("{prefix} (code {})", err.code),
        (false, true) => format!("{prefix} (code {}): {}", err.code, err.message),
        (true, false) => format!("{prefix} (code {}): {hint}", err.code),
        (false, false) => format!("{prefix} (code {}): {} — {hint}", err.code, err.message),
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (code {})", self.message, self.code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_roundtrip() {
        let encoded = encode(OP_FRAME, r#"{"a":1}"#);
        assert_eq!(&encoded[..4], &[1, 0, 0, 0]);
        assert_eq!(&encoded[4..8], &[7, 0, 0, 0]);
        assert_eq!(&encoded[8..], br#"{"a":1}"#);
        let header: [u8; 8] = encoded[..8].try_into().unwrap();
        assert_eq!(decode_header(&header), (OP_FRAME, 7));
    }

    #[test]
    fn read_write_frames() {
        let mut buffer = Vec::new();
        write_frame(&mut buffer, OP_HANDSHAKE, &handshake_payload("123")).unwrap();
        write_frame(&mut buffer, OP_PONG, "").unwrap();

        let mut cursor = std::io::Cursor::new(buffer);
        let first = read_frame(&mut cursor).unwrap();
        assert_eq!(first.opcode, OP_HANDSHAKE);
        assert_eq!(first.json().unwrap()["client_id"], "123");
        assert_eq!(first.json().unwrap()["v"], 1);
        let second = read_frame(&mut cursor).unwrap();
        assert_eq!(second.opcode, OP_PONG);
        assert!(second.payload.is_empty());
        assert!(read_frame(&mut cursor).is_err());
    }

    #[test]
    fn oversized_frame_is_rejected() {
        let mut bytes = encode(OP_FRAME, "x").to_vec();
        bytes[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut cursor = std::io::Cursor::new(bytes);
        assert!(matches!(
            read_frame(&mut cursor),
            Err(FrameError::TooLarge(_))
        ));
    }

    #[test]
    fn invalid_utf8_is_rejected() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&OP_FRAME.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&[0xff, 0xfe]);
        let mut cursor = std::io::Cursor::new(bytes);
        assert!(matches!(read_frame(&mut cursor), Err(FrameError::Encoding)));
    }

    #[test]
    fn set_activity_payload_shape() {
        let payload = set_activity_payload(42, None, "nonce-1");
        let json: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(json["cmd"], "SET_ACTIVITY");
        assert_eq!(json["args"]["pid"], 42);
        assert!(json["args"]["activity"].is_null());
        assert_eq!(json["nonce"], "nonce-1");

        let payload = set_activity_payload(1, Some(serde_json::json!({"details": "hi"})), "n");
        let json: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(json["args"]["activity"]["details"], "hi");
    }

    #[test]
    fn error_explanation_mentions_known_codes() {
        let err = RpcError {
            code: 4000,
            message: "Invalid Payload".into(),
        };
        let text = err.explanation();
        assert!(text.contains("4000"));
        assert!(text.contains("Invalid Payload"));
        assert!(text.contains("rejected the payload"));

        let err = RpcError {
            code: 9999,
            message: "Weird".into(),
        };
        assert!(err.explanation().contains("Weird"));
        assert!(
            RpcError {
                code: 9999,
                message: String::new()
            }
            .explanation()
            .contains("(code 9999)")
        );
    }

    #[test]
    fn close_explanation_uses_close_codes() {
        // Close code 4000 is "invalid client ID", unlike error event 4000
        // which means "invalid payload".
        let err = RpcError {
            code: 4000,
            message: "Invalid Client ID".into(),
        };
        let text = err.close_explanation();
        assert!(text.contains("Invalid Client ID"));
        assert!(text.contains("Application ID was rejected"));
        assert!(text.contains("(code 4000)"));

        let normal = RpcError {
            code: 1000,
            message: String::new(),
        };
        assert!(normal.close_explanation().contains("closed normally"));

        let odd = RpcError {
            code: 4999,
            message: "Odd".into(),
        };
        assert_eq!(
            odd.close_explanation(),
            "Discord closed the connection (code 4999): Odd"
        );
    }
}
