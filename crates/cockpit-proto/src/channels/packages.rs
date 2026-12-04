use std::collections::BTreeMap;

use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::CockpitError;
use crate::mux::{ChannelEvent, CockpitClient};

/// Response returned by Cockpit's internal `http-stream1` (`internal: "packages"`) channel.
#[derive(Debug, Clone)]
pub struct PackageHttpResponse {
    pub status: u16,
    pub reason: String,
    pub headers: BTreeMap<String, String>,
    pub body: Bytes,
}

#[derive(Deserialize)]
struct PackageHttpHead {
    status: u16,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

/// Fetches a Cockpit package asset (e.g. `"/system/index.html"`, `"/base1/cockpit.js"`,
/// `"/manifests.json"`) via `cockpit-bridge`'s `http-stream1` (`internal: "packages"`).
pub async fn fetch_package_resource(
    client: &CockpitClient,
    path: &str,
    request_headers: BTreeMap<String, String>,
) -> Result<PackageHttpResponse, CockpitError> {
    let mut opts = Map::new();
    opts.insert("internal".into(), Value::String("packages".into()));
    opts.insert("method".into(), Value::String("GET".into()));
    opts.insert("path".into(), Value::String(path.to_owned()));
    opts.insert("headers".into(), json!(request_headers));
    opts.insert("binary".into(), Value::String("raw".into()));

    let (mut raw, _) = client.open_raw_channel("http-stream1", opts).await?;
    raw.send_done().await?;

    let mut head: Option<PackageHttpHead> = None;
    let mut body = Vec::new();

    while let Some(ev) = raw.recv().await {
        match ev {
            ChannelEvent::Data(chunk) => {
                if head.is_none() {
                    head = Some(serde_json::from_slice::<PackageHttpHead>(&chunk)?);
                } else {
                    body.extend_from_slice(&chunk);
                }
            }
            ChannelEvent::Done(_) => {}
            ChannelEvent::Close {
                problem, message, ..
            } => {
                if let Some(p) = problem
                    && head.is_none()
                {
                    return Err(CockpitError::ChannelClosed {
                        channel: raw.id().to_owned(),
                        problem: p,
                        message: message.unwrap_or_default(),
                    });
                }
                let h = head.ok_or_else(|| {
                    CockpitError::Protocol("packages channel closed without HTTP header".into())
                })?;
                return Ok(PackageHttpResponse {
                    status: h.status,
                    reason: h.reason,
                    headers: h.headers,
                    body: Bytes::from(body),
                });
            }
            ChannelEvent::Ready(_) | ChannelEvent::Ack { .. } | ChannelEvent::Ping(_) => {}
        }
    }

    Err(CockpitError::TransportClosed)
}
