//! Read-only native ZFS view: pools and top-level datasets.
//!
//! Display only — no action buttons; write operations are a later phase.
//! Wiring into `views/mod.rs` / the plugins workspace is left to the
//! integrator.

use egui::{Frame, Grid, Margin, RichText, Stroke, Ui};

use crate::backend::plugins_zfs::ZfsState;
use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{cockpit_card, format_bytes, hscroll_table, status_pill};

fn health_tone(health: &str) -> StatusTone {
    if health.eq_ignore_ascii_case("ONLINE") {
        StatusTone::Success
    } else if health.eq_ignore_ascii_case("DEGRADED") {
        StatusTone::Warning
    } else if health.eq_ignore_ascii_case("FAULTED") {
        StatusTone::Danger
    } else {
        StatusTone::Neutral
    }
}

fn format_pct(pct: Option<f64>) -> String {
    pct.map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "-".to_owned())
}

fn format_dedup(dedup: f64) -> String {
    // A real dedup ratio is >= 1.0; 0.0 means the field was absent.
    if dedup == 0.0 {
        "-".to_owned()
    } else {
        format!("{dedup:.2}x")
    }
}

pub fn render_zfs_plugin(ui: &mut Ui, palette: &CockpitPalette, state: &ZfsState) {
    if let Some(err) = &state.error {
        let (fg, bg) = palette.tone_colors(StatusTone::Danger);
        Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, palette.danger))
            .corner_radius(6.0)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(err).strong().color(fg)).wrap());
            });
        ui.add_space(10.0);
    }

    cockpit_card(
        ui,
        palette,
        &format!("ZFS Pools ({})", state.pools.len()),
        |ui| {
            if !state.loaded {
                ui.spinner();
            }
        },
        |ui| {
            if state.pools.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new("No ZFS pools reported.").color(palette.text_secondary),
                    )
                    .wrap(),
                );
                if state.error.is_some() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Install the ZFS userspace tools (e.g. `zfsutils-linux` on \
                                 Debian/Ubuntu) and make sure the `zpool` and `zfs` commands \
                                 are available on this host.",
                            )
                            .color(palette.text_secondary),
                        )
                        .wrap(),
                    );
                }
                return;
            }
            hscroll_table(ui, "zfs_pools_grid_hscroll", |ui| {
                Grid::new("zfs_pools_grid")
                    .striped(true)
                    .num_columns(8)
                    .spacing([12.0, 5.0])
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Health");
                        ui.strong("Size");
                        ui.strong("Alloc");
                        ui.strong("Frag%");
                        ui.strong("Cap%");
                        ui.strong("Dedup");
                        ui.strong("Scan");
                        ui.end_row();
                        for pool in &state.pools {
                            ui.strong(&pool.name);
                            let health = if pool.health.is_empty() {
                                "-"
                            } else {
                                pool.health.as_str()
                            };
                            status_pill(ui, palette, health, health_tone(&pool.health));
                            ui.monospace(format_bytes(pool.size_bytes));
                            ui.monospace(format_bytes(pool.alloc_bytes));
                            ui.monospace(format_pct(pool.frag_pct));
                            ui.monospace(format_pct(pool.cap_pct));
                            ui.monospace(format_dedup(pool.dedup));
                            if pool.scan.is_empty() {
                                ui.label(RichText::new("-").color(palette.text_muted));
                            } else {
                                ui.label(&pool.scan);
                            }
                            ui.end_row();
                        }
                    });
            });
        },
    );

    ui.add_space(10.0);

    cockpit_card(
        ui,
        palette,
        &format!("ZFS Datasets ({})", state.datasets.len()),
        |_| {},
        |ui| {
            if state.datasets.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new("No ZFS datasets reported.").color(palette.text_secondary),
                    )
                    .wrap(),
                );
                return;
            }
            hscroll_table(ui, "zfs_datasets_grid_hscroll", |ui| {
                Grid::new("zfs_datasets_grid")
                    .striped(true)
                    .num_columns(5)
                    .spacing([12.0, 5.0])
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Used");
                        ui.strong("Avail");
                        ui.strong("Refer");
                        ui.strong("Mountpoint");
                        ui.end_row();
                        for ds in &state.datasets {
                            ui.strong(&ds.name);
                            ui.monospace(format_bytes(ds.used_bytes));
                            ui.monospace(format_bytes(ds.avail_bytes));
                            ui.monospace(format_bytes(ds.refer_bytes));
                            if ds.mountpoint.is_empty() {
                                ui.label(RichText::new("-").color(palette.text_muted));
                            } else {
                                ui.monospace(&ds.mountpoint);
                            }
                            ui.end_row();
                        }
                    });
            });
        },
    );
}
