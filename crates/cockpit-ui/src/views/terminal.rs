use egui::{RichText, Ui};

use crate::model::{HostSessionState, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{badge_chip, card_frame, page_header, primary_button, status_pill};

const SHELL_OPTIONS: [(&str, Option<&str>); 4] = [
    ("Default Shell", None),
    ("/bin/bash", Some("/bin/bash")),
    ("/bin/sh", Some("/bin/sh")),
    ("/usr/bin/zsh", Some("/usr/bin/zsh")),
];

pub fn render_terminal(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    terminal_focused: &mut bool,
    cmds: &mut Vec<UiCommand>,
) {
    let (tab_open, tab_pid, (cols, rows)) = match session.active_terminal() {
        Some(t) => (t.open, t.pid, t.terminal.size()),
        None => (false, None, (80, 24)),
    };

    page_header(
        ui,
        palette,
        "Interactive PTY Terminal",
        "Multi-tab Cockpit stream PTY channel with full ANSI/VT100 emulation and scrollback",
        |ui| {
            if tab_open {
                status_pill(ui, palette, "Connected", StatusTone::Success);
                if let Some(pid) = tab_pid {
                    badge_chip(ui, palette, &format!("PID {pid}"), StatusTone::Neutral);
                }
            } else {
                status_pill(ui, palette, "Closed", StatusTone::Neutral);
            }
            badge_chip(ui, palette, &format!("{cols}x{rows}"), StatusTone::Info);
        },
    );

    render_terminal_body(ui, palette, session, terminal_focused, false, cmds);
}

pub fn render_terminal_drawer(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    terminal_focused: &mut bool,
    cmds: &mut Vec<UiCommand>,
) {
    render_terminal_body(ui, palette, session, terminal_focused, true, cmds);
}

fn render_terminal_body(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    terminal_focused: &mut bool,
    compact: bool,
    cmds: &mut Vec<UiCommand>,
) {
    // Tab bar row
    let mut select_idx: Option<usize> = None;
    let mut close_idx: Option<usize> = None;
    let mut add_new = false;
    let mut active_shell_choice = session
        .active_terminal()
        .map(|t| t.shell_choice)
        .unwrap_or(0);

    card_frame(palette).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let tab_count = session.terminal_tabs.len();
            for (idx, tab) in session.terminal_tabs.iter().enumerate() {
                let is_active = idx == session.active_terminal_tab;
                let suffix = if tab.open { "" } else { " (closed)" };
                let label = format!("{}{}", tab.title, suffix);
                if ui.selectable_label(is_active, label).clicked() {
                    select_idx = Some(idx);
                }
                if tab_count > 1
                    && ui
                        .small_button("x")
                        .on_hover_text("Close terminal tab")
                        .clicked()
                {
                    close_idx = Some(idx);
                }
            }
            if ui.small_button("+ New Tab").clicked() {
                add_new = true;
            }
            if !compact {
                ui.separator();
            }
        });

        if !compact {
            ui.add_space(4.0);
        }

        let Some(active_tab) = session.active_terminal() else {
            return;
        };
        let tab_id = active_tab.id;
        let tab_open = active_tab.open;
        let (cols, rows) = active_tab.terminal.size();
        let scrollback = active_tab.terminal.scrollback_offset();

        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt(if compact {
                "term_drawer_shell_sel"
            } else {
                "term_shell_sel"
            })
            .selected_text(SHELL_OPTIONS[active_shell_choice].0)
            .show_ui(ui, |ui| {
                for (idx, (label, _)) in SHELL_OPTIONS.iter().enumerate() {
                    ui.selectable_value(&mut active_shell_choice, idx, *label);
                }
            })
            .response
            .accessible_name("Terminal shell");

            let chosen_shell = SHELL_OPTIONS[active_shell_choice].1.map(str::to_owned);

            if tab_open {
                if ui.small_button("Restart").clicked() {
                    cmds.push(UiCommand::OpenTerminal {
                        session_id: session.id,
                        tab_id,
                        cols,
                        rows,
                        shell: chosen_shell,
                    });
                }
                if ui.small_button("Close").clicked() {
                    cmds.push(UiCommand::CloseTerminal {
                        session_id: session.id,
                        tab_id,
                    });
                }
                if ui.small_button("Ctrl+C").clicked() {
                    cmds.push(UiCommand::TerminalInput {
                        session_id: session.id,
                        tab_id,
                        data: vec![0x03],
                    });
                }
            } else if primary_button(ui, palette, "Open Shell").clicked() {
                cmds.push(UiCommand::OpenTerminal {
                    session_id: session.id,
                    tab_id,
                    cols,
                    rows,
                    shell: chosen_shell,
                });
            }

            ui.separator();
            if ui.small_button("Copy Screen").clicked()
                && let Some(t) = session.active_terminal()
            {
                ui.ctx().copy_text(t.terminal.screen_contents());
            }
            if scrollback > 0
                && ui.small_button("Jump to Bottom").clicked()
                && let Some(t) = session.active_terminal_mut()
            {
                t.terminal.jump_to_bottom();
            }
            ui.separator();
            ui.small(RichText::new("Font:").color(palette.text_secondary));
            if ui.small_button("-").clicked() {
                session.terminal_font_size = (session.terminal_font_size - 1.0).max(10.0);
            }
            ui.monospace(format!("{:.0}px", session.terminal_font_size));
            if ui.small_button("+").clicked() {
                session.terminal_font_size = (session.terminal_font_size + 1.0).min(22.0);
            }
        });
    });

    if let Some(tab) = session.active_terminal_mut() {
        tab.shell_choice = active_shell_choice;
    }

    if let Some(idx) = select_idx {
        session.active_terminal_tab = idx;
    }
    if let Some(idx) = close_idx
        && session.terminal_tabs.len() > 1
    {
        let removed = session.terminal_tabs.remove(idx);
        cmds.push(UiCommand::CloseTerminal {
            session_id: session.id,
            tab_id: removed.id,
        });
        if session.active_terminal_tab >= session.terminal_tabs.len() {
            session.active_terminal_tab = session.terminal_tabs.len() - 1;
        }
    }
    if add_new {
        let sid = session.id;
        let tab = session.add_terminal_tab();
        let new_id = tab.id;
        let (c, r) = tab.terminal.size();
        cmds.push(UiCommand::OpenTerminal {
            session_id: sid,
            tab_id: new_id,
            cols: c,
            rows: r,
            shell: None,
        });
    }

    ui.add_space(4.0);

    let sid = session.id;
    let font_size = session.terminal_font_size;
    if let Some(tab) = session.active_terminal_mut() {
        let (input, resized) =
            tab.terminal
                .ui_with_palette(ui, terminal_focused, font_size, palette);
        let tab_id = tab.id;
        if let Some((c, r)) = resized
            && tab.open
        {
            cmds.push(UiCommand::TerminalResize {
                session_id: sid,
                tab_id,
                cols: c,
                rows: r,
            });
        }
        if !input.is_empty() && tab.open {
            cmds.push(UiCommand::TerminalInput {
                session_id: sid,
                tab_id,
                data: input,
            });
        }
    }
}
