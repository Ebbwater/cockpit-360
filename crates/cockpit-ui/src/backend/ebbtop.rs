//! EbbTop agent session helpers for the Cockpit backend.
//!
//! Thin wrappers around `ebbtop-core`'s client loop: spawning the
//! never-returning poll session (with its kill-job channel), a one-shot
//! probe, and plain-`ws://` URL validation / config construction.
//!
//! The monitoring transport is plain `ws://` (the `ebbtop-core` build has
//! no TLS backend, so `wss://` cannot connect anyway). The agent token
//! travels in the `Authorization: Bearer` handshake header (the agent also
//! accepts `?token=` as a one-release fallback), so a `ws://` session must
//! only be pointed at a trusted private network or VPN.

use std::time::Duration;

pub use ebbtop_core::client::{ClientConfig, Event, NO_DETAIL_PID, ProbeOk, Scope};

/// Handle to a spawned EbbTop session task.
///
/// Dropping `kill_tx` only ends kill submission (the session keeps
/// polling); dropping the whole handle does *not* stop the task, because
/// the session loop never returns on its own. Call `task.abort()` to stop
/// the session.
pub struct EbbtopSessionHandle {
    /// Config the session was spawned with. Shares its `Arc` state
    /// (detail pid, read-only / labels flags) with the running session,
    /// so e.g. storing into `config.detail_pid` selects a pid for detail
    /// polling.
    pub config: ClientConfig,
    /// Send kill jobs here; they are forwarded on the session connection
    /// between ticks and answered with [`Event::KillResult`].
    pub kill_tx: tokio::sync::mpsc::UnboundedSender<ebbtop_core::wire::KillJob>,
    /// The session task. `run_with_kill` never returns, so abort this
    /// task to end the session.
    pub task: tokio::task::JoinHandle<()>,
}

/// Spawn an EbbTop session on the current Tokio runtime.
///
/// Creates an unbounded kill channel, spawns
/// `ebbtop_core::client::run_with_kill` with the receiver, and returns a
/// handle holding the config, the kill sender, and the task. The cloned
/// config handed to the task shares `Arc` state with `handle.config`.
/// Abort `handle.task` to stop the session.
pub fn spawn_ebbtop_session<F>(cfg: ClientConfig, emit: F) -> EbbtopSessionHandle
where
    F: FnMut(ebbtop_core::client::Event) + Send + 'static,
{
    let (kill_tx, kill_rx) = tokio::sync::mpsc::unbounded_channel();
    // `run_with_kill` diverges (`-> !`), so wrap it in an async block whose
    // empty match on the diverging future gives the task a `()` output.
    let session_cfg = cfg.clone();
    let task: tokio::task::JoinHandle<()> = tokio::spawn(async move {
        match ebbtop_core::client::run_with_kill(session_cfg, Some(kill_rx), emit).await {}
    });
    EbbtopSessionHandle {
        config: cfg,
        kill_tx,
        task,
    }
}

/// One-shot connection check against an EbbTop agent: connect, fetch one
/// metrics snapshot, close, with a 4 s deadline. Errors never contain
/// the token. A `wss://` base is rejected up front (see
/// [`validate_ws_only_url`]) before any connection is attempted.
pub async fn probe_ebbtop(
    base: &str,
    token: Option<&str>,
) -> Result<ebbtop_core::client::ProbeOk, String> {
    validate_ws_only_url(base)?;
    ebbtop_core::client::probe_once(base, token, Duration::from_secs(4)).await
}

/// Reject any URL that is not plain `ws://`.
///
/// Accepts an explicit `ws://` URL (scheme matched case-insensitively)
/// and a bare host[:port][/path], which `ebbtop-core` normalizes to
/// `ws://host:45976/ws`. Rejects `wss://` — this build has no TLS
/// backend for the monitoring socket — and any other explicit scheme.
pub fn validate_ws_only_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(
            "URL is empty: enter a plain ws://host:45976/ws address for the EbbTop agent"
                .to_string(),
        );
    }
    if let Some((scheme, _rest)) = trimmed.split_once("://") {
        if scheme.eq_ignore_ascii_case("wss") {
            return Err(format!(
                "wss:// is not supported for the EbbTop monitoring socket: use plain ws:// \
                 instead (e.g. ws://host:45976/ws). Token-safety note: the token is sent as a \
                 Authorization header over plain ws:// with no TLS, so only use it on a \
                 trusted private network or VPN; got {trimmed:?} -- replace wss:// with ws://"
            ));
        }
        if !scheme.eq_ignore_ascii_case("ws") {
            return Err(format!(
                "unsupported URL scheme {scheme:?}: use plain ws://host:45976/ws for the \
                 EbbTop agent. Token-safety note: the token travels unencrypted over \
                 plain ws://, so only connect on a trusted private network or VPN"
            ));
        }
    }
    // No "://": a bare host[:port][/path], normalized to ws:// downstream.
    Ok(())
}

/// Build a [`ClientConfig`] for `url` with the given token and scope.
///
/// Returns `Err` (via [`validate_ws_only_url`]) for `wss://` and other
/// non-`ws://` schemes instead of silently falling back to a default
/// agent address, so a misconfigured profile fails loudly.
pub fn build_client_config(
    url: String,
    token: Option<String>,
    scope: Scope,
) -> Result<ClientConfig, String> {
    validate_ws_only_url(&url)?;
    let mut config = ClientConfig::new(url, token);
    config.scope = scope;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::time::{Duration, Instant};

    use futures_util::{SinkExt, StreamExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;

    #[test]
    fn ebbtop_validate_ws_only_url_accepts_ws_and_rejects_wss() {
        assert!(validate_ws_only_url("ws://127.0.0.1:45976/ws").is_ok());
        assert!(validate_ws_only_url("ws://agent-host/ws").is_ok());
        assert!(validate_ws_only_url("WS://agent-host/ws").is_ok());
        // Bare host:port is normalized to ws:// by ebbtop-core downstream.
        assert!(validate_ws_only_url("127.0.0.1:45976/ws").is_ok());

        let err =
            validate_ws_only_url("wss://127.0.0.1:45976/ws").expect_err("wss:// must be rejected");
        assert!(err.contains("plain ws://"), "message must say: {err}");
        assert!(
            err.to_ascii_lowercase().contains("token"),
            "message must carry the token-safety note: {err}"
        );
        // Scheme matching is case-insensitive, like URL parsing.
        assert!(validate_ws_only_url("WSS://127.0.0.1:45976/ws").is_err());
        assert!(validate_ws_only_url("Wss://127.0.0.1:45976/ws").is_err());
        // Other schemes are not ws-only either.
        assert!(validate_ws_only_url("http://127.0.0.1:45976/ws").is_err());
        assert!(validate_ws_only_url("https://127.0.0.1:45976/ws").is_err());
    }

    #[test]
    fn ebbtop_build_client_config_rejects_wss_and_sets_scope() {
        let err = build_client_config(
            "wss://127.0.0.1:45976/ws".to_string(),
            Some("secret".to_string()),
            Scope::Full,
        )
        .expect_err("build_client_config must reject wss://");
        assert!(err.contains("plain ws://"), "message must say: {err}");

        let cfg = build_client_config(
            "ws://agent-host:45976/ws".to_string(),
            Some("secret".to_string()),
            Scope::ReadOnly,
        )
        .expect("ws:// must be accepted");
        assert_eq!(cfg.url, "ws://agent-host:45976/ws");
        assert_eq!(cfg.token.as_deref(), Some("secret"));
        assert_eq!(cfg.scope, Scope::ReadOnly);
        assert!(cfg.read_only());
    }

    /// Protobuf (prost wire format) encoding of an empty `Processes`
    /// message with `sampled_at_ms = 1700000000000`: field 1
    /// (`process_count`, 0) and field 2 (`rows`, empty) are proto3
    /// defaults and omitted; field 3 is a varint with tag `0x18`.
    /// Hand-encoded here because this crate has no direct `prost`
    /// dependency; the bytes are exactly what prost would emit.
    fn encode_empty_processes() -> Vec<u8> {
        fn varint(mut v: u64, out: &mut Vec<u8>) {
            loop {
                if v < 0x80 {
                    out.push(v as u8);
                    break;
                }
                out.push(((v & 0x7f) as u8) | 0x80);
                v >>= 7;
            }
        }
        let mut buf = vec![0x18]; // field 3, wire type 0 (varint)
        varint(1_700_000_000_000, &mut buf);
        buf
    }

    /// Minimal fake EbbTop agent on loopback, answering on the same
    /// shapes as the real agent / ebbtop-core's own fake agent:
    /// `get_metrics` -> JSON metrics text, `get_processes` -> binary
    /// protobuf `Processes`, plus `get_disks` / `get_container_labels`
    /// so a session tick can complete without dropping the connection.
    /// The metrics frame reports agent_version 0.4.0 so the client
    /// never asks for container labels.
    async fn spawn_fake_agent() -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                        return;
                    };
                    while let Some(Ok(msg)) = ws.next().await {
                        let Some(req) = msg.to_text().ok().map(str::to_string) else {
                            continue;
                        };
                        let reply = match req.as_str() {
                            "get_metrics" => Some(Message::text(
                                r#"{"sampled_at_ms":1700000000000,"cpu_total":1.0,"cpu_per_core":[1.0],"mem_total":8,"mem_used":4,"swap_total":0,"swap_used":0,"hostname":"h","agent_version":"0.4.0"}"#,
                            )),
                            "get_processes" => Some(Message::binary(encode_empty_processes())),
                            "get_disks" => Some(Message::text("[]")),
                            "get_container_labels" => {
                                Some(Message::text(r#"{"labels":{},"cached_at":1,"source":""}"#))
                            }
                            _ => None,
                        };
                        if let Some(reply) = reply {
                            let _ = ws.send(reply).await;
                        }
                    }
                });
            }
        });
        (addr, task)
    }

    #[tokio::test]
    async fn ebbtop_session_receives_metrics_and_processes_from_fake_agent() {
        let (addr, agent_task) = spawn_fake_agent().await;

        // std/tokio channel bridge: the session's emit closure forwards
        // every Event into an unbounded tokio channel for the test.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
        let mut cfg = build_client_config(
            format!("ws://{addr}/ws"),
            Some("test-token".to_string()),
            Scope::Full,
        )
        .expect("loopback ws:// config");
        cfg.tick = Duration::from_millis(50);

        let handle = spawn_ebbtop_session(cfg, move |ev| {
            let _ = tx.send(ev);
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut saw_metrics = false;
        let mut saw_processes = false;
        while Instant::now() < deadline && !(saw_metrics && saw_processes) {
            match tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
                Ok(Some(Event::Metrics { .. })) => saw_metrics = true,
                Ok(Some(Event::Processes { .. })) => saw_processes = true,
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => {} // poll again until the deadline
            }
        }

        handle.task.abort();
        agent_task.abort();

        assert!(saw_metrics, "no Metrics event within 3s");
        assert!(saw_processes, "no Processes event within 3s");
    }
}
