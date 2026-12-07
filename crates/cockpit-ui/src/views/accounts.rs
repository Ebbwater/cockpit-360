use egui::{Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::model::{ConfirmAction, HostSessionState, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, cockpit_card, danger_button, kv_row, page_header, primary_button,
    responsive_split, status_pill, wide_or_vscroll,
};

pub fn render_accounts(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    page_header(
        ui,
        palette,
        "Accounts",
        "Manage local user accounts, administrator roles, password locks, and SSH authorized keys",
        |ui| {
            if session.accounts_loading {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                session.accounts_loading = true;
                cmds.push(UiCommand::RefreshAccounts {
                    session_id: session.id,
                });
            }
            if primary_button(ui, palette, "+ Create Account").clicked() {
                session.draft_new_username.clear();
                session.draft_new_fullname.clear();
                session.draft_new_password.clear();
                session.draft_new_admin = false;
                session.show_create_user_dialog = true;
            }
        },
    );

    if let Some(err) = &session.accounts_error {
        ui.colored_label(palette.danger, err);
    }

    let avail = ui.available_size();
    let wide = avail.x >= 720.0;
    let narrow_list_h = (avail.y * 0.38).clamp(140.0, 260.0);
    let detail_h = (avail.y - 4.0).max(130.0);

    wide_or_vscroll(ui, wide, "accounts_narrow_outer", |ui| {
        responsive_split(
            ui,
            SplitConfig::new("accounts_split")
                .breakpoint(720.0)
                .default_fraction(0.42)
                .min_widths(230.0, 270.0),
            |ui, pane| {
                if pane == 0 {
                    cockpit_card(
                        ui,
                        palette,
                        &format!("Users ({})", session.accounts.len()),
                        |_| {},
                        |ui| {
                            let list_h = if wide {
                                (ui.available_height() - 4.0).max(130.0)
                            } else {
                                narrow_list_h
                            };
                            ScrollArea::vertical()
                                .id_salt("accounts_list_scroll")
                                .max_height(list_h)
                                .show(ui, |ui| {
                                    for acc in &session.accounts {
                                        let is_sel = session.selected_account.as_deref()
                                            == Some(acc.username.as_str());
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
                                            .inner_margin(Margin::same(10))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal_wrapped(|ui| {
                                                    let label = if acc.full_name.is_empty() {
                                                        acc.username.clone()
                                                    } else {
                                                        format!(
                                                            "{} ({})",
                                                            acc.full_name, acc.username
                                                        )
                                                    };
                                                    if ui
                                                        .selectable_label(
                                                            is_sel,
                                                            RichText::new(label).strong(),
                                                        )
                                                        .clicked()
                                                    {
                                                        session.selected_account =
                                                            Some(acc.username.clone());
                                                    }
                                                    if acc.logged_in {
                                                        status_pill(
                                                            ui,
                                                            palette,
                                                            "Logged in",
                                                            StatusTone::Success,
                                                        );
                                                    }
                                                    if acc.locked {
                                                        status_pill(
                                                            ui,
                                                            palette,
                                                            "Locked",
                                                            StatusTone::Danger,
                                                        );
                                                    }
                                                    if acc.is_admin {
                                                        badge_chip(
                                                            ui,
                                                            palette,
                                                            "Admin",
                                                            StatusTone::Warning,
                                                        );
                                                    }
                                                });
                                                ui.small(
                                                    RichText::new(format!(
                                                        "UID {} · {} · {}",
                                                        acc.uid, acc.home, acc.shell
                                                    ))
                                                    .color(palette.text_secondary),
                                                );
                                            })
                                            .response;
                                        if resp.clicked() {
                                            session.selected_account = Some(acc.username.clone());
                                        }
                                        ui.add_space(6.0);
                                    }
                                });
                        },
                    );
                } else {
                    let mut render_detail = |ui: &mut Ui| {
                        let Some(sel_user) = session.selected_account.clone() else {
                            cockpit_card(
                                ui,
                                palette,
                                "Account Details",
                                |_| {},
                                |ui| {
                                    ui.label(
                                    RichText::new("Select an account to view roles, password lock, and SSH authorized keys.")
                                        .color(palette.text_secondary),
                                );
                                },
                            );
                            return;
                        };
                        let Some(acc) = session
                            .accounts
                            .iter()
                            .find(|a| a.username == sel_user)
                            .cloned()
                        else {
                            return;
                        };

                        cockpit_card(
                            ui,
                            palette,
                            &acc.username,
                            |ui| {
                                if acc.is_admin {
                                    badge_chip(
                                        ui,
                                        palette,
                                        "Server Administrator",
                                        StatusTone::Warning,
                                    );
                                } else {
                                    badge_chip(ui, palette, "Standard User", StatusTone::Neutral);
                                }
                            },
                            |ui| {
                                Grid::new("acc_detail_grid")
                                    .num_columns(2)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        kv_row(
                                            ui,
                                            palette,
                                            "Full Name",
                                            if acc.full_name.is_empty() {
                                                "-"
                                            } else {
                                                &acc.full_name
                                            },
                                            false,
                                        );
                                        kv_row(
                                            ui,
                                            palette,
                                            "UID / GID",
                                            &format!("{} / {}", acc.uid, acc.gid),
                                            true,
                                        );
                                        kv_row(ui, palette, "Home Directory", &acc.home, true);
                                        kv_row(ui, palette, "Login Shell", &acc.shell, true);
                                        let groups = if acc.groups.is_empty() {
                                            "-".to_owned()
                                        } else {
                                            acc.groups.join(", ")
                                        };
                                        kv_row(ui, palette, "Groups", &groups, false);
                                    });

                                ui.add_space(10.0);
                                ui.horizontal_wrapped(|ui| {
                                    if acc.uid != 0 {
                                        let role_label = if acc.is_admin {
                                            "Revoke Admin"
                                        } else {
                                            "Grant Admin"
                                        };
                                        if ui.button(role_label).clicked() {
                                            cmds.push(UiCommand::SetUserAdmin {
                                                session_id: session.id,
                                                username: acc.username.clone(),
                                                admin: !acc.is_admin,
                                            });
                                        }
                                        let lock_label = if acc.locked {
                                            "Unlock Account"
                                        } else {
                                            "Lock Account"
                                        };
                                        if ui.button(lock_label).clicked() {
                                            cmds.push(UiCommand::SetUserLocked {
                                                session_id: session.id,
                                                username: acc.username.clone(),
                                                locked: !acc.locked,
                                            });
                                        }
                                    }
                                    if ui.button("Set Password").clicked() {
                                        session.draft_passwd_target = acc.username.clone();
                                        session.draft_passwd_value.clear();
                                        session.show_passwd_dialog = true;
                                    }
                                    if acc.uid != 0
                                        && danger_button(ui, palette, "Delete Account").clicked()
                                    {
                                        session.pending_confirm = Some(ConfirmAction::DeleteUser {
                                            username: acc.username.clone(),
                                        });
                                    }
                                });

                                ui.add_space(12.0);
                                ui.strong(format!(
                                    "Authorized Public SSH Keys ({})",
                                    acc.ssh_keys.len()
                                ));
                                ui.add_space(4.0);
                                if acc.ssh_keys.is_empty() {
                                    ui.small(
                                RichText::new("No authorized keys found (or elevate to read protected home dirs).")
                                    .color(palette.text_secondary),
                            );
                                } else {
                                    for (kidx, key) in acc.ssh_keys.iter().enumerate() {
                                        Frame::new()
                                            .fill(palette.well_bg)
                                            .stroke(Stroke::new(1.0, palette.border))
                                            .corner_radius(5.0)
                                            .inner_margin(Margin::symmetric(8, 6))
                                            .show(ui, |ui| {
                                                let preview = if key.len() > 68 {
                                                    format!(
                                                        "{}...{}",
                                                        &key[..36],
                                                        &key[key.len().saturating_sub(24)..]
                                                    )
                                                } else {
                                                    key.clone()
                                                };
                                                egui::Sides::new().shrink_left().truncate().show(
                                                    ui,
                                                    |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(preview)
                                                                    .monospace()
                                                                    .size(palette.pt(11.5)),
                                                            )
                                                            .truncate(),
                                                        )
                                                        .on_hover_text(key);
                                                    },
                                                    |ui| {
                                                        if ui.small_button("Remove").clicked() {
                                                            cmds.push(
                                                                UiCommand::RemoveUserSshKey {
                                                                    session_id: session.id,
                                                                    username: acc.username.clone(),
                                                                    home: acc.home.clone(),
                                                                    key_index: kidx,
                                                                },
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        ui.add_space(4.0);
                                    }
                                }

                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut session.draft_ssh_key_input,
                                        )
                                        .desired_width(220.0)
                                        .hint_text("ssh-ed25519 AAAA... comment"),
                                    )
                                    .accessible_name("Public SSH key");
                                    if primary_button(ui, palette, "Add Key").clicked()
                                        && !session.draft_ssh_key_input.trim().is_empty()
                                    {
                                        let key = session.draft_ssh_key_input.trim().to_owned();
                                        session.draft_ssh_key_input.clear();
                                        cmds.push(UiCommand::AddUserSshKey {
                                            session_id: session.id,
                                            username: acc.username.clone(),
                                            home: acc.home.clone(),
                                            key,
                                        });
                                    }
                                });
                            },
                        );
                    };
                    if wide {
                        ScrollArea::vertical()
                            .id_salt("account_detail_scroll")
                            .max_height(detail_h)
                            .show(ui, render_detail);
                    } else {
                        render_detail(ui);
                    }
                }
            },
        );
    });

    render_account_modals(ui.ctx(), palette, session, cmds);
}

fn render_account_modals(
    ctx: &egui::Context,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) {
    let vp = ctx.viewport_rect();
    let max_modal_w = 460.0f32.min((vp.width() - 28.0).max(260.0));
    let max_modal_h = (vp.height() - 36.0).max(200.0);

    if session.show_create_user_dialog {
        let mut open = true;
        let mut create = false;
        egui::Window::new("Create New Account")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .max_size([max_modal_w, max_modal_h])
            .constrain_to(vp.shrink(8.0))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                Grid::new("create_user_grid")
                    .num_columns(2)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        let fn_lbl = ui.label("Full Name:");
                        ui.text_edit_singleline(&mut session.draft_new_fullname)
                            .labelled_by(fn_lbl.id);
                        ui.end_row();
                        let un_lbl = ui.label("Username:");
                        ui.text_edit_singleline(&mut session.draft_new_username)
                            .labelled_by(un_lbl.id);
                        ui.end_row();
                        let pw_lbl = ui.label("Password:");
                        ui.add(
                            egui::TextEdit::singleline(&mut session.draft_new_password)
                                .password(true),
                        )
                        .labelled_by(pw_lbl.id);
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut session.draft_new_admin, "Server administrator (sudo)");
                        ui.end_row();
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let valid = !session.draft_new_username.trim().is_empty();
                    ui.add_enabled_ui(valid, |ui| {
                        if primary_button(ui, palette, "Create").clicked() {
                            create = true;
                        }
                    });
                    if ui.button("Cancel").clicked() {
                        session.show_create_user_dialog = false;
                    }
                });
            });
        if !open {
            session.show_create_user_dialog = false;
        }
        if create {
            session.show_create_user_dialog = false;
            cmds.push(UiCommand::CreateUser {
                session_id: session.id,
                username: session.draft_new_username.trim().to_owned(),
                full_name: session.draft_new_fullname.trim().to_owned(),
                password: session.draft_new_password.clone(),
                make_admin: session.draft_new_admin,
            });
            session.draft_new_password.clear();
        }
    }

    if session.show_passwd_dialog {
        let mut open = true;
        let mut apply = false;
        egui::Window::new(format!("Set Password: {}", session.draft_passwd_target))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .max_size([max_modal_w, max_modal_h])
            .constrain_to(vp.shrink(8.0))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let npw_lbl = ui.label("New Password:");
                    ui.add(
                        egui::TextEdit::singleline(&mut session.draft_passwd_value).password(true),
                    )
                    .labelled_by(npw_lbl.id);
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!session.draft_passwd_value.is_empty(), |ui| {
                        if primary_button(ui, palette, "Apply").clicked() {
                            apply = true;
                        }
                    });
                    if ui.button("Cancel").clicked() {
                        session.show_passwd_dialog = false;
                    }
                });
            });
        if !open {
            session.show_passwd_dialog = false;
        }
        if apply {
            session.show_passwd_dialog = false;
            cmds.push(UiCommand::ChangeUserPassword {
                session_id: session.id,
                username: session.draft_passwd_target.clone(),
                password: session.draft_passwd_value.clone(),
            });
            session.draft_passwd_value.clear();
        }
    }
}
