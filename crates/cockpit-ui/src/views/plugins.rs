use egui::{Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::model::{
    ConfirmAction, DiscoveredPlugin, ExternalPluginStatus, HostSessionState, PluginFilterMode,
    PluginKind, ProcessRow, ProcessSortKey, UiCommand, UnitAction, ViewTab,
};
use crate::plugins::open_url_in_browser;
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    badge_chip, card_frame, cockpit_card, danger_button, format_bytes, hscroll_table, kv_row,
    page_header, primary_button, status_pill, wide_or_vscroll,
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
        );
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
                    matches!(p.kind, PluginKind::ExternalWebApp | PluginKind::CockpitHtmlJs)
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
    let left_w = 270.0f32.min((avail.x * 0.34).max(200.0));
    let pkg_list_h = if wide {
        (avail.y - 64.0).max(140.0)
    } else {
        (avail.y * 0.32).clamp(130.0, 220.0)
    };

    wide_or_vscroll(ui, wide, "plugins_narrow_outer", |ui| {
        let render_pkg_list = |ui: &mut Ui, session: &mut HostSessionState, cmds: &mut Vec<UiCommand>| {
            card_frame(palette).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.strong(format!("Packages ({})", filtered.len()));
                ui.add_space(4.0);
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
                                            .selectable_label(is_sel, RichText::new(&p.label).strong())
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

        let mut render_workspace =
            |ui: &mut Ui, session: &mut HostSessionState, cmds: &mut Vec<UiCommand>| {
            let Some(sel_id) = session.selected_plugin.clone() else {
                card_frame(palette).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label("Select a plugin package from the list.");
                });
                return;
            };
            let Some(plugin) = session
                .plugins
                .iter()
                .find(|p| p.id == sel_id)
                .cloned()
            else {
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
                            if primary_button(ui, palette, "Open App Window").clicked()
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
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );
                        } else if let Some(base) = &session.plugin_proxy_url {
                            let target_url = format!(
                                "{base}/cockpit/@localhost/{}/{}",
                                plugin.id, plugin.entry_path
                            );
                            if primary_button(ui, palette, "Open App Window").clicked()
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
                            #[cfg(feature = "webview")]
                            if ui.button("Open WebView").clicked() {
                                let _ = crate::webview::spawn_plugin_webview(
                                    &plugin.id,
                                    &target_url,
                                );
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
                "processes" => render_processes_plugin(ui, palette, session, cmds),
                "ragchat" => render_ragchat_plugin(ui, palette, session, cmds),
                "cockpit-tailscale" | "cockpit-tailscaled" => {
                    render_tailscale_plugin(ui, palette, session, cmds);
                }
                "hangar" => render_hangar_plugin(ui, palette, session, cmds),
                "explorer" => render_explorer_plugin(ui, palette, session, &mut nav, cmds),
                _ if plugin.kind == PluginKind::PtyCommand => {
                    render_pty_plugin(ui, palette, session, &plugin, terminal_focused, cmds);
                }
                "monitor" | "caddydash" | "dockermap" | "homelab" | "topology"
                | "ebbwater-api" | "fleet" => {
                    render_external_status_plugin(ui, palette, session, &plugin, cmds);
                }
                _ => {
                    render_generic_plugin_card(ui, palette, session, &plugin, cmds);
                }
            }
        };

        if wide {
            let right_w = (avail.x - left_w - 14.0).max(260.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    render_pkg_list(ui, session, cmds);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    render_workspace(ui, session, cmds);
                });
            });
        } else {
            render_pkg_list(ui, session, cmds);
            ui.add_space(10.0);
            render_workspace(ui, session, cmds);
        }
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
        "ragchat" => {
            cmds.push(UiCommand::RagHealth {
                session_id: session.id,
            });
        }
        "cockpit-tailscale" | "cockpit-tailscaled" => {
            session.tailscale_plugin.loading = true;
            cmds.push(UiCommand::RefreshTailscalePlugin {
                session_id: session.id,
            });
        }
        "hangar" => {
            session.hangar_plugin.loading = true;
            cmds.push(UiCommand::RefreshHangarPlugin {
                session_id: session.id,
            });
        }
        "monitor" | "caddydash" | "dockermap" | "homelab" | "topology" | "ebbwater-api"
        | "fleet" => {
            session
                .external_plugin_status
                .insert(plugin.id.clone(), ExternalPluginStatus::Loading);
            cmds.push(UiCommand::RefreshExternalPluginStatus {
                session_id: session.id,
                package: plugin.id.clone(),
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
            let (input, resized) =
                session
                    .plugin_pty
                    .ui_with_font_size(ui, focused, session.terminal_font_size);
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
                );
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

            let avail_h = (ui.available_height() - 12.0).max(140.0);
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
                                    .selectable_label(false, RichText::new(format!("{title}{arrow}")).strong())
                                    .clicked()
                                {
                                    if session.processes_sort == key {
                                        session.processes_sort_asc = !session.processes_sort_asc;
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
                                ui.monospace(RichText::new(format!("{:.1}", r.cpu)).color(cpu_col));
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

fn render_ragchat_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    if session.rag_health.is_none() && session.rag_status_msg.contains("Click") {
        session.rag_status_msg = "Checking RAG health on 127.0.0.1:8931...".into();
        cmds.push(UiCommand::RagHealth {
            session_id: session.id,
        });
    }

    let mut check_health = false;
    let mut clear_messages = false;

    cockpit_card(
        ui,
        palette,
        "RAG Chat (k-server Memory Well)",
        |ui| {
            if let Some(h) = &session.rag_health {
                status_pill(
                    ui,
                    palette,
                    &format!("{} chunks · v{} · {}", h.chunks, h.chunk_version, h.chat_model),
                    StatusTone::Success,
                );
            } else {
                status_pill(ui, palette, &session.rag_status_msg, StatusTone::Info);
            }
            if ui.small_button("Check Health").clicked() {
                check_health = true;
            }
            if !session.rag_messages.is_empty() && ui.small_button("Clear").clicked() {
                clear_messages = true;
            }
        },
        |ui| {
            let log_h = (ui.available_height() - 120.0).max(180.0);
            ScrollArea::vertical()
                .id_salt("rag_chat_scroll")
                .max_height(log_h)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if session.rag_messages.is_empty() {
                        ui.label(
                            RichText::new("Ask a question against the k-server RAG corpus (`http://127.0.0.1:8931/chat` over Cockpit bridge).")
                                .color(palette.text_secondary),
                        );
                    }
                    for turn in &session.rag_messages {
                        ui.strong(format!("You: {}", turn.question));
                        ui.add_space(4.0);
                        Frame::new()
                            .fill(palette.well_bg)
                            .stroke(Stroke::new(
                                1.0,
                                if turn.is_error {
                                    palette.danger
                                } else {
                                    palette.border
                                },
                            ))
                            .corner_radius(6.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(&turn.answer);
                            });
                        if !turn.sources.is_empty() {
                            ui.small(
                                RichText::new(format!("Sources: {}", turn.sources.join(", ")))
                                    .color(palette.text_secondary),
                            );
                        }
                        ui.add_space(10.0);
                    }
                });

            ui.add_space(6.0);
            let resp = ui.add(
                egui::TextEdit::multiline(&mut session.rag_input)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .hint_text("Ask the memory well... (Ctrl+Enter to send)"),
            );
            let ctrl_enter = resp.has_focus()
                && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let can_send = !session.rag_busy && !session.rag_input.trim().is_empty();
                ui.add_enabled_ui(can_send, |ui| {
                    if primary_button(
                        ui,
                        palette,
                        if session.rag_busy { "Thinking..." } else { "Ask" },
                    )
                    .clicked()
                        || (can_send && ctrl_enter)
                    {
                        let q = session.rag_input.trim().to_owned();
                        session.rag_input.clear();
                        session.rag_busy = true;
                        cmds.push(UiCommand::RagAsk {
                            session_id: session.id,
                            question: q,
                        });
                    }
                });
                if session.rag_busy {
                    ui.spinner();
                }
            });
        },
    );

    if check_health {
        cmds.push(UiCommand::RagHealth {
            session_id: session.id,
        });
    }
    if clear_messages {
        session.rag_messages.clear();
    }
}

fn render_tailscale_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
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
            ScrollArea::vertical()
                .id_salt("ts_plugin_peers")
                .max_height((ui.available_height() - 12.0).max(140.0))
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
                                ui.monospace(peer.ips.first().map(String::as_str).unwrap_or("-"));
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

fn render_hangar_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    let h = &session.hangar_plugin;
    cockpit_card(
        ui,
        palette,
        "Hangar Backups & Timers",
        |ui| {
            if h.loading {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                cmds.push(UiCommand::RefreshHangarPlugin {
                    session_id: session.id,
                });
            }
        },
        |ui| {
            if h.admin_required {
                ui.colored_label(
                    palette.warning,
                    "Hangar configuration lives in /etc/hangar (root-owned). Click 'Limited Access (Elevate)' in the masthead to view repositories & jobs, or open the full Hangar web UI via Loopback Proxy.",
                );
                ui.add_space(6.0);
            }
            Grid::new("hangar_summary_grid")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    kv_row(
                        ui,
                        palette,
                        "Installed Version",
                        if h.version.is_empty() { "-" } else { &h.version },
                        true,
                    );
                    kv_row(
                        ui,
                        palette,
                        "Repositories",
                        &if h.repo_files.is_empty() {
                            "0 (or requires admin)".to_owned()
                        } else {
                            h.repo_files.join(", ")
                        },
                        true,
                    );
                    kv_row(
                        ui,
                        palette,
                        "Backup Jobs",
                        &if h.job_files.is_empty() {
                            "0 (or requires admin)".to_owned()
                        } else {
                            h.job_files.join(", ")
                        },
                        true,
                    );
                });

            if !h.timers.is_empty() {
                ui.add_space(8.0);
                ui.strong("Hangar Systemd Timers");
                for (unit, activates, raw) in &h.timers {
                    ui.monospace(format!("{unit} -> {activates}  ({raw})"));
                }
            }
            if !h.logbook_tail.is_empty() {
                ui.add_space(8.0);
                ui.strong("Recent Backup Logbook");
                ScrollArea::vertical()
                    .id_salt("hangar_logs_scroll")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut h.logbook_tail.as_str())
                                .code_editor()
                                .desired_width(f32::INFINITY),
                        );
                    });
            }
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

fn render_external_status_plugin(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    plugin: &DiscoveredPlugin,
    cmds: &mut Vec<UiCommand>,
) {
    if !session.external_plugin_status.contains_key(&plugin.id) {
        session
            .external_plugin_status
            .insert(plugin.id.clone(), ExternalPluginStatus::Loading);
        cmds.push(UiCommand::RefreshExternalPluginStatus {
            session_id: session.id,
            package: plugin.id.clone(),
        });
    }

    let status = session
        .external_plugin_status
        .get(&plugin.id)
        .cloned()
        .unwrap_or(ExternalPluginStatus::Loading);

    cockpit_card(
        ui,
        palette,
        &format!("{} — Live Host Telemetry", plugin.label),
        |ui| {
            if matches!(status, ExternalPluginStatus::Loading) {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                session
                    .external_plugin_status
                    .insert(plugin.id.clone(), ExternalPluginStatus::Loading);
                cmds.push(UiCommand::RefreshExternalPluginStatus {
                    session_id: session.id,
                    package: plugin.id.clone(),
                });
            }
        },
        |ui| {
            ScrollArea::vertical()
                .id_salt("ext_plugin_scroll")
                .max_height((ui.available_height() - 12.0).max(140.0))
                .show(ui, |ui| match &status {
                    ExternalPluginStatus::Loading => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Querying plugin service API via Cockpit bridge...");
                        });
                    }
                    ExternalPluginStatus::Error(err) => {
                        ui.colored_label(palette.danger, err);
                    }
                    ExternalPluginStatus::Monitor {
                        fail2ban,
                        reboot_required,
                        reboot_packages,
                        disk_pct,
                        disk_free_gb,
                        alerts_note,
                    } => {
                        ui.horizontal_wrapped(|ui| {
                            status_pill(
                                ui,
                                palette,
                                if *reboot_required {
                                    "Reboot Required"
                                } else {
                                    "No Reboot Pending"
                                },
                                if *reboot_required {
                                    StatusTone::Warning
                                } else {
                                    StatusTone::Success
                                },
                            );
                            badge_chip(
                                ui,
                                palette,
                                &format!("Disk /: {disk_pct:.0}% used ({disk_free_gb:.1} GB free)"),
                                StatusTone::Info,
                            );
                        });
                        if !reboot_packages.is_empty() {
                            ui.small(format!("Packages: {}", reboot_packages.join(", ")));
                        }
                        if !alerts_note.is_empty() {
                            ui.small(
                                RichText::new(alerts_note).color(palette.text_secondary),
                            );
                        }
                        ui.add_space(8.0);
                        ui.strong("Fail2ban Jails");
                        if fail2ban.is_empty() {
                            ui.label("No fail2ban bans logged.");
                        } else {
                            Grid::new("monitor_f2b")
                                .striped(true)
                                .num_columns(3)
                                .spacing([14.0, 5.0])
                                .show(ui, |ui| {
                                    ui.strong("Jail");
                                    ui.strong("Total Bans");
                                    ui.strong("Currently Banned");
                                    ui.end_row();
                                    for (j, b, cur) in fail2ban {
                                        ui.strong(j);
                                        ui.monospace(b.to_string());
                                        ui.monospace(if cur.is_empty() { "none" } else { cur });
                                        ui.end_row();
                                    }
                                });
                        }
                    }
                    ExternalPluginStatus::Caddy { instances } => {
                        for inst in instances {
                            ui.horizontal(|ui| {
                                ui.strong(&inst.name);
                                status_pill(
                                    ui,
                                    palette,
                                    &inst.status,
                                    if inst.status == "active" {
                                        StatusTone::Success
                                    } else {
                                        StatusTone::Danger
                                    },
                                );
                                ui.monospace(
                                    RichText::new(&inst.caddyfile)
                                        .size(11.5)
                                        .color(palette.text_muted),
                                );
                            });
                            Grid::new(("caddy_sites", &inst.name))
                                .striped(true)
                                .num_columns(3)
                                .spacing([14.0, 5.0])
                                .show(ui, |ui| {
                                    ui.strong("Domain");
                                    ui.strong("Upstream");
                                    ui.strong("TLS Cert Expiry");
                                    ui.end_row();
                                    for s in &inst.sites {
                                        ui.strong(&s.domain);
                                        ui.monospace(&s.upstream);
                                        let tone = if s.cert_days > 30 {
                                            StatusTone::Success
                                        } else if s.cert_days >= 0 {
                                            StatusTone::Warning
                                        } else {
                                            StatusTone::Neutral
                                        };
                                        let cert_lbl = if s.cert_days >= 0 {
                                            format!("{} ({}d)", s.cert_expiry, s.cert_days)
                                        } else {
                                            s.cert_expiry.clone()
                                        };
                                        badge_chip(ui, palette, &cert_lbl, tone);
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(10.0);
                        }
                    }
                    ExternalPluginStatus::DockerMap { hosts } => {
                        for h in hosts {
                            ui.horizontal(|ui| {
                                ui.strong(&h.name);
                                badge_chip(ui, palette, &h.ip, StatusTone::Neutral);
                                badge_chip(ui, palette, &h.htype, StatusTone::Info);
                            });
                            if let Some(err) = &h.error {
                                ui.colored_label(palette.danger, err);
                            } else {
                                Grid::new(("docker_host", &h.name))
                                    .striped(true)
                                    .num_columns(4)
                                    .spacing([12.0, 5.0])
                                    .show(ui, |ui| {
                                        ui.strong("Container");
                                        ui.strong("State");
                                        ui.strong("Image");
                                        ui.strong("Ports");
                                        ui.end_row();
                                        for c in &h.containers {
                                            ui.strong(&c.name);
                                            status_pill(
                                                ui,
                                                palette,
                                                &c.status,
                                                if c.up {
                                                    StatusTone::Success
                                                } else {
                                                    StatusTone::Danger
                                                },
                                            );
                                            ui.monospace(&c.image);
                                            ui.monospace(&c.ports);
                                            ui.end_row();
                                        }
                                    });
                            }
                            ui.add_space(10.0);
                        }
                    }
                    ExternalPluginStatus::HomelabCatalog { hosts } => {
                        for h in hosts {
                            ui.horizontal(|ui| {
                                ui.strong(&h.name);
                                badge_chip(ui, palette, &h.ip, StatusTone::Accent);
                            });
                            Grid::new(("homelab_host", &h.name))
                                .striped(true)
                                .num_columns(4)
                                .spacing([12.0, 5.0])
                                .show(ui, |ui| {
                                    ui.strong("Service");
                                    ui.strong("Status");
                                    ui.strong("Port");
                                    ui.strong("Description");
                                    ui.end_row();
                                    for s in &h.services {
                                        ui.strong(&s.name);
                                        status_pill(
                                            ui,
                                            palette,
                                            if s.up { "UP" } else { "DOWN" },
                                            if s.up {
                                                StatusTone::Success
                                            } else {
                                                StatusTone::Danger
                                            },
                                        );
                                        ui.monospace(format!(":{}", s.port));
                                        ui.small(&s.desc);
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(10.0);
                        }
                    }
                    ExternalPluginStatus::Topology {
                        read_at,
                        endpoints,
                        interfaces,
                    } => {
                        ui.small(
                            RichText::new(format!("Read at {read_at}"))
                                .color(palette.text_secondary),
                        );
                        ui.add_space(4.0);
                        ui.strong("MCP Endpoints");
                        Grid::new("topo_ep_grid")
                            .striped(true)
                            .num_columns(5)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                ui.strong("Name");
                                ui.strong("Health");
                                ui.strong("Latency");
                                ui.strong("Tools");
                                ui.strong("URL");
                                ui.end_row();
                                for e in endpoints {
                                    ui.strong(&e.name);
                                    status_pill(
                                        ui,
                                        palette,
                                        if e.healthy { "Healthy" } else { "Down" },
                                        if e.healthy {
                                            StatusTone::Success
                                        } else {
                                            StatusTone::Danger
                                        },
                                    );
                                    ui.monospace(format!("{} ms", e.latency_ms));
                                    ui.monospace(e.tool_count.to_string());
                                    ui.monospace(&e.url);
                                    ui.end_row();
                                }
                            });
                        ui.add_space(8.0);
                        ui.strong("Service Interfaces");
                        Grid::new("topo_iface_grid")
                            .striped(true)
                            .num_columns(5)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                ui.strong("Name");
                                ui.strong("Role");
                                ui.strong("Health");
                                ui.strong("Latency");
                                ui.strong("Detail");
                                ui.end_row();
                                for i in interfaces {
                                    ui.strong(&i.name);
                                    ui.label(&i.role);
                                    status_pill(
                                        ui,
                                        palette,
                                        if i.healthy { "OK" } else { "ERR" },
                                        if i.healthy {
                                            StatusTone::Success
                                        } else {
                                            StatusTone::Danger
                                        },
                                    );
                                    ui.monospace(format!("{} ms", i.latency_ms));
                                    ui.small(&i.detail);
                                    ui.end_row();
                                }
                            });
                    }
                    ExternalPluginStatus::EbbwaterApi {
                        health_json,
                        triage_quiet,
                        triage_checked_at,
                        prefilter_hits,
                        raw_summary,
                    } => {
                        ui.horizontal(|ui| {
                            let (txt, tone) = match triage_quiet {
                                Some(true) => ("Triage: Quiet", StatusTone::Success),
                                Some(false) => ("Triage: Hits Present", StatusTone::Warning),
                                None => ("Triage: Unknown", StatusTone::Neutral),
                            };
                            status_pill(ui, palette, txt, tone);
                            if !triage_checked_at.is_empty() {
                                ui.small(format!("Checked: {triage_checked_at}"));
                            }
                        });
                        if !prefilter_hits.is_empty() {
                            ui.add_space(6.0);
                            ui.strong("Prefilter Hits");
                            for (c, d) in prefilter_hits {
                                ui.monospace(format!("- {c}: {d}"));
                            }
                        }
                        ui.add_space(6.0);
                        ui.strong("API Health");
                        ui.monospace(health_json);
                        ui.add_space(6.0);
                        ui.strong("Latest Triage State");
                        ui.add(
                            egui::TextEdit::multiline(&mut raw_summary.as_str())
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .desired_rows(10),
                        );
                    }
                    ExternalPluginStatus::Fleet { raw_summary } => {
                        ui.strong("Fleet HELM State");
                        ui.add(
                            egui::TextEdit::multiline(&mut raw_summary.as_str())
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .desired_rows(16),
                        );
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
