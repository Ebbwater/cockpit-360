use std::collections::VecDeque;
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};
use tokio::sync::mpsc::UnboundedSender;

use crate::backend::spawn_backend;
use crate::cli::LaunchTarget;
use crate::model::{
    ConfirmAction, ConnectionPhase, HostSessionState, PendingAuthModal, PluginKind,
    SshHostKeyDecision, UiCommand, UiEvent, ViewTab,
};
use crate::profiles::{
    ConnectionProfile, SavedSessionEntry, SavedSessionState, TailscaleHost, TransportKind,
    UiPreferences, load_saved_profiles, load_saved_sessions, load_ui_preferences, save_profiles,
    save_sessions, save_ui_preferences, upsert_profile,
};
use crate::secrets;
use crate::settings::{SettingsInput, SettingsState, SettingsTab, render_settings_window};
use crate::theme::{
    CockpitPalette, StatusTone, ThemeId, apply_theme, clamp_text_scale, clamp_ui_scale,
};
#[cfg(not(feature = "store"))]
use crate::updater::{AppUpdateStatus, cleanup_stale_old_binary, relaunch_current_app};
use crate::updater::{CURRENT_VERSION, InstallTarget, detect_install_target};
use crate::views;
use crate::widgets::{
    SplitConfig, badge_chip, card_frame, danger_button, draw_cockpit360_logo, draw_nav_icon,
    draw_status_dot, paint_hairline, primary_button, responsive_split, sidebar_toggle_button,
};

const MAX_METRIC_SAMPLES: usize = 120;

/// Top-level `eframe` application state for the standalone Cockpit 360 desktop client.
pub struct CockpitApp {
    cmd_tx: UnboundedSender<UiCommand>,
    event_rx: std_mpsc::Receiver<UiEvent>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,

    theme_id: ThemeId,
    last_dark_theme: ThemeId,
    last_light_theme: ThemeId,
    text_scale: f32,
    ui_scale: f32,
    pending_ui_scale: Option<f32>,
    applied_style_key: Option<(ThemeId, u32)>,
    palette: CockpitPalette,

    sessions: Vec<HostSessionState>,
    active_session_id: Option<u64>,
    next_session_id: u64,

    // Connection Manager state
    show_connect_dialog: bool,
    profiles: Vec<ConnectionProfile>,
    editing_profile_id: Option<String>,
    draft_transport: TransportKind,
    draft_name: String,
    draft_ssh_target: String,
    draft_ssh_port: String,
    draft_ssh_key: String,
    draft_ssh_pass: String,
    draft_use_native_ssh: bool,
    draft_ws_url: String,
    draft_ws_user: String,
    draft_ws_pass: String,
    draft_accept_invalid_certs: bool,
    draft_remember_password: bool,
    draft_ebbtop_enabled: bool,
    draft_ebbtop_url: String,
    draft_ebbtop_token: String,
    draft_ebbtop_read_only: bool,
    draft_save_profile: bool,
    focus_ws_password: bool,

    // Startup session persistence
    persist_sessions: bool,
    restore_on_startup: bool,

    // Tailscale auto-discovery
    tailscale_hosts: Vec<TailscaleHost>,
    tailscale_loading: bool,
    tailscale_error: Option<String>,
    draft_tailscale_user: String,

    // Global Search / Command Palette (Ctrl+K)
    show_command_palette: bool,
    command_palette_bring_to_front: bool,
    command_query: String,
    sidebar_open: bool,
    terminal_font_size: f32,

    // Periodic refresh timers
    last_overview_poll: Instant,
    last_process_poll: Instant,
    terminal_focused: bool,

    // Settings & App self-updater
    settings: SettingsState,
    #[cfg(not(feature = "store"))]
    auto_check_updates: bool,
    #[cfg(not(feature = "store"))]
    app_update_status: AppUpdateStatus,
    install_target: InstallTarget,
    fixture_mode: bool,
}

impl CockpitApp {
    /// Creates a new `CockpitApp`, optionally immediately initiating a connection from CLI/URI args,
    /// or restoring the last open host sessions if no CLI target was passed.
    pub fn new(launch: Option<LaunchTarget>) -> Self {
        Self::new_with_mode(launch, true, false)
    }

    /// Creates a new `CockpitApp` without loading/saving `session.json` (used by tests).
    pub fn new_without_restore(launch: Option<LaunchTarget>) -> Self {
        Self::new_with_mode(launch, false, false)
    }

    /// Creates an isolated `CockpitApp` with no disk reads/writes or live Tailscale discovery.
    #[doc(hidden)]
    pub fn new_isolated_fixture() -> Self {
        Self::new_with_mode(None, false, true)
    }

    fn new_with_mode(
        launch: Option<LaunchTarget>,
        allow_session_persistence: bool,
        fixture_mode: bool,
    ) -> Self {
        #[cfg(not(feature = "store"))]
        if !fixture_mode {
            cleanup_stale_old_binary();
        }
        let (event_tx, event_rx) = std_mpsc::channel();
        let repaint_ctx = Arc::new(Mutex::new(None));
        let cmd_tx = spawn_backend(event_tx, Arc::clone(&repaint_ctx));
        let profiles = if fixture_mode {
            Vec::new()
        } else {
            load_saved_profiles()
        };
        let saved_sessions = if allow_session_persistence {
            load_saved_sessions()
        } else {
            SavedSessionState::default()
        };
        let prefs = if allow_session_persistence {
            load_ui_preferences()
        } else {
            UiPreferences::default()
        };
        let initial_theme = prefs.resolved_theme();
        let last_dark_theme = if initial_theme.is_dark() {
            initial_theme
        } else {
            prefs.last_dark_theme
        };
        let last_light_theme = if !initial_theme.is_dark() {
            initial_theme
        } else {
            prefs.last_light_theme
        };
        let text_scale = clamp_text_scale(prefs.text_scale);
        let ui_scale = clamp_ui_scale(prefs.ui_scale);
        #[cfg(not(feature = "store"))]
        let auto_check_updates = prefs.auto_check_updates;
        let install_target = detect_install_target();

        let mut app = Self {
            cmd_tx,
            event_rx,
            repaint_ctx,
            theme_id: initial_theme,
            last_dark_theme,
            last_light_theme,
            text_scale,
            ui_scale,
            pending_ui_scale: Some(ui_scale),
            applied_style_key: None,
            palette: CockpitPalette::for_theme(initial_theme, text_scale),
            sessions: Vec::new(),
            active_session_id: None,
            next_session_id: 1,
            show_connect_dialog: launch.is_none(),
            profiles,
            editing_profile_id: None,
            draft_transport: TransportKind::Ssh,
            draft_name: String::new(),
            draft_ssh_target: String::new(),
            draft_ssh_port: String::new(),
            draft_ssh_key: String::new(),
            draft_ssh_pass: String::new(),
            draft_use_native_ssh: false,
            draft_ws_url: "wss://localhost:9090".to_owned(),
            draft_ws_user: String::new(),
            draft_ws_pass: String::new(),
            draft_accept_invalid_certs: false,
            draft_remember_password: true,
            draft_ebbtop_enabled: false,
            draft_ebbtop_url: String::new(),
            draft_ebbtop_token: String::new(),
            draft_ebbtop_read_only: false,
            draft_save_profile: true,
            focus_ws_password: false,
            persist_sessions: allow_session_persistence,
            restore_on_startup: saved_sessions.restore_on_startup,
            tailscale_hosts: Vec::new(),
            tailscale_loading: !fixture_mode,
            tailscale_error: None,
            draft_tailscale_user: String::new(),
            show_command_palette: false,
            command_palette_bring_to_front: false,
            command_query: String::new(),
            sidebar_open: prefs.sidebar_open,
            terminal_font_size: prefs.terminal_font_size,
            last_overview_poll: Instant::now(),
            last_process_poll: Instant::now(),
            terminal_focused: false,
            settings: SettingsState::new(ui_scale),
            #[cfg(not(feature = "store"))]
            auto_check_updates,
            #[cfg(not(feature = "store"))]
            app_update_status: AppUpdateStatus::Idle,
            install_target,
            fixture_mode,
        };

        if !fixture_mode {
            let _ = app.cmd_tx.send(UiCommand::DiscoverTailscale);
        }
        #[cfg(not(feature = "store"))]
        if !fixture_mode
            && app.auto_check_updates
            && !cfg!(test)
            && std::env::var_os("COCKPIT360_NO_UPDATE_CHECK").is_none()
        {
            app.app_update_status = AppUpdateStatus::Checking;
            let _ = app.cmd_tx.send(UiCommand::CheckAppUpdate { manual: false });
        }

        if let Some(target) = launch {
            app.start_connection(
                target.profile,
                target.password,
                target.initial_view.unwrap_or(ViewTab::Overview),
                target.initial_unit,
            );
        } else if allow_session_persistence
            && saved_sessions.restore_on_startup
            && !saved_sessions.entries.is_empty()
        {
            let mut restored_ids = Vec::with_capacity(saved_sessions.entries.len());
            for entry in saved_sessions.entries {
                let id = app.start_connection_inner(
                    entry.profile,
                    None,
                    entry.active_tab,
                    entry.selected_unit,
                    false,
                );
                restored_ids.push(id);
            }
            if let Some(&active_id) = restored_ids
                .get(saved_sessions.active_index)
                .or_else(|| restored_ids.first())
            {
                app.active_session_id = Some(active_id);
            }
            app.persist_open_sessions();
        }

        app
    }

    /// Starts a new host session tab and triggers the async connection in `cockpit-transport`.
    pub fn start_connection(
        &mut self,
        profile: ConnectionProfile,
        password: Option<String>,
        initial_tab: ViewTab,
        initial_unit: Option<String>,
    ) -> u64 {
        self.start_connection_inner(profile, password, initial_tab, initial_unit, true)
    }

    fn start_connection_inner(
        &mut self,
        profile: ConnectionProfile,
        password: Option<String>,
        initial_tab: ViewTab,
        initial_unit: Option<String>,
        persist: bool,
    ) -> u64 {
        let id = self.next_session_id;
        self.next_session_id += 1;

        let mut state = HostSessionState::new(id, profile.clone(), initial_tab, initial_unit);
        state.terminal_font_size = self.terminal_font_size;
        self.sessions.push(state);
        self.active_session_id = Some(id);
        self.show_connect_dialog = false;

        let _ = self.cmd_tx.send(UiCommand::Connect {
            session_id: id,
            profile,
            password,
        });
        if persist {
            self.persist_open_sessions();
        }
        id
    }

    fn persist_open_sessions(&self) {
        if !self.persist_sessions {
            return;
        }
        let entries: Vec<SavedSessionEntry> = self
            .sessions
            .iter()
            .map(|s| SavedSessionEntry {
                profile: s.profile.clone(),
                active_tab: s.active_tab,
                selected_unit: s.selected_unit.clone(),
            })
            .collect();
        let active_index = self
            .active_session_id
            .and_then(|aid| self.sessions.iter().position(|s| s.id == aid))
            .unwrap_or(0);
        save_sessions(&SavedSessionState {
            restore_on_startup: self.restore_on_startup,
            active_index,
            entries,
        });
    }

    fn persist_preferences(&self) {
        if !self.persist_sessions {
            return;
        }
        save_ui_preferences(&UiPreferences {
            theme: Some(self.theme_id),
            dark_mode: self.theme_id.is_dark(),
            last_dark_theme: self.last_dark_theme,
            last_light_theme: self.last_light_theme,
            sidebar_open: self.sidebar_open,
            text_scale: self.text_scale,
            ui_scale: self.ui_scale,
            terminal_font_size: self.terminal_font_size,
            #[cfg(not(feature = "store"))]
            auto_check_updates: self.auto_check_updates,
            #[cfg(feature = "store")]
            auto_check_updates: true,
        });
    }

    fn set_theme(&mut self, theme_id: ThemeId) {
        self.theme_id = theme_id;
        if theme_id.is_dark() {
            self.last_dark_theme = theme_id;
        } else {
            self.last_light_theme = theme_id;
        }
        self.persist_preferences();
    }

    fn toggle_light_dark_theme(&mut self) {
        let next = if self.theme_id.is_dark() {
            self.theme_id
                .paired_sibling()
                .filter(|t| !t.is_dark())
                .unwrap_or(self.last_light_theme)
        } else {
            self.theme_id
                .paired_sibling()
                .filter(|t| t.is_dark())
                .unwrap_or(self.last_dark_theme)
        };
        self.set_theme(next);
    }

    fn open_settings(&mut self, tab: SettingsTab) {
        self.settings.open_on(tab, self.ui_scale);
    }

    fn open_updates_in_settings(&mut self) {
        self.open_settings(SettingsTab::Updates);
        #[cfg(not(feature = "store"))]
        if matches!(
            self.app_update_status,
            AppUpdateStatus::Idle | AppUpdateStatus::Error(_)
        ) {
            self.app_update_status = AppUpdateStatus::Checking;
            let _ = self.cmd_tx.send(UiCommand::CheckAppUpdate { manual: true });
        }
    }

    fn load_profile_into_draft(&mut self, profile: &ConnectionProfile) {
        self.draft_transport = profile.transport;
        self.draft_name = profile.name.clone();
        self.draft_ssh_target = profile.ssh_target.clone();
        self.draft_ssh_port = profile.ssh_port.map(|p| p.to_string()).unwrap_or_default();
        self.draft_ssh_key = profile.ssh_identity_file.clone();
        self.draft_ssh_pass.clear();
        self.draft_use_native_ssh = profile.use_native_ssh;
        self.draft_ws_url = if profile.ws_url.is_empty() {
            "wss://localhost:9090".to_owned()
        } else {
            profile.ws_url.clone()
        };
        self.draft_ws_user = profile.ws_username.clone();
        self.draft_ws_pass.clear();
        self.draft_accept_invalid_certs = profile.accept_invalid_certs;
        self.draft_remember_password = profile.remember_password;
        self.draft_ebbtop_enabled = profile.ebbtop_enabled;
        self.draft_ebbtop_url = profile.ebbtop_url.clone();
        self.draft_ebbtop_token.clear();
        self.draft_ebbtop_read_only = profile.ebbtop_scope == ebbtop_core::client::Scope::ReadOnly;
        self.draft_save_profile = true;
    }

    fn build_draft_profile(&self) -> ConnectionProfile {
        let mut p = match self.draft_transport {
            TransportKind::Ssh => {
                let target = self.draft_ssh_target.trim().to_owned();
                let name = if self.draft_name.trim().is_empty() {
                    target.clone()
                } else {
                    self.draft_name.trim().to_owned()
                };
                let mut p = ConnectionProfile::new_ssh(
                    name,
                    target,
                    self.draft_ssh_port.trim().parse().ok(),
                );
                p.ssh_identity_file = self.draft_ssh_key.trim().to_owned();
                p.use_native_ssh = self.draft_use_native_ssh;
                p.remember_password = self.draft_remember_password;
                p
            }
            TransportKind::WebSocket => {
                let url = self.draft_ws_url.trim().to_owned();
                let name = if self.draft_name.trim().is_empty() {
                    url.clone()
                } else {
                    self.draft_name.trim().to_owned()
                };
                let mut p = ConnectionProfile::new_ws(
                    name,
                    url,
                    self.draft_ws_user.trim(),
                    self.draft_accept_invalid_certs,
                );
                p.remember_password = self.draft_remember_password;
                p
            }
            TransportKind::Local => {
                let name = if self.draft_name.trim().is_empty() {
                    "Localhost".to_owned()
                } else {
                    self.draft_name.trim().to_owned()
                };
                ConnectionProfile::new_local(name)
            }
        };
        p.ebbtop_enabled = self.draft_ebbtop_enabled;
        p.ebbtop_url = self.draft_ebbtop_url.trim().to_owned();
        p.ebbtop_scope = if self.draft_ebbtop_read_only {
            ebbtop_core::client::Scope::ReadOnly
        } else {
            ebbtop_core::client::Scope::Full
        };
        p
    }

    fn draft_password_for(&self, transport: TransportKind) -> Option<String> {
        let raw = match transport {
            TransportKind::Ssh => &self.draft_ssh_pass,
            TransportKind::WebSocket => &self.draft_ws_pass,
            TransportKind::Local => return None,
        };
        (!raw.is_empty()).then(|| raw.clone())
    }

    /// Populates a pre-built host session for isolated headless UI tests and screenshots.
    #[doc(hidden)]
    pub fn set_fixture_session(&mut self, mut session: HostSessionState) {
        let id = if session.id == 0 {
            self.next_session_id
        } else {
            session.id
        };
        self.next_session_id = self.next_session_id.max(id + 1);
        session.id = id;
        self.sessions.retain(|existing| existing.id != id);
        self.sessions.push(session);
        self.active_session_id = Some(id);
        self.show_connect_dialog = false;
        self.settings.open = false;
    }

    /// Populates saved connection profiles and Tailscale peers for isolated fixture mode.
    #[doc(hidden)]
    pub fn set_fixture_profiles(
        &mut self,
        profiles: Vec<ConnectionProfile>,
        tailscale_hosts: Vec<TailscaleHost>,
    ) {
        self.profiles = profiles;
        self.tailscale_hosts = tailscale_hosts;
        self.tailscale_loading = false;
        self.tailscale_error = None;
    }

    /// Configures theme and Settings dialog state for isolated UI fixtures.
    #[doc(hidden)]
    pub fn set_fixture_settings(&mut self, open: bool, tab: SettingsTab) {
        self.settings.open = open;
        self.settings.bring_to_front = open;
        self.settings.active_tab = tab;
    }

    /// Configures Quick Jump palette visibility and query for isolated UI fixtures.
    #[doc(hidden)]
    pub fn set_fixture_quick_jump(&mut self, open: bool, query: &str) {
        self.show_command_palette = open;
        self.command_palette_bring_to_front = open;
        self.command_query = query.to_owned();
    }

    /// Switches the active theme and refreshes the derived palette in fixture mode.
    #[doc(hidden)]
    pub fn set_fixture_theme(&mut self, theme: ThemeId) {
        self.set_theme(theme);
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                UiEvent::TailscaleDiscovered { hosts } => {
                    if self.fixture_mode {
                        continue;
                    }
                    self.tailscale_loading = false;
                    match hosts {
                        Ok(list) => {
                            self.tailscale_hosts = list;
                            self.tailscale_error = None;
                        }
                        Err(err) => {
                            self.tailscale_error = Some(err);
                        }
                    }
                }
                UiEvent::Connected {
                    session_id,
                    server_info,
                    superuser,
                } => {
                    let mut auto_journal = None;
                    let mut auto_select_unit = None;
                    let mut auto_open_term = false;
                    let mut auto_refresh_storage = false;
                    let mut auto_accounts = false;
                    let mut auto_files = None;

                    if let Some(s) = self.find_session_mut(session_id) {
                        s.phase = ConnectionPhase::Connected;
                        s.server_info = Some(server_info);
                        s.superuser = superuser;
                        s.status_banner = None;
                        s.plugins_loading = true;
                        match s.active_tab {
                            ViewTab::Logs => {
                                auto_journal = Some((
                                    non_empty_opt(&s.journal_unit_filter),
                                    s.journal_priority_max,
                                    s.journal_range,
                                ));
                            }
                            ViewTab::Systemd => {
                                if let Some(u) = s.selected_unit.clone() {
                                    auto_select_unit = Some(u);
                                }
                            }
                            ViewTab::Terminal => auto_open_term = true,
                            ViewTab::Storage | ViewTab::Network => auto_refresh_storage = true,
                            ViewTab::Accounts => auto_accounts = true,
                            ViewTab::Files => {
                                auto_files = Some((s.dir_path.clone(), s.file_path_input.clone()))
                            }
                            _ => {}
                        }
                    }

                    if let Some((unit_filter, prio, range)) = auto_journal {
                        let _ = self.cmd_tx.send(UiCommand::StartJournal {
                            session_id,
                            unit_filter,
                            priority_max: Some(prio),
                            range,
                            lines: 400,
                        });
                    }
                    if let Some(u) = auto_select_unit {
                        let _ = self.cmd_tx.send(UiCommand::SelectSystemdUnit {
                            session_id,
                            unit_name: u,
                            unit_path: String::new(),
                        });
                    }
                    if auto_open_term {
                        let tab_id = self
                            .find_session_mut(session_id)
                            .and_then(|s| s.active_terminal())
                            .map(|t| t.id)
                            .unwrap_or(1);
                        let _ = self.cmd_tx.send(UiCommand::OpenTerminal {
                            session_id,
                            tab_id,
                            cols: 80,
                            rows: 24,
                            shell: None,
                        });
                    }
                    if auto_refresh_storage {
                        let _ = self
                            .cmd_tx
                            .send(UiCommand::RefreshStorageAndNet { session_id });
                    }
                    if auto_accounts {
                        let _ = self.cmd_tx.send(UiCommand::RefreshAccounts { session_id });
                    }
                    if let Some((dir, file)) = auto_files {
                        let _ = self.cmd_tx.send(UiCommand::ListDir {
                            session_id,
                            path: dir,
                        });
                        let _ = self.cmd_tx.send(UiCommand::ReadFile {
                            session_id,
                            path: file,
                        });
                    }
                }
                UiEvent::ConnectionError { session_id, error } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.phase = ConnectionPhase::Failed(error.clone());
                        s.status_banner = Some((error, true));
                    }
                }
                UiEvent::Disconnected { session_id, reason } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.phase = ConnectionPhase::Disconnected(reason.clone());
                        s.journal_streaming = false;
                        for tab in &mut s.terminal_tabs {
                            tab.open = false;
                            tab.pid = None;
                        }
                        s.plugin_pty_open = false;
                        s.status_banner = Some((reason, true));
                    }
                }
                UiEvent::OverviewUpdated {
                    session_id,
                    overview,
                } => {
                    let overview = *overview;
                    if let Some(s) = self.find_session_mut(session_id) {
                        if !overview.hostname.is_empty() {
                            s.overview.hostname = overview.hostname;
                            s.overview.pretty_hostname = overview.pretty_hostname;
                            s.overview.static_hostname = overview.static_hostname;
                            s.overview.kernel = overview.kernel;
                            s.overview.architecture = overview.architecture;
                            s.overview.virtualization = overview.virtualization;
                            s.overview.system_state = overview.system_state;
                            s.overview.systemd_version = overview.systemd_version;
                            s.overview.hardware_vendor = overview.hardware_vendor;
                            s.overview.hardware_model = overview.hardware_model;
                            s.overview.hardware_serial = overview.hardware_serial;
                            s.overview.chassis = overview.chassis;
                            s.overview.machine_id = overview.machine_id;
                            s.overview.bios_version = overview.bios_version;
                            s.overview.timezone = overview.timezone;
                            s.overview.ntp_enabled = overview.ntp_enabled;
                            s.overview.ntp_synchronized = overview.ntp_synchronized;
                            s.overview.cpu_model = overview.cpu_model;
                            if overview.mem_total_bytes > 0 {
                                s.overview.mem_total_bytes = overview.mem_total_bytes;
                            }
                            if overview.swap_total_bytes > 0 {
                                s.overview.swap_total_bytes = overview.swap_total_bytes;
                            }
                            if s.overview.mem_used_bytes == 0 {
                                s.overview.mem_used_bytes = overview.mem_used_bytes;
                            }
                            if s.overview.mem_cached_bytes == 0 {
                                s.overview.mem_cached_bytes = overview.mem_cached_bytes;
                            }
                            if s.overview.swap_used_bytes == 0 {
                                s.overview.swap_used_bytes = overview.swap_used_bytes;
                            }
                        }
                        s.overview.uptime_secs = overview.uptime_secs;
                        s.overview.load_1 = overview.load_1;
                        s.overview.load_5 = overview.load_5;
                        s.overview.load_15 = overview.load_15;
                        s.overview.reboot_required = overview.reboot_required;
                        if !overview.reboot_packages.is_empty() {
                            s.overview.reboot_packages = overview.reboot_packages;
                        }
                        s.overview_loading = false;
                    }
                }
                UiEvent::HardwareInfoUpdated { session_id, info } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.hardware = info;
                    }
                }
                UiEvent::MetricsTick {
                    session_id,
                    cpu_pct,
                    cpu_user_pct,
                    cpu_sys_pct,
                    cpu_iowait_pct,
                    cpu_per_core,
                    cpu_cores,
                    mem_used,
                    mem_cached,
                    swap_used,
                    disk_read_bps,
                    disk_write_bps,
                    net_rates,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.overview.cpu_cores = cpu_cores;
                        s.overview.cpu_user_pct = cpu_user_pct;
                        s.overview.cpu_sys_pct = cpu_sys_pct;
                        s.overview.cpu_iowait_pct = cpu_iowait_pct;
                        if !cpu_per_core.is_empty() {
                            s.overview.cpu_per_core = cpu_per_core;
                        }
                        if let Some(pct) = cpu_pct {
                            s.overview.cpu_usage_pct = Some(pct);
                            push_sample(&mut s.overview.cpu_history, pct);
                            push_sample(&mut s.overview.cpu_user_history, cpu_user_pct);
                            push_sample(&mut s.overview.cpu_sys_history, cpu_sys_pct);
                            push_sample(&mut s.overview.cpu_iowait_history, cpu_iowait_pct);
                        }
                        if let Some(m) = mem_used {
                            s.overview.mem_used_bytes = m;
                            push_sample(
                                &mut s.overview.mem_used_mib_history,
                                m as f32 / (1024.0 * 1024.0),
                            );
                        }
                        if let Some(c) = mem_cached {
                            s.overview.mem_cached_bytes = c;
                            push_sample(
                                &mut s.overview.mem_cached_mib_history,
                                c as f32 / (1024.0 * 1024.0),
                            );
                        }
                        if let Some(sw) = swap_used {
                            s.overview.swap_used_bytes = sw;
                            push_sample(
                                &mut s.overview.swap_used_mib_history,
                                sw as f32 / (1024.0 * 1024.0),
                            );
                        }
                        if let Some(r) = disk_read_bps {
                            s.overview.disk_read_bps = r;
                            push_sample(&mut s.overview.disk_read_history, r as f32);
                        }
                        if let Some(w) = disk_write_bps {
                            s.overview.disk_write_bps = w;
                            push_sample(&mut s.overview.disk_write_history, w as f32);
                        }
                        if !net_rates.is_empty() {
                            let mut total_rx = 0.0f64;
                            let mut total_tx = 0.0f64;
                            for (name, &(rx, tx)) in &net_rates {
                                push_sample(
                                    s.net_iface_rx_history.entry(name.clone()).or_default(),
                                    rx as f32,
                                );
                                push_sample(
                                    s.net_iface_tx_history.entry(name.clone()).or_default(),
                                    tx as f32,
                                );
                                if name != "lo" {
                                    total_rx += rx;
                                    total_tx += tx;
                                }
                            }
                            s.overview.net_rx_total_bps = total_rx;
                            s.overview.net_tx_total_bps = total_tx;
                            push_sample(&mut s.overview.net_rx_history, total_rx as f32);
                            push_sample(&mut s.overview.net_tx_history, total_tx as f32);

                            for iface in &mut s.interfaces {
                                if let Some(&(rx, tx)) = net_rates.get(&iface.name) {
                                    iface.rx_bytes_per_sec = rx;
                                    iface.tx_bytes_per_sec = tx;
                                }
                            }
                            s.net_rates = net_rates;
                        }
                    }
                }
                UiEvent::SystemdUnitsUpdated { session_id, units } => {
                    let mut to_select = None;
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.units = units;
                        s.units_version = s.units_version.wrapping_add(1);
                        s.systemd_loading = false;
                        if let Some(selected) = s.selected_unit.as_deref()
                            && s.unit_detail.is_none()
                            && let Some(row) = s.units.iter().find(|r| r.name == selected)
                        {
                            to_select = Some((row.name.clone(), row.unit_path.clone()));
                        }
                    }
                    if let Some((unit_name, unit_path)) = to_select {
                        let _ = self.cmd_tx.send(UiCommand::SelectSystemdUnit {
                            session_id,
                            unit_name,
                            unit_path,
                        });
                    }
                }
                UiEvent::SystemdUnitDetail { session_id, detail } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.unit_detail = Some(*detail);
                    }
                }
                UiEvent::ActionResult {
                    session_id,
                    message,
                    is_error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.status_banner = Some((message, is_error));
                    }
                }
                UiEvent::JournalEntries {
                    session_id,
                    entries,
                    reset,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        if reset {
                            s.journal_entries.clear();
                            s.journal_clear_all_selection();
                            s.journal_streaming =
                                s.journal_range == crate::model::JournalTimeRange::LiveTail;
                        }
                        s.journal_entries.extend(entries);
                        const MAX_JOURNAL: usize = 5000;
                        if s.journal_entries.len() > MAX_JOURNAL {
                            let excess = s.journal_entries.len() - MAX_JOURNAL;
                            s.journal_entries.drain(..excess);
                            s.journal_on_entries_drained(excess);
                        }
                        s.journal_version = s.journal_version.wrapping_add(1);
                    }
                }
                UiEvent::JournalStopped { session_id, reason } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.journal_streaming = false;
                        if let Some(r) = reason {
                            s.status_banner = Some((r, true));
                        }
                    }
                }
                UiEvent::StorageAndNetUpdated {
                    session_id,
                    mounts,
                    block_devices,
                    fstab,
                    lvm_volumes,
                    md_arrays,
                    storage_logs,
                    interfaces,
                    routes,
                    sockets,
                    firewall,
                    network_logs,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.mounts = mounts;
                        s.block_devices = block_devices;
                        s.fstab_entries = fstab;
                        s.lvm_volumes = lvm_volumes;
                        s.md_arrays = md_arrays;
                        s.storage_logs = storage_logs;
                        s.interfaces = interfaces;
                        s.routes = routes;
                        s.sockets = sockets;
                        s.firewall = firewall;
                        s.network_logs = network_logs;
                        s.storage_loading = false;
                        if s.selected_iface.is_none()
                            && let Some(first) = s.interfaces.first()
                        {
                            s.selected_iface = Some(first.name.clone());
                        }
                    }
                }
                UiEvent::AccountsUpdated {
                    session_id,
                    accounts,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.accounts_loading = false;
                        s.accounts_error = error;
                        s.accounts = accounts;
                        if s.selected_account.is_none()
                            && let Some(first) = s.accounts.first()
                        {
                            s.selected_account = Some(first.username.clone());
                        }
                    }
                }
                UiEvent::UpdatesUpdated {
                    session_id,
                    backend,
                    updates,
                    reboot_required,
                    reboot_packages,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.updates.loading = false;
                        s.updates.checking = false;
                        s.updates.backend = backend;
                        s.updates.updates = updates;
                        s.updates.error = error;
                        s.overview.reboot_required = reboot_required;
                        s.overview.reboot_packages = reboot_packages;
                    }
                }
                UiEvent::UpdatesInstallProgress {
                    session_id,
                    chunk,
                    finished,
                    is_error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.updates.install_log.push_str(&chunk);
                        if finished {
                            s.updates.installing = false;
                            if is_error {
                                s.status_banner =
                                    Some(("Package upgrade encountered errors".into(), true));
                            }
                        }
                    }
                }
                UiEvent::DirListed {
                    session_id,
                    path,
                    entries,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.dir_loading = false;
                        if let Some(err) = error {
                            s.status_banner = Some((format!("{path}: {err}"), true));
                        } else {
                            s.dir_path = path;
                            s.dir_entries = entries;
                        }
                    }
                }
                UiEvent::FileLoaded {
                    session_id,
                    path,
                    content,
                    tag,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        if let Some(err) = error {
                            s.status_banner = Some((format!("{path}: {err}"), true));
                        } else {
                            s.file_path_input = path;
                            s.file_content = content;
                            s.file_tag = tag;
                            s.file_dirty = false;
                        }
                    }
                }
                UiEvent::FileWatchUpdate {
                    session_id,
                    path,
                    summary,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.file_watch_status = format!("{path}: {summary}");
                    }
                }
                UiEvent::FileSaved {
                    session_id,
                    path,
                    new_tag,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        if let Some(err) = error {
                            s.status_banner = Some((format!("Save failed ({path}): {err}"), true));
                        } else {
                            s.file_tag = new_tag;
                            s.file_dirty = false;
                            s.status_banner = Some((format!("Saved {path}"), false));
                        }
                    }
                }
                UiEvent::TerminalOpened {
                    session_id,
                    tab_id,
                    pid,
                } => {
                    if let Some(s) = self.find_session_mut(session_id)
                        && let Some(tab) = s.find_terminal_mut(tab_id)
                    {
                        tab.terminal.reset();
                        tab.open = true;
                        tab.pid = pid;
                    }
                }
                UiEvent::TerminalOutput {
                    session_id,
                    tab_id,
                    bytes,
                } => {
                    if let Some(s) = self.find_session_mut(session_id)
                        && let Some(tab) = s.find_terminal_mut(tab_id)
                    {
                        tab.terminal.process_bytes(&bytes);
                    }
                }
                UiEvent::TerminalClosed {
                    session_id,
                    tab_id,
                    exit_status,
                    message,
                } => {
                    if let Some(s) = self.find_session_mut(session_id)
                        && let Some(tab) = s.find_terminal_mut(tab_id)
                    {
                        tab.open = false;
                        tab.pid = None;
                        if let Some(m) = message {
                            tab.terminal
                                .process_bytes(format!("\r\n[session closed: {m}]\r\n").as_bytes());
                        } else if let Some(code) = exit_status {
                            tab.terminal.process_bytes(
                                format!("\r\n[process exited: {code}]\r\n").as_bytes(),
                            );
                        }
                    }
                }
                UiEvent::SuperuserStateChanged { session_id, state } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.superuser = state;
                    }
                }
                UiEvent::SuperuserPromptRequested { session_id, prompt } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.auth_input = prompt.default_value.clone();
                        s.pending_auth = Some(PendingAuthModal::Superuser(prompt));
                    }
                }
                UiEvent::SuperuserResult {
                    session_id,
                    message,
                    is_error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.pending_auth = None;
                        s.auth_input.clear();
                        s.status_banner = Some((message, is_error));
                    }
                }
                UiEvent::AuthorizePrompt {
                    session_id,
                    challenge,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.auth_input.clear();
                        s.pending_auth = Some(PendingAuthModal::Authorize(challenge));
                    }
                }
                UiEvent::SshHostKeyPrompt { session_id, prompt } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.auth_input.clear();
                        s.pending_auth = Some(PendingAuthModal::SshHostKey(prompt));
                    }
                }
                UiEvent::PluginsDiscovered {
                    session_id,
                    plugins,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.plugins_loading = false;
                        if !plugins.is_empty() {
                            s.plugins = plugins;
                        } else if let Some(err) = error {
                            s.status_banner = Some((format!("Plugin discovery: {err}"), true));
                        }
                    }
                }
                UiEvent::PluginProxyReady {
                    session_id,
                    url,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        if let Some(err) = error {
                            s.status_banner = Some((err, true));
                        } else {
                            s.plugin_proxy_url = Some(url);
                        }
                    }
                }
                UiEvent::PluginPtyOpened {
                    session_id,
                    package,
                    pid,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.plugin_pty.reset();
                        s.plugin_pty_open = true;
                        s.plugin_pty_pkg = Some(package);
                        s.plugin_pty_pid = pid;
                    }
                }
                UiEvent::PluginPtyOutput { session_id, bytes } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.plugin_pty.process_bytes(&bytes);
                    }
                }
                UiEvent::PluginPtyClosed {
                    session_id,
                    exit_status,
                    message,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.plugin_pty_open = false;
                        s.plugin_pty_pid = None;
                        if let Some(m) = message {
                            s.plugin_pty
                                .process_bytes(format!("\r\n[closed: {m}]\r\n").as_bytes());
                        } else if let Some(code) = exit_status {
                            s.plugin_pty
                                .process_bytes(format!("\r\n[exited: {code}]\r\n").as_bytes());
                        }
                    }
                }
                UiEvent::ProcessesUpdated {
                    session_id,
                    rows,
                    error,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.processes = rows;
                        s.processes_error = error;
                        s.processes_updated = "live".into();
                    }
                }
                UiEvent::TailscalePluginUpdated { session_id, state } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.tailscale_plugin = state;
                    }
                }
                UiEvent::ZfsUpdated { session_id, state } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.zfs_plugin = state;
                    }
                }
                UiEvent::EbbtopEvent { session_id, ev } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.ebbtop.apply(ev);
                        // apply() may clear a vanished selection; re-sync the
                        // shared detail-pid atomic with the surviving selection.
                        if let Some(cfg) = &s.ebbtop_config {
                            let pid = s.ebbtop.selected_pid;
                            s.ebbtop.select(pid, cfg);
                        }
                    }
                }
                UiEvent::EbbtopConfigReady { session_id, config } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.ebbtop_config = Some(config);
                    }
                }
                #[cfg(not(feature = "store"))]
                UiEvent::EbbtopInstallLine {
                    session_id,
                    line,
                    finished,
                    is_error: _,
                } => {
                    if let Some(s) = self.find_session_mut(session_id) {
                        s.ebbtop_install_running = !finished;
                        s.ebbtop_install_lines.push(line);
                        if s.ebbtop_install_lines.len() > 500 {
                            let excess = s.ebbtop_install_lines.len() - 500;
                            s.ebbtop_install_lines.drain(..excess);
                        }
                    }
                }
                #[cfg(not(feature = "store"))]
                UiEvent::AppUpdateChecked { manual, result } => {
                    self.app_update_status = match result {
                        Ok(status) => status,
                        Err(err) => {
                            if manual {
                                AppUpdateStatus::Error(err)
                            } else {
                                AppUpdateStatus::Idle
                            }
                        }
                    };
                }
                #[cfg(not(feature = "store"))]
                UiEvent::AppUpdateInstalled { version, result } => {
                    self.app_update_status = match result {
                        Ok(target) => AppUpdateStatus::Installed { version, target },
                        Err(err) => AppUpdateStatus::Error(err),
                    };
                }
            }
        }
    }

    fn find_session_mut(&mut self, id: u64) -> Option<&mut HostSessionState> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    fn poll_active_host(&mut self, ctx: &egui::Context) {
        if self.fixture_mode {
            return;
        }
        if let Some(id) = self.active_session_id
            && let Some(s) = self.sessions.iter().find(|s| s.id == id)
            && s.phase == ConnectionPhase::Connected
        {
            if self.last_overview_poll.elapsed() >= Duration::from_secs(2) {
                self.last_overview_poll = Instant::now();
                match s.active_tab {
                    ViewTab::Overview => {
                        let _ = self
                            .cmd_tx
                            .send(UiCommand::RefreshOverview { session_id: id });
                    }
                    ViewTab::Storage | ViewTab::Network => {
                        let _ = self
                            .cmd_tx
                            .send(UiCommand::RefreshStorageAndNet { session_id: id });
                    }
                    _ => {}
                }
            }
            if self.last_process_poll.elapsed() >= Duration::from_secs(3) {
                self.last_process_poll = Instant::now();
                if s.active_tab == ViewTab::Metrics
                    || (s.active_tab == ViewTab::Plugins
                        && s.selected_plugin.as_deref() == Some("processes")
                        && !s.processes_paused)
                {
                    let _ = self
                        .cmd_tx
                        .send(UiCommand::RefreshProcesses { session_id: id });
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        let mut toggle_drawer = false;
        let drawer_open = self
            .active_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .is_some_and(|s| s.phase == ConnectionPhase::Connected && s.terminal_drawer_open);
        let masthead_frame = Frame::new()
            .fill(self.palette.masthead_bg)
            .stroke(Stroke::new(1.0, self.palette.border))
            .inner_margin(Margin::symmetric(12, 7));

        let top_resp = egui::Panel::top("top_host_switcher")
            .frame(masthead_frame)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.active_session_id.is_some()
                        && sidebar_toggle_button(ui, &self.palette, self.sidebar_open).clicked()
                    {
                        self.sidebar_open = !self.sidebar_open;
                        self.persist_preferences();
                    }

                    // Brand mark (Cockpit 360 orbital icon + title)
                    draw_cockpit360_logo(ui, 22.0);
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Cockpit 360")
                            .size(self.palette.pt(16.0))
                            .strong()
                            .color(self.palette.masthead_text),
                    );
                    badge_chip(ui, &self.palette, "NATIVE", StatusTone::Accent);
                    ui.separator();

                    let mut close_id: Option<u64> = None;
                    let mut switch_id: Option<u64> = None;

                    for session in &self.sessions {
                        let is_active = self.active_session_id == Some(session.id);
                        let dot_color = match &session.phase {
                            ConnectionPhase::Connected => self.palette.success,
                            ConnectionPhase::Connecting => self.palette.warning,
                            ConnectionPhase::Failed(_) | ConnectionPhase::Disconnected(_) => {
                                self.palette.danger
                            }
                        };
                        let tab_bg = if is_active {
                            self.palette.masthead_surface
                        } else {
                            Color32::TRANSPARENT
                        };
                        Frame::new()
                            .fill(tab_bg)
                            .stroke(Stroke::new(
                                1.0,
                                if is_active {
                                    self.palette.accent
                                } else {
                                    self.palette.masthead_border
                                },
                            ))
                            .corner_radius(6.0)
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    draw_status_dot(ui, dot_color);
                                    let label = format!(
                                        "[{}] {}",
                                        session.profile.transport.label(),
                                        session.display_name()
                                    );
                                    if ui
                                        .selectable_label(
                                            is_active,
                                            RichText::new(label).color(self.palette.masthead_text),
                                        )
                                        .clicked()
                                    {
                                        switch_id = Some(session.id);
                                    }
                                    if ui
                                        .small_button("x")
                                        .on_hover_text("Disconnect & close tab")
                                        .clicked()
                                    {
                                        close_id = Some(session.id);
                                    }
                                });
                            });
                    }

                    if let Some(id) = switch_id {
                        self.active_session_id = Some(id);
                        self.persist_open_sessions();
                    }
                    if let Some(id) = close_id {
                        let _ = self.cmd_tx.send(UiCommand::Disconnect { session_id: id });
                        self.sessions.retain(|s| s.id != id);
                        if self.active_session_id == Some(id) {
                            self.active_session_id = self.sessions.first().map(|s| s.id);
                        }
                        if self.sessions.is_empty() {
                            self.show_connect_dialog = true;
                        }
                        self.persist_open_sessions();
                    }

                    if ui.button("+ Connect Host").clicked() {
                        self.show_connect_dialog = true;
                    }

                    let min_right_w = if self.active_session_id.is_some() {
                        600.0
                    } else {
                        420.0
                    } * self.palette.text_scale.max(1.0);
                    let mut show_controls = |ui: &mut egui::Ui| {
                        if let Some(id) = self.active_session_id
                            && self
                                .sessions
                                .iter()
                                .any(|s| s.id == id && s.phase == ConnectionPhase::Connected)
                            && ui
                                .selectable_label(
                                    drawer_open,
                                    RichText::new("Drawer").color(self.palette.masthead_text),
                                )
                                .on_hover_text("Toggle dockable bottom terminal (Ctrl+`)")
                                .clicked()
                        {
                            toggle_drawer = true;
                        }
                        #[cfg(not(feature = "store"))]
                        let (upd_label, upd_color, upd_tip) = match &self.app_update_status {
                            AppUpdateStatus::Available(rel) => (
                                format!("Update v{}", rel.version),
                                self.palette.accent,
                                "Open version & app updater in Settings",
                            ),
                            AppUpdateStatus::Installed { version, .. } => (
                                format!("Restart v{version}"),
                                self.palette.success,
                                "Open version & app updater in Settings",
                            ),
                            _ => (
                                format!("v{CURRENT_VERSION}"),
                                self.palette.masthead_muted,
                                "Open version & app updater in Settings",
                            ),
                        };
                        #[cfg(feature = "store")]
                        let (upd_label, upd_color, upd_tip) = (
                            format!("v{CURRENT_VERSION}"),
                            self.palette.masthead_muted,
                            "Open version & build info in Settings",
                        );
                        if ui
                            .small_button(RichText::new(upd_label).color(upd_color).strong())
                            .on_hover_text(upd_tip)
                            .clicked()
                        {
                            self.open_updates_in_settings();
                        }

                        if ui
                            .small_button("Settings")
                            .on_hover_text("Open Cockpit 360 Settings (Ctrl+,)")
                            .clicked()
                        {
                            self.open_settings(SettingsTab::Themes);
                        }

                        let theme_label = if self.theme_id.is_dark() {
                            "Light Theme"
                        } else {
                            "Dark Theme"
                        };
                        if ui
                            .small_button(theme_label)
                            .on_hover_text("Switch between Dark and Light theme")
                            .clicked()
                        {
                            self.toggle_light_dark_theme();
                        }

                        if ui
                            .button("Search (Ctrl+K)")
                            .on_hover_text("Quick jump to any page, service, or plugin")
                            .clicked()
                        {
                            self.show_command_palette = true;
                            self.command_palette_bring_to_front = true;
                            self.command_query.clear();
                        }

                        if let Some(id) = self.active_session_id
                            && let Some(s) = self.sessions.iter().find(|s| s.id == id)
                            && s.phase == ConnectionPhase::Connected
                        {
                            let elevated =
                                !s.superuser.current.is_empty() && s.superuser.current != "none";
                            if elevated {
                                if ui
                                    .button(
                                        RichText::new(format!("Admin ({})", s.superuser.current))
                                            .color(self.palette.warning)
                                            .strong(),
                                    )
                                    .on_hover_text("Click to drop administrative privileges")
                                    .clicked()
                                {
                                    let _ =
                                        self.cmd_tx.send(UiCommand::ElevateStop { session_id: id });
                                }
                            } else if !s.superuser.bridges.is_empty()
                                && ui
                                    .button("Limited Access (Elevate)")
                                    .on_hover_text("Elevate via Polkit / sudo on cockpit-bridge")
                                    .clicked()
                            {
                                let _ = self.cmd_tx.send(UiCommand::ElevateStart {
                                    session_id: id,
                                    method: "any".into(),
                                });
                            }
                        }
                    };

                    if ui.available_size_before_wrap().x >= min_right_w {
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), show_controls);
                    } else {
                        show_controls(ui);
                    }
                });
            });

        if toggle_drawer {
            self.toggle_terminal_drawer();
        }

        let vp = ui.ctx().viewport_rect();
        egui::Rect::from_min_max(
            egui::pos2(vp.left(), top_resp.response.rect.bottom()),
            vp.max,
        )
    }

    fn toggle_terminal_drawer(&mut self) {
        let Some(id) = self.active_session_id else {
            return;
        };
        let mut open_cmd: Option<UiCommand> = None;
        if let Some(s) = self.find_session_mut(id)
            && s.phase == ConnectionPhase::Connected
        {
            s.terminal_drawer_open = !s.terminal_drawer_open;
            if s.terminal_drawer_open
                && let Some(tab) = s.active_terminal_mut()
                && !tab.open
            {
                let (cols, rows) = tab.terminal.size();
                open_cmd = Some(UiCommand::OpenTerminal {
                    session_id: id,
                    tab_id: tab.id,
                    cols,
                    rows,
                    shell: None,
                });
            }
        }
        if let Some(cmd) = open_cmd {
            let _ = self.cmd_tx.send(cmd);
        }
    }

    fn render_connect_modal(&mut self, ctx: &egui::Context, bounds: egui::Rect) {
        let mut open = self.show_connect_dialog;
        let mut trigger_connect: Option<(ConnectionProfile, Option<String>, bool)> = None;
        let mut save_only_profile: Option<(ConnectionProfile, Option<String>)> = None;
        let mut edit_profile: Option<ConnectionProfile> = None;
        let mut cancel_edit = false;
        let mut delete_profile_id: Option<String> = None;

        let safe_bounds = if bounds.height() >= 240.0 {
            bounds
        } else {
            ctx.viewport_rect()
        };
        let max_w = (safe_bounds.width() - 20.0).max(300.0);
        let max_h = (safe_bounds.height() - 16.0).max(220.0);
        let def_w = 760.0f32.min(max_w);
        let def_h = 500.0f32.min(max_h);

        egui::Window::new("Connect to Linux Cockpit Host")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([def_w, def_h])
            .default_pos(safe_bounds.center() - Vec2::new(def_w * 0.5, def_h * 0.5))
            .min_size([640.0f32.min(max_w), 340.0f32.min(max_h)])
            .max_size([max_w, max_h])
            .constrain_to(safe_bounds.shrink(6.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("connect_modal_outer")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        responsive_split(
                            ui,
                            SplitConfig::new("connect_modal_split")
                                .breakpoint(580.0)
                                .default_fraction(0.48)
                                .min_widths(230.0, 230.0),
                            |ui, pane| {
                            if pane == 0 {
                                ui.horizontal_wrapped(|ui| {
                                    if self.editing_profile_id.is_some() {
                                        ui.heading("Edit Connection");
                                        badge_chip(ui, &self.palette, "EDITING", StatusTone::Accent);
                                    } else {
                                        ui.heading("New Connection");
                                    }
                                });
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(
                                        &mut self.draft_transport,
                                        TransportKind::Ssh,
                                        "SSH Tunnel",
                                    );
                                    ui.selectable_value(
                                        &mut self.draft_transport,
                                        TransportKind::WebSocket,
                                        "WebSocket",
                                    );
                                    ui.selectable_value(
                                        &mut self.draft_transport,
                                        TransportKind::Local,
                                        "Local",
                                    );
                                });
                                ui.add_space(6.0);
                                paint_hairline(ui, self.palette.border);
                                ui.add_space(6.0);

                                let field_w = (ui.available_width() - 108.0).clamp(120.0, 260.0);
                                egui::Grid::new("connect_form_grid")
                                    .num_columns(2)
                                    .spacing([10.0, 8.0])
                                    .show(ui, |ui| {
                                        let lbl = ui.label("Label:");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.draft_name)
                                                .desired_width(field_w)
                                                .hint_text("Optional profile name"),
                                        )
                                        .labelled_by(lbl.id);
                                        ui.end_row();

                                        match self.draft_transport {
                                            TransportKind::Ssh => {
                                                let target_lbl = ui.label("SSH Target:");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ssh_target,
                                                    )
                                                    .desired_width(field_w)
                                                    .hint_text("user@host or ~/.ssh/config alias"),
                                                )
                                                .labelled_by(target_lbl.id);
                                                ui.end_row();

                                                let port_lbl = ui.label("Port (opt):");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ssh_port,
                                                    )
                                                    .desired_width(field_w)
                                                    .hint_text("22"),
                                                )
                                                .labelled_by(port_lbl.id);
                                                ui.end_row();

                                                let key_lbl = ui.label("Identity (opt):");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ssh_key,
                                                    )
                                                    .desired_width(field_w)
                                                    .hint_text("~/.ssh/id_ed25519"),
                                                )
                                                .labelled_by(key_lbl.id);
                                                ui.end_row();

                                                let pass_lbl = ui.label("Password (opt):");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ssh_pass,
                                                    )
                                                    .password(true)
                                                    .desired_width(field_w)
                                                    .hint_text("optional SSH password"),
                                                )
                                                .labelled_by(pass_lbl.id);
                                                ui.end_row();

                                            }
                                            TransportKind::WebSocket => {
                                                let url_lbl = ui.label("URL:");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ws_url,
                                                    )
                                                    .desired_width(field_w)
                                                    .hint_text("wss://host:9090 or ws://..."),
                                                )
                                                .labelled_by(url_lbl.id);
                                                ui.end_row();

                                                let user_lbl = ui.label("Username:");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ws_user,
                                                    )
                                                    .desired_width(field_w),
                                                )
                                                .labelled_by(user_lbl.id);
                                                ui.end_row();

                                                let pass_lbl = ui.label("Password:");
                                                let pass_resp = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.draft_ws_pass,
                                                    )
                                                    .password(true)
                                                    .desired_width(field_w)
                                                    .hint_text("required for Basic / login"),
                                                )
                                                .labelled_by(pass_lbl.id);
                                                if self.focus_ws_password {
                                                    pass_resp.request_focus();
                                                    self.focus_ws_password = false;
                                                }
                                                ui.end_row();

                                            }
                                            TransportKind::Local => {
                                                ui.label("Command:");
                                                ui.monospace("cockpit-bridge (direct stdio)");
                                                ui.end_row();
                                            }
                                        }
                                    });

                                ui.add_space(6.0);
                                let pw_label = secrets::password_checkbox_label(
                                    secrets::fallback_credentials_present(),
                                );
                                match self.draft_transport {
                                    TransportKind::Ssh => {
                                        ui.checkbox(
                                            &mut self.draft_use_native_ssh,
                                            "Use built-in Rust SSH (bypass system ssh)",
                                        );
                                        ui.checkbox(&mut self.draft_remember_password, pw_label);
                                    }
                                    TransportKind::WebSocket => {
                                        ui.checkbox(
                                            &mut self.draft_accept_invalid_certs,
                                            "Accept self-signed TLS certs",
                                        );
                                        ui.checkbox(&mut self.draft_remember_password, pw_label);
                                    }
                                    TransportKind::Local => {}
                                }
                                ui.add_space(2.0);
                                ui.checkbox(&mut self.draft_save_profile, "Save to profiles");
                                ui.add_space(6.0);
                                ui.checkbox(
                                    &mut self.draft_ebbtop_enabled,
                                    "EbbTop agent monitoring (native processes/metrics)",
                                );
                                if self.draft_ebbtop_enabled {
                                    ui.horizontal(|ui| {
                                        ui.label("EbbTop URL:");
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.draft_ebbtop_url,
                                            )
                                            .desired_width(field_w)
                                            .hint_text("ws://host:45976/ws (blank = derive)"),
                                        )
                                        .accessible_name("EbbTop agent URL");
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("EbbTop token:");
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.draft_ebbtop_token,
                                            )
                                            .password(true)
                                            .desired_width(field_w)
                                            .hint_text("from ~/services/ebbtop-agent/ebbtop.token"),
                                        )
                                        .accessible_name("EbbTop agent token");
                                    });
                                    ui.checkbox(
                                        &mut self.draft_ebbtop_read_only,
                                        "Read-only (paired) token: no process detail or kill",
                                    );
                                    ui.small(
                                        "Plain ws:// only — the token travels unencrypted; use on a private network or VPN.",
                                    );
                                }
                                ui.add_space(8.0);

                                let can_connect = match self.draft_transport {
                                    TransportKind::Ssh => !self.draft_ssh_target.trim().is_empty(),
                                    TransportKind::WebSocket => {
                                        !self.draft_ws_url.trim().is_empty()
                                    }
                                    TransportKind::Local => true,
                                };
                                ui.add_enabled_ui(can_connect, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        let connect_lbl = if self.editing_profile_id.is_some() {
                                            "Save & Connect"
                                        } else {
                                            "Connect"
                                        };
                                        if primary_button(ui, &self.palette, connect_lbl).clicked() {
                                            let profile = self.build_draft_profile();
                                            let pass = self.draft_password_for(profile.transport);
                                            trigger_connect =
                                                Some((profile, pass, self.draft_save_profile));
                                        }
                                        if self.editing_profile_id.is_some() {
                                            if ui.button("Save Profile").clicked() {
                                                let profile = self.build_draft_profile();
                                                let pass =
                                                    self.draft_password_for(profile.transport);
                                                save_only_profile = Some((profile, pass));
                                            }
                                            if ui.button("Cancel Edit").clicked() {
                                                cancel_edit = true;
                                            }
                                        }
                                    });
                                });
                            } else {
                                ui.heading("Saved Profiles");
                                ui.add_space(4.0);
                                let mut load_ws_draft: Option<ConnectionProfile> = None;
                                let ws_pass_ready = !self.draft_ws_pass.is_empty();
                                let ws_pass_val = self.draft_ws_pass.clone();
                                egui::ScrollArea::vertical()
                                    .id_salt("saved_profiles_scroll")
                                    .max_height(135.0)
                                    .show(ui, |ui| {
                                        for p in &self.profiles {
                                            ui.horizontal_wrapped(|ui| {
                                                if ui
                                                    .button(format!(
                                                        "[{}] {}",
                                                        p.transport.label(),
                                                        p.name
                                                    ))
                                                    .on_hover_text(p.display_endpoint())
                                                    .clicked()
                                                {
                                                    if p.transport == TransportKind::WebSocket
                                                        && !ws_pass_ready
                                                        && !(p.remember_password
                                                            && secrets::load_password(&p.id)
                                                                .is_some())
                                                    {
                                                        load_ws_draft = Some(p.clone());
                                                    } else {
                                                        let pass = (p.transport
                                                            == TransportKind::WebSocket
                                                            && ws_pass_ready)
                                                            .then(|| ws_pass_val.clone());
                                                        trigger_connect =
                                                            Some((p.clone(), pass, false));
                                                    }
                                                }
                                                if ui.small_button("Edit").clicked() {
                                                    edit_profile = Some(p.clone());
                                                }
                                                if ui.small_button("Del").clicked() {
                                                    delete_profile_id = Some(p.id.clone());
                                                }
                                            });
                                        }
                                    });

                                if let Some(p) = load_ws_draft {
                                    self.draft_transport = TransportKind::WebSocket;
                                    self.draft_name = p.name;
                                    self.draft_ws_url = p.ws_url;
                                    self.draft_ws_user = p.ws_username;
                                    self.draft_accept_invalid_certs = p.accept_invalid_certs;
                                    self.draft_remember_password = p.remember_password;
                                    self.focus_ws_password = true;
                                }

                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.heading("Tailscale Hosts");
                                    if ui.small_button("Refresh").clicked() {
                                        self.tailscale_loading = true;
                                        let _ = self.cmd_tx.send(UiCommand::DiscoverTailscale);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    let ts_user_lbl = ui.label("User (opt):");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.draft_tailscale_user)
                                            .desired_width(130.0)
                                            .hint_text("remote Linux user"),
                                    )
                                    .labelled_by(ts_user_lbl.id);
                                });
                                if self.tailscale_loading {
                                    ui.label("Scanning `tailscale status --json`...");
                                } else if let Some(err) = &self.tailscale_error {
                                    ui.colored_label(self.palette.text_muted, err);
                                } else {
                                    egui::ScrollArea::vertical()
                                        .id_salt("tailscale_hosts_scroll")
                                        .max_height(155.0)
                                        .show(ui, |ui| {
                                            for host in &self.tailscale_hosts {
                                                ui.horizontal_wrapped(|ui| {
                                                    let color = if host.online {
                                                        self.palette.success
                                                    } else {
                                                        self.palette.text_muted
                                                    };
                                                    draw_status_dot(ui, color);
                                                    let base_host = if host.dns_name.is_empty() {
                                                        &host.hostname
                                                    } else {
                                                        &host.dns_name
                                                    };
                                                    let ts_user = self.draft_tailscale_user.trim();
                                                    let ssh_target = if ts_user.is_empty() {
                                                        base_host.to_owned()
                                                    } else {
                                                        format!("{ts_user}@{base_host}")
                                                    };
                                                    ui.label(&host.hostname).on_hover_text(
                                                        format!(
                                                            "{} ({})",
                                                            host.tailscale_ip, host.os
                                                        ),
                                                    );
                                                    if host.os.eq_ignore_ascii_case("linux") {
                                                        if ui.small_button("SSH").clicked() {
                                                            let p = ConnectionProfile::new_ssh(
                                                                &host.hostname,
                                                                ssh_target,
                                                                None,
                                                            );
                                                            trigger_connect =
                                                                Some((p, None, false));
                                                        }
                                                        if ui.small_button("WSS").clicked() {
                                                            let url =
                                                                format!("wss://{base_host}:9090");
                                                            let p = ConnectionProfile::new_ws(
                                                                &host.hostname,
                                                                url,
                                                                ts_user,
                                                                true,
                                                            );
                                                            self.draft_transport =
                                                                TransportKind::WebSocket;
                                                            self.draft_name =
                                                                host.hostname.clone();
                                                            self.draft_ws_url = p.ws_url;
                                                            if !ts_user.is_empty() {
                                                                self.draft_ws_user =
                                                                    ts_user.to_owned();
                                                            }
                                                            self.draft_accept_invalid_certs = true;
                                                            self.focus_ws_password = true;
                                                        }
                                                    }
                                                });
                                            }
                                        });
                                }
                            }
                        });
                        ui.add_space(6.0);
                        paint_hairline(ui, self.palette.border);
                        ui.add_space(4.0);
                        let mut persist_pref_changed = false;
                        if ui
                            .checkbox(
                                &mut self.restore_on_startup,
                                "Remember & reconnect open hosts on startup",
                            )
                            .changed()
                        {
                            persist_pref_changed = true;
                        }
                        if persist_pref_changed {
                            self.persist_open_sessions();
                        }
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Cockpit 360 - Independent native desktop client for Linux Cockpit (SSH & wss://). Not affiliated with Red Hat.",
                                )
                                .small()
                                .color(self.palette.text_muted),
                            )
                            .wrap(),
                        );
                    });
            });

        self.show_connect_dialog = open;

        if cancel_edit {
            self.editing_profile_id = None;
        }
        if let Some(p) = edit_profile {
            self.editing_profile_id = Some(p.id.clone());
            self.load_profile_into_draft(&p);
        }

        if let Some(id) = delete_profile_id {
            self.profiles.retain(|p| p.id != id);
            if self.editing_profile_id.as_deref() == Some(id.as_str()) {
                self.editing_profile_id = None;
            }
            if self.persist_sessions {
                secrets::delete_password(&id);
                save_profiles(&self.profiles);
            }
        }

        if let Some((profile, password)) = save_only_profile {
            let old_id = self.editing_profile_id.take();
            if let Some(ref prev_id) = old_id
                && *prev_id != profile.id
                && self.persist_sessions
            {
                if password.is_none()
                    && profile.remember_password
                    && let Some(existing_pw) = secrets::load_password(prev_id)
                {
                    secrets::store_password(&profile.id, &existing_pw);
                }
                secrets::delete_password(prev_id);
            }
            if self.persist_sessions {
                if let Some(ref pw) = password
                    && profile.remember_password
                {
                    secrets::store_password(&profile.id, pw);
                } else if !profile.remember_password {
                    secrets::delete_password(&profile.id);
                }
            }
            if !self.draft_ebbtop_token.is_empty() {
                let token = std::mem::take(&mut self.draft_ebbtop_token);
                secrets::store_password(&secrets::ebbtop_account(&profile.id), &token);
            }
            upsert_profile(&mut self.profiles, old_id.as_deref(), profile);
            if self.persist_sessions {
                save_profiles(&self.profiles);
            }
            self.draft_ssh_pass.clear();
            self.draft_ws_pass.clear();
        }

        if let Some((profile, password, should_save)) = trigger_connect {
            if !self.draft_ebbtop_token.is_empty() {
                let token = std::mem::take(&mut self.draft_ebbtop_token);
                secrets::store_password(&secrets::ebbtop_account(&profile.id), &token);
            }
            let old_id = self.editing_profile_id.take();
            if should_save {
                upsert_profile(&mut self.profiles, old_id.as_deref(), profile.clone());
                if self.persist_sessions {
                    save_profiles(&self.profiles);
                }
            }
            self.draft_ssh_pass.clear();
            self.draft_ws_pass.clear();
            self.start_connection(profile, password, ViewTab::Overview, None);
        }
    }

    fn render_auth_modal(&mut self, ctx: &egui::Context) {
        let palette = self.palette;
        let Some(id) = self.active_session_id else {
            return;
        };
        let Some(session) = self.find_session_mut(id) else {
            return;
        };
        let Some(modal) = session.pending_auth.clone() else {
            return;
        };

        let mut submitted: Option<String> = None;
        let mut hk_decision: Option<SshHostKeyDecision> = None;
        let mut cancelled = false;

        let vp = ctx.viewport_rect();
        let max_modal_w = (vp.width() - 32.0).max(260.0);
        let max_modal_h = (vp.height() - 40.0).max(200.0);
        let input_w = 280.0f32.min((max_modal_w - 40.0).max(180.0));
        let title = if matches!(modal, PendingAuthModal::SshHostKey(_)) {
            "Verify SSH Host Key"
        } else {
            "Authentication Required"
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .max_size([max_modal_w, max_modal_h])
            .constrain_to(vp.shrink(8.0))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                match &modal {
                    PendingAuthModal::Superuser(prompt) => {
                        if !prompt.message.is_empty() {
                            ui.add(egui::Label::new(&prompt.message).wrap());
                        }
                        if !prompt.error.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&prompt.error).color(palette.danger),
                                )
                                .wrap(),
                            );
                        }
                        let label = if prompt.prompt.is_empty() {
                            "Password:"
                        } else {
                            &prompt.prompt
                        };
                        let lbl = ui.label(label);
                        let resp = ui
                            .add(
                                egui::TextEdit::singleline(&mut session.auth_input)
                                    .password(!prompt.echo)
                                    .desired_width(input_w),
                            )
                            .labelled_by(lbl.id);
                        resp.request_focus();
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            submitted = Some(session.auth_input.clone());
                        }
                    }
                    PendingAuthModal::Authorize(ch) => {
                        if let Some(msg) = &ch.message {
                            ui.add(egui::Label::new(msg).wrap());
                        }
                        let lbl = ui.label(ch.prompt.as_deref().unwrap_or("Credential:"));
                        let resp = ui
                            .add(
                                egui::TextEdit::singleline(&mut session.auth_input)
                                    .password(!ch.echo)
                                    .desired_width(input_w),
                            )
                            .labelled_by(lbl.id);
                        resp.request_focus();
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            submitted = Some(session.auth_input.clone());
                        }
                    }
                    PendingAuthModal::SshHostKey(hk) => {
                        if let Some(line) = hk.changed_line {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "WARNING: Remote host key has changed (known_hosts line {line}). Only continue if you intentionally reinstalled or re-keyed this server."
                                    ))
                                    .color(palette.danger),
                                )
                                .wrap(),
                            );
                            ui.add_space(4.0);
                        } else {
                            ui.add(
                                egui::Label::new(
                                    "The authenticity of this SSH host cannot be verified yet.",
                                )
                                .wrap(),
                            );
                            ui.add_space(4.0);
                        }
                        ui.label(format!("Host: {}:{}", hk.host, hk.port));
                        ui.label(format!("Algorithm: {}", hk.algorithm));
                        ui.monospace(&hk.fingerprint);
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if hk.changed_line.is_none() {
                                if primary_button(ui, &palette, "Trust & Save").clicked() {
                                    hk_decision = Some(SshHostKeyDecision::TrustAndSave);
                                }
                            } else if ui.button("Trust Anyway").clicked() {
                                hk_decision = Some(SshHostKeyDecision::TrustAndSave);
                            }
                            if ui.button("Accept Once").clicked() {
                                hk_decision = Some(SshHostKeyDecision::AcceptOnce);
                            }
                            if ui.button("Reject").clicked() {
                                hk_decision = Some(SshHostKeyDecision::Reject);
                            }
                        });
                    }
                }

                if !matches!(modal, PendingAuthModal::SshHostKey(_)) {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, &palette, "Authenticate").clicked() {
                            submitted = Some(session.auth_input.clone());
                        }
                        if ui.button("Cancel").clicked() {
                            cancelled = true;
                        }
                    });
                }
            });

        if let Some(decision) = hk_decision {
            session.pending_auth = None;
            session.auth_input.clear();
            if let PendingAuthModal::SshHostKey(hk) = modal {
                let _ = self.cmd_tx.send(UiCommand::RespondSshHostKey {
                    session_id: id,
                    cookie: hk.cookie,
                    decision,
                });
            }
        } else if let Some(reply) = submitted {
            session.pending_auth = None;
            session.auth_input.clear();
            match modal {
                PendingAuthModal::Superuser(_) => {
                    let _ = self.cmd_tx.send(UiCommand::ElevateAnswer {
                        session_id: id,
                        reply,
                    });
                }
                PendingAuthModal::Authorize(ch) => {
                    let _ = self.cmd_tx.send(UiCommand::RespondAuthorize {
                        session_id: id,
                        cookie: ch.cookie,
                        response: reply,
                    });
                }
                PendingAuthModal::SshHostKey(_) => {}
            }
        } else if cancelled {
            session.pending_auth = None;
            session.auth_input.clear();
            match modal {
                PendingAuthModal::Superuser(_) => {
                    let _ = self.cmd_tx.send(UiCommand::ElevateStop { session_id: id });
                }
                PendingAuthModal::Authorize(ch) => {
                    let _ = self.cmd_tx.send(UiCommand::CancelAuthorize {
                        session_id: id,
                        cookie: ch.cookie,
                    });
                }
                PendingAuthModal::SshHostKey(_) => {}
            }
        }
    }

    fn render_confirm_modal(&mut self, ctx: &egui::Context) {
        let palette = self.palette;
        let Some(id) = self.active_session_id else {
            return;
        };
        let Some(session) = self.find_session_mut(id) else {
            return;
        };
        let Some(confirm) = session.pending_confirm.clone() else {
            return;
        };

        let host_label = session.profile.name.clone();
        let (title, body, cta): (&str, String, &str) = match &confirm {
            ConfirmAction::Reboot => (
                "Confirm System Reboot",
                "Are you sure you want to reboot the remote host?".to_owned(),
                "Reboot Host",
            ),
            ConfirmAction::PowerOff => (
                "Confirm System Shutdown",
                "Are you sure you want to power off the remote host?".to_owned(),
                "Shut Down Host",
            ),
            ConfirmAction::UnmountFilesystem { mountpoint } => {
                ("Confirm Unmount", mountpoint.clone(), "Unmount Filesystem")
            }
            ConfirmAction::KillProcess { pid: _, cmd, sig } => (
                "Confirm Signal Process",
                if cmd.is_empty() {
                    "Terminate selected process?".to_owned()
                } else {
                    cmd.clone()
                },
                match sig.as_str() {
                    "KILL" => "Send SIGKILL",
                    _ => "Send SIGTERM",
                },
            ),
            ConfirmAction::EbbtopKill {
                pid,
                start_ms: _,
                sig,
                ..
            } => (
                "Confirm Signal Process (EbbTop)",
                format!("Send SIG{sig} to process {pid} on {host_label}?"),
                if sig == "INT" {
                    "Send SIGINT"
                } else {
                    "Send SIGTERM"
                },
            ),
            ConfirmAction::DeleteUser { username } => {
                ("Confirm Delete User", username.clone(), "Delete Account")
            }
            ConfirmAction::DeletePath { path, .. } => {
                ("Confirm Delete Path", path.clone(), "Delete Permanently")
            }
            ConfirmAction::DeleteFirewallRule {
                backend, rule_id, ..
            } => {
                let target_detail = session
                    .firewall
                    .rules
                    .iter()
                    .find(|r| r.id == *rule_id)
                    .map(|r| format!(" ({})", r.target))
                    .unwrap_or_default();
                (
                    "Confirm Delete Firewall Rule",
                    format!(
                        "Delete {backend} rule '{rule_id}'{target_detail} on {host_label}? Modifying firewall rules can drop your current SSH or Cockpit connection."
                    ),
                    "Delete Rule",
                )
            }
            ConfirmAction::AddFirewallRule {
                backend,
                spec,
                allow,
                ..
            } => {
                let action_word = if *allow { "Allow" } else { "Deny" };
                (
                    "Confirm Add Firewall Rule",
                    format!(
                        "Add {backend} rule '{action_word} {spec}' on {host_label}? Modifying firewall rules can drop your current SSH or Cockpit connection."
                    ),
                    if *allow {
                        "Add Allow Rule"
                    } else {
                        "Add Deny Rule"
                    },
                )
            }
            ConfirmAction::ToggleFirewall {
                backend, enabled, ..
            } => {
                let action_word = if *enabled { "Enable" } else { "Disable" };
                (
                    "Confirm Firewall Change",
                    format!(
                        "{action_word} {backend} firewall on {host_label}? Changing firewall state can drop your current SSH or Cockpit connection."
                    ),
                    if *enabled {
                        "Enable Firewall"
                    } else {
                        "Disable Firewall"
                    },
                )
            }
        };

        let mut confirmed = false;
        let mut cancelled = false;

        let vp = ctx.viewport_rect();
        let max_modal_w = 460.0f32.min((vp.width() - 32.0).max(260.0));
        let max_modal_h = (vp.height() - 40.0).max(180.0);

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .max_size([max_modal_w, max_modal_h])
            .constrain_to(vp.shrink(8.0))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add(egui::Label::new(body).wrap());
                if let ConfirmAction::KillProcess { pid, sig, .. } = &confirm {
                    ui.small(format!("Target PID: {pid} (signal SIG{sig})"));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if danger_button(ui, &palette, cta).clicked() {
                        confirmed = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            session.pending_confirm = None;
            match confirm {
                ConfirmAction::Reboot => {
                    let _ = self.cmd_tx.send(UiCommand::PowerAction {
                        session_id: id,
                        reboot: true,
                    });
                }
                ConfirmAction::PowerOff => {
                    let _ = self.cmd_tx.send(UiCommand::PowerAction {
                        session_id: id,
                        reboot: false,
                    });
                }
                ConfirmAction::UnmountFilesystem { mountpoint } => {
                    let _ = self.cmd_tx.send(UiCommand::UnmountPath {
                        session_id: id,
                        mountpoint,
                    });
                }
                ConfirmAction::KillProcess { pid, sig, .. } => {
                    let _ = self.cmd_tx.send(UiCommand::SignalProcess {
                        session_id: id,
                        pid,
                        signal: sig,
                    });
                }
                ConfirmAction::EbbtopKill {
                    session_id,
                    pid,
                    start_ms,
                    sig,
                } => {
                    let _ = self.cmd_tx.send(UiCommand::EbbtopKill {
                        session_id,
                        pid,
                        start_ms,
                        signal: sig,
                    });
                }
                ConfirmAction::DeleteUser { username } => {
                    let _ = self.cmd_tx.send(UiCommand::DeleteUser {
                        session_id: id,
                        username,
                    });
                }
                ConfirmAction::DeletePath { dir, path } => {
                    let _ = self.cmd_tx.send(UiCommand::DeletePath {
                        session_id: id,
                        dir,
                        path,
                    });
                }
                ConfirmAction::DeleteFirewallRule {
                    session_id,
                    backend,
                    rule_id,
                } => {
                    let _ = self.cmd_tx.send(UiCommand::FirewallDeleteRule {
                        session_id,
                        backend,
                        rule_id,
                    });
                }
                ConfirmAction::AddFirewallRule {
                    session_id,
                    backend,
                    spec,
                    allow,
                } => {
                    session.fw_rule_spec.clear();
                    let _ = self.cmd_tx.send(UiCommand::FirewallAddRule {
                        session_id,
                        backend,
                        spec,
                        allow,
                    });
                }
                ConfirmAction::ToggleFirewall {
                    session_id,
                    backend,
                    enabled,
                } => {
                    let _ = self.cmd_tx.send(UiCommand::FirewallSetEnabled {
                        session_id,
                        backend,
                        enabled,
                    });
                }
            }
        } else if cancelled {
            session.pending_confirm = None;
        }
    }

    fn render_command_palette(&mut self, ctx: &egui::Context, bounds: egui::Rect) {
        if !self.show_command_palette {
            return;
        }

        enum PaletteJump {
            Tab(ViewTab),
            Unit(String, String),
            Plugin(String),
            OpenSettings,
            #[cfg(not(feature = "store"))]
            CheckAppUpdate,
        }

        let mut open = true;
        let mut jump: Option<PaletteJump> = None;

        let safe_bounds = if bounds.height() >= 200.0 {
            bounds
        } else {
            ctx.viewport_rect()
        };
        let pal_w = 480.0f32.min((safe_bounds.width() - 24.0).max(280.0));
        let pal_max_h = (safe_bounds.height() - 24.0).max(180.0);
        let win_resp = egui::Window::new("Quick Jump (Ctrl+K)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(pal_w)
            .max_size([pal_w, pal_max_h])
            .constrain_to(safe_bounds.shrink(6.0))
            .default_pos(egui::pos2(
                safe_bounds.center().x - pal_w * 0.5,
                safe_bounds.top() + 14.0,
            ))
            .show(ctx, |ui| {
                let resp = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.command_query)
                            .desired_width(f32::INFINITY)
                            .hint_text("Jump to page, systemd unit, plugin, or setting..."),
                    )
                    .accessible_name("Quick Jump filter");
                resp.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.show_command_palette = false;
                }

                ui.add_space(6.0);
                let needle = self.command_query.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt("cmd_palette_scroll")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        #[cfg(feature = "store")]
                        let settings_jump_label = "[App] Open Settings (Themes, Scale & Version)";
                        #[cfg(not(feature = "store"))]
                        let settings_jump_label = "[App] Open Settings (Themes, Scale & Updates)";
                        if (needle.is_empty()
                            || "open settings themes scale".contains(&needle)
                            || "settings".contains(&needle))
                            && ui.selectable_label(false, settings_jump_label).clicked()
                        {
                            jump = Some(PaletteJump::OpenSettings);
                        }
                        #[cfg(not(feature = "store"))]
                        if (needle.is_empty() || "check cockpit 360 updates".contains(&needle))
                            && ui
                                .selectable_label(false, "[App] Check for Cockpit 360 Updates")
                                .clicked()
                        {
                            jump = Some(PaletteJump::CheckAppUpdate);
                        }

                        if let Some(id) = self.active_session_id {
                            for tab in ViewTab::ALL {
                                if (needle.is_empty()
                                    || tab.title().to_ascii_lowercase().contains(&needle))
                                    && ui
                                        .selectable_label(false, format!("[Page] {}", tab.title()))
                                        .clicked()
                                {
                                    jump = Some(PaletteJump::Tab(tab));
                                }
                            }

                            if let Some(s) = self.sessions.iter().find(|s| s.id == id) {
                                for p in &s.plugins {
                                    if p.kind == PluginKind::CoreBuiltIn {
                                        continue;
                                    }
                                    if (needle.is_empty()
                                        || p.id.to_ascii_lowercase().contains(&needle)
                                        || p.label.to_ascii_lowercase().contains(&needle))
                                        && ui
                                            .selectable_label(
                                                false,
                                                format!(
                                                    "[Plugin · {}] {} ({})",
                                                    p.kind.badge(),
                                                    p.label,
                                                    p.id
                                                ),
                                            )
                                            .clicked()
                                    {
                                        jump = Some(PaletteJump::Plugin(p.id.clone()));
                                    }
                                }

                                if !needle.is_empty() {
                                    for u in s
                                        .units
                                        .iter()
                                        .filter(|u| u.name.to_ascii_lowercase().contains(&needle))
                                        .take(15)
                                    {
                                        if ui
                                            .selectable_label(
                                                false,
                                                format!("[Unit · {}] {}", u.sub_state, u.name),
                                            )
                                            .clicked()
                                        {
                                            jump = Some(PaletteJump::Unit(
                                                u.name.clone(),
                                                u.unit_path.clone(),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    });
            });

        if self.command_palette_bring_to_front {
            if let Some(ref inner) = win_resp {
                ctx.move_to_top(inner.response.layer_id);
            }
            self.command_palette_bring_to_front = false;
        }

        if !open {
            self.show_command_palette = false;
        }
        if let Some(j) = jump {
            self.show_command_palette = false;
            match j {
                PaletteJump::Tab(tab) => {
                    if let Some(id) = self.active_session_id {
                        self.switch_tab(id, tab);
                    }
                }
                PaletteJump::Unit(name, path) => {
                    if let Some(id) = self.active_session_id {
                        if let Some(s) = self.find_session_mut(id) {
                            s.selected_unit = Some(name.clone());
                        }
                        self.switch_tab(id, ViewTab::Systemd);
                        let _ = self.cmd_tx.send(UiCommand::SelectSystemdUnit {
                            session_id: id,
                            unit_name: name,
                            unit_path: path,
                        });
                    }
                }
                PaletteJump::Plugin(pkg) => {
                    if let Some(id) = self.active_session_id {
                        self.open_plugin_tab(id, pkg);
                    }
                }
                PaletteJump::OpenSettings => {
                    self.open_settings(SettingsTab::Themes);
                }
                #[cfg(not(feature = "store"))]
                PaletteJump::CheckAppUpdate => {
                    self.open_updates_in_settings();
                }
            }
        }
    }

    fn open_plugin_tab(&mut self, session_id: u64, pkg: String) {
        if let Some(s) = self.find_session_mut(session_id) {
            s.selected_plugin = Some(pkg.clone());
        }
        self.switch_tab(session_id, ViewTab::Plugins);
        match pkg.as_str() {
            "processes" => {
                let _ = self.cmd_tx.send(UiCommand::RefreshProcesses { session_id });
            }
            "cockpit-tailscale" | "cockpit-tailscaled" => {
                let _ = self
                    .cmd_tx
                    .send(UiCommand::RefreshTailscalePlugin { session_id });
            }
            "zfs" => {
                let _ = self.cmd_tx.send(UiCommand::RefreshZfs { session_id });
            }
            _ => {
                if let Some(s) = self.sessions.iter().find(|s| s.id == session_id)
                    && let Some(p) = s.plugins.iter().find(|p| p.id == pkg)
                    && p.kind == PluginKind::PtyCommand
                    && let Some(argv) = &p.pty_spawn
                {
                    let (cols, rows) = s.plugin_pty.size();
                    let _ = self.cmd_tx.send(UiCommand::OpenPluginPty {
                        session_id,
                        package: pkg,
                        spawn: argv.clone(),
                        environ: p.pty_environ.clone(),
                        cols,
                        rows,
                    });
                }
            }
        }
    }

    fn render_active_session(&mut self, ui: &mut egui::Ui) {
        let Some(session_id) = self.active_session_id else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    card_frame(&self.palette).show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            draw_cockpit360_logo(ui, 44.0);
                            ui.add_space(10.0);
                            ui.heading("No active Cockpit session");
                            ui.label(
                                RichText::new(
                                    "Connect via SSH, Tailscale, WebSocket (wss://:9090), or local cockpit-bridge.",
                                )
                                .color(self.palette.text_secondary),
                            );
                            ui.add_space(12.0);
                            if primary_button(ui, &self.palette, "Open Connection Manager").clicked()
                            {
                                self.show_connect_dialog = true;
                            }
                        });
                    });
                });
            });
            return;
        };

        // Sectioned Cockpit-style left navigation rail
        let mut switched_tab: Option<ViewTab> = None;
        let mut jump_plugin: Option<String> = None;

        let vp_w = ui.ctx().viewport_rect().width();
        let vp_h = ui.ctx().viewport_rect().height();
        let max_sidebar_w = (vp_w * 0.36).clamp(148.0, 320.0);
        let default_sidebar_w = (if vp_w < 900.0 { 164.0f32 } else { 200.0f32 }).min(max_sidebar_w);
        let sidebar_frame = Frame::new()
            .fill(self.palette.sidebar_bg)
            .stroke(Stroke::new(1.0, self.palette.border))
            .inner_margin(Margin::symmetric(10, 10));

        if self.sidebar_open {
            egui::Panel::left("nav_rail")
                .frame(sidebar_frame)
                .resizable(true)
                .size_range(148.0..=max_sidebar_w)
                .default_size(default_sidebar_w)
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    let Some(s) = self.sessions.iter().find(|s| s.id == session_id) else {
                        return;
                    };
                    // Host card at top of sidebar
                    Frame::new()
                        .fill(self.palette.card_bg)
                        .stroke(Stroke::new(1.0, self.palette.border))
                        .corner_radius(6.0)
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            let card_w = ui.available_width().max(1.0);
                            ui.set_min_width(card_w);
                            ui.set_max_width(card_w);
                            let host_name = s.display_name();
                            let endpoint = s.profile.display_endpoint();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(host_name)
                                        .strong()
                                        .color(self.palette.text_primary),
                                )
                                .truncate()
                                .selectable(false),
                            )
                            .on_hover_text(host_name);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&endpoint)
                                        .small()
                                        .color(self.palette.text_muted),
                                )
                                .truncate()
                                .selectable(false),
                            )
                            .on_hover_text(&endpoint);
                        });

                    ui.add_space(10.0);

                    egui::ScrollArea::vertical()
                        .id_salt("sidebar_nav_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let nav_inner_w = ui.available_width();
                            let compact_nav = nav_inner_w < 160.0;

                            ui.small(
                                RichText::new("SYSTEM")
                                    .strong()
                                    .color(self.palette.text_muted),
                            );
                            ui.add_space(4.0);

                            let failed_count = s.failed_unit_count();
                            for tab in ViewTab::SYSTEM_TABS {
                                let (text, tooltip, badge) = match tab {
                                    ViewTab::Systemd => {
                                        let full = if s.units.is_empty() {
                                            tab.title().to_owned()
                                        } else {
                                            format!("{} ({})", tab.title(), s.units.len())
                                        };
                                        let shown = if compact_nav {
                                            tab.title().to_owned()
                                        } else {
                                            full.clone()
                                        };
                                        let b = (failed_count > 0)
                                            .then_some((failed_count, StatusTone::Danger));
                                        (shown, full, b)
                                    }
                                    ViewTab::Logs => {
                                        let full = if s.journal_entries.is_empty() {
                                            tab.title().to_owned()
                                        } else {
                                            format!("{} ({})", tab.title(), s.journal_entries.len())
                                        };
                                        let shown = if compact_nav {
                                            "Logs".to_owned()
                                        } else {
                                            tab.title().to_owned()
                                        };
                                        let b = (!s.journal_entries.is_empty()).then_some((
                                            s.journal_entries.len(),
                                            StatusTone::Neutral,
                                        ));
                                        (shown, full, b)
                                    }
                                    ViewTab::Updates => {
                                        let full = if s.updates.updates.is_empty() {
                                            tab.title().to_owned()
                                        } else {
                                            format!("{} ({})", tab.title(), s.updates.updates.len())
                                        };
                                        let b = (!s.updates.updates.is_empty()).then_some((
                                            s.updates.updates.len(),
                                            StatusTone::Warning,
                                        ));
                                        (tab.title().to_owned(), full, b)
                                    }
                                    _ => (tab.title().to_owned(), tab.title().to_owned(), None),
                                };
                                let active = s.active_tab == tab;
                                if nav_rail_item(
                                    ui,
                                    &self.palette,
                                    active,
                                    tab.icon(),
                                    tab.title(),
                                    &text,
                                    &tooltip,
                                    badge,
                                    compact_nav,
                                )
                                .clicked()
                                {
                                    switched_tab = Some(tab);
                                }
                            }

                            ui.add_space(10.0);
                            ui.small(
                                RichText::new("TOOLS")
                                    .strong()
                                    .color(self.palette.text_muted),
                            );
                            ui.add_space(4.0);

                            for tab in ViewTab::TOOL_TABS {
                                let active = s.active_tab == tab;
                                if nav_rail_item(
                                    ui,
                                    &self.palette,
                                    active,
                                    tab.icon(),
                                    tab.title(),
                                    tab.title(),
                                    tab.title(),
                                    None,
                                    compact_nav,
                                )
                                .clicked()
                                {
                                    switched_tab = Some(tab);
                                }
                            }

                            ui.add_space(10.0);
                            ui.small(
                                RichText::new("PLUGINS")
                                    .strong()
                                    .color(self.palette.text_muted),
                            );
                            ui.add_space(4.0);

                            let custom_count = s
                                .plugins
                                .iter()
                                .filter(|p| p.kind != PluginKind::CoreBuiltIn)
                                .count();
                            let plugins_tip = if custom_count > 0 {
                                format!("Plugins ({custom_count} custom)")
                            } else {
                                "Plugins".to_owned()
                            };
                            if nav_rail_item(
                                ui,
                                &self.palette,
                                s.active_tab == ViewTab::Plugins,
                                ViewTab::Plugins.icon(),
                                "Plugins",
                                "Plugins",
                                &plugins_tip,
                                (custom_count > 0).then_some((custom_count, StatusTone::Accent)),
                                compact_nav,
                            )
                            .clicked()
                            {
                                switched_tab = Some(ViewTab::Plugins);
                            }

                            // Quick links to custom plugins discovered on the host
                            for p in s
                                .plugins
                                .iter()
                                .filter(|p| p.kind != PluginKind::CoreBuiltIn)
                            {
                                let selected_here = s.active_tab == ViewTab::Plugins
                                    && s.selected_plugin.as_deref() == Some(p.id.as_str());
                                if nav_rail_plugin_link(
                                    ui,
                                    &self.palette,
                                    selected_here,
                                    &p.id,
                                    &p.label,
                                )
                                .clicked()
                                {
                                    jump_plugin = Some(p.id.clone());
                                }
                            }
                        });
                });
        }

        if let Some(tab) = switched_tab {
            self.switch_tab(session_id, tab);
        }
        if let Some(pkg) = jump_plugin {
            self.open_plugin_tab(session_id, pkg);
        }

        let mut pending_cmds: Vec<UiCommand> = Vec::new();
        let mut switch_to_logs_unit: Option<String> = None;
        let mut switch_to_unit: Option<String> = None;
        let mut switch_to_tab: Option<ViewTab> = None;
        let mut open_file_path: Option<String> = None;
        let mut open_dir_path: Option<String> = None;
        let mut updated_term_font: Option<f32> = None;

        let central_pad = if vp_w < 780.0 { 10 } else { 16 };
        let central_frame = Frame::new()
            .fill(self.palette.canvas_bg)
            .inner_margin(Margin::same(central_pad));

        let show_drawer = self
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .is_some_and(|s| {
                s.phase == ConnectionPhase::Connected
                    && s.terminal_drawer_open
                    && s.active_tab != ViewTab::Terminal
            });
        let drawer_default_h = self
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .map(|s| s.terminal_drawer_height)
            .unwrap_or(240.0)
            .clamp(120.0, (vp_h * 0.55).max(160.0));
        if show_drawer {
            let drawer_frame = Frame::new()
                .fill(self.palette.sidebar_bg)
                .stroke(Stroke::new(1.0, self.palette.border))
                .inner_margin(Margin::symmetric(12, 8));
            let panel_resp = egui::Panel::bottom("docked_terminal_drawer")
                .resizable(true)
                .default_size(drawer_default_h)
                .size_range(120.0..=(vp_h * 0.65).max(180.0))
                .frame(drawer_frame)
                .show(ui, |ui| {
                    let mut maximize = false;
                    let mut hide_drawer = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Docked Terminal");
                        badge_chip(ui, &self.palette, "Ctrl+`", StatusTone::Neutral);
                        if ui.small_button("Maximize").clicked() {
                            maximize = true;
                        }
                        if ui.small_button("Hide").clicked() {
                            hide_drawer = true;
                        }
                    });
                    ui.add_space(4.0);
                    if let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) {
                        let prev_font = session.terminal_font_size;
                        views::render_terminal_drawer(
                            ui,
                            &self.palette,
                            session,
                            &mut self.terminal_focused,
                            &mut pending_cmds,
                        );
                        if (session.terminal_font_size - prev_font).abs() > f32::EPSILON {
                            updated_term_font = Some(session.terminal_font_size);
                        }
                        if hide_drawer {
                            session.terminal_drawer_open = false;
                        }
                    }
                    if maximize {
                        switch_to_tab = Some(ViewTab::Terminal);
                    }
                });
            if let Some(session) = self.find_session_mut(session_id) {
                session.terminal_drawer_height = panel_resp.response.rect.height().max(120.0);
            }
        }

        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
                    return;
                };

                let mark_live_status = |ctx: &egui::Context, id: egui::Id, is_alert: bool| {
                    ctx.accesskit_node_builder(id, |node| {
                        node.set_role(if is_alert {
                            egui::Role::Alert
                        } else {
                            egui::Role::Status
                        });
                        node.set_live(if is_alert {
                            egui::accesskit::Live::Assertive
                        } else {
                            egui::accesskit::Live::Polite
                        });
                    });
                };

                if let Some((msg, is_err)) = session.status_banner.clone() {
                    let tone = if is_err {
                        StatusTone::Danger
                    } else {
                        StatusTone::Success
                    };
                    let (fg, bg) = self.palette.tone_colors(tone);
                    Frame::new()
                        .fill(bg)
                        .stroke(Stroke::new(1.0, fg))
                        .corner_radius(6.0)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let label_resp =
                                    ui.add(egui::Label::new(RichText::new(&msg).color(fg)).wrap());
                                mark_live_status(ui.ctx(), label_resp.id, is_err);
                                if ui.small_button("Dismiss").clicked() {
                                    session.status_banner = None;
                                }
                            });
                        });
                    ui.add_space(8.0);
                }

                match &session.phase {
                    ConnectionPhase::Connecting => {
                        ui.centered_and_justified(|ui| {
                            card_frame(&self.palette).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    let heading_resp = ui.heading(format!(
                                        "Connecting to {}...",
                                        session.profile.display_endpoint()
                                    ));
                                    mark_live_status(ui.ctx(), heading_resp.id, false);
                                });
                            });
                        });
                        return;
                    }
                    ConnectionPhase::Failed(err) | ConnectionPhase::Disconnected(err) => {
                        let is_failed = matches!(session.phase, ConnectionPhase::Failed(_));
                        let mut reconnect = false;
                        card_frame(&self.palette).show(ui, |ui| {
                            ui.heading("Session Offline");
                            let err_resp = ui.colored_label(self.palette.danger, err);
                            mark_live_status(ui.ctx(), err_resp.id, is_failed);
                            ui.add_space(10.0);
                            if primary_button(ui, &self.palette, "Reconnect").clicked() {
                                reconnect = true;
                            }
                        });
                        if reconnect {
                            session.phase = ConnectionPhase::Connecting;
                            session.status_banner = None;
                            pending_cmds.push(UiCommand::Connect {
                                session_id,
                                profile: session.profile.clone(),
                                password: None,
                            });
                        }
                        return;
                    }
                    ConnectionPhase::Connected => {}
                }

                let prev_term_font = session.terminal_font_size;
                match session.active_tab {
                    ViewTab::Overview => {
                        let nav =
                            views::render_overview(ui, &self.palette, session, &mut pending_cmds);
                        if session.profile.ebbtop_enabled {
                            let actions = views::ebbtop_overview::render_agent_card(
                                ui,
                                &self.palette,
                                &session.ebbtop.state,
                                &session.ebbtop_prev_boot_nonce.clone(),
                            );
                            for action in actions {
                                match action {
                                    views::ebbtop_overview::AgentCardAction::CopyCommand(cmd) => {
                                        ui.ctx().copy_text(cmd);
                                    }
                                }
                            }
                            if let Some(m) = &session.ebbtop.state.metrics
                                && let Some(nonce) = &m.boot_nonce
                            {
                                session.ebbtop_prev_boot_nonce = nonce.clone();
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .small_button("Test EbbTop agent")
                                    .on_hover_text("One-shot probe of the agent WebSocket")
                                    .clicked()
                                {
                                    pending_cmds.push(UiCommand::EbbtopProbe {
                                        session_id: session.id,
                                        base: session.profile.ebbtop_url(),
                                    });
                                }
                                if ui
                                    .small_button("Mint pairing code on host")
                                    .on_hover_text(
                                        "Runs ebbtop-agent --pair on the host; code shown once, valid 5 minutes",
                                    )
                                    .clicked()
                                {
                                    pending_cmds.push(UiCommand::EbbtopMintPairCode {
                                        session_id: session.id,
                                    });
                                }
                                if ui.small_button("Reconnect EbbTop").clicked() {
                                    pending_cmds.push(UiCommand::ConnectEbbtop {
                                        session_id: session.id,
                                    });
                                }
                                #[cfg(not(feature = "store"))]
                                if ui
                                    .small_button("Install agent on host")
                                    .on_hover_text(
                                        "Runs the EbbTop installer on the host over the Cockpit connection (asks nothing else; see installer output below)",
                                    )
                                    .clicked()
                                {
                                    session.ebbtop_install_lines.clear();
                                    session.ebbtop_install_running = true;
                                    pending_cmds.push(UiCommand::EbbtopInstallAgent {
                                        session_id: session.id,
                                        upgrade: false,
                                    });
                                }
                                #[cfg(not(feature = "store"))]
                                if ui.small_button("Upgrade agent").clicked() {
                                    session.ebbtop_install_lines.clear();
                                    session.ebbtop_install_running = true;
                                    pending_cmds.push(UiCommand::EbbtopInstallAgent {
                                        session_id: session.id,
                                        upgrade: true,
                                    });
                                }
                            });
                            #[cfg(not(feature = "store"))]
                            if !session.ebbtop_install_lines.is_empty() {
                                egui::CollapsingHeader::new(
                                    if session.ebbtop_install_running {
                                        "EbbTop installer output (running…)"
                                    } else {
                                        "EbbTop installer output"
                                    },
                                )
                                .default_open(true)
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("ebbtop_install_output")
                                        .max_height(160.0)
                                        .show(ui, |ui| {
                                            for line in &session.ebbtop_install_lines {
                                                ui.monospace(line);
                                            }
                                        });
                                });
                            }
                        }
                        if nav.jump_tab.is_some() {
                            switch_to_tab = nav.jump_tab;
                        }
                    }
                    ViewTab::Metrics => {
                        if session.profile.ebbtop_enabled {
                            views::ebbtop_metrics::render_ebbtop_status(
                                ui,
                                &self.palette,
                                &session.ebbtop.state,
                            );
                            views::ebbtop_metrics::render_ebbtop_metrics(
                                ui,
                                &self.palette,
                                &session.ebbtop.state,
                            );
                            ui.add_space(8.0);
                        }
                        views::render_metrics(ui, &self.palette, session, &mut pending_cmds);
                    }
                    ViewTab::Systemd => {
                        let nav =
                            views::render_systemd(ui, &self.palette, session, &mut pending_cmds);
                        switch_to_logs_unit = nav.jump_logs_unit;
                        open_file_path = nav.open_file_path;
                    }
                    ViewTab::Logs => {
                        let nav =
                            views::render_journal(ui, &self.palette, session, &mut pending_cmds);
                        switch_to_unit = nav.jump_unit;
                    }
                    ViewTab::Storage => {
                        if session.profile.ebbtop_enabled {
                            views::ebbtop_metrics::render_ebbtop_disks(
                                ui,
                                &self.palette,
                                &session.ebbtop.state,
                            );
                            ui.add_space(8.0);
                        }
                        let nav =
                            views::render_storage(ui, &self.palette, session, &mut pending_cmds);
                        open_dir_path = nav.open_dir;
                    }
                    ViewTab::Network => {
                        if session.profile.ebbtop_enabled {
                            views::ebbtop_metrics::render_ebbtop_network(
                                ui,
                                &self.palette,
                                &session.ebbtop.state,
                            );
                            ui.add_space(8.0);
                        }
                        views::render_network(ui, &self.palette, session, &mut pending_cmds);
                    }
                    ViewTab::Accounts => {
                        views::render_accounts(ui, &self.palette, session, &mut pending_cmds);
                    }
                    ViewTab::Updates => {
                        views::render_updates(ui, &self.palette, session, &mut pending_cmds);
                    }
                    ViewTab::Terminal => {
                        views::render_terminal(
                            ui,
                            &self.palette,
                            session,
                            &mut self.terminal_focused,
                            &mut pending_cmds,
                        );
                    }
                    ViewTab::Files => {
                        views::render_files(ui, &self.palette, session, &mut pending_cmds);
                    }
                    ViewTab::Plugins => {
                        let nav = views::render_plugins(
                            ui,
                            &self.palette,
                            session,
                            &mut self.terminal_focused,
                            &mut pending_cmds,
                        );
                        if nav.jump_tab.is_some() {
                            switch_to_tab = nav.jump_tab;
                        }
                    }
                }
                if (session.terminal_font_size - prev_term_font).abs() > f32::EPSILON {
                    updated_term_font = Some(session.terminal_font_size);
                }
            });

        if let Some(sz) = updated_term_font {
            self.terminal_font_size = sz;
            for s in &mut self.sessions {
                s.terminal_font_size = sz;
            }
            self.persist_preferences();
        }

        for cmd in pending_cmds {
            let _ = self.cmd_tx.send(cmd);
        }

        if let Some(tab) = switch_to_tab {
            self.switch_tab(session_id, tab);
        }
        if let Some(unit) = switch_to_logs_unit {
            if let Some(s) = self.find_session_mut(session_id) {
                s.journal_unit_filter = unit;
                s.journal_streaming = false;
            }
            self.switch_tab(session_id, ViewTab::Logs);
        }
        if let Some(unit) = switch_to_unit {
            if let Some(s) = self.find_session_mut(session_id) {
                s.selected_unit = Some(unit.clone());
            }
            self.switch_tab(session_id, ViewTab::Systemd);
            let _ = self.cmd_tx.send(UiCommand::SelectSystemdUnit {
                session_id,
                unit_name: unit,
                unit_path: String::new(),
            });
        }
        if let Some(path) = open_file_path {
            if let Some(s) = self.find_session_mut(session_id) {
                s.file_path_input = path.clone();
            }
            self.switch_tab(session_id, ViewTab::Files);
            let _ = self.cmd_tx.send(UiCommand::ReadFile { session_id, path });
        }
        if let Some(dir) = open_dir_path {
            if let Some(s) = self.find_session_mut(session_id) {
                s.dir_path = dir.clone();
                s.dir_loading = true;
            }
            self.switch_tab(session_id, ViewTab::Files);
            let _ = self.cmd_tx.send(UiCommand::ListDir {
                session_id,
                path: dir,
            });
        }
    }

    fn switch_tab(&mut self, session_id: u64, tab: ViewTab) {
        let mut cmds: Vec<UiCommand> = Vec::new();
        if let Some(s) = self.find_session_mut(session_id) {
            s.active_tab = tab;
            if s.phase == ConnectionPhase::Connected {
                match tab {
                    ViewTab::Overview => {
                        cmds.push(UiCommand::RefreshOverview { session_id });
                    }
                    ViewTab::Metrics => {
                        if s.processes.is_empty() {
                            cmds.push(UiCommand::RefreshProcesses { session_id });
                        }
                    }
                    ViewTab::Systemd if s.units.is_empty() => {
                        s.systemd_loading = true;
                        cmds.push(UiCommand::RefreshSystemd { session_id });
                    }
                    ViewTab::Logs if !s.journal_streaming && s.journal_entries.is_empty() => {
                        cmds.push(UiCommand::StartJournal {
                            session_id,
                            unit_filter: non_empty_opt(&s.journal_unit_filter),
                            priority_max: Some(s.journal_priority_max),
                            range: s.journal_range,
                            lines: 400,
                        });
                    }
                    ViewTab::Storage | ViewTab::Network => {
                        s.storage_loading = true;
                        cmds.push(UiCommand::RefreshStorageAndNet { session_id });
                    }
                    ViewTab::Accounts if s.accounts.is_empty() => {
                        s.accounts_loading = true;
                        cmds.push(UiCommand::RefreshAccounts { session_id });
                    }
                    ViewTab::Updates if s.updates.updates.is_empty() && !s.updates.loading => {
                        s.updates.loading = true;
                        cmds.push(UiCommand::RefreshUpdates {
                            session_id,
                            refresh_metadata: false,
                        });
                    }
                    ViewTab::Terminal => {
                        if let Some(tab) = s.active_terminal_mut()
                            && !tab.open
                        {
                            let tab_id = tab.id;
                            let (cols, rows) = tab.terminal.size();
                            cmds.push(UiCommand::OpenTerminal {
                                session_id,
                                tab_id,
                                cols,
                                rows,
                                shell: None,
                            });
                        }
                    }
                    ViewTab::Files => {
                        if s.dir_entries.is_empty() {
                            s.dir_loading = true;
                            cmds.push(UiCommand::ListDir {
                                session_id,
                                path: s.dir_path.clone(),
                            });
                        }
                        if s.file_content.is_empty() {
                            cmds.push(UiCommand::ReadFile {
                                session_id,
                                path: s.file_path_input.clone(),
                            });
                        }
                    }
                    ViewTab::Plugins if s.plugins.is_empty() && !s.plugins_loading => {
                        s.plugins_loading = true;
                        cmds.push(UiCommand::DiscoverPlugins { session_id });
                    }
                    _ => {}
                }
            }
        }
        for c in cmds {
            let _ = self.cmd_tx.send(c);
        }
        self.persist_open_sessions();
    }
}

impl eframe::App for CockpitApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let style_key = (self.theme_id, self.text_scale.to_bits());
        if self.applied_style_key != Some(style_key) {
            self.palette = apply_theme(&ctx, self.theme_id, self.text_scale);
            self.applied_style_key = Some(style_key);
        }

        if let Some(target_scale) = self.pending_ui_scale {
            if (ctx.zoom_factor() - target_scale).abs() > 0.001 {
                ctx.set_zoom_factor(target_scale);
            } else {
                self.pending_ui_scale = None;
            }
        } else {
            let live_zoom = ctx.zoom_factor();
            if (live_zoom - self.ui_scale).abs() > 0.005 {
                let clamped = clamp_ui_scale((live_zoom * 20.0).round() / 20.0);
                self.ui_scale = clamped;
                self.settings.draft_ui_scale = clamped;
                if (live_zoom - clamped).abs() > 0.005 {
                    self.pending_ui_scale = Some(clamped);
                    ctx.set_zoom_factor(clamped);
                }
                self.persist_preferences();
            }
        }

        if let Ok(mut guard) = self.repaint_ctx.lock()
            && guard.is_none()
        {
            *guard = Some(ctx.clone());
        }

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K)) {
            self.show_command_palette = !self.show_command_palette;
            self.command_palette_bring_to_front = self.show_command_palette;
            self.command_query.clear();
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Comma)) {
            if self.settings.open {
                self.settings.open = false;
            } else {
                self.open_settings(self.settings.active_tab);
            }
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Backtick)) {
            self.toggle_terminal_drawer();
        }

        self.drain_events();
        self.poll_active_host(&ctx);

        let below_masthead = self.render_top_bar(ui);
        self.render_active_session(ui);
        if self.show_connect_dialog {
            self.render_connect_modal(&ctx, below_masthead);
        }
        self.render_auth_modal(&ctx);
        self.render_confirm_modal(&ctx);
        self.render_command_palette(&ctx, below_masthead);
        self.render_settings_modal(&ctx, below_masthead);
    }
}

impl CockpitApp {
    fn render_settings_modal(&mut self, ctx: &egui::Context, bounds: egui::Rect) {
        let actions = render_settings_window(
            ctx,
            bounds,
            &mut self.settings,
            SettingsInput {
                palette: &self.palette,
                theme_id: self.theme_id,
                text_scale: self.text_scale,
                ui_scale: self.ui_scale,
                terminal_font_size: self.terminal_font_size,
                sidebar_open: self.sidebar_open,
                restore_on_startup: self.restore_on_startup,
                #[cfg(not(feature = "store"))]
                auto_check_updates: self.auto_check_updates,
                install_target: &self.install_target,
                #[cfg(not(feature = "store"))]
                app_update_status: &self.app_update_status,
            },
        );

        let mut prefs_dirty = false;
        if let Some(theme_id) = actions.new_theme {
            self.theme_id = theme_id;
            if theme_id.is_dark() {
                self.last_dark_theme = theme_id;
            } else {
                self.last_light_theme = theme_id;
            }
            prefs_dirty = true;
        }
        if let Some(ts) = actions.new_text_scale {
            self.text_scale = clamp_text_scale(ts);
            prefs_dirty = true;
        }
        if let Some(us) = actions.new_ui_scale {
            let clamped = clamp_ui_scale(us);
            self.ui_scale = clamped;
            self.pending_ui_scale = Some(clamped);
            ctx.set_zoom_factor(clamped);
            prefs_dirty = true;
        }
        if let Some(term_sz) = actions.new_terminal_font_size {
            let clamped = term_sz.clamp(10.0, 22.0);
            self.terminal_font_size = clamped;
            for s in &mut self.sessions {
                s.terminal_font_size = clamped;
            }
            prefs_dirty = true;
        }
        if let Some(sidebar) = actions.new_sidebar_open {
            self.sidebar_open = sidebar;
            prefs_dirty = true;
        }
        if let Some(restore) = actions.new_restore_on_startup {
            self.restore_on_startup = restore;
            self.persist_open_sessions();
        }
        #[cfg(not(feature = "store"))]
        if let Some(auto_upd) = actions.new_auto_check_updates {
            self.auto_check_updates = auto_upd;
            prefs_dirty = true;
        }
        if actions.reset_appearance {
            self.theme_id = ThemeId::CockpitDark;
            self.last_dark_theme = ThemeId::CockpitDark;
            self.last_light_theme = ThemeId::CockpitLight;
            self.text_scale = 1.0;
            self.ui_scale = 1.0;
            self.settings.draft_ui_scale = 1.0;
            self.pending_ui_scale = Some(1.0);
            ctx.set_zoom_factor(1.0);
            self.terminal_font_size = 13.5;
            for s in &mut self.sessions {
                s.terminal_font_size = 13.5;
            }
            prefs_dirty = true;
        }
        if prefs_dirty {
            self.persist_preferences();
        }

        #[cfg(not(feature = "store"))]
        {
            if actions.check_updates_now
                && !matches!(
                    self.app_update_status,
                    AppUpdateStatus::Checking | AppUpdateStatus::Downloading { .. }
                )
            {
                self.app_update_status = AppUpdateStatus::Checking;
                let _ = self.cmd_tx.send(UiCommand::CheckAppUpdate { manual: true });
            }
            if let Some(rel) = actions.install_update {
                self.app_update_status = AppUpdateStatus::Downloading {
                    version: rel.version.clone(),
                };
                let _ = self.cmd_tx.send(UiCommand::InstallAppUpdate {
                    release: Box::new(rel),
                });
            }
            if actions.relaunch_app {
                match relaunch_current_app() {
                    Ok(()) => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(err) => {
                        self.app_update_status = AppUpdateStatus::Error(err);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn nav_rail_item(
    ui: &mut Ui,
    palette: &CockpitPalette,
    active: bool,
    icon: crate::widgets::NavIcon,
    id_key: &str,
    label: &str,
    tooltip: &str,
    badge: Option<(usize, StatusTone)>,
    compact: bool,
) -> egui::Response {
    let icon_color = if active {
        palette.accent
    } else {
        palette.text_secondary
    };
    let text_color = if active {
        palette.text_primary
    } else {
        palette.text_secondary
    };

    let row_w = ui.available_width().max(1.0);
    let inner_w = (row_w - 14.0).max(1.0);
    let row_id = ui.make_persistent_id(("nav_rail_item", id_key));
    let was_hovered = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(row_id))
        .unwrap_or(false);
    let fill = if active {
        palette.accent_tint
    } else if was_hovered {
        palette.card_elevated
    } else {
        Color32::TRANSPARENT
    };

    let mut was_truncated = false;
    let frame_resp = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 5))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.spacing_mut().item_spacing.x = 6.0;

            let render_left = |ui: &mut Ui| {
                if active {
                    let (bar, _) =
                        ui.allocate_exact_size(Vec2::new(3.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(bar, 1.0, palette.accent);
                }
                draw_nav_icon(ui, icon, icon_color);
                let avail_text_w = ui.available_width().max(1.0);
                let rt = RichText::new(label)
                    .size(palette.pt(13.0))
                    .color(text_color);
                let rt = if active { rt.strong() } else { rt };
                let galley = egui::WidgetText::from(rt).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    avail_text_w,
                    egui::TextStyle::Body,
                );
                if galley.elided {
                    was_truncated = true;
                }
                let text_w = galley.size().x.min(avail_text_w);
                let text_h = galley.size().y.max(16.0);
                let (text_rect, _) =
                    ui.allocate_exact_size(Vec2::new(text_w, text_h), egui::Sense::hover());
                let pos = egui::pos2(
                    text_rect.left(),
                    text_rect.center().y - galley.size().y * 0.5,
                );
                ui.painter().galley(pos, galley, text_color);
            };

            if let Some((n, tone)) = badge {
                let badge_txt = if compact && n > 999 {
                    "999+".to_owned()
                } else {
                    n.to_string()
                };
                egui::Sides::new()
                    .shrink_left()
                    .truncate()
                    .spacing(4.0)
                    .show(ui, render_left, |ui| {
                        badge_chip(ui, palette, &badge_txt, tone);
                    });
            } else {
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, 18.0),
                    egui::Layout::left_to_right(Align::Center),
                    render_left,
                );
            }
        });

    let rect = frame_resp.response.rect;
    let resp = ui.interact(rect, row_id, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hovered = resp.hovered();
    ui.ctx().data_mut(|d| d.insert_temp(row_id, hovered));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if was_truncated || tooltip != label {
        resp.clone().on_hover_text(tooltip);
    }
    resp
}

fn nav_rail_plugin_link(
    ui: &mut Ui,
    palette: &CockpitPalette,
    selected: bool,
    plugin_id: &str,
    label: &str,
) -> egui::Response {
    let row_w = ui.available_width().max(1.0);
    let inner_w = (row_w - 14.0).max(1.0);
    let row_id = ui.make_persistent_id(("nav_plugin_link", plugin_id));
    let was_hovered = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(row_id))
        .unwrap_or(false);
    let fill = if selected {
        palette.accent_tint
    } else if was_hovered {
        palette.card_elevated
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if selected {
        palette.accent
    } else {
        palette.text_secondary
    };

    let mut was_truncated = false;
    let frame_resp = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, 17.0),
                egui::Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(10.0);
                    let avail_text_w = ui.available_width().max(1.0);
                    let rt = RichText::new(label)
                        .size(palette.pt(12.5))
                        .color(text_color);
                    let galley = egui::WidgetText::from(rt).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Truncate),
                        avail_text_w,
                        egui::TextStyle::Body,
                    );
                    if galley.elided {
                        was_truncated = true;
                    }
                    let text_w = galley.size().x.min(avail_text_w);
                    let text_h = galley.size().y.max(15.0);
                    let (text_rect, _) =
                        ui.allocate_exact_size(Vec2::new(text_w, text_h), egui::Sense::hover());
                    let pos = egui::pos2(
                        text_rect.left(),
                        text_rect.center().y - galley.size().y * 0.5,
                    );
                    ui.painter().galley(pos, galley, text_color);
                },
            );
        });

    let rect = frame_resp.response.rect;
    let resp = ui.interact(rect, row_id, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hovered = resp.hovered();
    ui.ctx().data_mut(|d| d.insert_temp(row_id, hovered));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if was_truncated {
        resp.clone().on_hover_text(label);
    }
    resp
}

fn push_sample(buf: &mut VecDeque<f32>, val: f32) {
    buf.push_back(val);
    while buf.len() > MAX_METRIC_SAMPLES {
        buf.pop_front();
    }
}

fn non_empty_opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}
