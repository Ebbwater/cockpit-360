//! Panel-local state for the EbbTop view: wraps
//! [`ebbtop_core::history::State`] (the shared client snapshot/history) with
//! the selection, pin, filter and sort choices that belong to this panel
//! rather than to the connection.
//!
//! This module owns no connection and performs no I/O. The caller feeds it
//! [`ebbtop_core::client::Event`]s (see [`EbbtopPanelState::apply`]) and tells
//! the client loop about selection changes through
//! [`EbbtopPanelState::select`], which mirrors the selection into
//! [`ebbtop_core::client::ClientConfig::detail_pid`] so the 1 s session loop
//! polls per-process detail for exactly that pid. Note the asymmetry:
//! `apply` cannot update that atomic (it is not given the config), so a
//! selection cleared by reconciliation inside `apply` only clears this
//! struct's fields — the caller must re-sync the atomic (e.g. by calling
//! `select(self.selected_pid, cfg)` after `apply`) before the client loop
//! stops polling the vanished pid.

use std::sync::atomic::Ordering;

use ebbtop_core::client::{ClientConfig, Event, NO_DETAIL_PID};
use ebbtop_core::history::{Conn, State};
use ebbtop_core::view::{self, SortKey, WorkloadSortKey};
use ebbtop_core::wire::{KillJob, KillSignal, Process};

/// A connected panel whose newest sample is older than this is `STALE`
/// rather than `LIVE`. Mirrors the 2 s gap/samples cadence upstream.
const STALE_MS: i64 = 2000;

/// Selection, pin, filter and sort state for one EbbTop panel.
#[derive(Debug, Clone)]
pub struct EbbtopPanelState {
    /// Latest snapshot/history from the agent, fed by
    /// [`EbbtopPanelState::apply`].
    pub state: State,
    /// Currently selected process id, if any.
    pub selected_pid: Option<u32>,
    /// `start_time_ms` of the selected row as last seen (0 when nothing is
    /// selected, or when the agent did not report one). Refreshed from the
    /// newest row on every `apply` while the pid is still present, so a
    /// reused pid does not keep the previous process's start time.
    pub selected_start_ms: u64,
    /// Pinned process anchored on `(pid, start_time_ms)` so a recycled pid
    /// with a different start cannot inherit the pin. Kept (not cleared)
    /// when the process disappears; see [`EbbtopPanelState::pinned_gone`].
    pub pinned: Option<(u32, u64)>,
    /// Process-table filter text (name/user/pid substring, case-insensitive,
    /// as interpreted by `ebbtop_core::view::select_rows`).
    pub filter: String,
    /// Process-table sort column.
    pub sort_key: SortKey,
    /// Sort direction for the process table (and, by default, the workloads
    /// pane, which has no separate direction field here).
    pub sort_desc: bool,
    /// Workloads-pane sort column. Defaults to `Mem`, the order
    /// `group_by_workload` already emits.
    pub workload_sort: WorkloadSortKey,
    /// Whether the per-process detail pane is open. Set by `select`,
    /// cleared when the selected pid vanishes from the process list.
    pub detail_open: bool,
}

impl Default for EbbtopPanelState {
    fn default() -> Self {
        Self {
            state: State::default(),
            selected_pid: None,
            selected_start_ms: 0,
            pinned: None,
            filter: String::new(),
            // CPU descending, like `top`.
            sort_key: SortKey::Cpu,
            sort_desc: true,
            workload_sort: WorkloadSortKey::Mem,
            detail_open: false,
        }
    }
}

impl EbbtopPanelState {
    /// Feed one client event into the wrapped state, using
    /// [`ebbtop_core::client::now_ms`] as the client clock, then reconcile
    /// the selection against the newest process list.
    ///
    /// Reconciliation only runs when a process list has been received
    /// (`state.procs` is `Some`): the last list stays in place across a
    /// disconnect, and no list at all is not yet evidence that a selection
    /// is gone. When a list is present and the selected pid is absent from
    /// it, the selection is cleared (`selected_pid`/`selected_start_ms`
    /// reset, `detail_open` closed). The pin is *never* cleared here.
    pub fn apply(&mut self, ev: Event) {
        self.state.apply(ev, ebbtop_core::client::now_ms());
        self.reconcile_selection();
    }

    /// Connected and the newest sample arrived less than 2 s ago
    /// (client-clock based, so clock offset with the agent does not matter).
    pub fn is_live(&self, now_ms: u64) -> bool {
        matches!(self.state.conn, Conn::Connected)
            && self
                .state
                .since_new_sample_ms(now_ms)
                .is_some_and(|age| age < STALE_MS)
    }

    /// One-word connection status for the panel header:
    /// `LIVE` / `STALE` / `CONNECTING` / `DOWN: <reason>`, mirroring `Conn`.
    /// A connected client that has not received a sample yet reads as
    /// `CONNECTING`, exactly as upstream's status badge does.
    pub fn status_text(&self, now_ms: u64) -> String {
        match &self.state.conn {
            Conn::Connected => match self.state.since_new_sample_ms(now_ms) {
                Some(age) if age < STALE_MS => "LIVE".to_string(),
                Some(_) => "STALE".to_string(),
                None => "CONNECTING".to_string(),
            },
            Conn::Connecting { .. } => "CONNECTING".to_string(),
            Conn::Down { reason, .. } => format!("DOWN: {reason}"),
        }
    }

    /// Select `pid` (or clear the selection with `None`), taking
    /// `selected_start_ms` from the current process rows (0 when the pid is
    /// not in the current list or no list has arrived yet), mirroring the
    /// selection into `cfg.detail_pid` (`NO_DETAIL_PID` when `None`) so the
    /// client loop polls detail for exactly this pid, and opening the
    /// detail pane iff a pid was given. A pid that is not in the next
    /// process list is cleared again by the next [`Self::apply`].
    pub fn select(&mut self, pid: Option<u32>, cfg: &ClientConfig) {
        self.selected_pid = pid;
        self.selected_start_ms = pid
            .and_then(|p| self.row_for_pid(p))
            .map(|r| r.start_time_ms)
            .unwrap_or(0);
        cfg.detail_pid
            .store(pid.unwrap_or(NO_DETAIL_PID), Ordering::Relaxed);
        self.detail_open = pid.is_some();
    }

    /// Pin the selected process, anchored on `(pid, start_time_ms)` taken
    /// from its current row (falling back to `selected_start_ms` if the row
    /// is no longer present). Toggling the process that is already pinned
    /// unpins it, and toggling with no selection clears any existing pin.
    pub fn toggle_pin(&mut self) {
        let Some(pid) = self.selected_pid else {
            self.pinned = None;
            return;
        };
        let start = self
            .row_for_pid(pid)
            .map(|r| r.start_time_ms)
            .unwrap_or(self.selected_start_ms);
        let next = (pid, start);
        self.pinned = if self.pinned == Some(next) {
            None
        } else {
            Some(next)
        };
    }

    /// Whether a pin is set but its process is absent from the current
    /// rows — including the pid having been reused under a different start
    /// time, and the case where no process list has arrived yet. The pin
    /// itself is kept either way, so the caller can show it as gone
    /// (upstream renders `pinned <pid> (gone)`).
    pub fn pinned_gone(&self) -> bool {
        let Some((pid, start)) = self.pinned else {
            return false;
        };
        !self.state.procs.as_ref().is_some_and(|p| {
            p.rows
                .iter()
                .any(|r| r.pid == pid && r.start_time_ms == start)
        })
    }

    /// The kill job for the selected process, if one may be sent: a row for
    /// the selected pid must exist in the current list, it must not be
    /// root-owned, and the session must not be read-only. The row's current
    /// `start_time_ms` is passed through as-is — including 0 from an agent
    /// that does not report start times; the agent guards that case.
    pub fn kill_target(&self, signal: KillSignal) -> Option<KillJob> {
        if self.state.scope_read_only {
            return None;
        }
        let row = self.selected_row()?;
        if view::is_root_owned(&row.user) {
            return None;
        }
        Some(KillJob {
            pid: row.pid,
            start_time_ms: row.start_time_ms,
            signal,
        })
    }

    /// Why there is no kill target right now, for disabling the kill
    /// control with an explanation: `"read-only token"` (checked first, as
    /// upstream's kill gate does), then `"no process selected"`, then
    /// `"root-owned process"`. `None` exactly when [`Self::kill_target`]
    /// would return a job.
    pub fn kill_block_reason(&self) -> Option<&'static str> {
        if self.state.scope_read_only {
            return Some("read-only token");
        }
        let Some(row) = self.selected_row() else {
            return Some("no process selected");
        };
        if view::is_root_owned(&row.user) {
            return Some("root-owned process");
        }
        None
    }

    fn row_for_pid(&self, pid: u32) -> Option<&Process> {
        self.state
            .procs
            .as_ref()
            .and_then(|p| p.rows.iter().find(|r| r.pid == pid))
    }

    fn selected_row(&self) -> Option<&Process> {
        self.selected_pid.and_then(|pid| self.row_for_pid(pid))
    }

    fn reconcile_selection(&mut self) {
        let Some(pid) = self.selected_pid else {
            return;
        };
        // No process list yet: not evidence the selection is gone.
        if self.state.procs.is_none() {
            return;
        }
        match self.row_for_pid(pid) {
            Some(row) => {
                self.selected_start_ms = row.start_time_ms;
            }
            None => {
                self.selected_pid = None;
                self.selected_start_ms = 0;
                self.detail_open = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ebbtop_core::wire::{Metrics, Processes};
    use std::time::Duration;

    fn proc_row(pid: u32, user: &str, start_time_ms: u64) -> Process {
        Process {
            pid,
            name: format!("p{pid}"),
            cpu_usage: 1.0,
            mem_bytes: 4096,
            user: user.to_string(),
            state: "Sleeping".to_string(),
            start_time_ms,
            cgroup: String::new(),
            io_read_bps: None,
            io_write_bps: None,
        }
    }

    fn processes_event(rows: Vec<Process>) -> Event {
        Event::Processes {
            p: Processes {
                process_count: rows.len() as u64,
                rows,
                sampled_at_ms: 10_000,
            },
            recv_ms: 10_000,
        }
    }

    fn metrics_event(recv_ms: u64, sampled_at_ms: u64) -> Event {
        Event::Metrics {
            m: Metrics {
                sampled_at_ms,
                cpu_total: 10.0,
                cpu_per_core: vec![10.0],
                mem_total: 100,
                mem_used: 40,
                swap_total: 0,
                swap_used: 0,
                hostname: "test-host".to_string(),
                cpu_temp_c: None,
                disks: Vec::new(),
                networks: Vec::new(),
                gpus: None,
                load_avg: None,
                uptime_s: None,
                disk_io: Vec::new(),
                cpu_model: None,
                agent_version: None,
                boot_nonce: None,
                arch: None,
            },
            recv_ms,
        }
    }

    fn cfg() -> ClientConfig {
        ClientConfig::new("ws://127.0.0.1:45976/ws", None)
    }

    /// Panel state with `rows` as its current process list.
    fn panel_with(rows: Vec<Process>) -> EbbtopPanelState {
        let mut panel = EbbtopPanelState::default();
        panel.apply(processes_event(rows));
        panel
    }

    #[test]
    fn defaults_are_cpu_descending_with_no_selection() {
        let panel = EbbtopPanelState::default();
        assert_eq!(panel.sort_key, SortKey::Cpu);
        assert!(panel.sort_desc);
        assert_eq!(panel.workload_sort, WorkloadSortKey::Mem);
        assert_eq!(panel.selected_pid, None);
        assert_eq!(panel.selected_start_ms, 0);
        assert_eq!(panel.pinned, None);
        assert!(panel.filter.is_empty());
        assert!(!panel.detail_open);
        assert!(!panel.is_live(0));
        assert_eq!(panel.status_text(0), "CONNECTING");
        assert!(!panel.pinned_gone());
    }

    #[test]
    fn select_writes_detail_pid_atomic_and_opens_detail() {
        let cfg = cfg();
        let mut panel = panel_with(vec![
            proc_row(42, "alice", 1_700_000_002_500),
            proc_row(43, "alice", 111),
        ]);

        panel.select(Some(42), &cfg);
        assert_eq!(panel.selected_pid, Some(42));
        assert_eq!(panel.selected_start_ms, 1_700_000_002_500);
        assert_eq!(
            cfg.detail_pid.load(Ordering::Relaxed),
            42,
            "client loop must poll detail for the selected pid"
        );
        assert!(panel.detail_open);

        panel.select(None, &cfg);
        assert_eq!(panel.selected_pid, None);
        assert_eq!(panel.selected_start_ms, 0);
        assert_eq!(
            cfg.detail_pid.load(Ordering::Relaxed),
            NO_DETAIL_PID,
            "clearing the selection must stop detail polling"
        );
        assert!(!panel.detail_open);
    }

    #[test]
    fn select_unknown_pid_has_zero_start_until_next_apply_clears_it() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(1, "alice", 5)]);

        panel.select(Some(999), &cfg);
        assert_eq!(panel.selected_pid, Some(999));
        assert_eq!(panel.selected_start_ms, 0);
        assert_eq!(cfg.detail_pid.load(Ordering::Relaxed), 999);
        assert!(panel.detail_open);

        // The next process list has no pid 999: selection is reconciled away.
        panel.apply(processes_event(vec![proc_row(1, "alice", 5)]));
        assert_eq!(panel.selected_pid, None);
        assert!(!panel.detail_open);
    }

    #[test]
    fn kill_target_returns_job_for_user_process_including_zero_start() {
        let cfg = cfg();
        let mut panel = panel_with(vec![
            proc_row(42, "alice", 1_700_000_002_500),
            proc_row(43, "alice", 0),
        ]);

        panel.select(Some(42), &cfg);
        assert_eq!(panel.kill_block_reason(), None);
        assert_eq!(
            panel.kill_target(KillSignal::Term),
            Some(KillJob {
                pid: 42,
                start_time_ms: 1_700_000_002_500,
                signal: KillSignal::Term,
            })
        );

        // start_time_ms == 0 (unpatched agent): still a job, agent guards.
        panel.select(Some(43), &cfg);
        assert_eq!(
            panel.kill_target(KillSignal::Int),
            Some(KillJob {
                pid: 43,
                start_time_ms: 0,
                signal: KillSignal::Int,
            })
        );
        assert_eq!(panel.kill_block_reason(), None);
    }

    #[test]
    fn kill_target_is_none_for_root_owned() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(1, "root", 123)]);

        panel.select(Some(1), &cfg);
        assert_eq!(panel.kill_target(KillSignal::Term), None);
        assert_eq!(panel.kill_block_reason(), Some("root-owned process"));
    }

    #[test]
    fn kill_target_is_none_for_read_only_scope() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(42, "alice", 123)]);

        panel.select(Some(42), &cfg);
        assert!(panel.kill_target(KillSignal::Term).is_some());

        panel.state.scope_read_only = true;
        assert_eq!(panel.kill_target(KillSignal::Term), None);
        assert_eq!(panel.kill_block_reason(), Some("read-only token"));
    }

    #[test]
    fn kill_target_is_none_without_selection() {
        let panel = panel_with(vec![proc_row(42, "alice", 123)]);
        assert_eq!(panel.kill_target(KillSignal::Term), None);
        assert_eq!(panel.kill_block_reason(), Some("no process selected"));
    }

    #[test]
    fn selection_cleared_when_pid_vanishes() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(42, "alice", 100), proc_row(43, "alice", 200)]);
        panel.select(Some(42), &cfg);
        assert!(panel.detail_open);

        // Still present in the next list: selection survives (start refreshed).
        panel.apply(processes_event(vec![
            proc_row(42, "alice", 100),
            proc_row(43, "alice", 200),
        ]));
        assert_eq!(panel.selected_pid, Some(42));
        assert!(panel.detail_open);

        // Gone from the next list: selection and detail pane are cleared.
        panel.apply(processes_event(vec![proc_row(43, "alice", 200)]));
        assert_eq!(panel.selected_pid, None);
        assert_eq!(panel.selected_start_ms, 0);
        assert!(!panel.detail_open);
    }

    #[test]
    fn selection_survives_events_before_any_process_list() {
        let cfg = cfg();
        let mut panel = EbbtopPanelState::default();
        panel.select(Some(42), &cfg);

        // No process list has arrived yet: not evidence of disappearance.
        panel.apply(Event::Connected);
        panel.apply(metrics_event(10_000, 10_000));
        assert_eq!(panel.selected_pid, Some(42));
        assert!(panel.detail_open);
    }

    #[test]
    fn selection_start_refreshes_when_pid_is_reused() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(42, "alice", 100)]);
        panel.select(Some(42), &cfg);
        panel.toggle_pin();
        assert_eq!(panel.pinned, Some((42, 100)));
        assert!(!panel.pinned_gone());

        // Same pid, new start time: the pinned (pid, start) no longer
        // matches, so the pin reports gone, while the selection follows
        // the pid and picks up the new start.
        panel.apply(processes_event(vec![proc_row(42, "alice", 999)]));
        assert_eq!(panel.selected_pid, Some(42));
        assert_eq!(panel.selected_start_ms, 999);
        assert_eq!(panel.pinned, Some((42, 100)));
        assert!(panel.pinned_gone());
    }

    #[test]
    fn pinned_gone_after_process_disappears_but_pin_is_kept() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(42, "alice", 100), proc_row(43, "alice", 200)]);
        panel.select(Some(42), &cfg);
        panel.toggle_pin();
        assert_eq!(panel.pinned, Some((42, 100)));
        assert!(!panel.pinned_gone());

        panel.apply(processes_event(vec![proc_row(43, "alice", 200)]));
        assert_eq!(
            panel.pinned,
            Some((42, 100)),
            "pin is kept so the caller can show it as gone"
        );
        assert!(panel.pinned_gone());
    }

    #[test]
    fn toggle_pin_toggles_and_clears_without_selection() {
        let cfg = cfg();
        let mut panel = panel_with(vec![proc_row(42, "alice", 100)]);

        // No selection: clears (nothing to pin).
        panel.toggle_pin();
        assert_eq!(panel.pinned, None);

        panel.select(Some(42), &cfg);
        panel.toggle_pin();
        assert_eq!(panel.pinned, Some((42, 100)));
        panel.toggle_pin();
        assert_eq!(panel.pinned, None, "toggling the pinned process unpins it");

        panel.toggle_pin();
        assert_eq!(panel.pinned, Some((42, 100)));
        panel.select(None, &cfg);
        panel.toggle_pin();
        assert_eq!(panel.pinned, None, "no selection clears the pin");
    }

    #[test]
    fn status_text_transitions_connecting_live_stale_down() {
        let mut panel = EbbtopPanelState::default();
        assert_eq!(panel.status_text(0), "CONNECTING");
        assert!(!panel.is_live(0));

        // Connected but no sample yet: still CONNECTING.
        panel.apply(Event::Connected);
        assert_eq!(panel.status_text(10_000), "CONNECTING");
        assert!(!panel.is_live(10_000));

        // Sample received at client time 10_000.
        panel.apply(metrics_event(10_000, 10_000));
        assert_eq!(panel.status_text(10_500), "LIVE");
        assert!(panel.is_live(10_500));
        assert_eq!(panel.status_text(11_999), "LIVE");
        assert!(panel.is_live(11_999));

        // 2 s without a new sample: STALE (boundary is exclusive).
        assert_eq!(panel.status_text(12_000), "STALE");
        assert!(!panel.is_live(12_000));
        assert_eq!(panel.status_text(60_000), "STALE");

        panel.apply(Event::Disconnected {
            reason: "connection refused".to_string(),
            retry_in: Duration::from_millis(500),
        });
        assert_eq!(panel.status_text(60_000), "DOWN: connection refused");
        assert!(!panel.is_live(60_000));

        panel.apply(Event::Connecting { attempt: 3 });
        assert_eq!(panel.status_text(60_000), "CONNECTING");
    }
}
