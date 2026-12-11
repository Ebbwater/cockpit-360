use egui::{Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::model::{
    ConfirmAction, DiscoveredPlugin, HostSessionState, PluginFilterMode, PluginKind, ProcessRow,
    ProcessSortKey, UiCommand, UnitAction, ViewTab,
};
use crate::plugins::open_url_in_browser;
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, card_frame, cockpit_card, danger_button, format_bytes, hscroll_table,
    kv_row, page_header, primary_button, responsive_split, status_pill, wide_or_vscroll,
};

pub struct PluginsNavAction {
    pub jump_tab: Option<ViewTab>,
}

pub fn render_plugins(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    terminal_focused: &mut bool,
    cmds: &mut Vec<UiCommand>,
) -> PluginsNavAction {
    let mut nav = PluginsNavAction { jump_tab: None };

    let endpoint = session.profile.display_endpoint();
    page_header(
        ui,
        palette,
        "Legacy Cockpit Plugins",
        &format!(
            "Host: {endpoint} · Manifest discovery, native/PTY renderers, external web apps & loopback proxy"
        ),
        |ui| {
            if session.plugins_loading {
                ui.spinner();
            }
            if ui.button("Refresh Manifests").clicked() {
                session.plugins_loading = true;
                cmds.push(UiCommand::DiscoverPlugins {
                    session_id: session.id,
                });
            }
            if session.plugin_proxy_url.is_none()
                && primary_button(ui, palette, "Start Plugin Proxy").clicked()
            {
                let pkg = session
                    .selected_plugin
                    .clone()
                    .unwrap_or_else(|| "system".to_owned());
                cmds.push(UiCommand::StartPluginProxy {
                    session_id: session.id,
                    package: pkg,
                });
            }
        },
    );

    if session.plugins.is_empty()
        && !session.plugins_loading
        && let Some(info) = &session.server_info
    {
        for name in info.packages.keys() {
            session.plugins.push(DiscoveredPlugin {
                id: name.clone(),
                label: name.clone(),
                description: String::new(),
                version: String::new(),
                order: 100,
                entry_path: "index.html".into(),
                kind: PluginKind::CockpitHtmlJs,
                external_url: None,
                pty_spawn: None,
                pty_environ: Vec::new(),
                nav_entries: Vec::new(),
                csp: None,
            });
        }
    }

    if session.selected_plugin.is_none()
        && let Some(first) = session
            .plugins
            .iter()
            .find(|p| p.kind != PluginKind::CoreBuiltIn)
            .or_else(|| session.plugins.first())
    {
        session.selected_plugin = Some(first.id.clone());
    }

    // Filter toolbar
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut session.plugins_mode,
            PluginFilterMode::CustomOnly,
            "Custom Plugins",
        );
        ui.selectable_value(
            &mut session.plugins_mode,
            PluginFilterMode::NativeAndPty,
            "Native & PTY",
        );
        ui.selectable_value(
            &mut session.plugins_mode,
            PluginFilterMode::WebApps,
            "Web Dashboards",
        );
        ui.selectable_value(
            &mut session.plugins_mode,
            PluginFilterMode::AllPackages,
            format!("All Packages ({})", session.plugins.len()),
        );
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut session.plugins_filter)
                .desired_width(200.0)
                .hint_text("Search plugins"),
        )
        .accessible_name("Search plugins");
        if let Some(base) = &session.plugin_proxy_url {
            status_pill(ui, palette, &format!("Proxy {base}"), StatusTone::Success);
        }
    });
    ui.add_space(8.0);

    let needle = session.plugins_filter.to_ascii_lowercase();
    let filtered: Vec<DiscoveredPlugin> = session
        .plugins
        .iter()
        .filter(|p| {
            let mode_ok = match session.plugins_mode {
                PluginFilterMode::CustomOnly => p.kind != PluginKind::CoreBuiltIn,
                PluginFilterMode::NativeAndPty => {
                    matches!(p.kind, PluginKind::NativeApp | PluginKind::PtyCommand)
                }
                PluginFilterMode::WebApps => {
                    matches!(
                        p.kind,
                        PluginKind::ExternalWebApp | PluginKind::CockpitHtmlJs
                    )
                }
                PluginFilterMode::AllPackages => true,
            };
            let text_ok = needle.is_empty()
                || p.id.to_ascii_lowercase().contains(&needle)
                || p.label.to_ascii_lowercase().contains(&needle)
                || p.description.to_ascii_lowercase().contains(&needle);
            mode_ok && text_ok
        })
        .cloned()
        .collect();

    let avail = ui.available_size();
    let wide = avail.x >= 760.0;
    let narrow_pkg_h = (avail.y * 0.32).clamp(130.0, 220.0);

    wide_or_vscroll(ui, wide, "plugins_narrow_outer", |ui| {
        let render_pkg_list = |ui: &mut Ui,
                               session: &mut HostSessionState,
                               cmds: &mut Vec<UiCommand>| {
            card_frame(palette).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_max_width(ui.available_width());
                ui.strong(format!("Packages ({})", filtered.len()));
                ui.add_space(4.0);
                let pkg_list_h = if wide {
                    (ui.available_height() - 4.0).max(140.0)
                } else {
                    narrow_pkg_h
                };
                ScrollArea::vertical()
                    .id_salt("plugins_pkg_scroll")
                    .max_height(pkg_list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for p in &filtered {
                            let is_sel = session.selected_plugin.as_deref() == Some(p.id.as_str());
                            let tone = match p.kind {
                                PluginKind::NativeApp => StatusTone::Accent,
                                PluginKind::PtyCommand => StatusTone::Success,
                                PluginKind::ExternalWebApp => StatusTone::Info,
                                PluginKind::CockpitHtmlJs => StatusTone::Warning,
                                PluginKind::CoreBuiltIn => StatusTone::Neutral,
                            };
                            let bg = if is_sel {
                                palette.accent_tint
                            } else {
                                palette.well_bg
                            };
                            let resp = Frame::new()
                                .fill(bg)
                                .stroke(Stroke::new(
                                    1.0,
                                    if is_sel {
                                        palette.accent
                                    } else {
                                        palette.border
                                    },
                                ))
                                .corner_radius(6.0)
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .selectable_label(
                                                is_sel,
                                                RichText::new(&p.label).strong(),
                                            )
                                            .clicked()
                                        {
                                            select_plugin(session, p, cmds);
                                        }
                                        badge_chip(ui, palette, p.kind.badge(), tone);
                                    });
                                    if !p.description.is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&p.description)
                                                    .small()
                                                    .color(palette.text_secondary),
                                            )
                                            .wrap(),
                                        );
                                    }
                                })
                                .response;
                            if resp.clicked() {
                                select_plugin(session, p, cmds);
                            }
                            ui.add_space(5.0);
                        }
                    });
            });
        };

        let mut render_workspace = |ui: &mut Ui,
                                    session: &mut HostSessionState,
                                    cmds: &mut Vec<UiCommand>| {
            let Some(sel_id) = session.selected_plugin.clone() else {
                card_frame(palette).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label("Select a plugin package from the list.");
                });
                return;
            };
            let Some(plugin) = session.plugins.iter().find(|p| p.id == sel_id).cloned() else {
                return;
            };

            // Header bar for active plugin
            cockpit_card(
                ui,
                palette,
                &format!("{} ({})", plugin.label, plugin.id),
                |ui| {
                    badge_chip(ui, palette, plugin.kind.badge(), StatusTone::Accent);
                    if !plugin.version.is_empty() {
                        badge_chip(
                            ui,
                            palette,
                            &format!("v{}", plugin.version),
                            StatusTone::Neutral,
                        );
                    }
                },
                |ui| {
                    if !plugin.description.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&plugin.description).color(palette.text_secondary),
                            )
                            .wrap(),
                        );
                        ui.add_space(6.0);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if let Some(ext_url) = &plugin.external_url {
                            #[cfg(feature = "webview")]
                            if primary_button(ui, palette, "Open WebView").clicked()
                                && let Err(e) =
                                    crate::webview::spawn_plugin_webview(&plugin.id, ext_url)
                            {
                                session.status_banner = Some((e, true));
                            }
                            if ui.button("Open App Window").clicked()
                                && let Err(e) = open_url_in_browser(ext_url, true)
                            {
                                session.status_banner = Some((e, true));
                            }
                            if ui.button("Open in Browser").clicked()
                                && let Err(e) = open_url_in_browser(ext_url, false)
                            {
                                session.status_banner = Some((e, true));
                            }
                            if ui.button("Copy URL").clicked() {
                                ui.ctx().copy_text(ext_url.clone());
                            }
                            ui.monospace(
                                RichText::new(ext_url)
                                    .size(palette.pt(11.5))
                                    .color(palette.text_muted),
                            );
                        } else if let Some(base) = &session.plugin_proxy_url {
                            let target_url = format!(
                                "{base}/cockpit/@localhost/{}/{}",
                                plugin.id, plugin.entry_path
                            );
                            #[cfg(feature = "webview")]
                            if primary_button(ui, palette, "Open WebView").clicked()
                                && let Err(e) =
                                    crate::webview::spawn_plugin_webview(&plugin.id, &target_url)
                            {
                                session.status_banner = Some((e, true));
                            }
                            if ui.button("Open App Window").clicked()
                                && let Err(e) = open_url_in_browser(&target_url, true)
                            {
                                session.status_banner = Some((e, true));
                            }
                            if ui.button("Open in Browser").clicked()
                                && let Err(e) = open_url_in_browser(&target_url, false)
                            {
                                session.status_banner = Some((e, true));
                            }
                            if ui.button("Copy Proxy URL").clicked() {
                                ui.ctx().copy_text(target_url.clone());
                            }
                        } else {
                            if ui.button("Start Loopback Proxy").clicked() {
                                cmds.push(UiCommand::StartPluginProxy {
                                    session_id: session.id,
                                    package: plugin.id.clone(),
                                });
                            }
                            ui.small(
                                RichText::new("Start loopback proxy to launch full HTML/JS plugin UI in browser or WebView.")
                                    .color(palette.text_secondary),
                            );
                        }
                    });
                },
            );

            ui.add_space(10.0);

            // Render native experience for supported plugins!
            match plugin.id.as_str() {
                "processes" => {
                    if session.ebbtop.state.procs.is_some() {
                        let actions = crate::views::ebbtop_processes::render_ebbtop_processes(
                            ui,
                            palette,
                            &mut session.ebbtop_processes_ui,
                            &session.ebbtop.state,
                        );
                        for action in actions {
                            match action {
                                crate::views::ebbtop_processes::EbbtopProcessAction::Kill {
                                    pid,
                                    start_ms,
                                    signal,
                                } => {
                                    session.pending_confirm = Some(ConfirmAction::EbbtopKill {
                                        session_id: session.id,
                                        pid,
                                        start_ms,
                                        sig: signal.as_str().to_owned(),
                                    });
                                }
                                crate::views::ebbtop_processes::EbbtopProcessAction::OpenUnit(
                                    unit,
                                ) => {
                                    let unit_path = session
                                        .units
                                        .iter()
                                        .find(|u| u.name == unit)
                                        .map(|u| u.unit_path.clone())
                                        .unwrap_or_default();
                                    session.selected_unit = Some(unit.clone());
                                    nav.jump_tab = Some(ViewTab::Systemd);
                                    cmds.push(UiCommand::SelectSystemdUnit {
                                        session_id: session.id,
                                        unit_name: unit,
                                        unit_path,
                                    });
                                }
                                crate::views::ebbtop_processes::EbbtopProcessAction::JumpLogs(
                                    pid,
                                ) => {
                                    session.journal_search = pid.to_string();
                                    nav.jump_tab = Some(ViewTab::Logs);
                                }
                            }
                        }
                        // Mirror UI selection into the panel model so the
                        // shared detail-pid atomic follows the selected row.
                        if let Some(cfg) = session.ebbtop_config.clone() {
                            let want = session.ebbtop_processes_ui.selected_pid;
                            if want != session.ebbtop.selected_pid {
                                session.ebbtop.select(want, &cfg);
                            }
                        }
                    } else {
                        render_processes_plugin(ui, palette, session, wide, cmds)
                    }
                }
                "cockpit-tailscale" | "cockpit-tailscaled" => {
                    render_tailscale_plugin(ui, palette, session, wide, cmds);
                }
                "zfs" => {
                    crate::views::zfs::render_zfs_plugin(ui, palette, &session.zfs_plugin);
                }
                "explorer" => render_explorer_plugin(ui, palette, session, &mut nav, cmds),
                _ if plugin.kind == PluginKind::PtyCommand => {
                    render_pty_plugin(ui, palette, session, &plugin, terminal_focused, wide, cmds);
                }
                _ => {
                    render_generic_plugin_card(ui, palette, session, &plugin, cmds);
                }
            }
        };

        responsive_split(
            ui,
            SplitConfig::new("plugins_split")
                .breakpoint(760.0)
                .default_fraction(0.28)
                .min_widths(200.0, 280.0),
            |ui, pane| {
                if pane == 0 {
                    render_pkg_list(ui, session, cmds);
                } else {
                    render_workspace(ui, session, cmds);
                }
            },
        );
    });

    nav
}

fn select_plugin(
    session: &mut HostSessionState,
    plugin: &DiscoveredPlugin,
    cmds: &mut Vec<UiCommand>,
) {
    session.selected_plugin = Some(plugin.id.clone());
    match plugin.id.as_str() {
        "processes" => {
            cmds.push(UiCommand::RefreshProcesses {
                session_id: session.id,
            });
        }
        "cockpit-tailscale" | "cockpit-tailscaled" => {
            session.tailscale_plugin.loading = true;
            cmds.push(UiCommand::RefreshTailscalePlugin {
                session_id: session.id,
            });
        }
        "zfs" => {
            cmds.push(UiCommand::RefreshZfs {
                session_id: session.id,
            });
        }
        _ if plugin.kind == PluginKind::PtyCommand => {
            if let Some(argv) = &plugin.pty_spawn {
                let (cols, rows) = session.plugin_pty.size();
                cmds.push(UiCommand::OpenPluginPty {
                    session_id: session.id,
                    package: plugin.id.clone(),
                    spawn: argv.clone(),
                    environ: plugin.pty_environ.clone(),
                    cols,
                    rows,
                });
            }
        }
        _ => {}
    }
}

fn render_pty_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    plugin: &DiscoveredPlugin,
    focused: &mut bool,
    wide: bool,
    cmds: &mut Vec<UiCommand>,
) {
    let same_pkg = session.plugin_pty_pkg.as_deref() == Some(plugin.id.as_str());
    let (cols, rows) = session.plugin_pty.size();
    let argv = plugin
        .pty_spawn
        .clone()
        .unwrap_or_else(|| vec![plugin.id.clone()]);

    let mut restart_or_launch = false;
    let mut stop_pty = false;

    cockpit_card(
        ui,
        palette,
        &format!("Native PTY: {}", argv.join(" ")),
        |ui| {
            if session.plugin_pty_open && same_pkg {
                status_pill(ui, palette, "Running", StatusTone::Success);
                if ui.small_button("Restart").clicked() {
                    restart_or_launch = true;
                }
                if ui.small_button("Stop").clicked() {
                    stop_pty = true;
                }
            } else if primary_button(ui, palette, &format!("Launch {}", plugin.label)).clicked() {
                restart_or_launch = true;
            }
        },
        |ui| {
            if !same_pkg && !session.plugin_pty_open {
                ui.label(
                    RichText::new("Click Launch above to run this interactive terminal application directly inside Cockpit 360.")
                        .color(palette.text_secondary),
                );
                return;
            }
            let pty_h = if wide {
                (ui.available_height() - 4.0).max(180.0)
            } else {
                (ui.ctx().viewport_rect().height() * 0.52).clamp(220.0, 440.0)
            };
            let (input, resized) = ui
                .allocate_ui(egui::vec2(ui.available_width(), pty_h), |ui| {
                    session.plugin_pty.ui_with_palette(
                        ui,
                        focused,
                        session.terminal_font_size,
                        palette,
                    )
                })
                .inner;
            if let Some((c, r)) = resized
                && session.plugin_pty_open
            {
                cmds.push(UiCommand::PluginPtyResize {
                    session_id: session.id,
                    cols: c,
                    rows: r,
                });
            }
            if !input.is_empty() && session.plugin_pty_open {
                cmds.push(UiCommand::PluginPtyInput {
                    session_id: session.id,
                    data: input,
                });
            }
        },
    );

    if restart_or_launch {
        cmds.push(UiCommand::OpenPluginPty {
            session_id: session.id,
            package: plugin.id.clone(),
            spawn: argv,
            environ: plugin.pty_environ.clone(),
            cols,
            rows,
        });
    } else if stop_pty {
        cmds.push(UiCommand::ClosePluginPty {
            session_id: session.id,
        });
    }
}

fn render_processes_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    wide: bool,
    cmds: &mut Vec<UiCommand>,
) {
    if session.processes.is_empty() && session.processes_error.is_none() {
        cmds.push(UiCommand::RefreshProcesses {
            session_id: session.id,
        });
    }

    cockpit_card(
        ui,
        palette,
        "Processes (htop-lite)",
        |ui| {
            if !session.processes_updated.is_empty() {
                ui.small(
                    RichText::new(format!("Updated {}", session.processes_updated))
                        .color(palette.text_secondary),
                );
            }
            if ui.button("Refresh").clicked() {
                cmds.push(UiCommand::RefreshProcesses {
                    session_id: session.id,
                });
            }
            let pause_lbl = if session.processes_paused {
                "Resume"
            } else {
                "Pause"
            };
            if ui.button(pause_lbl).clicked() {
                session.processes_paused = !session.processes_paused;
            }
        },
        |ui| {
            if let Some(err) = &session.processes_error {
                ui.colored_label(palette.danger, err);
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut session.processes_filter)
                        .desired_width(210.0)
                        .hint_text("Filter by command or user"),
                )
                .accessible_name("Filter processes");
                ui.small(format!("{} total", session.processes.len()));
                if let Some(pid) = session.selected_pid
                    && let Some(row) = session.processes.iter().find(|r| r.pid == pid)
                {
                    ui.separator();
                    ui.monospace(format!("Selected PID {pid}"));
                    if ui.small_button("SIGTERM").clicked() {
                        session.pending_confirm = Some(ConfirmAction::KillProcess {
                            pid,
                            cmd: row.cmd.clone(),
                            sig: "TERM".into(),
                        });
                    }
                    if danger_button(ui, palette, "SIGKILL").clicked() {
                        session.pending_confirm = Some(ConfirmAction::KillProcess {
                            pid,
                            cmd: row.cmd.clone(),
                            sig: "KILL".into(),
                        });
                    }
                }
            });
            ui.add_space(6.0);

            let needle = session.processes_filter.to_ascii_lowercase();
            let mut rows: Vec<&ProcessRow> = session
                .processes
                .iter()
                .filter(|r| {
                    needle.is_empty()
                        || r.cmd.to_ascii_lowercase().contains(&needle)
                        || r.user.to_ascii_lowercase().contains(&needle)
                })
                .collect();

            rows.sort_by(|a, b| {
                let ord = match session.processes_sort {
                    ProcessSortKey::Pid => a.pid.cmp(&b.pid),
                    ProcessSortKey::User => a.user.cmp(&b.user),
                    ProcessSortKey::Cpu => a.cpu.total_cmp(&b.cpu),
                    ProcessSortKey::Mem => a.mem.total_cmp(&b.mem),
                    ProcessSortKey::Rss => a.rss_kb.cmp(&b.rss_kb),
                    ProcessSortKey::Etime => a.etime.cmp(&b.etime),
                    ProcessSortKey::Cmd => a.cmd.cmp(&b.cmd),
                };
                if session.processes_sort_asc {
                    ord
                } else {
                    ord.reverse()
                }
            });

            let avail_h = if wide {
                (ui.available_height() - 8.0).max(140.0)
            } else {
                340.0
            };
            ScrollArea::vertical()
                .id_salt("procs_scroll")
                .max_height(avail_h)
                .show(ui, |ui| {
                    hscroll_table(ui, "procs_grid_hscroll", |ui| {
                        Grid::new("procs_grid")
                            .striped(true)
                            .num_columns(7)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                for (key, title) in [
                                    (ProcessSortKey::Pid, "PID"),
                                    (ProcessSortKey::User, "User"),
                                    (ProcessSortKey::Cpu, "CPU%"),
                                    (ProcessSortKey::Mem, "MEM%"),
                                    (ProcessSortKey::Rss, "RSS"),
                                    (ProcessSortKey::Etime, "Elapsed"),
                                    (ProcessSortKey::Cmd, "Command"),
                                ] {
                                    let arrow = if session.processes_sort == key {
                                        if session.processes_sort_asc {
                                            " ^"
                                        } else {
                                            " v"
                                        }
                                    } else {
                                        ""
                                    };
                                    if ui
                                        .selectable_label(
                                            false,
                                            RichText::new(format!("{title}{arrow}")).strong(),
                                        )
                                        .clicked()
                                    {
                                        if session.processes_sort == key {
                                            session.processes_sort_asc =
                                                !session.processes_sort_asc;
                                        } else {
                                            session.processes_sort = key;
                                            session.processes_sort_asc = matches!(
                                                key,
                                                ProcessSortKey::User | ProcessSortKey::Cmd
                                            );
                                        }
                                    }
                                }
                                ui.end_row();

                                for r in rows.iter().take(200) {
                                    let sel = session.selected_pid == Some(r.pid);
                                    if ui.selectable_label(sel, r.pid.to_string()).clicked() {
                                        session.selected_pid = Some(r.pid);
                                    }
                                    ui.label(&r.user);
                                    let cpu_col = if r.cpu >= 50.0 {
                                        palette.warning
                                    } else {
                                        palette.text_primary
                                    };
                                    ui.monospace(
                                        RichText::new(format!("{:.1}", r.cpu)).color(cpu_col),
                                    );
                                    ui.monospace(format!("{:.1}", r.mem));
                                    ui.monospace(format_bytes(r.rss_kb * 1024));
                                    ui.monospace(&r.etime);
                                    ui.monospace(&r.cmd);
                                    ui.end_row();
                                }
                            });
                    });
                });
        },
    );
}

fn render_tailscale_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    wide: bool,
    cmds: &mut Vec<UiCommand>,
) {
    let ts = &session.tailscale_plugin;
    if ts.self_hostname.is_empty() && ts.error.is_none() && !ts.loading {
        session.tailscale_plugin.loading = true;
        cmds.push(UiCommand::RefreshTailscalePlugin {
            session_id: session.id,
        });
    }

    let ts = &session.tailscale_plugin;
    cockpit_card(
        ui,
        palette,
        "Tailscale Mesh & Daemon",
        |ui| {
            if ts.loading {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                cmds.push(UiCommand::RefreshTailscalePlugin {
                    session_id: session.id,
                });
            }
            if ui.small_button("Restart tailscaled").clicked() {
                cmds.push(UiCommand::TailscaleServiceAction {
                    session_id: session.id,
                    action: UnitAction::Restart,
                });
            }
        },
        |ui| {
            if let Some(err) = &ts.error {
                ui.colored_label(palette.danger, err);
            }
            Grid::new("ts_self_grid")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    kv_row(ui, palette, "Node Name", &ts.self_hostname, false);
                    kv_row(ui, palette, "Tailnet", &ts.tailnet_name, false);
                    kv_row(ui, palette, "DNS Name", &ts.self_dns, true);
                    kv_row(ui, palette, "Tailscale IPs", &ts.self_ips.join(", "), true);
                    kv_row(ui, palette, "Backend State", &ts.backend_state, false);
                    kv_row(ui, palette, "Version", &ts.version, true);
                    kv_row(ui, palette, "tailscaled.service", &ts.daemon_state, false);
                });

            ui.add_space(10.0);
            ui.strong(format!("Tailnet Peers ({})", ts.peers.len()));
            ui.add_space(4.0);
            let ts_scroll_h = if wide {
                (ui.available_height() - 8.0).max(140.0)
            } else {
                320.0
            };
            ScrollArea::vertical()
                .id_salt("ts_plugin_peers")
                .max_height(ts_scroll_h)
                .show(ui, |ui| {
                    hscroll_table(ui, "ts_peers_grid_hscroll", |ui| {
                        Grid::new("ts_peers_grid")
                            .striped(true)
                            .num_columns(7)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                ui.strong("Status");
                                ui.strong("Hostname");
                                ui.strong("IP");
                                ui.strong("OS");
                                ui.strong("Relay");
                                ui.strong("RX");
                                ui.strong("TX");
                                ui.end_row();
                                for peer in &ts.peers {
                                    status_pill(
                                        ui,
                                        palette,
                                        if peer.online { "Online" } else { "Offline" },
                                        if peer.online {
                                            StatusTone::Success
                                        } else {
                                            StatusTone::Neutral
                                        },
                                    );
                                    ui.horizontal(|ui| {
                                        ui.strong(&peer.hostname);
                                        if peer.exit_node {
                                            badge_chip(ui, palette, "EXIT", StatusTone::Warning);
                                        } else if peer.exit_node_option {
                                            badge_chip(ui, palette, "Exit opt", StatusTone::Info);
                                        }
                                    });
                                    ui.monospace(
                                        peer.ips.first().map(String::as_str).unwrap_or("-"),
                                    );
                                    ui.label(&peer.os);
                                    ui.monospace(if peer.relay.is_empty() {
                                        "direct"
                                    } else {
                                        &peer.relay
                                    });
                                    ui.monospace(format_bytes(peer.rx_bytes));
                                    ui.monospace(format_bytes(peer.tx_bytes));
                                    ui.end_row();
                                }
                            });
                    });
                });
        },
    );
}

fn render_explorer_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &HostSessionState,
    nav: &mut PluginsNavAction,
    cmds: &mut Vec<UiCommand>,
) {
    cockpit_card(
        ui,
        palette,
        "Explorer File Manager",
        |_| {},
        |ui| {
            ui.label("Cockpit 360 includes a native Split-Pane File Browser & Editor (`Files` tab) powered by fslist1/fsread1/fswatch1/fsreplace1.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary_button(ui, palette, "Open Native Files Browser ->").clicked() {
                    nav.jump_tab = Some(ViewTab::Files);
                }
                if session.plugin_proxy_url.is_none()
                    && ui.button("Start Proxy for Full Web Explorer").clicked()
                {
                    cmds.push(UiCommand::StartPluginProxy {
                        session_id: session.id,
                        package: "explorer".into(),
                    });
                }
            });
        },
    );
}

fn render_generic_plugin_card(
    ui: &mut Ui,
    palette: &CockpitPalette,
    _session: &HostSessionState,
    plugin: &DiscoveredPlugin,
    _cmds: &mut Vec<UiCommand>,
) {
    cockpit_card(
        ui,
        palette,
        "Package Metadata & Integration",
        |_| {},
        |ui| {
            Grid::new("generic_pkg_grid")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    kv_row(ui, palette, "Package ID", &plugin.id, true);
                    kv_row(ui, palette, "Entry Document", &plugin.entry_path, true);
                    if let Some(csp) = &plugin.csp {
                        kv_row(ui, palette, "CSP", csp, true);
                    }
                });
        },
    );
}
