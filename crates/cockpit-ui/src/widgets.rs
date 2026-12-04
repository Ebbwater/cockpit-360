use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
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
                Rect::from_min_max(Pos2::new(mid.x + gap, r.top()), Pos2::new(r.right(), mid.y - gap)),
                1.5,
                st,
                StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(Pos2::new(r.left(), mid.y + gap), Pos2::new(mid.x - gap, r.bottom())),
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
                    [r.center() + dir * (r.width() * 0.34), r.center() + dir * (r.width() * 0.5)],
                    st,
                );
            }
        }
        NavIcon::Logs => {
            p.rect_stroke(r, 2.0, st, StrokeKind::Middle);
            for f in [0.3, 0.52, 0.74] {
                let y = r.top() + r.height() * f;
                p.line_segment([Pos2::new(r.left() + 2.5, y), Pos2::new(r.right() - 2.5, y)], st);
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
            p.line_segment([Pos2::new(cx, r.top() + 3.5), Pos2::new(cx, r.bottom() - 3.5)], st);
            p.line_segment(
                [Pos2::new(cx - 2.8, r.bottom() - 6.0), Pos2::new(cx, r.bottom() - 3.2)],
                st,
            );
            p.line_segment(
                [Pos2::new(cx + 2.8, r.bottom() - 6.0), Pos2::new(cx, r.bottom() - 3.2)],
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

/// Returns a standard rounded Cockpit card frame.
pub fn card_frame(palette: &CockpitPalette) -> Frame {
    Frame::new()
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
}

/// Renders pane `0` and pane `1` side-by-side when `ui.available_width() >= breakpoint`,
/// otherwise stacks them vertically so modules never crush or clip on narrow windows.
pub fn responsive_pair(
    ui: &mut Ui,
    breakpoint: f32,
    mut render_pane: impl FnMut(&mut Ui, usize),
) {
    if ui.available_width() >= breakpoint {
        ui.columns(2, |cols| {
            render_pane(&mut cols[0], 0);
            render_pane(&mut cols[1], 1);
        });
    } else {
        render_pane(ui, 0);
        ui.add_space(10.0);
        render_pane(ui, 1);
    }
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
    card_frame(palette)
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            ui.set_min_width(avail_w);
            if avail_w < 380.0 {
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    )
                    .wrap(),
                );
                ui.horizontal_wrapped(header_right);
            } else {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .wrap(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.horizontal_wrapped(header_right);
                    });
                });
            }
            ui.add_space(4.0);
            paint_hairline(ui, palette.border);
            ui.add_space(8.0);
            body(ui)
        })
        .inner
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
pub fn status_pill(ui: &mut Ui, palette: &CockpitPalette, text: &str, tone: StatusTone) -> Response {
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
                ui.label(RichText::new(text).size(11.5).strong().color(fg));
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
            ui.label(RichText::new(text).size(11.0).color(fg));
        })
        .response
}

/// Primary teal action button matching PatternFly / Ebbwater primary CTA.
pub fn primary_button(ui: &mut Ui, palette: &CockpitPalette, text: &str) -> Response {
    let fg = if palette.mode == crate::theme::ThemeMode::Dark {
        Color32::from_rgb(6, 36, 33)
    } else {
        Color32::WHITE
    };
    let btn = egui::Button::new(RichText::new(text).strong().color(fg))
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
                        .size(20.0)
                        .strong()
                        .color(palette.text_primary),
                )
                .wrap(),
            );
            if !subtitle.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(subtitle)
                            .size(12.0)
                            .color(palette.text_secondary),
                    )
                    .wrap(),
                );
            }
        });
    };

    if ui.available_width() < 680.0 {
        title_block(ui);
        ui.add_space(6.0);
        ui.horizontal_wrapped(right);
    } else {
        ui.horizontal(|ui| {
            ui.allocate_ui(egui::vec2((ui.available_width() * 0.56).max(240.0), 0.0), title_block);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.horizontal_wrapped(right);
            });
        });
    }
    ui.add_space(6.0);
    paint_hairline(ui, palette.border);
    ui.add_space(10.0);
}

/// Renders a two-column key-value specification table inside cards.
pub fn kv_row(ui: &mut Ui, palette: &CockpitPalette, label: &str, value: &str, mono: bool) {
    ui.label(RichText::new(label).size(12.5).color(palette.text_secondary));
    let mut rt = RichText::new(value).size(12.5).color(palette.text_primary);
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
    let w = ui.available_width().max(80.0);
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
                let seg_rect = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(seg_w, height));
                painter.rect_filled(seg_rect, 2.0, *color);
                x += seg_w;
            }
        }
        if !label.is_empty() {
            tooltip_lines.push(*label);
        }
    }
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);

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
    let w = ui.available_width().max(96.0);
    let (outer, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let painter = ui.painter_at(outer);

    painter.rect_filled(outer, 6.0, palette.well_bg);
    painter.rect_stroke(
        outer,
        6.0,
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );

    let left_pad = 54.0f32.min(w * 0.28);
    let right_pad = 10.0;
    let top_pad = 10.0;
    let bottom_pad = 12.0;
    let plot = Rect::from_min_max(
        Pos2::new(outer.left() + left_pad, outer.top() + top_pad),
        Pos2::new(outer.right() - right_pad, outer.bottom() - bottom_pad),
    );
    if plot.width() < 20.0 || plot.height() < 16.0 {
        return;
    }

    let data_max = series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .fold(0.0f32, f32::max);
    let y_max = y_max_override
        .unwrap_or(if data_max <= 0.0 { 1.0 } else { data_max * 1.15 })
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
                FontId::monospace(10.0),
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
                    if palette.mode == crate::theme::ThemeMode::Dark { 36 } else { 42 },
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

        // Hover crosshair & value tooltip
        if let Some(hover_pos) = resp.hover_pos()
            && plot.contains(hover_pos)
        {
            let rel_x = ((hover_pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
            let idx = (rel_x * (max_len - 1) as f32).round() as usize;
            let snap_x = plot.left() + (idx as f32 / (max_len - 1) as f32) * plot.width();
            painter.line_segment(
                [Pos2::new(snap_x, plot.top()), Pos2::new(snap_x, plot.bottom())],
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
            FontId::proportional(11.5),
            palette.text_muted,
        );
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
