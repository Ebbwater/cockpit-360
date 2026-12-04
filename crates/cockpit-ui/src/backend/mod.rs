use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex, mpsc as std_mpsc};
use std::time::{Duration, Instant};

use bytes::Bytes;
use cockpit_proto::{
    AuthorizeChallenge, CockpitClient, DbusChannel, DbusOpenOptions, DbusSignal, FsOpenOptions,
    FsWatchEvent, InitOptions, MetricSpec, MetricsChannel, MetricsEvent, MetricsMeta, SessionEvent,
    StreamChannel, StreamEvent, StreamOpenOptions, SuperuserController, exec_capture, fs_read,
    fs_replace, fs_watch,
};
use cockpit_transport::{
    SshConfig, WsConfig, connect_local, connect_ssh, connect_ws_interactive,
};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::model::{
    JournalEntry, JournalTimeRange, SystemdUnitDetail, SystemdUnitRow, UiCommand, UiEvent,
    UnitAction,
};
use crate::plugins::discover_host_plugins;
use crate::profiles::{ConnectionProfile, TransportKind, discover_tailscale_peers};
use crate::webview::{PluginProxyHandle, start_plugin_proxy};

mod collectors;
mod plugin_data;

use collectors::{
    collect_accounts, collect_hardware_info, collect_overview_snapshot, collect_storage_and_net,
    collect_updates, list_remote_dir, run_account_command, run_install_updates,
};
use plugin_data::{fetch_processes, fetch_tailscale_plugin, signal_process};

/// Spawns the background Tokio runtime thread that drives all Cockpit sessions and
/// emits [`UiEvent`] notifications back to the `egui` main thread.
pub fn spawn_backend(
    ui_tx: std_mpsc::Sender<UiEvent>,
    repaint_ctx: Arc<StdMutex<Option<egui::Context>>>,
) -> mpsc::UnboundedSender<UiCommand> {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<UiCommand>();

    std::thread::Builder::new()
        .name("cockpit-tokio-backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(4)
                .build()
                .expect("failed to start tokio runtime");

            rt.block_on(async move {
                let state = Arc::new(BackendState {
                    ui_tx,
                    repaint_ctx,
                    sessions: Mutex::new(HashMap::new()),
                    login_conversations: Mutex::new(HashMap::new()),
                });

                while let Some(cmd) = cmd_rx.recv().await {
                    let st = Arc::clone(&state);
                    tokio::spawn(async move {
                        handle_command(st, cmd).await;
                    });
                }
            });
        })
        .expect("failed to spawn cockpit backend thread");

    cmd_tx
}

pub(crate) struct BackendState {
    ui_tx: std_mpsc::Sender<UiEvent>,
    repaint_ctx: Arc<StdMutex<Option<egui::Context>>>,
    sessions: Mutex<HashMap<u64, Arc<SessionRuntime>>>,
    login_conversations: Mutex<HashMap<String, oneshot::Sender<String>>>,
}

impl BackendState {
    pub(crate) fn emit(&self, event: UiEvent) {
        let _ = self.ui_tx.send(event);
        if let Ok(guard) = self.repaint_ctx.lock()
            && let Some(ctx) = guard.as_ref()
        {
            ctx.request_repaint();
        }
    }
}

pub(crate) type NetDevSnapshot = (Instant, HashMap<String, (u64, u64)>);

pub(crate) struct SessionRuntime {
    pub(crate) client: CockpitClient,
    pub(crate) superuser: SuperuserController,
    pub(crate) is_elevated: Mutex<bool>,
    systemd_dbus_lock: Mutex<()>,
    systemd_dbus: Mutex<Option<(bool, DbusChannel)>>,
    systemd_sig_task: Mutex<Option<JoinHandle<()>>>,
    unit_file_states: Arc<Mutex<HashMap<String, String>>>,
    unit_files_task: Mutex<Option<JoinHandle<()>>>,
    pub(crate) prev_net: Mutex<Option<NetDevSnapshot>>,
    journal_task: Mutex<Option<JoinHandle<()>>>,
    file_watch_task: Mutex<Option<JoinHandle<()>>>,
    plugin_proxy: Mutex<Option<PluginProxyHandle>>,
    terminal_tx: Mutex<Option<mpsc::UnboundedSender<TerminalControl>>>,
    plugin_pty_tx: Mutex<Option<mpsc::UnboundedSender<TerminalControl>>>,
    event_tasks: Mutex<Vec<JoinHandle<()>>>,
}

enum TerminalControl {
    Input(Vec<u8>),
    Resize(u16, u16),
    Close,
}

impl SessionRuntime {
    async fn shutdown(&self) {
        if let Some(h) = self.journal_task.lock().await.take() {
            h.abort();
        }
        if let Some(h) = self.file_watch_task.lock().await.take() {
            h.abort();
        }
        if let Some(h) = self.systemd_sig_task.lock().await.take() {
            h.abort();
        }
        if let Some(h) = self.unit_files_task.lock().await.take() {
            h.abort();
        }
        if let Some(tx) = self.terminal_tx.lock().await.take() {
            let _ = tx.send(TerminalControl::Close);
        }
        if let Some(tx) = self.plugin_pty_tx.lock().await.take() {
            let _ = tx.send(TerminalControl::Close);
        }
        drop(self.plugin_proxy.lock().await.take());
        if let Some((_, ch)) = self.systemd_dbus.lock().await.take() {
            let _ = ch.close().await;
        }
        for h in self.event_tasks.lock().await.drain(..) {
            h.abort();
        }
        self.client.shutdown().await;
    }

    pub(crate) async fn superuser_opt(&self) -> Option<String> {
        if *self.is_elevated.lock().await {
            Some("try".to_owned())
        } else {
            None
        }
    }

    pub(crate) async fn ensure_systemd_dbus(
        &self,
        state: &Arc<BackendState>,
        session_id: u64,
    ) -> Result<DbusChannel, cockpit_proto::CockpitError> {
        let elevated = *self.is_elevated.lock().await;
        {
            let guard = self.systemd_dbus.lock().await;
            if let Some((was_elevated, ch)) = guard.as_ref()
                && *was_elevated == elevated
            {
                return Ok(ch.clone());
            }
        }

        let _init_guard = self.systemd_dbus_lock.lock().await;
        {
            let guard = self.systemd_dbus.lock().await;
            if let Some((was_elevated, ch)) = guard.as_ref()
                && *was_elevated == elevated
            {
                return Ok(ch.clone());
            }
        }

        if let Some(h) = self.systemd_sig_task.lock().await.take() {
            h.abort();
        }
        if let Some((_, old)) = self.systemd_dbus.lock().await.take() {
            let _ = old.close().await;
        }

        let mut opts = DbusOpenOptions::system("org.freedesktop.systemd1");
        if elevated {
            opts.superuser = Some("try".into());
        }
        let ch = DbusChannel::open(&self.client, opts).await?;

        let _ = tokio::join!(
            ch.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "Subscribe",
                vec![],
                Some(""),
            ),
            ch.add_match(
                Some("/org/freedesktop/systemd1"),
                Some("org.freedesktop.systemd1.Manager"),
                Some("UnitNew"),
                None,
            ),
            ch.add_match(
                Some("/org/freedesktop/systemd1"),
                Some("org.freedesktop.systemd1.Manager"),
                Some("UnitRemoved"),
                None,
            ),
            ch.add_match(
                Some("/org/freedesktop/systemd1"),
                Some("org.freedesktop.systemd1.Manager"),
                Some("JobRemoved"),
                None,
            ),
        );

        let mut sig_rx = ch.subscribe();
        let notify = Arc::new(Notify::new());
        let notify_rx = Arc::clone(&notify);
        let st_debounce = Arc::clone(state);
        let dbus_refresh = ch.clone();
        let cached_files = Arc::clone(&self.unit_file_states);

        let sig_task = tokio::spawn(async move {
            let listener = async {
                while let Ok(sig) = sig_rx.recv().await {
                    if let DbusSignal::Signal { member, .. } = sig
                        && matches!(member.as_str(), "UnitNew" | "UnitRemoved" | "JobRemoved")
                    {
                        notify.notify_one();
                    }
                }
            };
            let refresher = async {
                loop {
                    notify_rx.notified().await;
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if let Ok(base) = fetch_loaded_systemd_units(&dbus_refresh).await {
                        let files = cached_files.lock().await.clone();
                        let include_unloaded = !files.is_empty();
                        let units = merge_systemd_file_states(base, &files, include_unloaded);
                        st_debounce.emit(UiEvent::SystemdUnitsUpdated { session_id, units });
                    }
                }
            };
            tokio::select! {
                _ = listener => {}
                _ = refresher => {}
            }
        });
        *self.systemd_sig_task.lock().await = Some(sig_task);
        *self.systemd_dbus.lock().await = Some((elevated, ch.clone()));
        Ok(ch)
    }
}

async fn handle_command(state: Arc<BackendState>, cmd: UiCommand) {
    match cmd {
        UiCommand::DiscoverTailscale => {
            let hosts = discover_tailscale_peers().await;
            state.emit(UiEvent::TailscaleDiscovered { hosts });
        }
        UiCommand::Connect {
            session_id,
            profile,
            password,
        } => {
            connect_session(state, session_id, profile, password).await;
        }
        UiCommand::Disconnect { session_id } => {
            if let Some(rt) = state.sessions.lock().await.remove(&session_id) {
                rt.shutdown().await;
            }
            state.emit(UiEvent::Disconnected {
                session_id,
                reason: "Disconnected by user".into(),
            });
        }
        UiCommand::RefreshOverview { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match collect_overview_snapshot(&rt, &state, session_id, true).await {
                Ok(overview) => state.emit(UiEvent::OverviewUpdated {
                    session_id,
                    overview: Box::new(overview),
                }),
                Err(err) => debug!(%err, "overview refresh failed"),
            }
        }
        UiCommand::RefreshHardwareInfo { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let info = collect_hardware_info(&rt).await;
            state.emit(UiEvent::HardwareInfoUpdated { session_id, info });
        }
        UiCommand::SetHostname {
            session_id,
            static_hostname,
            pretty_hostname,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let res = async {
                let mut opts = DbusOpenOptions::system("org.freedesktop.hostname1");
                opts.superuser = Some("try".into());
                let dbus = DbusChannel::open(&rt.client, opts).await?;
                dbus.call(
                    "/org/freedesktop/hostname1",
                    "org.freedesktop.hostname1",
                    "SetStaticHostname",
                    vec![json!(static_hostname), json!(true)],
                    Some("sb"),
                )
                .await?;
                dbus.call(
                    "/org/freedesktop/hostname1",
                    "org.freedesktop.hostname1",
                    "SetPrettyHostname",
                    vec![json!(pretty_hostname), json!(true)],
                    Some("sb"),
                )
                .await?;
                Ok::<(), cockpit_proto::CockpitError>(())
            }
            .await;
            match res {
                Ok(()) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: "Updated system hostname".into(),
                        is_error: false,
                    });
                    if let Ok(overview) = collect_overview_snapshot(&rt, &state, session_id, true).await {
                        state.emit(UiEvent::OverviewUpdated {
                            session_id,
                            overview: Box::new(overview),
                        });
                    }
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Failed to set hostname: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::SetTimezone {
            session_id,
            timezone,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let res = async {
                let mut opts = DbusOpenOptions::system("org.freedesktop.timedate1");
                opts.superuser = Some("try".into());
                let dbus = DbusChannel::open(&rt.client, opts).await?;
                dbus.call(
                    "/org/freedesktop/timedate1",
                    "org.freedesktop.timedate1",
                    "SetTimezone",
                    vec![json!(timezone), json!(true)],
                    Some("sb"),
                )
                .await
            }
            .await;
            match res {
                Ok(_) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: "Updated system timezone".into(),
                        is_error: false,
                    });
                    if let Ok(overview) = collect_overview_snapshot(&rt, &state, session_id, true).await {
                        state.emit(UiEvent::OverviewUpdated {
                            session_id,
                            overview: Box::new(overview),
                        });
                    }
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Failed to set timezone: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::SetNtp {
            session_id,
            enabled,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let res = async {
                let mut opts = DbusOpenOptions::system("org.freedesktop.timedate1");
                opts.superuser = Some("try".into());
                let dbus = DbusChannel::open(&rt.client, opts).await?;
                dbus.call(
                    "/org/freedesktop/timedate1",
                    "org.freedesktop.timedate1",
                    "SetNTP",
                    vec![json!(enabled), json!(true)],
                    Some("bb"),
                )
                .await
            }
            .await;
            match res {
                Ok(_) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: format!(
                            "NTP synchronization {}",
                            if enabled { "enabled" } else { "disabled" }
                        ),
                        is_error: false,
                    });
                    if let Ok(overview) = collect_overview_snapshot(&rt, &state, session_id, true).await {
                        state.emit(UiEvent::OverviewUpdated {
                            session_id,
                            overview: Box::new(overview),
                        });
                    }
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Failed to toggle NTP: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::PowerAction { session_id, reboot } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let method = if reboot { "Reboot" } else { "PowerOff" };
            let res = async {
                let mut opts = DbusOpenOptions::system("org.freedesktop.login1");
                opts.superuser = Some("try".into());
                let dbus = DbusChannel::open(&rt.client, opts).await?;
                dbus.call(
                    "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager",
                    method,
                    vec![json!(true)],
                    Some("b"),
                )
                .await
            }
            .await;
            match res {
                Ok(_) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("{method} requested on host"),
                    is_error: false,
                }),
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("{method} failed: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::RefreshSystemd { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            if let Err(err) = refresh_systemd_progressive(&rt, &state, session_id, true).await {
                state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Failed to list systemd units: {err}"),
                    is_error: true,
                });
            }
        }
        UiCommand::SelectSystemdUnit {
            session_id,
            unit_name,
            unit_path,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match fetch_unit_detail(&rt, &state, session_id, &unit_name, &unit_path).await {
                Ok(detail) => state.emit(UiEvent::SystemdUnitDetail {
                    session_id,
                    detail: Box::new(detail),
                }),
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Failed to inspect {unit_name}: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::SystemdAction {
            session_id,
            unit_name,
            action,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match run_unit_action(&rt, &state, session_id, &unit_name, action).await {
                Ok(()) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: format!("{action:?} succeeded for {unit_name}"),
                        is_error: false,
                    });
                    if let Err(err) = refresh_systemd_progressive(&rt, &state, session_id, true).await {
                        debug!(%err, "failed to refresh systemd units after action");
                    }
                    if let Ok(detail) =
                        fetch_unit_detail(&rt, &state, session_id, &unit_name, "").await
                    {
                        state.emit(UiEvent::SystemdUnitDetail {
                            session_id,
                            detail: Box::new(detail),
                        });
                    }
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("{action:?} failed for {unit_name}: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::ResetAllFailedUnits { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let res = async {
                let dbus = rt.ensure_systemd_dbus(&state, session_id).await?;
                dbus.call(
                    "/org/freedesktop/systemd1",
                    "org.freedesktop.systemd1.Manager",
                    "ResetFailed",
                    vec![],
                    Some(""),
                )
                .await
            }
            .await;
            match res {
                Ok(_) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: "Reset all failed systemd units".into(),
                        is_error: false,
                    });
                    let _ = refresh_systemd_progressive(&rt, &state, session_id, true).await;
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("ResetFailed error: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::StartJournal {
            session_id,
            unit_filter,
            priority_max,
            range,
            lines,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            start_journal_stream(
                state,
                session_id,
                rt,
                unit_filter,
                priority_max,
                range,
                lines,
            )
            .await;
        }
        UiCommand::StopJournal { session_id } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(h) = rt.journal_task.lock().await.take()
            {
                h.abort();
            }
            state.emit(UiEvent::JournalStopped {
                session_id,
                reason: None,
            });
        }
        UiCommand::RefreshStorageAndNet { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let data = collect_storage_and_net(&rt).await;
            state.emit(UiEvent::StorageAndNetUpdated {
                session_id,
                mounts: data.mounts,
                block_devices: data.block_devices,
                fstab: data.fstab,
                storage_logs: data.storage_logs,
                interfaces: data.interfaces,
                routes: data.routes,
                sockets: data.sockets,
                firewall: data.firewall,
                network_logs: data.network_logs,
            });
        }
        UiCommand::UnmountPath {
            session_id,
            mountpoint,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let mut opts = StreamOpenOptions::spawn(["umount", &mountpoint]);
            opts.superuser = Some("try".into());
            opts.err = Some("out".into());
            match exec_capture(&rt.client, opts).await {
                Ok(out) if out.exit_status == Some(0) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: format!("Unmounted {mountpoint}"),
                        is_error: false,
                    });
                    let data = collect_storage_and_net(&rt).await;
                    state.emit(UiEvent::StorageAndNetUpdated {
                        session_id,
                        mounts: data.mounts,
                        block_devices: data.block_devices,
                        fstab: data.fstab,
                        storage_logs: data.storage_logs,
                        interfaces: data.interfaces,
                        routes: data.routes,
                        sockets: data.sockets,
                        firewall: data.firewall,
                        network_logs: data.network_logs,
                    });
                }
                Ok(out) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!(
                        "Unmount failed: {}",
                        String::from_utf8_lossy(&out.stdout).trim()
                    ),
                    is_error: true,
                }),
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Unmount error: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::SetInterfaceState {
            session_id,
            ifname,
            up,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let action = if up { "up" } else { "down" };
            let mut opts = StreamOpenOptions::spawn(["ip", "link", "set", "dev", &ifname, action]);
            opts.superuser = Some("try".into());
            opts.err = Some("out".into());
            match exec_capture(&rt.client, opts).await {
                Ok(out) if out.exit_status == Some(0) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: format!("Interface {ifname} set {action}"),
                        is_error: false,
                    });
                    let data = collect_storage_and_net(&rt).await;
                    state.emit(UiEvent::StorageAndNetUpdated {
                        session_id,
                        mounts: data.mounts,
                        block_devices: data.block_devices,
                        fstab: data.fstab,
                        storage_logs: data.storage_logs,
                        interfaces: data.interfaces,
                        routes: data.routes,
                        sockets: data.sockets,
                        firewall: data.firewall,
                        network_logs: data.network_logs,
                    });
                }
                Ok(out) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!(
                        "Failed to set {ifname} {action}: {}",
                        String::from_utf8_lossy(&out.stdout).trim()
                    ),
                    is_error: true,
                }),
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Interface command failed: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::RefreshAccounts { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match collect_accounts(&rt).await {
                Ok(accounts) => state.emit(UiEvent::AccountsUpdated {
                    session_id,
                    accounts,
                    error: None,
                }),
                Err(err) => state.emit(UiEvent::AccountsUpdated {
                    session_id,
                    accounts: Vec::new(),
                    error: Some(err),
                }),
            }
        }
        UiCommand::CreateUser {
            session_id,
            username,
            full_name,
            password,
            make_admin,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::Create {
                    username,
                    full_name,
                    password,
                    make_admin,
                },
            )
            .await;
        }
        UiCommand::SetUserAdmin {
            session_id,
            username,
            admin,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::SetAdmin { username, admin },
            )
            .await;
        }
        UiCommand::SetUserLocked {
            session_id,
            username,
            locked,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::SetLocked { username, locked },
            )
            .await;
        }
        UiCommand::ChangeUserPassword {
            session_id,
            username,
            password,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::SetPassword { username, password },
            )
            .await;
        }
        UiCommand::DeleteUser {
            session_id,
            username,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::Delete { username },
            )
            .await;
        }
        UiCommand::AddUserSshKey {
            session_id,
            username,
            home,
            key,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::AddSshKey {
                    username,
                    home,
                    key,
                },
            )
            .await;
        }
        UiCommand::RemoveUserSshKey {
            session_id,
            username,
            home,
            key_index,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_account_command(
                &rt,
                &state,
                session_id,
                collectors::AccountOp::RemoveSshKey {
                    username,
                    home,
                    key_index,
                },
            )
            .await;
        }
        UiCommand::RefreshUpdates {
            session_id,
            refresh_metadata,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let ev = collect_updates(&rt, session_id, refresh_metadata).await;
            state.emit(ev);
        }
        UiCommand::InstallUpdates { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            run_install_updates(&rt, &state, session_id).await;
        }
        UiCommand::ListDir { session_id, path } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match list_remote_dir(&rt, &path).await {
                Ok((resolved_path, entries)) => state.emit(UiEvent::DirListed {
                    session_id,
                    path: resolved_path,
                    entries,
                    error: None,
                }),
                Err(err) => state.emit(UiEvent::DirListed {
                    session_id,
                    path,
                    entries: Vec::new(),
                    error: Some(err),
                }),
            }
        }
        UiCommand::ReadFile { session_id, path } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let opts = FsOpenOptions {
                superuser: rt.superuser_opt().await,
                ..Default::default()
            };
            match fs_read(&rt.client, &path, opts).await {
                Ok(res) => {
                    let content = String::from_utf8_lossy(&res.data).into_owned();
                    state.emit(UiEvent::FileLoaded {
                        session_id,
                        path,
                        content,
                        tag: res.tag,
                        error: None,
                    });
                }
                Err(err) => state.emit(UiEvent::FileLoaded {
                    session_id,
                    path,
                    content: String::new(),
                    tag: None,
                    error: Some(err.to_string()),
                }),
            }
        }
        UiCommand::WatchFile { session_id, path } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            if let Some(prev) = rt.file_watch_task.lock().await.take() {
                prev.abort();
            }
            let opts = FsOpenOptions {
                superuser: rt.superuser_opt().await,
                ..Default::default()
            };
            match fs_watch(
                &rt.client,
                &path,
                &["type", "size", "mtime", "mode", "tag"],
                true,
                opts,
            )
            .await
            {
                Ok(mut stream) => {
                    let st = Arc::clone(&state);
                    let p = path.clone();
                    let h = tokio::spawn(async move {
                        while let Some(ev) = stream.recv().await {
                            match ev {
                                FsWatchEvent::Update(val) => {
                                    st.emit(UiEvent::FileWatchUpdate {
                                        session_id,
                                        path: p.clone(),
                                        summary: val.to_string(),
                                    });
                                }
                                FsWatchEvent::Closed { problem, message } => {
                                    st.emit(UiEvent::FileWatchUpdate {
                                        session_id,
                                        path: p,
                                        summary: format!(
                                            "watch closed ({:?}: {:?})",
                                            problem, message
                                        ),
                                    });
                                    break;
                                }
                            }
                        }
                    });
                    *rt.file_watch_task.lock().await = Some(h);
                }
                Err(err) => {
                    state.emit(UiEvent::FileWatchUpdate {
                        session_id,
                        path,
                        summary: format!("watch error: {err}"),
                    });
                }
            }
        }
        UiCommand::SaveFile {
            session_id,
            path,
            content,
            expected_tag,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let opts = FsOpenOptions {
                superuser: rt.superuser_opt().await,
                ..Default::default()
            };
            match fs_replace(
                &rt.client,
                &path,
                Bytes::from(content.into_bytes()),
                expected_tag.as_deref(),
                opts,
            )
            .await
            {
                Ok(new_tag) => state.emit(UiEvent::FileSaved {
                    session_id,
                    path,
                    new_tag,
                    error: None,
                }),
                Err(err) => state.emit(UiEvent::FileSaved {
                    session_id,
                    path,
                    new_tag: None,
                    error: Some(err.to_string()),
                }),
            }
        }
        UiCommand::OpenTerminal {
            session_id,
            cols,
            rows,
            shell,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            open_terminal_session(state, session_id, rt, cols, rows, shell).await;
        }
        UiCommand::TerminalInput { session_id, data } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(tx) = rt.terminal_tx.lock().await.as_ref()
            {
                let _ = tx.send(TerminalControl::Input(data));
            }
        }
        UiCommand::TerminalResize {
            session_id,
            cols,
            rows,
        } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(tx) = rt.terminal_tx.lock().await.as_ref()
            {
                let _ = tx.send(TerminalControl::Resize(cols, rows));
            }
        }
        UiCommand::CloseTerminal { session_id } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(tx) = rt.terminal_tx.lock().await.take()
            {
                let _ = tx.send(TerminalControl::Close);
            }
        }
        UiCommand::ElevateStart { session_id, method } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let su = rt.superuser.clone();
            let st = Arc::clone(&state);
            let rt_clone = Arc::clone(&rt);
            tokio::spawn(async move {
                match su.start(&method).await {
                    Ok(()) => {
                        if let Ok(status) = su.status().await {
                            *rt_clone.is_elevated.lock().await = status.current != "none";
                            st.emit(UiEvent::SuperuserStateChanged {
                                session_id,
                                state: status,
                            });
                        }
                        st.emit(UiEvent::SuperuserResult {
                            session_id,
                            message: "Elevated administrative privileges active".into(),
                            is_error: false,
                        });
                    }
                    Err(err) => {
                        st.emit(UiEvent::SuperuserResult {
                            session_id,
                            message: format!("Elevation failed: {err}"),
                            is_error: true,
                        });
                    }
                }
            });
        }
        UiCommand::ElevateAnswer { session_id, reply } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            if let Err(err) = rt.superuser.answer(&reply).await {
                state.emit(UiEvent::SuperuserResult {
                    session_id,
                    message: format!("Failed to send credential: {err}"),
                    is_error: true,
                });
            }
        }
        UiCommand::ElevateStop { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match rt.superuser.stop().await {
                Ok(()) => {
                    *rt.is_elevated.lock().await = false;
                    if let Ok(status) = rt.superuser.status().await {
                        state.emit(UiEvent::SuperuserStateChanged {
                            session_id,
                            state: status,
                        });
                    }
                    state.emit(UiEvent::SuperuserResult {
                        session_id,
                        message: "Administrative privileges dropped".into(),
                        is_error: false,
                    });
                }
                Err(err) => state.emit(UiEvent::SuperuserResult {
                    session_id,
                    message: format!("Failed to drop privileges: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::RespondAuthorize {
            session_id,
            cookie,
            response,
        } => {
            if let Some(tx) = state.login_conversations.lock().await.remove(&cookie) {
                let _ = tx.send(response);
                return;
            }
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            if let Err(err) = rt.client.send_authorize_response(&cookie, &response).await {
                warn!(%err, "failed to respond to authorize challenge");
            }
        }
        UiCommand::DiscoverPlugins { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match discover_host_plugins(&rt.client).await {
                Ok(plugins) => state.emit(UiEvent::PluginsDiscovered {
                    session_id,
                    plugins,
                    error: None,
                }),
                Err(err) => state.emit(UiEvent::PluginsDiscovered {
                    session_id,
                    plugins: Vec::new(),
                    error: Some(err),
                }),
            }
        }
        UiCommand::StartPluginProxy {
            session_id,
            package: _,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let mut guard = rt.plugin_proxy.lock().await;
            if let Some(existing) = guard.as_ref() {
                state.emit(UiEvent::PluginProxyReady {
                    session_id,
                    url: existing.base_url.clone(),
                    error: None,
                });
                return;
            }
            match start_plugin_proxy(rt.client.clone()).await {
                Ok(handle) => {
                    let url = handle.base_url.clone();
                    *guard = Some(handle);
                    state.emit(UiEvent::PluginProxyReady {
                        session_id,
                        url,
                        error: None,
                    });
                }
                Err(err) => {
                    state.emit(UiEvent::PluginProxyReady {
                        session_id,
                        url: String::new(),
                        error: Some(err),
                    });
                }
            }
        }
        UiCommand::OpenPluginPty {
            session_id,
            package,
            spawn,
            environ,
            cols,
            rows,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            open_plugin_pty_session(
                state,
                session_id,
                rt,
                PluginPtyLaunch {
                    package,
                    spawn,
                    environ,
                    cols,
                    rows,
                },
            )
            .await;
        }
        UiCommand::PluginPtyInput { session_id, data } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(tx) = rt.plugin_pty_tx.lock().await.as_ref()
            {
                let _ = tx.send(TerminalControl::Input(data));
            }
        }
        UiCommand::PluginPtyResize {
            session_id,
            cols,
            rows,
        } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(tx) = rt.plugin_pty_tx.lock().await.as_ref()
            {
                let _ = tx.send(TerminalControl::Resize(cols, rows));
            }
        }
        UiCommand::ClosePluginPty { session_id } => {
            if let Some(rt) = get_runtime(&state, session_id).await
                && let Some(tx) = rt.plugin_pty_tx.lock().await.take()
            {
                let _ = tx.send(TerminalControl::Close);
            }
        }
        UiCommand::RefreshProcesses { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match fetch_processes(&rt).await {
                Ok(rows) => state.emit(UiEvent::ProcessesUpdated {
                    session_id,
                    rows,
                    error: None,
                }),
                Err(err) => state.emit(UiEvent::ProcessesUpdated {
                    session_id,
                    rows: Vec::new(),
                    error: Some(err),
                }),
            }
        }
        UiCommand::SignalProcess {
            session_id,
            pid,
            signal,
        } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match signal_process(&rt, pid, &signal).await {
                Ok(()) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: format!("Sent SIG{signal} to PID {pid}"),
                        is_error: false,
                    });
                    if let Ok(rows) = fetch_processes(&rt).await {
                        state.emit(UiEvent::ProcessesUpdated {
                            session_id,
                            rows,
                            error: None,
                        });
                    }
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("Failed to signal PID {pid}: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::RefreshTailscalePlugin { session_id } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            let ts = fetch_tailscale_plugin(&rt).await;
            state.emit(UiEvent::TailscalePluginUpdated {
                session_id,
                state: ts,
            });
        }
        UiCommand::TailscaleServiceAction { session_id, action } => {
            let Some(rt) = get_runtime(&state, session_id).await else {
                return;
            };
            match run_unit_action(&rt, &state, session_id, "tailscaled.service", action).await {
                Ok(()) => {
                    state.emit(UiEvent::ActionResult {
                        session_id,
                        message: format!("tailscaled.service {action:?} succeeded"),
                        is_error: false,
                    });
                    let ts = fetch_tailscale_plugin(&rt).await;
                    state.emit(UiEvent::TailscalePluginUpdated {
                        session_id,
                        state: ts,
                    });
                }
                Err(err) => state.emit(UiEvent::ActionResult {
                    session_id,
                    message: format!("tailscaled.service {action:?} failed: {err}"),
                    is_error: true,
                }),
            }
        }
        UiCommand::CheckAppUpdate { manual } => {
            let result = crate::updater::check_for_update().await;
            state.emit(UiEvent::AppUpdateChecked { manual, result });
        }
        UiCommand::InstallAppUpdate { release } => {
            let version = release.version.clone();
            let result = crate::updater::download_and_install_update(&release).await;
            state.emit(UiEvent::AppUpdateInstalled { version, result });
        }
    }
}

async fn get_runtime(state: &BackendState, session_id: u64) -> Option<Arc<SessionRuntime>> {
    state.sessions.lock().await.get(&session_id).cloned()
}

async fn connect_session(
    state: Arc<BackendState>,
    session_id: u64,
    profile: ConnectionProfile,
    password: Option<String>,
) {
    let mut ws_password_to_save: Option<String> = None;
    let prompted_ws_pw: Arc<StdMutex<Option<String>>> = Arc::new(StdMutex::new(None));

    let session_res = match profile.transport {
        TransportKind::Ssh => {
            let mut cfg = SshConfig::new(&profile.ssh_target);
            cfg.port = profile.ssh_port;
            cfg.batch_mode = true;
            if !profile.ssh_identity_file.trim().is_empty() {
                cfg.identity_file = Some(expand_home_path(profile.ssh_identity_file.trim()));
            }
            connect_ssh(cfg).await
        }
        TransportKind::WebSocket => {
            let effective_pw = password.filter(|p| !p.is_empty()).or_else(|| {
                profile
                    .remember_password
                    .then(|| crate::secrets::load_password(&profile.id))
                    .flatten()
            });
            ws_password_to_save = effective_pw.clone();

            let mut cfg = WsConfig::new(&profile.ws_url)
                .accept_invalid_certs(profile.accept_invalid_certs);
            if !profile.ws_username.trim().is_empty() {
                cfg.username = Some(profile.ws_username.trim().to_owned());
                cfg.password = effective_pw;
            }
            let st_conv = Arc::clone(&state);
            let pw_cap = Arc::clone(&prompted_ws_pw);
            connect_ws_interactive(cfg, move |challenge| {
                let st = Arc::clone(&st_conv);
                let pw_cap = Arc::clone(&pw_cap);
                async move {
                    let key = format!("login:{session_id}:{}", challenge.id);
                    let (tx, rx) = oneshot::channel();
                    st.login_conversations.lock().await.insert(key.clone(), tx);
                    let is_secret = !challenge.echo;
                    st.emit(UiEvent::AuthorizePrompt {
                        session_id,
                        challenge: AuthorizeChallenge {
                            cookie: key.clone(),
                            challenge: "X-Conversation".into(),
                            prompt: Some(challenge.prompt),
                            message: challenge.message,
                            echo: challenge.echo,
                            extra: Map::new(),
                        },
                    });
                    let res = rx.await.ok();
                    st.login_conversations.lock().await.remove(&key);
                    if is_secret
                        && let Some(ref reply) = res
                        && !reply.is_empty()
                        && let Ok(mut guard) = pw_cap.lock()
                    {
                        *guard = Some(reply.clone());
                    }
                    res
                }
            })
            .await
        }
        TransportKind::Local => connect_local(None).await,
    };

    let session = match session_res {
        Ok(s) => s,
        Err(err) => {
            state.emit(UiEvent::ConnectionError {
                session_id,
                error: err.to_string(),
            });
            return;
        }
    };

    let init_host = match profile.transport {
        TransportKind::Ssh => profile.ssh_target.clone(),
        TransportKind::WebSocket | TransportKind::Local => "localhost".to_owned(),
    };
    let client = match CockpitClient::connect(
        session.tx,
        session.rx,
        InitOptions {
            host: init_host,
            ..Default::default()
        },
    )
    .await
    {
        Ok(c) => c,
        Err(err) => {
            state.emit(UiEvent::ConnectionError {
                session_id,
                error: err.to_string(),
            });
            return;
        }
    };

    if profile.transport == TransportKind::WebSocket {
        if profile.remember_password {
            let secret = ws_password_to_save.or_else(|| {
                prompted_ws_pw
                    .lock()
                    .ok()
                    .and_then(|mut guard| guard.take())
            });
            if let Some(pw) = secret {
                crate::secrets::store_password(&profile.id, &pw);
            }
        } else {
            crate::secrets::delete_password(&profile.id);
        }
    }

    let superuser = match SuperuserController::connect(&client).await {
        Ok(su) => su,
        Err(err) => {
            state.emit(UiEvent::ConnectionError {
                session_id,
                error: format!("failed to open internal /superuser bus: {err}"),
            });
            return;
        }
    };
    let su_state = superuser.status().await.unwrap_or_default();
    let elevated = su_state.current != "none";

    let mut su_rx = superuser.subscribe();
    let mut sess_rx = client.subscribe_events();

    let runtime = Arc::new(SessionRuntime {
        client: client.clone(),
        superuser: superuser.clone(),
        is_elevated: Mutex::new(elevated),
        systemd_dbus_lock: Mutex::new(()),
        systemd_dbus: Mutex::new(None),
        systemd_sig_task: Mutex::new(None),
        unit_file_states: Arc::new(Mutex::new(HashMap::new())),
        unit_files_task: Mutex::new(None),
        prev_net: Mutex::new(None),
        journal_task: Mutex::new(None),
        file_watch_task: Mutex::new(None),
        plugin_proxy: Mutex::new(None),
        terminal_tx: Mutex::new(None),
        plugin_pty_tx: Mutex::new(None),
        event_tasks: Mutex::new(Vec::new()),
    });

    let st_su = Arc::clone(&state);
    let rt_su = Arc::clone(&runtime);
    let su_task = tokio::spawn(async move {
        while let Ok(sig) = su_rx.recv().await {
            if let Some(prompt) = SuperuserController::parse_prompt(&sig) {
                st_su.emit(UiEvent::SuperuserPromptRequested { session_id, prompt });
            } else if let DbusSignal::Signal { member, .. } = &sig
                && member == "PropertiesChanged"
                && let Ok(status) = rt_su.superuser.status().await
            {
                *rt_su.is_elevated.lock().await = status.current != "none";
                st_su.emit(UiEvent::SuperuserStateChanged {
                    session_id,
                    state: status,
                });
            }
        }
    });

    let st_ev = Arc::clone(&state);
    let ev_task = tokio::spawn(async move {
        while let Ok(ev) = sess_rx.recv().await {
            match ev {
                SessionEvent::Authorize(challenge) => {
                    st_ev.emit(UiEvent::AuthorizePrompt {
                        session_id,
                        challenge,
                    });
                }
                SessionEvent::Disconnected { problem, message } => {
                    let reason = match (problem, message) {
                        (Some(p), Some(m)) if !m.is_empty() => format!("{p}: {m}"),
                        (Some(p), _) => p,
                        (_, Some(m)) if !m.is_empty() => m,
                        _ => "Connection closed".into(),
                    };
                    st_ev.emit(UiEvent::Disconnected { session_id, reason });
                    break;
                }
                SessionEvent::SuperuserInitDone => {}
            }
        }
    });

    let st_metrics = Arc::clone(&state);
    let c_metrics = client.clone();
    let metrics_task = tokio::spawn(async move {
        run_metrics_stream(st_metrics, session_id, c_metrics).await;
    });

    runtime
        .event_tasks
        .lock()
        .await
        .extend([su_task, ev_task, metrics_task]);
    state
        .sessions
        .lock()
        .await
        .insert(session_id, Arc::clone(&runtime));

    state.emit(UiEvent::Connected {
        session_id,
        server_info: client.server_info().clone(),
        superuser: su_state,
    });

    // Kick off initial overview snapshot, systemd load, updates peek, and plugin discovery concurrently.
    let st_plug = Arc::clone(&state);
    let c_plug = client.clone();
    let plug_fut = async move {
        match discover_host_plugins(&c_plug).await {
            Ok(plugins) => st_plug.emit(UiEvent::PluginsDiscovered {
                session_id,
                plugins,
                error: None,
            }),
            Err(err) => st_plug.emit(UiEvent::PluginsDiscovered {
                session_id,
                plugins: Vec::new(),
                error: Some(err),
            }),
        }
    };

    let (overview_res, _, _, _) = tokio::join!(
        collect_overview_snapshot(&runtime, &state, session_id, true),
        refresh_systemd_progressive(&runtime, &state, session_id, true),
        plug_fut,
        async {
            let ev = collect_updates(&runtime, session_id, false).await;
            state.emit(ev);
        }
    );
    if let Ok(overview) = overview_res {
        state.emit(UiEvent::OverviewUpdated {
            session_id,
            overview: Box::new(overview),
        });
    }
}

async fn run_metrics_stream(state: Arc<BackendState>, session_id: u64, client: CockpitClient) {
    let specs = vec![
        MetricSpec::rate("cpu.basic.user"),
        MetricSpec::rate("cpu.basic.system"),
        MetricSpec::rate("cpu.basic.nice"),
        MetricSpec::rate("cpu.basic.iowait"),
        MetricSpec::rate("cpu.core.user"),
        MetricSpec::instant("memory.used"),
        MetricSpec::instant("memory.cached"),
        MetricSpec::instant("memory.swap-used"),
        MetricSpec::rate("disk.all.read"),
        MetricSpec::rate("disk.all.written"),
        MetricSpec::rate("network.interface.rx"),
        MetricSpec::rate("network.interface.tx"),
    ];

    let Ok(mut ch) = MetricsChannel::open(&client, 1000, specs).await else {
        debug!("metrics1 channel unavailable on this bridge");
        return;
    };

    let mut meta: Option<MetricsMeta> = None;
    while let Some(ev) = ch.recv().await {
        match ev {
            MetricsEvent::Meta(m) => {
                meta = Some(m);
            }
            MetricsEvent::Samples(rows) => {
                let Some(last_row) = rows.last() else {
                    continue;
                };
                let Some(m) = meta.as_ref() else {
                    continue;
                };
                let tick = parse_metrics_row(session_id, m, last_row);
                state.emit(tick);
            }
            MetricsEvent::Closed { .. } => break,
        }
    }
}

fn parse_metrics_row(session_id: u64, meta: &MetricsMeta, row: &[Value]) -> UiEvent {
    let mut cpu_user_ms = 0.0f64;
    let mut cpu_sys_ms = 0.0f64;
    let mut cpu_iowait_ms = 0.0f64;
    let mut cpu_has_rate = false;
    let mut cpu_cores = 1usize;
    let mut cpu_per_core = Vec::new();
    let mut mem_used = None;
    let mut mem_cached = None;
    let mut swap_used = None;
    let mut disk_read_bps = None;
    let mut disk_write_bps = None;
    let mut rx_map: HashMap<String, f64> = HashMap::new();
    let mut tx_map: HashMap<String, f64> = HashMap::new();

    for (idx, desc) in meta.metrics.iter().enumerate() {
        let Some(val) = row.get(idx) else {
            continue;
        };
        match desc.name.as_str() {
            "cpu.basic.user" | "cpu.basic.nice" => {
                if let Some(rate) = val.as_f64() {
                    cpu_user_ms += rate.max(0.0);
                    cpu_has_rate = true;
                }
            }
            "cpu.basic.system" => {
                if let Some(rate) = val.as_f64() {
                    cpu_sys_ms += rate.max(0.0);
                    cpu_has_rate = true;
                }
            }
            "cpu.basic.iowait" => {
                if let Some(rate) = val.as_f64() {
                    cpu_iowait_ms += rate.max(0.0);
                }
            }
            "cpu.core.user" => {
                if !desc.instances.is_empty() {
                    cpu_cores = desc.instances.len();
                }
                if let Some(arr) = val.as_array() {
                    cpu_per_core = arr
                        .iter()
                        .map(|v| {
                            let ms = v.as_f64().unwrap_or(0.0).max(0.0);
                            ((ms / 1000.0) * 100.0).clamp(0.0, 100.0) as f32
                        })
                        .collect();
                }
            }
            "memory.used" => mem_used = val.as_f64().map(|v| v.max(0.0) as u64),
            "memory.cached" => mem_cached = val.as_f64().map(|v| v.max(0.0) as u64),
            "memory.swap-used" => swap_used = val.as_f64().map(|v| v.max(0.0) as u64),
            "disk.all.read" => disk_read_bps = val.as_f64().map(|v| v.max(0.0)),
            "disk.all.written" => disk_write_bps = val.as_f64().map(|v| v.max(0.0)),
            "network.interface.rx" => {
                if let Some(arr) = val.as_array() {
                    for (i, iface) in desc.instances.iter().enumerate() {
                        if let Some(rate) = arr.get(i).and_then(Value::as_f64) {
                            rx_map.insert(iface.clone(), rate.max(0.0));
                        }
                    }
                }
            }
            "network.interface.tx" => {
                if let Some(arr) = val.as_array() {
                    for (i, iface) in desc.instances.iter().enumerate() {
                        if let Some(rate) = arr.get(i).and_then(Value::as_f64) {
                            tx_map.insert(iface.clone(), rate.max(0.0));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let denom = cpu_cores.max(1) as f64 * 1000.0;
    let cpu_user_pct = ((cpu_user_ms / denom) * 100.0).clamp(0.0, 100.0) as f32;
    let cpu_sys_pct = ((cpu_sys_ms / denom) * 100.0).clamp(0.0, 100.0) as f32;
    let cpu_iowait_pct = ((cpu_iowait_ms / denom) * 100.0).clamp(0.0, 100.0) as f32;
    let cpu_pct = if cpu_has_rate {
        Some((cpu_user_pct + cpu_sys_pct).clamp(0.0, 100.0))
    } else {
        None
    };

    let mut net_rates = HashMap::new();
    for (iface, rx) in rx_map {
        let tx = tx_map.remove(&iface).unwrap_or(0.0);
        net_rates.insert(iface, (rx, tx));
    }
    for (iface, tx) in tx_map {
        net_rates.insert(iface, (0.0, tx));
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
    }
}

async fn refresh_systemd_progressive(
    rt: &Arc<SessionRuntime>,
    state: &Arc<BackendState>,
    session_id: u64,
    refresh_unit_files: bool,
) -> anyhow::Result<()> {
    let dbus = rt.ensure_systemd_dbus(state, session_id).await?;
    let base_rows = fetch_loaded_systemd_units(&dbus).await?;
    let cached_files = rt.unit_file_states.lock().await.clone();
    let initial_rows =
        merge_systemd_file_states(base_rows.clone(), &cached_files, !cached_files.is_empty());
    state.emit(UiEvent::SystemdUnitsUpdated {
        session_id,
        units: initial_rows,
    });

    if refresh_unit_files {
        if let Some(prev) = rt.unit_files_task.lock().await.take() {
            prev.abort();
        }
        let st_bg = Arc::clone(state);
        let cache_bg = Arc::clone(&rt.unit_file_states);
        let task = tokio::spawn(async move {
            let Some(file_states) = fetch_systemd_unit_files(&dbus).await else {
                return;
            };
            *cache_bg.lock().await = file_states.clone();
            let merged = merge_systemd_file_states(base_rows, &file_states, true);
            st_bg.emit(UiEvent::SystemdUnitsUpdated {
                session_id,
                units: merged,
            });
        });
        *rt.unit_files_task.lock().await = Some(task);
    }

    Ok(())
}

async fn fetch_loaded_systemd_units(dbus: &DbusChannel) -> anyhow::Result<Vec<SystemdUnitRow>> {
    let units_reply = dbus
        .call(
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "ListUnits",
            vec![],
            Some(""),
        )
        .await?;

    let Some(Value::Array(items)) = units_reply.into_iter().next() else {
        return Ok(Vec::new());
    };

    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let Some(fields) = item.as_array() else {
            continue;
        };
        let s = |idx: usize| {
            fields
                .get(idx)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        rows.push(SystemdUnitRow {
            name: s(0),
            description: s(1),
            load_state: s(2),
            active_state: s(3),
            sub_state: s(4),
            unit_file_state: String::new(),
            unit_path: s(6),
        });
    }
    Ok(rows)
}

async fn fetch_systemd_unit_files(dbus: &DbusChannel) -> Option<HashMap<String, String>> {
    let files_reply = dbus
        .call(
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "ListUnitFiles",
            vec![],
            Some(""),
        )
        .await
        .ok()?;

    let mut file_states = HashMap::new();
    if let Some(Value::Array(items)) = files_reply.into_iter().next() {
        for item in items {
            let Some(pair) = item.as_array() else {
                continue;
            };
            let Some(full_path) = pair.first().and_then(Value::as_str) else {
                continue;
            };
            let state_str = pair
                .get(1)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if let Some(name) = full_path.rsplit('/').next()
                && !name.is_empty()
            {
                file_states.entry(name.to_owned()).or_insert(state_str);
            }
        }
    }
    Some(file_states)
}

fn merge_systemd_file_states(
    mut rows: Vec<SystemdUnitRow>,
    file_states: &HashMap<String, String>,
    include_unloaded: bool,
) -> Vec<SystemdUnitRow> {
    let mut seen = HashSet::with_capacity(rows.len());
    for row in &mut rows {
        seen.insert(row.name.clone());
        if let Some(fs) = file_states.get(&row.name) {
            row.unit_file_state = fs.clone();
        }
    }

    if include_unloaded {
        for (name, file_state) in file_states {
            if seen.contains(name) || name.contains("@.") {
                continue;
            }
            rows.push(SystemdUnitRow {
                name: name.clone(),
                description: String::new(),
                load_state: "unloaded".into(),
                active_state: "inactive".into(),
                sub_state: file_state.clone(),
                unit_file_state: file_state.clone(),
                unit_path: String::new(),
            });
        }
    }

    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

async fn fetch_unit_detail(
    rt: &Arc<SessionRuntime>,
    state: &Arc<BackendState>,
    session_id: u64,
    unit_name: &str,
    unit_path: &str,
) -> anyhow::Result<SystemdUnitDetail> {
    let dbus = rt.ensure_systemd_dbus(state, session_id).await?;

    let path = if unit_path.is_empty() {
        let res = dbus
            .call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "LoadUnit",
                vec![json!(unit_name)],
                Some("s"),
            )
            .await?;
        res.first()
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    } else {
        unit_path.to_owned()
    };

    let unit_props = dbus
        .get_all_properties(&path, "org.freedesktop.systemd1.Unit")
        .await?;

    let str_prop = |k: &str| {
        unit_props
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let str_list_prop = |k: &str| -> Vec<String> {
        unit_props
            .get(k)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };

    let mut detail = SystemdUnitDetail {
        name: unit_name.to_owned(),
        description: str_prop("Description"),
        load_state: str_prop("LoadState"),
        active_state: str_prop("ActiveState"),
        sub_state: str_prop("SubState"),
        unit_file_state: str_prop("UnitFileState"),
        fragment_path: str_prop("FragmentPath"),
        active_enter_usec: unit_props
            .get("ActiveEnterTimestamp")
            .and_then(Value::as_u64),
        requires: str_list_prop("Requires"),
        wants: str_list_prop("Wants"),
        wanted_by: str_list_prop("WantedBy"),
        after: str_list_prop("After"),
        before: str_list_prop("Before"),
        triggers: str_list_prop("Triggers"),
        triggered_by: str_list_prop("TriggeredBy"),
        ..Default::default()
    };

    if unit_name.ends_with(".service")
        && let Ok(svc_props) = dbus
            .get_all_properties(&path, "org.freedesktop.systemd1.Service")
            .await
    {
        detail.main_pid = svc_props.get("ExecMainPID").and_then(Value::as_u64);
        detail.memory_current = svc_props.get("MemoryCurrent").and_then(Value::as_u64);
        detail.tasks_current = svc_props.get("TasksCurrent").and_then(Value::as_u64);
        detail.n_restarts = svc_props.get("NRestarts").and_then(Value::as_u64);
    } else if unit_name.ends_with(".timer")
        && let Ok(tmr_props) = dbus
            .get_all_properties(&path, "org.freedesktop.systemd1.Timer")
            .await
    {
        detail.timer_next_usec = tmr_props
            .get("NextElapseUSecRealtime")
            .and_then(Value::as_u64);
        detail.timer_last_usec = tmr_props.get("LastTriggerUSec").and_then(Value::as_u64);
    } else if unit_name.ends_with(".socket")
        && let Ok(sock_props) = dbus
            .get_all_properties(&path, "org.freedesktop.systemd1.Socket")
            .await
        && let Some(Value::Array(items)) = sock_props.get("Listen")
    {
        for item in items {
            if let Some(pair) = item.as_array()
                && pair.len() >= 2
            {
                let kind = pair[0].as_str().unwrap_or("");
                let addr = pair[1].as_str().unwrap_or("");
                if !addr.is_empty() {
                    detail.listen_addrs.push(format!("{kind}: {addr}"));
                }
            }
        }
    }

    let mut log_opts = StreamOpenOptions::spawn([
        "journalctl",
        "--no-pager",
        "-n",
        "25",
        "-o",
        "json",
        "-u",
        unit_name,
    ]);
    log_opts.superuser = rt.superuser_opt().await;
    log_opts.err = Some("ignore".into());

    let unit_file_fut = async {
        if detail.fragment_path.is_empty() {
            return None;
        }
        fs_read(
            &rt.client,
            &detail.fragment_path,
            FsOpenOptions {
                superuser: rt.superuser_opt().await,
                ..Default::default()
            },
        )
        .await
        .ok()
        .map(|f| String::from_utf8_lossy(&f.data).into_owned())
    };

    let (unit_txt, logs_res) = tokio::join!(unit_file_fut, exec_capture(&rt.client, log_opts));
    detail.unit_file_contents = unit_txt;
    if let Ok(out) = logs_res {
        detail.recent_logs = out
            .stdout
            .split(|&b| b == b'\n')
            .filter_map(parse_journal_json_line)
            .collect();
    }

    Ok(detail)
}

async fn run_unit_action(
    rt: &Arc<SessionRuntime>,
    state: &Arc<BackendState>,
    session_id: u64,
    unit_name: &str,
    action: UnitAction,
) -> anyhow::Result<()> {
    let dbus = rt.ensure_systemd_dbus(state, session_id).await?;

    match action {
        UnitAction::Start | UnitAction::Stop | UnitAction::Restart | UnitAction::Reload => {
            dbus.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                action.dbus_method(),
                vec![json!(unit_name), json!("replace")],
                Some("ss"),
            )
            .await?;
        }
        UnitAction::Enable => {
            dbus.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "EnableUnitFiles",
                vec![json!([unit_name]), json!(false), json!(true)],
                Some("asbb"),
            )
            .await?;
        }
        UnitAction::Disable => {
            dbus.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "DisableUnitFiles",
                vec![json!([unit_name]), json!(false)],
                Some("asb"),
            )
            .await?;
        }
        UnitAction::Mask => {
            dbus.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "MaskUnitFiles",
                vec![json!([unit_name]), json!(false), json!(true)],
                Some("asbb"),
            )
            .await?;
        }
        UnitAction::Unmask => {
            dbus.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "UnmaskUnitFiles",
                vec![json!([unit_name]), json!(false)],
                Some("asb"),
            )
            .await?;
        }
        UnitAction::ResetFailed => {
            dbus.call(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "ResetFailedUnit",
                vec![json!(unit_name)],
                Some("s"),
            )
            .await?;
        }
    }
    Ok(())
}

async fn start_journal_stream(
    state: Arc<BackendState>,
    session_id: u64,
    rt: Arc<SessionRuntime>,
    unit_filter: Option<String>,
    priority_max: Option<u8>,
    range: JournalTimeRange,
    lines: usize,
) {
    if let Some(prev) = rt.journal_task.lock().await.take() {
        prev.abort();
    }

    let mut args = vec![
        "journalctl".to_owned(),
        "--no-pager".to_owned(),
        "-o".to_owned(),
        "json".to_owned(),
    ];

    match range {
        JournalTimeRange::LiveTail => {
            args.push("-f".to_owned());
            args.push("-n".to_owned());
            args.push(lines.to_string());
        }
        JournalTimeRange::CurrentBoot => {
            args.push("-b".to_owned());
            args.push("-n".to_owned());
            args.push("500".to_owned());
        }
        JournalTimeRange::LastHour => {
            args.push("--since".to_owned());
            args.push("1 hour ago".to_owned());
            args.push("-n".to_owned());
            args.push("800".to_owned());
        }
        JournalTimeRange::Last24Hours => {
            args.push("--since".to_owned());
            args.push("24 hours ago".to_owned());
            args.push("-n".to_owned());
            args.push("1000".to_owned());
        }
        JournalTimeRange::Last7Days => {
            args.push("--since".to_owned());
            args.push("7 days ago".to_owned());
            args.push("-n".to_owned());
            args.push("1000".to_owned());
        }
        JournalTimeRange::All => {
            args.push("-n".to_owned());
            args.push("1000".to_owned());
        }
    }

    if let Some(unit) = unit_filter.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.push("-u".to_owned());
        args.push(unit.to_owned());
    }
    if let Some(prio) = priority_max.filter(|&p| p < 7) {
        args.push("-p".to_owned());
        args.push(prio.to_string());
    }

    let mut opts = StreamOpenOptions::spawn(args);
    opts.superuser = Some("try".into());
    opts.err = Some("out".into());

    state.emit(UiEvent::JournalEntries {
        session_id,
        entries: Vec::new(),
        reset: true,
    });

    let mut stream = match StreamChannel::open(&rt.client, opts).await {
        Ok(s) => s,
        Err(err) => {
            state.emit(UiEvent::JournalStopped {
                session_id,
                reason: Some(format!("failed to start journalctl: {err}")),
            });
            return;
        }
    };

    let st = Arc::clone(&state);
    let task = tokio::spawn(async move {
        let mut line_buf = Vec::<u8>::new();
        while let Some(ev) = stream.recv().await {
            match ev {
                StreamEvent::Data(chunk) => {
                    line_buf.extend_from_slice(&chunk);
                    let mut batch = Vec::new();
                    while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = line_buf.drain(..=pos).collect();
                        if let Some(entry) = parse_journal_json_line(&line) {
                            batch.push(entry);
                        }
                    }
                    if !batch.is_empty() {
                        st.emit(UiEvent::JournalEntries {
                            session_id,
                            entries: batch,
                            reset: false,
                        });
                    }
                }
                StreamEvent::Done => {}
                StreamEvent::Closed {
                    exit_status,
                    message,
                    problem,
                    ..
                } => {
                    if !line_buf.is_empty()
                        && let Some(entry) = parse_journal_json_line(&line_buf)
                    {
                        st.emit(UiEvent::JournalEntries {
                            session_id,
                            entries: vec![entry],
                            reset: false,
                        });
                    }
                    let reason = if exit_status == Some(0) && problem.is_none() {
                        None
                    } else {
                        message.or(problem).or_else(|| {
                            exit_status.map(|c| format!("journalctl exited with status {c}"))
                        })
                    };
                    st.emit(UiEvent::JournalStopped { session_id, reason });
                    break;
                }
            }
        }
    });

    *rt.journal_task.lock().await = Some(task);
}

pub(crate) fn parse_journal_json_line(line: &[u8]) -> Option<JournalEntry> {
    let trimmed = line.trim_ascii();
    if trimmed.is_empty() {
        return None;
    }
    let Ok(val) = serde_json::from_slice::<Value>(trimmed) else {
        return Some(JournalEntry {
            timestamp_display: "--:--:--".into(),
            priority: 6,
            unit: "journal".into(),
            message: String::from_utf8_lossy(trimmed).into_owned(),
            pid: String::new(),
            boot_id: String::new(),
            syslog_identifier: String::new(),
            raw_json: String::from_utf8_lossy(trimmed).into_owned(),
        });
    };

    let ts_usec = val
        .get("__REALTIME_TIMESTAMP")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let timestamp_display = format_unix_usec(ts_usec);

    let priority = val
        .get("PRIORITY")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(6);

    let unit = val
        .get("_SYSTEMD_UNIT")
        .or_else(|| val.get("SYSLOG_IDENTIFIER"))
        .or_else(|| val.get("_COMM"))
        .and_then(Value::as_str)
        .unwrap_or("kernel")
        .to_owned();

    let message = match val.get("MESSAGE") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(bytes)) => {
            let raw: Vec<u8> = bytes
                .iter()
                .filter_map(|b| b.as_u64().and_then(|n| u8::try_from(n).ok()))
                .collect();
            String::from_utf8_lossy(&raw).into_owned()
        }
        _ => String::new(),
    };

    let pid = val
        .get("_PID")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let boot_id = val
        .get("_BOOT_ID")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let syslog_identifier = val
        .get("SYSLOG_IDENTIFIER")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let raw_json = serde_json::to_string_pretty(&val).unwrap_or_default();

    Some(JournalEntry {
        timestamp_display,
        priority,
        unit,
        message,
        pid,
        boot_id,
        syslog_identifier,
        raw_json,
    })
}

fn format_unix_usec(usec: u64) -> String {
    if usec == 0 {
        return "--:--:--".into();
    }
    let secs = (usec / 1_000_000) % 86400;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    let ms = (usec % 1_000_000) / 1000;
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

async fn open_terminal_session(
    state: Arc<BackendState>,
    session_id: u64,
    rt: Arc<SessionRuntime>,
    cols: u16,
    rows: u16,
    shell: Option<String>,
) {
    if let Some(prev) = rt.terminal_tx.lock().await.take() {
        let _ = prev.send(TerminalControl::Close);
    }

    let spawn_args = match shell {
        Some(s) => vec![s],
        None => vec![
            "/bin/sh".into(),
            "-c".into(),
            "exec \"${SHELL:-/bin/bash}\" -l".into(),
        ],
    };

    let mut opts = StreamOpenOptions::pty(spawn_args, rows.max(4), cols.max(10));
    opts.superuser = rt.superuser_opt().await;

    let mut stream = match StreamChannel::open(&rt.client, opts).await {
        Ok(s) => s,
        Err(err) => {
            state.emit(UiEvent::TerminalClosed {
                session_id,
                exit_status: None,
                message: Some(format!("failed to open PTY stream: {err}")),
            });
            return;
        }
    };

    let pid = stream.pid();
    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<TerminalControl>();
    *rt.terminal_tx.lock().await = Some(ctrl_tx);

    state.emit(UiEvent::TerminalOpened { session_id, pid });

    let st = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                ctrl = ctrl_rx.recv() => {
                    match ctrl {
                        Some(TerminalControl::Input(bytes)) => {
                            if stream.write(bytes).await.is_err() {
                                break;
                            }
                        }
                        Some(TerminalControl::Resize(c, r)) => {
                            let _ = stream.resize(r.max(4), c.max(10)).await;
                        }
                        Some(TerminalControl::Close) | None => {
                            let _ = stream.close().await;
                            break;
                        }
                    }
                }
                ev = stream.recv() => {
                    match ev {
                        Some(StreamEvent::Data(bytes)) => {
                            st.emit(UiEvent::TerminalOutput {
                                session_id,
                                bytes: bytes.to_vec(),
                            });
                        }
                        Some(StreamEvent::Done) => {}
                        Some(StreamEvent::Closed { exit_status, message, problem, .. }) => {
                            st.emit(UiEvent::TerminalClosed {
                                session_id,
                                exit_status,
                                message: message.or(problem),
                            });
                            break;
                        }
                        None => {
                            st.emit(UiEvent::TerminalClosed {
                                session_id,
                                exit_status: None,
                                message: Some("terminal stream disconnected".into()),
                            });
                            break;
                        }
                    }
                }
            }
        }
    });
}

struct PluginPtyLaunch {
    package: String,
    spawn: Vec<String>,
    environ: Vec<String>,
    cols: u16,
    rows: u16,
}

async fn open_plugin_pty_session(
    state: Arc<BackendState>,
    session_id: u64,
    rt: Arc<SessionRuntime>,
    launch: PluginPtyLaunch,
) {
    let PluginPtyLaunch {
        package,
        spawn,
        environ,
        cols,
        rows,
    } = launch;
    if let Some(prev) = rt.plugin_pty_tx.lock().await.take() {
        let _ = prev.send(TerminalControl::Close);
    }

    let mut opts = StreamOpenOptions::pty(spawn, rows.max(4), cols.max(10));
    if !environ.is_empty() {
        opts.environ = environ;
    }
    opts.superuser = rt.superuser_opt().await;

    let mut stream = match StreamChannel::open(&rt.client, opts).await {
        Ok(s) => s,
        Err(err) => {
            state.emit(UiEvent::PluginPtyClosed {
                session_id,
                exit_status: None,
                message: Some(format!("failed to start {package} PTY: {err}")),
            });
            return;
        }
    };

    let pid = stream.pid();
    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<TerminalControl>();
    *rt.plugin_pty_tx.lock().await = Some(ctrl_tx);

    state.emit(UiEvent::PluginPtyOpened {
        session_id,
        package,
        pid,
    });

    let st = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                ctrl = ctrl_rx.recv() => {
                    match ctrl {
                        Some(TerminalControl::Input(bytes)) => {
                            if stream.write(bytes).await.is_err() {
                                break;
                            }
                        }
                        Some(TerminalControl::Resize(c, r)) => {
                            let _ = stream.resize(r.max(4), c.max(10)).await;
                        }
                        Some(TerminalControl::Close) | None => {
                            let _ = stream.close().await;
                            break;
                        }
                    }
                }
                ev = stream.recv() => {
                    match ev {
                        Some(StreamEvent::Data(bytes)) => {
                            st.emit(UiEvent::PluginPtyOutput {
                                session_id,
                                bytes: bytes.to_vec(),
                            });
                        }
                        Some(StreamEvent::Done) => {}
                        Some(StreamEvent::Closed { exit_status, message, problem, .. }) => {
                            st.emit(UiEvent::PluginPtyClosed {
                                session_id,
                                exit_status,
                                message: message.or(problem),
                            });
                            break;
                        }
                        None => {
                            st.emit(UiEvent::PluginPtyClosed {
                                session_id,
                                exit_status: None,
                                message: Some("plugin PTY stream disconnected".into()),
                            });
                            break;
                        }
                    }
                }
            }
        }
    });
}

fn expand_home_path(raw: &str) -> std::path::PathBuf {
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    if raw == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    std::path::PathBuf::from(raw)
}
