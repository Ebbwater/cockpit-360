use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use serde_json::{Map, Value};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::{debug, trace, warn};

use crate::control::{AuthorizeChallenge, ControlMessage, InitOptions, ServerInfo};
use crate::error::CockpitError;
use crate::frame::Frame;

/// Bounded capacity per channel inbox before overflow buffering engages.
pub const CHANNEL_QUEUE_CAP: usize = 1024;

/// Maximum per-channel overflow backlog before a non-flow-controlled peer is closed.
pub const MAX_CHANNEL_OVERFLOW: usize = 8192;

/// Events delivered to an open [`RawChannel`].
#[derive(Debug, Clone)]
pub enum ChannelEvent {
    Ready(Map<String, Value>),
    Data(Bytes),
    Done(Map<String, Value>),
    Ack {
        bytes: Option<u64>,
        extra: Map<String, Value>,
    },
    Ping(Map<String, Value>),
    Close {
        problem: Option<String>,
        message: Option<String>,
        extra: Map<String, Value>,
    },
}

/// Session-wide events broadcast by [`CockpitClient`].
#[derive(Debug, Clone)]
pub enum SessionEvent {
    /// Bridge or `cockpit-ws` requested authorization (`command: "authorize"`).
    Authorize(AuthorizeChallenge),
    /// Server completed initial `superuser` setup (`command: "superuser-init-done"`).
    SuperuserInitDone,
    /// Underlying transport closed or sent top-level `close`.
    Disconnected {
        problem: Option<String>,
        message: Option<String>,
    },
}

enum MuxCmd {
    Register {
        id: String,
        tx: mpsc::Sender<ChannelEvent>,
        open_frame: Frame,
        ack: oneshot::Sender<Result<(), CockpitError>>,
    },
    CloseAndUnregister {
        id: String,
        send_close: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PushStatus {
    Delivered,
    Overflowed,
    CapExceeded,
}

struct ChannelEntry {
    tx: mpsc::Sender<ChannelEvent>,
    overflow: VecDeque<ChannelEvent>,
    closing: bool,
}

impl ChannelEntry {
    fn new(tx: mpsc::Sender<ChannelEvent>) -> Self {
        Self {
            tx,
            overflow: VecDeque::new(),
            closing: false,
        }
    }

    /// Attempts to flush pending overflow items into the bounded channel without blocking.
    /// Returns `true` if `overflow` is completely drained.
    fn drain_overflow(&mut self) -> bool {
        while let Some(ev) = self.overflow.pop_front() {
            match self.tx.try_send(ev) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(ev)) => {
                    self.overflow.push_front(ev);
                    return false;
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    self.overflow.clear();
                    return true;
                }
            }
        }
        true
    }

    /// Enqueues `event` in strict FIFO order without ever awaiting on the receiver,
    /// preventing head-of-line blocking across channels.
    fn push(&mut self, event: ChannelEvent) -> PushStatus {
        if self.closing {
            return PushStatus::Delivered;
        }
        if self.drain_overflow() {
            match self.tx.try_send(event) {
                Ok(()) => PushStatus::Delivered,
                Err(mpsc::error::TrySendError::Full(ev)) => {
                    self.overflow.push_back(ev);
                    PushStatus::Overflowed
                }
                Err(mpsc::error::TrySendError::Closed(_)) => PushStatus::Delivered,
            }
        } else if self.overflow.len() >= MAX_CHANNEL_OVERFLOW {
            PushStatus::CapExceeded
        } else {
            self.overflow.push_back(event);
            PushStatus::Overflowed
        }
    }
}

struct ClientInner {
    tx: mpsc::Sender<Frame>,
    cmd_tx: mpsc::UnboundedSender<MuxCmd>,
    next_id: AtomicU64,
    channel_seed: String,
    server_info: ServerInfo,
    events_tx: broadcast::Sender<SessionEvent>,
    mux_task: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for ClientInner {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.mux_task.try_lock()
            && let Some(handle) = guard.take()
        {
            handle.abort();
        }
    }
}

/// Multiplexed Cockpit protocol client operating over a `(Sender<Frame>, Receiver<Frame>)` pair.
///
/// The background loop owns the active channel routing table exclusively (zero mutex locks on
/// frame dispatch) and delivers consumer-paced `pong` replies for `flow-control` backpressure.
#[derive(Clone)]
pub struct CockpitClient {
    inner: Arc<ClientInner>,
}

/// Raw open Cockpit channel handle.
pub struct RawChannel {
    id: String,
    tx: mpsc::Sender<Frame>,
    cmd_tx: mpsc::UnboundedSender<MuxCmd>,
    rx: mpsc::Receiver<ChannelEvent>,
    buffered: VecDeque<ChannelEvent>,
    closed: bool,
    closed_by_peer: bool,
    pongs_sent: u64,
}

impl Drop for RawChannel {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.cmd_tx.send(MuxCmd::CloseAndUnregister {
                id: self.id.clone(),
                send_close: !self.closed_by_peer,
            });
        }
    }
}

impl CockpitClient {
    /// Performs the `init` handshake over the provided frame channels and starts
    /// the lock-free background channel multiplexer.
    pub async fn connect(
        tx: mpsc::Sender<Frame>,
        mut rx: mpsc::Receiver<Frame>,
        options: InitOptions,
    ) -> Result<Self, CockpitError> {
        let mut init_obj = options.extra.clone();
        init_obj.insert("command".into(), Value::String("init".into()));
        init_obj.insert("version".into(), Value::Number(1.into()));
        init_obj.insert("host".into(), Value::String(options.host));
        if let Some(su) = options.superuser {
            init_obj.insert("superuser".into(), su);
        }

        let init_bytes = serde_json::to_vec(&init_obj)?;
        tx.send(Frame::control(init_bytes))
            .await
            .map_err(|_| CockpitError::TransportClosed)?;

        let (events_tx, _) = broadcast::channel(64);
        let mut deferred_events = Vec::new();

        let server_info = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let frame = rx.recv().await.ok_or(CockpitError::TransportClosed)?;
                if !frame.is_control() {
                    trace!(channel = %frame.channel, "ignoring non-control frame before init");
                    continue;
                }
                let ctrl = ControlMessage::from_json_bytes(&frame.payload)?;
                match ctrl {
                    ControlMessage::Init(info) => {
                        if let Some(problem) = &info.problem {
                            return Err(CockpitError::HandshakeProblem {
                                problem: problem.clone(),
                                message: info.message.clone().unwrap_or_default(),
                            });
                        }
                        if info.version != 1 {
                            return Err(CockpitError::UnsupportedVersion(info.version));
                        }
                        break Ok(info);
                    }
                    ControlMessage::Ping { channel, extra } => {
                        let pong = ControlMessage::Pong { channel, extra };
                        let _ = tx.send(Frame::control(pong.to_json_bytes()?)).await;
                    }
                    ControlMessage::Authorize {
                        cookie,
                        challenge,
                        extra,
                        ..
                    } => {
                        let challenge = AuthorizeChallenge {
                            cookie,
                            challenge: challenge.unwrap_or_default(),
                            prompt: extra
                                .get("prompt")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                            message: extra
                                .get("message")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                            echo: extra.get("echo").and_then(Value::as_bool).unwrap_or(false),
                            extra,
                        };
                        deferred_events.push(SessionEvent::Authorize(challenge));
                    }
                    ControlMessage::Close {
                        channel: None,
                        problem,
                        message,
                        ..
                    } => {
                        return Err(CockpitError::HandshakeProblem {
                            problem: problem.unwrap_or_else(|| "disconnected".into()),
                            message: message.unwrap_or_default(),
                        });
                    }
                    other => {
                        debug!(?other, "ignoring unexpected control message before init");
                    }
                }
            }
        })
        .await
        .map_err(|_| CockpitError::Timeout)??;

        let channel_seed = server_info.channel_seed.clone().unwrap_or_default();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        let inner = Arc::new(ClientInner {
            tx,
            cmd_tx,
            next_id: AtomicU64::new(1),
            channel_seed,
            server_info,
            events_tx,
            mux_task: Mutex::new(None),
        });

        for ev in deferred_events {
            let _ = inner.events_tx.send(ev);
        }

        let mux_inner = Arc::clone(&inner);
        let handle = tokio::spawn(async move {
            run_mux_loop(mux_inner, cmd_rx, rx).await;
        });
        *inner.mux_task.lock().await = Some(handle);

        Ok(Self { inner })
    }

    /// Returns metadata reported by the remote peer during `init`.
    pub fn server_info(&self) -> &ServerInfo {
        &self.inner.server_info
    }

    /// Subscribes to session-wide control events (`authorize`, `superuser-init-done`, `disconnect`).
    pub fn subscribe_events(&self) -> broadcast::Receiver<SessionEvent> {
        self.inner.events_tx.subscribe()
    }

    /// Sends a raw [`ControlMessage`] over the control channel (`""`).
    pub async fn send_control(&self, msg: ControlMessage) -> Result<(), CockpitError> {
        let bytes = msg.to_json_bytes()?;
        self.inner
            .tx
            .send(Frame::control(bytes))
            .await
            .map_err(|_| CockpitError::TransportClosed)
    }

    /// Responds to an `authorize` challenge identified by `cookie`.
    pub async fn send_authorize_response(
        &self,
        cookie: &str,
        response: &str,
    ) -> Result<(), CockpitError> {
        self.send_control(ControlMessage::Authorize {
            cookie: cookie.to_owned(),
            challenge: None,
            response: Some(response.to_owned()),
            extra: Map::new(),
        })
        .await
    }

    /// Sends a `kill` control message targeting a host and/or channel group.
    pub async fn kill(&self, host: Option<&str>, group: Option<&str>) -> Result<(), CockpitError> {
        self.send_control(ControlMessage::Kill {
            host: host.map(str::to_owned),
            group: group.map(str::to_owned),
            extra: Map::new(),
        })
        .await
    }

    /// Opens a Cockpit channel with the given `payload` type and JSON options,
    /// enabling `"flow-control": true` unless explicitly overridden, and waiting
    /// for the peer's `ready` (or `close` error) confirmation.
    ///
    /// Any channel data frames that arrive between `open` and `ready` (such as
    /// `dbus-json3`'s `{"owner": ...}` announcement) are buffered inside the
    /// returned [`RawChannel`] so nothing is lost.
    pub async fn open_raw_channel(
        &self,
        payload: &str,
        mut options: Map<String, Value>,
    ) -> Result<(RawChannel, Map<String, Value>), CockpitError> {
        options
            .entry("flow-control")
            .or_insert_with(|| Value::Bool(true));

        let id = self.next_channel_id();
        let (ev_tx, mut ev_rx) = mpsc::channel(CHANNEL_QUEUE_CAP);

        let open_msg = ControlMessage::Open {
            channel: id.clone(),
            payload: payload.to_owned(),
            options,
        };
        let open_frame = Frame::control(open_msg.to_json_bytes()?);

        let (ack_tx, ack_rx) = oneshot::channel();
        self.inner
            .cmd_tx
            .send(MuxCmd::Register {
                id: id.clone(),
                tx: ev_tx,
                open_frame,
                ack: ack_tx,
            })
            .map_err(|_| CockpitError::TransportClosed)?;

        ack_rx.await.map_err(|_| CockpitError::TransportClosed)??;

        struct PendingChannelGuard<'a> {
            id: Option<String>,
            cmd_tx: &'a mpsc::UnboundedSender<MuxCmd>,
        }

        impl Drop for PendingChannelGuard<'_> {
            fn drop(&mut self) {
                if let Some(id) = self.id.take() {
                    let _ = self.cmd_tx.send(MuxCmd::CloseAndUnregister {
                        id,
                        send_close: true,
                    });
                }
            }
        }

        let mut guard = PendingChannelGuard {
            id: Some(id),
            cmd_tx: &self.inner.cmd_tx,
        };

        let mut buffered = VecDeque::new();
        let mut pongs_sent = 0u64;
        loop {
            match ev_rx.recv().await {
                Some(ChannelEvent::Ready(info)) => {
                    let channel_id = guard.id.take().unwrap_or_default();
                    return Ok((
                        RawChannel {
                            id: channel_id,
                            tx: self.inner.tx.clone(),
                            cmd_tx: self.inner.cmd_tx.clone(),
                            rx: ev_rx,
                            buffered,
                            closed: false,
                            closed_by_peer: false,
                            pongs_sent,
                        },
                        info,
                    ));
                }
                Some(ChannelEvent::Ping(extra)) => {
                    let channel_id = guard.id.as_deref().unwrap_or_default();
                    send_channel_pong(&self.inner.tx, channel_id, extra).await?;
                    pongs_sent += 1;
                }
                Some(
                    ev @ (ChannelEvent::Data(_) | ChannelEvent::Done(_) | ChannelEvent::Ack { .. }),
                ) => {
                    buffered.push_back(ev);
                }
                Some(ChannelEvent::Close {
                    problem, message, ..
                }) => {
                    let channel_id = guard.id.take().unwrap_or_default();
                    return Err(CockpitError::ChannelClosed {
                        channel: channel_id,
                        problem: problem.unwrap_or_else(|| "closed".into()),
                        message: message.unwrap_or_default(),
                    });
                }
                None => {
                    guard.id.take();
                    return Err(CockpitError::TransportClosed);
                }
            }
        }
    }

    fn next_channel_id(&self) -> String {
        let seq = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        if self.inner.channel_seed.is_empty() {
            format!("ch-{seq}")
        } else {
            format!("{}{seq}", self.inner.channel_seed)
        }
    }

    /// Gracefully shuts down the background multiplexer task.
    pub async fn shutdown(&self) {
        if let Some(handle) = self.inner.mux_task.lock().await.take() {
            handle.abort();
        }
    }
}

impl RawChannel {
    /// Returns the unique Cockpit channel identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the number of flow-control `pong` frames sent after consumer reads.
    pub fn pongs_sent(&self) -> u64 {
        self.pongs_sent
    }

    pub(crate) fn tx_clone(&self) -> mpsc::Sender<Frame> {
        self.tx.clone()
    }

    /// Sends raw payload bytes on this channel.
    pub async fn send_data(&self, payload: impl Into<Bytes>) -> Result<(), CockpitError> {
        self.tx
            .send(Frame::channel(self.id.clone(), payload))
            .await
            .map_err(|_| CockpitError::TransportClosed)
    }

    /// Sends a channel-scoped control message (e.g., `done`, `options`, `close`).
    pub async fn send_control(&self, msg: ControlMessage) -> Result<(), CockpitError> {
        let bytes = msg.to_json_bytes()?;
        self.tx
            .send(Frame::control(bytes))
            .await
            .map_err(|_| CockpitError::TransportClosed)
    }

    /// Sends `{"command": "options", ...}` on this channel.
    pub async fn send_options(&self, options: Map<String, Value>) -> Result<(), CockpitError> {
        let mut obj = options;
        obj.insert("command".into(), Value::String("options".into()));
        obj.insert("channel".into(), Value::String(self.id.clone()));
        let bytes = serde_json::to_vec(&obj)?;
        self.tx
            .send(Frame::control(bytes))
            .await
            .map_err(|_| CockpitError::TransportClosed)
    }

    /// Sends `{"command": "done", "channel": ...}` to signal EOF on writes.
    pub async fn send_done(&self) -> Result<(), CockpitError> {
        self.send_control(ControlMessage::Done {
            channel: self.id.clone(),
            extra: Map::new(),
        })
        .await
    }

    /// Sends `{"command": "close", "channel": ...}` to close and unregister the channel.
    pub async fn close(&mut self) -> Result<(), CockpitError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let _ = self.cmd_tx.send(MuxCmd::CloseAndUnregister {
            id: self.id.clone(),
            send_close: false,
        });
        self.send_control(ControlMessage::Close {
            channel: Some(self.id.clone()),
            problem: None,
            message: None,
            extra: Map::new(),
        })
        .await
    }

    /// Receives the next [`ChannelEvent`] for this channel, automatically replying
    /// with flow-control `pong` frames in FIFO order as preceding frames are consumed.
    pub async fn recv(&mut self) -> Option<ChannelEvent> {
        loop {
            let ev = if let Some(ev) = self.buffered.pop_front() {
                Some(ev)
            } else {
                self.rx.recv().await
            }?;

            match ev {
                ChannelEvent::Ping(extra) => {
                    if send_channel_pong(&self.tx, &self.id, extra).await.is_ok() {
                        self.pongs_sent += 1;
                    }
                    continue;
                }
                ChannelEvent::Close { .. } => {
                    self.closed_by_peer = true;
                    self.closed = true;
                    return Some(ev);
                }
                other => return Some(other),
            }
        }
    }
}

async fn send_channel_pong(
    tx: &mpsc::Sender<Frame>,
    channel_id: &str,
    extra: Map<String, Value>,
) -> Result<(), CockpitError> {
    let pong = ControlMessage::Pong {
        channel: Some(channel_id.to_owned()),
        extra,
    };
    let bytes = pong.to_json_bytes()?;
    tx.send(Frame::control(bytes))
        .await
        .map_err(|_| CockpitError::TransportClosed)
}

async fn run_mux_loop(
    inner: Arc<ClientInner>,
    mut cmd_rx: mpsc::UnboundedReceiver<MuxCmd>,
    mut rx: mpsc::Receiver<Frame>,
) {
    let mut channels: HashMap<String, ChannelEntry> = HashMap::new();
    let mut has_overflow = false;

    loop {
        if has_overflow {
            has_overflow = drain_all_overflow(&mut channels);
        }

        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else {
                    break;
                };
                match cmd {
                    MuxCmd::Register { id, tx, open_frame, ack } => {
                        channels.insert(id.clone(), ChannelEntry::new(tx));
                        match inner.tx.send(open_frame).await {
                            Ok(()) => {
                                let _ = ack.send(Ok(()));
                            }
                            Err(_) => {
                                channels.remove(&id);
                                let _ = ack.send(Err(CockpitError::TransportClosed));
                            }
                        }
                    }
                    MuxCmd::CloseAndUnregister { id, send_close } => {
                        channels.remove(&id);
                        if send_close {
                            let ctrl = ControlMessage::Close {
                                channel: Some(id),
                                problem: None,
                                message: None,
                                extra: Map::new(),
                            };
                            if let Ok(bytes) = ctrl.to_json_bytes() {
                                let _ = inner.tx.try_send(Frame::control(bytes));
                            }
                        }
                    }
                }
            }
            frame = rx.recv() => {
                let Some(frame) = frame else {
                    break;
                };
                if frame.is_control() {
                    let ctrl = match ControlMessage::from_json_bytes(&frame.payload) {
                        Ok(c) => c,
                        Err(err) => {
                            warn!(%err, "failed to parse control message");
                            continue;
                        }
                    };
                    match ctrl {
                        ControlMessage::Ping { channel: None, extra } => {
                            let pong = ControlMessage::Pong { channel: None, extra };
                            if let Ok(bytes) = pong.to_json_bytes() {
                                let _ = inner.tx.send(Frame::control(bytes)).await;
                            }
                        }
                        ControlMessage::Ping { channel: Some(ch), extra } => {
                            if dispatch_local(&inner, &mut channels, &ch, ChannelEvent::Ping(extra)) {
                                has_overflow = true;
                            }
                        }
                        ControlMessage::Ready { channel, extra } => {
                            if dispatch_local(&inner, &mut channels, &channel, ChannelEvent::Ready(extra)) {
                                has_overflow = true;
                            }
                        }
                        ControlMessage::Done { channel, extra } => {
                            if dispatch_local(&inner, &mut channels, &channel, ChannelEvent::Done(extra)) {
                                has_overflow = true;
                            }
                        }
                        ControlMessage::Ack { channel, bytes, extra } => {
                            if dispatch_local(&inner, &mut channels, &channel, ChannelEvent::Ack { bytes, extra }) {
                                has_overflow = true;
                            }
                        }
                        ControlMessage::Close {
                            channel: Some(channel),
                            problem,
                            message,
                            extra,
                        } => {
                            if let Some(entry) = channels.get_mut(&channel)
                                && !entry.closing
                            {
                                let close_ev = ChannelEvent::Close {
                                    problem,
                                    message,
                                    extra,
                                };
                                match entry.push(close_ev.clone()) {
                                    PushStatus::Delivered => {
                                        channels.remove(&channel);
                                    }
                                    PushStatus::Overflowed => {
                                        entry.closing = true;
                                        has_overflow = true;
                                    }
                                    PushStatus::CapExceeded => {
                                        entry.overflow.push_back(close_ev);
                                        entry.closing = true;
                                        has_overflow = true;
                                    }
                                }
                            }
                        }
                        ControlMessage::Close {
                            channel: None,
                            problem,
                            message,
                            ..
                        } => {
                            let _ = inner
                                .events_tx
                                .send(SessionEvent::Disconnected { problem, message });
                            break;
                        }
                        ControlMessage::Authorize {
                            cookie,
                            challenge,
                            extra,
                            ..
                        } => {
                            let ch = AuthorizeChallenge {
                                cookie,
                                challenge: challenge.unwrap_or_default(),
                                prompt: extra
                                    .get("prompt")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                                message: extra
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                                echo: extra.get("echo").and_then(Value::as_bool).unwrap_or(false),
                                extra,
                            };
                            let _ = inner.events_tx.send(SessionEvent::Authorize(ch));
                        }
                        ControlMessage::SuperuserInitDone => {
                            let _ = inner.events_tx.send(SessionEvent::SuperuserInitDone);
                        }
                        ControlMessage::Pong { .. } | ControlMessage::Hint(_) => {}
                        other => {
                            trace!(?other, "unhandled control message");
                        }
                    }
                } else if dispatch_local(
                    &inner,
                    &mut channels,
                    &frame.channel,
                    ChannelEvent::Data(frame.payload),
                ) {
                    has_overflow = true;
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(2)), if has_overflow => {
                has_overflow = drain_all_overflow(&mut channels);
            }
        }
    }

    for (_, mut entry) in channels.drain() {
        let _ = entry.push(ChannelEvent::Close {
            problem: Some("disconnected".into()),
            message: None,
            extra: Map::new(),
        });
    }
    let _ = inner.events_tx.send(SessionEvent::Disconnected {
        problem: Some("disconnected".into()),
        message: None,
    });
}

fn dispatch_local(
    inner: &ClientInner,
    channels: &mut HashMap<String, ChannelEntry>,
    channel: &str,
    event: ChannelEvent,
) -> bool {
    let Some(entry) = channels.get_mut(channel) else {
        trace!(%channel, "dropping event for unknown/closed channel");
        return false;
    };
    match entry.push(event) {
        PushStatus::Delivered => false,
        PushStatus::Overflowed => true,
        PushStatus::CapExceeded => {
            warn!(
                %channel,
                cap = MAX_CHANNEL_OVERFLOW,
                "channel overflow cap exceeded; closing offending channel"
            );
            channels.remove(channel);
            let ctrl = ControlMessage::Close {
                channel: Some(channel.to_owned()),
                problem: Some("too-much-data".into()),
                message: Some("channel overflow buffer exceeded".into()),
                extra: Map::new(),
            };
            if let Ok(bytes) = ctrl.to_json_bytes() {
                let _ = inner.tx.try_send(Frame::control(bytes));
            }
            false
        }
    }
}

fn drain_all_overflow(channels: &mut HashMap<String, ChannelEntry>) -> bool {
    let mut still_pending = false;
    let mut to_remove = Vec::new();
    for (id, entry) in channels.iter_mut() {
        if entry.overflow.is_empty() {
            if entry.closing {
                to_remove.push(id.clone());
            }
            continue;
        }
        if entry.drain_overflow() {
            if entry.closing {
                to_remove.push(id.clone());
            }
        } else {
            still_pending = true;
        }
    }
    for id in to_remove {
        channels.remove(&id);
    }
    still_pending
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn mock_handshake(
        mut wire_rx: mpsc::Receiver<Frame>,
        wire_tx: mpsc::Sender<Frame>,
    ) -> (mpsc::Receiver<Frame>, mpsc::Sender<Frame>) {
        let client_init = wire_rx.recv().await.unwrap();
        assert!(client_init.is_control());
        let server_init = ControlMessage::Init(ServerInfo {
            version: 1,
            host: Some("mock-host".into()),
            channel_seed: Some("s:".into()),
            ..Default::default()
        });
        wire_tx
            .send(Frame::control(server_init.to_json_bytes().unwrap()))
            .await
            .unwrap();
        (wire_rx, wire_tx)
    }

    #[tokio::test]
    async fn consumer_driven_pong_backpressure_and_fifo_ordering() {
        let (c2s_tx, c2s_rx) = mpsc::channel(64);
        let (s2c_tx, s2c_rx) = mpsc::channel(64);

        let server = tokio::spawn(async move { mock_handshake(c2s_rx, s2c_tx).await });
        let client = CockpitClient::connect(c2s_tx, s2c_rx, InitOptions::default())
            .await
            .unwrap();
        let (mut s_rx, s_tx) = server.await.unwrap();

        let open_handle = tokio::spawn({
            let client = client.clone();
            async move { client.open_raw_channel("stream", Map::new()).await }
        });

        let open_frame = s_rx.recv().await.unwrap();
        let ControlMessage::Open {
            channel, options, ..
        } = ControlMessage::from_json_bytes(&open_frame.payload).unwrap()
        else {
            panic!("expected open");
        };
        assert_eq!(options.get("flow-control"), Some(&Value::Bool(true)));

        s_tx.send(Frame::control(
            ControlMessage::Ready {
                channel: channel.clone(),
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();

        let (mut ch, _) = open_handle.await.unwrap().unwrap();

        // Server sends data followed by channel-level ping with sequence=16384.
        s_tx.send(Frame::channel(
            channel.clone(),
            Bytes::from_static(b"chunk-1"),
        ))
        .await
        .unwrap();
        s_tx.send(Frame::control(
            ControlMessage::Ping {
                channel: Some(channel.clone()),
                extra: Map::from_iter([("sequence".into(), json!(16384))]),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        s_tx.send(Frame::channel(
            channel.clone(),
            Bytes::from_static(b"chunk-2"),
        ))
        .await
        .unwrap();

        tokio::task::yield_now().await;
        // Pong must NOT be sent until consumer actually consumes past the ping!
        assert!(s_rx.try_recv().is_err());

        // Consume chunk-1: pong still not emitted yet.
        let ev1 = ch.recv().await.unwrap();
        assert!(matches!(ev1, ChannelEvent::Data(ref b) if b.as_ref() == b"chunk-1"));
        assert_eq!(ch.pongs_sent(), 0);
        assert!(s_rx.try_recv().is_err());

        // Consuming chunk-2 advances past the FIFO ping and triggers Pong(sequence=16384).
        let ev2 = ch.recv().await.unwrap();
        assert!(matches!(ev2, ChannelEvent::Data(ref b) if b.as_ref() == b"chunk-2"));
        assert_eq!(ch.pongs_sent(), 1);

        let pong_frame = s_rx.recv().await.unwrap();
        let ControlMessage::Pong {
            channel: Some(p_ch),
            extra,
        } = ControlMessage::from_json_bytes(&pong_frame.payload).unwrap()
        else {
            panic!("expected channel pong");
        };
        assert_eq!(p_ch, channel);
        assert_eq!(extra.get("sequence"), Some(&json!(16384)));

        client.shutdown().await;
    }

    #[tokio::test]
    async fn burst_beyond_bounded_queue_does_not_drop_or_block_other_channels() {
        let (c2s_tx, c2s_rx) = mpsc::channel(4096);
        let (s2c_tx, s2c_rx) = mpsc::channel(4096);

        let server = tokio::spawn(async move { mock_handshake(c2s_rx, s2c_tx).await });
        let client = CockpitClient::connect(c2s_tx, s2c_rx, InitOptions::default())
            .await
            .unwrap();
        let (mut s_rx, s_tx) = server.await.unwrap();

        // Open two channels: slow_ch and fast_ch.
        let c1 = tokio::spawn({
            let client = client.clone();
            async move { client.open_raw_channel("stream", Map::new()).await }
        });
        let open1 = s_rx.recv().await.unwrap();
        let ControlMessage::Open {
            channel: ch1_id, ..
        } = ControlMessage::from_json_bytes(&open1.payload).unwrap()
        else {
            panic!();
        };
        s_tx.send(Frame::control(
            ControlMessage::Ready {
                channel: ch1_id.clone(),
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        let (mut slow_ch, _) = c1.await.unwrap().unwrap();

        let c2 = tokio::spawn({
            let client = client.clone();
            async move { client.open_raw_channel("dbus-json3", Map::new()).await }
        });
        let open2 = s_rx.recv().await.unwrap();
        let ControlMessage::Open {
            channel: ch2_id, ..
        } = ControlMessage::from_json_bytes(&open2.payload).unwrap()
        else {
            panic!();
        };
        s_tx.send(Frame::control(
            ControlMessage::Ready {
                channel: ch2_id.clone(),
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        let (mut fast_ch, _) = c2.await.unwrap().unwrap();

        // Flood slow_ch beyond CHANNEL_QUEUE_CAP (1024 -> send 1500 frames) without reading slow_ch!
        let total_burst = CHANNEL_QUEUE_CAP + 476;
        for i in 0..total_burst {
            s_tx.send(Frame::channel(ch1_id.clone(), format!("msg-{i}")))
                .await
                .unwrap();
        }
        s_tx.send(Frame::control(
            ControlMessage::Close {
                channel: Some(ch1_id.clone()),
                problem: None,
                message: None,
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();

        // fast_ch must still receive immediately with zero head-of-line blocking!
        s_tx.send(Frame::channel(ch2_id.clone(), b"fast-reply".as_slice()))
            .await
            .unwrap();
        let fast_ev = tokio::time::timeout(Duration::from_secs(2), fast_ch.recv())
            .await
            .expect("fast channel was head-of-line blocked")
            .unwrap();
        assert!(matches!(fast_ev, ChannelEvent::Data(b) if b.as_ref() == b"fast-reply"));

        // Drain slow_ch and confirm all 1500 frames arrive in order before Close.
        let mut count = 0usize;
        while let Some(ev) = slow_ch.recv().await {
            match ev {
                ChannelEvent::Data(b) => {
                    assert_eq!(b, format!("msg-{count}").as_bytes());
                    count += 1;
                }
                ChannelEvent::Close { .. } => break,
                _ => {}
            }
        }
        assert_eq!(count, total_burst);
        client.shutdown().await;
    }

    #[tokio::test]
    async fn open_raw_channel_cancellation_sends_close_and_unregisters() {
        let (c2s_tx, c2s_rx) = mpsc::channel(64);
        let (s2c_tx, s2c_rx) = mpsc::channel(64);

        let server = tokio::spawn(async move { mock_handshake(c2s_rx, s2c_tx).await });
        let client = CockpitClient::connect(c2s_tx, s2c_rx, InitOptions::default())
            .await
            .unwrap();
        let (mut s_rx, _s_tx) = server.await.unwrap();

        let (open_frame, _) = tokio::join!(
            s_rx.recv(),
            tokio::time::timeout(
                Duration::from_millis(25),
                client.open_raw_channel("stream", Map::new()),
            )
        );
        let open_frame = open_frame.unwrap();
        let ControlMessage::Open { channel: ch_id, .. } =
            ControlMessage::from_json_bytes(&open_frame.payload).unwrap()
        else {
            panic!("expected open");
        };

        let close_frame = tokio::time::timeout(Duration::from_secs(2), s_rx.recv())
            .await
            .expect("cancelled open_raw_channel must send close")
            .unwrap();
        let ControlMessage::Close {
            channel: Some(closed_id),
            ..
        } = ControlMessage::from_json_bytes(&close_frame.payload).unwrap()
        else {
            panic!("expected close for cancelled channel");
        };
        assert_eq!(closed_id, ch_id);
        client.shutdown().await;
    }

    #[tokio::test]
    async fn stalled_consumer_overflow_cap_closes_offending_channel_without_blocking_siblings() {
        let cap = CHANNEL_QUEUE_CAP + MAX_CHANNEL_OVERFLOW + 128;
        let (c2s_tx, c2s_rx) = mpsc::channel(64);
        let (s2c_tx, s2c_rx) = mpsc::channel(cap + 64);

        let server = tokio::spawn(async move { mock_handshake(c2s_rx, s2c_tx).await });
        let client = CockpitClient::connect(c2s_tx, s2c_rx, InitOptions::default())
            .await
            .unwrap();
        let (mut s_rx, s_tx) = server.await.unwrap();

        let c1 = tokio::spawn({
            let client = client.clone();
            async move { client.open_raw_channel("stream", Map::new()).await }
        });
        let open1 = s_rx.recv().await.unwrap();
        let ControlMessage::Open {
            channel: slow_id, ..
        } = ControlMessage::from_json_bytes(&open1.payload).unwrap()
        else {
            panic!();
        };
        s_tx.send(Frame::control(
            ControlMessage::Ready {
                channel: slow_id.clone(),
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        let (_slow_ch, _) = c1.await.unwrap().unwrap();

        let c2 = tokio::spawn({
            let client = client.clone();
            async move { client.open_raw_channel("dbus-json3", Map::new()).await }
        });
        let open2 = s_rx.recv().await.unwrap();
        let ControlMessage::Open {
            channel: fast_id, ..
        } = ControlMessage::from_json_bytes(&open2.payload).unwrap()
        else {
            panic!();
        };
        s_tx.send(Frame::control(
            ControlMessage::Ready {
                channel: fast_id.clone(),
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        let (mut fast_ch, _) = c2.await.unwrap().unwrap();

        for i in 0..(CHANNEL_QUEUE_CAP + MAX_CHANNEL_OVERFLOW + 8) {
            s_tx.send(Frame::channel(slow_id.clone(), format!("flood-{i}")))
                .await
                .unwrap();
        }

        let close_frame = tokio::time::timeout(Duration::from_secs(2), s_rx.recv())
            .await
            .expect("overflowing channel must trigger peer Close")
            .unwrap();
        let ControlMessage::Close {
            channel: Some(closed_id),
            problem,
            ..
        } = ControlMessage::from_json_bytes(&close_frame.payload).unwrap()
        else {
            panic!("expected close frame");
        };
        assert_eq!(closed_id, slow_id);
        assert_eq!(problem.as_deref(), Some("too-much-data"));

        s_tx.send(Frame::channel(fast_id, b"sibling-ok".as_slice()))
            .await
            .unwrap();
        let ev = tokio::time::timeout(Duration::from_secs(2), fast_ch.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(ev, ChannelEvent::Data(b) if b.as_ref() == b"sibling-ok"));
        client.shutdown().await;
    }

    #[tokio::test]
    async fn post_close_frames_while_closing_do_not_trail_close() {
        let (c2s_tx, c2s_rx) = mpsc::channel(64);
        let (s2c_tx, s2c_rx) = mpsc::channel(4096);

        let server = tokio::spawn(async move { mock_handshake(c2s_rx, s2c_tx).await });
        let client = CockpitClient::connect(c2s_tx, s2c_rx, InitOptions::default())
            .await
            .unwrap();
        let (mut s_rx, s_tx) = server.await.unwrap();

        let c1 = tokio::spawn({
            let client = client.clone();
            async move { client.open_raw_channel("stream", Map::new()).await }
        });
        let open1 = s_rx.recv().await.unwrap();
        let ControlMessage::Open { channel: ch_id, .. } =
            ControlMessage::from_json_bytes(&open1.payload).unwrap()
        else {
            panic!();
        };
        s_tx.send(Frame::control(
            ControlMessage::Ready {
                channel: ch_id.clone(),
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        let (mut ch, _) = c1.await.unwrap().unwrap();

        let pre_close = CHANNEL_QUEUE_CAP + 16;
        for i in 0..pre_close {
            s_tx.send(Frame::channel(ch_id.clone(), format!("ok-{i}")))
                .await
                .unwrap();
        }
        s_tx.send(Frame::control(
            ControlMessage::Close {
                channel: Some(ch_id.clone()),
                problem: None,
                message: None,
                extra: Map::new(),
            }
            .to_json_bytes()
            .unwrap(),
        ))
        .await
        .unwrap();
        s_tx.send(Frame::channel(ch_id, b"stray-after-close".as_slice()))
            .await
            .unwrap();

        let mut received = 0usize;
        let mut saw_close = false;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), ch.recv())
            .await
            .unwrap()
        {
            match ev {
                ChannelEvent::Data(b) => {
                    assert_ne!(b.as_ref(), b"stray-after-close");
                    received += 1;
                }
                ChannelEvent::Close { .. } => {
                    saw_close = true;
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(received, pre_close);
        assert!(saw_close);
        assert!(ch.recv().await.is_none());
        client.shutdown().await;
    }
}
