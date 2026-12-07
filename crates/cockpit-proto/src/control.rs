use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Client configuration used during the Cockpit `init` handshake.
#[derive(Debug, Clone)]
pub struct InitOptions {
    /// Target host name reported to the bridge (typically `"localhost"` or the remote hostname).
    pub host: String,
    /// Optional superuser initialization parameter (`Some(json!({"id": "any"}))` or `None`).
    pub superuser: Option<Value>,
    /// Optional capability list or extra `init` fields.
    pub extra: Map<String, Value>,
}

impl Default for InitOptions {
    fn default() -> Self {
        Self {
            host: "localhost".to_owned(),
            superuser: None,
            extra: Map::new(),
        }
    }
}

/// Information reported by the server (`cockpit-bridge` or `cockpit-ws`) in its `init` message.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ServerInfo {
    /// Protocol version (must be `1`).
    pub version: u32,
    /// Host string returned by the bridge/ws, if provided.
    #[serde(default)]
    pub host: Option<String>,
    /// Seed prefix for generating unique channel IDs across relays.
    #[serde(default, rename = "channel-seed")]
    pub channel_seed: Option<String>,
    /// Key-value fields parsed from `/etc/os-release`.
    #[serde(default, rename = "os-release")]
    pub os_release: BTreeMap<String, String>,
    /// Installed Cockpit packages reported by `cockpit-bridge`.
    #[serde(default)]
    pub packages: BTreeMap<String, Value>,
    /// Advertised bridge or `cockpit-ws` capabilities.
    ///
    /// Note: `cockpit-bridge` emits a JSON object (e.g. `{"explicit-superuser": true}`),
    /// whereas `cockpit-ws` emits a JSON array (e.g. `["multi", "credentials", "binary"]`).
    #[serde(default)]
    pub capabilities: Value,
    /// Problem code if the bridge refused session initialization (e.g. `"no-session"`).
    #[serde(default)]
    pub problem: Option<String>,
    /// Optional human-readable error message.
    #[serde(default)]
    pub message: Option<String>,
    /// Unmodeled extra attributes.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ServerInfo {
    /// Checks whether a capability is advertised in either `cockpit-bridge` object format
    /// or `cockpit-ws` array format.
    pub fn has_capability(&self, name: &str) -> bool {
        match &self.capabilities {
            Value::Object(map) => map.get(name).and_then(Value::as_bool).unwrap_or(false),
            Value::Array(arr) => arr.iter().any(|v| v.as_str() == Some(name)),
            _ => false,
        }
    }
}

/// An incoming `authorize` challenge from the bridge or `cockpit-ws`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizeChallenge {
    /// Opaque correlation cookie that must be echoed in the `authorize` response.
    pub cookie: String,
    /// Challenge string (e.g., `"plain1:<hex-user>"` or `"*"`).
    pub challenge: String,
    /// Optional user-facing prompt text.
    pub prompt: Option<String>,
    /// Optional explanatory message.
    pub message: Option<String>,
    /// Whether user input should be echoed on screen.
    pub echo: bool,
    /// Additional raw fields.
    pub extra: Map<String, Value>,
}

/// Interactive privilege elevation prompt emitted by `cockpit.Superuser.Prompt` D-Bus signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuperuserPrompt {
    pub message: String,
    pub prompt: String,
    pub default_value: String,
    pub echo: bool,
    pub error: String,
}

/// Typed representation of Cockpit JSON control messages (`channel == ""` on wire).
#[derive(Debug, Clone, PartialEq)]
pub enum ControlMessage {
    Init(ServerInfo),
    Open {
        channel: String,
        payload: String,
        options: Map<String, Value>,
    },
    Ready {
        channel: String,
        extra: Map<String, Value>,
    },
    Done {
        channel: String,
        extra: Map<String, Value>,
    },
    Ack {
        channel: String,
        bytes: Option<u64>,
        extra: Map<String, Value>,
    },
    Options {
        channel: String,
        options: Map<String, Value>,
    },
    Close {
        channel: Option<String>,
        problem: Option<String>,
        message: Option<String>,
        extra: Map<String, Value>,
    },
    Ping {
        channel: Option<String>,
        extra: Map<String, Value>,
    },
    Pong {
        channel: Option<String>,
        extra: Map<String, Value>,
    },
    Authorize {
        cookie: String,
        challenge: Option<String>,
        response: Option<String>,
        extra: Map<String, Value>,
    },
    Kill {
        host: Option<String>,
        group: Option<String>,
        extra: Map<String, Value>,
    },
    SuperuserInitDone,
    Hint(Map<String, Value>),
    Unknown {
        command: String,
        raw: Map<String, Value>,
    },
}

impl ControlMessage {
    /// Parses a JSON control payload into a [`ControlMessage`].
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let mut obj: Map<String, Value> = serde_json::from_slice(bytes)?;
        let command = obj
            .remove("command")
            .and_then(|v| match v {
                Value::String(s) => Some(s),
                _ => None,
            })
            .unwrap_or_default();

        match command.as_str() {
            "init" => {
                let info: ServerInfo = serde_json::from_value(Value::Object(obj))?;
                Ok(Self::Init(info))
            }
            "open" => {
                let channel = take_string(&mut obj, "channel").unwrap_or_default();
                let payload = take_string(&mut obj, "payload").unwrap_or_default();
                Ok(Self::Open {
                    channel,
                    payload,
                    options: obj,
                })
            }
            "ready" => {
                let channel = take_string(&mut obj, "channel").unwrap_or_default();
                Ok(Self::Ready {
                    channel,
                    extra: obj,
                })
            }
            "done" => {
                let channel = take_string(&mut obj, "channel").unwrap_or_default();
                Ok(Self::Done {
                    channel,
                    extra: obj,
                })
            }
            "ack" => {
                let channel = take_string(&mut obj, "channel").unwrap_or_default();
                let bytes = obj.remove("bytes").and_then(|v| v.as_u64());
                Ok(Self::Ack {
                    channel,
                    bytes,
                    extra: obj,
                })
            }
            "options" => {
                let channel = take_string(&mut obj, "channel").unwrap_or_default();
                Ok(Self::Options {
                    channel,
                    options: obj,
                })
            }
            "close" => {
                let channel = take_string(&mut obj, "channel");
                let problem = take_string(&mut obj, "problem");
                let message = take_string(&mut obj, "message");
                Ok(Self::Close {
                    channel,
                    problem,
                    message,
                    extra: obj,
                })
            }
            "ping" => {
                let channel = take_string(&mut obj, "channel");
                Ok(Self::Ping {
                    channel,
                    extra: obj,
                })
            }
            "pong" => {
                let channel = take_string(&mut obj, "channel");
                Ok(Self::Pong {
                    channel,
                    extra: obj,
                })
            }
            "authorize" => {
                let cookie = take_string(&mut obj, "cookie").unwrap_or_default();
                let challenge = take_string(&mut obj, "challenge");
                let response = take_string(&mut obj, "response");
                Ok(Self::Authorize {
                    cookie,
                    challenge,
                    response,
                    extra: obj,
                })
            }
            "kill" => {
                let host = take_string(&mut obj, "host");
                let group = take_string(&mut obj, "group");
                Ok(Self::Kill {
                    host,
                    group,
                    extra: obj,
                })
            }
            "superuser-init-done" => Ok(Self::SuperuserInitDone),
            "hint" => Ok(Self::Hint(obj)),
            _ => Ok(Self::Unknown { command, raw: obj }),
        }
    }

    /// Serializes a [`ControlMessage`] into compact JSON bytes.
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut obj = Map::new();
        match self {
            Self::Init(info) => {
                let Value::Object(map) = serde_json::to_value(info)? else {
                    unreachable!("ServerInfo serializes to JSON object");
                };
                obj = map;
                obj.insert("command".into(), Value::String("init".into()));
            }
            Self::Open {
                channel,
                payload,
                options,
            } => {
                obj = options.clone();
                obj.insert("command".into(), Value::String("open".into()));
                obj.insert("channel".into(), Value::String(channel.clone()));
                obj.insert("payload".into(), Value::String(payload.clone()));
            }
            Self::Ready { channel, extra } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("ready".into()));
                obj.insert("channel".into(), Value::String(channel.clone()));
            }
            Self::Done { channel, extra } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("done".into()));
                obj.insert("channel".into(), Value::String(channel.clone()));
            }
            Self::Ack {
                channel,
                bytes,
                extra,
            } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("ack".into()));
                obj.insert("channel".into(), Value::String(channel.clone()));
                if let Some(b) = bytes {
                    obj.insert("bytes".into(), Value::Number((*b).into()));
                }
            }
            Self::Options { channel, options } => {
                obj = options.clone();
                obj.insert("command".into(), Value::String("options".into()));
                obj.insert("channel".into(), Value::String(channel.clone()));
            }
            Self::Close {
                channel,
                problem,
                message,
                extra,
            } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("close".into()));
                if let Some(c) = channel {
                    obj.insert("channel".into(), Value::String(c.clone()));
                }
                if let Some(p) = problem {
                    obj.insert("problem".into(), Value::String(p.clone()));
                }
                if let Some(m) = message {
                    obj.insert("message".into(), Value::String(m.clone()));
                }
            }
            Self::Ping { channel, extra } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("ping".into()));
                if let Some(c) = channel {
                    obj.insert("channel".into(), Value::String(c.clone()));
                }
            }
            Self::Pong { channel, extra } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("pong".into()));
                if let Some(c) = channel {
                    obj.insert("channel".into(), Value::String(c.clone()));
                }
            }
            Self::Authorize {
                cookie,
                challenge,
                response,
                extra,
            } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("authorize".into()));
                obj.insert("cookie".into(), Value::String(cookie.clone()));
                if let Some(ch) = challenge {
                    obj.insert("challenge".into(), Value::String(ch.clone()));
                }
                if let Some(resp) = response {
                    obj.insert("response".into(), Value::String(resp.clone()));
                }
            }
            Self::Kill { host, group, extra } => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("kill".into()));
                if let Some(h) = host {
                    obj.insert("host".into(), Value::String(h.clone()));
                }
                if let Some(g) = group {
                    obj.insert("group".into(), Value::String(g.clone()));
                }
            }
            Self::SuperuserInitDone => {
                obj.insert(
                    "command".into(),
                    Value::String("superuser-init-done".into()),
                );
            }
            Self::Hint(extra) => {
                obj = extra.clone();
                obj.insert("command".into(), Value::String("hint".into()));
            }
            Self::Unknown { command, raw } => {
                obj = raw.clone();
                obj.insert("command".into(), Value::String(command.clone()));
            }
        }
        serde_json::to_vec(&obj)
    }
}

fn take_string(map: &mut Map<String, Value>, key: &str) -> Option<String> {
    match map.remove(key) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_init_and_roundtrips_control_messages() {
        let raw = br#"{
            "capabilities": {"explicit-superuser": true},
            "command": "init",
            "os-release": {"ID": "ubuntu", "PRETTY_NAME": "Ubuntu 26.04.1 LTS"},
            "version": 1,
            "packages": {"system": null}
        }"#;
        let msg = ControlMessage::from_json_bytes(raw).unwrap();
        let ControlMessage::Init(info) = msg else {
            panic!("expected Init");
        };
        assert_eq!(info.version, 1);
        assert_eq!(
            info.os_release.get("ID").map(String::as_str),
            Some("ubuntu")
        );
        assert!(info.packages.contains_key("system"));

        let open = ControlMessage::Open {
            channel: "c1".into(),
            payload: "dbus-json3".into(),
            options: Map::from_iter([("bus".into(), Value::String("system".into()))]),
        };
        let bytes = open.to_json_bytes().unwrap();
        let reparsed = ControlMessage::from_json_bytes(&bytes).unwrap();
        assert_eq!(reparsed, open);

        let ack = ControlMessage::Ack {
            channel: "c1".into(),
            bytes: Some(16384),
            extra: Map::new(),
        };
        let ack_bytes = ack.to_json_bytes().unwrap();
        let reparsed_ack = ControlMessage::from_json_bytes(&ack_bytes).unwrap();
        assert_eq!(reparsed_ack, ack);

        let opts = ControlMessage::Options {
            channel: "c1".into(),
            options: Map::from_iter([(
                "window".into(),
                serde_json::json!({"rows": 40, "cols": 120}),
            )]),
        };
        let opts_bytes = opts.to_json_bytes().unwrap();
        assert_eq!(ControlMessage::from_json_bytes(&opts_bytes).unwrap(), opts);

        // Verify cockpit-ws array-formatted capabilities parse cleanly alongside bridge objects.
        let ws_init = br#"{
            "command": "init",
            "version": 1,
            "channel-seed": "1:",
            "host": "localhost",
            "capabilities": ["multi", "credentials", "binary", "websocket-channel-close-fix"],
            "system": {"version": "360"}
        }"#;
        let ControlMessage::Init(ws_info) = ControlMessage::from_json_bytes(ws_init).unwrap()
        else {
            panic!("expected ws Init");
        };
        assert!(ws_info.has_capability("multi"));
        assert!(!ws_info.has_capability("nonexistent"));
        assert!(info.has_capability("explicit-superuser"));
    }
}
