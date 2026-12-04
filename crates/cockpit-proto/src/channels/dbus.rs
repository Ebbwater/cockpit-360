use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, broadcast, oneshot};
use tokio::task::JoinHandle;
use tracing::{trace, warn};

use crate::error::CockpitError;
use crate::mux::{ChannelEvent, CockpitClient};

/// Options for opening a `dbus-json3` channel.
#[derive(Debug, Clone)]
pub struct DbusOpenOptions {
    /// Bus kind: `"system"`, `"session"`, or `"internal"`.
    pub bus: String,
    /// Optional well-known service name (e.g. `"org.freedesktop.systemd1"`).
    pub name: Option<String>,
    /// Optional explicit D-Bus address (used when `bus` is `"none"` or omitted).
    pub address: Option<String>,
    /// Optional superuser mode (`"try"` or `"require"`).
    pub superuser: Option<String>,
    /// Optional target host when tunneling through a bastion bridge.
    pub host: Option<String>,
}

impl DbusOpenOptions {
    /// System bus targeting a well-known D-Bus service name.
    pub fn system(service: impl Into<String>) -> Self {
        Self {
            bus: "system".into(),
            name: Some(service.into()),
            address: None,
            superuser: None,
            host: None,
        }
    }

    /// Cockpit's internal bridge bus (`bus: "internal"`), used for `/superuser`, `/packages`, etc.
    pub fn internal() -> Self {
        Self {
            bus: "internal".into(),
            name: None,
            address: None,
            superuser: None,
            host: None,
        }
    }

    /// User session D-Bus targeting a well-known service name.
    pub fn session(service: impl Into<String>) -> Self {
        Self {
            bus: "session".into(),
            name: Some(service.into()),
            address: None,
            superuser: None,
            host: None,
        }
    }
}

/// A D-Bus signal or watch notification received on a [`DbusChannel`].
#[derive(Debug, Clone)]
pub enum DbusSignal {
    /// D-Bus signal emitted by an `add-match` rule: `[path, interface, member, args]`.
    Signal {
        path: String,
        interface: String,
        member: String,
        args: Vec<Value>,
    },
    /// Initial or incremental property update from a `watch` subscription.
    Notify(Value),
    /// Interface metadata from a `watch` subscription.
    Meta(Value),
    /// Well-known name owner change (`owner: Some(":1.42")` or `None`).
    Owner(Option<String>),
    /// Channel closed by remote peer.
    Closed {
        problem: Option<String>,
        message: Option<String>,
    },
}

type PendingMap = HashMap<String, oneshot::Sender<Result<Vec<Value>, CockpitError>>>;

struct DbusInner {
    channel_id: String,
    raw_tx: tokio::sync::mpsc::Sender<crate::frame::Frame>,
    pending: Mutex<PendingMap>,
    next_id: AtomicU64,
    signals_tx: broadcast::Sender<DbusSignal>,
    unique_name: Option<String>,
    reader_task: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for DbusInner {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.reader_task.try_lock()
            && let Some(handle) = guard.take()
        {
            handle.abort();
        }
    }
}

/// Typed multiplexer over a Cockpit `dbus-json3` channel.
#[derive(Clone)]
pub struct DbusChannel {
    inner: Arc<DbusInner>,
}

impl DbusChannel {
    /// Opens a `dbus-json3` channel and starts dispatching replies and signals.
    pub async fn open(client: &CockpitClient, opts: DbusOpenOptions) -> Result<Self, CockpitError> {
        let mut map = Map::new();
        map.insert("bus".into(), Value::String(opts.bus));
        if let Some(name) = opts.name {
            map.insert("name".into(), Value::String(name));
        }
        if let Some(addr) = opts.address {
            map.insert("address".into(), Value::String(addr));
        }
        if let Some(su) = opts.superuser {
            map.insert("superuser".into(), Value::String(su));
        }
        if let Some(host) = opts.host {
            map.insert("host".into(), Value::String(host));
        }

        let (mut raw, ready_info) = client.open_raw_channel("dbus-json3", map).await?;
        let unique_name = ready_info
            .get("unique-name")
            .and_then(Value::as_str)
            .map(str::to_owned);

        let channel_id = raw.id().to_owned();
        let (signals_tx, _) = broadcast::channel(128);

        let inner = Arc::new(DbusInner {
            channel_id: channel_id.clone(),
            raw_tx: {
                // Re-use raw channel's underlying frame sender via a helper? No, expose send via raw.
                // Wait: RawChannel can split or we can move RawChannel into the reader task and
                // keep an mpsc/clone of raw.tx. Let's grab raw.close/send via an outbound task or
                // expose tx clone.
                raw.tx_clone()
            },
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            signals_tx,
            unique_name,
            reader_task: Mutex::new(None),
        });

        let loop_inner = Arc::clone(&inner);
        let handle = tokio::spawn(async move {
            while let Some(ev) = raw.recv().await {
                match ev {
                    ChannelEvent::Data(bytes) => {
                        let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
                            warn!(channel = %loop_inner.channel_id, "invalid JSON on dbus-json3 channel");
                            continue;
                        };
                        handle_dbus_message(&loop_inner, val).await;
                    }
                    ChannelEvent::Close {
                        problem, message, ..
                    } => {
                        let _ = loop_inner
                            .signals_tx
                            .send(DbusSignal::Closed { problem, message });
                        break;
                    }
                    ChannelEvent::Ready(_)
                    | ChannelEvent::Done(_)
                    | ChannelEvent::Ack { .. }
                    | ChannelEvent::Ping(_) => {}
                }
            }

            let mut pending = loop_inner.pending.lock().await;
            for (_, tx) in pending.drain() {
                let _ = tx.send(Err(CockpitError::ChannelClosed {
                    channel: loop_inner.channel_id.clone(),
                    problem: "disconnected".into(),
                    message: String::new(),
                }));
            }
        });
        *inner.reader_task.lock().await = Some(handle);

        Ok(Self { inner })
    }

    /// Returns the service's D-Bus unique name reported in `ready`, if any.
    pub fn unique_name(&self) -> Option<&str> {
        self.inner.unique_name.as_deref()
    }

    /// Subscribes to D-Bus signals, watch updates, and owner changes on this channel.
    pub fn subscribe(&self) -> broadcast::Receiver<DbusSignal> {
        self.inner.signals_tx.subscribe()
    }

    /// Invokes a D-Bus method and returns the decoded reply body tuple items.
    pub async fn call(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        args: Vec<Value>,
        type_sig: Option<&str>,
    ) -> Result<Vec<Value>, CockpitError> {
        let id = self
            .inner
            .next_id
            .fetch_add(1, Ordering::Relaxed)
            .to_string();
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().await.insert(id.clone(), tx);

        let mut req = json!({
            "call": [path, interface, method, args],
            "id": id,
        });
        if let Some(sig) = type_sig
            && let Some(obj) = req.as_object_mut()
        {
            obj.insert("type".into(), Value::String(sig.to_owned()));
        }

        let payload = serde_json::to_vec(&req)?;
        if self
            .inner
            .raw_tx
            .send(crate::frame::Frame::channel(
                self.inner.channel_id.clone(),
                payload,
            ))
            .await
            .is_err()
        {
            self.inner.pending.lock().await.remove(&id);
            return Err(CockpitError::TransportClosed);
        }

        rx.await.map_err(|_| CockpitError::TransportClosed)?
    }

    /// Calls `org.freedesktop.DBus.Properties.Get` and unwraps the D-Bus variant `{"t": ..., "v": ...}` if present.
    pub async fn get_property(
        &self,
        path: &str,
        interface: &str,
        property: &str,
    ) -> Result<Value, CockpitError> {
        let reply = self
            .call(
                path,
                "org.freedesktop.DBus.Properties",
                "Get",
                vec![json!(interface), json!(property)],
                Some("ss"),
            )
            .await?;
        let first = reply.into_iter().next().unwrap_or(Value::Null);
        Ok(unwrap_variant(first))
    }

    /// Calls `org.freedesktop.DBus.Properties.GetAll` and unwraps top-level variant values.
    pub async fn get_all_properties(
        &self,
        path: &str,
        interface: &str,
    ) -> Result<Map<String, Value>, CockpitError> {
        let reply = self
            .call(
                path,
                "org.freedesktop.DBus.Properties",
                "GetAll",
                vec![json!(interface)],
                Some("s"),
            )
            .await?;
        let Some(Value::Object(map)) = reply.into_iter().next() else {
            return Ok(Map::new());
        };
        Ok(map
            .into_iter()
            .map(|(k, v)| (k, unwrap_variant(v)))
            .collect())
    }

    /// Registers a `dbus-json3` `add-match` rule to receive matching [`DbusSignal::Signal`] events.
    pub async fn add_match(
        &self,
        path: Option<&str>,
        interface: Option<&str>,
        member: Option<&str>,
        path_namespace: Option<&str>,
    ) -> Result<(), CockpitError> {
        let mut rule = Map::new();
        if let Some(p) = path {
            rule.insert("path".into(), Value::String(p.to_owned()));
        }
        if let Some(i) = interface {
            rule.insert("interface".into(), Value::String(i.to_owned()));
        }
        if let Some(m) = member {
            rule.insert("member".into(), Value::String(m.to_owned()));
        }
        if let Some(ns) = path_namespace {
            rule.insert("path_namespace".into(), Value::String(ns.to_owned()));
        }
        let payload = serde_json::to_vec(&json!({ "add-match": rule }))?;
        self.inner
            .raw_tx
            .send(crate::frame::Frame::channel(
                self.inner.channel_id.clone(),
                payload,
            ))
            .await
            .map_err(|_| CockpitError::TransportClosed)
    }

    /// Starts a `watch` on a D-Bus object path or namespace, waiting for the initial snapshot.
    pub async fn watch(
        &self,
        path: Option<&str>,
        path_namespace: Option<&str>,
        interface: Option<&str>,
    ) -> Result<(), CockpitError> {
        let id = self
            .inner
            .next_id
            .fetch_add(1, Ordering::Relaxed)
            .to_string();
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().await.insert(id.clone(), tx);

        let mut watch_obj = Map::new();
        if let Some(p) = path {
            watch_obj.insert("path".into(), Value::String(p.to_owned()));
        }
        if let Some(ns) = path_namespace {
            watch_obj.insert("path_namespace".into(), Value::String(ns.to_owned()));
        }
        if let Some(i) = interface {
            watch_obj.insert("interface".into(), Value::String(i.to_owned()));
        }
        let payload = serde_json::to_vec(&json!({
            "watch": watch_obj,
            "id": id,
        }))?;
        if self
            .inner
            .raw_tx
            .send(crate::frame::Frame::channel(
                self.inner.channel_id.clone(),
                payload,
            ))
            .await
            .is_err()
        {
            self.inner.pending.lock().await.remove(&id);
            return Err(CockpitError::TransportClosed);
        }

        let _ = rx.await.map_err(|_| CockpitError::TransportClosed)??;
        Ok(())
    }

    /// Closes this `dbus-json3` channel.
    pub async fn close(&self) -> Result<(), CockpitError> {
        let ctrl = crate::control::ControlMessage::Close {
            channel: Some(self.inner.channel_id.clone()),
            problem: None,
            message: None,
            extra: Map::new(),
        };
        let bytes = ctrl.to_json_bytes()?;
        self.inner
            .raw_tx
            .send(crate::frame::Frame::control(bytes))
            .await
            .map_err(|_| CockpitError::TransportClosed)
    }
}

/// Unwraps a Cockpit D-Bus variant `{"t": "<sig>", "v": <val>}` into `<val>` if shaped as one.
pub fn unwrap_variant(val: Value) -> Value {
    match val {
        Value::Object(mut map)
            if map.len() == 2 && map.contains_key("t") && map.contains_key("v") =>
        {
            map.remove("v").unwrap_or(Value::Null)
        }
        other => other,
    }
}

async fn handle_dbus_message(inner: &DbusInner, val: Value) {
    let Some(obj) = val.as_object() else {
        return;
    };

    if let Some(id) = obj.get("id").and_then(Value::as_str) {
        let tx = inner.pending.lock().await.remove(id);
        if let Some(tx) = tx {
            if let Some(err) = obj.get("error").and_then(Value::as_array) {
                let name = err
                    .first()
                    .and_then(Value::as_str)
                    .unwrap_or("dbus.error")
                    .to_owned();
                let message = err
                    .get(1)
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let _ = tx.send(Err(CockpitError::Dbus { name, message }));
            } else if let Some(reply) = obj.get("reply").and_then(Value::as_array) {
                // `dbus-json3` encodes reply body as `reply: [[arg0, arg1, ...]]` (or `[]` for watch).
                let args = match reply.first() {
                    Some(Value::Array(inner_args)) => inner_args.clone(),
                    _ => Vec::new(),
                };
                let _ = tx.send(Ok(args));
            } else {
                let _ = tx.send(Ok(Vec::new()));
            }
        }
        return;
    }

    if let Some(sig) = obj.get("signal").and_then(Value::as_array) {
        let path = sig.first().and_then(Value::as_str).unwrap_or("").to_owned();
        let interface = sig.get(1).and_then(Value::as_str).unwrap_or("").to_owned();
        let member = sig.get(2).and_then(Value::as_str).unwrap_or("").to_owned();
        let args = sig
            .get(3)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let _ = inner.signals_tx.send(DbusSignal::Signal {
            path,
            interface,
            member,
            args,
        });
    } else if let Some(notify) = obj.get("notify") {
        let _ = inner.signals_tx.send(DbusSignal::Notify(notify.clone()));
    } else if let Some(meta) = obj.get("meta") {
        let _ = inner.signals_tx.send(DbusSignal::Meta(meta.clone()));
    } else if let Some(owner) = obj.get("owner") {
        let owner = owner.as_str().map(str::to_owned);
        let _ = inner.signals_tx.send(DbusSignal::Owner(owner));
    } else {
        trace!(?obj, "unhandled dbus-json3 message");
    }
}
