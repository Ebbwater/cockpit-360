//! EbbTop agent overview card: connection state, agent identity, and
//! update/restart notices for the host's `ebbtop_core::history::State`.

use egui::{Grid, RichText, Ui};

use ebbtop_core::history::{Conn, State};

use crate::theme::{CockpitPalette, StatusTone};
use crate::widgets::{cockpit_card, format_uptime, kv_row, status_pill};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentCardAction {
    CopyCommand(String),
}

/// One-liner that updates the EbbTop agent in place on the host.
///
/// Compiled out of Microsoft Store builds: the one-liner downloads and
/// executes a remote script, which fails Store certification (see the
/// `store` feature in `crates/cockpit-ui/Cargo.toml`).
#[cfg(not(feature = "store"))]
pub fn update_command() -> &'static str {
    "curl -fsSL https://github.com/Ebbwater/ebbtop/releases/latest/download/ebbtop-install.sh | bash -s -- --update"
}

/// True only when both boot nonces are present (non-empty) and differ: a
/// missing nonce on either side proves nothing about a restart.
pub fn agent_restarted(prev: &str, cur: Option<&str>) -> bool {
    let Some(cur) = cur else {
        return false;
    };
    !prev.is_empty() && !cur.is_empty() && prev != cur
}

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let core = v
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    let parts: Vec<u64> = match core.split('.').map(str::parse).collect() {
        Ok(p) => p,
        Err(_) => return None,
    };
    if parts.len() != 3 {
        return None;
    }
    Some((parts[0], parts[1], parts[2]))
}

/// Semver-ish `agent_version < min` comparison, mirroring
/// `ebbtop_core::client::agent_lacks_container_labels`: an absent or
/// unparsable version (`dev`, `0.4`, `1.2.x`, a custom build) is not
/// treated as older, and an unparsable `min` never matches either.
pub fn agent_older_than(agent_version: Option<&str>, min: &str) -> bool {
    let (Some(agent), Some(minimum)) = (agent_version.and_then(parse_version), parse_version(min))
    else {
        return false;
    };
    agent < minimum
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

fn retry_after_secs(retry_in: std::time::Duration) -> u128 {
    retry_in.as_millis().div_ceil(1_000)
}

pub fn render_agent_card(
    ui: &mut Ui,
    palette: &CockpitPalette,
    state: &State,
    prev_boot_nonce: &str,
) -> Vec<AgentCardAction> {
    // In Store builds the only action-producing control (the update-command
    // copy button) is compiled out, so `actions` is never mutated there.
    #[cfg_attr(feature = "store", allow(unused_mut))]
    let mut actions = Vec::new();

    let (pill_text, pill_tone) = match &state.conn {
        Conn::Connected => ("LIVE".to_owned(), StatusTone::Success),
        Conn::Connecting { attempt } => {
            (format!("Connecting attempt {attempt}"), StatusTone::Warning)
        }
        Conn::Down {
            reason, retry_in, ..
        } => {
            let reason = truncate(reason.trim(), 32);
            let retry = retry_after_secs(*retry_in);
            let text = if reason.is_empty() {
                format!("Down · retry in {retry}s")
            } else {
                format!("Down: {reason} · retry in {retry}s")
            };
            (text, StatusTone::Danger)
        }
    };

    cockpit_card(
        ui,
        palette,
        "EbbTop agent",
        |ui| {
            status_pill(ui, palette, &pill_text, pill_tone);
        },
        |ui| {
            if let Some(metrics) = state.metrics.as_ref() {
                Grid::new("ebbtop_agent_grid")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        kv_row(
                            ui,
                            palette,
                            "Hostname",
                            if metrics.hostname.is_empty() {
                                "-"
                            } else {
                                &metrics.hostname
                            },
                            false,
                        );

                        let version = metrics
                            .agent_version
                            .as_deref()
                            .filter(|v| !v.is_empty())
                            .unwrap_or("unknown (pre-versioning agent)");
                        kv_row(ui, palette, "Agent version", version, true);

                        if let Some(cpu_model) =
                            metrics.cpu_model.as_deref().filter(|m| !m.is_empty())
                        {
                            kv_row(ui, palette, "CPU model", cpu_model, false);
                        }

                        if let Some(load_avg) = metrics.load_avg {
                            let load = format!(
                                "{:.2}  {:.2}  {:.2} (1m / 5m / 15m)",
                                load_avg[0], load_avg[1], load_avg[2]
                            );
                            kv_row(ui, palette, "Load avg", &load, true);
                        }

                        if let Some(uptime_s) = metrics.uptime_s {
                            kv_row(
                                ui,
                                palette,
                                "Uptime",
                                &format_uptime(uptime_s as f64),
                                false,
                            );
                        }

                        if let Some(gpu) = metrics.gpus.as_ref().and_then(|g| g.first()) {
                            let gpu_text = match gpu.temperature_c {
                                Some(temp) => format!(
                                    "{} · {}% util · {temp:.1}°C",
                                    gpu.name, gpu.utilization_gpu_pct
                                ),
                                None => {
                                    format!("{} · {}% util", gpu.name, gpu.utilization_gpu_pct)
                                }
                            };
                            kv_row(ui, palette, "GPU", &gpu_text, false);
                        }

                        kv_row(
                            ui,
                            palette,
                            "Token scope",
                            if state.scope_read_only {
                                "read-only (paired)"
                            } else {
                                "full (manual token)"
                            },
                            false,
                        );
                    });

                if agent_older_than(metrics.agent_version.as_deref(), "0.4.1") {
                    ui.add_space(8.0);
                    #[cfg(feature = "store")]
                    let update_hint = "Agent older than 0.4.1: container labels unavailable. \
                                       Update the agent on the host.";
                    #[cfg(not(feature = "store"))]
                    let update_hint = "Agent older than 0.4.1: container labels unavailable. \
                                       Update on host:";
                    ui.add(
                        egui::Label::new(
                            RichText::new(update_hint)
                                .size(palette.pt(12.5))
                                .color(palette.warning),
                        )
                        .wrap(),
                    );
                    #[cfg(not(feature = "store"))]
                    {
                        ui.add_space(4.0);
                        if ui.small_button("Copy update command").clicked() {
                            actions.push(AgentCardAction::CopyCommand(update_command().to_owned()));
                        }
                    }
                }

                if agent_restarted(prev_boot_nonce, metrics.boot_nonce.as_deref()) {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Agent restarted (new boot id)")
                                .size(palette.pt(12.5))
                                .color(palette.warning),
                        )
                        .wrap(),
                    );
                }
            } else {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "No agent data yet — check EbbTop is installed and reachable on this host.",
                        )
                        .size(palette.pt(12.5))
                        .color(palette.text_secondary),
                    )
                    .wrap(),
                );
            }
        },
    );

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_restarted_table() {
        // (prev, cur, expected): both must be non-empty and differ.
        let cases: &[(&str, Option<&str>, bool)] = &[
            ("abc", Some("abc"), false),
            ("abc", Some("def"), true),
            ("", Some("abc"), false),
            ("abc", Some(""), false),
            ("", Some(""), false),
            ("abc", None, false),
            ("", None, false),
        ];
        for (prev, cur, expected) in cases {
            assert_eq!(
                agent_restarted(prev, *cur),
                *expected,
                "prev={prev:?} cur={cur:?}"
            );
        }
    }

    #[test]
    fn agent_older_than_table() {
        assert!(agent_older_than(Some("0.4.0"), "0.4.1"));
        assert!(!agent_older_than(Some("0.5.0"), "0.4.1"));
        assert!(!agent_older_than(None, "0.4.1"));
        assert!(!agent_older_than(Some("dev"), "0.4.1"));
        assert!(agent_older_than(Some("v0.3.4"), "0.4.1"));

        // Equal to the minimum is not older; nor is a pre-release suffix
        // past the minimum, nor a version with only two components.
        assert!(!agent_older_than(Some("0.4.1"), "0.4.1"));
        assert!(!agent_older_than(Some("0.4.1-rc1"), "0.4.1"));
        assert!(!agent_older_than(Some("1.0.0+build.7"), "0.4.1"));
        assert!(agent_older_than(Some("0.2.9"), "0.4.1"));
        assert!(!agent_older_than(Some(""), "0.4.1"));
        assert!(!agent_older_than(Some("0.4"), "0.4.1"));
        assert!(!agent_older_than(Some("1.2.x"), "0.4.1"));
        // The comparison is against the given minimum, not a fixed one.
        assert!(agent_older_than(Some("0.4.1"), "0.5.0"));
        assert!(!agent_older_than(Some("0.4.1"), "dev"));
    }

    #[cfg(not(feature = "store"))]
    #[test]
    fn update_command_is_the_installer_update_one_liner() {
        assert!(update_command().contains("--update"));
        assert_eq!(
            update_command(),
            "curl -fsSL https://github.com/Ebbwater/ebbtop/releases/latest/download/ebbtop-install.sh | bash -s -- --update"
        );
    }
}
