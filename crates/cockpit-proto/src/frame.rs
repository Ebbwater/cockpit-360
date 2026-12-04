use bytes::Bytes;

/// A single transport-agnostic Cockpit protocol frame.
///
/// An empty `channel` (`""`) represents a JSON control message (`init`, `open`,
/// `ready`, `done`, `close`, `ping`, `pong`, `authorize`, `kill`, etc.).
/// A non-empty `channel` carries either JSON or raw binary payload data for that
/// open channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Channel identifier, or `""` for control messages.
    pub channel: String,
    /// Raw frame payload bytes.
    pub payload: Bytes,
}

impl Frame {
    /// Constructs a control frame (`channel == ""`).
    pub fn control(payload: impl Into<Bytes>) -> Self {
        Self {
            channel: String::new(),
            payload: payload.into(),
        }
    }

    /// Constructs a channel data frame for the given non-empty channel id.
    pub fn channel(channel: impl Into<String>, payload: impl Into<Bytes>) -> Self {
        Self {
            channel: channel.into(),
            payload: payload.into(),
        }
    }

    /// Returns `true` if this is a control frame (`channel` is empty).
    pub fn is_control(&self) -> bool {
        self.channel.is_empty()
    }
}
