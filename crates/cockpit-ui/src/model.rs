use std::collections::{HashMap, VecDeque};

use clap::ValueEnum;
use cockpit_proto::{AuthorizeChallenge, ServerInfo, SuperuserPrompt, SuperuserState};
use serde::{Deserialize, Serialize};

use crate::profiles::ConnectionProfile;
use crate::terminal::TerminalEmulator;
use crate::widgets::NavIcon;

/// Primary navigation tabs inside an active Cockpit session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
pub enum ViewTab {
    Overview,
    Metrics,
    Systemd,
    Logs,
    Storage,
    Network,
    Accounts,
    Updates,
    Terminal,
    Files,
    Plugins,
}

impl ViewTab {
    pub const SYSTEM_TABS: [Self; 8] = [
        Self::Overview,
        Self::Metrics,
        Self::Systemd,
        Self::Logs,
        Self::Storage,
        Self::Network,
        Self::Accounts,
        Self::Updates,
    ];

    pub const TOOL_TABS: [Self; 2] = [Self::Terminal, Self::Files];

    pub const ALL: [Self; 11] = [
        Self::Overview,
        Self::Metrics,
        Self::Systemd,
        Self::Logs,
        Self::Storage,
        Self::Network,
        Self::Accounts,
        Self::Updates,
        Self::Terminal,
        Self::Files,
        Self::Plugins,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Metrics => "Metrics",
            Self::Systemd => "Systemd",
            Self::Logs => "Journal Logs",
            Self::Storage => "Storage",
            Self::Network => "Network",
            Self::Accounts => "Accounts",
            Self::Updates => "Updates",
            Self::Terminal => "Terminal",
            Self::Files => "Files",
            Self::Plugins => "Plugins",
        }
    }

    pub fn icon(self) -> NavIcon {
        match self {
            Self::Overview => NavIcon::Overview,
            Self::Metrics => NavIcon::Metrics,
            Self::Systemd => NavIcon::Services,
            Self::Logs => NavIcon::Logs,
            Self::Storage => NavIcon::Storage,
            Self::Network => NavIcon::Network,
            Self::Accounts => NavIcon::Accounts,
            Self::Updates => NavIcon::Updates,
            Self::Terminal => NavIcon::Terminal,
            Self::Files => NavIcon::Files,
            Self::Plugins => NavIcon::Plugins,
        }
    }

    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "overview" | "system" => Some(Self::Overview),
            "metrics" | "perf" | "graphs" => Some(Self::Metrics),
            "systemd" | "services" | "units" => Some(Self::Systemd),
            "logs" | "journal" => Some(Self::Logs),
            "storage" | "disks" => Some(Self::Storage),
            "network" | "net" => Some(Self::Network),
            "accounts" | "users" => Some(Self::Accounts),
            "updates" | "packagekit" => Some(Self::Updates),
            "terminal" | "shell" | "pty" => Some(Self::Terminal),
            "files" | "fs" | "explorer" => Some(Self::Files),
            "plugins" | "webview" => Some(Self::Plugins),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewSubView {
    Summary,
    Hardware,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitAction {
    Start,
    Stop,
    Restart,
    Reload,
    Enable,
    Disable,
    Mask,
    Unmask,
    ResetFailed,
}

impl UnitAction {
    pub fn dbus_method(self) -> &'static str {
        match self {
            Self::Start => "StartUnit",
            Self::Stop => "StopUnit",
            Self::Restart => "RestartUnit",
            Self::Reload => "ReloadUnit",
            Self::Enable => "EnableUnitFiles",
            Self::Disable => "DisableUnitFiles",
            Self::Mask => "MaskUnitFiles",
            Self::Unmask => "UnmaskUnitFiles",
            Self::ResetFailed => "ResetFailedUnit",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SystemOverviewData {
    pub hostname: String,
    pub pretty_hostname: String,
    pub static_hostname: String,
    pub kernel: String,
    pub architecture: String,
    pub virtualization: String,
    pub system_state: String,
    pub systemd_version: String,
    pub hardware_vendor: String,
    pub hardware_model: String,
    pub hardware_serial: String,
    pub chassis: String,
    pub machine_id: String,
    pub bios_version: String,
    pub timezone: String,
    pub ntp_enabled: Option<bool>,
    pub ntp_synchronized: Option<bool>,
    pub cpu_model: String,
    pub cpu_cores: usize,
    pub uptime_secs: f64,
    pub load_1: f64,
    pub load_5: f64,
    pub load_15: f64,
    pub cpu_usage_pct: Option<f32>,
    pub cpu_user_pct: f32,
    pub cpu_sys_pct: f32,
    pub cpu_iowait_pct: f32,
    pub cpu_history: VecDeque<f32>,
    pub cpu_user_history: VecDeque<f32>,
    pub cpu_sys_history: VecDeque<f32>,
    pub cpu_iowait_history: VecDeque<f32>,
    pub cpu_per_core: Vec<f32>,
    pub mem_total_bytes: u64,
    pub mem_used_bytes: u64,
    pub mem_cached_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub mem_used_mib_history: VecDeque<f32>,
    pub mem_cached_mib_history: VecDeque<f32>,
    pub swap_used_mib_history: VecDeque<f32>,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub disk_read_history: VecDeque<f32>,
    pub disk_write_history: VecDeque<f32>,
    pub net_rx_total_bps: f64,
    pub net_tx_total_bps: f64,
    pub net_rx_history: VecDeque<f32>,
    pub net_tx_history: VecDeque<f32>,
    pub reboot_required: bool,
    pub reboot_packages: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareInfoData {
    pub loaded: bool,
    pub loading: bool,
    pub cpu_summary: Vec<(String, String)>,
    pub vulnerabilities: Vec<(String, String)>,
    pub pci_devices: Vec<PciDeviceRow>,
    pub pci_filter: String,
}

#[derive(Debug, Clone)]
pub struct PciDeviceRow {
    pub slot: String,
    pub class: String,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct SystemdUnitRow {
    pub name: String,
    pub description: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub unit_file_state: String,
    pub unit_path: String,
}

#[derive(Debug, Clone, Default)]
pub struct SystemdUnitDetail {
    pub name: String,
    pub description: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub unit_file_state: String,
    pub fragment_path: String,
    pub main_pid: Option<u64>,
    pub memory_current: Option<u64>,
    pub tasks_current: Option<u64>,
    pub n_restarts: Option<u64>,
    pub active_enter_usec: Option<u64>,
    pub requires: Vec<String>,
    pub wants: Vec<String>,
    pub wanted_by: Vec<String>,
    pub after: Vec<String>,
    pub before: Vec<String>,
    pub triggers: Vec<String>,
    pub triggered_by: Vec<String>,
    pub listen_addrs: Vec<String>,
    pub timer_next_usec: Option<u64>,
    pub timer_last_usec: Option<u64>,
    pub unit_file_contents: Option<String>,
    pub recent_logs: Vec<JournalEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalTimeRange {
    LiveTail,
    CurrentBoot,
    LastHour,
    Last24Hours,
    Last7Days,
    All,
}

impl JournalTimeRange {
    pub const ALL: [Self; 6] = [
        Self::LiveTail,
        Self::CurrentBoot,
        Self::LastHour,
        Self::Last24Hours,
        Self::Last7Days,
        Self::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiveTail => "Live Tail",
            Self::CurrentBoot => "Current Boot",
            Self::LastHour => "Last 1 Hour",
            Self::Last24Hours => "Last 24 Hours",
            Self::Last7Days => "Last 7 Days",
            Self::All => "Everything",
        }
    }
}

#[derive(Debug, Clone)]
pub struct JournalEntry {
    pub timestamp_display: String,
    pub priority: u8,
    pub unit: String,
    pub message: String,
    pub pid: String,
    pub boot_id: String,
    pub syslog_identifier: String,
    pub raw_json: String,
}

#[derive(Debug, Clone)]
pub struct MountInfo {
    pub source: String,
    pub fstype: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub mountpoint: String,
}

#[derive(Debug, Clone)]
pub struct BlockDeviceInfo {
    pub name: String,
    pub raw_name: String,
    pub kind: String,
    pub size_bytes: u64,
    pub fstype: String,
    pub mountpoint: String,
    pub model: String,
    pub serial: String,
    pub tran: String,
    pub rota: bool,
    pub uuid: String,
    pub label: String,
    pub state: String,
    pub smart_health: Option<String>,
    pub smart_temp_c: Option<i64>,
    pub smart_power_on_hours: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LvmVolumeInfo {
    pub vg_name: String,
    pub lv_name: String,
    pub lv_path: String,
    pub size_bytes: u64,
    pub attr: String,
    pub pool_lv: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdRaidArrayInfo {
    pub device: String,
    pub state: String,
    pub level: String,
    pub members: Vec<String>,
    pub status_summary: String,
}

#[derive(Debug, Clone)]
pub struct FstabEntry {
    pub source: String,
    pub mountpoint: String,
    pub fstype: String,
    pub options: String,
}

#[derive(Debug, Clone)]
pub struct NetInterfaceInfo {
    pub name: String,
    pub kind: String,
    pub operstate: String,
    pub mac: String,
    pub mtu: u64,
    pub addresses: Vec<String>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub ipv4_method: String,
    pub ipv4_addresses: Vec<String>,
    pub gateway: String,
    pub dns: Vec<String>,
    pub nm_connection: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NetRouteInfo {
    pub dst: String,
    pub gateway: String,
    pub dev: String,
    pub protocol: String,
    pub metric: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ListeningSocketInfo {
    pub proto: String,
    pub local_addr: String,
    pub process: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirewallRule {
    pub id: String,
    pub target: String,
    pub action: String,
    pub source: String,
    pub raw: String,
}

#[derive(Debug, Clone, Default)]
pub struct FirewallStatus {
    pub backend: String,
    pub active: Option<bool>,
    pub summary: String,
    pub rules: Vec<FirewallRule>,
}

#[derive(Debug, Clone)]
pub struct UserAccountInfo {
    pub username: String,
    pub uid: u32,
    pub gid: u32,
    pub full_name: String,
    pub home: String,
    pub shell: String,
    pub groups: Vec<String>,
    pub is_admin: bool,
    pub locked: bool,
    pub logged_in: bool,
    pub last_login: String,
    pub ssh_keys: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PackageUpdateInfo {
    pub name: String,
    pub current_version: String,
    pub available_version: String,
    pub origin: String,
    pub arch: String,
    pub is_security: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdatesState {
    pub backend: String,
    pub updates: Vec<PackageUpdateInfo>,
    pub loading: bool,
    pub checking: bool,
    pub installing: bool,
    pub install_log: String,
    pub error: Option<String>,
    pub last_checked: String,
}

#[derive(Debug, Clone)]
pub struct RemoteDirEntry {
    pub name: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    pub mode: String,
    pub owner: String,
    pub modified: String,
}

#[derive(Debug, Clone)]
pub struct ProcessRow {
    pub pid: u32,
    pub user: String,
    pub state: String,
    pub cpu: f32,
    pub mem: f32,
    pub rss_kb: u64,
    pub etime: String,
    pub cmd: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSortKey {
    Pid,
    User,
    Cpu,
    Mem,
    Rss,
    Etime,
    Cmd,
}

#[derive(Debug, Clone)]
pub struct TailscalePeerRow {
    pub hostname: String,
    pub dns_name: String,
    pub ips: Vec<String>,
    pub os: String,
    pub online: bool,
    pub exit_node: bool,
    pub exit_node_option: bool,
    pub relay: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct TailscalePluginState {
    pub loading: bool,
    pub error: Option<String>,
    pub version: String,
    pub backend_state: String,
    pub tailnet_name: String,
    pub self_hostname: String,
    pub self_dns: String,
    pub self_ips: Vec<String>,
    pub peers: Vec<TailscalePeerRow>,
    pub daemon_state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginKind {
    CoreBuiltIn,
    PtyCommand,
    ExternalWebApp,
    NativeApp,
    CockpitHtmlJs,
}

impl PluginKind {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::CoreBuiltIn => "CORE",
            Self::PtyCommand => "PTY",
            Self::ExternalWebApp => "WEB APP",
            Self::NativeApp => "NATIVE",
            Self::CockpitHtmlJs => "HTML/JS",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PluginNavEntry {
    pub label: String,
    pub path: String,
    pub order: i32,
}

#[derive(Debug, Clone)]
pub struct DiscoveredPlugin {
    pub id: String,
    pub label: String,
    pub description: String,
    pub version: String,
    pub order: i32,
    pub entry_path: String,
    pub kind: PluginKind,
    pub external_url: Option<String>,
    pub pty_spawn: Option<Vec<String>>,
    pub pty_environ: Vec<String>,
    pub nav_entries: Vec<PluginNavEntry>,
    pub csp: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginFilterMode {
    CustomOnly,
    AllPackages,
    NativeAndPty,
    WebApps,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionPhase {
    Connecting,
    Connected,
    Failed(String),
    Disconnected(String),
}

#[derive(Debug, Clone)]
pub struct SshHostKeyPrompt {
    pub cookie: String,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    pub changed_line: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshHostKeyDecision {
    TrustAndSave,
    AcceptOnce,
    Reject,
}

#[derive(Debug, Clone)]
pub enum PendingAuthModal {
    Superuser(SuperuserPrompt),
    Authorize(AuthorizeChallenge),
    SshHostKey(SshHostKeyPrompt),
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    Reboot,
    PowerOff,
    UnmountFilesystem {
        mountpoint: String,
    },
    KillProcess {
        pid: u32,
        cmd: String,
        sig: String,
    },
    DeleteUser {
        username: String,
    },
    DeletePath {
        dir: String,
        path: String,
    },
    DeleteFirewallRule {
        session_id: u64,
        backend: String,
        rule_id: String,
    },
    AddFirewallRule {
        session_id: u64,
        backend: String,
        spec: String,
        allow: bool,
    },
    ToggleFirewall {
        session_id: u64,
        backend: String,
        enabled: bool,
    },
}

/// Memoized filter indices for `systemd` units to avoid scanning hundreds of rows every frame.
#[derive(Default)]
pub struct UnitFilterCache {
    version: u64,
    search: String,
    state: Option<UnitStateFilter>,
    kind: Option<UnitTypeFilter>,
    pub indices: Vec<usize>,
}

impl UnitFilterCache {
    pub fn update<'a>(
        &'a mut self,
        units: &[SystemdUnitRow],
        version: u64,
        search: &str,
        state: UnitStateFilter,
        kind: UnitTypeFilter,
    ) -> &'a [usize] {
        if self.version == version
            && self.search == search
            && self.state == Some(state)
            && self.kind == Some(kind)
        {
            return &self.indices;
        }

        self.version = version;
        self.search.clear();
        self.search.push_str(search);
        self.state = Some(state);
        self.kind = Some(kind);
        self.indices.clear();

        let needle = search.to_ascii_lowercase();
        for (i, u) in units.iter().enumerate() {
            let state_ok = match state {
                UnitStateFilter::All => true,
                UnitStateFilter::Active => u.active_state == "active",
                UnitStateFilter::Failed => u.active_state == "failed",
                UnitStateFilter::Inactive => u.active_state == "inactive",
                UnitStateFilter::Enabled => u.unit_file_state == "enabled",
                UnitStateFilter::Disabled => u.unit_file_state == "disabled",
            };
            let type_ok = match kind {
                UnitTypeFilter::All => true,
                UnitTypeFilter::Service => u.name.ends_with(".service"),
                UnitTypeFilter::Socket => u.name.ends_with(".socket"),
                UnitTypeFilter::Timer => u.name.ends_with(".timer"),
                UnitTypeFilter::Target => u.name.ends_with(".target"),
                UnitTypeFilter::Path => u.name.ends_with(".path"),
            };
            let text_ok = needle.is_empty()
                || u.name.to_ascii_lowercase().contains(&needle)
                || u.description.to_ascii_lowercase().contains(&needle);
            if state_ok && type_ok && text_ok {
                self.indices.push(i);
            }
        }
        &self.indices
    }
}

/// Memoized filter indices for live journal entries.
#[derive(Default)]
pub struct JournalFilterCache {
    version: u64,
    search: String,
    pub indices: Vec<usize>,
}

impl JournalFilterCache {
    pub fn update<'a>(
        &'a mut self,
        entries: &[JournalEntry],
        version: u64,
        search: &str,
    ) -> &'a [usize] {
        if self.version == version && self.search == search {
            return &self.indices;
        }
        self.version = version;
        self.search.clear();
        self.search.push_str(search);
        self.indices.clear();

        let needle = search.to_ascii_lowercase();
        for (i, e) in entries.iter().enumerate() {
            if needle.is_empty()
                || e.unit.to_ascii_lowercase().contains(&needle)
                || e.message.to_ascii_lowercase().contains(&needle)
                || e.syslog_identifier.to_ascii_lowercase().contains(&needle)
            {
                self.indices.push(i);
            }
        }
        &self.indices
    }
}

/// Commands dispatched from the `egui` main thread to the background `tokio` runtime.
#[derive(Debug)]
pub enum UiCommand {
    Connect {
        session_id: u64,
        profile: ConnectionProfile,
        password: Option<String>,
    },
    Disconnect {
        session_id: u64,
    },
    RefreshOverview {
        session_id: u64,
    },
    RefreshHardwareInfo {
        session_id: u64,
    },
    SetHostname {
        session_id: u64,
        static_hostname: String,
        pretty_hostname: String,
    },
    SetTimezone {
        session_id: u64,
        timezone: String,
    },
    SetNtp {
        session_id: u64,
        enabled: bool,
    },
    PowerAction {
        session_id: u64,
        reboot: bool,
    },
    RefreshSystemd {
        session_id: u64,
    },
    SelectSystemdUnit {
        session_id: u64,
        unit_name: String,
        unit_path: String,
    },
    SystemdAction {
        session_id: u64,
        unit_name: String,
        action: UnitAction,
    },
    ResetAllFailedUnits {
        session_id: u64,
    },
    StartJournal {
        session_id: u64,
        unit_filter: Option<String>,
        priority_max: Option<u8>,
        range: JournalTimeRange,
        lines: usize,
    },
    StopJournal {
        session_id: u64,
    },
    RefreshStorageAndNet {
        session_id: u64,
    },
    MountDevice {
        session_id: u64,
        source: String,
        mountpoint: String,
        options: String,
    },
    RemountPath {
        session_id: u64,
        mountpoint: String,
        read_only: bool,
    },
    UnmountPath {
        session_id: u64,
        mountpoint: String,
    },
    SetInterfaceState {
        session_id: u64,
        ifname: String,
        up: bool,
    },
    ConfigureInterfaceIpv4 {
        session_id: u64,
        ifname: String,
        nm_connection: Option<String>,
        manual: bool,
        address_cidr: String,
        gateway: String,
        dns: String,
    },
    FirewallSetEnabled {
        session_id: u64,
        backend: String,
        enabled: bool,
    },
    FirewallAddRule {
        session_id: u64,
        backend: String,
        spec: String,
        allow: bool,
    },
    FirewallDeleteRule {
        session_id: u64,
        backend: String,
        rule_id: String,
    },
    RefreshAccounts {
        session_id: u64,
    },
    CreateUser {
        session_id: u64,
        username: String,
        full_name: String,
        password: String,
        make_admin: bool,
    },
    SetUserAdmin {
        session_id: u64,
        username: String,
        admin: bool,
    },
    SetUserLocked {
        session_id: u64,
        username: String,
        locked: bool,
    },
    ChangeUserPassword {
        session_id: u64,
        username: String,
        password: String,
    },
    DeleteUser {
        session_id: u64,
        username: String,
    },
    AddUserSshKey {
        session_id: u64,
        username: String,
        home: String,
        key: String,
    },
    RemoveUserSshKey {
        session_id: u64,
        username: String,
        home: String,
        key_index: usize,
    },
    RefreshUpdates {
        session_id: u64,
        refresh_metadata: bool,
    },
    InstallUpdates {
        session_id: u64,
    },
    ListDir {
        session_id: u64,
        path: String,
    },
    ReadFile {
        session_id: u64,
        path: String,
    },
    WatchFile {
        session_id: u64,
        path: String,
    },
    SaveFile {
        session_id: u64,
        path: String,
        content: String,
        expected_tag: Option<String>,
    },
    CreateFile {
        session_id: u64,
        dir: String,
        path: String,
    },
    CreateDir {
        session_id: u64,
        dir: String,
        path: String,
    },
    RenamePath {
        session_id: u64,
        dir: String,
        old_path: String,
        new_path: String,
    },
    DeletePath {
        session_id: u64,
        dir: String,
        path: String,
    },
    ChmodPath {
        session_id: u64,
        dir: String,
        path: String,
        mode: String,
    },
    UploadFile {
        session_id: u64,
        dir: String,
        local_path: String,
        remote_path: String,
    },
    DownloadFile {
        session_id: u64,
        remote_path: String,
        local_path: String,
    },
    OpenTerminal {
        session_id: u64,
        tab_id: u64,
        cols: u16,
        rows: u16,
        shell: Option<String>,
    },
    TerminalInput {
        session_id: u64,
        tab_id: u64,
        data: Vec<u8>,
    },
    TerminalResize {
        session_id: u64,
        tab_id: u64,
        cols: u16,
        rows: u16,
    },
    CloseTerminal {
        session_id: u64,
        tab_id: u64,
    },
    ElevateStart {
        session_id: u64,
        method: String,
    },
    ElevateAnswer {
        session_id: u64,
        reply: String,
    },
    ElevateStop {
        session_id: u64,
    },
    RespondAuthorize {
        session_id: u64,
        cookie: String,
        response: String,
    },
    CancelAuthorize {
        session_id: u64,
        cookie: String,
    },
    RespondSshHostKey {
        session_id: u64,
        cookie: String,
        decision: SshHostKeyDecision,
    },
    DiscoverPlugins {
        session_id: u64,
    },
    StartPluginProxy {
        session_id: u64,
        package: String,
    },
    OpenPluginPty {
        session_id: u64,
        package: String,
        spawn: Vec<String>,
        environ: Vec<String>,
        cols: u16,
        rows: u16,
    },
    PluginPtyInput {
        session_id: u64,
        data: Vec<u8>,
    },
    PluginPtyResize {
        session_id: u64,
        cols: u16,
        rows: u16,
    },
    ClosePluginPty {
        session_id: u64,
    },
    RefreshProcesses {
        session_id: u64,
    },
    SignalProcess {
        session_id: u64,
        pid: u32,
        signal: String,
    },
    RefreshTailscalePlugin {
        session_id: u64,
    },
    TailscaleServiceAction {
        session_id: u64,
        action: UnitAction,
    },
    DiscoverTailscale,
    #[cfg(not(feature = "store"))]
    CheckAppUpdate {
        manual: bool,
    },
    #[cfg(not(feature = "store"))]
    InstallAppUpdate {
        release: Box<crate::updater::ReleaseInfo>,
    },
}

/// Events pushed from the background `tokio` runtime to the `egui` UI thread.
#[derive(Debug)]
pub enum UiEvent {
    Connected {
        session_id: u64,
        server_info: ServerInfo,
        superuser: SuperuserState,
    },
    ConnectionError {
        session_id: u64,
        error: String,
    },
    Disconnected {
        session_id: u64,
        reason: String,
    },
    OverviewUpdated {
        session_id: u64,
        overview: Box<SystemOverviewData>,
    },
    HardwareInfoUpdated {
        session_id: u64,
        info: HardwareInfoData,
    },
    MetricsTick {
        session_id: u64,
        cpu_pct: Option<f32>,
        cpu_user_pct: f32,
        cpu_sys_pct: f32,
        cpu_iowait_pct: f32,
        cpu_per_core: Vec<f32>,
        cpu_cores: usize,
        mem_used: Option<u64>,
        mem_cached: Option<u64>,
        swap_used: Option<u64>,
        disk_read_bps: Option<f64>,
        disk_write_bps: Option<f64>,
        net_rates: HashMap<String, (f64, f64)>,
    },
    SystemdUnitsUpdated {
        session_id: u64,
        units: Vec<SystemdUnitRow>,
    },
    SystemdUnitDetail {
        session_id: u64,
        detail: Box<SystemdUnitDetail>,
    },
    ActionResult {
        session_id: u64,
        message: String,
        is_error: bool,
    },
    JournalEntries {
        session_id: u64,
        entries: Vec<JournalEntry>,
        reset: bool,
    },
    JournalStopped {
        session_id: u64,
        reason: Option<String>,
    },
    StorageAndNetUpdated {
        session_id: u64,
        mounts: Vec<MountInfo>,
        block_devices: Vec<BlockDeviceInfo>,
        fstab: Vec<FstabEntry>,
        lvm_volumes: Vec<LvmVolumeInfo>,
        md_arrays: Vec<MdRaidArrayInfo>,
        storage_logs: Vec<JournalEntry>,
        interfaces: Vec<NetInterfaceInfo>,
        routes: Vec<NetRouteInfo>,
        sockets: Vec<ListeningSocketInfo>,
        firewall: FirewallStatus,
        network_logs: Vec<JournalEntry>,
    },
    AccountsUpdated {
        session_id: u64,
        accounts: Vec<UserAccountInfo>,
        error: Option<String>,
    },
    UpdatesUpdated {
        session_id: u64,
        backend: String,
        updates: Vec<PackageUpdateInfo>,
        reboot_required: bool,
        reboot_packages: Vec<String>,
        error: Option<String>,
    },
    UpdatesInstallProgress {
        session_id: u64,
        chunk: String,
        finished: bool,
        is_error: bool,
    },
    DirListed {
        session_id: u64,
        path: String,
        entries: Vec<RemoteDirEntry>,
        error: Option<String>,
    },
    FileLoaded {
        session_id: u64,
        path: String,
        content: String,
        tag: Option<String>,
        error: Option<String>,
    },
    FileWatchUpdate {
        session_id: u64,
        path: String,
        summary: String,
    },
    FileSaved {
        session_id: u64,
        path: String,
        new_tag: Option<String>,
        error: Option<String>,
    },
    TerminalOpened {
        session_id: u64,
        tab_id: u64,
        pid: Option<i64>,
    },
    TerminalOutput {
        session_id: u64,
        tab_id: u64,
        bytes: Vec<u8>,
    },
    TerminalClosed {
        session_id: u64,
        tab_id: u64,
        exit_status: Option<i64>,
        message: Option<String>,
    },
    SuperuserStateChanged {
        session_id: u64,
        state: SuperuserState,
    },
    SuperuserPromptRequested {
        session_id: u64,
        prompt: SuperuserPrompt,
    },
    SuperuserResult {
        session_id: u64,
        message: String,
        is_error: bool,
    },
    AuthorizePrompt {
        session_id: u64,
        challenge: AuthorizeChallenge,
    },
    SshHostKeyPrompt {
        session_id: u64,
        prompt: SshHostKeyPrompt,
    },
    PluginsDiscovered {
        session_id: u64,
        plugins: Vec<DiscoveredPlugin>,
        error: Option<String>,
    },
    PluginProxyReady {
        session_id: u64,
        url: String,
        error: Option<String>,
    },
    PluginPtyOpened {
        session_id: u64,
        package: String,
        pid: Option<i64>,
    },
    PluginPtyOutput {
        session_id: u64,
        bytes: Vec<u8>,
    },
    PluginPtyClosed {
        session_id: u64,
        exit_status: Option<i64>,
        message: Option<String>,
    },
    ProcessesUpdated {
        session_id: u64,
        rows: Vec<ProcessRow>,
        error: Option<String>,
    },
    TailscalePluginUpdated {
        session_id: u64,
        state: TailscalePluginState,
    },
    TailscaleDiscovered {
        hosts: Result<Vec<crate::profiles::TailscaleHost>, String>,
    },
    #[cfg(not(feature = "store"))]
    AppUpdateChecked {
        manual: bool,
        result: Result<crate::updater::AppUpdateStatus, String>,
    },
    #[cfg(not(feature = "store"))]
    AppUpdateInstalled {
        version: String,
        result: Result<crate::updater::InstallTarget, String>,
    },
}

pub struct TerminalTabState {
    pub id: u64,
    pub title: String,
    pub terminal: TerminalEmulator,
    pub open: bool,
    pub pid: Option<i64>,
    pub shell_choice: usize,
}

impl TerminalTabState {
    pub fn new(id: u64, cols: u16, rows: u16) -> Self {
        Self {
            id,
            title: format!("Shell {id}"),
            terminal: TerminalEmulator::new(rows, cols),
            open: false,
            pid: None,
            shell_choice: 0,
        }
    }
}

/// Complete per-host UI state kept for the Host Switcher.
pub struct HostSessionState {
    pub id: u64,
    pub profile: ConnectionProfile,
    pub phase: ConnectionPhase,
    pub active_tab: ViewTab,
    pub server_info: Option<ServerInfo>,
    pub superuser: SuperuserState,
    pub pending_auth: Option<PendingAuthModal>,
    pub auth_input: String,
    pub pending_confirm: Option<ConfirmAction>,
    pub status_banner: Option<(String, bool)>,

    // Overview + Hardware Info + Modals
    pub overview: SystemOverviewData,
    pub overview_subview: OverviewSubView,
    pub overview_loading: bool,
    pub hardware: HardwareInfoData,
    pub show_hostname_dialog: bool,
    pub edit_pretty_hostname: String,
    pub edit_static_hostname: String,
    pub show_timezone_dialog: bool,
    pub edit_timezone: String,

    // Systemd
    pub units: Vec<SystemdUnitRow>,
    pub units_version: u64,
    pub unit_filter_cache: UnitFilterCache,
    pub unit_search: String,
    pub unit_state_filter: UnitStateFilter,
    pub unit_type_filter: UnitTypeFilter,
    pub selected_unit: Option<String>,
    pub unit_detail: Option<SystemdUnitDetail>,
    pub systemd_loading: bool,

    // Journal logs
    pub journal_entries: Vec<JournalEntry>,
    pub journal_version: u64,
    pub journal_filter_cache: JournalFilterCache,
    pub journal_streaming: bool,
    pub journal_follow: bool,
    pub journal_range: JournalTimeRange,
    pub journal_unit_filter: String,
    pub journal_search: String,
    pub journal_priority_max: u8,
    pub selected_journal_idx: Option<usize>,

    // Storage & Networking
    pub mounts: Vec<MountInfo>,
    pub block_devices: Vec<BlockDeviceInfo>,
    pub selected_block_idx: Option<usize>,
    pub fstab_entries: Vec<FstabEntry>,
    pub lvm_volumes: Vec<LvmVolumeInfo>,
    pub md_arrays: Vec<MdRaidArrayInfo>,
    pub storage_logs: Vec<JournalEntry>,
    pub storage_subtab: StorageSubTab,
    pub mount_source_input: String,
    pub mount_target_input: String,
    pub mount_options_input: String,
    pub interfaces: Vec<NetInterfaceInfo>,
    pub selected_iface: Option<String>,
    pub routes: Vec<NetRouteInfo>,
    pub sockets: Vec<ListeningSocketInfo>,
    pub firewall: FirewallStatus,
    pub network_logs: Vec<JournalEntry>,
    pub network_subtab: NetworkSubTab,
    pub net_rates: HashMap<String, (f64, f64)>,
    pub net_iface_rx_history: HashMap<String, VecDeque<f32>>,
    pub net_iface_tx_history: HashMap<String, VecDeque<f32>>,
    pub net_edit_iface: Option<String>,
    pub net_edit_manual: bool,
    pub net_edit_addr: String,
    pub net_edit_gateway: String,
    pub net_edit_dns: String,
    pub fw_rule_spec: String,
    pub fw_rule_allow: bool,
    pub storage_loading: bool,

    // Accounts
    pub accounts: Vec<UserAccountInfo>,
    pub accounts_loading: bool,
    pub accounts_error: Option<String>,
    pub selected_account: Option<String>,
    pub show_create_user_dialog: bool,
    pub draft_new_username: String,
    pub draft_new_fullname: String,
    pub draft_new_password: String,
    pub draft_new_admin: bool,
    pub show_passwd_dialog: bool,
    pub draft_passwd_target: String,
    pub draft_passwd_value: String,
    pub draft_ssh_key_input: String,

    // Updates
    pub updates: UpdatesState,

    // Files (`fslist1`/`fsread1`/`fswatch1`/`fsreplace1`)
    pub dir_path: String,
    pub dir_entries: Vec<RemoteDirEntry>,
    pub dir_loading: bool,
    pub dir_filter: String,
    pub show_hidden_files: bool,
    pub file_path_input: String,
    pub file_content: String,
    pub file_tag: Option<String>,
    pub file_watch_status: String,
    pub file_dirty: bool,
    pub new_file_name: String,
    pub file_selected_path: String,
    pub file_rename_to: String,
    pub file_chmod_input: String,
    pub file_transfer_local_path: String,

    // Terminal (multi-tab + bottom dockable drawer)
    pub terminal_tabs: Vec<TerminalTabState>,
    pub active_terminal_tab: usize,
    pub next_terminal_tab_id: u64,
    pub terminal_font_size: f32,
    pub terminal_drawer_open: bool,
    pub terminal_drawer_height: f32,

    // Plugins / Ecosystem Hub
    pub plugins: Vec<DiscoveredPlugin>,
    pub plugins_loading: bool,
    pub plugins_filter: String,
    pub plugins_mode: PluginFilterMode,
    pub selected_plugin: Option<String>,
    pub plugin_proxy_url: Option<String>,
    pub plugin_pty: TerminalEmulator,
    pub plugin_pty_open: bool,
    pub plugin_pty_pkg: Option<String>,
    pub plugin_pty_pid: Option<i64>,
    pub processes: Vec<ProcessRow>,
    pub processes_filter: String,
    pub processes_sort: ProcessSortKey,
    pub processes_sort_asc: bool,
    pub processes_paused: bool,
    pub processes_updated: String,
    pub processes_error: Option<String>,
    pub selected_pid: Option<u32>,
    pub tailscale_plugin: TailscalePluginState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageSubTab {
    Overview,
    Drives,
    LvmAndRaid,
    FstabAndNfs,
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkSubTab {
    Interfaces,
    RoutesAndPorts,
    Firewall,
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitStateFilter {
    All,
    Active,
    Failed,
    Inactive,
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitTypeFilter {
    All,
    Service,
    Socket,
    Timer,
    Target,
    Path,
}

impl HostSessionState {
    pub fn new(
        id: u64,
        profile: ConnectionProfile,
        initial_tab: ViewTab,
        initial_unit: Option<String>,
    ) -> Self {
        Self {
            id,
            profile,
            phase: ConnectionPhase::Connecting,
            active_tab: initial_tab,
            server_info: None,
            superuser: SuperuserState::default(),
            pending_auth: None,
            auth_input: String::new(),
            pending_confirm: None,
            status_banner: None,
            overview: SystemOverviewData::default(),
            overview_subview: OverviewSubView::Summary,
            overview_loading: false,
            hardware: HardwareInfoData::default(),
            show_hostname_dialog: false,
            edit_pretty_hostname: String::new(),
            edit_static_hostname: String::new(),
            show_timezone_dialog: false,
            edit_timezone: String::new(),
            units: Vec::new(),
            units_version: 0,
            unit_filter_cache: UnitFilterCache::default(),
            unit_search: String::new(),
            unit_state_filter: UnitStateFilter::All,
            unit_type_filter: UnitTypeFilter::Service,
            selected_unit: initial_unit.clone(),
            unit_detail: None,
            systemd_loading: false,
            journal_entries: Vec::new(),
            journal_version: 0,
            journal_filter_cache: JournalFilterCache::default(),
            journal_streaming: false,
            journal_follow: true,
            journal_range: JournalTimeRange::LiveTail,
            journal_unit_filter: initial_unit.unwrap_or_default(),
            journal_search: String::new(),
            journal_priority_max: 7,
            selected_journal_idx: None,
            mounts: Vec::new(),
            block_devices: Vec::new(),
            selected_block_idx: None,
            fstab_entries: Vec::new(),
            lvm_volumes: Vec::new(),
            md_arrays: Vec::new(),
            storage_logs: Vec::new(),
            storage_subtab: StorageSubTab::Overview,
            mount_source_input: String::new(),
            mount_target_input: "/mnt/data".to_owned(),
            mount_options_input: String::new(),
            interfaces: Vec::new(),
            selected_iface: None,
            routes: Vec::new(),
            sockets: Vec::new(),
            firewall: FirewallStatus::default(),
            network_logs: Vec::new(),
            network_subtab: NetworkSubTab::Interfaces,
            net_rates: HashMap::new(),
            net_iface_rx_history: HashMap::new(),
            net_iface_tx_history: HashMap::new(),
            net_edit_iface: None,
            net_edit_manual: false,
            net_edit_addr: String::new(),
            net_edit_gateway: String::new(),
            net_edit_dns: String::new(),
            fw_rule_spec: String::new(),
            fw_rule_allow: true,
            storage_loading: false,
            accounts: Vec::new(),
            accounts_loading: false,
            accounts_error: None,
            selected_account: None,
            show_create_user_dialog: false,
            draft_new_username: String::new(),
            draft_new_fullname: String::new(),
            draft_new_password: String::new(),
            draft_new_admin: false,
            show_passwd_dialog: false,
            draft_passwd_target: String::new(),
            draft_passwd_value: String::new(),
            draft_ssh_key_input: String::new(),
            updates: UpdatesState::default(),
            dir_path: "/etc/cockpit".to_owned(),
            dir_entries: Vec::new(),
            dir_loading: false,
            dir_filter: String::new(),
            show_hidden_files: false,
            file_path_input: "/etc/os-release".to_owned(),
            file_content: String::new(),
            file_tag: None,
            file_watch_status: String::new(),
            file_dirty: false,
            new_file_name: String::new(),
            file_selected_path: String::new(),
            file_rename_to: String::new(),
            file_chmod_input: String::new(),
            file_transfer_local_path: String::new(),
            terminal_tabs: vec![TerminalTabState::new(1, 80, 24)],
            active_terminal_tab: 0,
            next_terminal_tab_id: 2,
            terminal_font_size: 13.5,
            terminal_drawer_open: false,
            terminal_drawer_height: 240.0,
            plugins: Vec::new(),
            plugins_loading: false,
            plugins_filter: String::new(),
            plugins_mode: PluginFilterMode::CustomOnly,
            selected_plugin: None,
            plugin_proxy_url: None,
            plugin_pty: TerminalEmulator::new(24, 80),
            plugin_pty_open: false,
            plugin_pty_pkg: None,
            plugin_pty_pid: None,
            processes: Vec::new(),
            processes_filter: String::new(),
            processes_sort: ProcessSortKey::Cpu,
            processes_sort_asc: false,
            processes_paused: false,
            processes_updated: String::new(),
            processes_error: None,
            selected_pid: None,
            tailscale_plugin: TailscalePluginState::default(),
        }
    }

    pub fn display_name(&self) -> &str {
        if !self.overview.hostname.is_empty() {
            &self.overview.hostname
        } else if !self.profile.name.is_empty() {
            &self.profile.name
        } else {
            &self.profile.id
        }
    }

    pub fn failed_unit_count(&self) -> usize {
        self.units
            .iter()
            .filter(|u| u.active_state == "failed")
            .count()
    }

    pub fn active_terminal(&self) -> Option<&TerminalTabState> {
        self.terminal_tabs.get(self.active_terminal_tab)
    }

    pub fn active_terminal_mut(&mut self) -> Option<&mut TerminalTabState> {
        if self.terminal_tabs.is_empty() {
            let id = self.next_terminal_tab_id;
            self.next_terminal_tab_id += 1;
            self.terminal_tabs.push(TerminalTabState::new(id, 80, 24));
            self.active_terminal_tab = 0;
        } else if self.active_terminal_tab >= self.terminal_tabs.len() {
            self.active_terminal_tab = 0;
        }
        self.terminal_tabs.get_mut(self.active_terminal_tab)
    }

    pub fn add_terminal_tab(&mut self) -> &mut TerminalTabState {
        let id = self.next_terminal_tab_id;
        self.next_terminal_tab_id += 1;
        self.terminal_tabs.push(TerminalTabState::new(id, 80, 24));
        self.active_terminal_tab = self.terminal_tabs.len() - 1;
        &mut self.terminal_tabs[self.active_terminal_tab]
    }

    pub fn find_terminal_mut(&mut self, tab_id: u64) -> Option<&mut TerminalTabState> {
        self.terminal_tabs.iter_mut().find(|t| t.id == tab_id)
    }
}
