use egui::{Grid, RichText, ScrollArea, Ui};

use crate::model::{ConfirmAction, HostSessionState, StorageSubTab, UiCommand};
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{
    SplitConfig, badge_chip, cockpit_card, danger_button, format_bytes, format_rate, hscroll_table,
    kv_row, page_header, primary_button, responsive_split, segmented_bar, status_pill,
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
            (
                tc.saturating_add(m.total_bytes),
                tu.saturating_add(m.used_bytes),
            )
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
        if !session.lvm_volumes.is_empty() {
            badge_chip(
                ui,
                palette,
                &format!("{} LVM LVs", session.lvm_volumes.len()),
                StatusTone::Neutral,
            );
        }
        if !session.md_arrays.is_empty() {
            badge_chip(
                ui,
                palette,
                &format!("{} MD RAID", session.md_arrays.len()),
                StatusTone::Neutral,
            );
        }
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
            "Drives & SMART",
        );
        ui.selectable_value(
            &mut session.storage_subtab,
            StorageSubTab::LvmAndRaid,
            format!(
                "LVM ({}) & RAID ({})",
                session.lvm_volumes.len(),
                session.md_arrays.len()
            ),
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
                                            {
                                                if ui.small_button("Remount RO").clicked() {
                                                    cmds.push(UiCommand::RemountPath {
                                                        session_id: session.id,
                                                        mountpoint: m.mountpoint.clone(),
                                                        read_only: true,
                                                    });
                                                }
                                                if ui.small_button("Remount RW").clicked() {
                                                    cmds.push(UiCommand::RemountPath {
                                                        session_id: session.id,
                                                        mountpoint: m.mountpoint.clone(),
                                                        read_only: false,
                                                    });
                                                }
                                                if danger_button(ui, palette, "Unmount").clicked() {
                                                    session.pending_confirm =
                                                        Some(ConfirmAction::UnmountFilesystem {
                                                            mountpoint: m.mountpoint.clone(),
                                                        });
                                                }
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
                                    .num_columns(6)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.strong("Device");
                                        ui.strong("Type");
                                        ui.strong("Size");
                                        ui.strong("FS");
                                        ui.strong("SMART");
                                        ui.strong("Mount");
                                        ui.end_row();
                                        for (idx, d) in session.block_devices.iter().enumerate() {
                                            let is_sel = session.selected_block_idx == Some(idx);
                                            if ui.selectable_label(is_sel, &d.name).clicked() {
                                                session.selected_block_idx = Some(idx);
                                                session.mount_source_input = format!("/dev/{}", d.raw_name);
                                            }
                                            badge_chip(ui, palette, &d.kind, StatusTone::Info);
                                            ui.monospace(format_bytes(d.size_bytes));
                                            ui.label(&d.fstype);
                                            match (&d.smart_health, d.smart_temp_c) {
                                                (Some(h), Some(t)) => {
                                                    let tone = if h == "PASSED" {
                                                        StatusTone::Success
                                                    } else {
                                                        StatusTone::Danger
                                                    };
                                                    badge_chip(ui, palette, &format!("{h} {t}C"), tone);
                                                }
                                                (Some(h), None) => {
                                                    let tone = if h == "PASSED" {
                                                        StatusTone::Success
                                                    } else {
                                                        StatusTone::Danger
                                                    };
                                                    badge_chip(ui, palette, h, tone);
                                                }
                                                (None, _) => {
                                                    ui.small(RichText::new("-").color(palette.text_muted));
                                                }
                                            }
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
                        "Drive / Partition Details & SMART Health",
                        |_| {},
                        |ui| {
                            let Some(idx) = session.selected_block_idx else {
                                ui.label(
                                    RichText::new("Select a disk or partition to inspect attributes and SMART telemetry.")
                                        .color(palette.text_secondary),
                                );
                                return;
                            };
                            let Some(d) = session.block_devices.get(idx).cloned() else {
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
                                    if let Some(h) = &d.smart_health {
                                        kv_row(ui, palette, "SMART Status", h, false);
                                    }
                                    if let Some(t) = d.smart_temp_c {
                                        kv_row(ui, palette, "SMART Temp", &format!("{t} °C"), true);
                                    }
                                    if let Some(hrs) = d.smart_power_on_hours {
                                        kv_row(ui, palette, "Power-On Hours", &format!("{hrs} h"), true);
                                    }
                                });
                            ui.add_space(8.0);
                            if d.mountpoint.is_empty() && !d.raw_name.is_empty() && !d.fstype.is_empty() {
                                ui.separator();
                                ui.add_space(6.0);
                                ui.strong("Mount Partition / Volume");
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut session.mount_target_input)
                                            .desired_width(180.0)
                                            .hint_text("/mnt/data"),
                                    )
                                    .accessible_name("Mountpoint path");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut session.mount_options_input)
                                            .desired_width(120.0)
                                            .hint_text("options (opt)"),
                                    )
                                    .accessible_name("Mount options");
                                    if primary_button(ui, palette, "Mount Device").clicked() {
                                        cmds.push(UiCommand::MountDevice {
                                            session_id: session.id,
                                            source: format!("/dev/{}", d.raw_name),
                                            mountpoint: session.mount_target_input.clone(),
                                            options: session.mount_options_input.clone(),
                                        });
                                    }
                                });
                            } else if !d.mountpoint.is_empty() && d.mountpoint != "/" {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("Browse Files").clicked() {
                                        nav.open_dir = Some(d.mountpoint.clone());
                                    }
                                    if ui.small_button("Remount RO").clicked() {
                                        cmds.push(UiCommand::RemountPath {
                                            session_id: session.id,
                                            mountpoint: d.mountpoint.clone(),
                                            read_only: true,
                                        });
                                    }
                                    if ui.small_button("Remount RW").clicked() {
                                        cmds.push(UiCommand::RemountPath {
                                            session_id: session.id,
                                            mountpoint: d.mountpoint.clone(),
                                            read_only: false,
                                        });
                                    }
                                });
                            }
                        },
                    );
                    }
                });
            }
            StorageSubTab::LvmAndRaid => {
                responsive_split(
                    ui,
                    SplitConfig::new("storage_lvm_raid_split")
                        .breakpoint(720.0)
                        .default_fraction(0.5)
                        .min_widths(240.0, 240.0),
                    |ui, pane| {
                        if pane == 0 {
                            cockpit_card(
                                ui,
                                palette,
                                "LVM Logical Volumes (lvs)",
                                |_| {},
                                |ui| {
                                    if session.lvm_volumes.is_empty() {
                                        ui.label("No LVM logical volumes reported on this host.");
                                    } else {
                                        hscroll_table(ui, "lvm_grid_hscroll", |ui| {
                                            Grid::new("lvm_grid")
                                                .striped(true)
                                                .num_columns(5)
                                                .spacing([12.0, 6.0])
                                                .show(ui, |ui| {
                                                    ui.strong("VG");
                                                    ui.strong("LV");
                                                    ui.strong("Path");
                                                    ui.strong("Size");
                                                    ui.strong("Attr");
                                                    ui.end_row();
                                                    for lv in &session.lvm_volumes {
                                                        ui.label(&lv.vg_name);
                                                        ui.strong(&lv.lv_name);
                                                        ui.monospace(&lv.lv_path);
                                                        ui.monospace(format_bytes(lv.size_bytes));
                                                        ui.monospace(&lv.attr);
                                                        ui.end_row();
                                                    }
                                                });
                                        });
                                    }
                                },
                            );
                        } else {
                            cockpit_card(
                                ui,
                                palette,
                                "Linux MD RAID Arrays (/proc/mdstat)",
                                |_| {},
                                |ui| {
                                    if session.md_arrays.is_empty() {
                                        ui.label("No active Linux MD RAID arrays detected.");
                                    } else {
                                        hscroll_table(ui, "mdraid_grid_hscroll", |ui| {
                                            Grid::new("mdraid_grid")
                                                .striped(true)
                                                .num_columns(5)
                                                .spacing([12.0, 6.0])
                                                .show(ui, |ui| {
                                                    ui.strong("Array");
                                                    ui.strong("Level");
                                                    ui.strong("State");
                                                    ui.strong("Members");
                                                    ui.strong("Status");
                                                    ui.end_row();
                                                    for md in &session.md_arrays {
                                                        ui.monospace(&md.device);
                                                        badge_chip(ui, palette, &md.level, StatusTone::Info);
                                                        let tone = if md.state == "active" {
                                                            StatusTone::Success
                                                        } else {
                                                            StatusTone::Warning
                                                        };
                                                        status_pill(ui, palette, &md.state, tone);
                                                        ui.monospace(md.members.join(" "));
                                                        ui.monospace(&md.status_summary);
                                                        ui.end_row();
                                                    }
                                                });
                                        });
                                    }
                                },
                            );
                        }
                    },
                );
            }
            StorageSubTab::FstabAndNfs => {
                cockpit_card(
                    ui,
                    palette,
                    "Mount Device / Filesystem",
                    |_| {},
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut session.mount_source_input)
                                    .desired_width(180.0)
                                    .hint_text("/dev/sdb1 or UUID=..."),
                            )
                            .accessible_name("Mount source device or UUID");
                            ui.add(
                                egui::TextEdit::singleline(&mut session.mount_target_input)
                                    .desired_width(180.0)
                                    .hint_text("/mnt/data"),
                            )
                            .accessible_name("Mountpoint target");
                            ui.add(
                                egui::TextEdit::singleline(&mut session.mount_options_input)
                                    .desired_width(130.0)
                                    .hint_text("options (e.g. defaults,ro)"),
                            )
                            .accessible_name("Mount options");
                            let ready = !session.mount_source_input.trim().is_empty()
                                && session.mount_target_input.trim().starts_with('/');
                            ui.add_enabled_ui(ready, |ui| {
                                if primary_button(ui, palette, "Mount").clicked() {
                                    cmds.push(UiCommand::MountDevice {
                                        session_id: session.id,
                                        source: session.mount_source_input.clone(),
                                        mountpoint: session.mount_target_input.clone(),
                                        options: session.mount_options_input.clone(),
                                    });
                                }
                            });
                        });
                    },
                );
                ui.add_space(10.0);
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
                                    .num_columns(5)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.strong("Source");
                                        ui.strong("Mountpoint");
                                        ui.strong("Type");
                                        ui.strong("Options");
                                        ui.strong("Action");
                                        ui.end_row();
                                        for e in &session.fstab_entries {
                                            ui.monospace(&e.source);
                                            ui.monospace(&e.mountpoint);
                                            badge_chip(ui, palette, &e.fstype, StatusTone::Neutral);
                                            ui.monospace(&e.options);
                                            let already_mounted = session
                                                .mounts
                                                .iter()
                                                .any(|m| m.mountpoint == e.mountpoint);
                                            if !already_mounted
                                                && e.mountpoint.starts_with('/')
                                                && e.fstype != "swap"
                                            {
                                                if ui.small_button("Mount").clicked() {
                                                    cmds.push(UiCommand::MountDevice {
                                                        session_id: session.id,
                                                        source: e.source.clone(),
                                                        mountpoint: e.mountpoint.clone(),
                                                        options: e.options.clone(),
                                                    });
                                                }
                                            } else {
                                                ui.small(RichText::new("Mounted").color(palette.text_muted));
                                            }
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
                                            .size(palette.pt(11.5))
                                            .color(palette.text_muted),
                                    );
                                    ui.monospace(
                                        RichText::new(&e.unit)
                                            .size(palette.pt(11.5))
                                            .color(palette.accent),
                                    );
                                    ui.monospace(RichText::new(&e.message).size(palette.pt(12.0)));
                                });
                            }
                        }
                    },
                );
            }
        });

    nav
}
