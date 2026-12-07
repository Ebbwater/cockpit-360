use std::process::Stdio;
use std::time::{Duration, Instant};

use cockpit_ui::webview::{proxy_origin_allowed, proxy_request_authorized};
use cockpit_ui::{CockpitApp, parse_target_uri};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

#[test]
fn connection_manager_renders_headless() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run();
    assert!(harness.query_by_label("Cockpit 360").is_some());
    assert!(
        harness
            .query_by_label("Connect to Linux Cockpit Host")
            .is_some()
    );
    assert!(harness.query_by_label("SSH Tunnel").is_some());
    assert!(harness.query_by_label("WebSocket").is_some());
    assert!(harness.query_by_label("Tailscale Hosts").is_some());
    assert!(
        harness
            .query_by_label("Remember & reconnect open hosts on startup")
            .is_some()
    );
}

#[test]
fn app_update_modal_opens_from_masthead() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run_steps(2);
    let ver_btn = format!("v{}", env!("CARGO_PKG_VERSION"));
    harness.get_by_label(&ver_btn).click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Version & Build").is_some());
    #[cfg(not(feature = "store"))]
    {
        assert!(harness.query_by_label("Cockpit 360 Updates").is_some());
        assert!(harness.query_by_label("Releases Page").is_some());
    }
    #[cfg(feature = "store")]
    {
        assert!(
            harness
                .query_all_by_label("Microsoft Store (MSIX)")
                .next()
                .is_some()
        );
        assert!(harness.query_by_label("Microsoft Store Updates").is_some());
        assert!(harness.query_by_label("Cockpit 360 Updates").is_none());
        assert!(harness.query_by_label("Releases Page").is_none());
        assert!(harness.query_by_label("Check Now").is_none());
    }
}

#[test]
fn compact_window_retains_controls_and_stacks_cleanly() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(580.0, 440.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run();
    assert!(harness.query_by_label("Cockpit 360").is_some());
    assert!(harness.query_by_label("SSH Tunnel").is_some());
    assert!(harness.query_by_label("Search (Ctrl+K)").is_some());
    assert!(harness.query_by_label("Light Theme").is_some());
}

#[test]
fn local_bridge_session_populates_overview_and_systemd_views() {
    if std::process::Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return;
    }

    let target = parse_target_uri("local://?view=systemd").unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 820.0))
        .build_eframe(move |_| CockpitApp::new_without_restore(Some(target)));

    let start = Instant::now();
    let mut loaded_systemd = false;
    while start.elapsed() < Duration::from_secs(25) {
        harness.run_steps(1);
        if harness.query_by_label("systemd Units").is_some()
            && harness.query_by_label("Systemd").is_none()
        {
            // "Systemd (N)" label replaces plain "Systemd" once units arrive
            loaded_systemd = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(
        loaded_systemd,
        "expected systemd units view to populate from local cockpit-bridge"
    );

    // Switch to Overview tab and verify it renders
    harness.get_by_label("Overview").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("System Overview").is_some());

    // Switch to Journal Logs tab (starts live journalctl -f stream, so use run_steps)
    harness.get_by_label("Journal Logs").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Live Journal Logs").is_some());

    // Switch through Storage, Network, Files, and Plugins tabs while journal stream is active
    harness.get_by_label("Storage").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Mounted Filesystems").is_some());

    harness.get_by_label("Network").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Networking").is_some());

    harness.get_by_label("Files").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Remote Files (fsread1 / fswatch1 / fsreplace1)")
            .is_some()
    );

    harness.get_by_label("Plugins").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Legacy Cockpit Plugins").is_some());

    // Switch through the remaining views: Metrics, Accounts, Updates, Terminal, and Overview Hardware Info
    harness.get_by_label("Metrics").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Metrics & History").is_some());

    harness.get_by_label("Accounts").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("+ Create Account").is_some());

    harness.get_by_label("Updates").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Software Updates").is_some());

    harness.get_by_label("Terminal").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Interactive PTY Terminal").is_some());

    harness.get_by_label("Overview").click();
    harness.run_steps(2);
    harness.get_by_label("Hardware Info").click();
    let hw_start = Instant::now();
    let mut hw_loaded = false;
    while hw_start.elapsed() < Duration::from_secs(15) {
        harness.run_steps(1);
        if harness.query_by_label("PCI Devices").is_some() {
            hw_loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(hw_loaded, "expected Hardware Info PCI Devices to populate");
    harness.get_by_label("Summary").click();
    harness.run_steps(2);

    // Toggle theme Dark -> Light -> Dark and verify masthead Quick Jump palette works
    harness.get_by_label("Light Theme").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Dark Theme").is_some());
    harness.get_by_label("Dark Theme").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Light Theme").is_some());

    harness.get_by_label("Search (Ctrl+K)").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Quick Jump (Ctrl+K)").is_some());
    harness.get_by_label("[Page] Metrics").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Metrics & History").is_some());

    // Toggle collapsible sidebar cleanly via masthead
    harness.get_by_label("Hide Nav").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Show Nav").is_some());
    harness.get_by_label("Show Nav").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Hide Nav").is_some());
}

#[test]
fn plugin_proxy_serves_http_packages_and_websocket_cockpit_socket() {
    use cockpit_proto::{CockpitClient, ControlMessage, InitOptions};
    use cockpit_transport::{WsConfig, connect_local, connect_ws};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn http_get(addr: &str, path: &str) -> Vec<u8> {
        let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        tcp.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .await
        .unwrap();
        let mut raw = Vec::new();
        tcp.read_to_end(&mut raw).await.unwrap();
        raw
    }

    if std::process::Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return;
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .build()
        .unwrap();

    rt.block_on(async {
        let session = connect_local(None).await.unwrap();
        let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
            .await
            .unwrap();
        let proxy = cockpit_ui::webview::start_plugin_proxy(client.clone())
            .await
            .expect("start plugin proxy");

        let addr = proxy
            .base_url
            .strip_prefix("http://")
            .unwrap()
            .split('/')
            .next()
            .unwrap();
        let prefix = format!("/p/{}", proxy.token);
        assert_eq!(proxy.base_url, format!("http://{addr}{prefix}"));

        // 0. Reject unprefixed HTTP and WebSocket requests without the session token.
        let unauth_raw = http_get(addr, "/manifests.json").await;
        let unauth_resp = String::from_utf8_lossy(&unauth_raw);
        assert!(
            unauth_resp.starts_with("HTTP/1.1 403 Forbidden"),
            "expected 403 for unprefixed request, got: {unauth_resp}"
        );
        assert!(
            connect_ws(WsConfig::new(format!("ws://{addr}/cockpit/socket")))
                .await
                .is_err(),
            "expected unprefixed WebSocket upgrade to fail"
        );

        // 1. Fetch /manifests.json over HTTP from the loopback proxy (`http-stream1`).
        let manifests_raw = http_get(addr, &format!("{prefix}/manifests.json")).await;
        let manifests_resp = String::from_utf8_lossy(&manifests_raw);
        assert!(
            manifests_resp.starts_with("HTTP/1.1 200 OK"),
            "unexpected HTTP resp: {manifests_resp}"
        );
        assert!(
            manifests_resp.contains("\"system\""),
            "missing system package manifest"
        );

        // 2. Verify `/cockpit/@localhost/<pkg>/...` prefix normalization + package HTTP stream.
        let pkg_raw = http_get(
            addr,
            &format!("{prefix}/cockpit/@localhost/system/index.html"),
        )
        .await;
        let pkg_resp = String::from_utf8_lossy(&pkg_raw);
        assert!(
            pkg_resp.starts_with("HTTP/1.1 200 OK"),
            "expected normalized package path to return 200 OK, got: {}",
            pkg_resp.lines().next().unwrap_or("")
        );

        // 3. Verify `/cockpit/static/branding.css` serves branding CSS.
        let css_raw = http_get(addr, &format!("{prefix}/cockpit/static/branding.css")).await;
        let css_resp = String::from_utf8_lossy(&css_raw);
        assert!(
            css_resp.starts_with("HTTP/1.1 200 OK"),
            "expected branding CSS 200 OK, got: {css_resp}"
        );

        // 4. Connect over WebSocket `/p/<token>/cockpit/socket` to the same loopback proxy!
        let ws_session = connect_ws(WsConfig::new(format!("ws://{addr}{prefix}/cockpit/socket")))
            .await
            .expect("connect_ws to PluginProxy");
        let ws_client =
            CockpitClient::connect(ws_session.tx, ws_session.rx, InitOptions::default())
                .await
                .expect("init via PluginProxy WebSocket");
        let dbus = cockpit_proto::DbusChannel::open(
            &ws_client,
            cockpit_proto::DbusOpenOptions::system("org.freedesktop.systemd1"),
        )
        .await
        .expect("open dbus via PluginProxy");
        let version = dbus
            .get_property(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "Version",
            )
            .await
            .expect("read systemd Version via PluginProxy");
        assert!(version.as_str().is_some());

        // 5. Verify ControlMessage::Options (used for plugin PTY resize) relays over WS.
        let mut opts = serde_json::Map::new();
        opts.insert(
            "window".into(),
            serde_json::json!({ "rows": 40, "cols": 120 }),
        );
        ws_client
            .send_control(ControlMessage::Options {
                channel: "99".into(),
                options: opts,
            })
            .await
            .expect("relay ControlMessage::Options over PluginProxy WS");

        ws_client.shutdown().await;
        drop(proxy);
        client.shutdown().await;
    });
}

#[test]
fn plugin_proxy_rejects_foreign_origin_and_missing_token() {
    assert!(proxy_request_authorized(
        "/p/tok123/cockpit/base1/package.js",
        "tok123"
    ));
    assert!(!proxy_request_authorized(
        "/cockpit/base1/package.js",
        "tok123"
    ));
    assert!(!proxy_request_authorized(
        "/p/wrong/cockpit/base1/package.js",
        "tok123"
    ));
    assert!(proxy_origin_allowed(None, "127.0.0.1:43210"));
    assert!(proxy_origin_allowed(
        Some("http://127.0.0.1:43210"),
        "127.0.0.1:43210"
    ));
    assert!(!proxy_origin_allowed(
        Some("http://evil.test"),
        "127.0.0.1:43210"
    ));
}

#[test]
fn connect_modal_resizes_and_repositions_dynamically_with_viewport() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run_steps(3);

    let new_conn = harness.get_by_label("New Connection").rect();
    let saved = harness.get_by_label("Saved Profiles").rect();
    assert!(
        new_conn.max.x < saved.min.x,
        "expected wide modal panes side-by-side: new_conn={new_conn:?}, saved={saved:?}"
    );
    assert!(
        saved.max.x <= 1200.0,
        "saved pane overflowed viewport: {saved:?}"
    );

    // Drag the splitter handle to the right to widen the left pane.
    let splitter_x = saved.min.x - 5.0;
    let splitter_y = saved.center().y + 40.0;
    let start_pos = egui::Pos2::new(splitter_x, splitter_y);
    let end_pos = egui::Pos2::new(splitter_x + 70.0, splitter_y);

    harness.hover_at(start_pos);
    harness.run_steps(1);
    harness.drag_at(start_pos);
    harness.run_steps(1);
    harness.hover_at(end_pos);
    harness.run_steps(1);
    harness.drop_at(end_pos);
    harness.run_steps(2);

    let saved_after_drag = harness.get_by_label("Saved Profiles").rect();
    assert!(
        saved_after_drag.min.x > saved.min.x + 20.0,
        "expected right pane to shift right after dragging splitter: before={saved:?}, after={saved_after_drag:?}"
    );

    // Resize the window narrow and verify modules dynamically stack and stay clamped in viewport.
    harness.set_size(egui::Vec2::new(520.0, 440.0));
    harness.run_steps(3);

    let new_conn_narrow = harness.get_by_label("New Connection").rect();
    let saved_narrow = harness.get_by_label("Saved Profiles").rect();
    assert!(
        new_conn_narrow.max.y < saved_narrow.min.y,
        "expected narrow modal panes to stack vertically: new_conn={new_conn_narrow:?}, saved={saved_narrow:?}"
    );
    assert!(
        new_conn_narrow.max.x <= 520.0 && saved_narrow.max.x <= 520.0,
        "expected narrow panes clamped within 520px viewport: new_conn={new_conn_narrow:?}, saved={saved_narrow:?}"
    );

    // Expand window back out and verify panes dynamically return side-by-side.
    harness.set_size(egui::Vec2::new(1200.0, 800.0));
    harness.run_steps(3);

    let new_conn_wide_again = harness.get_by_label("New Connection").rect();
    let saved_wide_again = harness.get_by_label("Saved Profiles").rect();
    assert!(
        new_conn_wide_again.max.x < saved_wide_again.min.x,
        "expected panes to return side-by-side after expanding viewport: new_conn={new_conn_wide_again:?}, saved={saved_wide_again:?}"
    );
}

#[test]
fn responsive_split_module_views_adapt_on_resize() {
    if std::process::Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return;
    }

    let target = parse_target_uri("local://?view=overview").unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 820.0))
        .build_eframe(move |_| CockpitApp::new_without_restore(Some(target)));

    let start = Instant::now();
    let mut loaded = false;
    while start.elapsed() < Duration::from_secs(25) {
        harness.run_steps(1);
        if harness.query_by_label("Health").is_some() && harness.query_by_label("Usage").is_some() {
            loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(loaded, "expected Overview modules to render");
    harness.run_steps(2);

    let health = harness.get_by_label("Health").rect();
    let usage = harness.get_by_label("Usage").rect();
    assert!(
        health.max.x < usage.min.x,
        "expected Health and Usage side-by-side on 1280px window: health={health:?}, usage={usage:?}"
    );
    assert!(
        (health.min.y - usage.min.y).abs() < 4.0,
        "expected Health and Usage aligned horizontally: health={health:?}, usage={usage:?}"
    );

    // Shrink window down to compact width with sidebar still open -> modules must stack cleanly
    harness.set_size(egui::Vec2::new(560.0, 500.0));
    harness.run_steps(3);

    let health_narrow = harness.get_by_label("Health").rect();
    let usage_narrow = harness.get_by_label("Usage").rect();
    assert!(
        health_narrow.max.y < usage_narrow.min.y,
        "expected Health to stack above Usage on 560px window: health={health_narrow:?}, usage={usage_narrow:?}"
    );
    assert!(
        health_narrow.max.x <= 560.0 && usage_narrow.max.x <= 560.0,
        "expected stacked modules to stay within 560px viewport: health={health_narrow:?}, usage={usage_narrow:?}"
    );

    // Switch to Files view on wide window, then shrink narrow and expand back out
    harness.set_size(egui::Vec2::new(1280.0, 820.0));
    harness.run_steps(2);
    harness.get_by_label("Files").click();
    harness.run_steps(3);
    let editor_wide_initial = harness.get_by_label("File Editor").rect();
    assert!(
        editor_wide_initial.min.x > 400.0 && editor_wide_initial.max.x <= 1280.0,
        "expected File Editor positioned in right split pane when wide: {editor_wide_initial:?}"
    );

    harness.set_size(egui::Vec2::new(560.0, 500.0));
    harness.run_steps(3);
    let dir_narrow = harness
        .query_all_by_label_contains("Directory:")
        .next()
        .expect("Directory pane visible")
        .rect();
    let editor_narrow = harness.get_by_label("File Editor").rect();
    assert!(
        dir_narrow.max.y < editor_narrow.min.y,
        "expected Directory Browser stacked above File Editor on 560px window: dir={dir_narrow:?}, editor={editor_narrow:?}"
    );
    assert!(
        editor_narrow.max.x <= 560.0,
        "expected File Editor within 560px viewport: {editor_narrow:?}"
    );

    harness.set_size(egui::Vec2::new(1280.0, 820.0));
    harness.run_steps(3);
    let editor_wide = harness.get_by_label("File Editor").rect();
    assert!(
        editor_wide.min.x > 400.0 && editor_wide.max.x <= 1280.0,
        "expected File Editor positioned in right split pane when expanded: {editor_wide:?}"
    );
}

#[test]
fn masthead_nav_toggle_icon_and_nav_shortening_work() {
    if std::process::Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return;
    }

    // Start at 820px wide so default_sidebar_w = 164.0 (< 160px inner -> compact shortened labels)
    let target = parse_target_uri("local://?view=overview").unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(820.0, 620.0))
        .build_eframe(move |_| CockpitApp::new_without_restore(Some(target)));

    let start = Instant::now();
    let mut loaded = false;
    while start.elapsed() < Duration::from_secs(25) {
        harness.run_steps(1);
        if harness.query_by_label("System Overview").is_some()
            && harness.query_by_label("Logs").is_some()
        {
            loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        loaded,
        "expected compact nav rail to shorten 'Journal Logs' to 'Logs' at 164px sidebar width"
    );

    // Verify all nav items stay strictly within the 164px sidebar bounds
    let logs_rect = harness.get_by_label("Logs").rect();
    let overview_rect = harness.get_by_label("Overview").rect();
    assert!(
        logs_rect.max.x <= 165.0 && overview_rect.max.x <= 165.0,
        "expected nav items contained in narrow sidebar: logs={logs_rect:?}, overview={overview_rect:?}"
    );

    // Verify the masthead sidebar toggle icon button is visible in Dark & Light themes and toggles sidebar
    let hide_rect = harness.get_by_label("Hide Nav").rect();
    assert!(
        hide_rect.width() >= 24.0 && hide_rect.height() >= 20.0 && hide_rect.max.y <= 60.0,
        "expected masthead sidebar icon button visible: {hide_rect:?}"
    );
    harness.get_by_label("Hide Nav").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Show Nav").is_some());

    // Switch to Light theme while collapsed and verify Show Nav -> Hide Nav remains present
    harness.get_by_label("Light Theme").click();
    harness.run_steps(2);
    let show_rect = harness.get_by_label("Show Nav").rect();
    assert!(
        show_rect.width() >= 24.0 && show_rect.height() >= 20.0,
        "expected Show Nav icon button visible in Light Theme: {show_rect:?}"
    );
    harness.get_by_label("Show Nav").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Hide Nav").is_some());
}

#[test]
fn connection_manager_ssh_and_profile_editing_controls_work() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 820.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Use built-in Rust SSH (bypass system ssh)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Remember password (OS keychain)")
            .is_some()
    );

    let has_edit = harness.query_all_by_label("Edit").next().is_some();
    if has_edit {
        harness.query_all_by_label("Edit").next().unwrap().click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Save Profile").is_some());
        assert!(harness.query_by_label("Cancel Edit").is_some());
        harness.get_by_label("Cancel Edit").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Cancel Edit").is_none());
    }
}

#[test]
fn network_storage_files_and_dockable_multitab_terminal_work() {
    if std::process::Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return;
    }

    let target = parse_target_uri("local://?view=network").unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 840.0))
        .build_eframe(move |_| CockpitApp::new_without_restore(Some(target)));

    let start = Instant::now();
    let mut net_ready = false;
    while start.elapsed() < Duration::from_secs(25) {
        harness.run_steps(1);
        if harness.query_by_label("Networking").is_some()
            && harness.query_by_label("Firewall").is_some()
        {
            net_ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(net_ready, "expected Networking view to connect and load");

    harness.get_by_label("Firewall").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_all_by_label_contains("Firewall (")
            .next()
            .is_some()
    );

    // Storage: SMART, LVM & RAID, /etc/fstab Mount form
    harness.get_by_label("Storage").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Drives & SMART").is_some());
    harness
        .query_all_by_label_contains("LVM (")
        .next()
        .expect("LVM & RAID subtab")
        .click();
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("LVM Logical Volumes (lvs)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Linux MD RAID Arrays (/proc/mdstat)")
            .is_some()
    );
    harness.get_by_label("/etc/fstab & Mounts").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Mount Device / Filesystem")
            .is_some()
    );

    // Remote Files: Create / Rename / Chmod / Upload / Download controls
    harness.get_by_label("Files").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("+ File").is_some());
    assert!(harness.query_by_label("+ Folder").is_some());
    assert!(harness.query_by_label("Upload").is_some());
    assert!(harness.query_by_label("Download").is_some());

    // Open Dockable Bottom Terminal Drawer from masthead, wait for PTY open, then Maximize & add Tab 2
    harness.get_by_label("Drawer").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Docked Terminal").is_some());
    harness.get_by_label("Maximize").click();
    let term_start = Instant::now();
    while term_start.elapsed() < Duration::from_secs(10) {
        harness.run_steps(1);
        if harness.query_by_label("Connected").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    harness.run_steps(2);
    assert!(harness.query_by_label("Interactive PTY Terminal").is_some());
    harness.get_by_label("+ New Tab").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_all_by_label_contains("Shell 2")
            .next()
            .is_some()
    );
}

#[test]
fn settings_panel_switches_themes_text_size_app_scale_and_updates() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1240.0, 820.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run_steps(2);
    harness.get_by_label("Settings").click();
    harness.run_steps(2);

    assert!(harness.query_by_label("Cockpit 360 Settings").is_some());
    assert!(harness.query_by_label("Theme Catalog").is_some());
    assert!(harness.query_by_label("Catppuccin Mocha").is_some());
    assert!(harness.query_by_label("Tokyo Night").is_some());
    assert!(harness.query_by_label("Vesper").is_some());

    // Filter to Light themes and back to All
    harness.get_by_label("Light").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Catppuccin Latte").is_some());
    assert!(harness.query_by_label("Solarized Light").is_some());
    assert!(harness.query_by_label("Tokyo Night").is_none());

    harness.get_by_label("All").click();
    harness.run_steps(2);

    // Select a herdr-cli-inspired dark theme (Tokyo Night) and verify paired light toggle
    harness.get_by_label("Tokyo Night").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_all_by_label_contains("Theme: Tokyo Night")
            .next()
            .is_some()
    );
    harness.get_by_label("Light Theme").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Dark Theme").is_some());
    assert!(
        harness
            .query_all_by_label_contains("Theme: Tokyo Night Day")
            .next()
            .is_some()
    );

    // Switch to Text & Scale tab and adjust Text Size + Overall App Scale
    harness.get_by_label("Text & Scale").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Text Size & App Scale").is_some());

    harness.get_by_label("Large (115%)").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("115% (15.5px body)").is_some());

    harness.get_by_label("125%").click();
    harness.run_steps(3);
    assert!((harness.ctx.zoom_factor() - 1.25).abs() < 0.01);
    assert!(
        harness
            .query_all_by_label_contains("Scale 125%")
            .next()
            .is_some()
    );

    // Workspace tab: verify preferences and Reset Appearance to Defaults
    harness.get_by_label("Workspace").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Show navigation sidebar").is_some());
    assert!(
        harness
            .query_by_label("Reset Appearance to Defaults")
            .is_some()
    );
    harness.get_by_label("Reset Appearance to Defaults").click();
    harness.run_steps(3);
    assert!((harness.ctx.zoom_factor() - 1.0).abs() < 0.01);
    assert!(
        harness
            .query_all_by_label_contains("Theme: Cockpit Dark · Text 100% · Scale 100%")
            .next()
            .is_some()
    );

    // Version & Updates / Version tab
    #[cfg(feature = "store")]
    {
        harness.get_by_label("Version").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Version & Build").is_some());
        assert!(harness.query_by_label("Microsoft Store Updates").is_some());
        assert!(harness.query_by_label("Copy Version Info").is_some());
        assert!(harness.query_by_label("Cockpit 360 Updates").is_none());
        assert!(harness.query_by_label("Releases Page").is_none());
    }
    #[cfg(not(feature = "store"))]
    {
        harness.get_by_label("Version & Updates").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Version & Build").is_some());
        assert!(harness.query_by_label("Cockpit 360 Updates").is_some());
        assert!(harness.query_by_label("Copy Version Info").is_some());
        assert!(harness.query_by_label("Releases Page").is_some());
    }

    harness.get_by_label("Done").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Cockpit 360 Settings").is_none());
}

#[test]
fn settings_accessible_on_compact_window_and_via_quick_jump() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(580.0, 440.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run_steps(2);
    harness.get_by_label("Search (Ctrl+K)").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Quick Jump (Ctrl+K)").is_some());
    #[cfg(feature = "store")]
    let settings_label = "[App] Open Settings (Themes, Scale & Version)";
    #[cfg(not(feature = "store"))]
    let settings_label = "[App] Open Settings (Themes, Scale & Updates)";
    #[cfg(feature = "store")]
    assert!(
        harness
            .query_by_label("[App] Check for Cockpit 360 Updates")
            .is_none()
    );
    harness.get_by_label(settings_label).click();
    harness.run_steps(2);

    let settings_rect = harness.get_by_label("Cockpit 360 Settings").rect();
    assert!(
        settings_rect.max.x <= 580.0 && settings_rect.max.y <= 440.0,
        "expected Settings modal constrained within 580x440 viewport: {settings_rect:?}"
    );
}

#[test]
fn firewall_delete_row_click_opens_confirmation_dialog() {
    use cockpit_ui::model::{
        ConnectionPhase, FirewallRule, FirewallStatus, HostSessionState, NetworkSubTab, ViewTab,
    };
    use cockpit_ui::profiles::ConnectionProfile;

    let mut app = CockpitApp::new_isolated_fixture();
    let profile = ConnectionProfile::new_ssh("fw-host", "ops@fw-host", Some(22));
    let mut session = HostSessionState::new(1, profile, ViewTab::Network, None);
    session.phase = ConnectionPhase::Connected;
    session.network_subtab = NetworkSubTab::Firewall;
    session.firewall = FirewallStatus {
        backend: "ufw".to_owned(),
        active: Some(true),
        summary: "Status: active".to_owned(),
        rules: vec![FirewallRule {
            id: "1".to_owned(),
            target: "22/tcp".to_owned(),
            action: "ALLOW IN".to_owned(),
            source: "Anywhere".to_owned(),
            raw: "22/tcp ALLOW Anywhere".to_owned(),
        }],
    };
    app.set_fixture_session(session);

    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .build_eframe(move |_| app);

    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Confirm Delete Firewall Rule")
            .is_none()
    );
    harness.get_by_label("Delete").click();
    harness.run_steps(2);

    assert!(
        harness
            .query_by_label("Confirm Delete Firewall Rule")
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("drop your current SSH")
            .next()
            .is_some()
    );
    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Confirm Delete Firewall Rule")
            .is_none()
    );
}

#[cfg(feature = "store")]
#[test]
fn store_build_renders_no_updater_controls() {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .build_eframe(|_| CockpitApp::new_without_restore(None));

    harness.run_steps(2);
    harness.get_by_label("Search (Ctrl+K)").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("[App] Check for Cockpit 360 Updates")
            .is_none()
    );
    harness
        .get_by_label("[App] Open Settings (Themes, Scale & Version)")
        .click();
    harness.run_steps(2);

    assert!(harness.query_by_label("Version").is_some());
    harness.get_by_label("Version").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Version & Build").is_some());
    assert!(
        harness
            .query_all_by_label("Microsoft Store (MSIX)")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("Microsoft Store Updates").is_some());
    assert!(
        harness
            .query_all_by_label_contains("Check for updates")
            .next()
            .is_none()
    );
    assert!(harness.query_by_label("Releases Page").is_none());
    assert!(harness.query_by_label("Check Now").is_none());
}
