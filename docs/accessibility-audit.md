# Cockpit 360 — Accessibility Audit

Date: 2026-12-06
Target: `cockpit-ui` (`v0.2.0`, `--features store`, Microsoft Store desktop build)
Methodology: Automated headless `egui` AccessKit tree & contrast audit ([a11y_tests.rs](../crates/cockpit-ui/tests/a11y_tests.rs)) run against isolated synthetic host fixtures at `1280x800`, plus direct source inspection of `crates/cockpit-ui/src/`.

> **Status summary:** Cockpit 360 exposes a populated AccessKit tree on all views and dialogs, has **zero unnamed interactive input widgets**, passes `egui_kittest::check_accessibility()` across every page and Settings tab, and renders **zero overlapping text runs** at `100%`, `150%`, and `175%` scale. Several measured WCAG 2.2 AA gaps remain open and are documented candidly below so neither Partner Center declarations nor user docs overstate conformance.

---

## 1. Automated Verification Command & Result

```bash
cargo test -p cockpit-ui --features store --locked --test a11y_tests -- --nocapture
```

Observed result: **`5 passed; 0 failed`** (`26.96s`):

1. `a11y_connection_manager_has_zero_unnamed_widgets` — Connection Manager (profiles list, Tailscale peers, SSH/WebSocket form inputs) exposes zero unnamed inputs.
2. `a11y_all_views_and_modals_pass_kittest_accessibility` — Every tab in `ViewTab::ALL` (`Overview` + `Hardware Info` subview, `Metrics`, `Systemd`, `Journal Logs`, `Storage`, `Network`, `Accounts`, `Updates`, `Terminal`, `Files`, `Plugins`), all four `SettingsTab::ALL` tabs (`Themes`, `Text & Scale`, `Workspace`, `Version`), and the `Ctrl+K` Quick Jump palette expose zero unnamed widgets.
3. `a11y_painted_telemetry_and_custom_surfaces_gap_audit` — Confirms semantic status text in AccessKit (`running`, `1 failed service(s) ->`, `UTC`, `web-prod-01`), measures custom-painter gaps (`3` of `76` Overview text runs unexposed), and pins splitter `Role::Unknown`.
4. `a11y_keyboard_navigation_shortcuts_and_zoom_census` — Verifies `Ctrl+K`, `Escape`, `Tab` focus advancement across navigation controls, and text census + overlap checks under scaling.
5. `a11y_wcag_contrast_audit_across_themes` — Computes WCAG 2.2 relative luminance contrast ratios across `CockpitDark`, `CockpitLight`, `StatusTone` chips, and `text_primary / card_bg` across all 19 `ThemeId::ALL` palettes.

---

## 2. Remediations Landed During Audit

Before this pass, multiple inputs and controls lacked AccessKit names or collided visually on compact viewports:

- **Input & control naming:** Added explicit `.accessible_name(...)` or `.labelled_by(...)` bindings across [settings.rs](../crates/cockpit-ui/src/settings.rs) (`Filter themes`, `Interface text size`, `Terminal font size`, `Overall app scale`), [app.rs](../crates/cockpit-ui/src/app.rs) (`Quick Jump filter`), [widgets.rs](../crates/cockpit-ui/src/widgets.rs) (`Pane resize handle`), [plugins.rs](../crates/cockpit-ui/src/views/plugins.rs), [overview.rs](../crates/cockpit-ui/src/views/overview.rs), [storage.rs](../crates/cockpit-ui/src/views/storage.rs), [network.rs](../crates/cockpit-ui/src/views/network.rs), [accounts.rs](../crates/cockpit-ui/src/views/accounts.rs), [terminal.rs](../crates/cockpit-ui/src/views/terminal.rs) (`Terminal shell` `ComboBox`), and multiline editors in [files.rs](../crates/cockpit-ui/src/views/files.rs), [logs.rs](../crates/cockpit-ui/src/views/logs.rs), [updates.rs](../crates/cockpit-ui/src/views/updates.rs), and [systemd.rs](../crates/cockpit-ui/src/views/systemd.rs).
- **Masthead overlap fix:** Replaced `ui.available_width()` with `ui.available_size_before_wrap().x` and a dynamic width threshold (`min_right_w`) in [app.rs](../crates/cockpit-ui/src/app.rs), fixing an observed overlap between `+ Connect Host` and `Admin (sudo)` at `1280x800` when multiple host tabs were open.

---

## 3. WCAG 2.2 Contrast Measurements

Measured via sRGB -> linear relative luminance (`0.2126*R + 0.7152*G + 0.0722*B`):

### Baseline Themes (`CockpitDark` & `CockpitLight`)

| Pair | `CockpitDark` | `CockpitLight` | WCAG 2.2 AA (`>= 4.5:1` normal text) |
|---|---:|---:|---|
| `text_primary / canvas_bg` | **16.95:1** | **16.00:1** | Pass (AAA) |
| `text_primary / card_bg` | **15.47:1** | **17.84:1** | Pass (AAA) |
| `text_primary / well_bg` | **17.24:1** | **15.52:1** | Pass (AAA) |
| `text_secondary / card_bg` | **6.68:1** | **7.28:1** | Pass |
| `masthead_text / masthead_bg` | **17.90:1** | **16.45:1** | Pass (AAA) |
| `masthead_muted / masthead_bg` | **9.64:1** | **8.86:1** | Pass (AAA) |
| `accent_fg / accent` | **7.61:1** | **4.94:1** | Pass |
| `accent / card_bg` | **7.73:1** | **4.94:1** | Pass |
| `success / card_bg` | **7.70:1** | **5.13:1** | Pass |
| `danger / card_bg` | **5.03:1** | **5.79:1** | Pass |
| `text_muted / card_bg` | **3.67:1** | **4.03:1** | **Below 4.5:1** (Open gap A-1) |
| `text_muted / well_bg` | **4.09:1** | **3.51:1** | **Below 4.5:1** (Open gap A-1) |

### Status Pills (`CockpitPalette::tone_colors`)

| Tone | `CockpitDark` | `CockpitLight` | Notes |
|---|---:|---:|---|
| `Success` | **8.31:1** | **3.84:1** | Light badge below 4.5:1 normal text (Open gap A-2) |
| `Warning` | **9.76:1** | **5.26:1** | Pass |
| `Danger` | **5.68:1** | **3.48:1** | Light badge below 4.5:1 normal text (Open gap A-2) |
| `Info` | **6.67:1** | **3.58:1** | Light badge below 4.5:1 normal text (Open gap A-2) |
| `Accent` | **8.33:1** | **3.98:1** | Light badge below 4.5:1 normal text (Open gap A-2) |

Across all 19 themes in `ThemeId::ALL`, `text_primary / card_bg` clears `4.5:1`.

---

## 4. Scaling & Layout Census (`1280x800`)

Measured with `a11y_keyboard_navigation_shortcuts_and_zoom_census` on `Overview`:

| Requested Zoom | Effective `ctx.zoom_factor()` | Visible Text Runs | Clipped Runs | Overlapping Runs | Notes |
|---:|---:|---:|---:|---:|---|
| `1.00` (100%) | `1.00` | `76` | `0` | `0` | Clean layout, zero clipping |
| `1.50` (150%) | `1.50` | `49` | `7` | `0` | Zero text overlap |
| `1.75` (175%) | `1.75` | `43` | `8` | `0` | App UI scale ceiling (`clamp_ui_scale`) |
| `2.00` (200%) | **`1.75`** | `43` | `8` | `0` | Clamped to `1.75` (`app.rs` syncs `live_zoom`) |

---

## 5. Documented Open Accessibility Gaps

1. **Gap A-1 — Muted text contrast below 4.5:1:** `text_muted` measures `3.67:1` (`card_bg`) / `4.09:1` (`well_bg`) in `CockpitDark` and `4.03:1` / `3.51:1` in `CockpitLight` (below WCAG 2.2 AA `4.5:1` for normal text).
2. **Gap A-2 — Light theme status pill text contrast:** `CockpitLight` status badges (`Success 3.84:1`, `Danger 3.48:1`, `Info 3.58:1`, `Accent 3.98:1`) sit between `3.4:1` and `4.0:1` against their tinted pill backgrounds.
3. **Gap A-3 — UI zoom ceiling at `175%`:** `clamp_ui_scale` caps overall `ui_scale` at `1.75` (`175%`). Re-enabling independent `text_scale` (`0.85..=1.60`) in Settings pushes effective text size past `200%`, though native `Ctrl+=` zoom alone stops at `175%`.
4. **Gap A-4 — Painter-only chart axes & tooltips:** On `Overview`, `3` of `76` text runs (`"0%"`, `"50%"`, `"100%"` axis labels in `time_series_chart`) and chart hover readouts are drawn directly on the canvas painter without AccessKit nodes.
5. **Gap A-5 — Pointer-only pane split handle:** `responsive_split` in [widgets.rs](../crates/cockpit-ui/src/widgets.rs) carries `.accessible_name("Pane resize handle")`, but uses `Sense::drag()` (`Role::Unknown`), supports pointer drag and double-click reset only, and has no keyboard arrow-key resizing.
6. **Gap A-6 — No live regions & canvas terminal narration:** Connection state transitions, toast/banner updates, and live PTY cell output in [terminal.rs](../crates/cockpit-ui/src/terminal.rs) do not currently emit AccessKit live-region change events.
7. **Gap A-7 — Platform screen reader check:** Automated checks exercised `egui`'s AccessKit tree on Linux; live Microsoft Narrator / Windows UI Automation walkthrough on Windows 11 remains to be performed alongside hosted WACK / release QA.
