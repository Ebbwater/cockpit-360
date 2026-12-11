//! EbbTop processes panel: workload roll-up, sortable process table, and a
//! per-process detail inspector. Pure rendering against
//! `ebbtop_core::history::State`; actions are returned to the caller, which
//! owns any backend work (kill requests, navigation).

use egui::{Grid, Margin, RichText, Sense, Stroke, Ui};

use ebbtop_core::view::{self, WorkloadSortKey};
use ebbtop_core::wire::KillSignal;

pub use ebbtop_core::view::SortKey;

use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{badge_chip, cockpit_card, hscroll_table, kv_row};

const MAX_RENDER_ROWS: usize = 300;

/// Local view state for the processes panel. `sort_key`/`sort_desc` are the
/// process-table sort, driven by header clicks.
#[derive(Debug, Clone)]
pub struct EbbtopProcessesUiState {
    pub selected_pid: Option<u32>,
    pub pinned: Option<(u32, u64)>,
    pub filter: String,
    pub sort_key: SortKey,
    pub sort_desc: bool,
}

impl Default for EbbtopProcessesUiState {
    fn default() -> Self {
        Self {
            selected_pid: None,
            pinned: None,
            filter: String::new(),
            sort_key: SortKey::Cpu,
            sort_desc: true,
        }
    }
}

/// Actions requested from the panel; the caller executes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EbbtopProcessAction {
    Kill {
        pid: u32,
        start_ms: u64,
        signal: ebbtop_core::wire::KillSignal,
    },
    OpenUnit(String),
    JumpLogs(u32),
}

/// Prefer a resolved container name over `libpod-<id>`; anything else uses
/// the compact id-only label from `ebbtop_core::view`.
fn workload_display(state: &ebbtop_core::history::State, key: &str) -> String {
    if let Some(id) = key.strip_prefix("libpod-")
        && let Some(label) = state.container_labels.get(id)
        && !label.name.is_empty()
    {
        return label.name.clone();
    }
    view::workload_label(key)
}

fn workload_hover(state: &ebbtop_core::history::State, key: &str) -> String {
    if let Some(id) = key.strip_prefix("libpod-") {
        if let Some(label) = state.container_labels.get(id) {
            let mut hover = id.to_string();
            if !label.image.is_empty() {
                hover.push_str(&format!(" ({})", label.image));
            }
            if let Some(created) = view::created_date(label.created) {
                hover.push_str(&format!(" · created {created}"));
            }
            return hover;
        }
        if !state.container_labels.is_empty() {
            return format!("{id} · unresolved container");
        }
        return String::new();
    }
    if key.is_empty() {
        String::new()
    } else {
        key.to_string()
    }
}

fn row_workload_key(
    state: &ebbtop_core::history::State,
    idx: usize,
    row: &ebbtop_core::wire::Process,
) -> String {
    state
        .row_workload
        .get(idx)
        .cloned()
        .unwrap_or_else(|| view::workload_key(&row.cgroup))
}

/// A workload-row click sets `st.filter` to the workload label. The process
/// filter in `select_rows_by` only matches name/user/pid, so a filter that
/// exactly equals a workload's key or displayed label is treated as a
/// workload filter instead of a text filter.
fn matching_workload_key(state: &ebbtop_core::history::State, filter: &str) -> Option<String> {
    let f = filter.trim();
    if f.is_empty() {
        return None;
    }
    state
        .workloads
        .iter()
        .find(|g| {
            g.key == f || workload_display(state, &g.key) == f || view::workload_label(&g.key) == f
        })
        .map(|g| g.key.clone())
}

/// Move the pinned row to the front of the filtered/sorted index. The pin is
/// anchored on start time, so a recycled pid does not inherit it.
fn pinned_first(
    rows: &[ebbtop_core::wire::Process],
    idx: Vec<usize>,
    pin: Option<(u32, u64)>,
) -> Vec<usize> {
    let Some((pid, start)) = pin else {
        return idx;
    };
    let Some(pos) = idx
        .iter()
        .position(|&ri| rows[ri].pid == pid && rows[ri].start_time_ms == start)
    else {
        return idx;
    };
    let mut out = Vec::with_capacity(idx.len());
    out.push(idx[pos]);
    out.extend(
        idx.into_iter()
            .enumerate()
            .filter_map(|(i, ri)| (i != pos).then_some(ri)),
    );
    out
}

/// Default direction for a freshly clicked process-table sort header:
/// numbers start high-first, text starts A-Z.
fn default_desc(key: SortKey) -> bool {
    matches!(
        key,
        SortKey::Cpu | SortKey::Mem | SortKey::IoRead | SortKey::IoWrite
    )
}

/// `WorkloadSortKey` is not serde-serializable, so the egui-persisted
/// workload sort stores this discriminant instead.
fn workload_sort_key_to_u8(key: WorkloadSortKey) -> u8 {
    match key {
        WorkloadSortKey::Name => 0,
        WorkloadSortKey::Pids => 1,
        WorkloadSortKey::Cpu => 2,
        WorkloadSortKey::Mem => 3,
        WorkloadSortKey::IoRead => 4,
        WorkloadSortKey::IoWrite => 5,
    }
}

fn workload_sort_key_from_u8(v: u8) -> WorkloadSortKey {
    match v {
        0 => WorkloadSortKey::Name,
        1 => WorkloadSortKey::Pids,
        2 => WorkloadSortKey::Cpu,
        4 => WorkloadSortKey::IoRead,
        5 => WorkloadSortKey::IoWrite,
        _ => WorkloadSortKey::Mem,
    }
}

fn default_desc_workload(key: WorkloadSortKey) -> bool {
    matches!(
        key,
        WorkloadSortKey::Cpu
            | WorkloadSortKey::Mem
            | WorkloadSortKey::Pids
            | WorkloadSortKey::IoRead
            | WorkloadSortKey::IoWrite
    )
}

fn sort_header_label(name: &str, active: bool, desc: bool) -> String {
    if active {
        format!("{name} {}", if desc { "▼" } else { "▲" })
    } else {
        name.to_string()
    }
}

fn header_cell_button(
    ui: &mut Ui,
    palette: &CockpitPalette,
    label: String,
    active: bool,
) -> egui::Response {
    let color = if active {
        palette.accent
    } else {
        palette.text_primary
    };
    ui.small_button(RichText::new(label).strong().color(color))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn plain_cell(ui: &mut Ui, text: RichText) {
    ui.add(egui::Label::new(text).selectable(false));
}

fn clickable_cell(ui: &mut Ui, text: RichText) -> bool {
    ui.add(
        egui::Label::new(text)
            .selectable(false)
            .sense(Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

/// Why the kill action is unavailable for one row, or `None` when offered.
/// Read-only wins over the row-level reasons.
fn kill_gate(user: &str, start_time_ms: u64, read_only: bool) -> Option<&'static str> {
    if read_only {
        return Some("Unavailable in read-only scope");
    }
    if view::is_root_owned(user) {
        return Some("Unavailable for root-owned processes");
    }
    if start_time_ms == 0 {
        return Some("Unavailable: process start time not reported");
    }
    None
}

pub fn render_ebbtop_processes(
    ui: &mut Ui,
    palette: &CockpitPalette,
    st: &mut EbbtopProcessesUiState,
    state: &ebbtop_core::history::State,
) -> Vec<EbbtopProcessAction> {
    let mut actions: Vec<EbbtopProcessAction> = Vec::new();

    let rows: &[ebbtop_core::wire::Process] = state
        .procs
        .as_ref()
        .map(|p| p.rows.as_slice())
        .unwrap_or(&[]);
    let total = rows.len();
    let mem_total = state.metrics.as_ref().map(|m| m.mem_total).unwrap_or(0);
    let scope_read_only = state.scope_read_only;

    let workload_filter = matching_workload_key(state, &st.filter);
    let mut ordered: Vec<usize> = if let Some(key) = &workload_filter {
        let mut v = view::select_rows_by(rows, "", st.sort_key, st.sort_desc, &|k: &str| {
            workload_display(state, k)
        });
        v.retain(|&i| row_workload_key(state, i, &rows[i]) == *key);
        v
    } else {
        view::select_rows_by(rows, &st.filter, st.sort_key, st.sort_desc, &|k: &str| {
            workload_display(state, k)
        })
    };
    ordered = pinned_first(rows, ordered, st.pinned);
    let filtered_count = ordered.len();

    let pinned_gone = st.pinned.is_some_and(|(pid, start)| {
        !rows
            .iter()
            .any(|r| r.pid == pid && r.start_time_ms == start)
    });
    let pin_candidate = st.selected_pid.and_then(|pid| {
        rows.iter()
            .find(|r| r.pid == pid)
            .map(|r| (pid, r.start_time_ms))
    });
    let filter_snapshot = st.filter.clone();
    let pin_snapshot = st.pinned;
    // Workload-row clicks in the body stage their filter change here; it is
    // applied after `cockpit_card` returns (see the field split below).
    let mut pending_filter: Option<String> = None;
    // Split the field borrows so the header and body closures capture
    // disjoint fields: the header owns `filter`/`pinned`, the body owns
    // selection and sort. The body reads filter/pin via the snapshots above.
    let EbbtopProcessesUiState {
        selected_pid,
        pinned,
        filter,
        sort_key,
        sort_desc,
    } = st;

    cockpit_card(
        ui,
        palette,
        "Processes — EbbTop",
        |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut *filter)
                    .desired_width(210.0)
                    .hint_text("Filter by name, user, pid or workload"),
            )
            .accessible_name("Filter processes");
            badge_chip(
                ui,
                palette,
                &format!("{filtered_count} / {total}"),
                StatusTone::Neutral,
            );

            let is_pinned_sel = pin_candidate.is_some() && *pinned == pin_candidate;
            let pin_label = if is_pinned_sel { "Unpin" } else { "Pin" };
            let pin_resp = ui.add_enabled(pin_candidate.is_some(), egui::Button::new(pin_label));
            let pin_resp = if pin_candidate.is_some() {
                pin_resp.on_hover_text("Pin the selected process so it stays first")
            } else {
                pin_resp.on_disabled_hover_text("Select a process to pin it")
            };
            if pin_resp
                .accessible_name(if is_pinned_sel {
                    "Unpin selected process"
                } else {
                    "Pin selected process"
                })
                .clicked()
                && let Some(candidate) = pin_candidate
            {
                *pinned = if *pinned == Some(candidate) {
                    None
                } else {
                    Some(candidate)
                };
            }

            if let Some((pid, _)) = *pinned {
                let (text, color) = if pinned_gone {
                    (format!("pinned {pid} (gone)"), palette.warning)
                } else {
                    (format!("pinned {pid}"), palette.accent)
                };
                let resp = ui
                    .add(
                        egui::Label::new(RichText::new(text).monospace().color(color))
                            .sense(Sense::click()),
                    )
                    .on_hover_text("Unpin process")
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    *pinned = None;
                }
            }

            if scope_read_only {
                badge_chip(ui, palette, "read-only scope", StatusTone::Warning);
            }
        },
        |ui| {
            // Workload roll-up above the table, when the window is tall
            // enough that it does not push the processes offscreen.
            if !state.workloads.is_empty() && ui.available_height() > 240.0 {
                ui.label(
                    RichText::new("Workloads")
                        .strong()
                        .size(palette.pt(12.5))
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);

                // Workload sort is view-local egui state (RSS descending by
                // default, matching `group_by_workload`); header clicks
                // update it for the next frame.
                let wl_sort_id = ui.make_persistent_id("ebbtop_workload_sort");
                let (mut wl_key, mut wl_desc) = ui
                    .ctx()
                    .data_mut(|d| d.get_persisted::<(u8, bool)>(wl_sort_id))
                    .map(|(v, desc)| (workload_sort_key_from_u8(v), desc))
                    .unwrap_or((WorkloadSortKey::Mem, true));
                let mut groups = state.workloads.clone();
                view::sort_workloads_by(&mut groups, wl_key, wl_desc, &|k: &str| {
                    workload_display(state, k)
                });

                hscroll_table(ui, "ebbtop_workloads_table", |ui| {
                    Grid::new("ebbtop_workloads_grid")
                        .num_columns(6)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            let cols: [(&str, WorkloadSortKey); 6] = [
                                ("Workload", WorkloadSortKey::Name),
                                ("Pids", WorkloadSortKey::Pids),
                                ("CPU%", WorkloadSortKey::Cpu),
                                ("RSS", WorkloadSortKey::Mem),
                                ("IO Read", WorkloadSortKey::IoRead),
                                ("IO Write", WorkloadSortKey::IoWrite),
                            ];
                            for (name, key) in cols {
                                let active = wl_key == key;
                                let resp = header_cell_button(
                                    ui,
                                    palette,
                                    sort_header_label(name, active, wl_desc),
                                    active,
                                );
                                let resp = if matches!(
                                    key,
                                    WorkloadSortKey::IoRead | WorkloadSortKey::IoWrite
                                ) {
                                    resp.on_hover_text("Block-layer I/O rate; — when unavailable")
                                } else {
                                    resp
                                };
                                if resp.clicked() {
                                    if active {
                                        wl_desc = !wl_desc;
                                    } else {
                                        wl_key = key;
                                        wl_desc = default_desc_workload(key);
                                    }
                                }
                            }
                            ui.end_row();

                            for g in &groups {
                                let label = workload_display(state, &g.key);
                                let is_active = filter_snapshot.trim() == label
                                    || filter_snapshot.trim() == g.key;
                                let label_color = if is_active {
                                    palette.accent
                                } else {
                                    palette.text_primary
                                };
                                let mut row_clicked = clickable_cell(
                                    ui,
                                    RichText::new(label.clone()).monospace().color(label_color),
                                );
                                row_clicked |= clickable_cell(
                                    ui,
                                    RichText::new(g.pids.to_string())
                                        .monospace()
                                        .color(palette.text_secondary),
                                );
                                row_clicked |= clickable_cell(
                                    ui,
                                    RichText::new(format!("{:.1}", g.cpu_usage))
                                        .monospace()
                                        .color(palette.text_secondary),
                                );
                                row_clicked |= clickable_cell(
                                    ui,
                                    RichText::new(view::bytes(g.mem_bytes))
                                        .monospace()
                                        .color(palette.text_secondary),
                                );
                                row_clicked |= clickable_cell(
                                    ui,
                                    RichText::new(view::io_rate(g.io_read_bps))
                                        .monospace()
                                        .color(palette.text_secondary),
                                );
                                row_clicked |= clickable_cell(
                                    ui,
                                    RichText::new(view::io_rate(g.io_write_bps))
                                        .monospace()
                                        .color(palette.text_secondary),
                                );
                                if row_clicked {
                                    // Applied to `filter` after the card:
                                    // the header closure owns that borrow.
                                    pending_filter = Some(
                                        if filter_snapshot.trim() == label
                                            || filter_snapshot.trim() == g.key
                                        {
                                            String::new()
                                        } else {
                                            label.clone()
                                        },
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
                ui.ctx().data_mut(|d| {
                    d.insert_persisted(wl_sort_id, (workload_sort_key_to_u8(wl_key), wl_desc))
                });
                ui.add_space(8.0);
            }

            if total == 0 {
                ui.label(RichText::new("Waiting for EbbTop agent…").color(palette.text_secondary));
                return;
            }
            if filtered_count == 0 {
                ui.label(RichText::new("No processes match filter").color(palette.text_secondary));
                return;
            }

            hscroll_table(ui, "ebbtop_processes_table", |ui| {
                Grid::new("ebbtop_processes_grid")
                    .num_columns(10)
                    .striped(true)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        let cols: [(&str, SortKey); 10] = [
                            ("PID", SortKey::Pid),
                            ("Name", SortKey::Name),
                            ("User", SortKey::User),
                            ("State", SortKey::State),
                            ("CPU%", SortKey::Cpu),
                            ("MEM%", SortKey::Mem),
                            ("RSS", SortKey::Mem),
                            ("IO Read", SortKey::IoRead),
                            ("IO Write", SortKey::IoWrite),
                            ("Workload", SortKey::Workload),
                        ];
                        for (name, key) in cols {
                            let active = *sort_key == key;
                            let resp = header_cell_button(
                                ui,
                                palette,
                                sort_header_label(name, active, *sort_desc),
                                active,
                            );
                            let resp = if matches!(key, SortKey::IoRead | SortKey::IoWrite) {
                                resp.on_hover_text("Block-layer I/O rate; — when unavailable")
                            } else {
                                resp
                            };
                            if resp.clicked() {
                                if active {
                                    *sort_desc = !*sort_desc;
                                } else {
                                    *sort_key = key;
                                    *sort_desc = default_desc(key);
                                }
                            }
                        }
                        ui.end_row();

                        for &ri in ordered.iter().take(MAX_RENDER_ROWS) {
                            let r = &rows[ri];
                            let is_sel = *selected_pid == Some(r.pid);
                            let is_pinned = pin_snapshot == Some((r.pid, r.start_time_ms));
                            let pid_color = if is_sel || is_pinned {
                                palette.accent
                            } else {
                                palette.text_secondary
                            };

                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(r.pid.to_string())
                                        .monospace()
                                        .strong()
                                        .color(pid_color),
                                )
                                .clicked()
                            {
                                *selected_pid = Some(r.pid);
                            }
                            if clickable_cell(
                                ui,
                                RichText::new(&r.name).color(if is_sel {
                                    palette.accent
                                } else {
                                    palette.text_primary
                                }),
                            ) {
                                *selected_pid = Some(r.pid);
                            }
                            plain_cell(
                                ui,
                                RichText::new(&r.user).monospace().color(
                                    if view::is_root_owned(&r.user) {
                                        palette.warning
                                    } else {
                                        palette.text_secondary
                                    },
                                ),
                            );
                            plain_cell(
                                ui,
                                RichText::new(view::state_letter(&r.state))
                                    .monospace()
                                    .color(palette.text_secondary),
                            );
                            plain_cell(
                                ui,
                                RichText::new(format!("{:.1}", r.cpu_usage))
                                    .monospace()
                                    .color(palette.text_primary),
                            );
                            let mem_pct = if mem_total > 0 {
                                format!("{:.1}", r.mem_bytes as f64 * 100.0 / mem_total as f64)
                            } else {
                                "—".to_string()
                            };
                            plain_cell(
                                ui,
                                RichText::new(mem_pct)
                                    .monospace()
                                    .color(palette.text_primary),
                            );
                            plain_cell(
                                ui,
                                RichText::new(view::bytes(r.mem_bytes))
                                    .monospace()
                                    .color(palette.text_secondary),
                            );
                            plain_cell(
                                ui,
                                RichText::new(view::io_rate(r.io_read_bps))
                                    .monospace()
                                    .color(palette.text_secondary),
                            );
                            plain_cell(
                                ui,
                                RichText::new(view::io_rate(r.io_write_bps))
                                    .monospace()
                                    .color(palette.text_secondary),
                            );
                            let wk = row_workload_key(state, ri, r);
                            let wl_label = workload_display(state, &wk);
                            let hover = workload_hover(state, &wk);
                            let resp = ui.add(
                                egui::Label::new(
                                    RichText::new(wl_label)
                                        .monospace()
                                        .color(palette.text_secondary),
                                )
                                .selectable(false),
                            );
                            if !hover.is_empty() {
                                resp.on_hover_text(hover);
                            }
                            ui.end_row();
                        }
                    });
            });

            // Detail inspector for the selected row.
            let selected = (*selected_pid)
                .and_then(|pid| rows.iter().position(|r| r.pid == pid).map(|idx| (pid, idx)));
            match selected {
                None => {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Select a process to inspect it.").color(palette.text_muted),
                    );
                }
                Some((sel_pid, row_idx)) => {
                    let row = &rows[row_idx];
                    let wk = row_workload_key(state, row_idx, row);
                    let detail = state
                        .proc_detail
                        .as_ref()
                        .filter(|d| d.process.pid == sel_pid);

                    let (name, user, state_str, cpu_usage, rss_bytes, command) =
                        if let Some(d) = detail {
                            let p = &d.process;
                            (
                                if !p.name.is_empty() {
                                    p.name.clone()
                                } else {
                                    row.name.clone()
                                },
                                if !row.user.is_empty() {
                                    row.user.clone()
                                } else if p.user_id != 0 {
                                    p.user_id.to_string()
                                } else {
                                    String::new()
                                },
                                if !p.status.is_empty() {
                                    p.status.clone()
                                } else {
                                    row.state.clone()
                                },
                                p.cpu_usage,
                                p.mem_bytes,
                                p.command.clone(),
                            )
                        } else {
                            (
                                row.name.clone(),
                                row.user.clone(),
                                row.state.clone(),
                                row.cpu_usage,
                                row.mem_bytes,
                                String::new(),
                            )
                        };
                    let state_display = if state_str.is_empty() {
                        "—".to_string()
                    } else {
                        format!("{state_str} ({})", view::state_letter(&state_str))
                    };
                    let user_display = if user.is_empty() {
                        "—".to_string()
                    } else {
                        user.clone()
                    };
                    let mem_pct = if mem_total > 0 {
                        format!("{:.1}%", rss_bytes as f64 * 100.0 / mem_total as f64)
                    } else {
                        "—".to_string()
                    };
                    let kill_reason =
                        kill_gate(&row.user, row.start_time_ms, state.scope_read_only);
                    let has_detail = detail.is_some();

                    ui.add_space(10.0);
                    egui::Frame::new()
                        .fill(palette.well_bg)
                        .stroke(Stroke::new(1.0, palette.border))
                        .corner_radius(6.0)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Process detail")
                                    .strong()
                                    .size(palette.pt(12.5))
                                    .color(palette.text_primary),
                            );
                            ui.add_space(4.0);
                            if !has_detail {
                                let msg = if state.scope_read_only {
                                    "detail unavailable (read-only scope)"
                                } else {
                                    "detail unavailable"
                                };
                                ui.label(RichText::new(msg).color(palette.text_muted));
                                ui.add_space(4.0);
                            }
                            Grid::new("ebbtop_process_detail_grid")
                                .num_columns(2)
                                .spacing([14.0, 5.0])
                                .show(ui, |ui| {
                                    kv_row(ui, palette, "Name", &name, false);
                                    kv_row(ui, palette, "PID", &sel_pid.to_string(), true);
                                    kv_row(ui, palette, "User", &user_display, false);
                                    kv_row(ui, palette, "State", &state_display, false);
                                    kv_row(ui, palette, "CPU", &format!("{cpu_usage:.1}%"), true);
                                    kv_row(
                                        ui,
                                        palette,
                                        "RSS",
                                        &format!("{} ({mem_pct})", view::bytes(rss_bytes)),
                                        true,
                                    );
                                    kv_row(
                                        ui,
                                        palette,
                                        "Workload",
                                        &workload_display(state, &wk),
                                        false,
                                    );
                                });

                            if has_detail && !command.is_empty() {
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Command:")
                                            .strong()
                                            .color(palette.text_secondary),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&command)
                                                .monospace()
                                                .color(palette.text_primary),
                                        )
                                        .wrap(),
                                    );
                                    let resp = ui.small_button("Copy");
                                    if resp
                                        .accessible_name(format!(
                                            "Copy command for process {sel_pid}"
                                        ))
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(command.clone());
                                    }
                                });
                            }

                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                for (label, signal) in
                                    [("SIGTERM", KillSignal::Term), ("SIGINT", KillSignal::Int)]
                                {
                                    let enabled = kill_reason.is_none();
                                    let resp = ui.add_enabled(enabled, egui::Button::new(label));
                                    let resp = match kill_reason {
                                        Some(reason) => resp.on_disabled_hover_text(reason),
                                        None => resp.on_hover_text(format!(
                                            "Send {label} to process {sel_pid}"
                                        )),
                                    };
                                    if resp
                                        .accessible_name(format!(
                                            "Send {label} to process {sel_pid}"
                                        ))
                                        .clicked()
                                    {
                                        actions.push(EbbtopProcessAction::Kill {
                                            pid: sel_pid,
                                            start_ms: row.start_time_ms,
                                            signal,
                                        });
                                    }
                                }
                                if wk.ends_with(".service")
                                    && ui
                                        .button("Open unit")
                                        .accessible_name(format!("Open unit {wk}"))
                                        .clicked()
                                {
                                    actions.push(EbbtopProcessAction::OpenUnit(wk.clone()));
                                }
                                if ui
                                    .button("View logs")
                                    .accessible_name(format!("View logs for process {sel_pid}"))
                                    .clicked()
                                {
                                    actions.push(EbbtopProcessAction::JumpLogs(sel_pid));
                                }
                            });
                        });
                }
            }
        },
    );

    if let Some(f) = pending_filter {
        *filter = f;
    }
    actions
}
