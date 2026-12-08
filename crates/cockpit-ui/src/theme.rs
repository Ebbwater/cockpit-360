use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, Visuals};
use serde::{Deserialize, Serialize};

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

/// Built-in Cockpit 360 visual themes, including palettes inspired by `herdr-cli`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeId {
    #[default]
    CockpitDark,
    CockpitLight,
    #[serde(alias = "catppuccin-mocha")]
    Catppuccin,
    CatppuccinLatte,
    TokyoNight,
    TokyoNightDay,
    Dracula,
    Nord,
    Gruvbox,
    GruvboxLight,
    OneDark,
    OneLight,
    #[serde(alias = "solarized-dark")]
    Solarized,
    SolarizedLight,
    Kanagawa,
    KanagawaLotus,
    RosePine,
    RosePineDawn,
    Vesper,
}

impl ThemeId {
    pub const ALL: [Self; 19] = [
        Self::CockpitDark,
        Self::CockpitLight,
        Self::Catppuccin,
        Self::CatppuccinLatte,
        Self::TokyoNight,
        Self::TokyoNightDay,
        Self::Dracula,
        Self::Nord,
        Self::Gruvbox,
        Self::GruvboxLight,
        Self::OneDark,
        Self::OneLight,
        Self::Solarized,
        Self::SolarizedLight,
        Self::Kanagawa,
        Self::KanagawaLotus,
        Self::RosePine,
        Self::RosePineDawn,
        Self::Vesper,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CockpitDark => "Cockpit Dark",
            Self::CockpitLight => "Cockpit Light",
            Self::Catppuccin => "Catppuccin Mocha",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::TokyoNight => "Tokyo Night",
            Self::TokyoNightDay => "Tokyo Night Day",
            Self::Dracula => "Dracula",
            Self::Nord => "Nord",
            Self::Gruvbox => "Gruvbox Dark",
            Self::GruvboxLight => "Gruvbox Light",
            Self::OneDark => "One Dark",
            Self::OneLight => "One Light",
            Self::Solarized => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::Kanagawa => "Kanagawa",
            Self::KanagawaLotus => "Kanagawa Lotus",
            Self::RosePine => "Rosé Pine",
            Self::RosePineDawn => "Rosé Pine Dawn",
            Self::Vesper => "Vesper",
        }
    }

    pub fn source_tag(self) -> &'static str {
        match self {
            Self::CockpitDark | Self::CockpitLight => "Cockpit 360",
            _ => "herdr-cli",
        }
    }

    pub fn mode(self) -> ThemeMode {
        match self {
            Self::CockpitLight
            | Self::CatppuccinLatte
            | Self::TokyoNightDay
            | Self::GruvboxLight
            | Self::OneLight
            | Self::SolarizedLight
            | Self::KanagawaLotus
            | Self::RosePineDawn => ThemeMode::Light,
            _ => ThemeMode::Dark,
        }
    }

    pub fn is_dark(self) -> bool {
        self.mode() == ThemeMode::Dark
    }

    /// Returns the matching light/dark sibling theme when one exists.
    pub fn paired_sibling(self) -> Option<Self> {
        match self {
            Self::CockpitDark => Some(Self::CockpitLight),
            Self::CockpitLight => Some(Self::CockpitDark),
            Self::Catppuccin => Some(Self::CatppuccinLatte),
            Self::CatppuccinLatte => Some(Self::Catppuccin),
            Self::TokyoNight => Some(Self::TokyoNightDay),
            Self::TokyoNightDay => Some(Self::TokyoNight),
            Self::Gruvbox => Some(Self::GruvboxLight),
            Self::GruvboxLight => Some(Self::Gruvbox),
            Self::OneDark => Some(Self::OneLight),
            Self::OneLight => Some(Self::OneDark),
            Self::Solarized => Some(Self::SolarizedLight),
            Self::SolarizedLight => Some(Self::Solarized),
            Self::Kanagawa => Some(Self::KanagawaLotus),
            Self::KanagawaLotus => Some(Self::Kanagawa),
            Self::RosePine => Some(Self::RosePineDawn),
            Self::RosePineDawn => Some(Self::RosePine),
            Self::Dracula | Self::Nord | Self::Vesper => None,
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

/// Complete visual token palette for Cockpit 360.
#[derive(Debug, Clone, Copy)]
pub struct CockpitPalette {
    pub theme_id: ThemeId,
    pub mode: ThemeMode,
    pub text_scale: f32,
    pub canvas_bg: Color32,
    pub masthead_bg: Color32,
    pub masthead_text: Color32,
    pub masthead_muted: Color32,
    pub masthead_surface: Color32,
    pub masthead_surface_hover: Color32,
    pub masthead_border: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_elevated: Color32,
    pub well_bg: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_tint: Color32,
    pub accent_fg: Color32,
    pub info: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub term_bg: Color32,
    pub term_fg: Color32,
    pub term_cursor: Color32,
    pub chart_cpu_user: Color32,
    pub chart_cpu_sys: Color32,
    pub chart_cpu_iowait: Color32,
    pub chart_mem_used: Color32,
    pub chart_mem_cached: Color32,
    pub chart_swap: Color32,
    pub chart_rx: Color32,
    pub chart_tx: Color32,
}

struct ThemeSpec {
    canvas_bg: [u8; 3],
    masthead_bg: [u8; 3],
    sidebar_bg: [u8; 3],
    card_bg: [u8; 3],
    card_elevated: [u8; 3],
    well_bg: [u8; 3],
    border: [u8; 3],
    border_strong: [u8; 3],
    accent: [u8; 3],
    accent_hover: [u8; 3],
    accent_fg: [u8; 3],
    info: [u8; 3],
    success: [u8; 3],
    warning: [u8; 3],
    danger: [u8; 3],
    text_primary: [u8; 3],
    text_secondary: [u8; 3],
    text_muted: [u8; 3],
    swap_chart: [u8; 3],
    dark_masthead_override: bool,
}

const fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn rel_luma(c: Color32) -> f32 {
    let lin = |u: u8| {
        let s = f32::from(u) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let la = rel_luma(a);
    let lb = rel_luma(b);
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn composite_alpha_over(fg: Color32, bg: Color32, alpha: u8) -> Color32 {
    let a = f32::from(alpha) / 255.0;
    let inv = 1.0 - a;
    let mix = |c_fg: u8, c_bg: u8| -> u8 {
        (f32::from(c_fg) * a + f32::from(c_bg) * inv)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        mix(fg.r(), bg.r()),
        mix(fg.g(), bg.g()),
        mix(fg.b(), bg.b()),
    )
}

fn ensure_contrast_against(
    base: Color32,
    bgs: &[Color32],
    mode: ThemeMode,
    min_ratio: f32,
) -> Color32 {
    if bgs.iter().all(|&bg| contrast_ratio(base, bg) >= min_ratio) {
        return base;
    }
    let target = match mode {
        ThemeMode::Dark => [255.0_f32, 255.0, 255.0],
        ThemeMode::Light => [0.0_f32, 0.0, 0.0],
    };
    let mut best = base;
    for step in 1..=64 {
        let t = (step as f32) / 64.0;
        let lerp = |u: u8, idx: usize| -> u8 {
            (f32::from(u) + (target[idx] - f32::from(u)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        let candidate = Color32::from_rgb(lerp(base.r(), 0), lerp(base.g(), 1), lerp(base.b(), 2));
        best = candidate;
        if bgs
            .iter()
            .all(|&bg| contrast_ratio(candidate, bg) >= min_ratio)
        {
            break;
        }
    }
    best
}

fn spec_to_palette(theme_id: ThemeId, text_scale: f32, s: ThemeSpec) -> CockpitPalette {
    let mode = theme_id.mode();
    let accent = rgb(s.accent);
    let accent_alpha = if mode == ThemeMode::Dark { 38 } else { 30 };
    let masthead_bg = rgb(s.masthead_bg);
    let canvas_bg = rgb(s.canvas_bg);
    let card_bg = rgb(s.card_bg);
    let well_bg = rgb(s.well_bg);
    let text_secondary = ensure_contrast_against(
        rgb(s.text_secondary),
        &[card_bg, well_bg, canvas_bg],
        mode,
        4.6,
    );
    let text_muted =
        ensure_contrast_against(rgb(s.text_muted), &[card_bg, well_bg, canvas_bg], mode, 4.6);
    let accent_fg_mode = if rel_luma(accent) > 0.179 {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let accent_fg = ensure_contrast_against(rgb(s.accent_fg), &[accent], accent_fg_mode, 4.6);

    let (masthead_text, masthead_muted, masthead_surface, masthead_surface_hover, masthead_border) =
        if s.dark_masthead_override {
            (
                Color32::from_rgb(245, 247, 248),
                Color32::from_rgb(175, 185, 192),
                Color32::from_rgb(31, 41, 45),
                Color32::from_rgb(44, 54, 60),
                Color32::from_rgb(76, 90, 98),
            )
        } else {
            (
                rgb(s.text_primary),
                text_secondary,
                card_bg,
                rgb(s.card_elevated),
                rgb(s.border_strong),
            )
        };

    CockpitPalette {
        theme_id,
        mode,
        text_scale: clamp_text_scale(text_scale),
        canvas_bg,
        masthead_bg,
        masthead_text,
        masthead_muted,
        masthead_surface,
        masthead_surface_hover,
        masthead_border,
        sidebar_bg: rgb(s.sidebar_bg),
        card_bg,
        card_elevated: rgb(s.card_elevated),
        well_bg,
        border: rgb(s.border),
        border_strong: rgb(s.border_strong),
        accent,
        accent_hover: rgb(s.accent_hover),
        accent_tint: Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            accent_alpha,
        ),
        accent_fg,
        info: rgb(s.info),
        success: rgb(s.success),
        warning: rgb(s.warning),
        danger: rgb(s.danger),
        text_primary: rgb(s.text_primary),
        text_secondary,
        text_muted,
        term_bg: if theme_id == ThemeId::CockpitLight {
            Color32::from_rgb(16, 19, 24)
        } else {
            rgb(s.well_bg)
        },
        term_fg: if theme_id == ThemeId::CockpitLight {
            Color32::from_rgb(225, 230, 238)
        } else {
            rgb(s.text_primary)
        },
        term_cursor: accent,
        chart_cpu_user: accent,
        chart_cpu_sys: rgb(s.info),
        chart_cpu_iowait: rgb(s.warning),
        chart_mem_used: accent,
        chart_mem_cached: rgb(s.info),
        chart_swap: rgb(s.swap_chart),
        chart_rx: accent,
        chart_tx: rgb(s.warning),
    }
}

pub fn clamp_text_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(0.80, 1.40)
    } else {
        1.0
    }
}

pub fn clamp_ui_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(0.75, 2.00)
    } else {
        1.0
    }
}

impl CockpitPalette {
    /// Returns a palette for the legacy `ThemeMode` at default text scale.
    pub fn for_mode(mode: ThemeMode) -> Self {
        let id = match mode {
            ThemeMode::Dark => ThemeId::CockpitDark,
            ThemeMode::Light => ThemeId::CockpitLight,
        };
        Self::for_theme(id, 1.0)
    }

    /// Returns a complete palette for `theme_id` and `text_scale`.
    pub fn for_theme(theme_id: ThemeId, text_scale: f32) -> Self {
        let spec = match theme_id {
            ThemeId::CockpitDark => ThemeSpec {
                canvas_bg: [18, 22, 23],
                masthead_bg: [12, 15, 16],
                sidebar_bg: [22, 27, 29],
                card_bg: [26, 31, 34],
                card_elevated: [33, 40, 44],
                well_bg: [16, 20, 22],
                border: [43, 51, 56],
                border_strong: [60, 72, 79],
                accent: [59, 196, 182],
                accent_hover: [92, 212, 199],
                accent_fg: [6, 36, 33],
                info: [74, 158, 255],
                success: [87, 198, 115],
                warning: [245, 183, 49],
                danger: [240, 91, 91],
                text_primary: [245, 247, 248],
                text_secondary: [154, 166, 173],
                text_muted: [125, 138, 147],
                swap_chart: [181, 126, 220],
                dark_masthead_override: true,
            },
            ThemeId::CockpitLight => ThemeSpec {
                canvas_bg: [240, 243, 245],
                masthead_bg: [21, 25, 28],
                sidebar_bg: [248, 250, 251],
                card_bg: [255, 255, 255],
                card_elevated: [236, 241, 244],
                well_bg: [235, 240, 242],
                border: [210, 218, 224],
                border_strong: [176, 188, 196],
                accent: [31, 125, 117],
                accent_hover: [42, 167, 155],
                accent_fg: [255, 255, 255],
                info: [0, 102, 204],
                success: [46, 125, 50],
                warning: [186, 118, 0],
                danger: [201, 25, 11],
                text_primary: [21, 24, 26],
                text_secondary: [78, 88, 95],
                text_muted: [92, 102, 110],
                swap_chart: [138, 79, 178],
                dark_masthead_override: true,
            },
            ThemeId::Catppuccin => ThemeSpec {
                canvas_bg: [24, 24, 37],
                masthead_bg: [17, 17, 27],
                sidebar_bg: [27, 28, 43],
                card_bg: [30, 30, 46],
                card_elevated: [49, 50, 68],
                well_bg: [17, 17, 27],
                border: [49, 50, 68],
                border_strong: [69, 71, 90],
                accent: [137, 180, 250],
                accent_hover: [180, 190, 254],
                accent_fg: [17, 17, 27],
                info: [116, 199, 236],
                success: [166, 227, 161],
                warning: [249, 226, 175],
                danger: [243, 139, 168],
                text_primary: [205, 214, 244],
                text_secondary: [166, 173, 200],
                text_muted: [108, 112, 134],
                swap_chart: [203, 166, 247],
                dark_masthead_override: false,
            },
            ThemeId::CatppuccinLatte => ThemeSpec {
                canvas_bg: [239, 241, 245],
                masthead_bg: [220, 224, 232],
                sidebar_bg: [230, 233, 239],
                card_bg: [255, 255, 255],
                card_elevated: [230, 233, 239],
                well_bg: [230, 233, 239],
                border: [204, 208, 218],
                border_strong: [188, 192, 204],
                accent: [30, 102, 245],
                accent_hover: [114, 135, 253],
                accent_fg: [239, 241, 245],
                info: [4, 165, 229],
                success: [64, 160, 43],
                warning: [223, 142, 29],
                danger: [210, 15, 57],
                text_primary: [76, 79, 105],
                text_secondary: [108, 111, 133],
                text_muted: [140, 143, 161],
                swap_chart: [136, 57, 239],
                dark_masthead_override: false,
            },
            ThemeId::TokyoNight => ThemeSpec {
                canvas_bg: [26, 27, 38],
                masthead_bg: [22, 22, 30],
                sidebar_bg: [32, 35, 49],
                card_bg: [36, 40, 59],
                card_elevated: [47, 53, 73],
                well_bg: [21, 22, 30],
                border: [47, 53, 73],
                border_strong: [65, 72, 104],
                accent: [122, 162, 247],
                accent_hover: [137, 221, 255],
                accent_fg: [22, 22, 30],
                info: [125, 207, 255],
                success: [158, 206, 106],
                warning: [224, 175, 104],
                danger: [247, 118, 142],
                text_primary: [192, 202, 245],
                text_secondary: [154, 165, 206],
                text_muted: [86, 95, 137],
                swap_chart: [187, 154, 247],
                dark_masthead_override: false,
            },
            ThemeId::TokyoNightDay => ThemeSpec {
                canvas_bg: [225, 226, 231],
                masthead_bg: [208, 213, 227],
                sidebar_bg: [216, 217, 224],
                card_bg: [242, 243, 247],
                card_elevated: [216, 217, 224],
                well_bg: [213, 214, 219],
                border: [182, 187, 209],
                border_strong: [154, 160, 188],
                accent: [46, 125, 233],
                accent_hover: [30, 102, 208],
                accent_fg: [242, 243, 247],
                info: [0, 113, 151],
                success: [88, 117, 57],
                warning: [140, 108, 62],
                danger: [245, 42, 101],
                text_primary: [39, 52, 91],
                text_secondary: [76, 88, 130],
                text_muted: [124, 132, 168],
                swap_chart: [152, 84, 203],
                dark_masthead_override: false,
            },
            ThemeId::Dracula => ThemeSpec {
                canvas_bg: [40, 42, 54],
                masthead_bg: [33, 34, 44],
                sidebar_bg: [48, 50, 65],
                card_bg: [52, 55, 70],
                card_elevated: [68, 71, 90],
                well_bg: [33, 34, 44],
                border: [68, 71, 90],
                border_strong: [98, 114, 164],
                accent: [189, 147, 249],
                accent_hover: [255, 121, 198],
                accent_fg: [33, 34, 44],
                info: [139, 233, 253],
                success: [80, 250, 123],
                warning: [241, 250, 140],
                danger: [255, 85, 85],
                text_primary: [248, 248, 242],
                text_secondary: [191, 196, 223],
                text_muted: [98, 114, 164],
                swap_chart: [255, 121, 198],
                dark_masthead_override: false,
            },
            ThemeId::Nord => ThemeSpec {
                canvas_bg: [46, 52, 64],
                masthead_bg: [36, 41, 51],
                sidebar_bg: [52, 59, 73],
                card_bg: [59, 66, 82],
                card_elevated: [67, 76, 94],
                well_bg: [39, 44, 54],
                border: [67, 76, 94],
                border_strong: [76, 86, 106],
                accent: [136, 192, 208],
                accent_hover: [143, 188, 187],
                accent_fg: [36, 41, 51],
                info: [129, 161, 193],
                success: [163, 190, 140],
                warning: [235, 203, 139],
                danger: [191, 97, 106],
                text_primary: [236, 239, 244],
                text_secondary: [216, 222, 233],
                text_muted: [123, 136, 161],
                swap_chart: [180, 142, 173],
                dark_masthead_override: false,
            },
            ThemeId::Gruvbox => ThemeSpec {
                canvas_bg: [40, 40, 40],
                masthead_bg: [29, 32, 33],
                sidebar_bg: [46, 44, 43],
                card_bg: [50, 48, 47],
                card_elevated: [60, 56, 54],
                well_bg: [29, 32, 33],
                border: [80, 73, 69],
                border_strong: [102, 92, 84],
                accent: [215, 153, 33],
                accent_hover: [250, 189, 47],
                accent_fg: [29, 32, 33],
                info: [131, 165, 152],
                success: [184, 187, 38],
                warning: [250, 189, 47],
                danger: [251, 73, 52],
                text_primary: [235, 219, 178],
                text_secondary: [213, 196, 161],
                text_muted: [146, 131, 116],
                swap_chart: [211, 134, 155],
                dark_masthead_override: false,
            },
            ThemeId::GruvboxLight => ThemeSpec {
                canvas_bg: [251, 241, 199],
                masthead_bg: [235, 219, 178],
                sidebar_bg: [242, 229, 188],
                card_bg: [255, 248, 220],
                card_elevated: [235, 219, 178],
                well_bg: [242, 229, 188],
                border: [213, 196, 161],
                border_strong: [189, 174, 147],
                accent: [7, 102, 120],
                accent_hover: [66, 123, 88],
                accent_fg: [251, 241, 199],
                info: [69, 133, 136],
                success: [121, 116, 14],
                warning: [181, 118, 20],
                danger: [157, 0, 6],
                text_primary: [40, 40, 40],
                text_secondary: [80, 73, 69],
                text_muted: [124, 111, 100],
                swap_chart: [143, 63, 113],
                dark_masthead_override: false,
            },
            ThemeId::OneDark => ThemeSpec {
                canvas_bg: [40, 44, 52],
                masthead_bg: [33, 37, 43],
                sidebar_bg: [44, 49, 58],
                card_bg: [49, 54, 64],
                card_elevated: [58, 64, 76],
                well_bg: [33, 37, 43],
                border: [62, 68, 81],
                border_strong: [75, 82, 99],
                accent: [97, 175, 239],
                accent_hover: [125, 192, 247],
                accent_fg: [33, 37, 43],
                info: [86, 182, 194],
                success: [152, 195, 121],
                warning: [229, 192, 123],
                danger: [224, 108, 117],
                text_primary: [215, 218, 224],
                text_secondary: [171, 178, 191],
                text_muted: [92, 99, 112],
                swap_chart: [198, 120, 221],
                dark_masthead_override: false,
            },
            ThemeId::OneLight => ThemeSpec {
                canvas_bg: [250, 250, 250],
                masthead_bg: [234, 234, 236],
                sidebar_bg: [243, 243, 245],
                card_bg: [255, 255, 255],
                card_elevated: [236, 236, 238],
                well_bg: [240, 240, 241],
                border: [224, 224, 226],
                border_strong: [200, 203, 212],
                accent: [64, 120, 242],
                accent_hover: [43, 99, 220],
                accent_fg: [250, 250, 250],
                info: [1, 132, 188],
                success: [80, 161, 79],
                warning: [193, 132, 1],
                danger: [228, 86, 73],
                text_primary: [32, 34, 40],
                text_secondary: [74, 77, 87],
                text_muted: [139, 141, 148],
                swap_chart: [166, 38, 164],
                dark_masthead_override: false,
            },
            ThemeId::Solarized => ThemeSpec {
                canvas_bg: [0, 43, 54],
                masthead_bg: [0, 33, 43],
                sidebar_bg: [4, 48, 60],
                card_bg: [7, 54, 66],
                card_elevated: [11, 61, 74],
                well_bg: [0, 33, 43],
                border: [22, 74, 87],
                border_strong: [43, 97, 110],
                accent: [38, 139, 210],
                accent_hover: [42, 161, 152],
                accent_fg: [253, 246, 227],
                info: [42, 161, 152],
                success: [133, 153, 0],
                warning: [181, 137, 0],
                danger: [220, 50, 47],
                text_primary: [238, 232, 213],
                text_secondary: [147, 161, 161],
                text_muted: [101, 123, 131],
                swap_chart: [108, 113, 196],
                dark_masthead_override: false,
            },
            ThemeId::SolarizedLight => ThemeSpec {
                canvas_bg: [253, 246, 227],
                masthead_bg: [230, 222, 200],
                sidebar_bg: [244, 238, 219],
                card_bg: [255, 251, 240],
                card_elevated: [238, 232, 213],
                well_bg: [238, 232, 213],
                border: [214, 206, 184],
                border_strong: [182, 174, 150],
                accent: [38, 139, 210],
                accent_hover: [42, 161, 152],
                accent_fg: [253, 246, 227],
                info: [42, 161, 152],
                success: [133, 153, 0],
                warning: [181, 137, 0],
                danger: [220, 50, 47],
                text_primary: [7, 54, 66],
                text_secondary: [88, 110, 117],
                text_muted: [131, 148, 150],
                swap_chart: [108, 113, 196],
                dark_masthead_override: false,
            },
            ThemeId::Kanagawa => ThemeSpec {
                canvas_bg: [31, 31, 40],
                masthead_bg: [22, 22, 29],
                sidebar_bg: [37, 37, 50],
                card_bg: [42, 42, 55],
                card_elevated: [54, 54, 70],
                well_bg: [22, 22, 29],
                border: [54, 54, 70],
                border_strong: [84, 84, 109],
                accent: [126, 156, 216],
                accent_hover: [127, 180, 202],
                accent_fg: [22, 22, 29],
                info: [127, 180, 202],
                success: [118, 148, 106],
                warning: [192, 163, 110],
                danger: [195, 64, 67],
                text_primary: [220, 215, 186],
                text_secondary: [183, 179, 157],
                text_muted: [114, 113, 105],
                swap_chart: [149, 127, 184],
                dark_masthead_override: false,
            },
            ThemeId::KanagawaLotus => ThemeSpec {
                canvas_bg: [242, 236, 188],
                masthead_bg: [223, 215, 168],
                sidebar_bg: [234, 226, 182],
                card_bg: [250, 245, 213],
                card_elevated: [229, 221, 176],
                well_bg: [229, 221, 176],
                border: [203, 196, 164],
                border_strong: [171, 163, 132],
                accent: [77, 105, 155],
                accent_hover: [94, 133, 122],
                accent_fg: [250, 245, 213],
                info: [90, 119, 133],
                success: [111, 137, 78],
                warning: [119, 113, 63],
                danger: [200, 64, 83],
                text_primary: [42, 42, 55],
                text_secondary: [84, 84, 100],
                text_muted: [119, 115, 106],
                swap_chart: [160, 113, 165],
                dark_masthead_override: false,
            },
            ThemeId::RosePine => ThemeSpec {
                canvas_bg: [25, 23, 36],
                masthead_bg: [18, 16, 26],
                sidebar_bg: [31, 29, 46],
                card_bg: [38, 35, 58],
                card_elevated: [49, 47, 69],
                well_bg: [20, 18, 31],
                border: [49, 47, 69],
                border_strong: [64, 61, 82],
                accent: [196, 167, 231],
                accent_hover: [235, 188, 186],
                accent_fg: [25, 23, 36],
                info: [126, 184, 208],
                success: [156, 207, 216],
                warning: [246, 193, 119],
                danger: [235, 111, 146],
                text_primary: [224, 222, 244],
                text_secondary: [144, 140, 170],
                text_muted: [110, 106, 134],
                swap_chart: [235, 188, 186],
                dark_masthead_override: false,
            },
            ThemeId::RosePineDawn => ThemeSpec {
                canvas_bg: [250, 244, 237],
                masthead_bg: [236, 227, 218],
                sidebar_bg: [244, 236, 228],
                card_bg: [255, 250, 243],
                card_elevated: [242, 233, 225],
                well_bg: [242, 233, 225],
                border: [226, 217, 209],
                border_strong: [206, 196, 188],
                accent: [144, 122, 169],
                accent_hover: [215, 130, 126],
                accent_fg: [255, 250, 243],
                info: [40, 105, 131],
                success: [86, 148, 159],
                warning: [234, 157, 52],
                danger: [180, 99, 122],
                text_primary: [70, 66, 97],
                text_secondary: [105, 100, 132],
                text_muted: [152, 147, 165],
                swap_chart: [215, 130, 126],
                dark_masthead_override: false,
            },
            ThemeId::Vesper => ThemeSpec {
                canvas_bg: [16, 16, 16],
                masthead_bg: [10, 10, 10],
                sidebar_bg: [21, 21, 21],
                card_bg: [26, 26, 26],
                card_elevated: [35, 35, 35],
                well_bg: [12, 12, 12],
                border: [40, 40, 40],
                border_strong: [56, 56, 56],
                accent: [255, 199, 153],
                accent_hover: [255, 216, 184],
                accent_fg: [16, 16, 16],
                info: [153, 255, 228],
                success: [153, 255, 228],
                warning: [255, 199, 153],
                danger: [255, 128, 128],
                text_primary: [255, 255, 255],
                text_secondary: [176, 176, 176],
                text_muted: [112, 112, 112],
                swap_chart: [209, 168, 255],
                dark_masthead_override: false,
            },
        };
        spec_to_palette(theme_id, text_scale, spec)
    }

    /// Scales a base font size in points by the active `text_scale`.
    #[inline]
    pub fn pt(&self, base_pt: f32) -> f32 {
        (base_pt * self.text_scale).clamp(8.0, 36.0)
    }

    pub fn tone_colors(&self, tone: StatusTone) -> (Color32, Color32) {
        let base_fg = match tone {
            StatusTone::Success => self.success,
            StatusTone::Warning => self.warning,
            StatusTone::Danger => self.danger,
            StatusTone::Info => self.info,
            StatusTone::Accent => self.accent,
            StatusTone::Neutral => self.text_secondary,
        };
        let alpha = if self.mode == ThemeMode::Dark { 34 } else { 26 };
        let bg = composite_alpha_over(base_fg, self.card_bg, alpha);
        let fg =
            ensure_contrast_against(base_fg, &[bg, self.card_bg, self.well_bg], self.mode, 4.6);
        (fg, bg)
    }
}

/// Applies the selected `ThemeId` and `text_scale` to `egui::Context`.
pub fn apply_theme(ctx: &egui::Context, theme_id: ThemeId, text_scale: f32) -> CockpitPalette {
    let p = CockpitPalette::for_theme(theme_id, text_scale);
    let mut style = Style::default();

    let mut visuals = if p.mode == ThemeMode::Dark {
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

    let hover_bg = if p.mode == ThemeMode::Dark {
        p.card_elevated.linear_multiply(1.08)
    } else {
        p.card_elevated.linear_multiply(0.94)
    };
    visuals.widgets.hovered.bg_fill = hover_bg;
    visuals.widgets.hovered.weak_bg_fill = hover_bg;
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
        FontId::new(p.pt(19.0), FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(p.pt(13.5), FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(p.pt(13.0), FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(p.pt(12.5), FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(p.pt(11.5), FontFamily::Proportional),
    );

    let egui_theme = match p.mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    };
    ctx.set_theme(egui_theme);
    ctx.set_style_of(egui_theme, style);
    p
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn all_themes_have_unique_labels_symmetric_pairs_and_legible_contrast() {
        let mut labels = HashSet::new();
        for &id in &ThemeId::ALL {
            assert!(labels.insert(id.label()), "duplicate label for {id:?}");
            if let Some(sib) = id.paired_sibling() {
                assert_ne!(id.is_dark(), sib.is_dark());
                assert_eq!(sib.paired_sibling(), Some(id));
            }

            let raw = serde_json::to_string(&id).unwrap();
            let decoded: ThemeId = serde_json::from_str(&raw).unwrap();
            assert_eq!(decoded, id);

            let pal = CockpitPalette::for_theme(id, 1.0);
            assert!(
                contrast_ratio(pal.text_primary, pal.card_bg) >= 4.5,
                "insufficient body contrast for {:?}",
                id
            );
            assert!(
                contrast_ratio(pal.text_secondary, pal.card_bg) >= 4.5,
                "insufficient secondary contrast for {:?}",
                id
            );
            assert!(
                contrast_ratio(pal.text_muted, pal.card_bg) >= 4.5,
                "insufficient muted/card_bg contrast for {:?}",
                id
            );
            assert!(
                contrast_ratio(pal.text_muted, pal.well_bg) >= 4.5,
                "insufficient muted/well_bg contrast for {:?}",
                id
            );
            assert!(
                contrast_ratio(pal.masthead_text, pal.masthead_bg) >= 4.5,
                "insufficient masthead contrast for {:?}",
                id
            );
            assert!(
                contrast_ratio(pal.accent_fg, pal.accent) >= 4.5,
                "insufficient accent button contrast for {:?}",
                id
            );
            for tone in [
                StatusTone::Success,
                StatusTone::Warning,
                StatusTone::Danger,
                StatusTone::Info,
                StatusTone::Accent,
                StatusTone::Neutral,
            ] {
                let (fg, bg) = pal.tone_colors(tone);
                assert!(
                    contrast_ratio(fg, bg) >= 4.5,
                    "insufficient pill contrast for {:?}/{:?}: {:.2}:1",
                    id,
                    tone,
                    contrast_ratio(fg, bg)
                );
            }
        }

        let cat_alias: ThemeId = serde_json::from_str("\"catppuccin-mocha\"").unwrap();
        assert_eq!(cat_alias, ThemeId::Catppuccin);
        let sol_alias: ThemeId = serde_json::from_str("\"solarized-dark\"").unwrap();
        assert_eq!(sol_alias, ThemeId::Solarized);
    }

    #[test]
    fn scale_clamping_and_pt_scaling_work() {
        assert_eq!(clamp_text_scale(0.1), 0.80);
        assert_eq!(clamp_text_scale(3.0), 1.40);
        assert_eq!(clamp_text_scale(f32::NAN), 1.0);

        assert_eq!(clamp_ui_scale(0.1), 0.75);
        assert_eq!(clamp_ui_scale(5.0), 2.00);
        assert_eq!(clamp_ui_scale(f32::INFINITY), 1.0);

        let pal = CockpitPalette::for_theme(ThemeId::TokyoNight, 1.2);
        assert!((pal.pt(10.0) - 12.0).abs() < 1e-4);
        assert_eq!(pal.pt(2.0), 8.0);
    }
}
