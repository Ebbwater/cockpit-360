use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{ConfirmAction, HostSessionState, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, card_frame, cockpit_card, danger_button, format_bytes, hscroll_table,
    page_header, primary_button, responsive_split, status_pill, wide_or_vscroll,
};

pub fn render_files(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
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

    // Bookmarks & Directory bar
    card_frame(palette).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.small(RichText::new("Bookmarks:").color(palette.text_secondary));
            for bm in [
                "/",
                "/etc",
                "/etc/cockpit",
                "/var/log",
                "/home",
                "/usr/share/cockpit",
            ] {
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
            )
            .accessible_name("Directory path");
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
                            )
                            .accessible_name("Filter directory entries");
                        },
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut session.new_file_name)
                                        .desired_width(140.0)
                                        .hint_text("new_file_or_dir"),
                                )
                                .accessible_name("New file or folder name");
                                let name_ok = !session.new_file_name.trim().is_empty()
                                    && !session.new_file_name.contains('/');
                                ui.add_enabled_ui(name_ok, |ui| {
                                    if ui.small_button("+ File").clicked() {
                                        let name = session.new_file_name.trim().to_owned();
                                        let target = join_posix_path(&session.dir_path, &name);
                                        session.new_file_name.clear();
                                        session.file_path_input = target.clone();
                                        session.file_selected_path = target.clone();
                                        cmds.push(UiCommand::CreateFile {
                                            session_id: session.id,
                                            dir: session.dir_path.clone(),
                                            path: target,
                                        });
                                    }
                                    if ui.small_button("+ Folder").clicked() {
                                        let name = session.new_file_name.trim().to_owned();
                                        let target = join_posix_path(&session.dir_path, &name);
                                        session.new_file_name.clear();
                                        cmds.push(UiCommand::CreateDir {
                                            session_id: session.id,
                                            dir: session.dir_path.clone(),
                                            path: target,
                                        });
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            let dir_h = if wide {
                                (ui.available_height() - 102.0).max(120.0)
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
                                        .num_columns(5)
                                        .spacing([10.0, 5.0])
                                        .show(ui, |ui| {
                                            ui.strong("Name");
                                            ui.strong("Type");
                                            ui.strong("Size");
                                            ui.strong("Mode");
                                            ui.strong("Ops");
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
                                                let joined = join_posix_path(
                                                    &session.dir_path,
                                                    &entry.name,
                                                );
                                                let is_dir = entry.kind == "directory";
                                                let is_sel =
                                                    session.file_selected_path == joined;
                                                let name_rt = if is_dir {
                                                    RichText::new(format!("{}/", entry.name))
                                                        .strong()
                                                        .color(palette.accent)
                                                } else {
                                                    RichText::new(&entry.name)
                                                };
                                                if ui.selectable_label(is_sel, name_rt).clicked() {
                                                    session.file_selected_path = joined.clone();
                                                    session.file_rename_to = entry.name.clone();
                                                    if session.file_transfer_local_path.is_empty() {
                                                        session.file_transfer_local_path =
                                                            format!("~/Downloads/{}", entry.name);
                                                    }
                                                    if is_dir {
                                                        session.dir_path = joined.clone();
                                                        session.dir_loading = true;
                                                        cmds.push(UiCommand::ListDir {
                                                            session_id: session.id,
                                                            path: joined.clone(),
                                                        });
                                                    } else {
                                                        session.file_path_input = joined.clone();
                                                        cmds.push(UiCommand::ReadFile {
                                                            session_id: session.id,
                                                            path: joined.clone(),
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
                                                        .size(palette.pt(11.5))
                                                        .color(palette.text_muted),
                                                );
                                                if ui.small_button("Sel").clicked() {
                                                    session.file_selected_path = joined;
                                                    session.file_rename_to = entry.name.clone();
                                                    session.file_transfer_local_path =
                                                        format!("~/Downloads/{}", entry.name);
                                                }
                                                ui.end_row();
                                            }
                                        });
                                    });
                                });
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);
                            let target_path = if session.file_selected_path.is_empty() {
                                session.file_path_input.clone()
                            } else {
                                session.file_selected_path.clone()
                            };
                            ui.small(
                                RichText::new(format!("Target: {target_path}"))
                                    .color(palette.text_secondary),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut session.file_rename_to)
                                        .desired_width(130.0)
                                        .hint_text("new name or path"),
                                )
                                .accessible_name("Rename target");
                                if ui.small_button("Rename").clicked()
                                    && !target_path.is_empty()
                                    && !session.file_rename_to.trim().is_empty()
                                {
                                    let new_name = session.file_rename_to.trim();
                                    let dest = if new_name.starts_with('/') {
                                        new_name.to_owned()
                                    } else {
                                        join_posix_path(&session.dir_path, new_name)
                                    };
                                    cmds.push(UiCommand::RenamePath {
                                        session_id: session.id,
                                        dir: session.dir_path.clone(),
                                        old_path: target_path.clone(),
                                        new_path: dest,
                                    });
                                }
                                ui.add(
                                    egui::TextEdit::singleline(&mut session.file_chmod_input)
                                        .desired_width(58.0)
                                        .hint_text("0644"),
                                )
                                .accessible_name("Permissions mode");
                                if ui.small_button("Chmod").clicked()
                                    && !target_path.is_empty()
                                    && !session.file_chmod_input.trim().is_empty()
                                {
                                    cmds.push(UiCommand::ChmodPath {
                                        session_id: session.id,
                                        dir: session.dir_path.clone(),
                                        path: target_path.clone(),
                                        mode: session.file_chmod_input.clone(),
                                    });
                                }
                                if !target_path.is_empty()
                                    && target_path != "/"
                                    && danger_button(ui, palette, "Delete").clicked()
                                {
                                    session.pending_confirm = Some(ConfirmAction::DeletePath {
                                        dir: session.dir_path.clone(),
                                        path: target_path.clone(),
                                    });
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut session.file_transfer_local_path,
                                    )
                                    .desired_width(175.0)
                                    .hint_text("~/Downloads/file.txt"),
                                )
                                .accessible_name("Local file transfer path");
                                let local_ready =
                                    !session.file_transfer_local_path.trim().is_empty();
                                ui.add_enabled_ui(local_ready, |ui| {
                                    if ui.small_button("Upload").clicked() {
                                        let local = session.file_transfer_local_path.trim();
                                        let fname = std::path::Path::new(local)
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("uploaded.bin");
                                        let remote_dest = join_posix_path(&session.dir_path, fname);
                                        cmds.push(UiCommand::UploadFile {
                                            session_id: session.id,
                                            dir: session.dir_path.clone(),
                                            local_path: local.to_owned(),
                                            remote_path: remote_dest,
                                        });
                                    }
                                    if ui.small_button("Download").clicked()
                                        && !target_path.is_empty()
                                    {
                                        cmds.push(UiCommand::DownloadFile {
                                            session_id: session.id,
                                            remote_path: target_path.clone(),
                                            local_path: session
                                                .file_transfer_local_path
                                                .trim()
                                                .to_owned(),
                                        });
                                    }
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
                            let desired_rows =
                                ((ed_h - 12.0) / 16.0).floor().clamp(8.0, 48.0) as usize;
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
                                        .accessible_name("Remote file editor");
                                    if resp.changed() {
                                        session.file_dirty = true;
                                    }
                                });
                        },
                    );
                }
            },
        );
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
