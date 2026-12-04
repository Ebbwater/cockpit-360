use thiserror::Error;

/// Errors returned by [`crate::connect_ssh`], [`crate::connect_ws`], and [`crate::connect_local`].
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("failed to spawn ssh process ({binary}): {source}")]
    SshSpawn {
        binary: String,
        #[source]
        source: std::io::Error,
    },

    #[error("ssh target cannot be empty")]
    EmptyTarget,

    #[error("invalid WebSocket URL `{url}`: {reason}")]
    InvalidUrl { url: String, reason: String },

    #[error("TLS configuration error: {0}")]
    TlsConfig(String),

    #[error("authentication failed: {0}")]
    AuthFailed(String),

    #[error("WebSocket connection error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    #[error("HTTP request error: {0}")]
    Http(#[from] http::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("native russh error: {0}")]
    #[cfg(feature = "russh")]
    Russh(String),
}
