use std::num::NonZeroU16;
use std::sync::Arc;

use egui::{
    Color32, FontId, Galley, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand,
    text::LayoutJob,
};

use crate::theme::CockpitPalette;

#[derive(Clone)]
struct CachedRow {
    galley: Arc<Galley>,
    bg_spans: Vec<(u16, u16, Color32)>,
}

/// Interactive VT100/ANSI terminal widget backed by `vt100::Parser` with cached
/// per-row `Galley` rendering, scrollback, bracketed paste, and full PTY key support.
pub struct TerminalEmulator {
    parser: vt100::Parser,
    rows: u16,
    cols: u16,
    generation: u64,
    cached_gen: u64,
    cached_cols: u16,
    cached_rows: u16,
    cached_font_bits: u32,
    cached_theme_hash: u64,
    cached_rows_data: Vec<CachedRow>,
}

impl TerminalEmulator {
    pub fn new(rows: u16, cols: u16) -> Self {
        let r = NonZeroU16::new(rows.max(4)).unwrap();
        let c = NonZeroU16::new(cols.max(10)).unwrap();
        Self {
            parser: vt100::Parser::new(r, c, 2000),
            rows: r.get(),
            cols: c.get(),
            generation: 1,
            cached_gen: 0,
            cached_cols: 0,
            cached_rows: 0,
            cached_font_bits: 0,
            cached_theme_hash: 0,
            cached_rows_data: Vec::new(),
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn scrollback_offset(&self) -> usize {
        self.parser.screen().scrollback()
    }

    pub fn screen_contents(&self) -> String {
        self.parser.screen().contents()
    }

    pub fn jump_to_bottom(&mut self) {
        if self.parser.screen().scrollback() > 0 {
            self.parser.screen_mut().set_scrollback(0);
            self.generation = self.generation.wrapping_add(1);
        }
    }

    pub fn process_bytes(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.parser.process(bytes);
            self.generation = self.generation.wrapping_add(1);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.rows, self.cols);
    }

    pub fn resize_if_needed(&mut self, cols: u16, rows: u16) -> bool {
        let cols = cols.max(10);
        let rows = rows.max(4);
        if cols == self.cols && rows == self.rows {
            return false;
        }
        self.cols = cols;
        self.rows = rows;
        let r = NonZeroU16::new(rows).unwrap();
        let c = NonZeroU16::new(cols).unwrap();
        self.parser.set_size(r, c);
        self.generation = self.generation.wrapping_add(1);
        true
    }

    pub fn scroll_by(&mut self, delta_lines: isize) {
        let cur = self.parser.screen().scrollback();
        let next = if delta_lines >= 0 {
            cur.saturating_add(delta_lines as usize)
        } else {
            cur.saturating_sub((-delta_lines) as usize)
        };
        let clamped = next.min(self.parser.screen().scrollback_len());
        if clamped != cur {
            self.parser.screen_mut().set_scrollback(clamped);
            self.generation = self.generation.wrapping_add(1);
        }
    }

    fn ensure_row_cache(
        &mut self,
        painter: &egui::Painter,
        font: &FontId,
        fg_default: Color32,
        bg_default: Color32,
        is_dark: bool,
    ) {
        let font_bits = font.size.to_bits();
        let fg_a = fg_default.to_array();
        let bg_a = bg_default.to_array();
        let theme_hash = u64::from_le_bytes([
            fg_a[0],
            fg_a[1],
            fg_a[2],
            bg_a[0],
            bg_a[1],
            bg_a[2],
            u8::from(is_dark),
            0x5A,
        ]);
        if self.cached_gen == self.generation
            && self.cached_cols == self.cols
            && self.cached_rows == self.rows
            && self.cached_font_bits == font_bits
            && self.cached_theme_hash == theme_hash
            && self.cached_rows_data.len() == self.rows as usize
        {
            return;
        }

        self.cached_rows_data.clear();
        self.cached_rows_data.reserve(self.rows as usize);

        let screen = self.parser.screen();
        for row in 0..self.rows {
            let mut job = LayoutJob::default();
            let mut run_text = String::with_capacity(self.cols as usize);
            let mut run_fg = fg_default;
            let mut first = true;
            let mut bg_spans: Vec<(u16, u16, Color32)> = Vec::new();
            let mut open_bg: Option<(u16, Color32)> = None;

            for col in 0..self.cols {
                let Some(cell) = screen.cell(row, col) else {
                    if let Some((start_c, color)) = open_bg.take() {
                        bg_spans.push((start_c, col, color));
                    }
                    continue;
                };

                let (mut fg, mut bg) = (
                    vt_color_to_egui(cell.fgcolor(), fg_default, cell.bold(), is_dark),
                    vt_color_to_egui(cell.bgcolor(), bg_default, false, is_dark),
                );
                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.dim() {
                    fg = fg.linear_multiply(0.65);
                }

                if bg != bg_default {
                    match open_bg {
                        Some((_, prev_bg)) if prev_bg == bg => {}
                        Some((start_c, prev_bg)) => {
                            bg_spans.push((start_c, col, prev_bg));
                            open_bg = Some((col, bg));
                        }
                        None => {
                            open_bg = Some((col, bg));
                        }
                    }
                } else if let Some((start_c, prev_bg)) = open_bg.take() {
                    bg_spans.push((start_c, col, prev_bg));
                }

                if cell.is_wide_continuation() {
                    continue;
                }

                let ch = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };

                if first {
                    run_fg = fg;
                    first = false;
                } else if fg != run_fg {
                    job.append(
                        &run_text,
                        0.0,
                        egui::TextFormat::simple(font.clone(), run_fg),
                    );
                    run_text.clear();
                    run_fg = fg;
                }
                run_text.push_str(ch);
            }

            if let Some((start_c, prev_bg)) = open_bg.take() {
                bg_spans.push((start_c, self.cols, prev_bg));
            }
            if !run_text.is_empty() {
                job.append(
                    &run_text,
                    0.0,
                    egui::TextFormat::simple(font.clone(), run_fg),
                );
            }

            let galley = painter.layout_job(job);
            self.cached_rows_data.push(CachedRow { galley, bg_spans });
        }

        self.cached_gen = self.generation;
        self.cached_cols = self.cols;
        self.cached_rows = self.rows;
        self.cached_font_bits = font_bits;
        self.cached_theme_hash = theme_hash;
    }

    /// Renders the terminal screen at default 13.5px font and returns `(input_bytes, optional_new_size)`.
    pub fn ui(&mut self, ui: &mut Ui, focused: &mut bool) -> (Vec<u8>, Option<(u16, u16)>) {
        self.ui_with_font_size(ui, focused, 13.5)
    }

    /// Renders the terminal screen at `font_size` using default dark colors.
    pub fn ui_with_font_size(
        &mut self,
        ui: &mut Ui,
        focused: &mut bool,
        font_size: f32,
    ) -> (Vec<u8>, Option<(u16, u16)>) {
        self.ui_with_colors(
            ui,
            focused,
            font_size,
            Color32::from_rgb(16, 19, 24),
            Color32::from_rgb(225, 230, 238),
            Color32::from_rgb(96, 175, 255),
            true,
        )
    }

    /// Renders the terminal screen at `font_size` styled with the active [`CockpitPalette`].
    pub fn ui_with_palette(
        &mut self,
        ui: &mut Ui,
        focused: &mut bool,
        font_size: f32,
        palette: &CockpitPalette,
    ) -> (Vec<u8>, Option<(u16, u16)>) {
        let is_dark = is_color_dark(palette.term_bg);
        self.ui_with_colors(
            ui,
            focused,
            font_size,
            palette.term_bg,
            palette.term_fg,
            palette.term_cursor,
            is_dark,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn ui_with_colors(
        &mut self,
        ui: &mut Ui,
        focused: &mut bool,
        font_size: f32,
        bg_default: Color32,
        fg_default: Color32,
        cursor_accent: Color32,
        is_dark: bool,
    ) -> (Vec<u8>, Option<(u16, u16)>) {
        let font = FontId::monospace(font_size.clamp(9.0, 24.0));
        let char_w = ui.fonts_mut(|f| f.glyph_width(&font, 'M')).max(7.5);
        let row_h = ui.fonts_mut(|f| f.row_height(&font)).max(16.0);

        let raw_avail = ui.available_size();
        let avail = Vec2::new(
            if raw_avail.x.is_finite() {
                raw_avail.x
            } else {
                (self.cols as f32 * char_w + 12.0).clamp(320.0, 960.0)
            },
            if raw_avail.y.is_finite() {
                raw_avail.y
            } else {
                (self.rows as f32 * row_h + 12.0).clamp(200.0, 480.0)
            },
        );
        let target_cols = (((avail.x - 12.0).max(char_w * 12.0)) / char_w).floor() as u16;
        let target_rows = (((avail.y - 12.0).max(row_h * 4.0)) / row_h).floor() as u16;
        let resized = if self.resize_if_needed(target_cols.min(300), target_rows.min(120)) {
            Some((self.cols, self.rows))
        } else {
            None
        };

        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(
                avail.x.max(char_w * 12.0 + 12.0),
                avail.y.max(row_h * 4.0 + 12.0),
            ),
            Sense::click(),
        );

        if response.clicked() {
            response.request_focus();
        }
        *focused = response.has_focus();

        // Mouse-wheel scrollback over terminal area.
        if response.hovered() {
            let scroll_y = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                        _ => None,
                    })
                    .sum::<f32>()
            });
            if scroll_y.abs() > 0.1 {
                let lines = (scroll_y / 16.0).round() as isize;
                let lines = if lines == 0 {
                    if scroll_y > 0.0 { 3 } else { -3 }
                } else {
                    lines * 3
                };
                self.scroll_by(lines);
            }
        }

        let border_color = if *focused {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke.color
        };

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, bg_default);
        painter.rect_stroke(
            rect,
            4.0,
            egui::Stroke::new(1.0, border_color),
            egui::StrokeKind::Inside,
        );

        self.ensure_row_cache(&painter, &font, fg_default, bg_default, is_dark);

        let origin = rect.min + Vec2::new(6.0, 6.0);
        let screen = self.parser.screen();
        let (cur_row, cur_col) = screen.cursor_position();
        let hide_cursor = screen.hide_cursor() || screen.scrollback() > 0;
        let bracketed_paste = screen.bracketed_paste();
        let scrollback = screen.scrollback();

        for (row_idx, cached) in self.cached_rows_data.iter().enumerate() {
            let y = origin.y + row_idx as f32 * row_h;
            for &(start_c, end_c, bg) in &cached.bg_spans {
                let span_rect = Rect::from_min_size(
                    Pos2::new(origin.x + start_c as f32 * char_w, y),
                    Vec2::new((end_c - start_c) as f32 * char_w, row_h),
                );
                painter.rect_filled(span_rect, 0.0, bg);
            }
            if !hide_cursor && row_idx as u16 == cur_row {
                let cur_rect = Rect::from_min_size(
                    Pos2::new(origin.x + cur_col as f32 * char_w, y),
                    Vec2::new(char_w, row_h),
                );
                let c = if *focused {
                    Color32::from_rgba_unmultiplied(
                        cursor_accent.r(),
                        cursor_accent.g(),
                        cursor_accent.b(),
                        145,
                    )
                } else {
                    Color32::from_rgba_unmultiplied(
                        fg_default.r(),
                        fg_default.g(),
                        fg_default.b(),
                        55,
                    )
                };
                painter.rect_filled(cur_rect, 1.0, c);
            }
            painter.galley(
                Pos2::new(origin.x, y),
                Arc::clone(&cached.galley),
                fg_default,
            );
        }

        if scrollback > 0 {
            painter.text(
                rect.right_top() + Vec2::new(-10.0, 8.0),
                egui::Align2::RIGHT_TOP,
                format!("Scrollback: +{scrollback} lines"),
                FontId::proportional(11.0),
                Color32::from_rgb(255, 193, 7),
            );
        }

        let accessible_summary =
            accessible_screen_summary(&self.cached_rows_data, cur_row, cur_col, scrollback);
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(
                egui::Role::Terminal,
                response.enabled(),
                "Interactive SSH terminal",
            );
            info.current_text_value = Some(accessible_summary.clone());
            info
        });
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_live(egui::accesskit::Live::Polite);
        });

        let mut input = Vec::new();
        if *focused {
            ui.memory_mut(|mem| {
                mem.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });

            let mut copy_requested = false;
            let mut paste_requested = false;
            let mut scroll_delta: isize = 0;

            ui.input(|i| {
                for ev in &i.events {
                    match ev {
                        egui::Event::Key {
                            key: Key::C,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.ctrl && modifiers.shift => {
                            copy_requested = true;
                        }
                        egui::Event::Key {
                            key: Key::V,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.ctrl && modifiers.shift => {
                            paste_requested = true;
                        }
                        egui::Event::Key {
                            key: Key::PageUp,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.shift => {
                            scroll_delta += (self.rows as isize / 2).max(4);
                        }
                        egui::Event::Key {
                            key: Key::PageDown,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.shift => {
                            scroll_delta -= (self.rows as isize / 2).max(4);
                        }
                        _ => collect_event_bytes(ev, bracketed_paste, &mut input),
                    }
                }
            });

            if copy_requested {
                ui.ctx().copy_text(self.parser.screen().contents());
            }
            if paste_requested {
                ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            if scroll_delta != 0 {
                self.scroll_by(scroll_delta);
            } else if !input.is_empty() && self.parser.screen().scrollback() > 0 {
                self.parser.screen_mut().set_scrollback(0);
                self.generation = self.generation.wrapping_add(1);
            }
        } else {
            painter.text(
                rect.right_bottom() - Vec2::new(10.0, 8.0),
                egui::Align2::RIGHT_BOTTOM,
                "Click terminal to focus",
                FontId::proportional(11.0),
                Color32::from_gray(140),
            );
        }

        (input, resized)
    }
}

fn collect_event_bytes(ev: &egui::Event, bracketed_paste: bool, out: &mut Vec<u8>) {
    match ev {
        egui::Event::Text(text) => {
            out.extend_from_slice(text.as_bytes());
        }
        egui::Event::Paste(text) => {
            if bracketed_paste {
                out.extend_from_slice(b"\x1b[200~");
                out.extend_from_slice(text.as_bytes());
                out.extend_from_slice(b"\x1b[201~");
            } else {
                out.extend_from_slice(text.as_bytes());
            }
        }
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            if let Some(seq) = key_to_ansi(*key, *modifiers) {
                out.extend_from_slice(seq);
            } else if modifiers.alt
                && !modifiers.ctrl
                && let Some(ch) = key_to_ascii_lower(*key, modifiers.shift)
            {
                out.push(0x1b);
                out.push(ch);
            }
        }
        _ => {}
    }
}

fn accessible_screen_summary(
    rows_data: &[CachedRow],
    cur_row: u16,
    cur_col: u16,
    scrollback: usize,
) -> String {
    const MAX_LINES: usize = 12;
    const MAX_CHARS: usize = 1500;

    let mut lines: Vec<&str> = rows_data
        .iter()
        .map(|r| r.galley.text().trim_end())
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() > MAX_LINES {
        let start = lines.len() - MAX_LINES;
        lines.drain(..start);
    }

    let mut out = if lines.is_empty() {
        "Empty terminal buffer".to_owned()
    } else {
        lines.join("\n")
    };
    if out.chars().count() > MAX_CHARS {
        let truncated: String = out
            .chars()
            .rev()
            .take(MAX_CHARS)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        out = format!("...{truncated}");
    }
    if scrollback > 0 {
        out.push_str(&format!(
            "\n(Scrollback +{scrollback} lines, cursor row {}, column {})",
            cur_row + 1,
            cur_col + 1
        ));
    } else {
        out.push_str(&format!(
            "\n(Cursor row {}, column {})",
            cur_row + 1,
            cur_col + 1
        ));
    }
    out
}

fn key_to_ascii_lower(key: Key, shift: bool) -> Option<u8> {
    let base = match key {
        Key::A => b'a',
        Key::B => b'b',
        Key::C => b'c',
        Key::D => b'd',
        Key::E => b'e',
        Key::F => b'f',
        Key::G => b'g',
        Key::H => b'h',
        Key::I => b'i',
        Key::J => b'j',
        Key::K => b'k',
        Key::L => b'l',
        Key::M => b'm',
        Key::N => b'n',
        Key::O => b'o',
        Key::P => b'p',
        Key::Q => b'q',
        Key::R => b'r',
        Key::S => b's',
        Key::T => b't',
        Key::U => b'u',
        Key::V => b'v',
        Key::W => b'w',
        Key::X => b'x',
        Key::Y => b'y',
        Key::Z => b'z',
        Key::Num0 => b'0',
        Key::Num1 => b'1',
        Key::Num2 => b'2',
        Key::Num3 => b'3',
        Key::Num4 => b'4',
        Key::Num5 => b'5',
        Key::Num6 => b'6',
        Key::Num7 => b'7',
        Key::Num8 => b'8',
        Key::Num9 => b'9',
        Key::Minus => return Some(if shift { b'_' } else { b'-' }),
        Key::Equals => return Some(if shift { b'+' } else { b'=' }),
        Key::Slash => return Some(if shift { b'?' } else { b'/' }),
        Key::Period => return Some(if shift { b'>' } else { b'.' }),
        _ => return None,
    };
    if shift && base.is_ascii_lowercase() {
        Some(base.to_ascii_uppercase())
    } else {
        Some(base)
    }
}

fn key_to_ansi(key: Key, mods: Modifiers) -> Option<&'static [u8]> {
    if mods.ctrl && !mods.alt {
        return match key {
            Key::A => Some(b"\x01"),
            Key::B => Some(b"\x02"),
            Key::C => Some(b"\x03"),
            Key::D => Some(b"\x04"),
            Key::E => Some(b"\x05"),
            Key::F => Some(b"\x06"),
            Key::G => Some(b"\x07"),
            Key::H => Some(b"\x08"),
            Key::K => Some(b"\x0b"),
            Key::L => Some(b"\x0c"),
            Key::N => Some(b"\x0e"),
            Key::P => Some(b"\x10"),
            Key::R => Some(b"\x12"),
            Key::U => Some(b"\x15"),
            Key::W => Some(b"\x17"),
            Key::Z => Some(b"\x1a"),
            Key::OpenBracket => Some(b"\x1b"),
            Key::Backslash => Some(b"\x1c"),
            Key::CloseBracket => Some(b"\x1d"),
            _ => None,
        };
    }

    match key {
        Key::Enter => Some(b"\r"),
        Key::Backspace => Some(if mods.alt { b"\x1b\x7f" } else { b"\x7f" }),
        Key::Tab => Some(if mods.shift { b"\x1b[Z" } else { b"\t" }),
        Key::Escape => Some(b"\x1b"),
        Key::ArrowUp => Some(b"\x1b[A"),
        Key::ArrowDown => Some(b"\x1b[B"),
        Key::ArrowRight => Some(b"\x1b[C"),
        Key::ArrowLeft => Some(b"\x1b[D"),
        Key::Home => Some(b"\x1b[H"),
        Key::End => Some(b"\x1b[F"),
        Key::PageUp => Some(b"\x1b[5~"),
        Key::PageDown => Some(b"\x1b[6~"),
        Key::Delete => Some(b"\x1b[3~"),
        Key::Insert => Some(b"\x1b[2~"),
        Key::F1 => Some(b"\x1bOP"),
        Key::F2 => Some(b"\x1bOQ"),
        Key::F3 => Some(b"\x1bOR"),
        Key::F4 => Some(b"\x1bOS"),
        Key::F5 => Some(b"\x1b[15~"),
        Key::F6 => Some(b"\x1b[17~"),
        Key::F7 => Some(b"\x1b[18~"),
        Key::F8 => Some(b"\x1b[19~"),
        Key::F9 => Some(b"\x1b[20~"),
        Key::F10 => Some(b"\x1b[21~"),
        Key::F11 => Some(b"\x1b[23~"),
        Key::F12 => Some(b"\x1b[24~"),
        _ => None,
    }
}

fn is_color_dark(c: Color32) -> bool {
    let luma = 0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b());
    luma < 128.0
}

fn vt_color_to_egui(c: vt100::Color, default: Color32, bold: bool, is_dark: bool) -> Color32 {
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(idx) => {
            let idx = if bold && idx < 8 { idx + 8 } else { idx };
            ansi_256_color(idx, is_dark)
        }
    }
}

fn ansi_256_color(idx: u8, is_dark: bool) -> Color32 {
    const ANSI_16_DARK: [[u8; 3]; 16] = [
        [24, 26, 31],
        [224, 108, 117],
        [152, 195, 121],
        [229, 192, 123],
        [97, 175, 239],
        [198, 120, 221],
        [86, 182, 194],
        [205, 211, 222],
        [92, 99, 112],
        [240, 128, 138],
        [173, 214, 143],
        [245, 210, 145],
        [124, 195, 255],
        [218, 146, 240],
        [114, 209, 222],
        [245, 247, 250],
    ];
    const ANSI_16_LIGHT: [[u8; 3]; 16] = [
        [232, 234, 238],
        [201, 48, 56],
        [56, 134, 48],
        [168, 112, 12],
        [28, 102, 204],
        [146, 56, 176],
        [18, 126, 140],
        [56, 62, 74],
        [130, 136, 150],
        [182, 32, 42],
        [40, 112, 36],
        [140, 90, 8],
        [20, 84, 182],
        [122, 40, 152],
        [12, 104, 118],
        [24, 28, 36],
    ];
    match idx {
        0..=15 => {
            let table = if is_dark {
                &ANSI_16_DARK
            } else {
                &ANSI_16_LIGHT
            };
            let [r, g, b] = table[idx as usize];
            Color32::from_rgb(r, g, b)
        }
        16..=231 => {
            let n = idx - 16;
            let r = (n / 36) % 6;
            let g = (n / 6) % 6;
            let b = n % 6;
            let map = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(map(r), map(g), map(b))
        }
        232..=255 => {
            let v = 8 + (idx - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bracketed_paste_and_function_keys_encode_properly() {
        let mut out = Vec::new();
        collect_event_bytes(&egui::Event::Paste("echo hi".into()), true, &mut out);
        assert_eq!(out, b"\x1b[200~echo hi\x1b[201~");

        out.clear();
        collect_event_bytes(
            &egui::Event::Key {
                key: Key::F5,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            false,
            &mut out,
        );
        assert_eq!(out, b"\x1b[15~");
    }

    #[test]
    fn generation_advances_on_output_and_scrollback() {
        let mut term = TerminalEmulator::new(24, 80);
        let g0 = term.generation();
        for i in 0..40 {
            term.process_bytes(format!("line {i}\r\n").as_bytes());
        }
        let g1 = term.generation();
        assert!(g1 > g0);

        term.scroll_by(5);
        assert_eq!(term.scrollback_offset(), 5);
        assert!(term.generation() > g1);
    }
}
