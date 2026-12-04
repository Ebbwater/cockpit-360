use std::collections::BTreeMap;

use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::CockpitError;
use crate::mux::{ChannelEvent, CockpitClient, RawChannel};

/// Options for opening an `fsread1` channel.
#[derive(Debug, Clone, Default)]
pub struct FsOpenOptions {
    pub superuser: Option<String>,
    pub host: Option<String>,
    pub max_read_size: Option<i64>,
}

/// Result of reading a file over `fsread1`.
#[derive(Debug, Clone)]
pub struct FsReadResult {
    pub data: Bytes,
    /// Opaque modification tag returned in `close.tag` (`"-"` if file did not exist).
    pub tag: Option<String>,
}

/// A single directory entry emitted by Cockpit's `fslist1` channel.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FsListEntry {
    pub path: String,
    #[serde(default, rename = "type")]
    pub kind: String,
}

/// Metadata attributes returned by `fswatch1`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FsAttrInfo {
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub mode: Option<u32>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub mtime: Option<f64>,
    #[serde(default)]
    pub user: Option<Value>,
    #[serde(default)]
    pub group: Option<Value>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub entries: BTreeMap<String, Option<FsAttrInfo>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Events emitted by [`FsWatchStream`].
#[derive(Debug, Clone)]
pub enum FsWatchEvent {
    Update(Value),
    Closed {
        problem: Option<String>,
        message: Option<String>,
    },
}

/// Active `fswatch1` watcher handle.
pub struct FsWatchStream {
    raw: RawChannel,
}

impl FsWatchStream {
    /// Receives the next `fswatch1` JSON update or close notification.
    pub async fn recv(&mut self) -> Option<FsWatchEvent> {
        while let Some(ev) = self.raw.recv().await {
            match ev {
                ChannelEvent::Data(bytes) => {
                    if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                        return Some(FsWatchEvent::Update(val));
                    }
                }
                ChannelEvent::Close {
                    problem, message, ..
                } => {
                    return Some(FsWatchEvent::Closed { problem, message });
                }
                ChannelEvent::Ready(_)
                | ChannelEvent::Done(_)
                | ChannelEvent::Ack { .. }
                | ChannelEvent::Ping(_) => {}
            }
        }
        None
    }

    /// Closes the watch channel.
    pub async fn close(&mut self) -> Result<(), CockpitError> {
        self.raw.close().await
    }
}

/// Reads a remote file via Cockpit's `fsread1` channel.
pub async fn fs_read(
    client: &CockpitClient,
    path: &str,
    opts: FsOpenOptions,
) -> Result<FsReadResult, CockpitError> {
    let mut map = Map::new();
    map.insert("path".into(), Value::String(path.to_owned()));
    map.insert("binary".into(), Value::String("raw".into()));
    if let Some(limit) = opts.max_read_size {
        map.insert("max_read_size".into(), json!(limit));
    }
    if let Some(su) = opts.superuser {
        map.insert("superuser".into(), Value::String(su));
    }
    if let Some(host) = opts.host {
        map.insert("host".into(), Value::String(host));
    }

    let (mut raw, _) = client.open_raw_channel("fsread1", map).await?;
    let mut buf = Vec::new();
    while let Some(ev) = raw.recv().await {
        match ev {
            ChannelEvent::Data(chunk) => buf.extend_from_slice(&chunk),
            ChannelEvent::Done(_) => {}
            ChannelEvent::Close {
                problem,
                message,
                extra,
            } => {
                if let Some(p) = problem {
                    return Err(CockpitError::ChannelClosed {
                        channel: raw.id().to_owned(),
                        problem: p,
                        message: message.unwrap_or_default(),
                    });
                }
                let tag = extra.get("tag").and_then(Value::as_str).map(str::to_owned);
                return Ok(FsReadResult {
                    data: Bytes::from(buf),
                    tag,
                });
            }
            ChannelEvent::Ready(_) | ChannelEvent::Ack { .. } | ChannelEvent::Ping(_) => {}
        }
    }
    Err(CockpitError::TransportClosed)
}

/// Lists entries inside a remote directory via Cockpit's `fslist1` (`watch: false`) channel.
pub async fn fs_list(
    client: &CockpitClient,
    path: &str,
    opts: FsOpenOptions,
) -> Result<Vec<FsListEntry>, CockpitError> {
    let mut map = Map::new();
    map.insert("path".into(), Value::String(path.to_owned()));
    map.insert("watch".into(), Value::Bool(false));
    if let Some(su) = opts.superuser {
        map.insert("superuser".into(), Value::String(su));
    }
    if let Some(host) = opts.host {
        map.insert("host".into(), Value::String(host));
    }

    let (mut raw, _) = client.open_raw_channel("fslist1", map).await?;
    let mut entries = Vec::new();
    while let Some(ev) = raw.recv().await {
        match ev {
            ChannelEvent::Data(bytes) => {
                if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                    let event = val.get("event").and_then(Value::as_str).unwrap_or("");
                    if event == "present"
                        && let Some(entry_path) = val.get("path").and_then(Value::as_str)
                    {
                        let kind = val
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("file")
                            .to_owned();
                        entries.push(FsListEntry {
                            path: entry_path.to_owned(),
                            kind,
                        });
                    }
                }
            }
            ChannelEvent::Done(_) => {}
            ChannelEvent::Close {
                problem, message, ..
            } => {
                if let Some(p) = problem {
                    return Err(CockpitError::ChannelClosed {
                        channel: raw.id().to_owned(),
                        problem: p,
                        message: message.unwrap_or_default(),
                    });
                }
                return Ok(entries);
            }
            ChannelEvent::Ready(_) | ChannelEvent::Ack { .. } | ChannelEvent::Ping(_) => {}
        }
    }
    Err(CockpitError::TransportClosed)
}

/// Watches or stats a remote file/directory via `fswatch1`.
pub async fn fs_watch(
    client: &CockpitClient,
    path: &str,
    attrs: &[&str],
    watch: bool,
    opts: FsOpenOptions,
) -> Result<FsWatchStream, CockpitError> {
    let mut map = Map::new();
    map.insert("path".into(), Value::String(path.to_owned()));
    map.insert("attrs".into(), json!(attrs));
    map.insert("watch".into(), Value::Bool(watch));
    if let Some(su) = opts.superuser {
        map.insert("superuser".into(), Value::String(su));
    }
    if let Some(host) = opts.host {
        map.insert("host".into(), Value::String(host));
    }

    let (raw, _) = client.open_raw_channel("fswatch1", map).await?;
    Ok(FsWatchStream { raw })
}

/// Atomically writes/replaces a remote file via `fsreplace1`, returning the updated `tag`.
pub async fn fs_replace(
    client: &CockpitClient,
    path: &str,
    content: Bytes,
    expected_tag: Option<&str>,
    opts: FsOpenOptions,
) -> Result<Option<String>, CockpitError> {
    let mut map = Map::new();
    map.insert("path".into(), Value::String(path.to_owned()));
    map.insert("binary".into(), Value::String("raw".into()));
    map.insert("size".into(), json!(content.len()));
    if let Some(tag) = expected_tag {
        map.insert("tag".into(), Value::String(tag.to_owned()));
    }
    if let Some(su) = opts.superuser {
        map.insert("superuser".into(), Value::String(su));
    }
    if let Some(host) = opts.host {
        map.insert("host".into(), Value::String(host));
    }

    let (mut raw, _) = client.open_raw_channel("fsreplace1", map).await?;
    for chunk in content.chunks(16 * 1024) {
        raw.send_data(Bytes::copy_from_slice(chunk)).await?;
    }
    raw.send_done().await?;

    while let Some(ev) = raw.recv().await {
        if let ChannelEvent::Close {
            problem,
            message,
            extra,
        } = ev
        {
            if let Some(p) = problem {
                return Err(CockpitError::ChannelClosed {
                    channel: raw.id().to_owned(),
                    problem: p,
                    message: message.unwrap_or_default(),
                });
            }
            let tag = extra.get("tag").and_then(Value::as_str).map(str::to_owned);
            return Ok(tag);
        }
    }
    Err(CockpitError::TransportClosed)
}
