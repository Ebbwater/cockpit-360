//! EbbTop agent panels: connection status, system metrics (with gap-aware
//! history graphs), disks and network, all rendered from an
//! [`ebbtop_core::history::State`] snapshot.
//!
//! Reuses the shared Cockpit widgets (`cockpit_card`, `status_pill`,
//! `kv_row`, `segmented_bar`, `format_bytes`/`format_rate`/`format_uptime`)
//! instead of reimplementing them. Every panel tolerates a missing agent
//! sample (`state.metrics == None`) by showing a single status line.

use ebbtop_core::history::Conn;
use ebbtop_core::wire::DiskInfo;
use egui::{
    Align2, Color32, FontId, Grid, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    badge_chip, cockpit_card, format_bytes, format_rate, format_uptime, hscroll_table, kv_row,
    segmented_bar, status_pill,
};

/// Pill/status for the agent connection plus identifying and tick-health
/// details. LIVE requires a fresh sample (< 2 s since the last new sample,
/// client clock only, so agent clock skew cannot fake freshness).
pub fn render_ebbtop_status(
    ui: &mut Ui,
    palette: &CockpitPalette,
    state: &ebbtop_core::history::State,
) {
    let now_ms = ebbtop_core::client::now_ms();
    let since_new = state.since_new_sample_ms(now_ms);

    let (pill_text, tone) = match &state.conn {
        Conn::Connecting { attempt } => {
            (format!("CONNECTING (attempt {attempt})"), StatusTone::Info)
        }
        Conn::Connected => {
            if matches!(since_new, Some(age) if (0..2_000).contains(&age)) {
                ("LIVE".to_owned(), StatusTone::Success)
            } else {
                ("STALE".to_owned(), StatusTone::Warning)
            }
        }
        Conn::Down { .. } => ("DOWN".to_owned(), StatusTone::Danger),
    };

    cockpit_card(
        ui,
        palette,
        "EbbTop agent",
        |ui| {
            status_pill(ui, palette, &pill_text, tone);
        },
        |ui| {
            if let Conn::Down {
                reason, retry_in, ..
            } = &state.conn
            {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Connection down: {reason}. Retrying in {}.",
                            fmt_ms(duration_ms(*retry_in))
                        ))
                        .size(palette.pt(12.5))
                        .color(palette.danger),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
            }

            let metrics = state.metrics.as_ref();
            let hostname = metrics
                .map(|m| m.hostname.as_str())
                .filter(|h| !h.is_empty())
                .unwrap_or("unknown");
            let agent_version = metrics
                .and_then(|m| m.agent_version.as_deref())
                .filter(|v| !v.is_empty())
                .unwrap_or("unknown");
            let sample_age = match since_new {
                Some(age) => fmt_ms(age),
                None => "no sample yet".to_owned(),
            };
            let tick_p95 = state
                .stats
                .interval_p(95.0)
                .map(fmt_ms)
                .unwrap_or_else(|| "no data yet".to_owned());
            let lag_p95 = state
                .stats
                .age_p(95.0)
                .map(fmt_ms)
                .unwrap_or_else(|| "no data yet".to_owned());

            Grid::new("ebbtop_status_kv")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    kv_row(ui, palette, "Hostname", hostname, false);
                    kv_row(ui, palette, "Agent version", agent_version, true);
                    kv_row(ui, palette, "Sample age", &sample_age, true);
                    kv_row(ui, palette, "Tick interval p95", &tick_p95, true);
                    kv_row(ui, palette, "Sample lag p95", &lag_p95, true);
                    kv_row(
                        ui,
                        palette,
                        "Reconnects",
                        &state.reconnects.to_string(),
                        true,
                    );
                    kv_row(
                        ui,
                        palette,
                        "Sample gaps",
                        &state.stats.gaps.to_string(),
                        true,
                    );
                    kv_row(
                        ui,
                        palette,
                        "Repeated samples",
                        &state.stats.repeats.to_string(),
                        true,
                    );
                });
        },
    );
}

/// CPU/memory/swap gauges and history graphs (with gap bands), plus a GPU
/// section when the agent reports GPUs.
pub fn render_ebbtop_metrics(
    ui: &mut Ui,
    palette: &CockpitPalette,
    state: &ebbtop_core::history::State,
) {
    let Some(m) = state.metrics.as_ref() else {
        empty_line(
            ui,
            palette,
            "No EbbTop agent sample yet — metrics will appear after the first sample.",
        );
        return;
    };

    let cpu_total = finite_or_zero(m.cpu_total as f64);
    let gaps: Vec<(u64, u64)> = state.gaps.iter().copied().collect();

    cockpit_card(
        ui,
        palette,
        "EbbTop metrics",
        |ui| {
            ui.monospace(
                RichText::new(format!("{cpu_total:.1}%"))
                    .strong()
                    .color(palette.accent),
            );
        },
        |ui| {
            // Optional scalar rows, then memory/swap (always reported).
            let mem_pct = pct_of(m.mem_used, m.mem_total);
            let mem_text = format!(
                "{} / {} ({mem_pct:.1}%)",
                format_bytes(m.mem_used),
                format_bytes(m.mem_total)
            );
            let swap_text = if m.swap_total == 0 {
                "none configured".to_owned()
            } else {
                format!(
                    "{} / {} ({:.1}%)",
                    format_bytes(m.swap_used),
                    format_bytes(m.swap_total),
                    pct_of(m.swap_used, m.swap_total)
                )
            };
            let load_text = m
                .load_avg
                .map(|[a, b, c]| format!("{a:.2} / {b:.2} / {c:.2} (1m / 5m / 15m)"));
            let uptime_text = m.uptime_s.map(|s| format_uptime(s as f64));
            let temp_text = m.cpu_temp_c.map(|t| format!("{t:.1} °C"));
            let model_text = m
                .cpu_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            Grid::new("ebbtop_metrics_kv")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    if let Some(load) = &load_text {
                        kv_row(ui, palette, "Load average", load, true);
                    }
                    if let Some(uptime) = &uptime_text {
                        kv_row(ui, palette, "Uptime", uptime, false);
                    }
                    if let Some(temp) = &temp_text {
                        kv_row(ui, palette, "CPU temperature", temp, true);
                    }
                    if let Some(model) = &model_text {
                        kv_row(ui, palette, "CPU model", model, false);
                    }
                    kv_row(ui, palette, "Memory", &mem_text, true);
                    kv_row(ui, palette, "Swap", &swap_text, true);
                });

            ui.add_space(6.0);
            let mem_frac = frac_of(m.mem_used, m.mem_total);
            let mem_bar_label = format!(
                "Memory used: {} of {} ({mem_pct:.1}%)",
                format_bytes(m.mem_used),
                format_bytes(m.mem_total)
            );
            segmented_bar(
                ui,
                palette,
                8.0,
                &[(mem_frac, palette.chart_mem_used, &mem_bar_label)],
            );
            if m.swap_total > 0 {
                ui.add_space(4.0);
                let swap_pct = pct_of(m.swap_used, m.swap_total);
                let swap_bar_label = format!(
                    "Swap used: {} of {} ({swap_pct:.1}%)",
                    format_bytes(m.swap_used),
                    format_bytes(m.swap_total)
                );
                segmented_bar(
                    ui,
                    palette,
                    8.0,
                    &[(
                        frac_of(m.swap_used, m.swap_total),
                        palette.chart_swap,
                        &swap_bar_label,
                    )],
                );
            }

            if !m.cpu_per_core.is_empty() {
                ui.add_space(8.0);
                ui.small(
                    RichText::new("Per-core CPU")
                        .size(palette.pt(12.0))
                        .color(palette.text_secondary),
                );
                ui.horizontal_wrapped(|ui| {
                    for (idx, &core_pct) in m.cpu_per_core.iter().take(64).enumerate() {
                        let pct = finite_or_zero(core_pct as f64);
                        let color = if pct >= 85.0 {
                            palette.danger
                        } else if pct >= 60.0 {
                            palette.warning
                        } else {
                            palette.chart_cpu_user
                        };
                        let core_label = format!("Core {idx}: {pct:.1}%");
                        ui.vertical(|ui| {
                            ui.set_width(54.0);
                            ui.small(format!("C{idx} {pct:.0}%"));
                            segmented_bar(
                                ui,
                                palette,
                                6.0,
                                &[(pct as f32 / 100.0, color, &core_label)],
                            );
                        });
                    }
                });
                if m.cpu_per_core.len() > 64 {
                    ui.small(
                        RichText::new(format!(
                            "(+{} more cores not shown)",
                            m.cpu_per_core.len() - 64
                        ))
                        .size(palette.pt(11.5))
                        .color(palette.text_muted),
                    );
                }
            }

            // History graphs. `palette.accent` is `palette.chart_cpu_user`
            // in every Cockpit palette, which is what `line_graph` paints.
            ui.add_space(10.0);
            section_label(ui, palette, "CPU history");
            let cpu_points: Vec<(u64, f64)> = state.cpu.iter().copied().collect();
            line_graph(ui, palette, &cpu_points, &gaps, 100.0, 84.0);

            ui.add_space(8.0);
            section_label(ui, palette, "Memory history");
            let mem_points: Vec<(u64, f64)> = state.mem_pct.iter().copied().collect();
            line_graph_styled(
                ui,
                palette,
                "Memory history",
                palette.chart_mem_used,
                &mem_points,
                &gaps,
                100.0,
                84.0,
                &|v| format!("{v:.1}%"),
            );

            ui.add_space(8.0);
            section_label(ui, palette, "Swap history");
            let swap_points: Vec<(u64, f64)> = state.swap_pct.iter().copied().collect();
            line_graph_styled(
                ui,
                palette,
                "Swap history",
                palette.chart_swap,
                &swap_points,
                &gaps,
                100.0,
                84.0,
                &|v| format!("{v:.1}%"),
            );

            if !gaps.is_empty() {
                ui.add_space(4.0);
                ui.small(
                    RichText::new(
                        "Shaded vertical bands mark periods with no samples (gaps); the line is broken there instead of joining across the outage.",
                    )
                    .size(palette.pt(11.5))
                    .color(palette.text_muted),
                );
            }

            // GPUs (only when the agent reports any).
            if let Some(gpus) = &m.gpus {
                if !gpus.is_empty() {
                    ui.add_space(12.0);
                    section_label(ui, palette, "GPUs");
                    for gpu in gpus {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&gpu.name)
                                .size(palette.pt(12.5))
                                .strong()
                                .color(palette.text_primary),
                        );
                        let util = gpu.utilization_gpu_pct as f64;
                        let vram_pct = pct_of(gpu.mem_used_bytes, gpu.mem_total_bytes);
                        let vram_text = format!(
                            "{} / {} ({vram_pct:.1}%)",
                            format_bytes(gpu.mem_used_bytes),
                            format_bytes(gpu.mem_total_bytes)
                        );
                        Grid::new(format!("ebbtop_gpu_{}", gpu.name))
                            .num_columns(2)
                            .spacing([14.0, 5.0])
                            .show(ui, |ui| {
                                kv_row(ui, palette, "Utilization", &format!("{util:.0}%"), true);
                                kv_row(ui, palette, "VRAM", &vram_text, true);
                                if let Some(temp) = gpu.temperature_c {
                                    kv_row(
                                        ui,
                                        palette,
                                        "Temperature",
                                        &format!("{temp:.1} °C"),
                                        true,
                                    );
                                }
                            });
                        let util_label = format!("{} utilization: {util:.0}%", gpu.name);
                        segmented_bar(
                            ui,
                            palette,
                            8.0,
                            &[((util / 100.0) as f32, palette.accent, &util_label)],
                        );
                        ui.add_space(4.0);
                        let vram_label = format!("{} VRAM: {vram_text}", gpu.name);
                        segmented_bar(
                            ui,
                            palette,
                            8.0,
                            &[(
                                frac_of(gpu.mem_used_bytes, gpu.mem_total_bytes),
                                palette.chart_mem_cached,
                                &vram_label,
                            )],
                        );

                        ui.add_space(6.0);
                        let gpu_points: Vec<(u64, f64)> = state
                            .gpu_pct
                            .get(&gpu.name)
                            .map(|ring| ring.iter().copied().collect())
                            .unwrap_or_default();
                        line_graph_styled(
                            ui,
                            palette,
                            &format!("{} utilization history", gpu.name),
                            palette.accent,
                            &gpu_points,
                            &gaps,
                            100.0,
                            64.0,
                            &|v| format!("{v:.1}%"),
                        );
                    }
                }
            }
        },
    );
}

/// Disk inventory with usage bars and the latest read/write rates. Disk
/// rows prefer the dedicated `get_disks` snapshot (`state.disks`) and fall
/// back to the disks embedded in the metrics frame.
pub fn render_ebbtop_disks(
    ui: &mut Ui,
    palette: &CockpitPalette,
    state: &ebbtop_core::history::State,
) {
    let empty: &[DiskInfo] = &[];
    let disks: &[DiskInfo] = if !state.disks.is_empty() {
        &state.disks
    } else {
        state
            .metrics
            .as_ref()
            .map(|m| m.disks.as_slice())
            .unwrap_or(empty)
    };

    if disks.is_empty() {
        empty_line(
            ui,
            palette,
            "No disk information reported by the agent yet.",
        );
        return;
    }

    cockpit_card(
        ui,
        palette,
        "EbbTop disks",
        |ui| {
            badge_chip(
                ui,
                palette,
                &format!("{} disks", disks.len()),
                StatusTone::Accent,
            );
        },
        |ui| {
            hscroll_table(ui, "ebbtop_disks_hscroll", |ui| {
                Grid::new("ebbtop_disks")
                    .num_columns(9)
                    .spacing([14.0, 5.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Type");
                        ui.strong("Total");
                        ui.strong("Used");
                        ui.strong("Available");
                        ui.strong("Usage");
                        ui.strong("Read/s");
                        ui.strong("Write/s");
                        ui.strong("Temp");
                        ui.end_row();

                        for disk in disks {
                            let used = disk.total.saturating_sub(disk.available);
                            let pct = pct_of(used, disk.total);
                            let rate = state.disk_io.get(&disk.name).and_then(|ring| ring.last());
                            let read_text = rate
                                .map(|r| format_rate(finite_or_zero(r.rx_bps)))
                                .unwrap_or_else(|| "-".to_owned());
                            let write_text = rate
                                .map(|r| format_rate(finite_or_zero(r.tx_bps)))
                                .unwrap_or_else(|| "-".to_owned());
                            let temp_text = disk
                                .temperature
                                .map(|t| format!("{t:.1} °C"))
                                .unwrap_or_else(|| "-".to_owned());
                            let usage_label = format!(
                                "{} usage: {} used of {} ({pct:.1}%)",
                                disk.name,
                                format_bytes(used),
                                format_bytes(disk.total)
                            );
                            let usage_color = if pct >= 90.0 {
                                palette.danger
                            } else if pct >= 75.0 {
                                palette.warning
                            } else {
                                palette.chart_cpu_user
                            };

                            ui.monospace(&disk.name);
                            ui.label(if disk.is_partition {
                                "Partition"
                            } else {
                                "Disk"
                            });
                            ui.monospace(format_bytes(disk.total));
                            ui.monospace(format_bytes(used));
                            ui.monospace(format_bytes(disk.available));
                            ui.vertical(|ui| {
                                ui.set_width(104.0);
                                ui.monospace(format!("{pct:.1}%"));
                                segmented_bar(
                                    ui,
                                    palette,
                                    6.0,
                                    &[(frac_of(used, disk.total), usage_color, &usage_label)],
                                );
                            });
                            ui.monospace(read_text);
                            ui.monospace(write_text);
                            ui.monospace(temp_text);
                            ui.end_row();
                        }
                    });
            });
        },
    );
}

/// Per-interface latest rates (busiest first, `lo` last, mirroring
/// `State::interfaces`) plus receive/transmit history graphs for the
/// busiest interface.
pub fn render_ebbtop_network(
    ui: &mut Ui,
    palette: &CockpitPalette,
    state: &ebbtop_core::history::State,
) {
    let Some(m) = state.metrics.as_ref() else {
        empty_line(
            ui,
            palette,
            "No EbbTop agent sample yet — network interfaces will appear after the first sample.",
        );
        return;
    };
    if m.networks.is_empty() {
        empty_line(
            ui,
            palette,
            "No network interfaces reported by the agent yet.",
        );
        return;
    }

    // Busiest first by cumulative counters, loopback last.
    let mut order = state.interfaces();
    if order.is_empty() {
        order = m.networks.iter().map(|n| n.name.clone()).collect();
    }
    let gaps: Vec<(u64, u64)> = state.gaps.iter().copied().collect();

    cockpit_card(
        ui,
        palette,
        "EbbTop network",
        |ui| {
            badge_chip(
                ui,
                palette,
                &format!("{} interfaces", m.networks.len()),
                StatusTone::Accent,
            );
        },
        |ui| {
            hscroll_table(ui, "ebbtop_network_hscroll", |ui| {
                Grid::new("ebbtop_network")
                    .num_columns(5)
                    .spacing([14.0, 5.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Interface");
                        ui.strong("Receive/s");
                        ui.strong("Transmit/s");
                        ui.strong("Received total");
                        ui.strong("Transmitted total");
                        ui.end_row();

                        for name in &order {
                            // Names come from this same snapshot; a name
                            // that no longer resolves is skipped, not fatal.
                            let Some(info) = m.networks.iter().find(|n| &n.name == name) else {
                                continue;
                            };
                            let latest = state.net.get(name).and_then(|ring| ring.last());
                            let rx_text = latest
                                .map(|r| format_rate(finite_or_zero(r.rx_bps)))
                                .unwrap_or_else(|| "-".to_owned());
                            let tx_text = latest
                                .map(|r| format_rate(finite_or_zero(r.tx_bps)))
                                .unwrap_or_else(|| "-".to_owned());

                            ui.monospace(name);
                            ui.monospace(rx_text);
                            ui.monospace(tx_text);
                            ui.monospace(format_bytes(info.received));
                            ui.monospace(format_bytes(info.transmitted));
                            ui.end_row();
                        }
                    });
            });

            // Graphs for the busiest (non-loopback) interface.
            let busiest = order
                .iter()
                .find(|name| name.as_str() != "lo")
                .or_else(|| order.first());
            if let Some(busiest) = busiest {
                ui.add_space(10.0);
                section_label(ui, palette, &format!("Busiest interface: {busiest}"));
                let (rx_points, tx_points, max_bps) = match state.net.get(busiest) {
                    Some(ring) => {
                        let mut rx = Vec::with_capacity(ring.len());
                        let mut tx = Vec::with_capacity(ring.len());
                        let mut top = 0.0f64;
                        for rate in ring.iter() {
                            let (rx_bps, tx_bps) =
                                (finite_or_zero(rate.rx_bps), finite_or_zero(rate.tx_bps));
                            top = top.max(rx_bps).max(tx_bps);
                            rx.push((rate.t_ms, rx_bps));
                            tx.push((rate.t_ms, tx_bps));
                        }
                        (rx, tx, top)
                    }
                    None => (Vec::new(), Vec::new(), 0.0),
                };
                let scale = if max_bps > 0.0 { max_bps * 1.15 } else { 1.0 };

                ui.add_space(4.0);
                section_label(ui, palette, &format!("{busiest} receive history"));
                line_graph_styled(
                    ui,
                    palette,
                    &format!("{busiest} receive rate history"),
                    palette.chart_rx,
                    &rx_points,
                    &gaps,
                    scale,
                    64.0,
                    &|v| format_rate(v),
                );
                ui.add_space(6.0);
                section_label(ui, palette, &format!("{busiest} transmit history"));
                line_graph_styled(
                    ui,
                    palette,
                    &format!("{busiest} transmit rate history"),
                    palette.chart_tx,
                    &tx_points,
                    &gaps,
                    scale,
                    64.0,
                    &|v| format_rate(v),
                );
            }
        },
    );
}

fn empty_line(ui: &mut Ui, palette: &CockpitPalette, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .size(palette.pt(12.5))
                .color(palette.text_secondary),
        )
        .wrap(),
    );
}

fn section_label(ui: &mut Ui, palette: &CockpitPalette, text: &str) {
    ui.small(
        RichText::new(text)
            .size(palette.pt(12.0))
            .strong()
            .color(palette.text_secondary),
    );
}

fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn pct_of(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 * 100.0 / total as f64
    }
}

fn frac_of(used: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (used as f32 / total as f32).clamp(0.0, 1.0)
    }
}

fn duration_ms(d: std::time::Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// Compact millisecond duration for tick/lag/retry readouts.
fn fmt_ms(ms: i64) -> String {
    let ms = ms.max(0) as f64;
    if ms < 1_000.0 {
        format!("{ms:.0} ms")
    } else if ms < 60_000.0 {
        format!("{:.1} s", ms / 1_000.0)
    } else {
        format!(
            "{}m {:.0}s",
            (ms / 60_000.0).floor(),
            (ms % 60_000.0) / 1_000.0
        )
    }
}

/// Single-series history graph in the accent color. A scale of exactly
/// 100 is read as percent; see [`line_graph_styled`] for the general form.
fn line_graph(
    ui: &mut Ui,
    palette: &CockpitPalette,
    points: &[(u64, f64)],
    gaps: &[(u64, u64)],
    max: f64,
    height: f32,
) {
    let value_fmt = |v: f64| {
        if max == 100.0 {
            format!("{v:.1}%")
        } else {
            format!("{v:.1}")
        }
    };
    line_graph_styled(
        ui,
        palette,
        "History graph",
        palette.accent,
        points,
        gaps,
        max,
        height,
        &value_fmt,
    );
}

/// Time-series line graph over `(sample_time_ms, value)` points.
///
/// Sample gaps (same clock as the points) are painted as translucent
/// warning bands behind the line -- a simple filled rect, deliberately no
/// diagonal hatching -- and no line segment joins two samples across a
/// gap, so an outage never reads as data. The accessible summary always
/// names the latest value, the scale and any gap, never color alone.
fn line_graph_styled(
    ui: &mut Ui,
    palette: &CockpitPalette,
    label: &str,
    color: Color32,
    points: &[(u64, f64)],
    gaps: &[(u64, u64)],
    max: f64,
    height: f32,
    value_fmt: &dyn Fn(f64) -> String,
) {
    let width = ui.available_width().max(48.0);
    let (resp, painter) = ui.allocate_painter(Vec2::new(width, height), Sense::hover());
    let rect = resp.rect;

    painter.rect_filled(rect, 6.0, palette.well_bg);
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );

    let plot = rect.shrink(4.0);
    let gap_note = if gaps.is_empty() {
        String::new()
    } else {
        format!(
            "; {} sample gap(s) shown as shaded bands with no data",
            gaps.len()
        )
    };

    let Some(&(first_t, _)) = points.first() else {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Collecting telemetry samples...",
            FontId::proportional(palette.pt(11.5)),
            palette.text_muted,
        );
        let summary = format!("{label}: collecting telemetry samples{gap_note}");
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::GraphicsObject, true, summary.clone())
        });
        return;
    };
    let last_t = points.last().map(|p| p.0).unwrap_or(first_t);
    let span = last_t.saturating_sub(first_t) as f64;
    let data_max = points
        .iter()
        .map(|p| finite_or_zero(p.1))
        .fold(0.0f64, f64::max);
    let y_max = if max.is_finite() && max > 0.0 {
        max
    } else if data_max > 0.0 {
        data_max
    } else {
        1.0
    };

    let x_at = |t: u64| -> f32 {
        if span > 0.0 {
            plot.left() + ((t.saturating_sub(first_t) as f64 / span) as f32) * plot.width()
        } else {
            plot.left() + 4.0
        }
    };
    let y_at = |v: f64| -> f32 {
        let frac = (finite_or_zero(v) / y_max).clamp(0.0, 1.0) as f32;
        plot.bottom() - frac * plot.height()
    };

    // Mid-scale gridline (the top of the scale is the frame itself).
    let mid_y = plot.bottom() - plot.height() * 0.5;
    painter.line_segment(
        [
            Pos2::new(plot.left(), mid_y),
            Pos2::new(plot.right(), mid_y),
        ],
        Stroke::new(1.0, palette.border.linear_multiply(0.65)),
    );

    // Gap bands first: translucent rects under the data.
    for &(gap_start, gap_end) in gaps {
        if gap_end <= first_t || gap_start >= last_t {
            continue;
        }
        let x0 = x_at(gap_start.max(first_t));
        let x1 = x_at(gap_end.min(last_t));
        if x1 <= x0 {
            continue;
        }
        let band = Rect::from_min_max(Pos2::new(x0, plot.top()), Pos2::new(x1, plot.bottom()));
        let shade = Color32::from_rgba_unmultiplied(
            palette.warning.r(),
            palette.warning.g(),
            palette.warning.b(),
            30,
        );
        painter.rect_filled(band, 0.0, shade);
    }

    let crosses_gap =
        |t0: u64, t1: u64| -> bool { gaps.iter().any(|&(gs, ge)| gs >= t0 && gs < t1 && ge <= t1) };

    // Split into segments at gaps so nothing is drawn across an outage.
    let mut segments: Vec<Vec<Pos2>> = Vec::new();
    for (i, &(t, v)) in points.iter().enumerate() {
        let pt = Pos2::new(x_at(t), y_at(v));
        let join_prev = i > 0
            && points
                .get(i - 1)
                .is_some_and(|&(prev_t, _)| !crosses_gap(prev_t, t));
        if join_prev {
            if let Some(seg) = segments.last_mut() {
                seg.push(pt);
            } else {
                segments.push(vec![pt]);
            }
        } else {
            segments.push(vec![pt]);
        }
    }

    let fill_alpha = if palette.mode == crate::theme::ThemeMode::Dark {
        36
    } else {
        42
    };
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), fill_alpha);
    for seg in &segments {
        if seg.len() >= 2 {
            for win in seg.windows(2) {
                let (a, b) = (win[0], win[1]);
                painter.add(Shape::convex_polygon(
                    vec![
                        a,
                        b,
                        Pos2::new(b.x, plot.bottom()),
                        Pos2::new(a.x, plot.bottom()),
                    ],
                    fill,
                    Stroke::NONE,
                ));
            }
            painter.add(Shape::line(seg.clone(), Stroke::new(1.75, color)));
        } else if let Some(&pt) = seg.first() {
            painter.circle_filled(pt, 2.5, color);
        }
    }

    let latest = points.last().map(|p| finite_or_zero(p.1)).unwrap_or(0.0);
    let summary = format!(
        "{label}: latest {}, scale max {}{}{gap_note}",
        value_fmt(latest),
        value_fmt(y_max),
        if points.len() == 1 {
            "; single sample"
        } else {
            ""
        }
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::GraphicsObject, true, summary.clone())
    });

    // Hover crosshair snapped to the nearest sample, like the shared chart.
    if let Some(hover) = resp.hover_pos() {
        if plot.contains(hover) {
            let mut best: Option<(u64, f64, f32)> = None;
            for &(t, v) in points {
                let x = x_at(t);
                let dist = (x - hover.x).abs();
                if best.is_none_or(|(_, _, d)| dist < d) {
                    best = Some((t, finite_or_zero(v), dist));
                }
            }
            if let Some((t, v, _)) = best {
                let x = x_at(t);
                painter.line_segment(
                    [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                    Stroke::new(1.0, palette.text_muted),
                );
                painter.circle_filled(Pos2::new(x, y_at(v)), 3.0, color);
                resp.on_hover_text(format!("{label}: {}", value_fmt(v)));
            }
        }
    }
}
