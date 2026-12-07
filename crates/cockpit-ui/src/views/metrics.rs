use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{HostSessionState, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    ChartSeries, SplitConfig, badge_chip, cockpit_card, format_bytes, format_rate, hscroll_table,
    page_header, responsive_split, segmented_bar, time_series_chart,
};

pub fn render_metrics(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    page_header(
        ui,
        palette,
        "Metrics & History",
        "Live 1-second telemetry stream via Cockpit metrics1 (CPU, memory, disk, network, top consumers)",
        |ui| {
            if ui.button("Refresh Top Consumers").clicked() {
                cmds.push(UiCommand::RefreshProcesses {
                    session_id: session.id,
                });
            }
            badge_chip(
                ui,
                palette,
                &format!("{} samples", session.overview.cpu_history.len()),
                StatusTone::Accent,
            );
        },
    );

    if session.processes.is_empty() && session.processes_error.is_none() {
        cmds.push(UiCommand::RefreshProcesses {
            session_id: session.id,
        });
    }

    ScrollArea::vertical()
        .id_salt("metrics_page_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let ov = &session.overview;

            responsive_split(
                ui,
                SplitConfig::new("metrics_row1")
                    .breakpoint(720.0)
                    .default_fraction(0.5)
                    .min_widths(260.0, 260.0)
                    .match_heights(true),
                |ui, pane| {
                    if pane == 0 {
                        // CPU Multi-series chart
                        cockpit_card(
                            ui,
                            palette,
                            "CPU Usage",
                            |ui| {
                                let txt = ov
                                    .cpu_usage_pct
                                    .map(|p| format!("{p:.1}%"))
                                    .unwrap_or_else(|| "-".into());
                                ui.monospace(RichText::new(txt).strong().color(palette.accent));
                            },
                            |ui| {
                                let total: Vec<f32> = ov.cpu_history.iter().copied().collect();
                                let user: Vec<f32> = ov.cpu_user_history.iter().copied().collect();
                                let sys: Vec<f32> = ov.cpu_sys_history.iter().copied().collect();
                                let io: Vec<f32> = ov.cpu_iowait_history.iter().copied().collect();
                                time_series_chart(
                                    ui,
                                    palette,
                                    140.0,
                                    Some(100.0),
                                    |v| format!("{v:.0}%"),
                                    &[
                                        ChartSeries {
                                            label: "Total",
                                            color: palette.text_primary,
                                            values: &total,
                                            fill_area: false,
                                        },
                                        ChartSeries {
                                            label: "User",
                                            color: palette.chart_cpu_user,
                                            values: &user,
                                            fill_area: true,
                                        },
                                        ChartSeries {
                                            label: "System",
                                            color: palette.chart_cpu_sys,
                                            values: &sys,
                                            fill_area: false,
                                        },
                                        ChartSeries {
                                            label: "I/O Wait",
                                            color: palette.chart_cpu_iowait,
                                            values: &io,
                                            fill_area: false,
                                        },
                                    ],
                                );
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    legend_item(
                                        ui,
                                        palette.chart_cpu_user,
                                        &format!("User {:.1}%", ov.cpu_user_pct),
                                    );
                                    legend_item(
                                        ui,
                                        palette.chart_cpu_sys,
                                        &format!("System {:.1}%", ov.cpu_sys_pct),
                                    );
                                    legend_item(
                                        ui,
                                        palette.chart_cpu_iowait,
                                        &format!("I/O Wait {:.1}%", ov.cpu_iowait_pct),
                                    );
                                });
                                if !ov.cpu_per_core.is_empty() {
                                    ui.add_space(6.0);
                                    ui.small(
                                        RichText::new("Per-Core Load")
                                            .color(palette.text_secondary),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        for (idx, &pct) in
                                            ov.cpu_per_core.iter().take(16).enumerate()
                                        {
                                            let color = if pct >= 85.0 {
                                                palette.danger
                                            } else if pct >= 60.0 {
                                                palette.warning
                                            } else {
                                                palette.chart_cpu_user
                                            };
                                            ui.vertical(|ui| {
                                                ui.set_width(54.0);
                                                ui.small(format!("C{idx} {pct:.0}%"));
                                                segmented_bar(
                                                    ui,
                                                    palette,
                                                    6.0,
                                                    &[(pct / 100.0, color, "")],
                                                );
                                            });
                                        }
                                    });
                                }
                            },
                        );
                    } else {
                        // Memory & Swap chart
                        cockpit_card(
                            ui,
                            palette,
                            "Memory & Swap",
                            |ui| {
                                ui.monospace(format!(
                                    "{} / {}",
                                    format_bytes(ov.mem_used_bytes),
                                    format_bytes(ov.mem_total_bytes)
                                ));
                            },
                            |ui| {
                                let used: Vec<f32> =
                                    ov.mem_used_mib_history.iter().copied().collect();
                                let cached: Vec<f32> =
                                    ov.mem_cached_mib_history.iter().copied().collect();
                                let swap: Vec<f32> =
                                    ov.swap_used_mib_history.iter().copied().collect();
                                let total_mib =
                                    (ov.mem_total_bytes as f32 / (1024.0 * 1024.0)).max(1.0);
                                time_series_chart(
                                    ui,
                                    palette,
                                    140.0,
                                    Some(total_mib),
                                    |v| format!("{:.1} GiB", v / 1024.0),
                                    &[
                                        ChartSeries {
                                            label: "Used",
                                            color: palette.chart_mem_used,
                                            values: &used,
                                            fill_area: true,
                                        },
                                        ChartSeries {
                                            label: "Cached",
                                            color: palette.chart_mem_cached,
                                            values: &cached,
                                            fill_area: false,
                                        },
                                        ChartSeries {
                                            label: "Swap",
                                            color: palette.chart_swap,
                                            values: &swap,
                                            fill_area: false,
                                        },
                                    ],
                                );
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    legend_item(
                                        ui,
                                        palette.chart_mem_used,
                                        &format!("Used {}", format_bytes(ov.mem_used_bytes)),
                                    );
                                    legend_item(
                                        ui,
                                        palette.chart_mem_cached,
                                        &format!("Cached {}", format_bytes(ov.mem_cached_bytes)),
                                    );
                                    legend_item(
                                        ui,
                                        palette.chart_swap,
                                        &format!("Swap {}", format_bytes(ov.swap_used_bytes)),
                                    );
                                });
                            },
                        );
                    }
                },
            );

            ui.add_space(12.0);

            responsive_split(
                ui,
                SplitConfig::new("metrics_row2")
                    .breakpoint(720.0)
                    .default_fraction(0.5)
                    .min_widths(260.0, 260.0)
                    .match_heights(true),
                |ui, pane| {
                    if pane == 0 {
                        // Disk I/O chart
                        cockpit_card(
                            ui,
                            palette,
                            "Disk I/O Throughput",
                            |ui| {
                                ui.monospace(format!(
                                    "R {} | W {}",
                                    format_rate(ov.disk_read_bps),
                                    format_rate(ov.disk_write_bps)
                                ));
                            },
                            |ui| {
                                let read: Vec<f32> = ov.disk_read_history.iter().copied().collect();
                                let write: Vec<f32> =
                                    ov.disk_write_history.iter().copied().collect();
                                time_series_chart(
                                    ui,
                                    palette,
                                    125.0,
                                    None,
                                    |v| format_rate(v as f64),
                                    &[
                                        ChartSeries {
                                            label: "Read",
                                            color: palette.chart_rx,
                                            values: &read,
                                            fill_area: true,
                                        },
                                        ChartSeries {
                                            label: "Write",
                                            color: palette.chart_tx,
                                            values: &write,
                                            fill_area: false,
                                        },
                                    ],
                                );
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    legend_item(ui, palette.chart_rx, "Read/s");
                                    legend_item(ui, palette.chart_tx, "Write/s");
                                });
                            },
                        );
                    } else {
                        // Network I/O chart
                        cockpit_card(
                            ui,
                            palette,
                            "Network Throughput",
                            |ui| {
                                ui.monospace(format!(
                                    "RX {} | TX {}",
                                    format_rate(ov.net_rx_total_bps),
                                    format_rate(ov.net_tx_total_bps)
                                ));
                            },
                            |ui| {
                                let rx: Vec<f32> = ov.net_rx_history.iter().copied().collect();
                                let tx: Vec<f32> = ov.net_tx_history.iter().copied().collect();
                                time_series_chart(
                                    ui,
                                    palette,
                                    125.0,
                                    None,
                                    |v| format_rate(v as f64),
                                    &[
                                        ChartSeries {
                                            label: "Receiving",
                                            color: palette.chart_rx,
                                            values: &rx,
                                            fill_area: true,
                                        },
                                        ChartSeries {
                                            label: "Sending",
                                            color: palette.chart_tx,
                                            values: &tx,
                                            fill_area: false,
                                        },
                                    ],
                                );
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    legend_item(ui, palette.chart_rx, "Receiving (RX)");
                                    legend_item(ui, palette.chart_tx, "Sending (TX)");
                                });
                            },
                        );
                    }
                },
            );

            ui.add_space(12.0);
            cockpit_card(
                ui,
                palette,
                "Top CPU & Memory Consumers",
                |ui| {
                    ui.small(
                        RichText::new("Top 15 active processes by CPU%")
                            .color(palette.text_secondary),
                    );
                },
                |ui| {
                    if session.processes.is_empty() {
                        ui.label("Loading process snapshot...");
                    } else {
                        hscroll_table(ui, "metrics_top_procs_hscroll", |ui| {
                            Grid::new("metrics_top_procs")
                                .num_columns(6)
                                .spacing([14.0, 5.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.strong("PID");
                                    ui.strong("User");
                                    ui.strong("CPU%");
                                    ui.strong("MEM%");
                                    ui.strong("RSS");
                                    ui.strong("Command");
                                    ui.end_row();
                                    for p in session.processes.iter().take(15) {
                                        ui.monospace(p.pid.to_string());
                                        ui.label(&p.user);
                                        let cpu_col = if p.cpu >= 50.0 {
                                            palette.warning
                                        } else {
                                            palette.text_primary
                                        };
                                        ui.monospace(
                                            RichText::new(format!("{:.1}%", p.cpu)).color(cpu_col),
                                        );
                                        ui.monospace(format!("{:.1}%", p.mem));
                                        ui.monospace(format_bytes(p.rss_kb * 1024));
                                        ui.monospace(&p.cmd);
                                        ui.end_row();
                                    }
                                });
                        });
                    }
                },
            );
        });
}

fn legend_item(ui: &mut Ui, color: egui::Color32, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, color);
        ui.small(label);
    });
}
