use clap::Parser;
use url::Url;

use crate::model::ViewTab;
use crate::profiles::{ConnectionProfile, TransportKind};

/// Cockpit 360 - cross-platform native desktop client for Linux Cockpit.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "cockpit-360",
    version,
    about = "Cockpit 360 - native cross-platform desktop client for Linux Cockpit (SSH & WebSocket)"
)]
pub struct CliArgs {
    /// Optional target URI or SSH host to connect on startup
    /// (e.g. `ssh://user@host?unit=nginx.service`, `wss://host:9090`, `local://`).
    pub target: Option<String>,

    /// Initial view tab to open after connecting.
    #[arg(long, value_enum)]
    pub view: Option<ViewTab>,

    /// Preselect a systemd unit (and open systemd/logs view if --view is unset).
    #[arg(long)]
    pub unit: Option<String>,

    /// Accept self-signed/untrusted TLS certificates on wss:// connections.
    #[arg(long)]
    pub accept_invalid_certs: bool,

    /// Username override for WebSocket Basic authentication.
    #[arg(long)]
    pub username: Option<String>,

    /// Name of an environment variable containing the WebSocket password.
    #[arg(long)]
    pub password_env: Option<String>,

    /// Launch a standalone sandboxed plugin WebView window for the given HTTP(S) URL.
    #[arg(long)]
    pub webview_url: Option<String>,

    /// Window title used alongside `--webview-url`.
    #[arg(long)]
    pub webview_title: Option<String>,
}

/// Parsed startup launch directive produced from CLI flags and/or URI schemes.
#[derive(Debug, Clone)]
pub struct LaunchTarget {
    pub profile: ConnectionProfile,
    pub password: Option<String>,
    pub initial_view: Option<ViewTab>,
    pub initial_unit: Option<String>,
}

impl CliArgs {
    /// Parses CLI flags and target URI into an optional [`LaunchTarget`].
    pub fn into_launch_target(&self) -> Result<Option<LaunchTarget>, String> {
        let env_password = self
            .password_env
            .as_deref()
            .and_then(|var| std::env::var(var).ok());

        let Some(raw_target) = self.target.as_deref() else {
            return Ok(None);
        };

        let mut target = parse_target_uri(raw_target)?;
        if self.accept_invalid_certs {
            target.profile.accept_invalid_certs = true;
        }
        if let Some(user) = &self.username {
            target.profile.ws_username = user.clone();
        }
        if env_password.is_some() {
            target.password = env_password;
        }
        if let Some(view) = self.view {
            target.initial_view = Some(view);
        }
        if let Some(unit) = &self.unit {
            target.initial_unit = Some(unit.clone());
            if target.initial_view.is_none() {
                target.initial_view = Some(ViewTab::Systemd);
            }
        }
        Ok(Some(target))
    }
}

/// Parses a `ssh://`, `ws://`, `wss://`, `local://`, or bare SSH target string.
pub fn parse_target_uri(input: &str) -> Result<LaunchTarget, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("target URI cannot be empty".into());
    }

    if !trimmed.contains("://") {
        let profile = ConnectionProfile::new_ssh(trimmed, trimmed, None);
        return Ok(LaunchTarget {
            profile,
            password: None,
            initial_view: None,
            initial_unit: None,
        });
    }

    let url = Url::parse(trimmed).map_err(|e| format!("invalid target URI `{trimmed}`: {e}"))?;

    let mut initial_unit: Option<String> = None;
    let mut initial_view: Option<ViewTab> = None;
    let mut accept_invalid_certs = false;

    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "unit" if !v.is_empty() => initial_unit = Some(v.into_owned()),
            "view" => initial_view = ViewTab::from_str_name(&v),
            "accept_invalid_certs" | "insecure" => {
                accept_invalid_certs = matches!(v.as_ref(), "1" | "true" | "yes");
            }
            _ => {}
        }
    }

    if initial_unit.is_some() && initial_view.is_none() {
        initial_view = Some(ViewTab::Systemd);
    }

    match url.scheme() {
        "local" => {
            let mut profile = ConnectionProfile::new_local("local");
            profile.transport = TransportKind::Local;
            Ok(LaunchTarget {
                profile,
                password: None,
                initial_view,
                initial_unit,
            })
        }
        "ssh" => {
            let host = url
                .host_str()
                .ok_or_else(|| format!("missing host in `{trimmed}`"))?;
            let target = if !url.username().is_empty() {
                format!("{}@{host}", url.username())
            } else {
                host.to_owned()
            };
            let profile = ConnectionProfile::new_ssh(host, &target, url.port());
            Ok(LaunchTarget {
                profile,
                password: None,
                initial_view,
                initial_unit,
            })
        }
        "ws" | "wss" | "http" | "https" => {
            let mut clean = url.clone();
            clean.set_query(None);
            let _ = clean.set_username("");
            let _ = clean.set_password(None);
            let ws_scheme = match url.scheme() {
                "http" => "ws",
                "https" => "wss",
                other => other,
            };
            let _ = clean.set_scheme(ws_scheme);

            let host = url.host_str().unwrap_or("cockpit-ws");
            let ws_url = clean.as_str().trim_end_matches('/').to_owned();
            let mut profile =
                ConnectionProfile::new_ws(host, ws_url, url.username(), accept_invalid_certs);
            profile.accept_invalid_certs = accept_invalid_certs;
            let password = url.password().map(str::to_owned);
            Ok(LaunchTarget {
                profile,
                password,
                initial_view,
                initial_unit,
            })
        }
        other => Err(format!("unsupported URI scheme `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssh_uri_with_unit_and_port() {
        let parsed = parse_target_uri("ssh://alice@192.0.2.10:2222?unit=nginx.service").unwrap();
        assert_eq!(parsed.profile.transport, TransportKind::Ssh);
        assert_eq!(parsed.profile.ssh_target, "alice@192.0.2.10");
        assert_eq!(parsed.profile.ssh_port, Some(2222));
        assert_eq!(parsed.initial_unit.as_deref(), Some("nginx.service"));
        assert_eq!(parsed.initial_view, Some(ViewTab::Systemd));
    }

    #[test]
    fn parses_wss_uri_with_insecure_flag_and_view() {
        let parsed = parse_target_uri(
            "wss://admin@cockpit.example:9090?accept_invalid_certs=true&view=logs",
        )
        .unwrap();
        assert_eq!(parsed.profile.transport, TransportKind::WebSocket);
        assert_eq!(parsed.profile.ws_url, "wss://cockpit.example:9090");
        assert_eq!(parsed.profile.ws_username, "admin");
        assert!(parsed.profile.accept_invalid_certs);
        assert_eq!(parsed.initial_view, Some(ViewTab::Logs));
    }

    #[test]
    fn parses_local_and_bare_ssh_targets() {
        let local = parse_target_uri("local://?view=terminal").unwrap();
        assert_eq!(local.profile.transport, TransportKind::Local);
        assert_eq!(local.initial_view, Some(ViewTab::Terminal));

        let bare = parse_target_uri("prod-web-01").unwrap();
        assert_eq!(bare.profile.transport, TransportKind::Ssh);
        assert_eq!(bare.profile.ssh_target, "prod-web-01");
    }
}
