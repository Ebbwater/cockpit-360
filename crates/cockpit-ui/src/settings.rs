use egui::{
    CornerRadius, CursorIcon, Frame, Grid, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::profiles::preferences_file_path;
use crate::theme::{
    CockpitPalette, StatusTone, ThemeId, ThemeMode, clamp_text_scale, clamp_ui_scale,
};
#[cfg(not(feature = "store"))]
use crate::updater::{
    AppUpdateStatus, ReleaseInfo, expected_asset_name, mac_curl_install_command, releases_page_url,
};
use crate::updater::{CURRENT_VERSION, InstallTarget, configured_repo};
#[cfg(not(feature = "store"))]
use crate::widgets::primary_button;
use crate::widgets::{
    badge_chip, cockpit_card, draw_cockpit360_logo, kv_row, paint_hairline, status_pill,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Themes,
    TextAndScale,
    Workspace,
    Updates,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [
        Self::Themes,
        Self::TextAndScale,
        Self::Workspace,
        Self::Updates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Themes => "Themes",
            Self::TextAndScale => "Text & Scale",
            Self::Workspace => "Workspace",
            #[cfg(feature = "store")]
            Self::Updates => "Version",
            #[cfg(not(feature = "store"))]
            Self::Updates => "Version & Updates",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeFilter {
    #[default]
    All,
    Dark,
    Light,
}

impl ThemeFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

pub struct SettingsState {
    pub open: bool,
    pub bring_to_front: bool,
    pub active_tab: SettingsTab,
    pub theme_filter: ThemeFilter,
    pub theme_search: String,
    pub draft_ui_scale: f32,
}

impl SettingsState {
    pub fn new(initial_ui_scale: f32) -> Self {
        Self {
            open: false,
            bring_to_front: false,
            active_tab: SettingsTab::Themes,
            theme_filter: ThemeFilter::All,
            theme_search: String::new(),
            draft_ui_scale: clamp_ui_scale(initial_ui_scale),
        }
    }

    pub fn open_on(&mut self, tab: SettingsTab, current_ui_scale: f32) {
        self.open = true;
        self.bring_to_front = true;
        self.active_tab = tab;
        self.draft_ui_scale = clamp_ui_scale(current_ui_scale);
    }
}

pub struct SettingsInput<'a> {
    pub palette: &'a CockpitPalette,
    pub theme_id: ThemeId,
    pub text_scale: f32,
    pub ui_scale: f32,
    pub terminal_font_size: f32,
    pub sidebar_open: bool,
    pub restore_on_startup: bool,
    #[cfg(not(feature = "store"))]
    pub auto_check_updates: bool,
    pub install_target: &'a InstallTarget,
    #[cfg(not(feature = "store"))]
    pub app_update_status: &'a AppUpdateStatus,
}

#[derive(Default)]
pub struct SettingsActions {
    pub new_theme: Option<ThemeId>,
    pub new_text_scale: Option<f32>,
    pub new_ui_scale: Option<f32>,
    pub new_terminal_font_size: Option<f32>,
    pub new_sidebar_open: Option<bool>,
    pub new_restore_on_startup: Option<bool>,
    #[cfg(not(feature = "store"))]
    pub new_auto_check_updates: Option<bool>,
    pub reset_appearance: bool,
    #[cfg(not(feature = "store"))]
    pub check_updates_now: bool,
    #[cfg(not(feature = "store"))]
    pub install_update: Option<ReleaseInfo>,
    #[cfg(not(feature = "store"))]
    pub relaunch_app: bool,
}

pub fn render_settings_window(
    ctx: &egui::Context,
    bounds: Rect,
    state: &mut SettingsState,
    input: SettingsInput<'_>,
) -> SettingsActions {
    let mut actions = SettingsActions::default();
    if !state.open {
        return actions;
    }

    let mut open = state.open;
    let mut close_requested = false;
    let safe_bounds = if bounds.height() >= 240.0 {
        bounds
    } else {
        ctx.viewport_rect()
    };
    let max_w = (safe_bounds.width() - 20.0).max(300.0);
    let max_h = (safe_bounds.height() - 20.0).max(200.0);
    let def_w = 780.0f32.min(max_w);
    let def_h = 620.0f32.min(max_h);

    let resp = egui::Window::new("Cockpit 360 Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([def_w, def_h])
        .default_pos(safe_bounds.center() - Vec2::new(def_w * 0.5, def_h * 0.5))
        .min_size([420.0f32.min(max_w), 240.0f32.min(max_h)])
        .max_size([max_w, max_h])
        .constrain_to(safe_bounds.shrink(6.0))
        .show(ctx, |ui| {
            let content_max_w = (max_w - 28.0).max(260.0);
            ui.set_max_width(content_max_w);

            // Top category bar
            ui.horizontal_wrapped(|ui| {
                for tab in SettingsTab::ALL {
                    let selected = state.active_tab == tab;
                    #[cfg(not(feature = "store"))]
                    let text = if tab == SettingsTab::Updates {
                        match input.app_update_status {
                            AppUpdateStatus::Available(rel) => {
                                format!("{} (v{})", tab.label(), rel.version)
                            }
                            AppUpdateStatus::Installed { .. } => {
                                format!("{} (Restart)", tab.label())
                            }
                            _ => tab.label().to_owned(),
                        }
                    } else {
                        tab.label().to_owned()
                    };
                    #[cfg(feature = "store")]
                    let text = tab.label().to_owned();
                    if ui.selectable_label(selected, text).clicked() {
                        state.active_tab = tab;
                    }
                }
                badge_chip(
                    ui,
                    input.palette,
                    &format!("v{CURRENT_VERSION}"),
                    StatusTone::Neutral,
                );
            });

            ui.add_space(4.0);
            paint_hairline(ui, input.palette.border);
            ui.add_space(8.0);

            let footer_reserve = if content_max_w < 560.0 { 52.0 } else { 36.0 };
            let scroll_h = (ui.available_height() - footer_reserve).max(80.0);
            ScrollArea::vertical()
                .id_salt(("settings_tab_scroll", state.active_tab as u8))
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(content_max_w);
                    match state.active_tab {
                        SettingsTab::Themes => {
                            render_themes_tab(ui, state, &input, &mut actions);
                        }
                        SettingsTab::TextAndScale => {
                            render_text_and_scale_tab(ui, state, &input, &mut actions);
                        }
                        SettingsTab::Workspace => {
                            render_workspace_tab(ui, &input, &mut actions);
                        }
                        SettingsTab::Updates => {
                            render_updates_tab(ui, &input, &mut actions);
                        }
                    }
                });

            ui.add_space(6.0);
            paint_hairline(ui, input.palette.border);
            ui.add_space(6.0);
            egui::Sides::new()
                .shrink_left()
                .wrap_mode(egui::TextWrapMode::Wrap)
                .show(
                    ui,
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Theme: {} · Text {:.0}% · Scale {:.0}%",
                                    input.theme_id.label(),
                                    input.text_scale * 100.0,
                                    input.ui_scale * 100.0,
                                ))
                                .size(input.palette.pt(11.5))
                                .color(input.palette.text_muted),
                            )
                            .wrap(),
                        );
                    },
                    |ui| {
                        if ui.button("Done").clicked() {
                            close_requested = true;
                        }
                    },
                );
        });

    if close_requested {
        open = false;
    }

    if state.bring_to_front {
        if let Some(ref inner) = resp {
            ctx.move_to_top(inner.response.layer_id);
        }
        state.bring_to_front = false;
    }

    state.open = open;
    actions
}

fn render_themes_tab(
    ui: &mut Ui,
    state: &mut SettingsState,
    input: &SettingsInput<'_>,
    actions: &mut SettingsActions,
) {
    let p = input.palette;

    cockpit_card(
        ui,
        p,
        "Theme Catalog",
        |ui| {
            badge_chip(ui, p, input.theme_id.source_tag(), StatusTone::Neutral);
            status_pill(
                ui,
                p,
                &format!("Active: {}", input.theme_id.label()),
                StatusTone::Accent,
            );
        },
        |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Built-in Cockpit 360 themes and curated dark/light palettes inspired by herdr-cli.",
                    )
                    .size(p.pt(12.0))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                for filter in [ThemeFilter::All, ThemeFilter::Dark, ThemeFilter::Light] {
                    ui.selectable_value(&mut state.theme_filter, filter, filter.label());
                }
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut state.theme_search)
                        .desired_width(160.0)
                        .hint_text("Filter themes..."),
                )
                .accessible_name("Filter themes");
            });
            ui.add_space(8.0);

            let needle = state.theme_search.trim().to_ascii_lowercase();
            let filtered: Vec<ThemeId> = ThemeId::ALL
                .iter()
                .copied()
                .filter(|id| match state.theme_filter {
                    ThemeFilter::All => true,
                    ThemeFilter::Dark => id.mode() == ThemeMode::Dark,
                    ThemeFilter::Light => id.mode() == ThemeMode::Light,
                })
                .filter(|id| {
                    needle.is_empty()
                        || id.label().to_ascii_lowercase().contains(&needle)
                        || id.source_tag().to_ascii_lowercase().contains(&needle)
                })
                .collect();

            if filtered.is_empty() {
                ui.label(RichText::new("No themes match your filter.").color(p.text_muted));
            } else {
                let avail_w = ui.available_width().max(160.0);
                let cols = ((avail_w / 172.0).floor() as usize).clamp(1, 4);
                let gap = 8.0;
                let card_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
                    .clamp(132.0, 260.0);

                for row in filtered.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &tid in row {
                            let selected = tid == input.theme_id;
                            if theme_swatch_card(ui, p, tid, selected, card_w).clicked() {
                                actions.new_theme = Some(tid);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            }
        },
    );
}

fn render_text_and_scale_tab(
    ui: &mut Ui,
    state: &mut SettingsState,
    input: &SettingsInput<'_>,
    actions: &mut SettingsActions,
) {
    let p = input.palette;

    let mut reset_sizes_clicked = false;
    cockpit_card(
        ui,
        p,
        "Text Size & App Scale",
        |ui| {
            if ((input.text_scale - 1.0).abs() > 0.005
                || (input.ui_scale - 1.0).abs() > 0.005
                || (input.terminal_font_size - 13.5).abs() > 0.05)
                && ui.small_button("Reset Sizes").clicked()
            {
                reset_sizes_clicked = true;
            }
        },
        |ui| {
            // Interface Text Size
            ui.horizontal_wrapped(|ui| {
                ui.strong("Interface Text Size");
                badge_chip(
                    ui,
                    p,
                    &format!(
                        "{:.0}% ({:.1}px body)",
                        input.text_scale * 100.0,
                        13.5 * input.text_scale
                    ),
                    StatusTone::Info,
                );
            });
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Adjusts headings, labels, tables, and log text sizes across Cockpit 360.",
                    )
                    .size(p.pt(11.5))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("A-")
                    .on_hover_text("Decrease UI text size")
                    .clicked()
                {
                    actions.new_text_scale = Some(clamp_text_scale(
                        ((input.text_scale - 0.05) * 20.0).round() / 20.0,
                    ));
                }
                let mut text_pct = (input.text_scale * 100.0).round();
                let resp = ui
                    .add(
                        egui::Slider::new(&mut text_pct, 80.0..=140.0)
                            .step_by(5.0)
                            .suffix("%")
                            .show_value(true),
                    )
                    .accessible_name("Interface text size");
                if resp.changed() {
                    actions.new_text_scale = Some(clamp_text_scale(text_pct / 100.0));
                }
                if ui
                    .small_button("A+")
                    .on_hover_text("Increase UI text size")
                    .clicked()
                {
                    actions.new_text_scale = Some(clamp_text_scale(
                        ((input.text_scale + 0.05) * 20.0).round() / 20.0,
                    ));
                }
                if (input.text_scale - 1.0).abs() > 0.005 && ui.small_button("Reset Text").clicked()
                {
                    actions.new_text_scale = Some(1.0);
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (label, val) in [
                    ("Compact (85%)", 0.85f32),
                    ("Default (100%)", 1.00),
                    ("Large (115%)", 1.15),
                    ("XL (130%)", 1.30),
                ] {
                    let active = (input.text_scale - val).abs() < 0.02;
                    if ui.selectable_label(active, label).clicked() {
                        actions.new_text_scale = Some(val);
                    }
                }
            });

            ui.add_space(8.0);
            paint_hairline(ui, p.border);
            ui.add_space(8.0);

            // Terminal Font Size
            ui.horizontal_wrapped(|ui| {
                ui.strong("Terminal Font Size");
                badge_chip(
                    ui,
                    p,
                    &format!("{:.1} px", input.terminal_font_size),
                    StatusTone::Neutral,
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("Term -")
                    .on_hover_text("Decrease PTY terminal font size")
                    .clicked()
                {
                    actions.new_terminal_font_size =
                        Some((input.terminal_font_size - 1.0).clamp(10.0, 22.0));
                }
                let mut term_sz = input.terminal_font_size;
                if ui
                    .add(
                        egui::Slider::new(&mut term_sz, 10.0..=22.0)
                            .step_by(0.5)
                            .suffix(" px"),
                    )
                    .accessible_name("Terminal font size")
                    .changed()
                {
                    actions.new_terminal_font_size = Some(term_sz.clamp(10.0, 22.0));
                }
                if ui
                    .small_button("Term +")
                    .on_hover_text("Increase PTY terminal font size")
                    .clicked()
                {
                    actions.new_terminal_font_size =
                        Some((input.terminal_font_size + 1.0).clamp(10.0, 22.0));
                }
                if (input.terminal_font_size - 13.5).abs() > 0.05
                    && ui.small_button("Reset Term").clicked()
                {
                    actions.new_terminal_font_size = Some(13.5);
                }
            });

            ui.add_space(8.0);
            paint_hairline(ui, p.border);
            ui.add_space(8.0);

            // Overall App Scale
            ui.horizontal_wrapped(|ui| {
                ui.strong("Overall App Scale");
                badge_chip(
                    ui,
                    p,
                    &format!("{:.0}%", input.ui_scale * 100.0),
                    StatusTone::Accent,
                );
                if (state.draft_ui_scale - input.ui_scale).abs() > 0.01 {
                    badge_chip(
                        ui,
                        p,
                        &format!("Release: {:.0}%", state.draft_ui_scale * 100.0),
                        StatusTone::Warning,
                    );
                }
            });
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Proportionally scales the entire interface (windows, cards, spacing, icons, charts, and text). Shortcut: Ctrl+= / Ctrl- / Ctrl+0.",
                    )
                    .size(p.pt(11.5))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("Scale -")
                    .on_hover_text("Zoom out overall app scale")
                    .clicked()
                {
                    let next = clamp_ui_scale(((input.ui_scale - 0.05) * 20.0).round() / 20.0);
                    state.draft_ui_scale = next;
                    actions.new_ui_scale = Some(next);
                }
                let mut draft_pct = (state.draft_ui_scale * 100.0).round();
                let resp = ui
                    .add(
                        egui::Slider::new(&mut draft_pct, 75.0..=200.0)
                            .step_by(5.0)
                            .suffix("%")
                            .show_value(true),
                    )
                    .accessible_name("Overall app scale");
                if resp.changed() {
                    state.draft_ui_scale = clamp_ui_scale(draft_pct / 100.0);
                }
                if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                    actions.new_ui_scale = Some(state.draft_ui_scale);
                }
                if ui
                    .small_button("Scale +")
                    .on_hover_text("Zoom in overall app scale")
                    .clicked()
                {
                    let next = clamp_ui_scale(((input.ui_scale + 0.05) * 20.0).round() / 20.0);
                    state.draft_ui_scale = next;
                    actions.new_ui_scale = Some(next);
                }
                if (input.ui_scale - 1.0).abs() > 0.005 && ui.small_button("Reset Scale").clicked()
                {
                    state.draft_ui_scale = 1.0;
                    actions.new_ui_scale = Some(1.0);
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (label, val) in [
                    ("85%", 0.85f32),
                    ("100%", 1.00),
                    ("125%", 1.25),
                    ("150%", 1.50),
                    ("200%", 2.00),
                ] {
                    let active = (input.ui_scale - val).abs() < 0.02;
                    if ui.selectable_label(active, label).clicked() {
                        state.draft_ui_scale = val;
                        actions.new_ui_scale = Some(val);
                    }
                }
            });

            ui.add_space(10.0);

            // Live Typography & Theme Preview
            Frame::new()
                .fill(p.well_bg)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.small(RichText::new("LIVE PREVIEW").strong().color(p.text_muted));
                        status_pill(ui, p, "active", StatusTone::Success);
                        status_pill(ui, p, "degraded", StatusTone::Warning);
                        badge_chip(ui, p, "Sample Badge", StatusTone::Accent);
                    });
                    ui.add_space(4.0);
                    ui.heading("System Overview — web-prod-01");
                    ui.add(
                        egui::Label::new(
                            "42 systemd services healthy · 12.4 GiB / 32.0 GiB RAM · Load 0.42",
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("$ systemctl status cockpit.socket --no-pager")
                                .monospace()
                                .color(p.accent),
                        )
                        .wrap(),
                    );
                });
        },
    );
    if reset_sizes_clicked {
        state.draft_ui_scale = 1.0;
        actions.new_text_scale = Some(1.0);
        actions.new_ui_scale = Some(1.0);
        actions.new_terminal_font_size = Some(13.5);
    }
}

fn theme_swatch_card(
    ui: &mut Ui,
    palette: &CockpitPalette,
    theme_id: ThemeId,
    selected: bool,
    width: f32,
) -> egui::Response {
    let preview = CockpitPalette::for_theme(theme_id, palette.text_scale);
    let card_id = ui.make_persistent_id(("theme_swatch_card", theme_id.label()));
    let was_hovered = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(card_id))
        .unwrap_or(false);

    let bg = if selected {
        palette.accent_tint
    } else if was_hovered {
        palette.card_elevated
    } else {
        palette.well_bg
    };
    let border = if selected {
        Stroke::new(1.6, palette.accent)
    } else if was_hovered {
        Stroke::new(1.0, palette.accent.linear_multiply(0.75))
    } else {
        Stroke::new(1.0, palette.border)
    };

    let frame_resp = Frame::new()
        .fill(bg)
        .stroke(border)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                let inner_w = (width - 16.0).max(100.0);
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);

                // Miniature theme preview strip
                let (strip_rect, _) =
                    ui.allocate_exact_size(Vec2::new(inner_w, 20.0), Sense::hover());
                let painter = ui.painter();
                painter.rect(
                    strip_rect,
                    4.0,
                    preview.canvas_bg,
                    Stroke::new(1.0, preview.border_strong),
                    StrokeKind::Inside,
                );

                // Mini masthead + sidebar + card + accent chips inside preview strip
                let mast_rect = Rect::from_min_size(
                    strip_rect.min + Vec2::splat(1.0),
                    Vec2::new((strip_rect.width() - 2.0).max(1.0), 5.0),
                );
                painter.rect_filled(mast_rect, 2.0, preview.masthead_bg);

                let card_rect = Rect::from_min_size(
                    Pos2::new(strip_rect.left() + 14.0, strip_rect.top() + 7.5),
                    Vec2::new((strip_rect.width() - 18.0).max(8.0), 10.0),
                );
                painter.rect_filled(card_rect, 2.0, preview.card_bg);

                let swatches = [
                    preview.accent,
                    preview.success,
                    preview.warning,
                    preview.danger,
                ];
                for (idx, col) in swatches.iter().enumerate() {
                    let cx = card_rect.right() - 6.0 - (idx as f32) * 9.5;
                    if cx > card_rect.left() + 4.0 {
                        painter.circle_filled(Pos2::new(cx, card_rect.center().y), 3.2, *col);
                    }
                }

                ui.add_space(5.0);
                let title_galley = egui::WidgetText::from(
                    RichText::new(theme_id.label())
                        .size(palette.pt(12.5))
                        .strong()
                        .color(palette.text_primary),
                )
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    inner_w,
                    egui::TextStyle::Body,
                );
                let title_h = title_galley.size().y.max(15.0);
                let (title_rect, _) =
                    ui.allocate_exact_size(Vec2::new(inner_w, title_h), Sense::hover());
                ui.painter()
                    .galley(title_rect.min, title_galley, palette.text_primary);

                let meta = format!("{} · {}", theme_id.mode().label(), theme_id.source_tag());
                let meta_color = if selected {
                    palette.accent
                } else {
                    palette.text_muted
                };
                let meta_galley = egui::WidgetText::from(
                    RichText::new(meta).size(palette.pt(10.5)).color(meta_color),
                )
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    inner_w,
                    egui::TextStyle::Small,
                );
                let meta_h = meta_galley.size().y.max(13.0);
                let (meta_rect, _) =
                    ui.allocate_exact_size(Vec2::new(inner_w, meta_h), Sense::hover());
                ui.painter().galley(meta_rect.min, meta_galley, meta_color);
            });
        });

    let rect = frame_resp.response.rect;
    let resp = ui.interact(rect, card_id, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), theme_id.label())
    });
    let hovered = resp.hovered();
    ui.ctx().data_mut(|d| d.insert_temp(card_id, hovered));
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

fn render_workspace_tab(ui: &mut Ui, input: &SettingsInput<'_>, actions: &mut SettingsActions) {
    let p = input.palette;

    cockpit_card(
        ui,
        p,
        "Workspace & Startup",
        |_| {},
        |ui| {
            let mut sidebar_open = input.sidebar_open;
            if ui
                .checkbox(&mut sidebar_open, "Show navigation sidebar")
                .changed()
            {
                actions.new_sidebar_open = Some(sidebar_open);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "You can also collapse or expand the rail from the masthead button.",
                    )
                    .size(p.pt(11.5))
                    .color(p.text_muted),
                )
                .wrap(),
            );

            ui.add_space(8.0);

            let mut restore_on_startup = input.restore_on_startup;
            if ui
                .checkbox(
                    &mut restore_on_startup,
                    "Remember & reconnect open hosts on startup",
                )
                .changed()
            {
                actions.new_restore_on_startup = Some(restore_on_startup);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Automatically reopens previously connected host tabs when launching without a CLI URI.",
                    )
                    .size(p.pt(11.5))
                    .color(p.text_muted),
                )
                .wrap(),
            );
        },
    );

    ui.add_space(10.0);

    cockpit_card(
        ui,
        p,
        "Preferences Storage & Reset",
        |_| {},
        |ui| {
            let prefs_loc = preferences_file_path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "System config directory unavailable".to_owned());
            Grid::new("settings_storage_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    kv_row(ui, p, "Preferences File", &prefs_loc, true);
                });
            ui.add_space(8.0);
            if ui.button("Reset Appearance to Defaults").clicked() {
                actions.reset_appearance = true;
            }
        },
    );
}

fn render_updates_tab(ui: &mut Ui, input: &SettingsInput<'_>, actions: &mut SettingsActions) {
    let p = input.palette;

    cockpit_card(
        ui,
        p,
        "Version & Build",
        |ui| {
            badge_chip(ui, p, input.install_target.label(), StatusTone::Neutral);
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                draw_cockpit360_logo(ui, 34.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.strong(format!("Cockpit 360 v{CURRENT_VERSION}"));
                    ui.label(
                        RichText::new("Independent native desktop client for Linux Cockpit")
                            .size(p.pt(12.0))
                            .color(p.text_secondary),
                    );
                });
            });
            ui.add_space(8.0);
            paint_hairline(ui, p.border);
            ui.add_space(8.0);

            let platform = format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH);
            #[cfg(not(feature = "store"))]
            let asset = expected_asset_name().unwrap_or("Source build");
            let repo = configured_repo();

            Grid::new("settings_version_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    kv_row(
                        ui,
                        p,
                        "Installed Version",
                        &format!("v{CURRENT_VERSION}"),
                        true,
                    );
                    kv_row(ui, p, "Install Mode", input.install_target.label(), false);
                    kv_row(ui, p, "Platform", &platform, true);
                    #[cfg(not(feature = "store"))]
                    kv_row(ui, p, "Release Archive", asset, true);
                    kv_row(ui, p, "Repository", &repo, true);
                    match input.install_target {
                        InstallTarget::StandaloneBinary { exe_path } => {
                            kv_row(ui, p, "Executable", &exe_path.display().to_string(), true);
                        }
                        InstallTarget::MacAppBundle { app_dir } => {
                            kv_row(ui, p, "App Bundle", &app_dir.display().to_string(), true);
                        }
                        _ => {}
                    }
                });

            ui.add_space(8.0);
            if ui.button("Copy Version Info").clicked() {
                ui.ctx().copy_text(format!(
                    "Cockpit 360 v{CURRENT_VERSION} ({platform}, {})",
                    input.install_target.label()
                ));
            }
        },
    );

    ui.add_space(10.0);

    #[cfg(feature = "store")]
    {
        let _ = actions;
        cockpit_card(
            ui,
            p,
            "Microsoft Store Updates",
            |ui| {
                status_pill(ui, p, "Store Managed", StatusTone::Info);
            },
            |ui| {
                ui.label("Updates are delivered automatically through the Microsoft Store.");
            },
        );
    }

    #[cfg(not(feature = "store"))]
    render_github_updates_card(ui, input, actions);
}

#[cfg(not(feature = "store"))]
fn render_github_updates_card(
    ui: &mut Ui,
    input: &SettingsInput<'_>,
    actions: &mut SettingsActions,
) {
    let p = input.palette;
    cockpit_card(
        ui,
        p,
        "Cockpit 360 Updates",
        |ui| {
            let (lbl, tone) = match input.app_update_status {
                AppUpdateStatus::Idle => ("Idle", StatusTone::Neutral),
                AppUpdateStatus::Checking => ("Checking", StatusTone::Info),
                AppUpdateStatus::UpToDate { .. } => ("Up to date", StatusTone::Success),
                AppUpdateStatus::Available(_) => ("Update available", StatusTone::Accent),
                AppUpdateStatus::Downloading { .. } => ("Installing", StatusTone::Info),
                AppUpdateStatus::Installed { .. } => ("Restart required", StatusTone::Success),
                AppUpdateStatus::Error(_) => ("Error", StatusTone::Danger),
            };
            status_pill(ui, p, lbl, tone);
        },
        |ui| {
            let mut auto_check = input.auto_check_updates;
            if ui
                .checkbox(
                    &mut auto_check,
                    "Check for updates automatically on startup",
                )
                .changed()
            {
                actions.new_auto_check_updates = Some(auto_check);
            }
            ui.add_space(6.0);
            paint_hairline(ui, p.border);
            ui.add_space(8.0);

            match input.app_update_status {
                AppUpdateStatus::Idle => {
                    ui.label("Click Check Now to query GitHub Releases for a newer version.");
                }
                AppUpdateStatus::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking GitHub Releases...");
                    });
                }
                AppUpdateStatus::UpToDate { checked_version } => {
                    ui.colored_label(
                        p.success,
                        format!("Cockpit 360 is up to date (latest release: v{checked_version})."),
                    );
                }
                AppUpdateStatus::Available(rel) => {
                    ui.colored_label(
                        p.accent,
                        format!(
                            "Update available: v{} (installed: v{CURRENT_VERSION})",
                            rel.version
                        ),
                    );
                    if !rel.notes.trim().is_empty() {
                        ui.add_space(6.0);
                        Frame::new()
                            .fill(p.well_bg)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(6.0)
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ScrollArea::vertical()
                                    .id_salt("settings_update_notes")
                                    .max_height(140.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(rel.notes.trim())
                                                    .size(p.pt(11.5))
                                                    .color(p.text_secondary),
                                            )
                                            .wrap(),
                                        );
                                    });
                            });
                    }
                    ui.add_space(8.0);
                    match input.install_target {
                        InstallTarget::MicrosoftStoreManaged => {
                            ui.label("This copy is managed by the Microsoft Store and updates automatically through the Store.");
                        }
                        InstallTarget::ManualOnly { reason } => {
                            ui.colored_label(p.warning, reason);
                        }
                        _ => {}
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if input.install_target.can_self_update()
                            && rel.asset_url.is_some()
                            && primary_button(
                                ui,
                                p,
                                &format!("Download & Install v{}", rel.version),
                            )
                            .clicked()
                        {
                            actions.install_update = Some(rel.clone());
                        }
                        let url = if rel.html_url.is_empty() {
                            releases_page_url()
                        } else {
                            rel.html_url.clone()
                        };
                        if ui.button("Open Release Page").clicked() {
                            let _ = crate::plugins::open_url_in_browser(&url, false);
                        }
                        if cfg!(target_os = "macos") && ui.button("Copy curl Command").clicked() {
                            ui.ctx().copy_text(mac_curl_install_command());
                        }
                    });
                }
                AppUpdateStatus::Downloading { version } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!(
                            "Downloading, verifying SHA-256, and installing v{version}..."
                        ));
                    });
                }
                AppUpdateStatus::Installed { version, .. } => {
                    ui.colored_label(
                        p.success,
                        format!(
                            "Installed Cockpit 360 v{version}. Restart to use the new version."
                        ),
                    );
                    ui.add_space(8.0);
                    if primary_button(ui, p, "Restart Cockpit 360").clicked() {
                        actions.relaunch_app = true;
                    }
                }
                AppUpdateStatus::Error(err) => {
                    ui.add(egui::Label::new(RichText::new(err).color(p.danger)).wrap());
                    if cfg!(target_os = "macos") {
                        ui.add_space(6.0);
                        if ui.button("Copy curl Update Command").clicked() {
                            ui.ctx().copy_text(mac_curl_install_command());
                        }
                    }
                }
            }

            ui.add_space(10.0);
            paint_hairline(ui, p.border);
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let busy = matches!(
                    input.app_update_status,
                    AppUpdateStatus::Checking | AppUpdateStatus::Downloading { .. }
                );
                if !busy && ui.button("Check Now").clicked() {
                    actions.check_updates_now = true;
                }
                if ui.button("Releases Page").clicked() {
                    let _ = crate::plugins::open_url_in_browser(&releases_page_url(), false);
                }
            });
        },
    );
}
