//! A dependency-light implementation of the Discord RPC protocol used for
//! Rich Presence ("set activity").
//!
//! The pieces are:
//!
//! * [`protocol`] – the IPC wire format (8 byte header + JSON payload),
//! * [`transport`] – finding and opening the local Discord socket,
//! * [`client`] – handshake, `SET_ACTIVITY`, ping/pong and error handling,
//! * [`activity`] – the activity object itself.
//!
//! External image URLs are passed to Discord as-is; the Discord desktop client
//! uploads them to its media proxy using the logged-in user's session.

pub mod activity;
pub mod client;
pub mod protocol;
pub mod transport;

pub use activity::Activity;
pub use client::{Ready, RpcClient, RpcErrorKind, RpcFailure};
