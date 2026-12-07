//! Headless accessibility audit for Cockpit 360: AccessKit tree completeness,
//! named interactive controls, keyboard navigation/zoom, text census under
//! scaling, and WCAG 2.2 AA contrast verification across built-in themes.

use std::collections::{BTreeMap, HashMap, VecDeque};

use cockpit_proto::{ServerInfo, SuperuserState};
use cockpit_ui::app::CockpitApp;
use cockpit_ui::model::{
    BlockDeviceInfo, ConnectionPhase, DiscoveredPlugin, FirewallRule, FirewallStatus,
    HardwareInfoData, HostSessionState, JournalEntry, ListeningSocketInfo, MountInfo,
    NetInterfaceInfo, NetRouteInfo, OverviewSubView, PciDeviceRow, PluginKind, PluginNavEntry,
    ProcessRow, RemoteDirEntry, SystemOverviewData, SystemdUnitDetail, SystemdUnitRow,
    UserAccountInfo, ViewTab,
};
use cockpit_ui::profiles::{ConnectionProfile, TailscaleHost};
use cockpit_ui::settings::SettingsTab;
use cockpit_ui::theme::{CockpitPalette, StatusTone, ThemeId};
use egui::{Color32, Modifiers, Rect};
use egui_kittest::{Harness, Node, kittest::NodeT, kittest::Queryable};

const AUDIT_SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

fn sample_profiles() -> (Vec<ConnectionProfile>, Vec<TailscaleHost>) {
    let mut ssh_prod =
        ConnectionProfile::new_ssh("web-prod-01", "deploy@web-prod-01.tailnet.ts.net", Some(22));
    ssh_prod.use_native_ssh = false;
    let ssh_db = ConnectionProfile::new_ssh("db-replica-01", "ops@100.64.0.14", Some(2222));
    let ws_edge = ConnectionProfile::new_ws(
        "edge-proxy-02",
        "wss://edge-proxy-02.internal:9090",
        "admin",
        false,
    );

    let peers = vec![
        TailscaleHost {
            hostname: "web-prod-01".to_owned(),
            dns_name: "web-prod-01.tailnet.ts.net".to_owned(),
            tailscale_ip: "100.64.0.11".to_owned(),
            os: "linux".to_owned(),
            online: true,
            is_self: false,
        },
        TailscaleHost {
            hostname: "db-replica-01".to_owned(),
            dns_name: "db-replica-01.tailnet.ts.net".to_owned(),
            tailscale_ip: "100.64.0.14".to_owned(),
            os: "linux".to_owned(),
            online: true,
            is_self: false,
        },
    ];
    (vec![ssh_prod, ssh_db, ws_edge], peers)
}

fn build_rich_session(id: u64, host: &str, tab: ViewTab) -> HostSessionState {
    let profile =
        ConnectionProfile::new_ssh(host, format!("deploy@{host}.tailnet.ts.net"), Some(22));
    let mut s = HostSessionState::new(id, profile, tab, Some("nginx.service".to_owned()));
    s.phase = ConnectionPhase::Connected;
    s.superuser = SuperuserState {
        current: "sudo".to_owned(),
        bridges: vec!["sudo".to_owned(), "polkit".to_owned()],
    };

    let mut os_release = BTreeMap::new();
    os_release.insert("NAME".to_owned(), "Ubuntu".to_owned());
    os_release.insert("PRETTY_NAME".to_owned(), "Ubuntu 24.04.2 LTS".to_owned());
    os_release.insert("VERSION_ID".to_owned(), "24.04".to_owned());
    s.server_info = Some(ServerInfo {
        version: 1,
        host: Some(host.to_owned()),
        channel_seed: Some("cockpit-360".to_owned()),
        os_release,
        ..ServerInfo::default()
    });

    s.overview = SystemOverviewData {
        hostname: host.to_owned(),
        pretty_hostname: host.to_owned(),
        static_hostname: host.to_owned(),
        kernel: "6.8.0-45-generic".to_owned(),
        architecture: "x86_64".to_owned(),
        virtualization: "kvm".to_owned(),
        system_state: "running".to_owned(),
        systemd_version: "255.4-1ubuntu8.4".to_owned(),
        hardware_vendor: "QEMU".to_owned(),
        hardware_model: "Standard PC (Q35 + ICH9, 2009)".to_owned(),
        hardware_serial: "Not Set".to_owned(),
        chassis: "vm".to_owned(),
        machine_id: "7a1d88c4b0e94d1f9b03f2b6c1e2a901".to_owned(),
        bios_version: "rel-1.16.3-0".to_owned(),
        timezone: "UTC".to_owned(),
        ntp_enabled: Some(true),
        ntp_synchronized: Some(true),
        cpu_model: "AMD EPYC 7763 64-Core Processor".to_owned(),
        cpu_cores: 8,
        uptime_secs: 14.0 * 86_400.0 + 3_912.0,
        load_1: 1.42,
        load_5: 1.18,
        load_15: 0.96,
        cpu_usage_pct: Some(34.2),
        cpu_user_pct: 23.4,
        cpu_sys_pct: 8.6,
        cpu_iowait_pct: 2.2,
        cpu_history: VecDeque::from(vec![
            18.0, 21.0, 24.0, 22.0, 28.0, 31.0, 29.0, 35.0, 38.0, 33.0, 34.2,
        ]),
        cpu_user_history: VecDeque::from(vec![
            12.0, 14.0, 16.0, 15.0, 19.0, 21.0, 20.0, 24.0, 26.0, 22.0, 23.4,
        ]),
        cpu_sys_history: VecDeque::from(vec![
            5.0, 5.5, 6.0, 5.5, 7.0, 7.8, 7.2, 8.8, 9.2, 8.5, 8.6,
        ]),
        cpu_iowait_history: VecDeque::from(vec![
            1.0, 1.5, 2.0, 1.5, 2.0, 2.2, 1.8, 2.2, 2.8, 2.5, 2.2,
        ]),
        cpu_per_core: vec![38.0, 29.0, 41.0, 24.0, 36.0, 31.0, 44.0, 30.0],
        mem_total_bytes: 16 * 1024 * 1024 * 1024,
        mem_used_bytes: 7_730_941_132,
        mem_cached_bytes: 4_402_341_478,
        swap_total_bytes: 2 * 1024 * 1024 * 1024,
        swap_used_bytes: 134_217_728,
        mem_used_mib_history: VecDeque::from(vec![
            6900.0, 7020.0, 7110.0, 7250.0, 7310.0, 7370.0, 7373.0,
        ]),
        mem_cached_mib_history: VecDeque::from(vec![
            4100.0, 4120.0, 4160.0, 4180.0, 4190.0, 4195.0, 4198.0,
        ]),
        swap_used_mib_history: VecDeque::from(vec![128.0; 7]),
        disk_read_bps: 14_200_000.0,
        disk_write_bps: 4_850_000.0,
        disk_read_history: VecDeque::from(vec![8.4, 9.1, 11.2, 13.5, 14.2]),
        disk_write_history: VecDeque::from(vec![3.1, 4.0, 3.8, 4.5, 4.85]),
        net_rx_total_bps: 6_420_000.0,
        net_tx_total_bps: 3_180_000.0,
        net_rx_history: VecDeque::from(vec![4.2, 5.1, 5.8, 6.1, 6.42]),
        net_tx_history: VecDeque::from(vec![2.1, 2.5, 2.9, 3.0, 3.18]),
        reboot_required: false,
        reboot_packages: Vec::new(),
    };
    s.overview_subview = OverviewSubView::Summary;

    s.hardware = HardwareInfoData {
        loaded: true,
        loading: false,
        cpu_summary: vec![
            ("Architecture".to_owned(), "x86_64".to_owned()),
            (
                "Model".to_owned(),
                "AMD EPYC 7763 64-Core Processor".to_owned(),
            ),
            ("vCPUs".to_owned(), "8".to_owned()),
        ],
        vulnerabilities: vec![(
            "Spectre v1".to_owned(),
            "Mitigation: usercopy/swapgs".to_owned(),
        )],
        pci_devices: vec![PciDeviceRow {
            slot: "00:02.0".to_owned(),
            class: "Ethernet controller".to_owned(),
            description: "Red Hat, Inc. Virtio network device".to_owned(),
        }],
        pci_filter: String::new(),
    };

    s.units = vec![
        SystemdUnitRow {
            name: "nginx.service".to_owned(),
            description: "A high performance web server and reverse proxy server".to_owned(),
            load_state: "loaded".to_owned(),
            active_state: "active".to_owned(),
            sub_state: "running".to_owned(),
            unit_file_state: "enabled".to_owned(),
            unit_path: "/lib/systemd/system/nginx.service".to_owned(),
        },
        SystemdUnitRow {
            name: "postgresql@16-main.service".to_owned(),
            description: "PostgreSQL Cluster 16-main".to_owned(),
            load_state: "loaded".to_owned(),
            active_state: "active".to_owned(),
            sub_state: "running".to_owned(),
            unit_file_state: "enabled".to_owned(),
            unit_path: "/lib/systemd/system/postgresql@.service".to_owned(),
        },
        SystemdUnitRow {
            name: "tailscaled.service".to_owned(),
            description: "Tailscale node agent".to_owned(),
            load_state: "loaded".to_owned(),
            active_state: "active".to_owned(),
            sub_state: "running".to_owned(),
            unit_file_state: "enabled".to_owned(),
            unit_path: "/lib/systemd/system/tailscaled.service".to_owned(),
        },
        SystemdUnitRow {
            name: "backup-sync.service".to_owned(),
            description: "Nightly offsite WAL archive sync".to_owned(),
            load_state: "loaded".to_owned(),
            active_state: "failed".to_owned(),
            sub_state: "failed".to_owned(),
            unit_file_state: "enabled".to_owned(),
            unit_path: "/etc/systemd/system/backup-sync.service".to_owned(),
        },
    ];
    s.units_version = 1;
    s.selected_unit = Some("nginx.service".to_owned());
    s.unit_detail = Some(SystemdUnitDetail {
        name: "nginx.service".to_owned(),
        description: "A high performance web server and reverse proxy server".to_owned(),
        load_state: "loaded".to_owned(),
        active_state: "active".to_owned(),
        sub_state: "running".to_owned(),
        unit_file_state: "enabled".to_owned(),
        fragment_path: "/lib/systemd/system/nginx.service".to_owned(),
        main_pid: Some(1482),
        memory_current: Some(48 * 1024 * 1024),
        tasks_current: Some(9),
        n_restarts: Some(0),
        active_enter_usec: Some(1_700_000_000_000_000),
        requires: vec!["network.target".to_owned()],
        wants: vec!["network-online.target".to_owned()],
        wanted_by: vec!["multi-user.target".to_owned()],
        after: vec!["network-online.target".to_owned()],
        listen_addrs: vec!["0.0.0.0:443".to_owned(), "[::]:443".to_owned()],
        unit_file_contents: Some("[Unit]\nDescription=nginx HTTP server\n[Service]\nType=forking\nExecStart=/usr/sbin/nginx\n".to_owned()),
        recent_logs: vec![JournalEntry {
            timestamp_display: "12:04:19".to_owned(),
            priority: 6,
            unit: "nginx.service".to_owned(),
            message: "Started A high performance web server and reverse proxy server.".to_owned(),
            pid: "1482".to_owned(),
            boot_id: "a1b2c3".to_owned(),
            syslog_identifier: "systemd".to_owned(),
            raw_json: "{}".to_owned(),
        }],
        ..SystemdUnitDetail::default()
    });

    s.journal_entries = vec![
        JournalEntry {
            timestamp_display: "12:05:01".to_owned(),
            priority: 6,
            unit: "nginx.service".to_owned(),
            message: "Reloaded worker pool cleanly after TLS renewal".to_owned(),
            pid: "1482".to_owned(),
            boot_id: "a1b2c3".to_owned(),
            syslog_identifier: "nginx".to_owned(),
            raw_json: r#"{"PRIORITY":"6","_SYSTEMD_UNIT":"nginx.service"}"#.to_owned(),
        },
        JournalEntry {
            timestamp_display: "12:05:14".to_owned(),
            priority: 3,
            unit: "backup-sync.service".to_owned(),
            message: "Remote S3 endpoint returned HTTP 503 during WAL push".to_owned(),
            pid: "3904".to_owned(),
            boot_id: "a1b2c3".to_owned(),
            syslog_identifier: "wal-sync".to_owned(),
            raw_json: r#"{"PRIORITY":"3","_SYSTEMD_UNIT":"backup-sync.service"}"#.to_owned(),
        },
    ];
    s.journal_version = 1;

    s.mounts = vec![
        MountInfo {
            source: "/dev/nvme0n1p2".to_owned(),
            fstype: "ext4".to_owned(),
            total_bytes: 120 * 1024 * 1024 * 1024,
            used_bytes: 46 * 1024 * 1024 * 1024,
            avail_bytes: 74 * 1024 * 1024 * 1024,
            mountpoint: "/".to_owned(),
        },
        MountInfo {
            source: "/dev/nvme1n1p1".to_owned(),
            fstype: "xfs".to_owned(),
            total_bytes: 500 * 1024 * 1024 * 1024,
            used_bytes: 215 * 1024 * 1024 * 1024,
            avail_bytes: 285 * 1024 * 1024 * 1024,
            mountpoint: "/var/lib/postgresql".to_owned(),
        },
    ];
    s.block_devices = vec![BlockDeviceInfo {
        name: "nvme0n1".to_owned(),
        raw_name: "/dev/nvme0n1".to_owned(),
        kind: "disk".to_owned(),
        size_bytes: 128 * 1024 * 1024 * 1024,
        fstype: "gpt".to_owned(),
        mountpoint: String::new(),
        model: "QEMU NVMe Ctrl".to_owned(),
        serial: "NVME-001".to_owned(),
        tran: "nvme".to_owned(),
        rota: false,
        uuid: "8f3b21a0".to_owned(),
        label: "root".to_owned(),
        state: "live".to_owned(),
        smart_health: Some("PASSED".to_owned()),
        smart_temp_c: Some(36),
        smart_power_on_hours: Some(2180),
    }];

    s.interfaces = vec![
        NetInterfaceInfo {
            name: "eth0".to_owned(),
            kind: "ether".to_owned(),
            operstate: "up".to_owned(),
            mac: "52:54:00:ab:cd:11".to_owned(),
            mtu: 1500,
            addresses: vec!["10.24.0.11/24".to_owned()],
            rx_bytes: 18_420_000_000,
            tx_bytes: 9_110_000_000,
            rx_bytes_per_sec: 4_800_000.0,
            tx_bytes_per_sec: 2_300_000.0,
            ipv4_method: "manual".to_owned(),
            ipv4_addresses: vec!["10.24.0.11/24".to_owned()],
            gateway: "10.24.0.1".to_owned(),
            dns: vec!["1.1.1.1".to_owned(), "9.9.9.9".to_owned()],
            nm_connection: Some("Wired connection 1".to_owned()),
        },
        NetInterfaceInfo {
            name: "tailscale0".to_owned(),
            kind: "tun".to_owned(),
            operstate: "up".to_owned(),
            mac: "00:00:00:00:00:00".to_owned(),
            mtu: 1280,
            addresses: vec!["100.64.0.11/32".to_owned()],
            rx_bytes: 4_120_000_000,
            tx_bytes: 2_440_000_000,
            rx_bytes_per_sec: 1_620_000.0,
            tx_bytes_per_sec: 880_000.0,
            ipv4_method: "auto".to_owned(),
            ipv4_addresses: vec!["100.64.0.11/32".to_owned()],
            gateway: String::new(),
            dns: vec!["100.100.100.100".to_owned()],
            nm_connection: None,
        },
    ];
    s.routes = vec![NetRouteInfo {
        dst: "default".to_owned(),
        gateway: "10.24.0.1".to_owned(),
        dev: "eth0".to_owned(),
        protocol: "static".to_owned(),
        metric: Some(100),
    }];
    s.sockets = vec![ListeningSocketInfo {
        proto: "tcp".to_owned(),
        local_addr: "0.0.0.0:443".to_owned(),
        process: "nginx".to_owned(),
    }];
    s.firewall = FirewallStatus {
        backend: "ufw".to_owned(),
        active: Some(true),
        summary: "Status: active".to_owned(),
        rules: vec![FirewallRule {
            id: "1".to_owned(),
            target: "443/tcp".to_owned(),
            action: "ALLOW IN".to_owned(),
            source: "Anywhere".to_owned(),
            raw: "443/tcp ALLOW Anywhere".to_owned(),
        }],
    };

    s.accounts = vec![UserAccountInfo {
        username: "deploy".to_owned(),
        uid: 1000,
        gid: 1000,
        full_name: "Deploy Automation".to_owned(),
        home: "/home/deploy".to_owned(),
        shell: "/bin/bash".to_owned(),
        groups: vec!["sudo".to_owned(), "docker".to_owned()],
        is_admin: true,
        locked: false,
        logged_in: true,
        last_login: "2026-12-06 11:42 UTC".to_owned(),
        ssh_keys: vec![
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMockKey deploy@workstation".to_owned(),
        ],
    }];

    s.dir_entries = vec![RemoteDirEntry {
        name: "cockpit.conf".to_owned(),
        kind: "file".to_owned(),
        size_bytes: Some(412),
        mode: "0644".to_owned(),
        owner: "root:root".to_owned(),
        modified: "2026-11-28 09:15".to_owned(),
    }];
    s.file_selected_path = "/etc/cockpit/cockpit.conf".to_owned();
    s.file_content =
        "[WebService]\nOrigins = https://web-prod-01.tailnet.ts.net\nAllowUnencrypted = false\n"
            .to_owned();

    s.processes = vec![
        ProcessRow {
            pid: 1482,
            user: "www-data".to_owned(),
            state: "S".to_owned(),
            cpu: 6.4,
            mem: 1.8,
            rss_kb: 294_912,
            etime: "14-01:05:12".to_owned(),
            cmd: "nginx: worker process".to_owned(),
        },
        ProcessRow {
            pid: 2104,
            user: "postgres".to_owned(),
            state: "R".to_owned(),
            cpu: 18.2,
            mem: 7.4,
            rss_kb: 1_212_416,
            etime: "14-01:05:10".to_owned(),
            cmd: "postgres: 16/main: checkpointer".to_owned(),
        },
    ];
    s.plugins = vec![
        DiscoveredPlugin {
            id: "processes".to_owned(),
            label: "Processes".to_owned(),
            description: "Native host process explorer".to_owned(),
            version: "builtin".to_owned(),
            order: 10,
            entry_path: "/processes".to_owned(),
            kind: PluginKind::CoreBuiltIn,
            external_url: None,
            pty_spawn: None,
            pty_environ: Vec::new(),
            nav_entries: vec![PluginNavEntry {
                label: "Processes".to_owned(),
                path: "/processes".to_owned(),
                order: 10,
            }],
            csp: None,
        },
        DiscoveredPlugin {
            id: "machines".to_owned(),
            label: "Virtual Machines".to_owned(),
            description: "KVM / libvirt guest management".to_owned(),
            version: "314".to_owned(),
            order: 40,
            entry_path: "/machines/index.html".to_owned(),
            kind: PluginKind::CockpitHtmlJs,
            external_url: None,
            pty_spawn: None,
            pty_environ: Vec::new(),
            nav_entries: Vec::new(),
            csp: None,
        },
    ];

    // Pre-populate per-interface history map cleanly.
    s.net_rates = HashMap::new();
    s.net_iface_rx_history = HashMap::new();
    s.net_iface_tx_history = HashMap::new();
    s
}

fn build_fixture_app(initial_tab: ViewTab) -> CockpitApp {
    let mut app = CockpitApp::new_isolated_fixture();
    let (profiles, peers) = sample_profiles();
    app.set_fixture_profiles(profiles, peers);

    let secondary = build_rich_session(2, "db-replica-01", ViewTab::Metrics);
    let primary = build_rich_session(1, "web-prod-01", initial_tab);
    app.set_fixture_session(secondary);
    app.set_fixture_session(primary);
    app
}

fn build_harness<'a>(app: CockpitApp, size: egui::Vec2) -> Harness<'a, CockpitApp> {
    Harness::builder()
        .with_size(size)
        .build_eframe(move |_cc| app)
}

fn collect_all_nodes<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    out.push(node);
    for child in node.children() {
        collect_all_nodes(child, out);
    }
}

fn node_name(node: &Node<'_>) -> Option<String> {
    let ak = node.accesskit_node();
    [ak.label(), ak.value(), ak.description()]
        .into_iter()
        .flatten()
        .find(|s| !s.trim().is_empty())
}

fn text_census_and_overlaps(shapes: &[egui::epaint::ClippedShape]) -> (usize, usize, Vec<String>) {
    let mut visible_boxes: Vec<(Rect, String)> = Vec::new();
    let mut visible = 0usize;
    let mut clipped = 0usize;

    for cs in shapes {
        if let egui::Shape::Text(text_shape) = &cs.shape {
            let text = text_shape.galley.text().trim();
            if text.is_empty() {
                continue;
            }
            let vis = text_shape.visual_bounding_rect().intersect(cs.clip_rect);
            if vis.width() > 0.5 && vis.height() > 0.5 {
                visible += 1;
                visible_boxes.push((vis, text.to_owned()));
            } else {
                clipped += 1;
            }
        }
    }

    let mut overlaps = Vec::new();
    for i in 0..visible_boxes.len() {
        for j in (i + 1)..visible_boxes.len() {
            let hit = visible_boxes[i].0.intersect(visible_boxes[j].0);
            if hit.width() > 2.0 && hit.height() > 2.0 {
                overlaps.push(format!(
                    "{:?} x {:?}",
                    visible_boxes[i].1, visible_boxes[j].1
                ));
            }
        }
    }

    (visible, clipped, overlaps)
}

fn srgb_channel_luma(v: u8) -> f64 {
    let s = f64::from(v) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn rel_luma(c: Color32) -> f64 {
    0.2126 * srgb_channel_luma(c.r())
        + 0.7152 * srgb_channel_luma(c.g())
        + 0.0722 * srgb_channel_luma(c.b())
}

fn contrast_ratio(fg: Color32, bg: Color32) -> f64 {
    let l1 = rel_luma(fg);
    let l2 = rel_luma(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn a11y_connection_manager_has_zero_unnamed_widgets() {
    let mut app = CockpitApp::new_isolated_fixture();
    let (profiles, peers) = sample_profiles();
    app.set_fixture_profiles(profiles, peers);

    let mut harness = build_harness(app, AUDIT_SIZE);
    harness.run_steps(3);
    harness.check_accessibility();

    let unnamed = harness.unnamed_widgets();
    assert!(
        unnamed.is_empty(),
        "Connection Manager must expose zero unnamed widgets, got: {unnamed:?}"
    );
}

#[test]
fn a11y_all_views_and_modals_pass_kittest_accessibility() {
    let app = build_fixture_app(ViewTab::Overview);
    let mut harness = build_harness(app, AUDIT_SIZE);

    for tab in ViewTab::ALL {
        let label = match tab {
            ViewTab::Systemd => "Systemd (4)",
            _ => tab.title(),
        };
        harness.get_by_label(label).click();
        harness.run_steps(3);
        harness.check_accessibility();
        let unnamed = harness.unnamed_widgets();
        assert!(
            unnamed.is_empty(),
            "Tab {tab:?} must have zero unnamed interactive widgets, got: {unnamed:?}"
        );
    }

    // Exercise Overview Hardware Info subview as well.
    harness.get_by_label("Overview").click();
    harness.run_steps(2);
    harness.get_by_label("Hardware Info").click();
    harness.run_steps(2);
    harness.check_accessibility();
    assert!(
        harness.unnamed_widgets().is_empty(),
        "Overview Hardware Info must have zero unnamed widgets"
    );

    // Check every Settings tab.
    for tab in SettingsTab::ALL {
        harness.state_mut().set_fixture_settings(true, tab);
        harness.run_steps(3);
        harness.check_accessibility();
        let unnamed = harness.unnamed_widgets();
        assert!(
            unnamed.is_empty(),
            "Settings tab {tab:?} must have zero unnamed widgets, got: {unnamed:?}"
        );
    }

    // Check Quick Jump Command Palette.
    harness
        .state_mut()
        .set_fixture_settings(false, SettingsTab::Themes);
    harness.state_mut().set_fixture_quick_jump(true, "sys");
    harness.run_steps(3);
    harness.check_accessibility();
    assert!(
        harness.unnamed_widgets().is_empty(),
        "Quick Jump palette must have zero unnamed widgets"
    );
}

#[test]
fn a11y_painted_telemetry_and_custom_surfaces_gap_audit() {
    let mut harness = build_harness(build_fixture_app(ViewTab::Overview), AUDIT_SIZE);
    harness.run_steps(3);

    let mut nodes = Vec::new();
    collect_all_nodes(harness.root(), &mut nodes);
    let tree_strings: Vec<String> = nodes.iter().filter_map(node_name).collect();

    // Status pills & badges must expose text (never color-only).
    for expected in ["running", "1 failed service(s) ->", "UTC", "web-prod-01"] {
        assert!(
            tree_strings.iter().any(|s| s.contains(expected)),
            "Expected semantic text {expected:?} in AccessKit tree"
        );
    }

    // Painter-drawn chart/meter values that do not emit AccessKit nodes today.
    let mut painted_texts: Vec<String> = Vec::new();
    for cs in &harness.output().shapes {
        if let egui::Shape::Text(t) = &cs.shape {
            let s = t.galley.text().trim();
            if !s.is_empty() {
                painted_texts.push(s.to_owned());
            }
        }
    }
    let missing_from_tree: Vec<String> = painted_texts
        .iter()
        .filter(|s| !tree_strings.iter().any(|node| node.contains(s.as_str())))
        .cloned()
        .collect();
    eprintln!(
        "AUDIT[painted-overview]: total_painted_text_runs={}, missing_from_accesskit={}, sample={:?}",
        painted_texts.len(),
        missing_from_tree.len(),
        missing_from_tree.iter().take(12).collect::<Vec<_>>()
    );
    assert!(
        missing_from_tree.is_empty(),
        "Expected Overview painted telemetry strings to be exposed in AccessKit, missing: {missing_from_tree:?}"
    );
    let has_chart_node = nodes
        .iter()
        .any(|n| n.accesskit_node().role() == egui::Role::GraphicsObject);
    let has_meter_node = nodes
        .iter()
        .any(|n| n.accesskit_node().role() == egui::Role::Meter);
    assert!(
        has_chart_node && has_meter_node,
        "Expected GraphicsObject and Meter nodes in Overview AccessKit tree"
    );

    // Systemd splitter exposes an accessible name, but its Sense::drag()-only role stays Unknown.
    harness.get_by_label("Systemd (4)").click();
    harness.run_steps(3);
    let mut systemd_nodes = Vec::new();
    collect_all_nodes(harness.root(), &mut systemd_nodes);
    let splitter = systemd_nodes
        .iter()
        .find(|n| node_name(n).as_deref() == Some("Pane resize handle"))
        .expect("Systemd view splitter should carry 'Pane resize handle' label");
    eprintln!(
        "AUDIT[splitter]: role={:?} label={:?}",
        splitter.accesskit_node().role(),
        splitter.accesskit_node().label()
    );
    assert_eq!(splitter.accesskit_node().role(), egui::Role::Splitter);
    let initial_split_val = splitter
        .accesskit_node()
        .numeric_value()
        .expect("splitter should expose numeric percentage value");
    let initial_split_x = splitter.rect().min.x;

    // Keyboard navigation: focus splitter and step with ArrowRight / ArrowLeft.
    harness.get_by_label("Pane resize handle").focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(2);
    let mut after_right_nodes = Vec::new();
    collect_all_nodes(harness.root(), &mut after_right_nodes);
    let splitter_after_right = after_right_nodes
        .iter()
        .find(|n| node_name(n).as_deref() == Some("Pane resize handle"))
        .expect("Systemd view splitter should still exist after ArrowRight");
    let right_val = splitter_after_right
        .accesskit_node()
        .numeric_value()
        .unwrap_or(initial_split_val);
    assert!(
        right_val > initial_split_val || splitter_after_right.rect().min.x > initial_split_x,
        "ArrowRight on focused splitter should widen left pane (before={initial_split_val}, after={right_val})"
    );
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_steps(2);

    // Terminal AccessKit narration (Role::Terminal + Polite live summary) & offline Alert live region.
    let term_app = build_fixture_app(ViewTab::Terminal);
    let mut term_harness = build_harness(term_app, AUDIT_SIZE);
    term_harness.run_steps(3);
    let mut term_nodes = Vec::new();
    collect_all_nodes(term_harness.root(), &mut term_nodes);
    let term_node = term_nodes
        .iter()
        .find(|n| n.accesskit_node().role() == egui::Role::Terminal)
        .expect("Terminal tab should expose a Role::Terminal node");
    let term_ak = term_node.accesskit_node();
    assert_eq!(term_ak.live(), egui::accesskit::Live::Polite);
    assert!(
        term_ak.value().is_some_and(|v| v.contains("Cursor row")),
        "Terminal AccessKit value should include visible text / cursor location"
    );

    let mut offline_app = build_fixture_app(ViewTab::Overview);
    let mut failed_session = build_rich_session(9, "offline-node", ViewTab::Overview);
    failed_session.phase = ConnectionPhase::Failed("ssh handshake refused".to_owned());
    failed_session.status_banner = Some(("Command timed out".to_owned(), true));
    offline_app.set_fixture_session(failed_session);
    let mut offline_harness = build_harness(offline_app, AUDIT_SIZE);
    offline_harness.run_steps(3);
    let mut offline_nodes = Vec::new();
    collect_all_nodes(offline_harness.root(), &mut offline_nodes);
    let has_alert_banner = offline_nodes.iter().any(|n| {
        let ak = n.accesskit_node();
        ak.role() == egui::Role::Alert
            && ak.live() == egui::accesskit::Live::Assertive
            && node_name(n).as_deref().is_some_and(|s| {
                s.contains("Command timed out") || s.contains("ssh handshake refused")
            })
    });
    assert!(
        has_alert_banner,
        "Error status banner / failed session message should expose Role::Alert with Live::Assertive"
    );
}

#[test]
fn a11y_keyboard_navigation_shortcuts_and_zoom_census() {
    let mut harness = build_harness(build_fixture_app(ViewTab::Overview), AUDIT_SIZE);
    harness.run_steps(2);

    // Ctrl+K opens Quick Jump palette.
    harness.key_press_modifiers(Modifiers::CTRL, egui::Key::K);
    harness.run_steps(3);
    assert!(
        harness.query_by_label("Quick Jump (Ctrl+K)").is_some(),
        "Ctrl+K must open Quick Jump palette"
    );

    // Close Quick Jump cleanly with Close button or Escape.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    // Verify Tab advances focus across controls without dropping out of tree.
    let mut seen_focused = 0usize;
    for _ in 0..8 {
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        let mut nodes = Vec::new();
        collect_all_nodes(harness.root(), &mut nodes);
        if nodes.iter().any(|n| n.accesskit_node().is_focused()) {
            seen_focused += 1;
        }
    }
    assert!(
        seen_focused >= 4,
        "Tab traversal must keep focus inside navigable UI controls (saw {seen_focused}/8 focused frames)"
    );

    // Zoom census at 100%, 150%, 175%, and 200% (matching Cockpit 360 app ui_scale 2.00 ceiling).
    for zoom in [1.0_f32, 1.5, 1.75, 2.0] {
        let mut z_app = build_fixture_app(ViewTab::Overview);
        z_app.set_fixture_settings(false, SettingsTab::Themes);
        let mut zh = build_harness(z_app, AUDIT_SIZE);
        zh.ctx.set_zoom_factor(zoom);
        zh.run_steps(4);
        let (vis, clipped, overlaps) = text_census_and_overlaps(&zh.output().shapes);
        eprintln!(
            "AUDIT[zoom={zoom:.2}]: effective_zoom={:.2}, visible_runs={vis}, clipped_runs={clipped}, overlaps={}",
            zh.ctx.zoom_factor(),
            overlaps.len()
        );
        assert!(
            (zh.ctx.zoom_factor() - zoom).abs() < 0.01,
            "Zoom {zoom:.2} should stay un-clamped by CockpitApp::update (got {})",
            zh.ctx.zoom_factor()
        );
        assert!(
            overlaps.is_empty(),
            "Zoom {zoom:.2} painted overlapping text runs: {overlaps:?}"
        );
        assert!(vis > 20, "Zoom {zoom:.2} must leave main content visible");
    }
}

#[test]
fn a11y_wcag_contrast_audit_across_themes() {
    for theme in [ThemeId::CockpitDark, ThemeId::CockpitLight] {
        let p = CockpitPalette::for_theme(theme, 1.0);
        let pairs: [(&str, Color32, Color32); 12] = [
            ("text_primary / canvas_bg", p.text_primary, p.canvas_bg),
            ("text_primary / card_bg", p.text_primary, p.card_bg),
            ("text_primary / well_bg", p.text_primary, p.well_bg),
            ("text_secondary / card_bg", p.text_secondary, p.card_bg),
            ("text_muted / card_bg", p.text_muted, p.card_bg),
            ("text_muted / well_bg", p.text_muted, p.well_bg),
            (
                "masthead_text / masthead_bg",
                p.masthead_text,
                p.masthead_bg,
            ),
            (
                "masthead_muted / masthead_bg",
                p.masthead_muted,
                p.masthead_bg,
            ),
            ("accent_fg / accent", p.accent_fg, p.accent),
            ("accent / card_bg", p.accent, p.card_bg),
            ("success / card_bg", p.success, p.card_bg),
            ("danger / card_bg", p.danger, p.card_bg),
        ];
        for (name, fg, bg) in pairs {
            let ratio = contrast_ratio(fg, bg);
            eprintln!("AUDIT[contrast:{theme:?}] {name}: {ratio:.2}:1");
        }
        assert!(
            contrast_ratio(p.text_primary, p.card_bg) >= 7.0,
            "{theme:?} primary body text must clear WCAG AAA (7:1)"
        );
        assert!(
            contrast_ratio(p.text_secondary, p.card_bg) >= 4.5,
            "{theme:?} secondary text must clear WCAG AA (4.5:1)"
        );
        assert!(
            contrast_ratio(p.accent_fg, p.accent) >= 4.5,
            "{theme:?} accent button text must clear WCAG AA (4.5:1)"
        );
    }

    // Verify all 19 themes maintain >= 4.5:1 across text_primary, text_secondary, text_muted,
    // accent buttons, and all 6 StatusTone chips.
    for theme in ThemeId::ALL {
        let p = CockpitPalette::for_theme(theme, 1.0);
        for (name, fg, bg) in [
            ("text_primary / card_bg", p.text_primary, p.card_bg),
            ("text_secondary / card_bg", p.text_secondary, p.card_bg),
            ("text_muted / card_bg", p.text_muted, p.card_bg),
            ("text_muted / well_bg", p.text_muted, p.well_bg),
            ("accent_fg / accent", p.accent_fg, p.accent),
        ] {
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.5,
                "Theme {theme:?} {name} ratio {ratio:.2}:1 below WCAG AA 4.5:1"
            );
        }
        for tone in [
            StatusTone::Success,
            StatusTone::Warning,
            StatusTone::Danger,
            StatusTone::Info,
            StatusTone::Neutral,
            StatusTone::Accent,
        ] {
            let (fg, bg) = p.tone_colors(tone);
            let r = contrast_ratio(fg, bg);
            if matches!(theme, ThemeId::CockpitDark | ThemeId::CockpitLight) {
                eprintln!("AUDIT[tone:{theme:?}:{tone:?}]: {r:.2}:1");
            }
            assert!(
                r >= 4.5,
                "{theme:?} tone {tone:?} pill contrast dropped below WCAG AA 4.5:1: {r:.2}:1"
            );
        }
    }
}
