//! Zero-UI Cockpit protocol codec, session handshake, and typed channel multiplexer.

pub mod channels;
pub mod codec;
pub mod control;
pub mod error;
pub mod frame;
pub mod mux;

pub use channels::{
    DbusChannel, DbusOpenOptions, DbusSignal, ExecOutput, FsAttrInfo, FsListEntry, FsOpenOptions,
    FsReadResult, FsWatchEvent, FsWatchStream, MetricMetaEntry, MetricSpec, MetricsChannel,
    MetricsEvent, MetricsMeta, PackageHttpResponse, StreamChannel, StreamEvent, StreamOpenOptions,
    SuperuserController, SuperuserState, WindowSize, exec_capture, fetch_package_resource,
    fs_list, fs_read, fs_replace, fs_watch,
};
pub use codec::{CockpitCodec, CodecError, DEFAULT_MAX_FRAME_SIZE};
pub use control::{
    AuthorizeChallenge, ControlMessage, InitOptions, ServerInfo, SuperuserPrompt,
};
pub use error::CockpitError;
pub use frame::Frame;
pub use mux::{ChannelEvent, CockpitClient, RawChannel, SessionEvent};
