use crate::codec::CodecError;

/// Errors returned by [`crate::CockpitClient`] and typed Cockpit channels.
#[derive(Debug, thiserror::Error)]
pub enum CockpitError {
    #[error("codec error: {0}")]
    Codec(#[from] CodecError),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("transport closed unexpectedly")]
    TransportClosed,

    #[error("unsupported protocol version: {0}")]
    UnsupportedVersion(u32),

    #[error("handshake failed ({problem}): {message}")]
    HandshakeProblem { problem: String, message: String },

    #[error("channel {channel} closed ({problem}): {message}")]
    ChannelClosed {
        channel: String,
        problem: String,
        message: String,
    },

    #[error("d-bus error ({name}): {message}")]
    Dbus { name: String, message: String },

    #[error("unexpected protocol message: {0}")]
    Protocol(String),

    #[error("operation timed out")]
    Timeout,
}
