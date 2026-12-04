use bytes::Bytes;
use serde_json::{Map, Value, json};

use crate::error::CockpitError;
use crate::mux::{ChannelEvent, CockpitClient, RawChannel};

/// Terminal window dimensions for PTY `stream` channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub rows: u16,
    pub cols: u16,
}

/// Options for opening a Cockpit `stream` (`spawn`) channel.
#[derive(Debug, Clone)]
pub struct StreamOpenOptions {
    /// Command and arguments to execute (`spawn`).
    pub spawn: Vec<String>,
    /// Allocate a PTY (`pty: true`).
    pub pty: bool,
    /// Initial terminal dimensions when `pty` is `true`.
    pub window: Option<WindowSize>,
    /// Extra environment variables (`KEY=VALUE`).
    pub environ: Vec<String>,
    /// Working directory on remote host.
    pub directory: Option<String>,
    /// Stderr handling: `"out"`, `"message"`, or `"ignore"`.
    pub err: Option<String>,
    /// Superuser escalation (`"try"` or `"require"`).
    pub superuser: Option<String>,
    /// Target host if routed via bastion.
    pub host: Option<String>,
}

impl StreamOpenOptions {
    /// Creates options to spawn `command` with default non-PTY stdio.
    pub fn spawn(args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            spawn: args.into_iter().map(Into::into).collect(),
            pty: false,
            window: None,
            environ: Vec::new(),
            directory: None,
            err: None,
            superuser: None,
            host: None,
        }
    }

    /// Creates options to spawn an interactive PTY shell/command.
    pub fn pty(
        args: impl IntoIterator<Item = impl Into<String>>,
        rows: u16,
        cols: u16,
    ) -> Self {
        Self {
            spawn: args.into_iter().map(Into::into).collect(),
            pty: true,
            window: Some(WindowSize { rows, cols }),
            environ: vec!["TERM=xterm-256color".into()],
            directory: None,
            err: None,
            superuser: None,
            host: None,
        }
    }
}

/// Events yielded by a [`StreamChannel`].
#[derive(Debug, Clone)]
pub enum StreamEvent {
    Data(Bytes),
    Done,
    Closed {
        exit_status: Option<i64>,
        exit_signal: Option<String>,
        problem: Option<String>,
        message: Option<String>,
    },
}

/// Output captured from a one-shot command run via [`exec_capture`].
#[derive(Debug, Clone)]
pub struct ExecOutput {
    pub stdout: Bytes,
    pub exit_status: Option<i64>,
    pub message: Option<String>,
}

/// Bidirectional stream/PTY channel over Cockpit's `stream` payload.
pub struct StreamChannel {
    raw: RawChannel,
    pid: Option<i64>,
}

impl StreamChannel {
    /// Opens a `stream` channel spawning the configured process.
    pub async fn open(
        client: &CockpitClient,
        opts: StreamOpenOptions,
    ) -> Result<Self, CockpitError> {
        let mut map = Map::new();
        map.insert("spawn".into(), json!(opts.spawn));
        map.insert("binary".into(), Value::String("raw".into()));
        if opts.pty {
            map.insert("pty".into(), Value::Bool(true));
        }
        if let Some(w) = opts.window {
            map.insert("window".into(), json!({ "rows": w.rows, "cols": w.cols }));
        }
        if !opts.environ.is_empty() {
            map.insert("environ".into(), json!(opts.environ));
        }
        if let Some(dir) = opts.directory {
            map.insert("directory".into(), Value::String(dir));
        }
        if let Some(err) = opts.err {
            map.insert("err".into(), Value::String(err));
        }
        if let Some(su) = opts.superuser {
            map.insert("superuser".into(), Value::String(su));
        }
        if let Some(host) = opts.host {
            map.insert("host".into(), Value::String(host));
        }

        let (raw, ready_info) = client.open_raw_channel("stream", map).await?;
        let pid = ready_info.get("pid").and_then(Value::as_i64);
        Ok(Self { raw, pid })
    }

    /// Returns the remote process PID reported in `ready`, if available.
    pub fn pid(&self) -> Option<i64> {
        self.pid
    }

    /// Writes raw bytes to the remote process's stdin/PTY.
    pub async fn write(&self, data: impl Into<Bytes>) -> Result<(), CockpitError> {
        self.raw.send_data(data).await
    }

    /// Updates PTY window dimensions via `{"command": "options", "window": ...}`.
    pub async fn resize(&self, rows: u16, cols: u16) -> Result<(), CockpitError> {
        let mut map = Map::new();
        map.insert("window".into(), json!({ "rows": rows, "cols": cols }));
        self.raw.send_options(map).await
    }

    /// Closes stdin on the remote process (`done` control frame).
    pub async fn done(&self) -> Result<(), CockpitError> {
        self.raw.send_done().await
    }

    /// Force-closes the stream channel.
    pub async fn close(&mut self) -> Result<(), CockpitError> {
        self.raw.close().await
    }

    /// Receives the next stream event (`Data`, `Done`, or `Closed`).
    pub async fn recv(&mut self) -> Option<StreamEvent> {
        loop {
            match self.raw.recv().await? {
                ChannelEvent::Data(bytes) => return Some(StreamEvent::Data(bytes)),
                ChannelEvent::Done(_) => return Some(StreamEvent::Done),
                ChannelEvent::Close {
                    problem,
                    message,
                    extra,
                } => {
                    let exit_status = extra.get("exit-status").and_then(Value::as_i64);
                    let exit_signal = extra
                        .get("exit-signal")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    return Some(StreamEvent::Closed {
                        exit_status,
                        exit_signal,
                        problem,
                        message,
                    });
                }
                ChannelEvent::Ready(_) | ChannelEvent::Ack { .. } | ChannelEvent::Ping(_) => {
                    continue;
                }
            }
        }
    }
}

/// Runs a non-interactive remote command to completion and collects stdout and exit status.
pub async fn exec_capture(
    client: &CockpitClient,
    opts: StreamOpenOptions,
) -> Result<ExecOutput, CockpitError> {
    let mut ch = StreamChannel::open(client, opts).await?;
    ch.done().await?;

    let mut out = Vec::new();
    while let Some(ev) = ch.recv().await {
        match ev {
            StreamEvent::Data(chunk) => out.extend_from_slice(&chunk),
            StreamEvent::Done => {}
            StreamEvent::Closed {
                exit_status,
                problem,
                message,
                ..
            } => {
                if let Some(p) = problem
                    && exit_status.is_none()
                {
                    return Err(CockpitError::ChannelClosed {
                        channel: ch.raw.id().to_owned(),
                        problem: p,
                        message: message.unwrap_or_default(),
                    });
                }
                return Ok(ExecOutput {
                    stdout: Bytes::from(out),
                    exit_status,
                    message,
                });
            }
        }
    }

    Err(CockpitError::TransportClosed)
}
