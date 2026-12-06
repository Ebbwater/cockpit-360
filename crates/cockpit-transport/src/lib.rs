//! Unified SSH and WebSocket transport layer for Linux Cockpit sessions.

pub mod error;
pub mod ssh;
pub mod ws;

pub use cockpit_proto::Frame;
pub use error::TransportError;
#[cfg(feature = "russh")]
pub use ssh::native_russh::{
    HostKeyDecision, HostKeyPrompt, RusshConfig, SshAuthPrompt, connect_russh,
    connect_russh_interactive,
};
pub use ssh::{
    ParsedSshTarget, SshConfig, bridge_io_to_session, connect_local, connect_ssh,
    resolve_ssh_target,
};
pub use ws::{ConversationChallenge, WsConfig, connect_ws, connect_ws_interactive};

/// Transport-agnostic bidirectional Cockpit frame stream.
///
/// Both [`connect_ssh`] and [`connect_ws`] return a `CockpitSession` so
/// `cockpit-proto` and `cockpit-ui` run identically across transports.
pub struct CockpitSession {
    pub tx: tokio::sync::mpsc::Sender<Frame>,
    pub rx: tokio::sync::mpsc::Receiver<Frame>,
}
