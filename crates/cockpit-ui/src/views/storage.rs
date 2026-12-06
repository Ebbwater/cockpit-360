use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{ConfirmAction, HostSessionState, StorageSubTab, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, cockpit_card, danger_button, format_bytes, format_rate,
    hscroll_table, kv_row, page_header, responsive_split, segmented_bar, status_pill,
};

pub struct StorageNavAction {
    pub open_dir: Option<String>,
}

pub fn render_storage(
    ui: &mut Ui,
    palette: &CockpitPalette,
    session: &mut HostSessionState,
    cmds: &mut Vec<UiCommand>,
) -> StorageNavAction {
    let mut nav = StorageNavAction { open_dir: None };

    page_header(
        ui,
        palette,
        "Storage",
        "Filesystems, drives & partitions, /etc/fstab mounts, and storage subsystem logs",
        |ui| {
            if session.storage_loading {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                session.storage_loading = true;
                cmds.push(UiCommand::RefreshStorageAndNet {
                    session_id: session.id,
                });
            }
        },
    );

    // Summary row
    let (total_cap, total_used) = session
        .mounts
        .iter()
        .filter(|m| m.source.starts_with('/'))
        .fold((0u64, 0u64), |(tc, tu), m| {
            (tc.saturating_add(m.total_bytes), tu.saturating_add(m.used_bytes))
        });

    ui.horizontal_wrapped(|ui| {
        badge_chip(
            ui,
            palette,
            &format!("{} Filesystems", session.mounts.len()),
            StatusTone::Accent,
        );
        badge_chip(
            ui,
            palette,
            &format!("{} Block Devices", session.block_devices.len()),
            StatusTone::Info,
        );
        badge_chip(
            ui,
            palette,
            &format!(
                "Capacity: {} / {}",
                format_bytes(total_used),
                format_bytes(total_cap)
            ),
            StatusTone::Neutral,
        );
        badge_chip(
            ui,
            palette,
            &format!(
                "I/O: R {}  W {}",
                format_rate(session.overview.disk_read_bps),
                format_rate(session.overview.disk_write_bps)
            ),
            StatusTone::Neutral,
        );
    });
    ui.add_space(6.0);

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut session.storage_subtab,
            StorageSubTab::Overview,
            "Filesystems",
        );
        ui.selectable_value(
            &mut session.storage_subtab,
            StorageSubTab::Drives,
            "Drives & Partitions",
        );
        ui.selectable_value(
            &mut session.storage_subtab,
            StorageSubTab::FstabAndNfs,
            "/etc/fstab & Mounts",
        );
        ui.selectable_value(
            &mut session.storage_subtab,
            StorageSubTab::Logs,
            format!("Storage Logs ({})", session.storage_logs.len()),
        );
    });
    ui.add_space(8.0);

    ScrollArea::vertical()
        .id_salt("storage_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| match session.storage_subtab {
            StorageSubTab::Overview => {
                cockpit_card(
                    ui,
                    palette,
                    "Mounted Filesystems",
                    |ui| {
                        ui.small(
                            RichText::new("Real block and virtual mounts")
                                .color(palette.text_secondary),
                        );
                    },
                    |ui| {
                        hscroll_table(ui, "mounts_grid_hscroll", |ui| {
                            Grid::new("mounts_grid")
                                .striped(true)
                                .num_columns(6)
                                .spacing([14.0, 8.0])
                                .show(ui, |ui| {
                                    ui.strong("Mountpoint");
                                    ui.strong("Source");
                                    ui.strong("FS");
                                    ui.strong("Usage");
                                    ui.strong("Available");
                                    ui.strong("Actions");
                                    ui.end_row();
                                    for m in &session.mounts {
                                        ui.strong(&m.mountpoint);
                                        ui.monospace(&m.source);
                                        badge_chip(ui, palette, &m.fstype, StatusTone::Neutral);
                                        let frac = if m.total_bytes > 0 {
                                            m.used_bytes as f32 / m.total_bytes as f32
                                        } else {
                                            0.0
                                        };
                                        let bar_color = if frac >= 0.90 {
                                            palette.danger
                                        } else if frac >= 0.75 {
                                            palette.warning
                                        } else {
                                            palette.accent
                                        };
                                        ui.vertical(|ui| {
                                            ui.set_width(170.0);
                                            segmented_bar(
                                                ui,
                                                palette,
                                                8.0,
                                                &[(frac, bar_color, "")],
                                            );
                                            ui.small(format!(
                                                "{} / {} ({:.0}%)",
                                                format_bytes(m.used_bytes),
                                                format_bytes(m.total_bytes),
                                                frac * 100.0
                                            ));
                                        });
                                        ui.label(format_bytes(m.avail_bytes));
                                        ui.horizontal_wrapped(|ui| {
                                            if ui.small_button("Browse").clicked() {
                                                nav.open_dir = Some(m.mountpoint.clone());
                                            }
                                            if m.mountpoint != "/"
                                                && m.mountpoint != "/boot"
                                                && !m.mountpoint.starts_with("/sys")
                                                && !m.mountpoint.starts_with("/proc")
                                                && !m.mountpoint.starts_with("/dev")
                                                && danger_button(ui, palette, "Unmount").clicked()
                                            {
                                                session.pending_confirm =
                                                    Some(ConfirmAction::UnmountFilesystem {
                                                        mountpoint: m.mountpoint.clone(),
                                                    });
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                    },
                );
            }
            StorageSubTab::Drives => {
                responsive_split(
                    ui,
                    SplitConfig::new("storage_drives_split")
                        .breakpoint(720.0)
                        .default_fraction(0.52)
                        .min_widths(240.0, 240.0),
                    |ui, pane| {
                    if pane == 0 {
                    cockpit_card(
                        ui,
                        palette,
                        "Block Devices",
                        |_| {},
                        |ui| {
                            hscroll_table(ui, "blk_grid_hscroll", |ui| {
                                Grid::new("blk_grid")
                                    .striped(true)
                                    .num_columns(5)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.strong("Device");
                                        ui.strong("Type");
                                        ui.strong("Size");
                                        ui.strong("FS");
                                        ui.strong("Mount");
                                        ui.end_row();
                                        for (idx, d) in session.block_devices.iter().enumerate() {
                                            let is_sel = session.selected_block_idx == Some(idx);
                                            if ui.selectable_label(is_sel, &d.name).clicked() {
                                                session.selected_block_idx = Some(idx);
                                            }
                                            badge_chip(ui, palette, &d.kind, StatusTone::Info);
                                            ui.monospace(format_bytes(d.size_bytes));
                                            ui.label(&d.fstype);
                                            ui.label(&d.mountpoint);
                                            ui.end_row();
                                        }
                                    });
                            });
                        },
                    );
                    } else {
                    cockpit_card(
                        ui,
                        palette,
                        "Drive / Partition Details",
                        |_| {},
                        |ui| {
                            let Some(idx) = session.selected_block_idx else {
                                ui.label(
                                    RichText::new("Select a disk or partition to inspect attributes.")
                                        .color(palette.text_secondary),
                                );
                                return;
                            };
                            let Some(d) = session.block_devices.get(idx) else {
                                return;
                            };
                            Grid::new("blk_detail_grid")
                                .num_columns(2)
                                .spacing([14.0, 6.0])
                                .show(ui, |ui| {
                                    kv_row(ui, palette, "Device", &format!("/dev/{}", d.raw_name), true);
                                    kv_row(ui, palette, "Kind", &d.kind, false);
                                    kv_row(ui, palette, "Size", &format_bytes(d.size_bytes), true);
                                    kv_row(ui, palette, "Model", if d.model.is_empty() { "-" } else { &d.model }, false);
                                    kv_row(ui, palette, "Serial", if d.serial.is_empty() { "-" } else { &d.serial }, true);
                                    kv_row(ui, palette, "Transport", if d.tran.is_empty() { "-" } else { &d.tran }, true);
                                    kv_row(ui, palette, "Media", if d.rota { "Rotational HDD" } else { "Solid State / Virtual" }, false);
                                    kv_row(ui, palette, "Filesystem", if d.fstype.is_empty() { "-" } else { &d.fstype }, true);
                                    kv_row(ui, palette, "Label", if d.label.is_empty() { "-" } else { &d.label }, false);
                                    kv_row(ui, palette, "UUID", if d.uuid.is_empty() { "-" } else { &d.uuid }, true);
                                    kv_row(ui, palette, "Mountpoint", if d.mountpoint.is_empty() { "Not mounted" } else { &d.mountpoint }, true);
                                    kv_row(ui, palette, "State", if d.state.is_empty() { "-" } else { &d.state }, false);
                                });
                        },
                    );
                    }
                });
            }
            StorageSubTab::FstabAndNfs => {
                cockpit_card(
                    ui,
                    palette,
                    "Configured Mounts (/etc/fstab)",
                    |_| {},
                    |ui| {
                        if session.fstab_entries.is_empty() {
                            ui.label("No entries found in /etc/fstab.");
                        } else {
                            hscroll_table(ui, "fstab_grid_hscroll", |ui| {
                                Grid::new("fstab_grid")
                                    .striped(true)
                                    .num_columns(4)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.strong("Source");
                                        ui.strong("Mountpoint");
                                        ui.strong("Type");
                                        ui.strong("Options");
                                        ui.end_row();
                                        for e in &session.fstab_entries {
                                            ui.monospace(&e.source);
                                            ui.monospace(&e.mountpoint);
                                            badge_chip(ui, palette, &e.fstype, StatusTone::Neutral);
                                            ui.monospace(&e.options);
                                            ui.end_row();
                                        }
                                    });
                            });
                        }
                    },
                );
            }
            StorageSubTab::Logs => {
                cockpit_card(
                    ui,
                    palette,
                    "Storage Subsystem Logs (udisks2 / udev)",
                    |ui| {
                        status_pill(
                            ui,
                            palette,
                            &format!("{} lines", session.storage_logs.len()),
                            StatusTone::Info,
                        );
                    },
                    |ui| {
                        if session.storage_logs.is_empty() {
                            ui.label("No recent storage logs.");
                        } else {
                            for e in &session.storage_logs {
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(
                                        RichText::new(&e.timestamp_display)
                                            .size(11.5)
                                            .color(palette.text_muted),
                                    );
                                    ui.monospace(
                                        RichText::new(&e.unit)
                                            .size(11.5)
                                            .color(palette.accent),
                                    );
                                    ui.monospace(RichText::new(&e.message).size(12.0));
                                });
                            }
                        }
                    },
                );
            }
        });

    nav
}
