use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{HostSessionState, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, card_frame, cockpit_card, format_bytes, hscroll_table, page_header,
    primary_button, responsive_split, status_pill, wide_or_vscroll,
};

pub fn render_files(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    let files_hdr = ui
        .vertical(|ui| {
            page_header(
                ui,
                palette,
                "Remote Files (fsread1 / fswatch1 / fsreplace1)",
                "Browse remote directories over fslist1 and edit files atomically with live change watching",
                |ui| {
                    if session.file_dirty {
                        status_pill(ui, palette, "Unsaved changes", StatusTone::Warning);
                    }
                    if let Some(tag) = &session.file_tag {
                        badge_chip(ui, palette, &format!("tag {tag}"), StatusTone::Neutral);
                    }
                },
            );
        })
        .response;

    // Bookmarks & Directory bar
    card_frame(palette).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.small(RichText::new("Bookmarks:").color(palette.text_secondary));
            for bm in ["/", "/etc", "/etc/cockpit", "/var/log", "/home", "/usr/share/cockpit"] {
                if ui.small_button(bm).clicked() {
                    session.dir_path = bm.to_owned();
                    session.dir_loading = true;
                    cmds.push(UiCommand::ListDir {
                        session_id: session.id,
                        path: session.dir_path.clone(),
                    });
                }
            }
            ui.separator();
            if ui.small_button("Up ..").clicked() {
                let parent = parent_dir(&session.dir_path);
                session.dir_path = parent.clone();
                session.dir_loading = true;
                cmds.push(UiCommand::ListDir {
                    session_id: session.id,
                    path: parent,
                });
            }
            ui.add(
                egui::TextEdit::singleline(&mut session.dir_path)
                    .desired_width(240.0)
                    .hint_text("/path/to/directory"),
            );
            if ui.button("Open Dir").clicked() {
                session.dir_loading = true;
                cmds.push(UiCommand::ListDir {
                    session_id: session.id,
                    path: session.dir_path.clone(),
                });
            }
            ui.checkbox(&mut session.show_hidden_files, "Hidden");
            if session.dir_loading {
                ui.spinner();
            }
        });
    });

    ui.add_space(8.0);
    let avail = ui.available_size();
    let wide = avail.x >= 720.0;
    let narrow_dir_h = (avail.y * 0.36).clamp(150.0, 260.0);
    let narrow_ed_h = (avail.y * 0.48).clamp(220.0, 360.0);

    wide_or_vscroll(ui, wide, "files_narrow_outer", |ui| {
        responsive_split(
            ui,
            SplitConfig::new("files_split")
                .breakpoint(720.0)
                .default_fraction(0.44)
                .min_widths(240.0, 270.0),
            |ui, pane| {
            if pane == 0 {
                // Left Pane: Directory Browser
                let needle = session.dir_filter.to_ascii_lowercase();
                cockpit_card(
                    ui,
                    palette,
                    &format!("Directory: {}", session.dir_path),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut session.dir_filter)
                                .desired_width(130.0)
                                .hint_text("Filter"),
                        );
                    },
                    |ui| {
                        let dir_h = if wide {
                            (ui.available_height() - 4.0).max(140.0)
                        } else {
                            narrow_dir_h
                        };
                        ScrollArea::vertical()
                            .id_salt("files_dir_scroll")
                            .max_height(dir_h)
                            .show(ui, |ui| {
                                hscroll_table(ui, "files_dir_hscroll", |ui| {
                                    Grid::new("files_dir_grid")
                                        .striped(true)
                                        .num_columns(4)
                                        .spacing([10.0, 5.0])
                                        .show(ui, |ui| {
                                            ui.strong("Name");
                                            ui.strong("Type");
                                            ui.strong("Size");
                                            ui.strong("Mode");
                                            ui.end_row();
                                            for entry in &session.dir_entries {
                                                if !session.show_hidden_files
                                                    && entry.name.starts_with('.')
                                                {
                                                    continue;
                                                }
                                                if !needle.is_empty()
                                                    && !entry
                                                        .name
                                                        .to_ascii_lowercase()
                                                        .contains(&needle)
                                                {
                                                    continue;
                                                }
                                                let is_dir = entry.kind == "directory";
                                                let name_rt = if is_dir {
                                                    RichText::new(format!("{}/", entry.name))
                                                        .strong()
                                                        .color(palette.accent)
                                                } else {
                                                    RichText::new(&entry.name)
                                                };
                                                if ui.selectable_label(false, name_rt).clicked() {
                                                    let joined = join_posix_path(
                                                        &session.dir_path,
                                                        &entry.name,
                                                    );
                                                    if is_dir {
                                                        session.dir_path = joined.clone();
                                                        session.dir_loading = true;
                                                        cmds.push(UiCommand::ListDir {
                                                            session_id: session.id,
                                                            path: joined,
                                                        });
                                                    } else {
                                                        session.file_path_input = joined.clone();
                                                        cmds.push(UiCommand::ReadFile {
                                                            session_id: session.id,
                                                            path: joined,
                                                        });
                                                    }
                                                }
                                                badge_chip(
                                                    ui,
                                                    palette,
                                                    if is_dir { "DIR" } else { &entry.kind },
                                                    if is_dir {
                                                        StatusTone::Accent
                                                    } else {
                                                        StatusTone::Neutral
                                                    },
                                                );
                                                ui.monospace(
                                                    entry
                                                        .size_bytes
                                                        .map(format_bytes)
                                                        .unwrap_or_else(|| "-".into()),
                                                );
                                                ui.monospace(
                                                    RichText::new(&entry.mode)
                                                        .size(11.5)
                                                        .color(palette.text_muted),
                                                );
                                                ui.end_row();
                                            }
                                        });
                                });
                            });
                    },
                );
            } else {
                // Right Pane: File Viewer / Atomic Editor
                cockpit_card(
                    ui,
                    palette,
                    "File Editor",
                    |ui| {
                        if !session.file_watch_status.is_empty() {
                            ui.small(
                                RichText::new(&session.file_watch_status).color(palette.accent),
                            );
                        }
                    },
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let path_lbl = ui.label("Path:");
                            let path_w = (ui.available_width() - 24.0).clamp(120.0, 220.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut session.file_path_input)
                                    .desired_width(path_w),
                            )
                            .labelled_by(path_lbl.id);
                            if ui.button("Read").clicked() {
                                cmds.push(UiCommand::ReadFile {
                                    session_id: session.id,
                                    path: session.file_path_input.clone(),
                                });
                            }
                            if ui.button("Watch").clicked() {
                                cmds.push(UiCommand::WatchFile {
                                    session_id: session.id,
                                    path: session.file_path_input.clone(),
                                });
                            }
                            ui.add_enabled_ui(session.file_dirty, |ui| {
                                if primary_button(ui, palette, "Save (fsreplace1)").clicked() {
                                    cmds.push(UiCommand::SaveFile {
                                        session_id: session.id,
                                        path: session.file_path_input.clone(),
                                        content: session.file_content.clone(),
                                        expected_tag: session.file_tag.clone(),
                                    });
                                }
                            });
                        });

                        ui.add_space(6.0);
                        let ed_h = if wide {
                            (ui.available_height() - 4.0).max(140.0)
                        } else {
                            narrow_ed_h
                        };
                        let desired_rows = ((ed_h - 12.0) / 16.0).floor().clamp(8.0, 48.0) as usize;
                        ScrollArea::vertical()
                            .id_salt("files_editor_scroll")
                            .max_height(ed_h)
                            .show(ui, |ui| {
                                let resp = ui
                                    .add(
                                        egui::TextEdit::multiline(&mut session.file_content)
                                            .code_editor()
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(desired_rows),
                                    )
                                    .labelled_by(files_hdr.id);
                                if resp.changed() {
                                    session.file_dirty = true;
                                }
                            });
                    },
                );
            }
        });
    });
}

fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) => "/".to_owned(),
        Some((parent, _)) => parent.to_owned(),
        None => "/".to_owned(),
    }
}

fn join_posix_path(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", dir.trim_end_matches('/'))
    }
}
