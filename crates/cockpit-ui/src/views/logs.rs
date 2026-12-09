use egui::{Color32, Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::model::{HostSessionState, JournalTimeRange, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, card_frame, cockpit_card, kv_row, page_header, primary_button,
    priority_name, priority_short, responsive_split, status_pill, wide_or_vscroll,
};

pub struct LogsNavAction {
    pub jump_unit: Option<String>,
}

pub fn render_journal(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) -> LogsNavAction {
    let mut nav = LogsNavAction { jump_unit: None };

    page_header(
        ui,
        palette,
        "Live Journal Logs",
        "Inspect systemd journal entries by time window, priority, and unit with structured field inspection",
        |ui| {
            badge_chip(
                ui,
                palette,
                &format!("{} entries", session.journal_entries.len()),
                StatusTone::Neutral,
            );
            if session.journal_streaming {
                status_pill(ui, palette, "Streaming", StatusTone::Success);
            } else {
                status_pill(ui, palette, "Snapshot / Paused", StatusTone::Info);
            }
        },
    );

    // Filter Toolbar
    card_frame(palette).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let range_lbl = ui.label("Time:");
            let prev_range = session.journal_range;
            egui::ComboBox::from_id_salt("journal_range")
                .selected_text(session.journal_range.label())
                .show_ui(ui, |ui| {
                    for r in JournalTimeRange::ALL {
                        ui.selectable_value(&mut session.journal_range, r, r.label());
                    }
                })
                .response
                .labelled_by(range_lbl.id);
            if session.journal_range != prev_range {
                cmds.push(UiCommand::StartJournal {
                    session_id: session.id,
                    unit_filter: non_empty(&session.journal_unit_filter),
                    priority_max: Some(session.journal_priority_max),
                    range: session.journal_range,
                    lines: 400,
                });
            }

            let prio_lbl = ui.label("Priority:");
            egui::ComboBox::from_id_salt("journal_prio")
                .selected_text(priority_name(session.journal_priority_max))
                .show_ui(ui, |ui| {
                    for p in [3u8, 4, 5, 6, 7] {
                        ui.selectable_value(&mut session.journal_priority_max, p, priority_name(p));
                    }
                })
                .response
                .labelled_by(prio_lbl.id);

            let unit_lbl = ui.label("Unit:");
            ui.add(
                egui::TextEdit::singleline(&mut session.journal_unit_filter)
                    .hint_text("all units (e.g. caddy.service)")
                    .desired_width(160.0),
            )
            .labelled_by(unit_lbl.id);

            let filter_lbl = ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut session.journal_search)
                    .hint_text("Filter loaded entries")
                    .desired_width(150.0),
            )
            .labelled_by(filter_lbl.id);

            if session.journal_streaming {
                if ui.button("Pause").clicked() {
                    cmds.push(UiCommand::StopJournal {
                        session_id: session.id,
                    });
                }
                if ui.button("Reload").clicked() {
                    cmds.push(UiCommand::StartJournal {
                        session_id: session.id,
                        unit_filter: non_empty(&session.journal_unit_filter),
                        priority_max: Some(session.journal_priority_max),
                        range: session.journal_range,
                        lines: 400,
                    });
                }
            } else if primary_button(ui, palette, "Query / Tail").clicked() {
                cmds.push(UiCommand::StartJournal {
                    session_id: session.id,
                    unit_filter: non_empty(&session.journal_unit_filter),
                    priority_max: Some(session.journal_priority_max),
                    range: session.journal_range,
                    lines: 400,
                });
            }

            ui.checkbox(&mut session.journal_follow, "Follow");
            if ui.button("Clear").clicked() {
                session.journal_entries.clear();
                session.journal_clear_all_selection();
                session.journal_version = session.journal_version.wrapping_add(1);
            }
        });
    });

    ui.add_space(8.0);

    let visible_len = session
        .journal_filter_cache
        .update(
            &session.journal_entries,
            session.journal_version,
            &session.journal_search,
        )
        .len();
    // Drop selected rows hidden by the current filter so copy and
    // highlight only ever cover visible entries.
    session.journal_reconcile_selection();

    let has_selection = session
        .selected_journal_idx
        .is_some_and(|idx| idx < session.journal_entries.len());

    let avail = ui.available_size();
    let wide = avail.x >= 740.0;
    let narrow_list_h = if has_selection && !wide {
        (avail.y * 0.42).clamp(150.0, 280.0)
    } else {
        (avail.y - 34.0).max(130.0)
    };

    if has_selection {
        wide_or_vscroll(ui, wide, "journal_narrow_outer", |ui| {
            responsive_split(
                ui,
                SplitConfig::new("logs_split")
                    .breakpoint(740.0)
                    .default_fraction(0.54)
                    .min_widths(250.0, 250.0),
                |ui, pane| {
                    if pane == 0 {
                        render_journal_list(ui, palette, session, visible_len, wide, narrow_list_h);
                    } else {
                        render_journal_inspector(
                            ui, palette, session, cmds, &mut nav, wide, avail.y,
                        );
                    }
                },
            );
        });
    } else {
        render_journal_list(ui, palette, session, visible_len, true, narrow_list_h);
    }

    nav
}

fn render_journal_list(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    visible_len: usize,
    wide: bool,
    fallback_h: f32,
) {
    // Selection toolbar: count reflects visible (filtered) selection only.
    let selected_visible = session.journal_visible_selected_indices();
    let selected_count = selected_visible.len();
    let copy_text = if selected_count > 0 {
        session.journal_copy_text()
    } else {
        String::new()
    };
    ui.horizontal(|ui| {
        ui.label(format!(
            "{} selected{}",
            selected_count,
            if visible_len != session.journal_entries.len() {
                format!(" of {} visible", visible_len)
            } else {
                String::new()
            }
        ));
        if ui
            .add_enabled(selected_count > 0, egui::Button::new("Copy Selected"))
            .clicked()
        {
            ui.ctx().copy_text(copy_text.clone());
        }
        if ui
            .add_enabled(visible_len > 0, egui::Button::new("Select All Visible"))
            .clicked()
        {
            session.journal_select_all_visible();
        }
        if ui
            .add_enabled(selected_count > 0, egui::Button::new("Clear Selection"))
            .clicked()
        {
            session.journal_clear_selection();
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Drag or Shift-click to select rows, Ctrl+C to copy")
                .size(palette.pt(11.0))
                .color(palette.text_muted),
        );
    });
    ui.add_space(4.0);

    let frame_resp = card_frame(palette).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_max_width(ui.available_width());
        let max_h = if wide {
            (ui.available_height() - 4.0).max(130.0)
        } else {
            fallback_h
        };
        ScrollArea::both()
            .id_salt("journal_scroll")
            .auto_shrink([false, false])
            .max_height(max_h)
            .stick_to_bottom(session.journal_follow)
            .show_rows(ui, 24.0, visible_len, |ui, range| {
                for idx in range {
                    let real_idx = session.journal_filter_cache.indices[idx];
                    let entry = &session.journal_entries[real_idx];
                    let is_inspector_sel = session.selected_journal_idx == Some(real_idx);
                    let is_range_sel = session.journal_selected.contains(&real_idx);
                    let (prio_color, tone) = match entry.priority {
                        0..=3 => (palette.danger, StatusTone::Danger),
                        4 => (palette.warning, StatusTone::Warning),
                        5 | 6 => (palette.info, StatusTone::Info),
                        _ => (palette.text_muted, StatusTone::Neutral),
                    };
                    // Inspector row keeps the strong accent_tint + stroke;
                    // range-only rows get a lighter tint so the two states
                    // stay distinguishable.
                    let row_bg = if is_inspector_sel {
                        palette.accent_tint
                    } else if is_range_sel {
                        palette.accent_tint.gamma_multiply(0.45)
                    } else if idx % 2 == 1 {
                        palette.well_bg
                    } else {
                        Color32::TRANSPARENT
                    };

                    let resp = Frame::new()
                        .fill(row_bg)
                        .stroke(if is_inspector_sel {
                            Stroke::new(1.0, palette.accent)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(4.0)
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(3.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(bar_rect, 1.0, prio_color);
                                ui.monospace(
                                    RichText::new(&entry.timestamp_display)
                                        .size(palette.pt(11.5))
                                        .color(palette.text_muted),
                                );
                                badge_chip(ui, palette, priority_short(entry.priority), tone);
                                ui.monospace(
                                    RichText::new(&entry.unit)
                                        .size(palette.pt(12.0))
                                        .strong()
                                        .color(palette.accent),
                                );
                                ui.monospace(RichText::new(&entry.message).size(palette.pt(12.0)));
                            });
                        })
                        .response
                        .interact(egui::Sense::click_and_drag());

                    // Drag starts a new range anchored at this row; while
                    // the primary button is held over any rendered row the
                    // range extends from the anchor to that row. Rows are
                    // virtualized, so only rendered rows can be drag targets.
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        session.journal_select_single(real_idx, idx);
                    } else if session.journal_selection_anchor.is_some()
                        && ui.input(|i| i.pointer.primary_down())
                        && ui
                            .input(|i| i.pointer.hover_pos())
                            .is_some_and(|pos| resp.rect.contains(pos))
                    {
                        // Rect containment, not `resp.contains_pointer()`:
                        // the drag-source row keeps pointer capture during
                        // a drag, so other rows may not report hovered.
                        session.journal_select_range_to(idx);
                    }

                    if resp.clicked() {
                        let mods = ui.input(|i| i.modifiers);
                        if mods.shift {
                            if session.journal_selection_anchor.is_none() {
                                session.journal_select_single(real_idx, idx);
                            } else {
                                session.journal_select_range_to(idx);
                            }
                        } else if mods.command || mods.ctrl {
                            session.journal_toggle_single(real_idx, idx);
                        } else {
                            session.journal_select_single(real_idx, idx);
                        }
                    }
                }
            });
    });

    handle_journal_copy_shortcut(ui, session, frame_resp.response.rect);
}

/// Ctrl+C / Cmd+C over the journal list copies the visible selection.
/// Skipped while a text field has focus (search box, inspector JSON) so
/// those copies keep working, and skipped when the pointer is over the
/// inspector so a selectable-message copy is not overwritten.
fn handle_journal_copy_shortcut(ui: &mut Ui, session: &HostSessionState, list_rect: egui::Rect) {
    let focused_some = ui.ctx().memory(|mem| mem.focused().is_some());
    if focused_some {
        return;
    }
    let pointer_in_list = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|pos| list_rect.contains(pos));
    if !pointer_in_list {
        return;
    }
    let copy_event = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
    let key_copy =
        ui.input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::C));
    if copy_event || key_copy {
        let text = session.journal_copy_text();
        if !text.is_empty() {
            ui.ctx().copy_text(text);
        }
    }
}

fn render_journal_inspector(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
    nav: &mut LogsNavAction,
    wide: bool,
    avail_h: f32,
) {
    let Some(idx) = session.selected_journal_idx else {
        return;
    };
    let Some(entry) = session.journal_entries.get(idx).cloned() else {
        return;
    };
    // Computed before `cockpit_card` so the body closure does not capture
    // `session` (the header closure already borrows it mutably).
    let selected_count = session.journal_visible_selected_indices().len();
    let selected_copy_text = session.journal_copy_text();

    cockpit_card(
        ui,
        palette,
        "Journal Entry Details",
        |ui| {
            if ui.small_button("Close").clicked() {
                // Field-level writes only: the body closure also captures
                // `session`, so a whole-`session` method call here would
                // conflict with it.
                session.selected_journal_idx = None;
                session.journal_selected.clear();
                session.journal_selection_anchor = None;
            }
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Copy Message").clicked() {
                    ui.ctx().copy_text(entry.message.clone());
                }
                if selected_count > 1
                    && ui
                        .small_button(format!("Copy Selected ({})", selected_count))
                        .clicked()
                {
                    ui.ctx().copy_text(selected_copy_text.clone());
                }
                if ui.small_button("Copy Raw JSON").clicked() {
                    ui.ctx().copy_text(entry.raw_json.clone());
                }
                if !entry.unit.is_empty() {
                    if ui.small_button(format!("Filter: {}", entry.unit)).clicked() {
                        session.journal_unit_filter = entry.unit.clone();
                        cmds.push(UiCommand::StartJournal {
                            session_id: session.id,
                            unit_filter: Some(entry.unit.clone()),
                            priority_max: Some(session.journal_priority_max),
                            range: session.journal_range,
                            lines: 400,
                        });
                    }
                    if entry.unit.ends_with(".service")
                        && ui.small_button("Inspect Service ->").clicked()
                    {
                        nav.jump_unit = Some(entry.unit.clone());
                    }
                }
            });

            ui.add_space(8.0);
            Grid::new("journal_inspector_kv")
                .num_columns(2)
                .spacing([12.0, 5.0])
                .show(ui, |ui| {
                    kv_row(ui, palette, "Timestamp", &entry.timestamp_display, true);
                    kv_row(
                        ui,
                        palette,
                        "Priority",
                        priority_name(entry.priority),
                        false,
                    );
                    kv_row(ui, palette, "Unit", &entry.unit, true);
                    if !entry.syslog_identifier.is_empty() {
                        kv_row(ui, palette, "Identifier", &entry.syslog_identifier, true);
                    }
                    if !entry.pid.is_empty() {
                        kv_row(ui, palette, "PID", &entry.pid, true);
                    }
                    if !entry.boot_id.is_empty() {
                        kv_row(ui, palette, "Boot ID", &entry.boot_id, true);
                    }
                });

            ui.add_space(8.0);
            ui.strong("Message");
            Frame::new()
                .fill(palette.well_bg)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(6.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.add(
                        egui::Label::new(RichText::new(&entry.message).monospace())
                            .wrap()
                            .selectable(true),
                    );
                });

            ui.add_space(8.0);
            ui.strong("Structured Journald JSON");
            let json_h = if wide {
                (avail_h * 0.36).clamp(120.0, 260.0)
            } else {
                200.0
            };
            ScrollArea::vertical()
                .id_salt("journal_json_scroll")
                .max_height(json_h)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut entry.raw_json.as_str())
                            .code_editor()
                            .desired_width(f32::INFINITY),
                    )
                    .accessible_name("Journal entry raw JSON");
                });
        },
    );
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}
