use std::cell::Cell;

use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout, Margin, Pos2, Rect,
    Response, RichText, Sense, Shape, Sides, Stroke, StrokeKind, TextWrapMode, Ui, UiBuilder, Vec2,
};

use crate::theme::{CockpitPalette, StatusTone};

/// Crisp vector icon identifiers rendered natively with `egui::Painter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavIcon {
    Overview,
    Metrics,
    Services,
    Logs,
    Storage,
    Network,
    Accounts,
    Updates,
    Terminal,
    Files,
    Plugins,
}

/// Draws the Cockpit 360 orbital dial vector logo (matching the application icon).
pub fn draw_cockpit360_logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let center = rect.center();

    // Rounded dark slate tile with subtle teal rim matching `deploy/mac/icon_gen.py`
    let tile_rect = Rect::from_center_size(center, Vec2::splat(size * 0.92));
    p.rect(
        tile_rect,
        size * 0.22,
        Color32::from_rgb(23, 28, 33),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(59, 196, 182, 92)),
        StrokeKind::Inside,
    );

    let add_arc = |radius: f32, start_ang: f32, end_ang: f32, stroke: Stroke| {
        const STEPS: usize = 28;
        let pts: Vec<Pos2> = (0..=STEPS)
            .map(|i| {
                let t = i as f32 / STEPS as f32;
                let a = start_ang + (end_ang - start_ang) * t;
                Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, stroke));
    };

    let pi = std::f32::consts::PI;
    // Outer teal 360 orbital arc
    let outer_c = -pi * 0.25;
    let outer_span = pi * 0.72;
    add_arc(
        size * 0.31,
        outer_c - outer_span,
        outer_c + outer_span,
        Stroke::new((size * 0.088).max(1.8), Color32::from_rgb(59, 196, 182)),
    );

    // Inner frost-white orbital arc
    let mid_c = pi * 0.75;
    let mid_span = pi * 0.62;
    add_arc(
        size * 0.195,
        mid_c - mid_span,
        mid_c + mid_span,
        Stroke::new(
            (size * 0.074).max(1.5),
            Color32::from_rgba_unmultiplied(240, 245, 248, 238),
        ),
    );

    // Central teal core dot
    p.circle_filled(
        center,
        (size * 0.076).max(1.8),
        Color32::from_rgb(59, 196, 182),
    );
}

/// Draws the Ebbwater/Cockpit360 twin-parallelogram Driftmark vector logo.
pub fn draw_driftmark_logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let s = size / 96.0;
    let map = |x: f32, y: f32| Pos2::new(rect.left() + x * s, rect.top() + y * s);

    // Top frost slab: (0,0)-(34,0)-(67.6,52)-(33.6,52)
    p.add(Shape::convex_polygon(
        vec![
            map(0.0, 4.0),
            map(34.0, 4.0),
            map(67.6, 54.0),
            map(33.6, 54.0),
        ],
        Color32::from_rgb(245, 247, 248),
        Stroke::NONE,
    ));

    // Bottom teal-bright slab: (38.8,60)-(72.8,60)-(96,96)-(62,96)
    p.add(Shape::convex_polygon(
        vec![
            map(38.8, 60.0),
            map(72.8, 60.0),
            map(96.0, 94.0),
            map(62.0, 94.0),
        ],
        Color32::from_rgb(59, 196, 182),
        Stroke::NONE,
    ));
}

/// Draws a 14x14 vector navigation icon using `Painter`.
pub fn draw_nav_icon(ui: &mut Ui, icon: NavIcon, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
    let p = ui.painter();
    let st = Stroke::new(1.4, color);
    let r = rect.shrink(1.5);

    match icon {
        NavIcon::Overview => {
            let mid = r.center();
            let gap = 1.5;
            p.rect_stroke(
                Rect::from_min_max(r.min, Pos2::new(mid.x - gap, mid.y - gap)),
                1.5,
                st,
                StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(
                    Pos2::new(mid.x + gap, r.top()),
                    Pos2::new(r.right(), mid.y - gap),
                ),
                1.5,
                st,
                StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(
                    Pos2::new(r.left(), mid.y + gap),
                    Pos2::new(mid.x - gap, r.bottom()),
                ),
                1.5,
                st,
                StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(Pos2::new(mid.x + gap, mid.y + gap), r.max),
                1.5,
                st,
                StrokeKind::Middle,
            );
        }
        NavIcon::Metrics => {
            let pts = vec![
                Pos2::new(r.left(), r.bottom() - 2.0),
                Pos2::new(r.left() + r.width() * 0.28, r.center().y),
                Pos2::new(r.left() + r.width() * 0.52, r.bottom() - 3.5),
                Pos2::new(r.left() + r.width() * 0.78, r.top() + 2.0),
                Pos2::new(r.right(), r.top() + 3.5),
            ];
            p.add(Shape::line(pts, st));
        }
        NavIcon::Services => {
            p.circle_stroke(r.center(), r.width() * 0.34, st);
            p.circle_filled(r.center(), 1.6, color);
            for i in 0..4 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_2;
                let dir = Vec2::new(a.cos(), a.sin());
                p.line_segment(
                    [
                        r.center() + dir * (r.width() * 0.34),
                        r.center() + dir * (r.width() * 0.5),
                    ],
                    st,
                );
            }
        }
        NavIcon::Logs => {
            p.rect_stroke(r, 2.0, st, StrokeKind::Middle);
            for f in [0.3, 0.52, 0.74] {
                let y = r.top() + r.height() * f;
                p.line_segment(
                    [Pos2::new(r.left() + 2.5, y), Pos2::new(r.right() - 2.5, y)],
                    st,
                );
            }
        }
        NavIcon::Storage => {
            let top_h = r.height() * 0.45;
            let r1 = Rect::from_min_size(r.min, Vec2::new(r.width(), top_h));
            let r2 = Rect::from_min_size(
                Pos2::new(r.left(), r.bottom() - top_h),
                Vec2::new(r.width(), top_h),
            );
            p.rect_stroke(r1, 2.0, st, StrokeKind::Middle);
            p.rect_stroke(r2, 2.0, st, StrokeKind::Middle);
            p.circle_filled(Pos2::new(r1.right() - 3.0, r1.center().y), 1.1, color);
            p.circle_filled(Pos2::new(r2.right() - 3.0, r2.center().y), 1.1, color);
        }
        NavIcon::Network => {
            let top = Pos2::new(r.center().x, r.top() + 2.0);
            let bl = Pos2::new(r.left() + 2.0, r.bottom() - 2.0);
            let br = Pos2::new(r.right() - 2.0, r.bottom() - 2.0);
            p.line_segment([top, bl], st);
            p.line_segment([top, br], st);
            p.line_segment([bl, br], st);
            for pt in [top, bl, br] {
                p.circle_filled(pt, 2.0, color);
            }
        }
        NavIcon::Accounts => {
            p.circle_stroke(Pos2::new(r.center().x, r.top() + 3.8), 2.8, st);
            p.line_segment(
                [
                    Pos2::new(r.left() + 1.5, r.bottom() - 1.0),
                    Pos2::new(r.left() + 3.2, r.center().y + 1.8),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(r.left() + 3.2, r.center().y + 1.8),
                    Pos2::new(r.right() - 3.2, r.center().y + 1.8),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(r.right() - 3.2, r.center().y + 1.8),
                    Pos2::new(r.right() - 1.5, r.bottom() - 1.0),
                ],
                st,
            );
        }
        NavIcon::Updates => {
            p.circle_stroke(r.center(), r.width() * 0.44, st);
            let cx = r.center().x;
            p.line_segment(
                [
                    Pos2::new(cx, r.top() + 3.5),
                    Pos2::new(cx, r.bottom() - 3.5),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(cx - 2.8, r.bottom() - 6.0),
                    Pos2::new(cx, r.bottom() - 3.2),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(cx + 2.8, r.bottom() - 6.0),
                    Pos2::new(cx, r.bottom() - 3.2),
                ],
                st,
            );
        }
        NavIcon::Terminal => {
            p.rect_stroke(r, 2.0, st, StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(r.left() + 3.0, r.top() + 4.0),
                    Pos2::new(r.left() + 5.8, r.center().y),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(r.left() + 5.8, r.center().y),
                    Pos2::new(r.left() + 3.0, r.bottom() - 4.0),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(r.left() + 7.2, r.bottom() - 3.5),
                    Pos2::new(r.right() - 2.5, r.bottom() - 3.5),
                ],
                st,
            );
        }
        NavIcon::Files => {
            let top_tab = Pos2::new(r.left() + r.width() * 0.45, r.top() + 1.0);
            let pts = vec![
                Pos2::new(r.left(), r.top() + 1.0),
                top_tab,
                Pos2::new(r.left() + r.width() * 0.56, r.top() + 3.2),
                Pos2::new(r.right(), r.top() + 3.2),
                r.right_bottom(),
                r.left_bottom(),
                Pos2::new(r.left(), r.top() + 1.0),
            ];
            p.add(Shape::line(pts, st));
        }
        NavIcon::Plugins => {
            p.rect_stroke(r.shrink(0.5), 2.5, st, StrokeKind::Middle);
            p.circle_filled(Pos2::new(r.center().x - 2.5, r.center().y), 1.4, color);
            p.circle_filled(Pos2::new(r.center().x + 2.5, r.center().y), 1.4, color);
        }
    }
}

pub fn draw_status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 12.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// Renders a high-contrast sidebar-toggle icon button in the dark masthead, ensuring
/// consistent visibility across Windows, macOS, and Linux in both Dark and Light themes.
pub fn sidebar_toggle_button(ui: &mut Ui, palette: &CockpitPalette, open: bool) -> Response {
    let size = Vec2::new(28.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let acc_label = if open { "Hide Nav" } else { "Show Nav" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), acc_label));

    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let bg = if resp.is_pointer_button_down_on() {
        palette.accent_tint
    } else if resp.hovered() {
        palette.masthead_surface_hover
    } else {
        palette.masthead_surface
    };
    let border = if resp.hovered() || resp.has_focus() {
        Stroke::new(1.2, palette.accent)
    } else {
        Stroke::new(1.0, palette.masthead_border)
    };
    let fg = palette.masthead_text;

    let p = ui.painter();
    p.rect(rect, 5.0, bg, border, StrokeKind::Inside);

    // Sidebar layout icon (outer rounded frame + left rail divider + direction chevron)
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::new(16.0, 12.0));
    let div_x = (icon_rect.left() + 5.5).round();
    if open {
        let rail_rect = Rect::from_min_max(
            icon_rect.min + Vec2::splat(1.0),
            Pos2::new(div_x, icon_rect.bottom() - 1.0),
        );
        p.rect_filled(rail_rect, 1.0, palette.accent.linear_multiply(0.85));
    }
    p.rect_stroke(icon_rect, 2.0, Stroke::new(1.3, fg), StrokeKind::Middle);
    p.line_segment(
        [
            Pos2::new(div_x, icon_rect.top() + 1.0),
            Pos2::new(div_x, icon_rect.bottom() - 1.0),
        ],
        Stroke::new(1.3, fg),
    );

    // Small chevron inside the right pane area indicating collapse (left) vs expand (right)
    let chev_x = (div_x + icon_rect.right()) * 0.5 + 0.5;
    let chev_y = icon_rect.center().y;
    let chev_st = Stroke::new(1.3, fg);
    if open {
        p.line_segment(
            [
                Pos2::new(chev_x + 1.4, chev_y - 2.4),
                Pos2::new(chev_x - 1.2, chev_y),
            ],
            chev_st,
        );
        p.line_segment(
            [
                Pos2::new(chev_x - 1.2, chev_y),
                Pos2::new(chev_x + 1.4, chev_y + 2.4),
            ],
            chev_st,
        );
    } else {
        p.line_segment(
            [
                Pos2::new(chev_x - 1.2, chev_y - 2.4),
                Pos2::new(chev_x + 1.4, chev_y),
            ],
            chev_st,
        );
        p.line_segment(
            [
                Pos2::new(chev_x + 1.4, chev_y),
                Pos2::new(chev_x - 1.2, chev_y + 2.4),
            ],
            chev_st,
        );
    }

    let tip = if open {
        "Hide navigation sidebar"
    } else {
        "Show navigation sidebar"
    };
    resp.on_hover_text(tip)
}

/// Returns a standard rounded Cockpit card frame.
pub fn card_frame(palette: &CockpitPalette) -> Frame {
    Frame::new()
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
}

thread_local! {
    static CARD_TARGET_MIN_HEIGHT: Cell<Option<f32>> = const { Cell::new(None) };
    static CARD_NATURAL_HEIGHT: Cell<Option<f32>> = const { Cell::new(None) };
}

/// Configuration for [`responsive_split`], a resizable two-pane module container that
/// automatically stacks vertically when available width drops below `breakpoint`.
#[derive(Debug, Clone, Copy)]
pub struct SplitConfig<'a> {
    pub id_salt: &'a str,
    pub breakpoint: f32,
    pub default_fraction: f32,
    pub min_left: f32,
    pub min_right: f32,
    pub match_heights: bool,
}

impl<'a> SplitConfig<'a> {
    pub fn new(id_salt: &'a str) -> Self {
        Self {
            id_salt,
            breakpoint: 720.0,
            default_fraction: 0.5,
            min_left: 220.0,
            min_right: 220.0,
            match_heights: false,
        }
    }

    pub fn breakpoint(mut self, breakpoint: f32) -> Self {
        self.breakpoint = breakpoint;
        self
    }

    pub fn default_fraction(mut self, frac: f32) -> Self {
        self.default_fraction = frac.clamp(0.15, 0.85);
        self
    }

    pub fn min_widths(mut self, min_left: f32, min_right: f32) -> Self {
        self.min_left = min_left;
        self.min_right = min_right;
        self
    }

    pub fn match_heights(mut self, match_heights: bool) -> Self {
        self.match_heights = match_heights;
        self
    }
}

/// Renders pane `0` and pane `1` side-by-side with a draggable resize splitter when
/// `ui.available_width() >= cfg.breakpoint` (and wide enough for both minimum pane widths),
/// or stacks them vertically when narrower. Both panes are strictly width-bounded so inner
/// tables or long labels cannot overflow into sibling modules.
pub fn responsive_split(
    ui: &mut Ui,
    cfg: SplitConfig<'_>,
    mut render_pane: impl FnMut(&mut Ui, usize),
) {
    const SPLITTER_W: f32 = 10.0;

    let avail_rect = ui.available_rect_before_wrap();
    let avail_w = avail_rect.width().max(1.0);
    let side_by_side =
        avail_w >= cfg.breakpoint && avail_w >= cfg.min_left + cfg.min_right + SPLITTER_W;

    if !side_by_side {
        ui.scope(|ui| {
            ui.set_max_width(avail_w);
            render_pane(ui, 0);
        });
        ui.add_space(10.0);
        ui.scope(|ui| {
            ui.set_max_width(avail_w);
            render_pane(ui, 1);
        });
        return;
    }

    let state_id = ui.make_persistent_id(("cockpit_split", cfg.id_salt));
    let height_id = state_id.with("nat_heights");

    let stored_frac = ui
        .ctx()
        .data_mut(|d| d.get_persisted::<f32>(state_id))
        .unwrap_or(cfg.default_fraction);

    let usable_w = (avail_w - SPLITTER_W).max(cfg.min_left + cfg.min_right);
    let max_left = (usable_w - cfg.min_right).max(cfg.min_left);
    let left_w = (usable_w * stored_frac).clamp(cfg.min_left, max_left);
    let right_w = (usable_w - left_w).max(cfg.min_right);

    let prev_right_h = if cfg.match_heights {
        ui.ctx()
            .data_mut(|d| d.get_temp::<f32>(height_id))
            .unwrap_or(0.0)
    } else {
        0.0
    };

    let pane_bottom = avail_rect.bottom().max(avail_rect.top() + 1.0);
    let left_rect = Rect::from_min_max(
        avail_rect.min,
        Pos2::new(avail_rect.min.x + left_w, pane_bottom),
    );
    let right_rect = Rect::from_min_max(
        Pos2::new(avail_rect.min.x + left_w + SPLITTER_W, avail_rect.min.y),
        Pos2::new(
            avail_rect.min.x + left_w + SPLITTER_W + right_w,
            pane_bottom,
        ),
    );

    // Pane 0 (left)
    CARD_TARGET_MIN_HEIGHT.set(if cfg.match_heights && prev_right_h > 0.0 {
        Some(prev_right_h)
    } else {
        None
    });
    CARD_NATURAL_HEIGHT.set(None);
    let mut left_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    let left_clip = left_ui.clip_rect().intersect(Rect::from_min_max(
        Pos2::new(left_rect.min.x - 1.0, f32::NEG_INFINITY),
        Pos2::new(left_rect.max.x + 1.0, f32::INFINITY),
    ));
    left_ui.set_clip_rect(left_clip);
    render_pane(&mut left_ui, 0);
    CARD_TARGET_MIN_HEIGHT.set(None);
    let left_used_h = left_ui.min_rect().height();
    let left_natural_h = CARD_NATURAL_HEIGHT.take().unwrap_or(left_used_h);

    // Pane 1 (right)
    CARD_TARGET_MIN_HEIGHT.set(if cfg.match_heights {
        Some(left_natural_h)
    } else {
        None
    });
    CARD_NATURAL_HEIGHT.set(None);
    let mut right_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    let right_clip = right_ui.clip_rect().intersect(Rect::from_min_max(
        Pos2::new(right_rect.min.x - 1.0, f32::NEG_INFINITY),
        Pos2::new(right_rect.max.x + 1.0, f32::INFINITY),
    ));
    right_ui.set_clip_rect(right_clip);
    render_pane(&mut right_ui, 1);
    CARD_TARGET_MIN_HEIGHT.set(None);
    let right_used_h = right_ui.min_rect().height();
    let right_natural_h = CARD_NATURAL_HEIGHT.take().unwrap_or(right_used_h);

    if cfg.match_heights {
        ui.ctx()
            .data_mut(|d| d.insert_temp(height_id, right_natural_h));
    }

    let row_h = left_used_h.max(right_used_h).max(24.0);

    // Interactive vertical splitter handle between panes (drag, keyboard arrows/Home/End/Enter,
    // double-click to reset).
    let split_rect = Rect::from_min_size(
        Pos2::new(avail_rect.min.x + left_w, avail_rect.min.y),
        Vec2::new(SPLITTER_W, row_h),
    );
    let mut split_resp = ui.interact(split_rect, state_id.with("handle"), Sense::click_and_drag());
    let has_focus = split_resp.has_focus();
    let active = split_resp.hovered() || split_resp.dragged() || has_focus;
    if active {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }

    let line_color = if active {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals()
            .widgets
            .noninteractive
            .bg_stroke
            .color
            .linear_multiply(0.75)
    };
    let cx = split_rect.center().x;
    let cy = split_rect.center().y;
    let p = ui.painter();
    if has_focus {
        p.rect_stroke(
            split_rect.shrink(1.0),
            3.0,
            Stroke::new(1.5, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    }
    p.line_segment(
        [
            Pos2::new(cx, split_rect.top() + 6.0),
            Pos2::new(cx, split_rect.bottom() - 6.0),
        ],
        Stroke::new(if active { 2.0 } else { 1.0 }, line_color),
    );
    for dy in [-6.0f32, 0.0, 6.0] {
        p.circle_filled(
            Pos2::new(cx, cy + dy),
            if active { 1.8 } else { 1.2 },
            line_color,
        );
    }

    let min_frac = (cfg.min_left / usable_w).clamp(0.15, 0.85);
    let max_frac = (max_left / usable_w).clamp(min_frac, 0.85);
    let mut updated_frac: Option<f32> = None;

    if split_resp.clicked() {
        split_resp.request_focus();
    }

    if split_resp.double_clicked() {
        updated_frac = Some(cfg.default_fraction.clamp(min_frac, max_frac));
    } else if split_resp.dragged() {
        let new_left = (left_w + split_resp.drag_delta().x).clamp(cfg.min_left, max_left);
        updated_frac = Some((new_left / usable_w).clamp(min_frac, max_frac));
    }

    const KEY_STEP: f32 = 0.05;
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                split_resp.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowLeft) {
                updated_frac = Some((stored_frac - KEY_STEP).clamp(min_frac, max_frac));
            } else if i.key_pressed(egui::Key::ArrowRight) {
                updated_frac = Some((stored_frac + KEY_STEP).clamp(min_frac, max_frac));
            } else if i.key_pressed(egui::Key::Home) {
                updated_frac = Some(min_frac);
            } else if i.key_pressed(egui::Key::End) {
                updated_frac = Some(max_frac);
            } else if i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space) {
                updated_frac = Some(cfg.default_fraction.clamp(min_frac, max_frac));
            }
        });
    }

    ui.input_mut(|i| {
        i.consume_accesskit_action_requests(split_resp.id, |request| {
            use egui::accesskit::{Action, ActionData};
            match request.action {
                Action::Increment => {
                    updated_frac = Some((stored_frac + KEY_STEP).clamp(min_frac, max_frac));
                    true
                }
                Action::Decrement => {
                    updated_frac = Some((stored_frac - KEY_STEP).clamp(min_frac, max_frac));
                    true
                }
                Action::SetValue => match request.data {
                    Some(ActionData::NumericValue(pct)) => {
                        updated_frac = Some(((pct as f32) / 100.0).clamp(min_frac, max_frac));
                        true
                    }
                    _ => false,
                },
                _ => false,
            }
        });
    });

    let effective_frac = if let Some(new_frac) = updated_frac {
        ui.ctx()
            .data_mut(|d| d.insert_persisted(state_id, new_frac));
        split_resp.mark_changed();
        new_frac
    } else {
        stored_frac
    };
    let split_pct = ((effective_frac * 100.0).clamp(min_frac * 100.0, max_frac * 100.0)).round();

    split_resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(
            egui::Role::Splitter,
            split_resp.enabled(),
            "Pane resize handle",
        );
        info.value = Some(f64::from(split_pct));
        info
    });
    ui.ctx().accesskit_node_builder(split_resp.id, |node| {
        use egui::accesskit::{Action, Orientation};
        node.set_orientation(Orientation::Vertical);
        node.set_min_numeric_value(f64::from((min_frac * 100.0).round()));
        node.set_max_numeric_value(f64::from((max_frac * 100.0).round()));
        node.set_numeric_value_step(f64::from((KEY_STEP * 100.0).round()));
        node.add_action(Action::SetValue);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
    });

    let total_rect = Rect::from_min_size(avail_rect.min, Vec2::new(avail_w, row_h));
    ui.advance_cursor_after_rect(total_rect);
}

/// Renders pane `0` and pane `1` side-by-side when `ui.available_width() >= breakpoint`,
/// otherwise stacks them vertically so modules never crush or clip on narrow windows.
pub fn responsive_pair(ui: &mut Ui, breakpoint: f32, render_pane: impl FnMut(&mut Ui, usize)) {
    let salt_id: Id = ui.next_auto_id();
    let salt_str = format!("pair_{:x}", salt_id.value());
    responsive_split(
        ui,
        SplitConfig::new(&salt_str).breakpoint(breakpoint),
        render_pane,
    );
}

/// Wraps wide multi-column tables in a horizontal scroll area so columns and trailing
/// action buttons stay reachable when a card or window narrows.
pub fn hscroll_table<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::ScrollArea::horizontal()
        .id_salt(id_salt)
        .auto_shrink([false, true])
        .show(ui, body)
        .inner
}

/// Runs `content` directly when `wide` (inner panes manage their own scrolling), or wraps
/// stacked panes inside an outer vertical `ScrollArea` when the viewport is narrow.
pub fn wide_or_vscroll(
    ui: &mut Ui,
    wide: bool,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    content: impl FnOnce(&mut Ui),
) {
    if wide {
        content(ui);
    } else {
        egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .auto_shrink([false, false])
            .show(ui, content);
    }
}

/// Renders a PatternFly-style Cockpit card with a header bar and body.
pub fn cockpit_card<R>(
    ui: &mut Ui,
    palette: &CockpitPalette,
    title: &str,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let target_outer_h = CARD_TARGET_MIN_HEIGHT.take();
    let max_outer_w = ui.available_width().max(1.0);
    let mut natural_outer_h = 0.0f32;

    let frame_resp = card_frame(palette).show(ui, |ui| {
        let avail_w = ui
            .available_width()
            .min((max_outer_w - 28.0).max(1.0))
            .max(1.0);
        ui.set_min_width(avail_w);
        ui.set_max_width(avail_w);
        if avail_w < 410.0 {
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(palette.pt(14.5))
                        .strong()
                        .color(palette.text_primary),
                )
                .wrap(),
            );
            ui.horizontal_wrapped(header_right);
        } else {
            Sides::new()
                .shrink_left()
                .wrap_mode(TextWrapMode::Wrap)
                .show(
                    ui,
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .size(palette.pt(14.5))
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .wrap(),
                        );
                    },
                    |ui| {
                        header_right(ui);
                    },
                );
        }
        ui.add_space(4.0);
        paint_hairline(ui, palette.border);
        ui.add_space(8.0);
        let res = body(ui);
        let natural_inner_h = ui.min_rect().height();
        natural_outer_h = natural_inner_h + 28.0;
        if let Some(target_h) = target_outer_h {
            let min_inner = (target_h - 28.0).max(0.0);
            if min_inner > natural_inner_h {
                ui.set_min_height(min_inner);
            }
        }
        res
    });

    CARD_NATURAL_HEIGHT.set(Some(natural_outer_h));
    frame_resp.inner
}

pub fn paint_hairline(ui: &mut Ui, color: Color32) {
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0, color),
    );
}

/// Renders a rounded semantic status pill (`active`, `failed`, `warning`, etc.).
pub fn status_pill(
    ui: &mut Ui,
    palette: &CockpitPalette,
    text: &str,
    tone: StatusTone,
) -> Response {
    let (fg, bg) = palette.tone_colors(tone);
    let border = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 110);
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 3.0, fg);
                ui.label(
                    RichText::new(text)
                        .size(palette.pt(11.5))
                        .strong()
                        .color(fg),
                );
            });
        })
        .response
}

/// Renders a compact metadata badge chip.
pub fn badge_chip(ui: &mut Ui, palette: &CockpitPalette, text: &str, tone: StatusTone) -> Response {
    let (fg, bg) = palette.tone_colors(tone);
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 80),
        ))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(palette.pt(11.0)).color(fg));
        })
        .response
}

/// Primary accent action button with theme-matched foreground contrast.
pub fn primary_button(ui: &mut Ui, palette: &CockpitPalette, text: &str) -> Response {
    let btn = egui::Button::new(RichText::new(text).strong().color(palette.accent_fg))
        .fill(palette.accent)
        .stroke(Stroke::new(1.0, palette.accent))
        .corner_radius(CornerRadius::same(6));
    ui.add(btn)
}

/// Danger action button.
pub fn danger_button(ui: &mut Ui, palette: &CockpitPalette, text: &str) -> Response {
    let (fg, bg) = palette.tone_colors(StatusTone::Danger);
    let btn = egui::Button::new(RichText::new(text).strong().color(fg))
        .fill(bg)
        .stroke(Stroke::new(1.0, fg))
        .corner_radius(CornerRadius::same(6));
    ui.add(btn)
}

/// Standardized page header bar matching Cockpit 360 pages.
pub fn page_header(
    ui: &mut Ui,
    palette: &CockpitPalette,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut Ui),
) {
    let title_block = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(palette.pt(20.0))
                        .strong()
                        .color(palette.text_primary),
                )
                .wrap(),
            );
            if !subtitle.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(subtitle)
                            .size(palette.pt(12.0))
                            .color(palette.text_secondary),
                    )
                    .wrap(),
                );
            }
        });
    };

    if ui.available_width() < 760.0 {
        title_block(ui);
        ui.add_space(6.0);
        ui.horizontal_wrapped(right);
    } else {
        Sides::new()
            .shrink_left()
            .wrap_mode(TextWrapMode::Wrap)
            .spacing(16.0)
            .show(ui, title_block, |ui| {
                right(ui);
            });
    }
    ui.add_space(6.0);
    paint_hairline(ui, palette.border);
    ui.add_space(10.0);
}

/// Renders a two-column key-value specification table inside cards.
pub fn kv_row(ui: &mut Ui, palette: &CockpitPalette, label: &str, value: &str, mono: bool) {
    ui.label(
        RichText::new(label)
            .size(palette.pt(12.5))
            .color(palette.text_secondary),
    );
    let mut rt = RichText::new(value)
        .size(palette.pt(12.5))
        .color(palette.text_primary);
    if mono {
        rt = rt.monospace();
    }
    ui.add(egui::Label::new(rt).wrap());
    ui.end_row();
}

/// Renders a segmented horizontal bar (e.g., Memory Active + Cached + Free) with hover details.
pub fn segmented_bar(
    ui: &mut Ui,
    palette: &CockpitPalette,
    height: f32,
    segments: &[(f32, Color32, &str)],
) {
    let w = ui.available_width().max(24.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, palette.well_bg);

    let mut x = rect.left();
    let mut tooltip_lines = Vec::new();
    for (frac, color, label) in segments {
        let f = frac.clamp(0.0, 1.0);
        if f > 0.001 {
            let seg_w = (rect.width() * f).min(rect.right() - x);
            if seg_w >= 1.0 {
                let seg_rect =
                    Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(seg_w, height));
                painter.rect_filled(seg_rect, 2.0, *color);
                x += seg_w;
            }
        }
        if !label.is_empty() {
            tooltip_lines.push(*label);
        }
    }
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );

    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(
            egui::Role::Meter,
            true,
            if tooltip_lines.is_empty() {
                "Resource allocation bar".to_owned()
            } else {
                format!("Resource allocation: {}", tooltip_lines.join(", "))
            },
        );
        if !tooltip_lines.is_empty() {
            info.current_text_value = Some(tooltip_lines.join(", "));
        }
        info
    });

    if !tooltip_lines.is_empty() {
        resp.on_hover_text(tooltip_lines.join("\n"));
    }
}

pub struct ChartSeries<'a> {
    pub label: &'a str,
    pub color: Color32,
    pub values: &'a [f32],
    pub fill_area: bool,
}

/// Renders a smooth multi-series time-series area/line chart with gridlines and hover crosshair.
pub fn time_series_chart(
    ui: &mut Ui,
    palette: &CockpitPalette,
    height: f32,
    y_max_override: Option<f32>,
    unit_formatter: impl Fn(f32) -> String,
    series: &[ChartSeries<'_>],
) {
    let w = ui.available_width().max(48.0);
    let (outer, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let painter = ui.painter_at(outer);

    painter.rect_filled(outer, 6.0, palette.well_bg);
    painter.rect_stroke(
        outer,
        6.0,
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );

    let series_names: Vec<&str> = series
        .iter()
        .map(|s| s.label.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let chart_label = if series_names.is_empty() {
        "Telemetry chart".to_owned()
    } else {
        format!("{} chart", series_names.join(", "))
    };

    let left_pad = 54.0f32.min(w * 0.28);
    let right_pad = 10.0;
    let top_pad = 10.0;
    let bottom_pad = 12.0;
    let plot = Rect::from_min_max(
        Pos2::new(outer.left() + left_pad, outer.top() + top_pad),
        Pos2::new(outer.right() - right_pad, outer.bottom() - bottom_pad),
    );
    if plot.width() < 20.0 || plot.height() < 16.0 {
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::GraphicsObject, true, chart_label.clone())
        });
        return;
    }

    let data_max = series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .fold(0.0f32, f32::max);
    let y_max = y_max_override
        .unwrap_or(if data_max <= 0.0 {
            1.0
        } else {
            data_max * 1.15
        })
        .max(1e-3);

    // Gridlines (0%, 50%, 100%)
    for (i, frac) in [0.0f32, 0.5, 1.0].iter().enumerate() {
        let y = plot.bottom() - plot.height() * frac;
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, palette.border.linear_multiply(0.65)),
        );
        if i > 0 || y_max_override.is_some() {
            painter.text(
                Pos2::new(plot.left() - 6.0, y),
                egui::Align2::RIGHT_CENTER,
                unit_formatter(y_max * frac),
                FontId::monospace(palette.pt(10.0)),
                palette.text_muted,
            );
        }
    }

    let max_len = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    if max_len >= 2 {
        for s in series {
            if s.values.len() < 2 {
                continue;
            }
            let n = s.values.len();
            let offset = max_len.saturating_sub(n);
            let step = plot.width() / (max_len - 1) as f32;
            let mut line_pts = Vec::with_capacity(n);
            for (i, &v) in s.values.iter().enumerate() {
                let x = plot.left() + (offset + i) as f32 * step;
                let norm = (v / y_max).clamp(0.0, 1.0);
                let y = plot.bottom() - norm * plot.height();
                line_pts.push(Pos2::new(x, y));
            }

            if s.fill_area {
                let fill_col = Color32::from_rgba_unmultiplied(
                    s.color.r(),
                    s.color.g(),
                    s.color.b(),
                    if palette.mode == crate::theme::ThemeMode::Dark {
                        36
                    } else {
                        42
                    },
                );
                for win in line_pts.windows(2) {
                    let a = win[0];
                    let b = win[1];
                    painter.add(Shape::convex_polygon(
                        vec![
                            a,
                            b,
                            Pos2::new(b.x, plot.bottom()),
                            Pos2::new(a.x, plot.bottom()),
                        ],
                        fill_col,
                        Stroke::NONE,
                    ));
                }
            }
            painter.add(Shape::line(line_pts, Stroke::new(1.75, s.color)));
        }

        let summary_parts: Vec<String> = series
            .iter()
            .filter_map(|s| {
                s.values
                    .last()
                    .map(|&v| format!("{}: {}", s.label, unit_formatter(v)))
            })
            .collect();
        let mid_label = unit_formatter(y_max * 0.5);
        let max_label = unit_formatter(y_max);
        let scale_desc = if y_max_override.is_some() {
            format!(
                "scale {} to {} (midpoint {})",
                unit_formatter(0.0),
                max_label,
                mid_label
            )
        } else {
            format!("scale midpoint {mid_label}, max {max_label}")
        };
        let summary_value = if summary_parts.is_empty() {
            scale_desc
        } else {
            format!("{}; {scale_desc}", summary_parts.join(", "))
        };
        resp.widget_info(|| {
            let mut info =
                egui::WidgetInfo::labeled(egui::Role::GraphicsObject, true, chart_label.clone());
            info.current_text_value = Some(summary_value.clone());
            info
        });

        // Hover crosshair & value tooltip
        if let Some(hover_pos) = resp.hover_pos()
            && plot.contains(hover_pos)
        {
            let rel_x = ((hover_pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
            let idx = (rel_x * (max_len - 1) as f32).round() as usize;
            let snap_x = plot.left() + (idx as f32 / (max_len - 1) as f32) * plot.width();
            painter.line_segment(
                [
                    Pos2::new(snap_x, plot.top()),
                    Pos2::new(snap_x, plot.bottom()),
                ],
                Stroke::new(1.0, palette.text_muted),
            );
            let mut tip_lines = Vec::new();
            for s in series {
                let offset = max_len.saturating_sub(s.values.len());
                if idx >= offset
                    && let Some(&val) = s.values.get(idx - offset)
                {
                    let norm = (val / y_max).clamp(0.0, 1.0);
                    let py = plot.bottom() - norm * plot.height();
                    painter.circle_filled(Pos2::new(snap_x, py), 3.0, s.color);
                    tip_lines.push(format!("{}: {}", s.label, unit_formatter(val)));
                }
            }
            if !tip_lines.is_empty() {
                resp.on_hover_text(tip_lines.join("\n"));
            }
        }
    } else {
        painter.text(
            plot.center(),
            egui::Align2::CENTER_CENTER,
            "Collecting telemetry samples...",
            FontId::proportional(palette.pt(11.5)),
            palette.text_muted,
        );
        resp.widget_info(|| {
            let mut info =
                egui::WidgetInfo::labeled(egui::Role::GraphicsObject, true, chart_label.clone());
            info.current_text_value = Some("Collecting telemetry samples...".to_owned());
            info
        });
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b >= TIB {
        format!("{:.2} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_rate(bytes_per_sec: f64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec.max(0.0) as u64))
}

pub fn format_uptime(secs: f64) -> String {
    let total = secs as u64;
    let days = total / 86400;
    let hours = (total % 86400) / 3600;
    let mins = (total % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else {
        format!("{hours}h {mins}m")
    }
}

pub fn priority_name(p: u8) -> &'static str {
    match p {
        0 => "0 - Emergency",
        1 => "1 - Alert & above",
        2 => "2 - Critical & above",
        3 => "3 - Error & above",
        4 => "4 - Warning & above",
        5 => "5 - Notice & above",
        6 => "6 - Info & above",
        _ => "7 - Debug (all)",
    }
}

pub fn priority_short(p: u8) -> &'static str {
    match p {
        0 => "EMERG",
        1 => "ALERT",
        2 => "CRIT",
        3 => "ERR",
        4 => "WARN",
        5 => "NOTE",
        6 => "INFO",
        _ => "DBG",
    }
}
