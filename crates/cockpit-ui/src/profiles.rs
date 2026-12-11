use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::model::ViewTab;
use crate::theme::{ThemeId, clamp_text_scale, clamp_ui_scale};

fn default_true() -> bool {
    true
}

fn default_overview_tab() -> ViewTab {
    ViewTab::Overview
}

fn default_ebbtop_scope() -> ebbtop_core::client::Scope {
    ebbtop_core::client::Scope::Full
}

const EBBTOP_FALLBACK_HOST: &str = "127.0.0.1";

fn is_valid_ebbtop_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':'))
}

fn ebbtop_host_from_hostport(hostport: &str) -> Option<String> {
    let hostport = hostport.trim();
    if hostport.is_empty() {
        return None;
    }
    if let Some(rest) = hostport.strip_prefix('[') {
        let end = rest.find(']')?;
        let after = &rest[end + 1..];
        if !after.is_empty() && !after.starts_with(':') {
            return None;
        }
        let host = rest[..end].trim();
        return is_valid_ebbtop_host(host).then(|| host.to_owned());
    }
    let host = hostport.split(':').next().unwrap_or("").trim();
    is_valid_ebbtop_host(host).then(|| host.to_owned())
}

fn ebbtop_host_from_ssh_target(target: &str) -> Option<String> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    let after_user = match target.rfind('@') {
        Some(i) => &target[i + 1..],
        None => target,
    };
    let end = after_user
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(after_user.len());
    ebbtop_host_from_hostport(&after_user[..end])
}

fn ebbtop_host_from_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let after_scheme = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    let authority_end = after_scheme
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    let hostport = match authority.rfind('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    ebbtop_host_from_hostport(hostport)
}

/// Supported Cockpit connection backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransportKind {
    Ssh,
    WebSocket,
    Local,
}

impl TransportKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ssh => "SSH",
            Self::WebSocket => "WebSocket",
            Self::Local => "Local Bridge",
        }
    }
}

/// Saved or ad-hoc connection profile. Passwords are stored in the OS credential store, never in `profiles.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub transport: TransportKind,
    pub ssh_target: String,
    pub ssh_port: Option<u16>,
    pub ssh_identity_file: String,
    pub ws_url: String,
    pub ws_username: String,
    pub accept_invalid_certs: bool,
    #[serde(default = "default_true")]
    pub remember_password: bool,
    #[serde(default)]
    pub use_native_ssh: bool,
    #[serde(default)]
    pub ebbtop_enabled: bool,
    #[serde(default)]
    pub ebbtop_url: String,
    #[serde(default = "default_ebbtop_scope")]
    pub ebbtop_scope: ebbtop_core::client::Scope,
}

impl ConnectionProfile {
    pub fn new_ssh(name: impl Into<String>, target: impl Into<String>, port: Option<u16>) -> Self {
        let name = name.into();
        let target = target.into();
        Self {
            id: format!("ssh:{target}"),
            name,
            transport: TransportKind::Ssh,
            ssh_target: target,
            ssh_port: port,
            ssh_identity_file: String::new(),
            ws_url: "wss://localhost:9090".to_owned(),
            ws_username: String::new(),
            accept_invalid_certs: false,
            remember_password: true,
            use_native_ssh: false,
            ebbtop_enabled: false,
            ebbtop_url: String::new(),
            ebbtop_scope: ebbtop_core::client::Scope::Full,
        }
    }

    pub fn new_ws(
        name: impl Into<String>,
        ws_url: impl Into<String>,
        username: impl Into<String>,
        accept_invalid_certs: bool,
    ) -> Self {
        let name = name.into();
        let ws_url = ws_url.into();
        Self {
            id: format!("ws:{ws_url}"),
            name,
            transport: TransportKind::WebSocket,
            ssh_target: String::new(),
            ssh_port: None,
            ssh_identity_file: String::new(),
            ws_url,
            ws_username: username.into(),
            accept_invalid_certs,
            remember_password: true,
            use_native_ssh: false,
            ebbtop_enabled: false,
            ebbtop_url: String::new(),
            ebbtop_scope: ebbtop_core::client::Scope::Full,
        }
    }

    pub fn new_local(name: impl Into<String>) -> Self {
        Self {
            id: "local:cockpit-bridge".to_owned(),
            name: name.into(),
            transport: TransportKind::Local,
            ssh_target: String::new(),
            ssh_port: None,
            ssh_identity_file: String::new(),
            ws_url: String::new(),
            ws_username: String::new(),
            accept_invalid_certs: false,
            remember_password: true,
            use_native_ssh: false,
            ebbtop_enabled: false,
            ebbtop_url: String::new(),
            ebbtop_scope: ebbtop_core::client::Scope::Full,
        }
    }

    pub fn display_endpoint(&self) -> String {
        match self.transport {
            TransportKind::Ssh => match self.ssh_port {
                Some(p) => format!("ssh://{}:{p}", self.ssh_target),
                None => format!("ssh://{}", self.ssh_target),
            },
            TransportKind::WebSocket => self.ws_url.clone(),
            TransportKind::Local => "local://cockpit-bridge".to_owned(),
        }
    }

    /// Returns just the host for the EbbTop agent (used for discovery/install):
    /// parsed from the explicit `ebbtop_url` when set, otherwise derived from
    /// the transport. Falls back to `127.0.0.1` when no valid host is derivable.
    pub fn ebbtop_host(&self) -> String {
        let explicit = self.ebbtop_url.trim();
        if !explicit.is_empty() {
            return ebbtop_host_from_url(explicit)
                .unwrap_or_else(|| EBBTOP_FALLBACK_HOST.to_owned());
        }
        match self.transport {
            TransportKind::Local => EBBTOP_FALLBACK_HOST.to_owned(),
            TransportKind::Ssh => ebbtop_host_from_ssh_target(&self.ssh_target)
                .unwrap_or_else(|| EBBTOP_FALLBACK_HOST.to_owned()),
            TransportKind::WebSocket => ebbtop_host_from_url(&self.ws_url)
                .unwrap_or_else(|| EBBTOP_FALLBACK_HOST.to_owned()),
        }
    }

    /// Returns the EbbTop agent WebSocket URL for this profile: the explicit
    /// `ebbtop_url` (trimmed) when set, otherwise derived from the transport.
    pub fn ebbtop_url(&self) -> String {
        let explicit = self.ebbtop_url.trim();
        if !explicit.is_empty() {
            return explicit.to_owned();
        }
        let host = self.ebbtop_host();
        let port = ebbtop_core::client::AGENT_PORT;
        if host.contains(':') {
            format!("ws://[{host}]:{port}/ws")
        } else {
            format!("ws://{host}:{port}/ws")
        }
    }
}

fn profiles_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("cockpit-360").join("profiles.json"))
}

fn legacy_profiles_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("cockpit-egui").join("profiles.json"))
}

fn adjacent_seed_profiles_path() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    for candidate in ["cockpit-360-profiles.json", "profiles.json"] {
        let p = exe_dir.join(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn load_saved_profiles() -> Vec<ConnectionProfile> {
    let raw = profiles_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(|| legacy_profiles_path().and_then(|p| std::fs::read_to_string(p).ok()))
        .or_else(|| adjacent_seed_profiles_path().and_then(|p| std::fs::read_to_string(p).ok()));
    let Some(raw) = raw else {
        return default_profiles();
    };
    serde_json::from_str(&raw).unwrap_or_else(|_| default_profiles())
}

pub fn save_profiles(profiles: &[ConnectionProfile]) {
    let Some(path) = profiles_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(profiles) {
        let _ = std::fs::write(path, json);
    }
}

/// Persisted open-host entry for restoring connected clients across app restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSessionEntry {
    pub profile: ConnectionProfile,
    #[serde(default = "default_overview_tab")]
    pub active_tab: ViewTab,
    #[serde(default)]
    pub selected_unit: Option<String>,
}

/// Persisted workspace session list + startup restore preference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSessionState {
    #[serde(default = "default_true")]
    pub restore_on_startup: bool,
    #[serde(default)]
    pub active_index: usize,
    #[serde(default)]
    pub entries: Vec<SavedSessionEntry>,
}

impl Default for SavedSessionState {
    fn default() -> Self {
        Self {
            restore_on_startup: true,
            active_index: 0,
            entries: Vec::new(),
        }
    }
}

fn default_terminal_font_size() -> f32 {
    13.5
}

fn default_scale() -> f32 {
    1.0
}

fn default_dark_theme() -> ThemeId {
    ThemeId::CockpitDark
}

fn default_light_theme() -> ThemeId {
    ThemeId::CockpitLight
}

/// Persisted UI layout, theme, scale, and updater preferences stored in `preferences.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiPreferences {
    #[serde(default)]
    pub theme: Option<ThemeId>,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default = "default_dark_theme")]
    pub last_dark_theme: ThemeId,
    #[serde(default = "default_light_theme")]
    pub last_light_theme: ThemeId,
    #[serde(default = "default_true")]
    pub sidebar_open: bool,
    #[serde(default = "default_scale")]
    pub text_scale: f32,
    #[serde(default = "default_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_terminal_font_size")]
    pub terminal_font_size: f32,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: Some(ThemeId::CockpitDark),
            dark_mode: true,
            last_dark_theme: ThemeId::CockpitDark,
            last_light_theme: ThemeId::CockpitLight,
            sidebar_open: true,
            text_scale: 1.0,
            ui_scale: 1.0,
            terminal_font_size: 13.5,
            auto_check_updates: true,
        }
    }
}

impl UiPreferences {
    /// Resolves the effective theme, gracefully migrating legacy `dark_mode`-only configs.
    pub fn resolved_theme(&self) -> ThemeId {
        self.theme.unwrap_or(if self.dark_mode {
            ThemeId::CockpitDark
        } else {
            ThemeId::CockpitLight
        })
    }
}

fn preferences_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("cockpit-360").join("preferences.json"))
}

pub fn preferences_file_path() -> Option<PathBuf> {
    preferences_path()
}

pub fn load_ui_preferences() -> UiPreferences {
    let Some(path) = preferences_path() else {
        return UiPreferences::default();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return UiPreferences::default();
    };
    normalize_preferences(serde_json::from_str(&raw).unwrap_or_default())
}

fn normalize_preferences(mut prefs: UiPreferences) -> UiPreferences {
    prefs.text_scale = clamp_text_scale(prefs.text_scale);
    prefs.ui_scale = clamp_ui_scale(prefs.ui_scale);
    prefs.terminal_font_size = if prefs.terminal_font_size.is_finite() {
        prefs.terminal_font_size.clamp(10.0, 22.0)
    } else {
        13.5
    };
    if !prefs.last_dark_theme.is_dark() {
        prefs.last_dark_theme = ThemeId::CockpitDark;
    }
    if prefs.last_light_theme.is_dark() {
        prefs.last_light_theme = ThemeId::CockpitLight;
    }
    let resolved = prefs.resolved_theme();
    prefs.theme = Some(resolved);
    prefs.dark_mode = resolved.is_dark();
    prefs
}

pub fn save_ui_preferences(prefs: &UiPreferences) {
    let Some(path) = preferences_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(path, json);
    }
}

/// Updates an existing profile in place when `editing_id` matches, or upserts by `updated.id`.
pub fn upsert_profile(
    profiles: &mut Vec<ConnectionProfile>,
    editing_id: Option<&str>,
    updated: ConnectionProfile,
) {
    if let Some(old_id) = editing_id
        && let Some(pos) = profiles.iter().position(|p| p.id == old_id)
    {
        let new_id = updated.id.clone();
        profiles[pos] = updated;
        if new_id != old_id {
            let mut idx = 0;
            while idx < profiles.len() {
                if idx != pos && profiles[idx].id == new_id {
                    profiles.remove(idx);
                } else {
                    idx += 1;
                }
            }
        }
        return;
    }

    if let Some(pos) = profiles.iter().position(|p| p.id == updated.id) {
        profiles[pos] = updated;
    } else {
        profiles.push(updated);
    }
}

fn sessions_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("cockpit-360").join("session.json"))
}

pub fn load_saved_sessions() -> SavedSessionState {
    let Some(path) = sessions_path() else {
        return SavedSessionState::default();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return SavedSessionState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_sessions(state: &SavedSessionState) {
    let Some(path) = sessions_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = std::fs::write(path, json);
    }
}

fn default_profiles() -> Vec<ConnectionProfile> {
    #[cfg(target_os = "linux")]
    {
        vec![ConnectionProfile::new_local("Localhost (cockpit-bridge)")]
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// Discovered Tailscale node summary from `tailscale status --json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailscaleHost {
    pub hostname: String,
    pub dns_name: String,
    pub tailscale_ip: String,
    pub os: String,
    pub online: bool,
    pub is_self: bool,
}

#[derive(Deserialize)]
struct TailscaleStatusJson {
    #[serde(rename = "Self")]
    self_node: Option<TailscaleNodeJson>,
    #[serde(rename = "Peer", default)]
    peers: BTreeMap<String, TailscaleNodeJson>,
}

#[derive(Deserialize)]
struct TailscaleNodeJson {
    #[serde(rename = "HostName", default)]
    hostname: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "TailscaleIPs", default)]
    ips: Vec<String>,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "Online", default)]
    online: bool,
}

fn resolve_tailscale_binary() -> String {
    #[cfg(windows)]
    {
        if let Some(paths) = std::env::var_os("PATH")
            && std::env::split_paths(&paths).any(|dir| dir.join("tailscale.exe").is_file())
        {
            return "tailscale".to_owned();
        }
        for candidate in [
            r"C:\Program Files\Tailscale\tailscale.exe",
            r"C:\Program Files (x86)\Tailscale\tailscale.exe",
        ] {
            if std::path::Path::new(candidate).is_file() {
                return candidate.to_owned();
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(paths) = std::env::var_os("PATH")
            && std::env::split_paths(&paths).any(|dir| dir.join("tailscale").is_file())
        {
            return "tailscale".to_owned();
        }
        for candidate in [
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
            "/usr/local/bin/tailscale",
            "/opt/homebrew/bin/tailscale",
        ] {
            if std::path::Path::new(candidate).is_file() {
                return candidate.to_owned();
            }
        }
    }
    "tailscale".to_owned()
}

/// Queries local `tailscale status --json` asynchronously to populate candidate hosts.
pub async fn discover_tailscale_peers() -> Result<Vec<TailscaleHost>, String> {
    let bin = resolve_tailscale_binary();
    let mut cmd = Command::new(&bin);
    cmd.args(["status", "--json"]);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd
        .output()
        .await
        .map_err(|e| format!("failed to run `tailscale status --json`: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("tailscale status failed: {}", err.trim()));
    }

    parse_tailscale_status(&output.stdout)
}

pub fn parse_tailscale_status(json_bytes: &[u8]) -> Result<Vec<TailscaleHost>, String> {
    let parsed: TailscaleStatusJson =
        serde_json::from_slice(json_bytes).map_err(|e| format!("invalid tailscale json: {e}"))?;

    let mut hosts = Vec::new();
    let push_node = |hosts: &mut Vec<TailscaleHost>, node: TailscaleNodeJson, is_self: bool| {
        let ip = node
            .ips
            .iter()
            .find(|ip| !ip.contains(':'))
            .or_else(|| node.ips.first())
            .cloned()
            .unwrap_or_default();
        if node.hostname.is_empty() && ip.is_empty() {
            return;
        }
        hosts.push(TailscaleHost {
            hostname: node.hostname,
            dns_name: node.dns_name.trim_end_matches('.').to_owned(),
            tailscale_ip: ip,
            os: node.os,
            online: if is_self { true } else { node.online },
            is_self,
        });
    };

    if let Some(self_node) = parsed.self_node {
        push_node(&mut hosts, self_node, true);
    }
    for (_, peer) in parsed.peers {
        push_node(&mut hosts, peer, false);
    }

    hosts.sort_by(|a, b| {
        b.is_self
            .cmp(&a.is_self)
            .then_with(|| b.online.cmp(&a.online))
            .then_with(|| a.hostname.cmp(&b.hostname))
    });
    Ok(hosts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tailscale_status_json() {
        let sample = br#"{
            "Self": {
                "HostName": "linux-box",
                "DNSName": "linux-box.tail.ts.net.",
                "TailscaleIPs": ["100.64.0.10"],
                "OS": "linux",
                "Online": true
            },
            "Peer": {
                "nodekey:1": {
                    "HostName": "db-01",
                    "DNSName": "db-01.tail.ts.net.",
                    "TailscaleIPs": ["fd7a::1", "100.64.0.9"],
                    "OS": "linux",
                    "Online": true
                }
            }
        }"#;
        let hosts = parse_tailscale_status(sample).unwrap();
        assert_eq!(hosts.len(), 2);
        assert!(hosts[0].is_self);
        assert_eq!(hosts[1].tailscale_ip, "100.64.0.9");
        assert_eq!(hosts[1].dns_name, "db-01.tail.ts.net");
    }

    #[test]
    fn roundtrips_connection_profile_seed_json() {
        let profiles = vec![
            ConnectionProfile::new_ssh("host-a", "user@host-a.example.ts.net", None),
            ConnectionProfile::new_ws(
                "host-a WSS",
                "wss://host-a.example.ts.net:9090",
                "user",
                true,
            ),
        ];
        let json = serde_json::to_string_pretty(&profiles).unwrap();
        let parsed: Vec<ConnectionProfile> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, profiles);

        let legacy_json = r#"[{
            "id": "ws:wss://legacy:9090",
            "name": "legacy",
            "transport": "WebSocket",
            "ssh_target": "",
            "ssh_port": null,
            "ssh_identity_file": "",
            "ws_url": "wss://legacy:9090",
            "ws_username": "admin",
            "accept_invalid_certs": true
        }]"#;
        let legacy: Vec<ConnectionProfile> = serde_json::from_str(legacy_json).unwrap();
        assert!(legacy[0].remember_password);
    }

    #[test]
    fn roundtrips_saved_session_state_json() {
        let state = SavedSessionState {
            restore_on_startup: true,
            active_index: 1,
            entries: vec![
                SavedSessionEntry {
                    profile: ConnectionProfile::new_ssh("web", "alice@web.example", None),
                    active_tab: ViewTab::Systemd,
                    selected_unit: Some("nginx.service".into()),
                },
                SavedSessionEntry {
                    profile: ConnectionProfile::new_ws(
                        "db",
                        "wss://db.example:9090",
                        "admin",
                        true,
                    ),
                    active_tab: ViewTab::Overview,
                    selected_unit: None,
                },
            ],
        };
        let json = serde_json::to_string_pretty(&state).unwrap();
        let parsed: SavedSessionState = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, state);
    }

    #[test]
    fn upserts_edited_profile_in_place_and_roundtrips_preferences() {
        let mut profiles = vec![
            ConnectionProfile::new_ssh("web-1", "alice@web1", None),
            ConnectionProfile::new_ws("ws-1", "wss://ws1:9090", "admin", true),
        ];

        // Edit first profile in place while changing target (and therefore id)
        let edited = ConnectionProfile::new_ssh("web-1-renamed", "alice@web1.internal", Some(2222));
        upsert_profile(&mut profiles, Some("ssh:alice@web1"), edited);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].name, "web-1-renamed");
        assert_eq!(profiles[0].ssh_port, Some(2222));
        assert_eq!(profiles[1].id, "ws:wss://ws1:9090");

        let prefs = UiPreferences {
            theme: Some(ThemeId::TokyoNight),
            dark_mode: true,
            last_dark_theme: ThemeId::TokyoNight,
            last_light_theme: ThemeId::CatppuccinLatte,
            sidebar_open: false,
            text_scale: 1.15,
            ui_scale: 1.25,
            terminal_font_size: 16.0,
            auto_check_updates: false,
        };
        let raw = serde_json::to_string(&prefs).unwrap();
        let decoded: UiPreferences = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, prefs);

        // Legacy `preferences.json` without `theme` migrates cleanly via `dark_mode`
        let legacy_light: UiPreferences = normalize_preferences(
            serde_json::from_str(
                r#"{"dark_mode":false,"sidebar_open":true,"terminal_font_size":15.0}"#,
            )
            .unwrap(),
        );
        assert_eq!(legacy_light.resolved_theme(), ThemeId::CockpitLight);
        assert_eq!(legacy_light.text_scale, 1.0);
        assert_eq!(legacy_light.ui_scale, 1.0);
        assert!(legacy_light.auto_check_updates);

        // Out-of-range scales are safely clamped
        let clamped = normalize_preferences(
            serde_json::from_str(r#"{"text_scale":5.0,"ui_scale":0.1,"terminal_font_size":99.0}"#)
                .unwrap(),
        );
        assert_eq!(clamped.text_scale, 1.40);
        assert_eq!(clamped.ui_scale, 0.75);
        assert_eq!(clamped.terminal_font_size, 22.0);
    }

    #[test]
    fn ebbtop_fields_default_on_legacy_json_and_constructors() {
        let legacy_json = r#"{
            "id": "ssh:alice@box.tailnet",
            "name": "box",
            "transport": "Ssh",
            "ssh_target": "alice@box.tailnet",
            "ssh_port": null,
            "ssh_identity_file": "",
            "ws_url": "wss://localhost:9090",
            "ws_username": "",
            "accept_invalid_certs": false
        }"#;
        let legacy: ConnectionProfile = serde_json::from_str(legacy_json).unwrap();
        assert!(!legacy.ebbtop_enabled);
        assert_eq!(legacy.ebbtop_url, "");
        assert_eq!(legacy.ebbtop_scope, ebbtop_core::client::Scope::Full);

        for profile in [
            ConnectionProfile::new_ssh("box", "alice@box.tailnet", None),
            ConnectionProfile::new_ws("ws", "wss://host.example:9090", "alice", false),
            ConnectionProfile::new_local("local"),
        ] {
            assert!(!profile.ebbtop_enabled);
            assert_eq!(profile.ebbtop_url, "");
            assert_eq!(profile.ebbtop_scope, ebbtop_core::client::Scope::Full);
        }

        let mut configured = ConnectionProfile::new_ssh("box", "alice@box.tailnet", None);
        configured.ebbtop_enabled = true;
        configured.ebbtop_scope = ebbtop_core::client::Scope::ReadOnly;
        let json = serde_json::to_string(&configured).unwrap();
        let parsed: ConnectionProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, configured);
    }

    #[test]
    fn derives_ebbtop_url_from_ssh_target() {
        let tailnet = ConnectionProfile::new_ssh("box", "alice@box.tailnet", None);
        assert_eq!(tailnet.ebbtop_host(), "box.tailnet");
        assert_eq!(tailnet.ebbtop_url(), "ws://box.tailnet:45976/ws");

        let with_port = ConnectionProfile::new_ssh("box", "bob@192.168.1.5:2222", None);
        assert_eq!(with_port.ebbtop_host(), "192.168.1.5");
        assert_eq!(with_port.ebbtop_url(), "ws://192.168.1.5:45976/ws");

        let invalid = ConnectionProfile::new_ssh("bad", "alice@bad host", None);
        assert_eq!(invalid.ebbtop_host(), "127.0.0.1");
        assert_eq!(invalid.ebbtop_url(), "ws://127.0.0.1:45976/ws");
    }

    #[test]
    fn derives_ebbtop_url_from_ws_url() {
        let profile = ConnectionProfile::new_ws(
            "ws",
            "wss://alice@host.example:9090/cockpit",
            "alice",
            false,
        );
        assert_eq!(profile.ebbtop_host(), "host.example");
        assert_eq!(profile.ebbtop_url(), "ws://host.example:45976/ws");
    }

    #[test]
    fn derives_ebbtop_url_for_local() {
        let profile = ConnectionProfile::new_local("local");
        assert_eq!(profile.ebbtop_host(), "127.0.0.1");
        assert_eq!(profile.ebbtop_url(), "ws://127.0.0.1:45976/ws");
    }

    #[test]
    fn explicit_ebbtop_url_wins() {
        let mut profile = ConnectionProfile::new_ssh("box", "alice@box.tailnet", None);
        profile.ebbtop_url = "  ws://custom.example:1234/ws  ".to_owned();
        assert_eq!(profile.ebbtop_url(), "ws://custom.example:1234/ws");
        assert_eq!(profile.ebbtop_host(), "custom.example");
    }
}
