use egui::{Color32, Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::model::{HostSessionState, UiCommand, UnitAction, UnitStateFilter, UnitTypeFilter};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, card_frame, cockpit_card, danger_button, format_bytes, kv_row,
    page_header, primary_button, responsive_split, status_pill, wide_or_vscroll,
};

pub struct SystemdNavAction {
    pub jump_logs_unit: Option<String>,
    pub open_file_path: Option<String>,
}

pub fn render_systemd(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) -> SystemdNavAction {
    let mut action = SystemdNavAction {
        jump_logs_unit: None,
        open_file_path: None,
    };

    let failed_count = session.failed_unit_count();

    page_header(
        ui,
        palette,
        "systemd Units",
        "Manage services, targets, sockets, timers, paths, relationships, and unit files",
        |ui| {
            if session.systemd_loading {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                session.systemd_loading = true;
                cmds.push(UiCommand::RefreshSystemd {
                    session_id: session.id,
                });
            }
            if failed_count > 0 && danger_button(ui, palette, "Reset All Failed").clicked() {
                cmds.push(UiCommand::ResetAllFailedUnits {
                    session_id: session.id,
                });
            }
        },
    );

    // Failed services banner matching Cockpit Services alert
    if failed_count > 0 {
        let (_, bg) = palette.tone_colors(StatusTone::Danger);
        Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, palette.danger))
            .corner_radius(6.0)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{failed_count} unit(s) have failed"))
                            .strong()
                            .color(palette.danger),
                    );
                    if ui.small_button("Show Failed Units").clicked() {
                        session.unit_type_filter = UnitTypeFilter::All;
                        session.unit_state_filter = UnitStateFilter::Failed;
                    }
                });
            });
        ui.add_space(8.0);
    }

    // Real Cockpit Services sub-tabs + state filter + search
    ui.horizontal_wrapped(|ui| {
        let svc_cnt = session
            .units
            .iter()
            .filter(|u| u.name.ends_with(".service"))
            .count();
        let tgt_cnt = session
            .units
            .iter()
            .filter(|u| u.name.ends_with(".target"))
            .count();
        let sock_cnt = session
            .units
            .iter()
            .filter(|u| u.name.ends_with(".socket"))
            .count();
        let tmr_cnt = session
            .units
            .iter()
            .filter(|u| u.name.ends_with(".timer"))
            .count();
        let path_cnt = session
            .units
            .iter()
            .filter(|u| u.name.ends_with(".path"))
            .count();

        ui.selectable_value(
            &mut session.unit_type_filter,
            UnitTypeFilter::Service,
            format!("Services ({svc_cnt})"),
        );
        ui.selectable_value(
            &mut session.unit_type_filter,
            UnitTypeFilter::Target,
            format!("Targets ({tgt_cnt})"),
        );
        ui.selectable_value(
            &mut session.unit_type_filter,
            UnitTypeFilter::Socket,
            format!("Sockets ({sock_cnt})"),
        );
        ui.selectable_value(
            &mut session.unit_type_filter,
            UnitTypeFilter::Timer,
            format!("Timers ({tmr_cnt})"),
        );
        ui.selectable_value(
            &mut session.unit_type_filter,
            UnitTypeFilter::Path,
            format!("Paths ({path_cnt})"),
        );
        ui.selectable_value(
            &mut session.unit_type_filter,
            UnitTypeFilter::All,
            format!("All ({})", session.units.len()),
        );
    });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let search_lbl = ui.label("Search:");
        ui.add(
            egui::TextEdit::singleline(&mut session.unit_search)
                .desired_width(210.0)
                .hint_text("Filter by unit name or description"),
        )
        .labelled_by(search_lbl.id);
        ui.separator();
        ui.label("State:");
        ui.selectable_value(&mut session.unit_state_filter, UnitStateFilter::All, "All");
        ui.selectable_value(
            &mut session.unit_state_filter,
            UnitStateFilter::Active,
            "Active",
        );
        ui.selectable_value(
            &mut session.unit_state_filter,
            UnitStateFilter::Failed,
            "Failed",
        );
        ui.selectable_value(
            &mut session.unit_state_filter,
            UnitStateFilter::Inactive,
            "Inactive",
        );
        ui.selectable_value(
            &mut session.unit_state_filter,
            UnitStateFilter::Enabled,
            "Enabled",
        );
        ui.selectable_value(
            &mut session.unit_state_filter,
            UnitStateFilter::Disabled,
            "Disabled",
        );
    });
    ui.add_space(8.0);

    let filtered_len = session
        .unit_filter_cache
        .update(
            &session.units,
            session.units_version,
            &session.unit_search,
            session.unit_state_filter,
            session.unit_type_filter,
        )
        .len();

    let avail = ui.available_size();
    let wide = avail.x >= 720.0;
    let narrow_list_h = (avail.y * 0.38).clamp(150.0, 280.0);
    let detail_h = if wide {
        (avail.y - 4.0).max(140.0)
    } else {
        (avail.y * 0.52).max(180.0)
    };
    let mut jump_to_related: Option<String> = None;

    wide_or_vscroll(ui, wide, "systemd_narrow_outer", |ui| {
        responsive_split(
            ui,
            SplitConfig::new("systemd_split")
                .breakpoint(720.0)
                .default_fraction(0.44)
                .min_widths(240.0, 280.0),
            |ui, pane| {
                if pane == 0 {
                    // Left: Virtualized units list inside card
                    card_frame(palette).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_max_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.strong(format!("Units ({filtered_len})"));
                        });
                        ui.add_space(4.0);
                        let list_h = if wide {
                            (ui.available_height() - 4.0).max(120.0)
                        } else {
                            narrow_list_h
                        };
                        ScrollArea::vertical()
                            .id_salt("systemd_units_table")
                            .max_height(list_h)
                            .auto_shrink([false, false])
                            .show_rows(ui, 38.0, filtered_len, |ui, row_range| {
                                for row_idx in row_range {
                                    let unit =
                                        &session.units[session.unit_filter_cache.indices[row_idx]];
                                    let is_sel = session.selected_unit.as_deref()
                                        == Some(unit.name.as_str());
                                    let tone = match unit.active_state.as_str() {
                                        "active" => StatusTone::Success,
                                        "failed" => StatusTone::Danger,
                                        "activating" | "deactivating" => StatusTone::Warning,
                                        _ => StatusTone::Neutral,
                                    };
                                    let row_bg = if is_sel {
                                        palette.accent_tint
                                    } else if row_idx % 2 == 1 {
                                        palette.well_bg
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let resp = Frame::new()
                                        .fill(row_bg)
                                        .stroke(if is_sel {
                                            Stroke::new(1.0, palette.accent)
                                        } else {
                                            Stroke::NONE
                                        })
                                        .corner_radius(5.0)
                                        .inner_margin(Margin::symmetric(8, 4))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.horizontal_wrapped(|ui| {
                                                if ui
                                                    .selectable_label(
                                                        is_sel,
                                                        RichText::new(&unit.name).strong(),
                                                    )
                                                    .clicked()
                                                {
                                                    session.selected_unit = Some(unit.name.clone());
                                                    cmds.push(UiCommand::SelectSystemdUnit {
                                                        session_id: session.id,
                                                        unit_name: unit.name.clone(),
                                                        unit_path: unit.unit_path.clone(),
                                                    });
                                                }
                                                status_pill(ui, palette, &unit.sub_state, tone);
                                                if !unit.unit_file_state.is_empty() {
                                                    badge_chip(
                                                        ui,
                                                        palette,
                                                        &unit.unit_file_state,
                                                        StatusTone::Neutral,
                                                    );
                                                }
                                            });
                                            if !unit.description.is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&unit.description)
                                                            .size(palette.pt(11.5))
                                                            .color(palette.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                        })
                                        .response;
                                    if resp.clicked() {
                                        session.selected_unit = Some(unit.name.clone());
                                        cmds.push(UiCommand::SelectSystemdUnit {
                                            session_id: session.id,
                                            unit_name: unit.name.clone(),
                                            unit_path: unit.unit_path.clone(),
                                        });
                                    }
                                }
                            });
                    });
                } else {
                    // Right: Detailed Service Inspector
                    let mut render_detail = |ui: &mut Ui| {
                        let Some(unit_name) = session.selected_unit.clone() else {
                            card_frame(palette).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(
                                RichText::new(
                                    "Select any systemd unit to inspect status, relationships, logs, and unit file.",
                                )
                                .color(palette.text_secondary),
                            );
                        });
                            return;
                        };

                        cockpit_card(
                            ui,
                            palette,
                            &unit_name,
                            |ui| {
                                if let Some(d) = &session.unit_detail
                                    && d.name == unit_name
                                {
                                    let tone = match d.active_state.as_str() {
                                        "active" => StatusTone::Success,
                                        "failed" => StatusTone::Danger,
                                        _ => StatusTone::Neutral,
                                    };
                                    status_pill(
                                        ui,
                                        palette,
                                        &format!("{} ({})", d.active_state, d.sub_state),
                                        tone,
                                    );
                                }
                            },
                            |ui| {
                                if let Some(d) = &session.unit_detail
                                    && d.name == unit_name
                                    && !d.description.is_empty()
                                {
                                    ui.label(
                                        RichText::new(&d.description)
                                            .size(palette.pt(12.5))
                                            .color(palette.text_secondary),
                                    );
                                    ui.add_space(6.0);
                                }

                                // Action Bar
                                ui.horizontal_wrapped(|ui| {
                                    if primary_button(ui, palette, "Start").clicked() {
                                        cmds.push(UiCommand::SystemdAction {
                                            session_id: session.id,
                                            unit_name: unit_name.clone(),
                                            action: UnitAction::Start,
                                        });
                                    }
                                    for (label, act) in [
                                        ("Stop", UnitAction::Stop),
                                        ("Restart", UnitAction::Restart),
                                        ("Reload", UnitAction::Reload),
                                        ("Enable", UnitAction::Enable),
                                        ("Disable", UnitAction::Disable),
                                        ("Mask", UnitAction::Mask),
                                        ("Unmask", UnitAction::Unmask),
                                        ("Reset Failed", UnitAction::ResetFailed),
                                    ] {
                                        if ui.button(label).clicked() {
                                            cmds.push(UiCommand::SystemdAction {
                                                session_id: session.id,
                                                unit_name: unit_name.clone(),
                                                action: act,
                                            });
                                        }
                                    }
                                    if ui.button("Full Logs ->").clicked() {
                                        action.jump_logs_unit = Some(unit_name.clone());
                                    }
                                });

                                if let Some(detail) = &session.unit_detail
                                    && detail.name == unit_name
                                {
                                    ui.add_space(10.0);
                                    Grid::new("unit_detail_grid")
                                        .num_columns(2)
                                        .spacing([14.0, 5.0])
                                        .show(ui, |ui| {
                                            kv_row(
                                                ui,
                                                palette,
                                                "Unit File State",
                                                &detail.unit_file_state,
                                                false,
                                            );
                                            kv_row(
                                                ui,
                                                palette,
                                                "Fragment Path",
                                                &detail.fragment_path,
                                                true,
                                            );
                                            if let Some(pid) = detail.main_pid
                                                && pid > 0
                                            {
                                                kv_row(
                                                    ui,
                                                    palette,
                                                    "Main PID",
                                                    &pid.to_string(),
                                                    true,
                                                );
                                            }
                                            if let Some(mem) = detail.memory_current
                                                && mem < u64::MAX
                                            {
                                                kv_row(
                                                    ui,
                                                    palette,
                                                    "Memory Current",
                                                    &format_bytes(mem),
                                                    true,
                                                );
                                            }
                                            if let Some(tasks) = detail.tasks_current
                                                && tasks < u64::MAX
                                            {
                                                kv_row(
                                                    ui,
                                                    palette,
                                                    "Tasks",
                                                    &tasks.to_string(),
                                                    true,
                                                );
                                            }
                                            if let Some(restarts) = detail.n_restarts {
                                                kv_row(
                                                    ui,
                                                    palette,
                                                    "Restarts",
                                                    &restarts.to_string(),
                                                    true,
                                                );
                                            }
                                            for addr in &detail.listen_addrs {
                                                kv_row(ui, palette, "Listen", addr, true);
                                            }
                                        });

                                    // Relationships section
                                    let rel_groups: [(&str, &[String]); 7] = [
                                        ("Requires", &detail.requires),
                                        ("Wants", &detail.wants),
                                        ("WantedBy", &detail.wanted_by),
                                        ("After", &detail.after),
                                        ("Before", &detail.before),
                                        ("Triggers", &detail.triggers),
                                        ("TriggeredBy", &detail.triggered_by),
                                    ];
                                    if rel_groups.iter().any(|(_, list)| !list.is_empty()) {
                                        ui.add_space(10.0);
                                        ui.strong("Relationships");
                                        ui.add_space(4.0);
                                        for (rel_name, list) in rel_groups {
                                            if list.is_empty() {
                                                continue;
                                            }
                                            ui.horizontal_wrapped(|ui| {
                                                ui.small(
                                                    RichText::new(format!("{rel_name}:"))
                                                        .color(palette.text_secondary),
                                                );
                                                for target in list.iter().take(12) {
                                                    if ui.small_button(target).clicked() {
                                                        jump_to_related = Some(target.clone());
                                                    }
                                                }
                                                if list.len() > 12 {
                                                    ui.small(format!("+{} more", list.len() - 12));
                                                }
                                            });
                                        }
                                    }

                                    // Inline recent logs
                                    if !detail.recent_logs.is_empty() {
                                        ui.add_space(10.0);
                                        ui.strong("Recent Service Logs");
                                        ui.add_space(4.0);
                                        Frame::new()
                                            .fill(palette.well_bg)
                                            .stroke(Stroke::new(1.0, palette.border))
                                            .corner_radius(6.0)
                                            .inner_margin(8.0)
                                            .show(ui, |ui| {
                                                for e in
                                                    detail.recent_logs.iter().rev().take(12).rev()
                                                {
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.monospace(
                                                            RichText::new(&e.timestamp_display)
                                                                .size(palette.pt(11.0))
                                                                .color(palette.text_muted),
                                                        );
                                                        ui.monospace(
                                                            RichText::new(&e.message)
                                                                .size(palette.pt(11.5)),
                                                        );
                                                    });
                                                }
                                            });
                                    }

                                    // Unit file contents
                                    if let Some(unit_txt) = &detail.unit_file_contents {
                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            ui.strong("Unit File");
                                            if !detail.fragment_path.is_empty()
                                                && ui.small_button("Edit in Files ->").clicked()
                                            {
                                                action.open_file_path =
                                                    Some(detail.fragment_path.clone());
                                            }
                                        });
                                        ui.add_space(4.0);
                                        let unit_scroll_h = if wide {
                                            (avail.y * 0.34).clamp(160.0, 380.0)
                                        } else {
                                            220.0
                                        };
                                        ScrollArea::vertical()
                                            .id_salt("unit_file_scroll")
                                            .max_height(unit_scroll_h)
                                            .show(ui, |ui| {
                                                ui.add(
                                                    egui::TextEdit::multiline(
                                                        &mut unit_txt.as_str(),
                                                    )
                                                    .code_editor()
                                                    .desired_width(f32::INFINITY),
                                                )
                                                .accessible_name("Systemd unit file contents");
                                            });
                                    }
                                } else {
                                    ui.add_space(12.0);
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            "Loading unit properties, relationships, and logs...",
                                        );
                                    });
                                }
                            },
                        );
                    };
                    if wide {
                        ScrollArea::vertical()
                            .id_salt("systemd_detail_scroll")
                            .max_height(detail_h)
                            .show(ui, render_detail);
                    } else {
                        render_detail(ui);
                    }
                }
            },
        );
    });

    if let Some(rel) = jump_to_related {
        session.selected_unit = Some(rel.clone());
        let unit_path = session
            .units
            .iter()
            .find(|u| u.name == rel)
            .map(|u| u.unit_path.clone())
            .unwrap_or_default();
        cmds.push(UiCommand::SelectSystemdUnit {
            session_id: session.id,
            unit_name: rel,
            unit_path,
        });
    }

    action
}
