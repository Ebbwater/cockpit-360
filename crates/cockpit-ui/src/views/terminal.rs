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
    let (cols, rows) = session.terminal.size();

    page_header(
        ui,
        palette,
        "Interactive PTY Terminal",
        "Direct Cockpit stream PTY channel with full ANSI/VT100 emulation and scrollback",
        |ui| {
            if session.terminal_open {
                status_pill(ui, palette, "Connected", StatusTone::Success);
                if let Some(pid) = session.terminal_pid {
                    badge_chip(ui, palette, &format!("PID {pid}"), StatusTone::Neutral);
                }
            } else {
                status_pill(ui, palette, "Closed", StatusTone::Neutral);
            }
            badge_chip(ui, palette, &format!("{cols}x{rows}"), StatusTone::Info);
        },
    );

    card_frame(palette).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("term_shell_sel")
                .selected_text(SHELL_OPTIONS[session.terminal_shell_choice].0)
                .show_ui(ui, |ui| {
                    for (idx, (label, _)) in SHELL_OPTIONS.iter().enumerate() {
                        ui.selectable_value(&mut session.terminal_shell_choice, idx, *label);
                    }
                });

            let chosen_shell = SHELL_OPTIONS[session.terminal_shell_choice]
                .1
                .map(str::to_owned);

            if session.terminal_open {
                if ui.button("Restart").clicked() {
                    cmds.push(UiCommand::OpenTerminal {
                        session_id: session.id,
                        cols,
                        rows,
                        shell: chosen_shell,
                    });
                }
                if ui.button("Close").clicked() {
                    cmds.push(UiCommand::CloseTerminal {
                        session_id: session.id,
                    });
                }
                if ui.button("Ctrl+C").clicked() {
                    cmds.push(UiCommand::TerminalInput {
                        session_id: session.id,
                        data: vec![0x03],
                    });
                }
            } else if primary_button(ui, palette, "Open Shell").clicked() {
                cmds.push(UiCommand::OpenTerminal {
                    session_id: session.id,
                    cols,
                    rows,
                    shell: chosen_shell,
                });
            }

            ui.separator();
            if ui.button("Copy Screen").clicked() {
                ui.ctx().copy_text(session.terminal.screen_contents());
            }
            if session.terminal.scrollback_offset() > 0 && ui.button("Jump to Bottom").clicked() {
                session.terminal.jump_to_bottom();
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

    ui.add_space(6.0);

    let (input, resized) =
        session
            .terminal
            .ui_with_font_size(ui, terminal_focused, session.terminal_font_size);
    if let Some((c, r)) = resized
        && session.terminal_open
    {
        cmds.push(UiCommand::TerminalResize {
            session_id: session.id,
            cols: c,
            rows: r,
        });
    }
    if !input.is_empty() && session.terminal_open {
        cmds.push(UiCommand::TerminalInput {
            session_id: session.id,
            data: input,
        });
    }
}
