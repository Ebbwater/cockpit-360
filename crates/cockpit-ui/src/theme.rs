use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Success,
    Warning,
    Danger,
    Info,
    Accent,
    Neutral,
}

/// PatternFly 6 + Ebbwater visual token palette for Cockpit 360.
#[derive(Debug, Clone, Copy)]
pub struct CockpitPalette {
    pub mode: ThemeMode,
    pub canvas_bg: Color32,
    pub masthead_bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_elevated: Color32,
    pub well_bg: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_tint: Color32,
    pub info: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub chart_cpu_user: Color32,
    pub chart_cpu_sys: Color32,
    pub chart_cpu_iowait: Color32,
    pub chart_mem_used: Color32,
    pub chart_mem_cached: Color32,
    pub chart_swap: Color32,
    pub chart_rx: Color32,
    pub chart_tx: Color32,
}

impl CockpitPalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                mode,
                canvas_bg: Color32::from_rgb(18, 22, 23),     // #121617
                masthead_bg: Color32::from_rgb(12, 15, 16),   // #0C0F10
                sidebar_bg: Color32::from_rgb(22, 27, 29),    // #161B1D
                card_bg: Color32::from_rgb(26, 31, 34),       // #1A1F22
                card_elevated: Color32::from_rgb(33, 40, 44), // #21282C
                well_bg: Color32::from_rgb(16, 20, 22),       // #101416
                border: Color32::from_rgb(43, 51, 56),        // #2B3338
                border_strong: Color32::from_rgb(60, 72, 79), // #3C484F
                accent: Color32::from_rgb(59, 196, 182),      // #3BC4B6
                accent_hover: Color32::from_rgb(92, 212, 199),
                accent_tint: Color32::from_rgba_unmultiplied(59, 196, 182, 34),
                info: Color32::from_rgb(74, 158, 255),
                success: Color32::from_rgb(87, 198, 115),
                warning: Color32::from_rgb(245, 183, 49),
                danger: Color32::from_rgb(240, 91, 91),
                text_primary: Color32::from_rgb(245, 247, 248),   // #F5F7F8
                text_secondary: Color32::from_rgb(154, 166, 173), // #9AA6AD
                text_muted: Color32::from_rgb(108, 120, 128),     // #6C7880
                chart_cpu_user: Color32::from_rgb(59, 196, 182),
                chart_cpu_sys: Color32::from_rgb(74, 158, 255),
                chart_cpu_iowait: Color32::from_rgb(245, 183, 49),
                chart_mem_used: Color32::from_rgb(59, 196, 182),
                chart_mem_cached: Color32::from_rgb(92, 133, 214),
                chart_swap: Color32::from_rgb(181, 126, 220),
                chart_rx: Color32::from_rgb(59, 196, 182),
                chart_tx: Color32::from_rgb(245, 183, 49),
            },
            ThemeMode::Light => Self {
                mode,
                canvas_bg: Color32::from_rgb(240, 243, 245),
                masthead_bg: Color32::from_rgb(21, 25, 28), // Cockpit keeps a dark masthead
                sidebar_bg: Color32::from_rgb(248, 250, 251),
                card_bg: Color32::from_rgb(255, 255, 255),
                card_elevated: Color32::from_rgb(236, 241, 244),
                well_bg: Color32::from_rgb(235, 240, 242),
                border: Color32::from_rgb(210, 218, 224),
                border_strong: Color32::from_rgb(176, 188, 196),
                accent: Color32::from_rgb(31, 125, 117),      // #1F7D75
                accent_hover: Color32::from_rgb(42, 167, 155),
                accent_tint: Color32::from_rgba_unmultiplied(42, 167, 155, 28),
                info: Color32::from_rgb(0, 102, 204),
                success: Color32::from_rgb(46, 125, 50),
                warning: Color32::from_rgb(186, 118, 0),
                danger: Color32::from_rgb(201, 25, 11),
                text_primary: Color32::from_rgb(21, 24, 26),
                text_secondary: Color32::from_rgb(78, 88, 95),
                text_muted: Color32::from_rgb(118, 128, 136),
                chart_cpu_user: Color32::from_rgb(31, 125, 117),
                chart_cpu_sys: Color32::from_rgb(0, 102, 204),
                chart_cpu_iowait: Color32::from_rgb(198, 127, 0),
                chart_mem_used: Color32::from_rgb(31, 125, 117),
                chart_mem_cached: Color32::from_rgb(56, 103, 196),
                chart_swap: Color32::from_rgb(138, 79, 178),
                chart_rx: Color32::from_rgb(31, 125, 117),
                chart_tx: Color32::from_rgb(198, 127, 0),
            },
        }
    }

    pub fn tone_colors(&self, tone: StatusTone) -> (Color32, Color32) {
        let fg = match tone {
            StatusTone::Success => self.success,
            StatusTone::Warning => self.warning,
            StatusTone::Danger => self.danger,
            StatusTone::Info => self.info,
            StatusTone::Accent => self.accent,
            StatusTone::Neutral => self.text_secondary,
        };
        let alpha = if self.mode == ThemeMode::Dark { 34 } else { 26 };
        let bg = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), alpha);
        (fg, bg)
    }
}

/// Applies the Cockpit 360 PatternFly 6 + Ebbwater theme to `egui::Context`.
pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> CockpitPalette {
    let p = CockpitPalette::for_mode(mode);
    let mut style = Style::default();

    let mut visuals = if mode == ThemeMode::Dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.window_fill = p.card_bg;
    visuals.panel_fill = p.canvas_bg;
    visuals.extreme_bg_color = p.well_bg;
    visuals.faint_bg_color = p.card_elevated;
    visuals.code_bg_color = p.well_bg;
    visuals.window_stroke = Stroke::new(1.0, p.border_strong);
    visuals.window_corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = p.accent_tint;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;
    visuals.override_text_color = Some(p.text_primary);

    visuals.widgets.noninteractive.bg_fill = p.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.card_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = p.card_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.card_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = p.card_elevated.linear_multiply(1.08);
    visuals.widgets.hovered.weak_bg_fill = p.card_elevated.linear_multiply(1.08);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = p.accent_tint;
    visuals.widgets.active.weak_bg_fill = p.accent_tint;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.widgets.open.bg_fill = p.card_elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    visuals.striped = true;
    style.visuals = visuals;

    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.indent = 16.0;
    style.spacing.scroll.bar_width = 8.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(19.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );

    let egui_theme = match mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    };
    ctx.set_theme(egui_theme);
    ctx.set_style_of(egui_theme, style);
    p
}
