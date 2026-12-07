# Cockpit 360 — Accessibility Audit

Date: 2026-12-07
Target: `cockpit-ui` (`v0.2.1` / `feat/post-v021-hardening`, `--features store`, Microsoft Store desktop build)
Methodology: Automated headless `egui` AccessKit tree & contrast audit ([a11y_tests.rs](../crates/cockpit-ui/tests/a11y_tests.rs)) run against isolated synthetic host fixtures at `1280x800`, plus direct source inspection of `crates/cockpit-ui/src/`.

> **Status summary:** Cockpit 360 exposes a populated AccessKit tree on all views and dialogs, has **zero unnamed interactive input widgets**, passes `egui_kittest::check_accessibility()` across every page and Settings tab, exposes **`76` of `76` Overview painted telemetry strings** (`0` missing), clears **WCAG 2.2 AA (`>= 4.5:1`)** across all 19 themes and all 6 `StatusTone` pill variants, and renders **zero overlapping text runs** at `100%`, `150%`, `175%`, and `200%` scale. Gaps `A-1` through `A-6` are remediated programmatically; live Microsoft Narrator / Windows UI Automation verification on Windows 11 (**Gap A-7**) remains pending manual release QA, so the Store Partner Center accessibility declaration stays unchecked for `v0.2.1`.

---

## 1. Automated Verification Command & Result

```bash
cargo test -p cockpit-ui --features store --locked --test a11y_tests -- --nocapture
```

Observed result: **`5 passed; 0 failed`** (`17.35s`):

1. `a11y_connection_manager_has_zero_unnamed_widgets` — Connection Manager (profiles list, Tailscale peers, SSH/WebSocket form inputs) exposes zero unnamed inputs.
2. `a11y_all_views_and_modals_pass_kittest_accessibility` — Every tab in `ViewTab::ALL` (`Overview` + `Hardware Info` subview, `Metrics`, `Systemd`, `Journal Logs`, `Storage`, `Network`, `Accounts`, `Updates`, `Terminal`, `Files`, `Plugins`), all four `SettingsTab::ALL` tabs (`Themes`, `Text & Scale`, `Workspace`, `Version`), and the `Ctrl+K` Quick Jump palette expose zero unnamed widgets.
3. `a11y_painted_telemetry_and_custom_surfaces_gap_audit` — Confirms semantic status text in AccessKit (`running`, `1 failed service(s) ->`, `UTC`, `web-prod-01`), verifies `0` of `76` Overview painted text runs remain unexposed (`Role::GraphicsObject` chart & `Role::Meter` summaries), verifies `Role::Splitter` + `ArrowRight`/`ArrowLeft` keyboard pane resizing, `Role::Terminal` polite screen/cursor narration, and `Role::Alert` assertive error banners.
4. `a11y_keyboard_navigation_shortcuts_and_zoom_census` — Verifies `Ctrl+K`, `Escape`, `Tab` focus advancement across navigation controls, and text census + overlap checks up to `200%` (`2.00`) un-clamped live zoom.
5. `a11y_wcag_contrast_audit_across_themes` — Computes WCAG 2.2 relative luminance contrast ratios across `CockpitDark`, `CockpitLight`, and all 19 `ThemeId::ALL` palettes (`text_primary`, `text_secondary`, `text_muted` on `card_bg` & `well_bg`, `accent_fg / accent`, and all 6 `StatusTone` pill chips `>= 4.5:1`).

---

## 2. Remediations Landed During Audit

Before this pass, multiple inputs and controls lacked AccessKit names or collided visually on compact viewports:

- **Input & control naming:** Added explicit `.accessible_name(...)` or `.labelled_by(...)` bindings across [settings.rs](../crates/cockpit-ui/src/settings.rs) (`Filter themes`, `Interface text size`, `Terminal font size`, `Overall app scale`), [app.rs](../crates/cockpit-ui/src/app.rs) (`Quick Jump filter`), [widgets.rs](../crates/cockpit-ui/src/widgets.rs) (`Pane resize handle`), [plugins.rs](../crates/cockpit-ui/src/views/plugins.rs), [overview.rs](../crates/cockpit-ui/src/views/overview.rs), [storage.rs](../crates/cockpit-ui/src/views/storage.rs), [network.rs](../crates/cockpit-ui/src/views/network.rs), [accounts.rs](../crates/cockpit-ui/src/views/accounts.rs), [terminal.rs](../crates/cockpit-ui/src/views/terminal.rs) (`Terminal shell` `ComboBox`), and multiline editors in [files.rs](../crates/cockpit-ui/src/views/files.rs), [logs.rs](../crates/cockpit-ui/src/views/logs.rs), [updates.rs](../crates/cockpit-ui/src/views/updates.rs), and [systemd.rs](../crates/cockpit-ui/src/views/systemd.rs).
- **Masthead overlap fix:** Replaced `ui.available_width()` with `ui.available_size_before_wrap().x` and a dynamic width threshold (`min_right_w`) in [app.rs](../crates/cockpit-ui/src/app.rs), fixing an observed overlap between `+ Connect Host` and `Admin (sudo)` at `1280x800` when multiple host tabs were open.
- **Post-v0.2.1 contrast & zoom hardening (Gaps A-1 – A-3):** Added `ensure_contrast_against` and opaque alpha compositing for `StatusTone` backgrounds in [theme.rs](../crates/cockpit-ui/src/theme.rs), guaranteeing `>= 4.5:1` across all 19 themes for `text_secondary`, `text_muted`, `accent_fg`, and all 6 `StatusTone` pills; raised `clamp_ui_scale` max and [settings.rs](../crates/cockpit-ui/src/settings.rs) slider/`200%` quick button to `2.00`.
- **Keyboard splitter, painted telemetry, live regions & terminal narration (Gaps A-4 – A-6):** Exposed `Role::GraphicsObject` axis/value summaries in `time_series_chart` and `Role::Meter` summaries in `segmented_bar`; upgraded `responsive_split` in [widgets.rs](../crates/cockpit-ui/src/widgets.rs) to `Role::Splitter` with focus ring, `ArrowLeft`/`ArrowRight`/`Home`/`End`/`Enter`/`Space`, and AccessKit `Increment`/`Decrement`/`SetValue`; added `Role::Status`/`Role::Alert` live announcements in [app.rs](../crates/cockpit-ui/src/app.rs) and `Role::Terminal` `Live::Polite` screen/cursor summaries in [terminal.rs](../crates/cockpit-ui/src/terminal.rs).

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
| `text_muted / card_bg` | **4.69:1** | **5.86:1** | Pass (fixed A-1) |
| `text_muted / well_bg` | **5.23:1** | **5.10:1** | Pass (fixed A-1) |

### Status Pills (`CockpitPalette::tone_colors`)

| Tone | `CockpitDark` | `CockpitLight` | Notes |
|---|---:|---:|---|
| `Success` | **6.02:1** | **4.73:1** | Pass — opaque composite + AA `fg` enforcement (fixed A-2) |
| `Warning` | **7.04:1** | **4.85:1** | Pass |
| `Danger` | **4.66:1** | **4.88:1** | Pass — opaque composite + AA `fg` enforcement (fixed A-2) |
| `Info` | **4.90:1** | **4.79:1** | Pass — opaque composite + AA `fg` enforcement (fixed A-2) |
| `Neutral` | **5.29:1** | **6.27:1** | Pass |
| `Accent` | **6.03:1** | **4.68:1** | Pass — opaque composite + AA `fg` enforcement (fixed A-2) |

Across all 19 themes in `ThemeId::ALL`, `text_primary`, `text_secondary`, `text_muted` (`card_bg` & `well_bg`), `accent_fg / accent`, and all 6 `StatusTone` pill combinations clear `4.5:1`.

---

## 4. Scaling & Layout Census (`1280x800`)

Measured with `a11y_keyboard_navigation_shortcuts_and_zoom_census` on `Overview`:

| Requested Zoom | Effective `ctx.zoom_factor()` | Visible Text Runs | Clipped Runs | Overlapping Runs | Notes |
|---:|---:|---:|---:|---:|---|
| `1.00` (100%) | `1.00` | `76` | `0` | `0` | Clean layout, zero clipping |
| `1.50` (150%) | `1.50` | `49` | `7` | `0` | Zero text overlap |
| `1.75` (175%) | `1.75` | `43` | `8` | `0` | Zero text overlap |
| `2.00` (200%) | **`2.00`** | `31` | `12` | `0` | App UI scale ceiling `2.00` (fixed A-3) |

---

## 5. Gap Disposition & Open Manual Verification

1. **Gap A-1 — Fixed:** `text_muted` now measures `>= 4.5:1` over `card_bg` and `well_bg` across all 19 themes (`CockpitDark`: `4.69:1` / `5.23:1`; `CockpitLight`: `5.86:1` / `5.10:1`).
2. **Gap A-2 — Fixed:** `StatusTone` pill backgrounds are composited opaquely over `card_bg` with `ensure_contrast_against(..., 4.6)`, clearing `>= 4.5:1` across all 19 themes (`CockpitLight` minimum `4.68:1` on `Accent`).
3. **Gap A-3 — Fixed:** `clamp_ui_scale` and `Settings -> Themes -> Overall App Scale` support up to `2.00` (`200%`), verified un-clamped through `CockpitApp::update` with zero text overlaps.
4. **Gap A-4 — Fixed:** `time_series_chart` (`Role::GraphicsObject`) and `segmented_bar` (`Role::Meter`) expose series labels, latest values, and formatted Y-axis bounds in AccessKit (`0` of `76` Overview painted runs unexposed).
5. **Gap A-5 — Fixed:** `responsive_split` in [widgets.rs](../crates/cockpit-ui/src/widgets.rs) exposes `Role::Splitter`, numeric percentage range/value/step, focus ring, and `ArrowLeft`/`ArrowRight`/`Home`/`End`/`Enter`/`Space` resizing plus AccessKit `Increment`/`Decrement`/`SetValue`.
6. **Gap A-6 — Fixed:** Banner/connection error & status states expose `Role::Alert` / `Role::Status` with `Live::Assertive` / `Live::Polite`, and [terminal.rs](../crates/cockpit-ui/src/terminal.rs) exposes `Role::Terminal` with `Live::Polite` recent-screen and cursor-position narration.
7. **Gap A-7 — Pending (Manual QA):** Automated checks exercised `egui`'s AccessKit tree on Linux; live Microsoft Narrator / Windows UI Automation walkthrough on Windows 11 remains to be performed alongside hosted WACK / release QA.
