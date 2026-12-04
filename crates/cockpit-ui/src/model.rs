use std::collections::{BTreeMap, HashMap, VecDeque};

use clap::ValueEnum;
use cockpit_proto::{AuthorizeChallenge, ServerInfo, SuperuserPrompt, SuperuserState};

use crate::profiles::ConnectionProfile;
use crate::terminal::TerminalEmulator;
use crate::widgets::NavIcon;

/// Primary navigation tabs inside an active Cockpit session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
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

#[derive(Debug, Clone, Default)]
pub struct FirewallStatus {
    pub backend: String,
    pub active: Option<bool>,
    pub summary: String,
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

#[derive(Debug, Clone, Default)]
pub struct RagHealthInfo {
    pub ok: bool,
    pub chunks: u64,
    pub chunk_version: u64,
    pub chat_model: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct RagChatTurn {
    pub question: String,
    pub answer: String,
    pub sources: Vec<String>,
    pub is_error: bool,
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

#[derive(Debug, Clone, Default)]
pub struct HangarPluginState {
    pub loading: bool,
    pub admin_required: bool,
    pub version: String,
    pub repo_files: Vec<String>,
    pub job_files: Vec<String>,
    pub timers: Vec<(String, String, String)>,
    pub logbook_tail: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ExternalPluginStatus {
    Loading,
    Monitor {
        fail2ban: Vec<(String, u64, String)>,
        reboot_required: bool,
        reboot_packages: Vec<String>,
        disk_pct: f64,
        disk_free_gb: f64,
        alerts_note: String,
    },
    Caddy {
        instances: Vec<CaddyInstanceStatus>,
    },
    DockerMap {
        hosts: Vec<DockerHostStatus>,
    },
    HomelabCatalog {
        hosts: Vec<HomelabHostStatus>,
    },
    Topology {
        read_at: String,
        endpoints: Vec<TopologyEndpointStatus>,
        interfaces: Vec<TopologyInterfaceStatus>,
    },
    EbbwaterApi {
        health_json: String,
        triage_quiet: Option<bool>,
        triage_checked_at: String,
        prefilter_hits: Vec<(String, String)>,
        raw_summary: String,
    },
    Fleet {
        raw_summary: String,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct CaddyInstanceStatus {
    pub name: String,
    pub status: String,
    pub caddyfile: String,
    pub sites: Vec<CaddySiteStatus>,
}

#[derive(Debug, Clone)]
pub struct CaddySiteStatus {
    pub domain: String,
    pub upstream: String,
    pub cert_expiry: String,
    pub cert_days: i64,
}

#[derive(Debug, Clone)]
pub struct DockerHostStatus {
    pub name: String,
    pub ip: String,
    pub htype: String,
    pub error: Option<String>,
    pub containers: Vec<DockerContainerStatus>,
}

#[derive(Debug, Clone)]
pub struct DockerContainerStatus {
    pub name: String,
    pub image: String,
    pub status: String,
    pub ports: String,
    pub up: bool,
}

#[derive(Debug, Clone)]
pub struct HomelabHostStatus {
    pub name: String,
    pub ip: String,
    pub services: Vec<HomelabServiceStatus>,
}

#[derive(Debug, Clone)]
pub struct HomelabServiceStatus {
    pub name: String,
    pub port: u16,
    pub desc: String,
    pub up: bool,
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TopologyEndpointStatus {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub url: String,
    pub healthy: bool,
    pub latency_ms: u64,
    pub tool_count: u64,
    pub desc: String,
}

#[derive(Debug, Clone)]
pub struct TopologyInterfaceStatus {
    pub name: String,
    pub role: String,
    pub url: String,
    pub healthy: bool,
    pub latency_ms: u64,
    pub detail: String,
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
pub enum PendingAuthModal {
    Superuser(SuperuserPrompt),
    Authorize(AuthorizeChallenge),
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    Reboot,
    PowerOff,
    UnmountFilesystem { mountpoint: String },
    KillProcess { pid: u32, cmd: String, sig: String },
    DeleteUser { username: String },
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
    UnmountPath {
        session_id: u64,
        mountpoint: String,
    },
    SetInterfaceState {
        session_id: u64,
        ifname: String,
        up: bool,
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
    OpenTerminal {
        session_id: u64,
        cols: u16,
        rows: u16,
        shell: Option<String>,
    },
    TerminalInput {
        session_id: u64,
        data: Vec<u8>,
    },
    TerminalResize {
        session_id: u64,
        cols: u16,
        rows: u16,
    },
    CloseTerminal {
        session_id: u64,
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
    RagHealth {
        session_id: u64,
    },
    RagAsk {
        session_id: u64,
        question: String,
    },
    RefreshTailscalePlugin {
        session_id: u64,
    },
    TailscaleServiceAction {
        session_id: u64,
        action: UnitAction,
    },
    RefreshHangarPlugin {
        session_id: u64,
    },
    RefreshExternalPluginStatus {
        session_id: u64,
        package: String,
    },
    DiscoverTailscale,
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
        pid: Option<i64>,
    },
    TerminalOutput {
        session_id: u64,
        bytes: Vec<u8>,
    },
    TerminalClosed {
        session_id: u64,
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
    RagHealthUpdated {
        session_id: u64,
        health: Result<RagHealthInfo, String>,
    },
    RagAnswerReceived {
        session_id: u64,
        turn: RagChatTurn,
    },
    TailscalePluginUpdated {
        session_id: u64,
        state: TailscalePluginState,
    },
    HangarPluginUpdated {
        session_id: u64,
        state: HangarPluginState,
    },
    ExternalPluginStatusUpdated {
        session_id: u64,
        package: String,
        status: ExternalPluginStatus,
    },
    TailscaleDiscovered {
        hosts: Result<Vec<crate::profiles::TailscaleHost>, String>,
    },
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
    pub storage_logs: Vec<JournalEntry>,
    pub storage_subtab: StorageSubTab,
    pub interfaces: Vec<NetInterfaceInfo>,
    pub selected_iface: Option<String>,
    pub routes: Vec<NetRouteInfo>,
    pub sockets: Vec<ListeningSocketInfo>,
    pub firewall: FirewallStatus,
    pub network_logs: Vec<JournalEntry>,
    pub network_subtab: NetworkSubTab,
    pub net_rates: HashMap<String, (f64, f64)>,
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

    // Terminal
    pub terminal: TerminalEmulator,
    pub terminal_open: bool,
    pub terminal_pid: Option<i64>,
    pub terminal_font_size: f32,
    pub terminal_shell_choice: usize,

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
    pub rag_health: Option<RagHealthInfo>,
    pub rag_status_msg: String,
    pub rag_messages: Vec<RagChatTurn>,
    pub rag_input: String,
    pub rag_busy: bool,
    pub tailscale_plugin: TailscalePluginState,
    pub hangar_plugin: HangarPluginState,
    pub external_plugin_status: BTreeMap<String, ExternalPluginStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageSubTab {
    Overview,
    Drives,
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
            storage_logs: Vec::new(),
            storage_subtab: StorageSubTab::Overview,
            interfaces: Vec::new(),
            selected_iface: None,
            routes: Vec::new(),
            sockets: Vec::new(),
            firewall: FirewallStatus::default(),
            network_logs: Vec::new(),
            network_subtab: NetworkSubTab::Interfaces,
            net_rates: HashMap::new(),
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
            terminal: TerminalEmulator::new(24, 80),
            terminal_open: false,
            terminal_pid: None,
            terminal_font_size: 13.5,
            terminal_shell_choice: 0,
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
            rag_health: None,
            rag_status_msg: "Click Connect / Refresh to check RAG service".to_owned(),
            rag_messages: Vec::new(),
            rag_input: String::new(),
            rag_busy: false,
            tailscale_plugin: TailscalePluginState::default(),
            hangar_plugin: HangarPluginState::default(),
            external_plugin_status: BTreeMap::new(),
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
}
