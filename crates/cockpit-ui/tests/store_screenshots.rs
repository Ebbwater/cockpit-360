//! Headless Microsoft Store screenshot renderer for Cockpit 360.
//!
//! Renders crisp 1366x768 1:1 RGBA PNGs using `egui_kittest`'s offscreen `wgpu`
//! renderer and sanitized synthetic host fixtures (no network I/O, no reading
//! local profiles or Tailscale hostnames).
//!
//! Usage:
//!   COCKPIT_SHOT_DIR=$PWD/docs/store-screenshots \
//!     cargo test -p cockpit-ui --features store --locked \
//!     --test store_screenshots store_screenshots -- --ignored

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;

use cockpit_proto::{ServerInfo, SuperuserState};
use cockpit_ui::app::CockpitApp;
use cockpit_ui::model::{
    BlockDeviceInfo, ConnectionPhase, DiscoveredPlugin, FirewallRule, FirewallStatus,
    HardwareInfoData, HostSessionState, JournalEntry, ListeningSocketInfo, MountInfo,
    NetInterfaceInfo, NetRouteInfo, OverviewSubView, PciDeviceRow, PluginKind, PluginNavEntry,
    ProcessRow, RemoteDirEntry, SystemOverviewData, SystemdUnitDetail, SystemdUnitRow, ViewTab,
};
use cockpit_ui::profiles::{ConnectionProfile, TailscaleHost};
use cockpit_ui::settings::SettingsTab;
use cockpit_ui::theme::ThemeId;
use egui_kittest::Harness;

const SHOT_SIZE: egui::Vec2 = egui::vec2(1366.0, 768.0);

fn shot_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("COCKPIT_SHOT_DIR") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("docs/store-screenshots")
}

fn synthetic_profiles() -> (Vec<ConnectionProfile>, Vec<TailscaleHost>) {
    let web =
        ConnectionProfile::new_ssh("web-prod-01", "deploy@web-prod-01.tailnet.ts.net", Some(22));
    let db = ConnectionProfile::new_ssh(
        "db-replica-01",
        "ops@db-replica-01.tailnet.ts.net",
        Some(22),
    );
    let edge = ConnectionProfile::new_ws(
        "edge-proxy-02",
        "wss://edge-proxy-02.example.net:9090",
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
        TailscaleHost {
            hostname: "build-runner-01".to_owned(),
            dns_name: "build-runner-01.tailnet.ts.net".to_owned(),
            tailscale_ip: "100.64.0.29".to_owned(),
            os: "linux".to_owned(),
            online: true,
            is_self: false,
        },
    ];
    (vec![web, db, edge], peers)
}

fn synthetic_session(id: u64, host: &str, tab: ViewTab) -> HostSessionState {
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
        hardware_model: "Standard PC (Q35 + ICH9)".to_owned(),
        chassis: "vm".to_owned(),
        timezone: "UTC".to_owned(),
        ntp_enabled: Some(true),
        ntp_synchronized: Some(true),
        cpu_model: "AMD EPYC 7763 64-Core Processor".to_owned(),
        cpu_cores: 8,
        uptime_secs: 19.0 * 86_400.0 + 14_520.0,
        load_1: 1.42,
        load_5: 1.18,
        load_15: 0.96,
        cpu_usage_pct: Some(36.4),
        cpu_user_pct: 24.8,
        cpu_sys_pct: 9.2,
        cpu_iowait_pct: 2.4,
        cpu_history: VecDeque::from(vec![
            22.0, 24.5, 21.0, 27.0, 31.2, 29.8, 33.4, 38.9, 34.1, 32.0, 35.6, 36.4,
        ]),
        cpu_user_history: VecDeque::from(vec![
            15.0, 16.5, 14.0, 18.0, 21.0, 20.0, 22.8, 26.4, 23.0, 21.5, 24.0, 24.8,
        ]),
        cpu_sys_history: VecDeque::from(vec![
            5.5, 6.2, 5.4, 7.0, 7.8, 7.5, 8.2, 9.8, 8.7, 8.1, 9.0, 9.2,
        ]),
        cpu_iowait_history: VecDeque::from(vec![
            1.5, 1.8, 1.6, 2.0, 2.4, 2.3, 2.4, 2.7, 2.4, 2.4, 2.6, 2.4,
        ]),
        cpu_per_core: vec![42.0, 31.0, 46.0, 28.0, 38.0, 33.0, 44.0, 29.0],
        mem_total_bytes: 16 * 1024 * 1024 * 1024,
        mem_used_bytes: 8_160_437_862,
        mem_cached_bytes: 4_724_464_025,
        swap_total_bytes: 4 * 1024 * 1024 * 1024,
        swap_used_bytes: 268_435_456,
        mem_used_mib_history: VecDeque::from(vec![
            7100.0, 7250.0, 7380.0, 7420.0, 7560.0, 7610.0, 7690.0, 7740.0, 7782.0,
        ]),
        mem_cached_mib_history: VecDeque::from(vec![
            4310.0, 4340.0, 4380.0, 4410.0, 4450.0, 4480.0, 4495.0, 4500.0, 4505.0,
        ]),
        swap_used_mib_history: VecDeque::from(vec![256.0; 9]),
        disk_read_bps: 18_400_000.0,
        disk_write_bps: 6_250_000.0,
        disk_read_history: VecDeque::from(vec![10.4, 12.1, 15.8, 14.2, 16.9, 17.8, 18.4]),
        disk_write_history: VecDeque::from(vec![3.2, 4.1, 4.8, 5.0, 5.4, 5.9, 6.25]),
        net_rx_total_bps: 9_840_000.0,
        net_tx_total_bps: 4_720_000.0,
        net_rx_history: VecDeque::from(vec![6.2, 7.1, 7.8, 8.4, 9.1, 9.5, 9.84]),
        net_tx_history: VecDeque::from(vec![2.9, 3.3, 3.7, 4.0, 4.3, 4.5, 4.72]),
        ..SystemOverviewData::default()
    };
    s.overview_subview = OverviewSubView::Summary;

    s.hardware = HardwareInfoData {
        loaded: true,
        cpu_summary: vec![
            ("Architecture".to_owned(), "x86_64".to_owned()),
            (
                "Model".to_owned(),
                "AMD EPYC 7763 64-Core Processor".to_owned(),
            ),
            ("vCPUs".to_owned(), "8".to_owned()),
        ],
        pci_devices: vec![PciDeviceRow {
            slot: "00:02.0".to_owned(),
            class: "Ethernet controller".to_owned(),
            description: "Virtio network device".to_owned(),
        }],
        ..HardwareInfoData::default()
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
            name: "caddy.service".to_owned(),
            description: "Caddy TLS edge router".to_owned(),
            load_state: "loaded".to_owned(),
            active_state: "active".to_owned(),
            sub_state: "running".to_owned(),
            unit_file_state: "enabled".to_owned(),
            unit_path: "/lib/systemd/system/caddy.service".to_owned(),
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
            name: "containerd.service".to_owned(),
            description: "containerd container runtime".to_owned(),
            load_state: "loaded".to_owned(),
            active_state: "active".to_owned(),
            sub_state: "running".to_owned(),
            unit_file_state: "enabled".to_owned(),
            unit_path: "/lib/systemd/system/containerd.service".to_owned(),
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
        recent_logs: vec![
            JournalEntry {
                timestamp_display: "12:04:19".to_owned(),
                priority: 6,
                unit: "nginx.service".to_owned(),
                message: "Started A high performance web server and reverse proxy server.".to_owned(),
                pid: "1482".to_owned(),
                boot_id: "a1b2c3".to_owned(),
                syslog_identifier: "systemd".to_owned(),
                raw_json: "{}".to_owned(),
            },
            JournalEntry {
                timestamp_display: "12:05:01".to_owned(),
                priority: 6,
                unit: "nginx.service".to_owned(),
                message: "Reloaded worker configuration cleanly".to_owned(),
                pid: "1482".to_owned(),
                boot_id: "a1b2c3".to_owned(),
                syslog_identifier: "nginx".to_owned(),
                raw_json: "{}".to_owned(),
            },
        ],
        ..SystemdUnitDetail::default()
    });

    s.journal_entries = vec![JournalEntry {
        timestamp_display: "12:05:01".to_owned(),
        priority: 6,
        unit: "nginx.service".to_owned(),
        message: "Reloaded worker pool cleanly".to_owned(),
        pid: "1482".to_owned(),
        boot_id: "a1b2c3".to_owned(),
        syslog_identifier: "nginx".to_owned(),
        raw_json: "{}".to_owned(),
    }];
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
    s.interfaces = vec![NetInterfaceInfo {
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
        dns: vec!["1.1.1.1".to_owned()],
        nm_connection: None,
    }];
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
    s.dir_entries = vec![RemoteDirEntry {
        name: "cockpit.conf".to_owned(),
        kind: "file".to_owned(),
        size_bytes: Some(412),
        mode: "0644".to_owned(),
        owner: "root:root".to_owned(),
        modified: "2026-11-28 09:15".to_owned(),
    }];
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
        ProcessRow {
            pid: 3110,
            user: "root".to_owned(),
            state: "S".to_owned(),
            cpu: 3.1,
            mem: 0.9,
            rss_kb: 147_456,
            etime: "14-01:05:15".to_owned(),
            cmd: "/usr/sbin/tailscaled --state=/var/lib/tailscale/tailscaled.state".to_owned(),
        },
    ];
    s.plugins = vec![DiscoveredPlugin {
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
    }];
    s.net_rates = HashMap::new();
    s.net_iface_rx_history = HashMap::new();
    s.net_iface_tx_history = HashMap::new();
    s
}

fn save_shot(harness: &mut Harness<'_, CockpitApp>, out_dir: &std::path::Path, filename: &str) {
    harness.run_steps(3);
    let image = harness
        .render()
        .expect("offscreen wgpu render must succeed");
    let path = out_dir.join(filename);
    image.save(&path).expect("save screenshot PNG");
    assert_eq!(image.width(), 1366);
    assert_eq!(image.height(), 768);
}

#[test]
#[ignore = "generates Microsoft Store 1366x768 screenshots on demand"]
fn store_screenshots() {
    let out_dir = shot_dir();
    std::fs::create_dir_all(&out_dir).expect("create store screenshot output dir");

    // 1. System Overview hero shot (used directly by make-store-art.py for posters & banners)
    let mut app_overview = CockpitApp::new_isolated_fixture();
    let (profiles, peers) = synthetic_profiles();
    app_overview.set_fixture_profiles(profiles.clone(), peers.clone());
    app_overview.set_fixture_session(synthetic_session(2, "db-replica-01", ViewTab::Metrics));
    app_overview.set_fixture_session(synthetic_session(1, "web-prod-01", ViewTab::Overview));
    app_overview.set_fixture_theme(ThemeId::CockpitDark);
    let mut h_overview = Harness::builder()
        .with_size(SHOT_SIZE)
        .wgpu()
        .build_eframe(move |_cc| app_overview);
    save_shot(
        &mut h_overview,
        &out_dir,
        "cockpit360-store-1366x768-overview.png",
    );

    // 2. Systemd Units + unit inspector
    h_overview
        .state_mut()
        .set_fixture_session(synthetic_session(1, "web-prod-01", ViewTab::Systemd));
    save_shot(
        &mut h_overview,
        &out_dir,
        "cockpit360-store-1366x768-systemd.png",
    );

    // 3. Metrics & History
    h_overview
        .state_mut()
        .set_fixture_session(synthetic_session(1, "web-prod-01", ViewTab::Metrics));
    save_shot(
        &mut h_overview,
        &out_dir,
        "cockpit360-store-1366x768-metrics.png",
    );

    // 4. Settings -> Themes showcase
    h_overview
        .state_mut()
        .set_fixture_session(synthetic_session(1, "web-prod-01", ViewTab::Overview));
    h_overview
        .state_mut()
        .set_fixture_settings(true, SettingsTab::Themes);
    save_shot(
        &mut h_overview,
        &out_dir,
        "cockpit360-store-1366x768-themes.png",
    );

    // 5. Connection Manager + Tailscale peers
    let mut app_connect = CockpitApp::new_isolated_fixture();
    app_connect.set_fixture_profiles(profiles, peers);
    app_connect.set_fixture_theme(ThemeId::CockpitDark);
    let mut h_connect = Harness::builder()
        .with_size(SHOT_SIZE)
        .wgpu()
        .build_eframe(move |_cc| app_connect);
    save_shot(
        &mut h_connect,
        &out_dir,
        "cockpit360-store-1366x768-connect.png",
    );
}
