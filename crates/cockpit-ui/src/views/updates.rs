use egui::{Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::model::{ConfirmAction, HostSessionState, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    badge_chip, cockpit_card, hscroll_table, page_header, primary_button, status_pill,
};

pub fn render_updates(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    let total = session.updates.updates.len();
    let sec = session
        .updates
        .updates
        .iter()
        .filter(|u| u.is_security)
        .count();

    page_header(
        ui,
        palette,
        "Software Updates",
        "Inspect pending apt/dnf package updates, security patches, and reboot status",
        |ui| {
            if session.updates.loading || session.updates.checking || session.updates.installing {
                ui.spinner();
            }
            if ui.button("Check for Updates").clicked() {
                session.updates.checking = true;
                cmds.push(UiCommand::RefreshUpdates {
                    session_id: session.id,
                    refresh_metadata: true,
                });
            }
            if total > 0
                && !session.updates.installing
                && primary_button(ui, palette, "Install All Updates").clicked()
            {
                session.updates.installing = true;
                session.updates.install_log.clear();
                cmds.push(UiCommand::InstallUpdates {
                    session_id: session.id,
                });
            }
        },
    );

    if session.overview.reboot_required {
        let (_, bg) = palette.tone_colors(StatusTone::Warning);
        Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, palette.warning))
            .corner_radius(6.0)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                egui::Sides::new()
                    .shrink_left()
                    .wrap_mode(egui::TextWrapMode::Wrap)
                    .show(
                        ui,
                        |ui| {
                            let pkgs = if session.overview.reboot_packages.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", session.overview.reboot_packages.join(", "))
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "System reboot required to apply updates{pkgs}"
                                    ))
                                    .strong()
                                    .color(palette.warning),
                                )
                                .wrap(),
                            );
                        },
                        |ui| {
                            if ui.small_button("Reboot Now").clicked() {
                                session.pending_confirm = Some(ConfirmAction::Reboot);
                            }
                        },
                    );
            });
        ui.add_space(8.0);
    }

    if let Some(err) = &session.updates.error {
        ui.colored_label(palette.danger, err);
    }

    ui.horizontal_wrapped(|ui| {
        if total == 0 {
            status_pill(ui, palette, "System is up to date", StatusTone::Success);
        } else {
            status_pill(
                ui,
                palette,
                &format!("{total} available updates"),
                StatusTone::Info,
            );
            if sec > 0 {
                status_pill(ui, palette, &format!("{sec} security"), StatusTone::Danger);
            }
        }
        if !session.updates.backend.is_empty() {
            badge_chip(
                ui,
                palette,
                &format!("Backend: {}", session.updates.backend),
                StatusTone::Neutral,
            );
        }
    });
    ui.add_space(8.0);

    ScrollArea::vertical()
        .id_salt("updates_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !session.updates.install_log.is_empty() {
                cockpit_card(
                    ui,
                    palette,
                    "Update Installation Output",
                    |_| {},
                    |ui| {
                        ScrollArea::vertical()
                            .id_salt("updates_log_scroll")
                            .max_height(200.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(
                                        &mut session.updates.install_log.as_str(),
                                    )
                                    .code_editor()
                                    .desired_width(f32::INFINITY),
                                )
                                .accessible_name("Package update install log");
                            });
                    },
                );
                ui.add_space(10.0);
            }

            cockpit_card(
                ui,
                palette,
                "Available Packages",
                |_| {},
                |ui| {
                    if total == 0 {
                        ui.label(
                            RichText::new("No pending package updates found.")
                                .color(palette.text_secondary),
                        );
                    } else {
                        hscroll_table(ui, "updates_grid_hscroll", |ui| {
                            Grid::new("updates_grid")
                                .striped(true)
                                .num_columns(5)
                                .spacing([14.0, 6.0])
                                .show(ui, |ui| {
                                    ui.strong("Package");
                                    ui.strong("Current");
                                    ui.strong("Available");
                                    ui.strong("Severity");
                                    ui.strong("Origin");
                                    ui.end_row();
                                    for u in &session.updates.updates {
                                        ui.strong(&u.name);
                                        ui.monospace(if u.current_version.is_empty() {
                                            "-"
                                        } else {
                                            &u.current_version
                                        });
                                        ui.monospace(
                                            RichText::new(&u.available_version)
                                                .color(palette.accent),
                                        );
                                        if u.is_security {
                                            status_pill(
                                                ui,
                                                palette,
                                                "Security",
                                                StatusTone::Danger,
                                            );
                                        } else {
                                            badge_chip(ui, palette, "Update", StatusTone::Info);
                                        }
                                        ui.small(&u.origin);
                                        ui.end_row();
                                    }
                                });
                        });
                    }
                },
            );
        });
}
