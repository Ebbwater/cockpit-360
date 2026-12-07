use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{ConfirmAction, HostSessionState, NetworkSubTab, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    ChartSeries, SplitConfig, badge_chip, cockpit_card, danger_button, format_bytes, format_rate,
    hscroll_table, kv_row, page_header, primary_button, responsive_split, status_pill,
    time_series_chart,
};

pub(crate) fn firewall_delete_request(
    session_id: u64,
    backend: &str,
    rule_id: String,
) -> ConfirmAction {
    ConfirmAction::DeleteFirewallRule {
        session_id,
        backend: backend.to_owned(),
        rule_id,
    }
}

pub(crate) fn firewall_add_request(
    session_id: u64,
    backend: &str,
    spec: String,
    allow: bool,
) -> ConfirmAction {
    ConfirmAction::AddFirewallRule {
        session_id,
        backend: backend.to_owned(),
        spec,
        allow,
    }
}

pub(crate) fn firewall_toggle_request(
    session_id: u64,
    backend: &str,
    enabled: bool,
) -> ConfirmAction {
    ConfirmAction::ToggleFirewall {
        session_id,
        backend: backend.to_owned(),
        enabled,
    }
}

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
                                let Some(iface) = session
                                    .interfaces
                                    .iter()
                                    .find(|i| i.name == sel)
                                    .cloned()
                                else {
                                    return;
                                };
                                if session.net_edit_iface.as_deref() != Some(iface.name.as_str()) {
                                    session.net_edit_iface = Some(iface.name.clone());
                                    session.net_edit_manual =
                                        iface.ipv4_method.eq_ignore_ascii_case("manual");
                                    session.net_edit_addr = iface
                                        .ipv4_addresses
                                        .first()
                                        .cloned()
                                        .or_else(|| {
                                            iface
                                                .addresses
                                                .iter()
                                                .find(|a| !a.contains(':'))
                                                .cloned()
                                        })
                                        .unwrap_or_default();
                                    session.net_edit_gateway = iface.gateway.clone();
                                    session.net_edit_dns = iface.dns.join(", ");
                                }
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
                                        kv_row(
                                            ui,
                                            palette,
                                            "MAC Address",
                                            if iface.mac.is_empty() { "-" } else { &iface.mac },
                                            true,
                                        );
                                        kv_row(ui, palette, "MTU", &iface.mtu.to_string(), true);
                                        if let Some(conn) = &iface.nm_connection {
                                            kv_row(ui, palette, "NM Profile", conn, false);
                                        }
                                        if !iface.ipv4_method.is_empty() {
                                            kv_row(
                                                ui,
                                                palette,
                                                "IPv4 Method",
                                                &iface.ipv4_method,
                                                false,
                                            );
                                        }
                                        if !iface.gateway.is_empty() {
                                            kv_row(
                                                ui,
                                                palette,
                                                "Default Gateway",
                                                &iface.gateway,
                                                true,
                                            );
                                        }
                                        if !iface.dns.is_empty() {
                                            kv_row(
                                                ui,
                                                palette,
                                                "DNS Servers",
                                                &iface.dns.join(", "),
                                                true,
                                            );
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

                                ui.add_space(10.0);
                                ui.strong(format!("{} Throughput", iface.name));
                                let iface_rx: Vec<f32> = session
                                    .net_iface_rx_history
                                    .get(&iface.name)
                                    .map(|q| q.iter().copied().collect())
                                    .unwrap_or_else(|| vec![iface.rx_bytes_per_sec as f32]);
                                let iface_tx: Vec<f32> = session
                                    .net_iface_tx_history
                                    .get(&iface.name)
                                    .map(|q| q.iter().copied().collect())
                                    .unwrap_or_else(|| vec![iface.tx_bytes_per_sec as f32]);
                                time_series_chart(
                                    ui,
                                    palette,
                                    74.0,
                                    None,
                                    |v| format_rate(v as f64),
                                    &[
                                        ChartSeries {
                                            label: "RX",
                                            color: palette.chart_rx,
                                            values: &iface_rx,
                                            fill_area: true,
                                        },
                                        ChartSeries {
                                            label: "TX",
                                            color: palette.chart_tx,
                                            values: &iface_tx,
                                            fill_area: false,
                                        },
                                    ],
                                );

                                if iface.name != "lo" {
                                    ui.add_space(10.0);
                                    ui.separator();
                                    ui.add_space(6.0);
                                    ui.strong("IPv4 & DNS Configuration (NetworkManager)");
                                    ui.add_space(4.0);
                                    if iface.nm_connection.is_some() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.selectable_value(
                                                &mut session.net_edit_manual,
                                                false,
                                                "Automatic (DHCP)",
                                            );
                                            ui.selectable_value(
                                                &mut session.net_edit_manual,
                                                true,
                                                "Manual (Static)",
                                            );
                                        });
                                        ui.add_space(4.0);
                                        Grid::new("iface_ipv4_edit_grid")
                                            .num_columns(2)
                                            .spacing([10.0, 5.0])
                                            .show(ui, |ui| {
                                                if session.net_edit_manual {
                                                    let addr_lbl = ui.label("IPv4 CIDR:");
                                                    ui.add(
                                                        egui::TextEdit::singleline(
                                                            &mut session.net_edit_addr,
                                                        )
                                                        .desired_width(180.0)
                                                        .hint_text("192.168.1.50/24"),
                                                    )
                                                    .labelled_by(addr_lbl.id);
                                                    ui.end_row();
                                                    let gw_lbl = ui.label("Gateway:");
                                                    ui.add(
                                                        egui::TextEdit::singleline(
                                                            &mut session.net_edit_gateway,
                                                        )
                                                        .desired_width(180.0)
                                                        .hint_text("192.168.1.1"),
                                                    )
                                                    .labelled_by(gw_lbl.id);
                                                    ui.end_row();
                                                }
                                                let dns_lbl = ui.label("DNS Servers:");
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut session.net_edit_dns,
                                                    )
                                                    .desired_width(180.0)
                                                    .hint_text("1.1.1.1, 8.8.8.8"),
                                                )
                                                .labelled_by(dns_lbl.id);
                                                ui.end_row();
                                            });
                                        ui.add_space(6.0);
                                        if primary_button(ui, palette, "Apply IPv4 / DNS").clicked()
                                        {
                                            cmds.push(UiCommand::ConfigureInterfaceIpv4 {
                                                session_id: session.id,
                                                ifname: iface.name.clone(),
                                                nm_connection: iface.nm_connection.clone(),
                                                manual: session.net_edit_manual,
                                                address_cidr: session.net_edit_addr.clone(),
                                                gateway: session.net_edit_gateway.clone(),
                                                dns: session.net_edit_dns.clone(),
                                            });
                                        }
                                    } else {
                                        ui.small(
                                            RichText::new("No active NetworkManager profile bound to this interface.")
                                                .color(palette.text_muted),
                                        );
                                    }
                                }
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
                    let mut toggle_firewall: Option<bool> = None;
                    cockpit_card(
                        ui,
                        palette,
                        &format!("Firewall ({})", session.firewall.backend),
                        |ui| {
                            match session.firewall.active {
                                Some(true) => {
                                    status_pill(ui, palette, "Active", StatusTone::Success);
                                }
                                Some(false) => {
                                    status_pill(ui, palette, "Inactive", StatusTone::Warning);
                                }
                                None => {
                                    status_pill(ui, palette, "Status Unknown", StatusTone::Neutral);
                                }
                            }
                            if matches!(session.firewall.backend.as_str(), "ufw" | "firewalld") {
                                if session.firewall.active == Some(true) {
                                    if danger_button(ui, palette, "Disable Firewall").clicked() {
                                        toggle_firewall = Some(false);
                                    }
                                } else if primary_button(ui, palette, "Enable Firewall").clicked() {
                                    toggle_firewall = Some(true);
                                }
                            }
                        },
                        |ui| {
                            if matches!(session.firewall.backend.as_str(), "ufw" | "firewalld") {
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(&mut session.fw_rule_allow, true, "Allow");
                                    ui.selectable_value(&mut session.fw_rule_allow, false, "Deny");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut session.fw_rule_spec)
                                            .desired_width(180.0)
                                            .hint_text("22/tcp, 8080/tcp, or ssh"),
                                    )
                                    .accessible_name("Firewall rule specification");
                                    let can_add = !session.fw_rule_spec.trim().is_empty();
                                    ui.add_enabled_ui(can_add, |ui| {
                                        if primary_button(ui, palette, "Add Rule").clicked() {
                                            let spec = session.fw_rule_spec.trim().to_owned();
                                            session.pending_confirm = Some(firewall_add_request(
                                                session.id,
                                                &session.firewall.backend,
                                                spec,
                                                session.fw_rule_allow,
                                            ));
                                        }
                                    });
                                });
                                ui.add_space(8.0);
                            }

                            if !session.firewall.rules.is_empty() {
                                hscroll_table(ui, "firewall_rules_hscroll", |ui| {
                                    Grid::new("firewall_rules_grid")
                                        .striped(true)
                                        .num_columns(5)
                                        .spacing([12.0, 5.0])
                                        .show(ui, |ui| {
                                            ui.strong("ID");
                                            ui.strong("Rule / Port");
                                            ui.strong("Action");
                                            ui.strong("Scope");
                                            ui.strong("Manage");
                                            ui.end_row();
                                            for rule in &session.firewall.rules {
                                                ui.monospace(&rule.id);
                                                ui.monospace(&rule.target);
                                                let tone = if rule.action.contains("ALLOW") {
                                                    StatusTone::Success
                                                } else if rule.action.contains("DENY")
                                                    || rule.action.contains("REJECT")
                                                {
                                                    StatusTone::Danger
                                                } else {
                                                    StatusTone::Neutral
                                                };
                                                badge_chip(ui, palette, &rule.action, tone);
                                                ui.label(&rule.source);
                                                if danger_button(ui, palette, "Delete").clicked() {
                                                    session.pending_confirm =
                                                        Some(firewall_delete_request(
                                                            session.id,
                                                            &session.firewall.backend,
                                                            rule.id.clone(),
                                                        ));
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                                ui.add_space(8.0);
                            }

                            if session.firewall.summary.is_empty() {
                                ui.label("No firewall status retrieved (elevate to administrative access if ufw/firewalld requires root).");
                            } else {
                                ui.add(
                                    egui::TextEdit::multiline(&mut session.firewall.summary.as_str())
                                        .code_editor()
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(8),
                                )
                                .accessible_name("Firewall status output");
                            }
                        },
                    );
                    if let Some(enabled) = toggle_firewall {
                        session.pending_confirm = Some(firewall_toggle_request(
                            session.id,
                            &session.firewall.backend,
                            enabled,
                        ));
                    }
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
                                                .size(palette.pt(11.5))
                                                .color(palette.text_muted),
                                        );
                                        ui.monospace(
                                            RichText::new(&e.unit)
                                                .size(palette.pt(11.5))
                                                .color(palette.accent),
                                        );
                                        ui.monospace(RichText::new(&e.message).size(palette.pt(12.0)));
                                    });
                                }
                            }
                        },
                    );
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_delete_requires_confirmation() {
        let action = firewall_delete_request(7, "ufw", "22".into());
        match action {
            ConfirmAction::DeleteFirewallRule {
                session_id,
                backend,
                rule_id,
            } => {
                assert_eq!(session_id, 7);
                assert_eq!(backend, "ufw");
                assert_eq!(rule_id, "22");
            }
            other => panic!("expected a confirmation, got {other:?}"),
        }
    }

    #[test]
    fn firewall_add_and_toggle_require_confirmation() {
        let add = firewall_add_request(3, "firewalld", "22/tcp".into(), false);
        assert!(matches!(
            add,
            ConfirmAction::AddFirewallRule {
                session_id: 3,
                ref backend,
                ref spec,
                allow: false,
            } if backend == "firewalld" && spec == "22/tcp"
        ));

        let toggle = firewall_toggle_request(3, "ufw", false);
        assert!(matches!(
            toggle,
            ConfirmAction::ToggleFirewall {
                session_id: 3,
                ref backend,
                enabled: false,
            } if backend == "ufw"
        ));
    }
}
