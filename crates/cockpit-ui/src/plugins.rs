use std::collections::{BTreeMap, HashMap};

use cockpit_proto::{CockpitClient, fetch_package_resource};
use serde_json::Value;

use crate::model::{DiscoveredPlugin, PluginKind, PluginNavEntry};

const CORE_PACKAGES: &[&str] = &[
    "system",
    "storage",
    "network",
    "users",
    "updates",
    "metrics",
    "shell",
    "base1",
    "static",
    "apps",
];

/// Fetches `/manifests.json` from the connected Cockpit host and inspects custom plugins
/// so Cockpit 360 knows which plugins are PTY apps, external web dashboards, native apps,
/// or standard HTML/JS Cockpit packages.
pub async fn discover_host_plugins(client: &CockpitClient) -> Result<Vec<DiscoveredPlugin>, String> {
    let mut headers = BTreeMap::new();
    headers.insert("X-Forwarded-Proto".into(), "http".into());
    headers.insert("X-Forwarded-Host".into(), "127.0.0.1".into());

    let manifests: MapLike = match fetch_package_resource(client, "/manifests.json", headers.clone()).await {
        Ok(resp) if resp.status == 200 => {
            serde_json::from_slice(&resp.body).unwrap_or_default()
        }
        Ok(resp) => {
            return Err(format!("manifests.json returned HTTP {}", resp.status));
        }
        Err(err) => {
            // Fallback to package names reported in `init`.
            let mut fallback = HashMap::new();
            for k in client.server_info().packages.keys() {
                fallback.insert(k.clone(), Value::Object(Default::default()));
            }
            if fallback.is_empty() {
                return Err(err.to_string());
            }
            fallback
        }
    };

    let mut plugins = Vec::new();
    for (pkg_id, meta) in manifests {
        let is_core = CORE_PACKAGES.contains(&pkg_id.as_str());
        let description = meta
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let version = match meta.get("version") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let csp = meta
            .get("content-security-policy")
            .and_then(Value::as_str)
            .map(str::to_owned);

        let mut nav_entries = Vec::new();
        collect_nav_entries(&meta, "menu", &mut nav_entries);
        collect_nav_entries(&meta, "tools", &mut nav_entries);
        nav_entries.sort_by_key(|e| (e.order, e.label.clone()));

        let primary = nav_entries.first();
        let label = primary
            .map(|e| e.label.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| pkg_id.clone());
        let entry_path = primary
            .map(|e| e.path.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "index.html".to_owned());
        let order = primary.map(|e| e.order).unwrap_or(100);

        let mut kind = if is_core {
            PluginKind::CoreBuiltIn
        } else if is_native_enhanced_pkg(&pkg_id) {
            PluginKind::NativeApp
        } else {
            PluginKind::CockpitHtmlJs
        };
        let mut external_url = csp.as_deref().and_then(extract_frame_src_from_csp);
        let mut pty_spawn: Option<Vec<String>> = None;
        let mut pty_environ: Vec<String> = Vec::new();

        if !is_core {
            let entry_req = format!("/{pkg_id}/{entry_path}");
            if let Ok(html_resp) = fetch_package_resource(client, &entry_req, headers.clone()).await
                && html_resp.status == 200
            {
                let html = String::from_utf8_lossy(&html_resp.body);
                if let Some(url) = extract_external_url_from_html(&html) {
                    external_url = Some(url);
                    if kind == PluginKind::CockpitHtmlJs {
                        kind = PluginKind::ExternalWebApp;
                    }
                } else if html.contains("terminal.js") {
                    let js_req = format!("/{pkg_id}/terminal.js");
                    if let Ok(js_resp) = fetch_package_resource(client, &js_req, headers.clone()).await
                        && js_resp.status == 200
                    {
                        let js = String::from_utf8_lossy(&js_resp.body);
                        if let Some((argv, env)) = extract_pty_spawn_from_js(&js) {
                            kind = PluginKind::PtyCommand;
                            pty_spawn = Some(argv);
                            pty_environ = env;
                        }
                    }
                }
            }
            if external_url.is_some() && kind == PluginKind::CockpitHtmlJs {
                kind = PluginKind::ExternalWebApp;
            }
        }

        // Known defaults for btop / mac-btop if terminal.js couldn't be parsed
        if pkg_id == "btop" && pty_spawn.is_none() {
            kind = PluginKind::PtyCommand;
            pty_spawn = Some(vec!["btop".to_owned()]);
            pty_environ = vec!["TERM=xterm-256color".to_owned()];
        } else if pkg_id == "mac-btop" && pty_spawn.is_none() {
            kind = PluginKind::PtyCommand;
            pty_spawn = Some(vec![
                "ssh".into(),
                "-t".into(),
                "kyler@100.73.183.75".into(),
                "/opt/homebrew/bin/btop".into(),
            ]);
            pty_environ = vec!["TERM=xterm-256color".to_owned()];
        }

        plugins.push(DiscoveredPlugin {
            id: pkg_id,
            label,
            description,
            version,
            order,
            entry_path,
            kind,
            external_url,
            pty_spawn,
            pty_environ,
            nav_entries,
            csp,
        });
    }

    plugins.sort_by(|a, b| {
        let rank = |k: &PluginKind| match k {
            PluginKind::NativeApp => 0,
            PluginKind::PtyCommand => 1,
            PluginKind::ExternalWebApp => 2,
            PluginKind::CockpitHtmlJs => 3,
            PluginKind::CoreBuiltIn => 4,
        };
        rank(&a.kind)
            .cmp(&rank(&b.kind))
            .then_with(|| a.order.cmp(&b.order))
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });

    Ok(plugins)
}

type MapLike = HashMap<String, Value>;

fn is_native_enhanced_pkg(id: &str) -> bool {
    matches!(
        id,
        "processes"
            | "ragchat"
            | "cockpit-tailscale"
            | "cockpit-tailscaled"
            | "hangar"
            | "explorer"
    )
}

fn collect_nav_entries(meta: &Value, section: &str, out: &mut Vec<PluginNavEntry>) {
    let Some(obj) = meta.get(section).and_then(Value::as_object) else {
        return;
    };
    for (key, entry) in obj {
        let label = entry
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_owned();
        let path = entry
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if key == "index" {
                    "index.html".to_owned()
                } else {
                    format!("{key}.html")
                }
            });
        let order = entry
            .get("order")
            .and_then(Value::as_i64)
            .unwrap_or(90) as i32;
        if !out.iter().any(|e| e.label == label && e.path == path) {
            out.push(PluginNavEntry { label, path, order });
        }
    }
}

pub fn extract_frame_src_from_csp(csp: &str) -> Option<String> {
    for part in csp.split(';') {
        let trimmed = part.trim();
        if let Some(rest) = trimmed.strip_prefix("frame-src") {
            for token in rest.split_whitespace() {
                if token.starts_with("http://") || token.starts_with("https://") {
                    return Some(token.to_owned());
                }
            }
        }
    }
    None
}

pub fn extract_external_url_from_html(html: &str) -> Option<String> {
    // Look for `<iframe ... src="https://...">` or `<a ... href="https://...">`
    for marker in ["<iframe", "<a "] {
        if let Some(pos) = html.find(marker) {
            let slice = &html[pos..html.len().min(pos + 600)];
            for attr in ["src=\"", "src='", "href=\"", "href='"] {
                if let Some(apos) = slice.find(attr) {
                    let quote = attr.chars().last().unwrap();
                    let val_start = apos + attr.len();
                    if let Some(end) = slice[val_start..].find(quote) {
                        let url = slice[val_start..val_start + end].trim();
                        if url.starts_with("http://") || url.starts_with("https://") {
                            return Some(url.to_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn extract_pty_spawn_from_js(js: &str) -> Option<(Vec<String>, Vec<String>)> {
    // Support simple patterns like: `spawn: ["btop"]` or `spawn: ["ssh", "-t", SSH_TARGET, "/opt/homebrew/bin/btop"]`
    let mut consts: HashMap<String, String> = HashMap::new();
    for line in js.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("var ").or_else(|| t.strip_prefix("const "))
            && let Some((name, val)) = rest.split_once('=')
        {
            let name = name.trim();
            let val = val.trim().trim_end_matches(';').trim();
            if (val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\''))
            {
                consts.insert(name.to_owned(), val[1..val.len() - 1].to_owned());
            }
        }
    }

    let spawn_pos = js.find("spawn:")?;
    let after = &js[spawn_pos + "spawn:".len()..];
    let bracket_start = after.find('[')?;
    let bracket_end = after[bracket_start..].find(']')?;
    let inner = &after[bracket_start + 1..bracket_start + bracket_end];

    let mut argv = Vec::new();
    for item in inner.split(',') {
        let tok = item.trim();
        if tok.is_empty() {
            continue;
        }
        if ((tok.starts_with('"') && tok.ends_with('"'))
            || (tok.starts_with('\'') && tok.ends_with('\'')))
            && tok.len() >= 2
        {
            argv.push(tok[1..tok.len() - 1].to_owned());
        } else if let Some(resolved) = consts.get(tok) {
            argv.push(resolved.clone());
        }
    }

    if argv.is_empty() {
        return None;
    }

    let mut environ = vec!["TERM=xterm-256color".to_owned()];
    if let Some(env_pos) = js.find("environ:") {
        let eafter = &js[env_pos + "environ:".len()..];
        if let (Some(eb0), Some(eb1)) = (eafter.find('['), eafter.find(']'))
            && eb1 > eb0
        {
            let einner = &eafter[eb0 + 1..eb1];
            let mut parsed = Vec::new();
            for item in einner.split(',') {
                let tok = item.trim();
                if ((tok.starts_with('"') && tok.ends_with('"'))
                    || (tok.starts_with('\'') && tok.ends_with('\'')))
                    && tok.len() >= 2
                {
                    parsed.push(tok[1..tok.len() - 1].to_owned());
                }
            }
            if !parsed.is_empty() {
                environ = parsed;
            }
        }
    }

    Some((argv, environ))
}

/// Opens a URL in a standalone browser app window if Chromium/Edge/Chrome is available,
/// otherwise falls back to the OS default browser.
pub fn open_url_in_browser(url: &str, prefer_app_window: bool) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Refusing to open non-HTTP(S) URL".to_owned());
    }

    #[cfg(target_os = "linux")]
    {
        if prefer_app_window {
            for bin in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
                if std::process::Command::new(bin)
                    .arg(format!("--app={trimmed}"))
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
        }
        std::process::Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("xdg-open failed: {e}"))
    }

    #[cfg(target_os = "macos")]
    {
        let _ = prefer_app_window;
        std::process::Command::new("open")
            .arg(trimmed)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("open failed: {e}"))
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if prefer_app_window {
            for bin in ["msedge", "chrome"] {
                if std::process::Command::new("cmd")
                    .args(["/C", "start", "", bin, &format!("--app={trimmed}")])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
        }
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("failed to launch browser: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_iframe_and_pty_from_real_plugin_shapes() {
        let iframe_html = r#"<!DOCTYPE html><html><body><iframe id="f" src="https://beszel.ebbwater.net/" allowfullscreen></iframe></body></html>"#;
        assert_eq!(
            extract_external_url_from_html(iframe_html).as_deref(),
            Some("https://beszel.ebbwater.net/")
        );

        let link_html = r#"<a class="button" href="https://hermes.ebbwater.net/chat" target="_blank">Open</a>"#;
        assert_eq!(
            extract_external_url_from_html(link_html).as_deref(),
            Some("https://hermes.ebbwater.net/chat")
        );

        let mac_btop_js = r#"
            var SSH_TARGET = "kyler@100.73.183.75";
            var channel = cockpit.channel({
                payload: "stream",
                spawn: ["ssh", "-t", SSH_TARGET, "/opt/homebrew/bin/btop"],
                environ: ["TERM=xterm-256color"],
                pty: true
            });
        "#;
        let (argv, env) = extract_pty_spawn_from_js(mac_btop_js).unwrap();
        assert_eq!(
            argv,
            vec!["ssh", "-t", "kyler@100.73.183.75", "/opt/homebrew/bin/btop"]
        );
        assert_eq!(env, vec!["TERM=xterm-256color"]);
    }
}
