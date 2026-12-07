use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{
    ConfirmAction, HostSessionState, OverviewSubView, UiCommand, UnitStateFilter, ViewTab,
};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    ChartSeries, SplitConfig, badge_chip, cockpit_card, danger_button, format_bytes, format_rate,
    format_uptime, hscroll_table, kv_row, page_header, primary_button, responsive_split,
    segmented_bar, status_pill, time_series_chart,
};

#[derive(Default)]
pub struct OverviewNavAction {
    pub jump_tab: Option<ViewTab>,
    pub filter_failed_units: bool,
}

pub fn render_overview(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) -> OverviewNavAction {
    let mut nav = OverviewNavAction::default();
    let is_hw = session.overview_subview == OverviewSubView::Hardware;

    let subtitle = if is_hw {
        "CPU topology, security mitigations, and PCI hardware inventory"
    } else {
        "Real-time host health, resource usage, system configuration, and power controls"
    };

    page_header(ui, palette, "System Overview", subtitle, |ui| {
        if !is_hw {
            if danger_button(ui, palette, "Shut Down").clicked() {
                session.pending_confirm = Some(ConfirmAction::PowerOff);
            }
            if ui.button("Reboot").clicked() {
                session.pending_confirm = Some(ConfirmAction::Reboot);
            }
            ui.separator();
        }
        if ui.button("Refresh").clicked() {
            if is_hw {
                session.hardware.loading = true;
                cmds.push(UiCommand::RefreshHardwareInfo {
                    session_id: session.id,
                });
            } else {
                session.overview_loading = true;
                cmds.push(UiCommand::RefreshOverview {
                    session_id: session.id,
                });
            }
        }
        ui.selectable_value(
            &mut session.overview_subview,
            OverviewSubView::Hardware,
            "Hardware Info",
        );
        ui.selectable_value(
            &mut session.overview_subview,
            OverviewSubView::Summary,
            "Summary",
        );
    });

    if session.overview_subview == OverviewSubView::Hardware {
        if !session.hardware.loaded && !session.hardware.loading {
            session.hardware.loading = true;
            cmds.push(UiCommand::RefreshHardwareInfo {
                session_id: session.id,
            });
        }
        render_hardware_subview(ui, palette, session);
        return nav;
    }

    ScrollArea::vertical()
        .id_salt("overview_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let os_name = session
                .server_info
                .as_ref()
                .and_then(|i| i.os_release.get("PRETTY_NAME"))
                .map(String::as_str)
                .unwrap_or("Linux");
            let failed_count = session.failed_unit_count();
            let updates_count = session.updates.updates.len();
            let sec_updates = session
                .updates
                .updates
                .iter()
                .filter(|u| u.is_security)
                .count();

            // Row 1: Health & Usage
            responsive_split(
                ui,
                SplitConfig::new("overview_row1")
                    .breakpoint(720.0)
                    .default_fraction(0.5)
                    .min_widths(260.0, 260.0)
                    .match_heights(true),
                |ui, pane| {
                    if pane == 0 {
                        // Card 1: Health
                        let state_str = if session.overview.system_state.is_empty() {
                            "running"
                        } else {
                            session.overview.system_state.as_str()
                        };
                        let health_tone = if failed_count > 0 || state_str == "degraded" {
                            StatusTone::Warning
                        } else {
                            StatusTone::Success
                        };

                        cockpit_card(
                            ui,
                            palette,
                            "Health",
                            |ui| {
                                status_pill(ui, palette, state_str, health_tone);
                            },
                            |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if failed_count == 0 {
                                        status_pill(
                                            ui,
                                            palette,
                                            "0 failed services",
                                            StatusTone::Success,
                                        );
                                    } else if ui
                                        .button(
                                            RichText::new(format!(
                                                "{failed_count} failed service(s) ->"
                                            ))
                                            .color(palette.danger)
                                            .strong(),
                                        )
                                        .clicked()
                                    {
                                        nav.jump_tab = Some(ViewTab::Systemd);
                                        nav.filter_failed_units = true;
                                    }

                                    if session.overview.reboot_required {
                                        badge_chip(
                                            ui,
                                            palette,
                                            "Reboot required",
                                            StatusTone::Warning,
                                        );
                                    }
                                });

                                ui.add_space(10.0);
                                Grid::new("overview_health_grid")
                            .num_columns(2)
                            .spacing([16.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Software Updates")
                                        .size(palette.pt(12.5))
                                        .color(palette.text_secondary),
                                );
                                if updates_count > 0 {
                                    let label = if sec_updates > 0 {
                                        format!(
                                            "{updates_count} available ({sec_updates} security)"
                                        )
                                    } else {
                                        format!("{updates_count} updates available")
                                    };
                                    if ui.link(label).clicked() {
                                        nav.jump_tab = Some(ViewTab::Updates);
                                    }
                                } else {
                                    ui.label("System is up to date");
                                }
                                ui.end_row();

                                kv_row(
                                    ui,
                                    palette,
                                    "Uptime",
                                    &format_uptime(session.overview.uptime_secs),
                                    false,
                                );
                                kv_row(
                                    ui,
                                    palette,
                                    "Load Average",
                                    &format!(
                                        "{:.2}  {:.2}  {:.2} (1m / 5m / 15m)",
                                        session.overview.load_1,
                                        session.overview.load_5,
                                        session.overview.load_15
                                    ),
                                    true,
                                );
                                kv_row(
                                    ui,
                                    palette,
                                    "Privilege Level",
                                    if !session.superuser.current.is_empty()
                                        && session.superuser.current != "none"
                                    {
                                        &session.superuser.current
                                    } else {
                                    "Limited access"
                                },
                                false,
                            );
                        });
                            },
                        );
                    } else {
                        // Card 2: Usage
                        cockpit_card(
                            ui,
                            palette,
                            "Usage",
                            |ui| {
                                if ui.link("Metrics & History ->").clicked() {
                                    nav.jump_tab = Some(ViewTab::Metrics);
                                }
                            },
                            |ui| {
                                let ov = &session.overview;
                                let cpu_label = match ov.cpu_usage_pct {
                                    Some(p) if ov.cpu_cores > 0 => {
                                        format!("{p:.1}% ({} vCPUs)", ov.cpu_cores)
                                    }
                                    Some(p) => format!("{p:.1}%"),
                                    None => "sampling...".to_owned(),
                                };
                                ui.horizontal(|ui| {
                                    ui.strong("CPU");
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.monospace(cpu_label);
                                        },
                                    );
                                });
                                let cpu_vals: Vec<f32> = ov.cpu_history.iter().copied().collect();
                                time_series_chart(
                                    ui,
                                    palette,
                                    76.0,
                                    Some(100.0),
                                    |v| format!("{v:.0}%"),
                                    &[ChartSeries {
                                        label: "CPU Total",
                                        color: palette.chart_cpu_user,
                                        values: &cpu_vals,
                                        fill_area: true,
                                    }],
                                );

                                ui.add_space(10.0);
                                let mem_total = ov.mem_total_bytes.max(1) as f32;
                                let active_bytes = ov.mem_used_bytes;
                                let cached_bytes = ov.mem_cached_bytes;
                                let used_frac = active_bytes as f32 / mem_total;
                                let cached_frac = (cached_bytes as f32 / mem_total)
                                    .min((1.0 - used_frac).max(0.0));
                                let used_tip = format!("Active: {}", format_bytes(active_bytes));
                                let cached_tip =
                                    format!("Cache/Buffers: {}", format_bytes(cached_bytes));
                                let free_bytes = ov
                                    .mem_total_bytes
                                    .saturating_sub(active_bytes)
                                    .saturating_sub(cached_bytes);
                                let free_tip = format!("Free: {}", format_bytes(free_bytes));

                                ui.horizontal(|ui| {
                                    ui.strong("Memory");
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.monospace(format!(
                                                "{} / {}",
                                                format_bytes(ov.mem_used_bytes),
                                                format_bytes(ov.mem_total_bytes)
                                            ));
                                        },
                                    );
                                });
                                segmented_bar(
                                    ui,
                                    palette,
                                    12.0,
                                    &[
                                        (used_frac, palette.chart_mem_used, &used_tip),
                                        (cached_frac, palette.chart_mem_cached, &cached_tip),
                                        (
                                            (1.0 - used_frac - cached_frac).max(0.0),
                                            Color32_TRANSPARENT(),
                                            &free_tip,
                                        ),
                                    ],
                                );
                                ui.horizontal_wrapped(|ui| {
                                    ui.small(
                                        RichText::new(format!(
                                            "Cached: {}  |  Swap: {} / {}",
                                            format_bytes(ov.mem_cached_bytes),
                                            format_bytes(ov.swap_used_bytes),
                                            format_bytes(ov.swap_total_bytes)
                                        ))
                                        .color(palette.text_secondary),
                                    );
                                });

                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.small(
                                        RichText::new(format!(
                                            "Disk I/O: R {}  W {}   |   Net: RX {}  TX {}",
                                            format_rate(ov.disk_read_bps),
                                            format_rate(ov.disk_write_bps),
                                            format_rate(ov.net_rx_total_bps),
                                            format_rate(ov.net_tx_total_bps),
                                        ))
                                        .color(palette.text_secondary),
                                    );
                                });
                            },
                        );
                    }
                },
            );

            ui.add_space(12.0);

            // Row 2: System Information & Configuration
            responsive_split(
                ui,
                SplitConfig::new("overview_row2")
                    .breakpoint(720.0)
                    .default_fraction(0.5)
                    .min_widths(260.0, 260.0)
                    .match_heights(true),
                |ui, pane| {
                    if pane == 0 {
                        cockpit_card(
                            ui,
                            palette,
                            "System Information",
                            |ui| {
                                if ui.link("View hardware details ->").clicked() {
                                    session.overview_subview = OverviewSubView::Hardware;
                                }
                            },
                            |ui| {
                                let ov = &session.overview;
                                let model_str = match (
                                    ov.hardware_vendor.is_empty(),
                                    ov.hardware_model.is_empty(),
                                ) {
                                    (false, false) => {
                                        format!("{} {}", ov.hardware_vendor, ov.hardware_model)
                                    }
                                    (true, false) => ov.hardware_model.clone(),
                                    (false, true) => ov.hardware_vendor.clone(),
                                    (true, true) => "-".to_owned(),
                                };
                                Grid::new("overview_sys_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 6.0])
                                    .show(ui, |ui| {
                                        kv_row(ui, palette, "Hardware Model", &model_str, false);
                                        kv_row(
                                            ui,
                                            palette,
                                            "CPU",
                                            if ov.cpu_model.is_empty() {
                                                "-"
                                            } else {
                                                &ov.cpu_model
                                            },
                                            false,
                                        );
                                        kv_row(ui, palette, "Operating System", os_name, false);
                                        kv_row(
                                            ui,
                                            palette,
                                            "Kernel",
                                            if ov.kernel.is_empty() {
                                                "-"
                                            } else {
                                                &ov.kernel
                                            },
                                            true,
                                        );
                                        kv_row(
                                            ui,
                                            palette,
                                            "Architecture",
                                            if ov.architecture.is_empty() {
                                                "-"
                                            } else {
                                                &ov.architecture
                                            },
                                            true,
                                        );
                                        kv_row(
                                            ui,
                                            palette,
                                            "Virtualization",
                                            if ov.virtualization.is_empty() {
                                                "bare-metal"
                                            } else {
                                                &ov.virtualization
                                            },
                                            false,
                                        );
                                        kv_row(
                                            ui,
                                            palette,
                                            "BIOS / Firmware",
                                            if ov.bios_version.is_empty() {
                                                "-"
                                            } else {
                                                &ov.bios_version
                                            },
                                            true,
                                        );
                                        kv_row(
                                            ui,
                                            palette,
                                            "Machine ID",
                                            if ov.machine_id.is_empty() {
                                                "-"
                                            } else {
                                                &ov.machine_id
                                            },
                                            true,
                                        );
                                    });
                            },
                        );
                    } else {
                        cockpit_card(
                            ui,
                            palette,
                            "Configuration",
                            |ui| {
                                badge_chip(
                                    ui,
                                    palette,
                                    session.profile.transport.label(),
                                    StatusTone::Accent,
                                );
                            },
                            |ui| {
                                let ov = &session.overview;
                                hscroll_table(ui, "overview_cfg_hscroll", |ui| {
                                    Grid::new("overview_cfg_grid")
                                        .num_columns(3)
                                        .spacing([12.0, 8.0])
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("Hostname")
                                                    .size(palette.pt(12.5))
                                                    .color(palette.text_secondary),
                                            );
                                            let shown_host = if !ov.pretty_hostname.is_empty() {
                                                format!("{} ({})", ov.pretty_hostname, ov.hostname)
                                            } else if !ov.hostname.is_empty() {
                                                ov.hostname.clone()
                                            } else {
                                                "-".to_owned()
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&shown_host).strong(),
                                                )
                                                .wrap(),
                                            );
                                            if ui.small_button("Edit").clicked() {
                                                session.edit_static_hostname =
                                                    if ov.static_hostname.is_empty() {
                                                        ov.hostname.clone()
                                                    } else {
                                                        ov.static_hostname.clone()
                                                    };
                                                session.edit_pretty_hostname =
                                                    ov.pretty_hostname.clone();
                                                session.show_hostname_dialog = true;
                                            }
                                            ui.end_row();

                                            ui.label(
                                                RichText::new("System Time")
                                                    .size(palette.pt(12.5))
                                                    .color(palette.text_secondary),
                                            );
                                            ui.label(if ov.timezone.is_empty() {
                                                "UTC"
                                            } else {
                                                &ov.timezone
                                            });
                                            if ui.small_button("Edit").clicked() {
                                                session.edit_timezone = ov.timezone.clone();
                                                session.show_timezone_dialog = true;
                                            }
                                            ui.end_row();

                                            ui.label(
                                                RichText::new("NTP Sync")
                                                    .size(palette.pt(12.5))
                                                    .color(palette.text_secondary),
                                            );
                                            let ntp_txt =
                                                match (ov.ntp_enabled, ov.ntp_synchronized) {
                                                    (Some(true), Some(true)) => {
                                                        "Enabled & Synchronized"
                                                    }
                                                    (Some(true), _) => "Enabled (syncing)",
                                                    (Some(false), _) => "Disabled",
                                                    _ => "Unknown",
                                                };
                                            ui.label(ntp_txt);
                                            if let Some(enabled) = ov.ntp_enabled {
                                                let btn =
                                                    if enabled { "Disable" } else { "Enable" };
                                                if ui.small_button(btn).clicked() {
                                                    cmds.push(UiCommand::SetNtp {
                                                        session_id: session.id,
                                                        enabled: !enabled,
                                                    });
                                                }
                                            } else {
                                                ui.label("");
                                            }
                                            ui.end_row();

                                            ui.label(
                                                RichText::new("systemd")
                                                    .size(palette.pt(12.5))
                                                    .color(palette.text_secondary),
                                            );
                                            ui.label(format!(
                                                "v{} ({} units)",
                                                if ov.systemd_version.is_empty() {
                                                    "?"
                                                } else {
                                                    &ov.systemd_version
                                                },
                                                session.units.len()
                                            ));
                                            if ui.small_button("Services").clicked() {
                                                nav.jump_tab = Some(ViewTab::Systemd);
                                            }
                                            ui.end_row();

                                            ui.label(
                                                RichText::new("Endpoint")
                                                    .size(palette.pt(12.5))
                                                    .color(palette.text_secondary),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        session.profile.display_endpoint(),
                                                    )
                                                    .monospace(),
                                                )
                                                .wrap(),
                                            );
                                            ui.label("");
                                            ui.end_row();
                                        });
                                });
                            },
                        );
                    }
                },
            );
        });

    render_hostname_timezone_modals(ui.ctx(), palette, session, cmds);

    if nav.filter_failed_units {
        session.unit_state_filter = UnitStateFilter::Failed;
    }
    nav
}

fn render_hardware_subview(ui: &mut Ui, palette: &CockpitPalette, session: &mut HostSessionState) {
    if session.hardware.loading && !session.hardware.loaded {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Inspecting remote CPU, vulnerabilities, and PCI bus...");
        });
        return;
    }

    ScrollArea::vertical()
        .id_salt("hwinfo_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            responsive_split(
                ui,
                SplitConfig::new("overview_hw_top")
                    .breakpoint(720.0)
                    .default_fraction(0.5)
                    .min_widths(260.0, 260.0)
                    .match_heights(true),
                |ui, pane| {
                    if pane == 0 {
                        cockpit_card(
                            ui,
                            palette,
                            "Processor & Cache (lscpu)",
                            |_| {},
                            |ui| {
                                Grid::new("hw_cpu_grid")
                                    .num_columns(2)
                                    .spacing([14.0, 5.0])
                                    .striped(true)
                                    .show(ui, |ui| {
                                        for (k, v) in &session.hardware.cpu_summary {
                                            kv_row(ui, palette, k, v, false);
                                        }
                                    });
                            },
                        );
                    } else {
                        cockpit_card(
                            ui,
                            palette,
                            "CPU Security Mitigations",
                            |ui| {
                                badge_chip(
                                    ui,
                                    palette,
                                    &format!("{} checks", session.hardware.vulnerabilities.len()),
                                    StatusTone::Info,
                                );
                            },
                            |ui| {
                                hscroll_table(ui, "hw_vuln_hscroll", |ui| {
                                    Grid::new("hw_vuln_grid")
                                        .num_columns(2)
                                        .spacing([12.0, 5.0])
                                        .striped(true)
                                        .show(ui, |ui| {
                                            for (name, status) in &session.hardware.vulnerabilities
                                            {
                                                ui.monospace(name);
                                                let tone = if status.starts_with("Vulnerable") {
                                                    StatusTone::Danger
                                                } else if status.starts_with("Mitigation")
                                                    || status.starts_with("Not affected")
                                                {
                                                    StatusTone::Success
                                                } else {
                                                    StatusTone::Neutral
                                                };
                                                status_pill(ui, palette, status, tone);
                                                ui.end_row();
                                            }
                                        });
                                });
                            },
                        );
                    }
                },
            );

            ui.add_space(12.0);
            let pci_count = session.hardware.pci_devices.len();
            let needle = session.hardware.pci_filter.to_ascii_lowercase();
            cockpit_card(
                ui,
                palette,
                "PCI Devices",
                |ui| {
                    badge_chip(
                        ui,
                        palette,
                        &format!("{pci_count} devices"),
                        StatusTone::Neutral,
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut session.hardware.pci_filter)
                            .desired_width(180.0)
                            .hint_text("Filter PCI devices"),
                    )
                    .accessible_name("Filter PCI devices");
                },
                |ui| {
                    hscroll_table(ui, "hw_pci_hscroll", |ui| {
                        Grid::new("hw_pci_grid")
                            .num_columns(3)
                            .spacing([14.0, 5.0])
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong("Slot");
                                ui.strong("Class");
                                ui.strong("Device");
                                ui.end_row();
                                for dev in &session.hardware.pci_devices {
                                    if !needle.is_empty()
                                        && !dev.class.to_ascii_lowercase().contains(&needle)
                                        && !dev.description.to_ascii_lowercase().contains(&needle)
                                        && !dev.slot.to_ascii_lowercase().contains(&needle)
                                    {
                                        continue;
                                    }
                                    ui.monospace(&dev.slot);
                                    ui.label(RichText::new(&dev.class).color(palette.accent));
                                    ui.label(&dev.description);
                                    ui.end_row();
                                }
                            });
                    });
                },
            );
        });
}

fn render_hostname_timezone_modals(
    ctx: &egui::Context,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    let vp = ctx.viewport_rect();
    let max_modal_w = (vp.width() - 28.0).max(260.0);
    let max_modal_h = (vp.height() - 36.0).max(200.0);

    if session.show_hostname_dialog {
        let mut open = true;
        let mut save = false;
        egui::Window::new("Change Hostname")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .max_size([460.0f32.min(max_modal_w), max_modal_h])
            .constrain_to(vp.shrink(8.0))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                Grid::new("edit_host_grid")
                    .num_columns(2)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Pretty Hostname:");
                        ui.text_edit_singleline(&mut session.edit_pretty_hostname);
                        ui.end_row();
                        ui.label("Real (Static) Hostname:");
                        ui.text_edit_singleline(&mut session.edit_static_hostname);
                        ui.end_row();
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, palette, "Change").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        session.show_hostname_dialog = false;
                    }
                });
            });
        if !open {
            session.show_hostname_dialog = false;
        }
        if save {
            session.show_hostname_dialog = false;
            cmds.push(UiCommand::SetHostname {
                session_id: session.id,
                static_hostname: session.edit_static_hostname.trim().to_owned(),
                pretty_hostname: session.edit_pretty_hostname.trim().to_owned(),
            });
        }
    }

    if session.show_timezone_dialog {
        let mut open = true;
        let mut save = false;
        egui::Window::new("Set System Timezone")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .max_size([460.0f32.min(max_modal_w), max_modal_h])
            .constrain_to(vp.shrink(8.0))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let tz_lbl = ui.label("IANA Timezone:");
                    ui.add(
                        egui::TextEdit::singleline(&mut session.edit_timezone)
                            .hint_text("e.g. America/Los_Angeles or UTC")
                            .desired_width(220.0),
                    )
                    .labelled_by(tz_lbl.id);
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for tz in [
                        "UTC",
                        "America/Los_Angeles",
                        "America/New_York",
                        "Europe/London",
                        "Europe/Berlin",
                        "Asia/Tokyo",
                    ] {
                        if ui.small_button(tz).clicked() {
                            session.edit_timezone = tz.to_owned();
                        }
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, palette, "Apply Timezone").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        session.show_timezone_dialog = false;
                    }
                });
            });
        if !open {
            session.show_timezone_dialog = false;
        }
        if save && !session.edit_timezone.trim().is_empty() {
            session.show_timezone_dialog = false;
            cmds.push(UiCommand::SetTimezone {
                session_id: session.id,
                timezone: session.edit_timezone.trim().to_owned(),
            });
        }
    }
}

#[allow(non_snake_case)]
fn Color32_TRANSPARENT() -> egui::Color32 {
    egui::Color32::TRANSPARENT
}
