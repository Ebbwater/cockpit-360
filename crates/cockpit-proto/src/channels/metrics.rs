use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::CockpitError;
use crate::mux::{ChannelEvent, CockpitClient, RawChannel};

/// Metric subscription descriptor passed to Cockpit's `metrics1` internal channel.
#[derive(Debug, Clone, Serialize)]
pub struct MetricSpec {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derive: Option<String>,
}

impl MetricSpec {
    pub fn instant(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            units: None,
            derive: None,
        }
    }

    pub fn rate(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            units: None,
            derive: Some("rate".into()),
        }
    }
}

/// Metadata description of an individual metric in a [`MetricsMeta`] frame.
#[derive(Debug, Clone, Deserialize)]
pub struct MetricMetaEntry {
    pub name: String,
    #[serde(default)]
    pub units: String,
    #[serde(default)]
    pub semantics: String,
    #[serde(default)]
    pub derive: Option<String>,
    #[serde(default)]
    pub instances: Vec<String>,
}

/// Metadata header emitted by Cockpit's `metrics1` channel initially and whenever instance keys change.
#[derive(Debug, Clone, Deserialize)]
pub struct MetricsMeta {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub interval: u64,
    #[serde(default)]
    pub timestamp: f64,
    #[serde(default)]
    pub metrics: Vec<MetricMetaEntry>,
}

/// Events yielded by [`MetricsChannel`].
#[derive(Debug, Clone)]
pub enum MetricsEvent {
    Meta(MetricsMeta),
    Samples(Vec<Vec<Value>>),
    Closed {
        problem: Option<String>,
        message: Option<String>,
    },
}

/// Persistent `metrics1` stream connected to `cockpit-bridge`'s internal samplers.
pub struct MetricsChannel {
    raw: RawChannel,
}

impl MetricsChannel {
    /// Opens a `metrics1` (`source: "internal"`) stream sampling at `interval_ms`.
    pub async fn open(
        client: &CockpitClient,
        interval_ms: u64,
        metrics: Vec<MetricSpec>,
    ) -> Result<Self, CockpitError> {
        let mut opts = Map::new();
        opts.insert("source".into(), Value::String("internal".into()));
        opts.insert("interval".into(), json!(interval_ms));
        opts.insert("metrics".into(), serde_json::to_value(metrics)?);

        let (raw, _) = client.open_raw_channel("metrics1", opts).await?;
        Ok(Self { raw })
    }

    /// Receives the next `Meta`, `Samples`, or `Closed` event from `metrics1`.
    pub async fn recv(&mut self) -> Option<MetricsEvent> {
        loop {
            match self.raw.recv().await? {
                ChannelEvent::Data(bytes) => {
                    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
                        continue;
                    };
                    if let Some(arr) = val.as_array() {
                        let rows: Vec<Vec<Value>> = arr
                            .iter()
                            .filter_map(|r| r.as_array().cloned())
                            .collect();
                        if !rows.is_empty() {
                            return Some(MetricsEvent::Samples(rows));
                        }
                    } else if val.is_object()
                        && val.get("metrics").is_some()
                        && let Ok(meta) = serde_json::from_value::<MetricsMeta>(val)
                    {
                        return Some(MetricsEvent::Meta(meta));
                    }
                }
                ChannelEvent::Close {
                    problem, message, ..
                } => {
                    return Some(MetricsEvent::Closed { problem, message });
                }
                ChannelEvent::Ready(_)
                | ChannelEvent::Done(_)
                | ChannelEvent::Ack { .. }
                | ChannelEvent::Ping(_) => {}
            }
        }
    }

    /// Closes the metrics channel cleanly.
    pub async fn close(&mut self) -> Result<(), CockpitError> {
        self.raw.close().await
    }
}
