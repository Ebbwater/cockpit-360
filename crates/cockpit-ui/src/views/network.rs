use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{HostSessionState, NetworkSubTab, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    ChartSeries, SplitConfig, badge_chip, cockpit_card, format_bytes, format_rate, hscroll_table,
    kv_row, page_header, primary_button, responsive_split, status_pill, time_series_chart,
};

pub fn render_network(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    page_header(
        ui,
        palette,
        "Networking",
        "Network throughput telemetry, interfaces, routing table, listening sockets, and firewall",
        |ui| {
            if session.storage_loading {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                session.storage_loading = true;
                cmds.push(UiCommand::RefreshStorageAndNet {
                    session_id: session.id,
                });
            }
        },
    );

    ScrollArea::vertical()
        .id_salt("net_main_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Dual RX / TX real-time charts matching real Cockpit Networking
            responsive_split(
                ui,
                SplitConfig::new("network_charts_split")
                    .breakpoint(680.0)
                    .default_fraction(0.5)
                    .min_widths(220.0, 220.0)
                    .match_heights(true),
                |ui, pane| {
                if pane == 0 {
                let rx_vals: Vec<f32> = session.overview.net_rx_history.iter().copied().collect();

                cockpit_card(
                    ui,
                    palette,
                    "Receiving",
                    |ui| {
                        ui.monospace(
                            RichText::new(format_rate(session.overview.net_rx_total_bps))
                                .strong()
                                .color(palette.chart_rx),
                        );
                    },
                    |ui| {
                        time_series_chart(
                            ui,
                            palette,
                            92.0,
                            None,
                            |v| format_rate(v as f64),
                            &[ChartSeries {
                                label: "RX",
                                color: palette.chart_rx,
                                values: &rx_vals,
                                fill_area: true,
                            }],
                        );
                    },
                );
                } else {
                let tx_vals: Vec<f32> = session.overview.net_tx_history.iter().copied().collect();
                cockpit_card(
                    ui,
                    palette,
                    "Sending",
                    |ui| {
                        ui.monospace(
                            RichText::new(format_rate(session.overview.net_tx_total_bps))
                                .strong()
                                .color(palette.chart_tx),
                        );
                    },
                    |ui| {
                        time_series_chart(
                            ui,
                            palette,
                            92.0,
                            None,
                            |v| format_rate(v as f64),
                            &[ChartSeries {
                                label: "TX",
                                color: palette.chart_tx,
                                values: &tx_vals,
                                fill_area: true,
                            }],
                        );
                    },
                );
                }
            });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut session.network_subtab,
                    NetworkSubTab::Interfaces,
                    format!("Interfaces ({})", session.interfaces.len()),
                );
                ui.selectable_value(
                    &mut session.network_subtab,
                    NetworkSubTab::RoutesAndPorts,
                    format!(
                        "Routes ({}) & Ports ({})",
                        session.routes.len(),
                        session.sockets.len()
                    ),
                );
                ui.selectable_value(
                    &mut session.network_subtab,
                    NetworkSubTab::Firewall,
                    "Firewall",
                );
                ui.selectable_value(
                    &mut session.network_subtab,
                    NetworkSubTab::Logs,
                    format!("Networking Logs ({})", session.network_logs.len()),
                );
            });
            ui.add_space(8.0);

            match session.network_subtab {
                NetworkSubTab::Interfaces => {
                    responsive_split(
                        ui,
                        SplitConfig::new("network_ifaces_split")
                            .breakpoint(740.0)
                            .default_fraction(0.52)
                            .min_widths(250.0, 250.0),
                        |ui, pane| {
                        if pane == 0 {
                        cockpit_card(
                            ui,
                            palette,
                            "Interfaces",
                            |_| {},
                            |ui| {
                                hscroll_table(ui, "net_grid_hscroll", |ui| {
                                    Grid::new("net_grid")
                                        .striped(true)
                                        .num_columns(5)
                                        .spacing([12.0, 6.0])
                                        .show(ui, |ui| {
                                            ui.strong("Interface");
                                            ui.strong("State");
                                            ui.strong("Addresses");
                                            ui.strong("RX Rate");
                                            ui.strong("TX Rate");
                                            ui.end_row();

                                            for iface in &session.interfaces {
                                                let is_sel = session.selected_iface.as_deref()
                                                    == Some(iface.name.as_str());
                                                if ui.selectable_label(is_sel, &iface.name).clicked() {
                                                    session.selected_iface = Some(iface.name.clone());
                                                }
                                                let tone = if iface.operstate.eq_ignore_ascii_case("UP")
                                                {
                                                    StatusTone::Success
                                                } else {
                                                    StatusTone::Neutral
                                                };
                                                status_pill(ui, palette, &iface.operstate, tone);
                                                ui.monospace(iface.addresses.join("\n"));
                                                ui.monospace(format_rate(iface.rx_bytes_per_sec));
                                                ui.monospace(format_rate(iface.tx_bytes_per_sec));
                                                ui.end_row();
                                            }
                                        });
                                });
                            },
                        );
                        } else {
                        cockpit_card(
                            ui,
                            palette,
                            "Interface Details",
                            |_| {},
                            |ui| {
                                let Some(sel) = session.selected_iface.clone() else {
                                    ui.label(
                                        RichText::new("Select an interface to inspect configuration, counters, and link state.")
                                            .color(palette.text_secondary),
                                    );
                                    return;
                                };
                                let Some(iface) =
                                    session.interfaces.iter().find(|i| i.name == sel)
                                else {
                                    return;
                                };
                                let is_up = iface.operstate.eq_ignore_ascii_case("UP");
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(&iface.name);
                                    badge_chip(ui, palette, &iface.kind, StatusTone::Info);
                                    if iface.name != "lo" {
                                        if is_up {
                                            if ui.small_button("Take Down").clicked() {
                                                cmds.push(UiCommand::SetInterfaceState {
                                                    session_id: session.id,
                                                    ifname: iface.name.clone(),
                                                    up: false,
                                                });
                                            }
                                        } else if primary_button(ui, palette, "Bring Up").clicked()
                                        {
                                            cmds.push(UiCommand::SetInterfaceState {
                                                session_id: session.id,
                                                ifname: iface.name.clone(),
                                                up: true,
                                            });
                                        }
                                    }
                                });
                                ui.add_space(8.0);
                                Grid::new("iface_detail_grid")
                                    .num_columns(2)
                                    .spacing([14.0, 5.0])
                                    .show(ui, |ui| {
                                        kv_row(ui, palette, "OperState", &iface.operstate, false);
                                        kv_row(ui, palette, "MAC Address", if iface.mac.is_empty() { "-" } else { &iface.mac }, true);
                                        kv_row(ui, palette, "MTU", &iface.mtu.to_string(), true);
                                        if let Some(conn) = &iface.nm_connection {
                                            kv_row(ui, palette, "NM Profile", conn, false);
                                        }
                                        if !iface.gateway.is_empty() {
                                            kv_row(ui, palette, "Default Gateway", &iface.gateway, true);
                                        }
                                        let addrs = if iface.addresses.is_empty() {
                                            "-".to_owned()
                                        } else {
                                            iface.addresses.join(", ")
                                        };
                                        kv_row(ui, palette, "Addresses", &addrs, true);
                                        kv_row(
                                            ui,
                                            palette,
                                            "Total RX",
                                            &format!(
                                                "{} ({})",
                                                format_bytes(iface.rx_bytes),
                                                format_rate(iface.rx_bytes_per_sec)
                                            ),
                                            true,
                                        );
                                        kv_row(
                                            ui,
                                            palette,
                                            "Total TX",
                                            &format!(
                                                "{} ({})",
                                                format_bytes(iface.tx_bytes),
                                                format_rate(iface.tx_bytes_per_sec)
                                            ),
                                            true,
                                        );
                                    });
                            },
                        );
                        }
                    });
                }
                NetworkSubTab::RoutesAndPorts => {
                    responsive_split(
                        ui,
                        SplitConfig::new("network_routes_split")
                            .breakpoint(740.0)
                            .default_fraction(0.5)
                            .min_widths(250.0, 250.0),
                        |ui, pane| {
                        if pane == 0 {
                        cockpit_card(
                            ui,
                            palette,
                            "Routing Table (ip route)",
                            |_| {},
                            |ui| {
                                hscroll_table(ui, "routes_grid_hscroll", |ui| {
                                    Grid::new("routes_grid")
                                        .striped(true)
                                        .num_columns(4)
                                        .spacing([12.0, 5.0])
                                        .show(ui, |ui| {
                                            ui.strong("Destination");
                                            ui.strong("Gateway");
                                            ui.strong("Dev");
                                            ui.strong("Proto");
                                            ui.end_row();
                                            for r in &session.routes {
                                                ui.monospace(&r.dst);
                                                ui.monospace(&r.gateway);
                                                ui.monospace(&r.dev);
                                                ui.label(&r.protocol);
                                                ui.end_row();
                                            }
                                        });
                                });
                            },
                        );
                        } else {
                        cockpit_card(
                            ui,
                            palette,
                            "Listening Sockets (ss -tulnp)",
                            |_| {},
                            |ui| {
                                hscroll_table(ui, "sockets_grid_hscroll", |ui| {
                                    Grid::new("sockets_grid")
                                        .striped(true)
                                        .num_columns(3)
                                        .spacing([12.0, 5.0])
                                        .show(ui, |ui| {
                                            ui.strong("Proto");
                                            ui.strong("Local Address");
                                            ui.strong("Process");
                                            ui.end_row();
                                            for s in &session.sockets {
                                                badge_chip(ui, palette, &s.proto, StatusTone::Info);
                                                ui.monospace(&s.local_addr);
                                                ui.monospace(&s.process);
                                                ui.end_row();
                                            }
                                        });
                                });
                            },
                        );
                        }
                    });
                }
                NetworkSubTab::Firewall => {
                    cockpit_card(
                        ui,
                        palette,
                        &format!("Firewall ({})", session.firewall.backend),
                        |ui| match session.firewall.active {
                            Some(true) => {
                                status_pill(ui, palette, "Active", StatusTone::Success);
                            }
                            Some(false) => {
                                status_pill(ui, palette, "Inactive", StatusTone::Warning);
                            }
                            None => {
                                status_pill(ui, palette, "Status Unknown", StatusTone::Neutral);
                            }
                        },
                        |ui| {
                            if session.firewall.summary.is_empty() {
                                ui.label("No firewall status retrieved (elevate to administrative access if ufw/firewalld requires root).");
                            } else {
                                ui.add(
                                    egui::TextEdit::multiline(&mut session.firewall.summary.as_str())
                                        .code_editor()
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(14),
                                );
                            }
                        },
                    );
                }
                NetworkSubTab::Logs => {
                    cockpit_card(
                        ui,
                        palette,
                        "Networking Logs (NetworkManager / systemd-networkd)",
                        |_| {},
                        |ui| {
                            if session.network_logs.is_empty() {
                                ui.label("No recent networking log entries.");
                            } else {
                                for e in &session.network_logs {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.monospace(
                                            RichText::new(&e.timestamp_display)
                                                .size(11.5)
                                                .color(palette.text_muted),
                                        );
                                        ui.monospace(
                                            RichText::new(&e.unit)
                                                .size(11.5)
                                                .color(palette.accent),
                                        );
                                        ui.monospace(RichText::new(&e.message).size(12.0));
                                    });
                                }
                            }
                        },
                    );
                }
            }
        });
}
