use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use cockpit_proto::{
    DbusChannel, DbusOpenOptions, FsOpenOptions, StreamChannel, StreamEvent, StreamOpenOptions,
    exec_capture, fs_list, fs_read,
};
use serde_json::Value;

use crate::model::{
    BlockDeviceInfo, FirewallRule, FirewallStatus, FstabEntry, HardwareInfoData, JournalEntry,
    ListeningSocketInfo, LvmVolumeInfo, MdRaidArrayInfo, MountInfo, NetInterfaceInfo, NetRouteInfo,
    PackageUpdateInfo, PciDeviceRow, RemoteDirEntry, SystemOverviewData, UiEvent, UserAccountInfo,
};

use super::{BackendState, SessionRuntime, parse_journal_json_line};

pub(super) struct StorageNetBundle {
    pub mounts: Vec<MountInfo>,
    pub block_devices: Vec<BlockDeviceInfo>,
    pub fstab: Vec<FstabEntry>,
    pub lvm_volumes: Vec<LvmVolumeInfo>,
    pub md_arrays: Vec<MdRaidArrayInfo>,
    pub storage_logs: Vec<JournalEntry>,
    pub interfaces: Vec<NetInterfaceInfo>,
    pub routes: Vec<NetRouteInfo>,
    pub sockets: Vec<ListeningSocketInfo>,
    pub firewall: FirewallStatus,
    pub network_logs: Vec<JournalEntry>,
}

pub(super) async fn collect_overview_snapshot(
    rt: &Arc<SessionRuntime>,
    state: &Arc<BackendState>,
    session_id: u64,
    include_static: bool,
) -> anyhow::Result<SystemOverviewData> {
    let mut data = SystemOverviewData::default();
    let opts = FsOpenOptions::default();

    let (uptime_res, loadavg_res, reboot_req_res, reboot_pkgs_res) = tokio::join!(
        fs_read(&rt.client, "/proc/uptime", opts.clone()),
        fs_read(&rt.client, "/proc/loadavg", opts.clone()),
        fs_read(&rt.client, "/var/run/reboot-required", opts.clone()),
        fs_read(&rt.client, "/var/run/reboot-required.pkgs", opts.clone()),
    );

    if let Ok(r) = uptime_res {
        let s = String::from_utf8_lossy(&r.data);
        data.uptime_secs = s
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
    }
    if let Ok(r) = loadavg_res {
        let s = String::from_utf8_lossy(&r.data);
        let mut parts = s.split_whitespace();
        data.load_1 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        data.load_5 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        data.load_15 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    }
    data.reboot_required = reboot_req_res.is_ok();
    if let Ok(r) = reboot_pkgs_res {
        data.reboot_packages = String::from_utf8_lossy(&r.data)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
    }

    if include_static {
        let (
            hostname_res,
            kernel_res,
            meminfo_res,
            machine_id_res,
            cpuinfo_res,
            vendor_res,
            model_res,
            bios_res,
        ) = tokio::join!(
            fs_read(&rt.client, "/proc/sys/kernel/hostname", opts.clone()),
            fs_read(&rt.client, "/proc/sys/kernel/osrelease", opts.clone()),
            fs_read(&rt.client, "/proc/meminfo", opts.clone()),
            fs_read(&rt.client, "/etc/machine-id", opts.clone()),
            fs_read(&rt.client, "/proc/cpuinfo", opts.clone()),
            fs_read(&rt.client, "/sys/class/dmi/id/sys_vendor", opts.clone()),
            fs_read(&rt.client, "/sys/class/dmi/id/product_name", opts.clone()),
            fs_read(&rt.client, "/sys/class/dmi/id/bios_version", opts),
        );

        if let Ok(r) = hostname_res {
            data.hostname = String::from_utf8_lossy(&r.data).trim().to_owned();
        }
        if let Ok(r) = kernel_res {
            data.kernel = String::from_utf8_lossy(&r.data).trim().to_owned();
        }
        if let Ok(r) = machine_id_res {
            data.machine_id = String::from_utf8_lossy(&r.data).trim().to_owned();
        }
        if let Ok(r) = vendor_res {
            data.hardware_vendor = String::from_utf8_lossy(&r.data).trim().to_owned();
        }
        if let Ok(r) = model_res {
            data.hardware_model = String::from_utf8_lossy(&r.data).trim().to_owned();
        }
        if let Ok(r) = bios_res {
            data.bios_version = String::from_utf8_lossy(&r.data).trim().to_owned();
        }
        if let Ok(r) = cpuinfo_res {
            let text = String::from_utf8_lossy(&r.data);
            for line in text.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && matches!(k.trim(), "model name" | "Model" | "Hardware")
                {
                    data.cpu_model = v.trim().to_owned();
                    break;
                }
            }
        }
        if let Ok(r) = meminfo_res {
            parse_meminfo(&String::from_utf8_lossy(&r.data), &mut data);
        }

        // Concurrent D-Bus introspection for systemd1, hostname1, timedate1
        let (sys_res, host_res, time_res) = tokio::join!(
            async {
                let dbus = rt.ensure_systemd_dbus(state, session_id).await.ok()?;
                dbus.get_all_properties(
                    "/org/freedesktop/systemd1",
                    "org.freedesktop.systemd1.Manager",
                )
                .await
                .ok()
            },
            async {
                let dbus = DbusChannel::open(
                    &rt.client,
                    DbusOpenOptions::system("org.freedesktop.hostname1"),
                )
                .await
                .ok()?;
                dbus.get_all_properties("/org/freedesktop/hostname1", "org.freedesktop.hostname1")
                    .await
                    .ok()
            },
            async {
                let dbus = DbusChannel::open(
                    &rt.client,
                    DbusOpenOptions::system("org.freedesktop.timedate1"),
                )
                .await
                .ok()?;
                dbus.get_all_properties("/org/freedesktop/timedate1", "org.freedesktop.timedate1")
                    .await
                    .ok()
            },
        );

        if let Some(props) = sys_res {
            data.systemd_version = prop_str(&props, "Version");
            data.architecture = prop_str(&props, "Architecture");
            data.virtualization = prop_str(&props, "Virtualization");
            data.system_state = prop_str(&props, "SystemState");
        }
        if let Some(props) = host_res {
            data.pretty_hostname = prop_str(&props, "PrettyHostname");
            data.static_hostname = prop_str(&props, "StaticHostname");
            data.chassis = prop_str(&props, "Chassis");
            if data.hardware_vendor.is_empty() {
                data.hardware_vendor = prop_str(&props, "HardwareVendor");
            }
            if data.hardware_model.is_empty() {
                data.hardware_model = prop_str(&props, "HardwareModel");
            }
            data.hardware_serial = prop_str(&props, "HardwareSerial");
        }
        if let Some(props) = time_res {
            data.timezone = prop_str(&props, "Timezone");
            data.ntp_enabled = props.get("NTP").and_then(Value::as_bool);
            data.ntp_synchronized = props.get("NTPSynchronized").and_then(Value::as_bool);
        }
    }

    Ok(data)
}

fn prop_str(props: &serde_json::Map<String, Value>, key: &str) -> String {
    props
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn parse_meminfo(text: &str, data: &mut SystemOverviewData) {
    let mut mem_total_kb = 0u64;
    let mut mem_avail_kb = None;
    let mut mem_free_kb = 0u64;
    let mut buffers_kb = 0u64;
    let mut cached_kb = 0u64;
    let mut swap_total_kb = 0u64;
    let mut swap_free_kb = 0u64;

    for line in text.lines() {
        let mut cols = line.split_whitespace();
        let Some(key) = cols.next() else { continue };
        let Some(val) = cols.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => mem_total_kb = val,
            "MemAvailable:" => mem_avail_kb = Some(val),
            "MemFree:" => mem_free_kb = val,
            "Buffers:" => buffers_kb = val,
            "Cached:" => cached_kb = val,
            "SwapTotal:" => swap_total_kb = val,
            "SwapFree:" => swap_free_kb = val,
            _ => {}
        }
    }
    let avail_kb = mem_avail_kb.unwrap_or(mem_free_kb + buffers_kb + cached_kb);
    data.mem_total_bytes = mem_total_kb * 1024;
    data.mem_used_bytes = mem_total_kb.saturating_sub(avail_kb) * 1024;
    data.mem_cached_bytes = (buffers_kb + cached_kb) * 1024;
    data.swap_total_bytes = swap_total_kb * 1024;
    data.swap_used_bytes = swap_total_kb.saturating_sub(swap_free_kb) * 1024;
}

pub(super) async fn collect_hardware_info(rt: &SessionRuntime) -> HardwareInfoData {
    let mut lscpu_opts = StreamOpenOptions::spawn(["lscpu", "-J"]);
    lscpu_opts.err = Some("ignore".into());
    let mut lspci_opts = StreamOpenOptions::spawn(["lspci"]);
    lspci_opts.err = Some("ignore".into());
    let mut vuln_opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "grep -H . /sys/devices/system/cpu/vulnerabilities/* 2>/dev/null || true",
    ]);
    vuln_opts.err = Some("ignore".into());

    let (lscpu_res, lspci_res, vuln_res) = tokio::join!(
        exec_capture(&rt.client, lscpu_opts),
        exec_capture(&rt.client, lspci_opts),
        exec_capture(&rt.client, vuln_opts),
    );

    let mut cpu_summary = Vec::new();
    if let Ok(out) = lscpu_res
        && let Ok(val) = serde_json::from_slice::<Value>(&out.stdout)
        && let Some(arr) = val.get("lscpu").and_then(Value::as_array)
    {
        for row in arr {
            if let (Some(k), Some(v)) = (
                row.get("field").and_then(Value::as_str),
                row.get("data").and_then(Value::as_str),
            ) {
                cpu_summary.push((k.trim_end_matches(':').to_owned(), v.trim().to_owned()));
            }
        }
    }

    let mut vulnerabilities = Vec::new();
    if let Ok(out) = vuln_res {
        let txt = String::from_utf8_lossy(&out.stdout);
        for line in txt.lines() {
            if let Some((path, status)) = line.split_once(':')
                && let Some(name) = path.rsplit('/').next()
            {
                vulnerabilities.push((name.to_owned(), status.trim().to_owned()));
            }
        }
    }

    let mut pci_devices = Vec::new();
    if let Ok(out) = lspci_res {
        let txt = String::from_utf8_lossy(&out.stdout);
        for line in txt.lines() {
            if let Some((slot, rest)) = line.split_once(' ') {
                let (class, desc) = rest
                    .split_once(':')
                    .map(|(c, d)| (c.trim().to_owned(), d.trim().to_owned()))
                    .unwrap_or_else(|| ("Device".to_owned(), rest.trim().to_owned()));
                pci_devices.push(PciDeviceRow {
                    slot: slot.to_owned(),
                    class,
                    description: desc,
                });
            }
        }
    }

    HardwareInfoData {
        loaded: true,
        loading: false,
        cpu_summary,
        vulnerabilities,
        pci_devices,
        pci_filter: String::new(),
    }
}

pub(super) async fn collect_storage_and_net(rt: &SessionRuntime) -> StorageNetBundle {
    let su = rt.superuser_opt().await;

    let mut df_opts = StreamOpenOptions::spawn(["df", "-B1", "-P", "-T"]);
    df_opts.superuser = su.clone();
    let mut lsblk_opts = StreamOpenOptions::spawn([
        "lsblk",
        "-J",
        "-b",
        "-o",
        "NAME,SIZE,TYPE,FSTYPE,MOUNTPOINT,MODEL,SERIAL,TRAN,ROTA,UUID,LABEL,STATE",
    ]);
    lsblk_opts.superuser = su.clone();
    lsblk_opts.err = Some("ignore".into());

    let mut ip_opts = StreamOpenOptions::spawn(["ip", "-j", "-d", "addr"]);
    ip_opts.superuser = su.clone();
    let mut route_opts = StreamOpenOptions::spawn(["ip", "-j", "route"]);
    route_opts.superuser = su.clone();
    let mut ss_opts = StreamOpenOptions::spawn(["ss", "-tulnp"]);
    ss_opts.superuser = su.clone();
    ss_opts.err = Some("ignore".into());
    let mut nm_opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "if command -v nmcli >/dev/null 2>&1; then nmcli -t -f DEVICE,TYPE,STATE,CONNECTION dev 2>/dev/null || true; echo '---NMCON---'; nmcli -t -f NAME,DEVICE connection show --active 2>/dev/null | while IFS=: read -r c d; do [ -n \"$d\" ] && printf '%s\\t%s\\t%s\\t%s\\t%s\\t%s\\n' \"$d\" \"$c\" \"$(nmcli -g ipv4.method connection show \"$c\" 2>/dev/null | tr '\\n' ',')\" \"$(nmcli -g ipv4.addresses connection show \"$c\" 2>/dev/null | tr '\\n' ',')\" \"$(nmcli -g ipv4.gateway connection show \"$c\" 2>/dev/null | tr '\\n' ',')\" \"$(nmcli -g ipv4.dns connection show \"$c\" 2>/dev/null | tr '\\n' ',')\"; done; fi",
    ]);
    nm_opts.err = Some("ignore".into());
    let mut fw_opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "if command -v ufw >/dev/null 2>&1; then echo BACKEND:ufw; ufw status numbered 2>&1 || true; elif command -v firewall-cmd >/dev/null 2>&1; then echo BACKEND:firewalld; firewall-cmd --state 2>&1 || true; firewall-cmd --list-all 2>&1 || true; else echo BACKEND:none; fi",
    ]);
    fw_opts.superuser = su.clone();
    fw_opts.err = Some("out".into());
    let mut slog_opts = StreamOpenOptions::spawn([
        "journalctl",
        "--no-pager",
        "-n",
        "40",
        "-o",
        "json",
        "-u",
        "udisks2",
        "-u",
        "systemd-udevd",
    ]);
    slog_opts.superuser = su.clone();
    slog_opts.err = Some("ignore".into());
    let mut nlog_opts = StreamOpenOptions::spawn([
        "journalctl",
        "--no-pager",
        "-n",
        "40",
        "-o",
        "json",
        "-u",
        "NetworkManager",
        "-u",
        "systemd-networkd",
    ]);
    nlog_opts.superuser = su.clone();
    nlog_opts.err = Some("ignore".into());
    let mut smart_opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "if command -v smartctl >/dev/null 2>&1; then for d in $(lsblk -dn -o NAME,TYPE 2>/dev/null | awk '$2==\"disk\"{print $1}'); do printf '===SMART:%s===\\n' \"$d\"; smartctl -H -A -j \"/dev/$d\" 2>/dev/null || true; done; fi",
    ]);
    smart_opts.superuser = su.clone();
    smart_opts.err = Some("ignore".into());
    let mut lvs_opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "if command -v lvs >/dev/null 2>&1; then lvs --units b --nosuffix --reportformat json 2>/dev/null || true; fi",
    ]);
    lvs_opts.superuser = su;
    lvs_opts.err = Some("ignore".into());

    let (
        df_res,
        lsblk_res,
        fstab_res,
        slog_res,
        ip_res,
        route_res,
        ss_res,
        nm_res,
        fw_res,
        nlog_res,
        net_dev_res,
        resolv_res,
        smart_res,
        lvs_res,
        mdstat_res,
    ) = tokio::join!(
        exec_capture(&rt.client, df_opts),
        exec_capture(&rt.client, lsblk_opts),
        fs_read(&rt.client, "/etc/fstab", FsOpenOptions::default()),
        exec_capture(&rt.client, slog_opts),
        exec_capture(&rt.client, ip_opts),
        exec_capture(&rt.client, route_opts),
        exec_capture(&rt.client, ss_opts),
        exec_capture(&rt.client, nm_opts),
        exec_capture(&rt.client, fw_opts),
        exec_capture(&rt.client, nlog_opts),
        fs_read(&rt.client, "/proc/net/dev", FsOpenOptions::default()),
        fs_read(&rt.client, "/etc/resolv.conf", FsOpenOptions::default()),
        exec_capture(&rt.client, smart_opts),
        exec_capture(&rt.client, lvs_opts),
        fs_read(&rt.client, "/proc/mdstat", FsOpenOptions::default()),
    );

    let mounts = df_res
        .map(|o| parse_df_output(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    let smart_map = smart_res
        .map(|o| parse_smartctl_blocks(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    let mut block_devices = lsblk_res
        .map(|o| parse_lsblk_json(&o.stdout))
        .unwrap_or_default();
    for dev in &mut block_devices {
        if let Some(sm) = smart_map.get(&dev.raw_name) {
            dev.smart_health = sm.health.clone();
            dev.smart_temp_c = sm.temp_c;
            dev.smart_power_on_hours = sm.power_on_hours;
        }
    }
    let fstab = fstab_res
        .map(|r| parse_fstab(&String::from_utf8_lossy(&r.data)))
        .unwrap_or_default();
    let lvm_volumes = lvs_res
        .map(|o| parse_lvs_json(&o.stdout))
        .unwrap_or_default();
    let md_arrays = mdstat_res
        .map(|r| parse_proc_mdstat(&String::from_utf8_lossy(&r.data)))
        .unwrap_or_default();
    let storage_logs = slog_res
        .map(|o| {
            o.stdout
                .split(|&b| b == b'\n')
                .filter_map(parse_journal_json_line)
                .collect()
        })
        .unwrap_or_default();
    let network_logs = nlog_res
        .map(|o| {
            o.stdout
                .split(|&b| b == b'\n')
                .filter_map(parse_journal_json_line)
                .collect()
        })
        .unwrap_or_default();

    let net_stats = net_dev_res
        .map(|r| parse_proc_net_dev(&String::from_utf8_lossy(&r.data)))
        .unwrap_or_default();

    let now = Instant::now();
    let mut prev_guard = rt.prev_net.lock().await;
    let prev_snapshot = prev_guard.take();
    *prev_guard = Some((now, net_stats.clone()));
    drop(prev_guard);

    let routes = route_res
        .map(|o| parse_ip_route_json(&o.stdout))
        .unwrap_or_default();

    let (nm_map, nm_ipv4_map) = nm_res
        .map(|o| parse_nmcli_output(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    let fallback_dns = resolv_res
        .map(|r| parse_resolv_conf(&String::from_utf8_lossy(&r.data)))
        .unwrap_or_default();

    let mut interfaces = ip_res
        .map(|o| parse_ip_addr_json(&o.stdout))
        .unwrap_or_default();

    if interfaces.is_empty() {
        for (name, (rx, tx)) in &net_stats {
            let nm_cfg = nm_ipv4_map.get(name);
            interfaces.push(NetInterfaceInfo {
                name: name.clone(),
                kind: "net".into(),
                operstate: "unknown".into(),
                mac: String::new(),
                mtu: 0,
                addresses: Vec::new(),
                rx_bytes: *rx,
                tx_bytes: *tx,
                rx_bytes_per_sec: 0.0,
                tx_bytes_per_sec: 0.0,
                ipv4_method: nm_cfg.map(|c| c.method.clone()).unwrap_or_default(),
                ipv4_addresses: nm_cfg.map(|c| c.addresses.clone()).unwrap_or_default(),
                gateway: nm_cfg
                    .map(|c| c.gateway.clone())
                    .filter(|g| !g.is_empty())
                    .unwrap_or_default(),
                dns: nm_cfg
                    .map(|c| c.dns.clone())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| fallback_dns.clone()),
                nm_connection: nm_map.get(name).cloned(),
            });
        }
    } else {
        for iface in &mut interfaces {
            if let Some(conn) = nm_map.get(&iface.name) {
                iface.nm_connection = Some(conn.clone());
            }
            if let Some(nm_cfg) = nm_ipv4_map.get(&iface.name) {
                iface.ipv4_method = nm_cfg.method.clone();
                iface.ipv4_addresses = nm_cfg.addresses.clone();
                if !nm_cfg.gateway.is_empty() {
                    iface.gateway = nm_cfg.gateway.clone();
                }
                if !nm_cfg.dns.is_empty() {
                    iface.dns = nm_cfg.dns.clone();
                }
            }
            if iface.gateway.is_empty()
                && let Some(r) = routes
                    .iter()
                    .find(|r| r.dst == "default" && r.dev == iface.name)
            {
                iface.gateway = r.gateway.clone();
            }
            if iface.dns.is_empty() && iface.name != "lo" && !iface.gateway.is_empty() {
                iface.dns = fallback_dns.clone();
            }
            if let Some((rx, tx)) = net_stats.get(&iface.name) {
                iface.rx_bytes = *rx;
                iface.tx_bytes = *tx;
                if let Some((prev_t, prev_map)) = &prev_snapshot {
                    let dt = now.duration_since(*prev_t).as_secs_f64();
                    if dt > 0.05
                        && let Some((prx, ptx)) = prev_map.get(&iface.name)
                    {
                        iface.rx_bytes_per_sec = rx.saturating_sub(*prx) as f64 / dt;
                        iface.tx_bytes_per_sec = tx.saturating_sub(*ptx) as f64 / dt;
                    }
                }
            }
        }
    }

    let sockets = ss_res
        .map(|o| parse_ss_output(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    let firewall = fw_res
        .map(|o| parse_firewall_output(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

    StorageNetBundle {
        mounts,
        block_devices,
        fstab,
        lvm_volumes,
        md_arrays,
        storage_logs,
        interfaces,
        routes,
        sockets,
        firewall,
        network_logs,
    }
}

fn parse_df_output(text: &str) -> Vec<MountInfo> {
    let mut mounts = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 7 {
            continue;
        }
        let Ok(total) = cols[2].parse::<u64>() else {
            continue;
        };
        let used = cols[3].parse::<u64>().unwrap_or(0);
        let avail = cols[4].parse::<u64>().unwrap_or(0);
        let mountpoint = cols[6..].join(" ");
        mounts.push(MountInfo {
            source: cols[0].to_owned(),
            fstype: cols[1].to_owned(),
            total_bytes: total,
            used_bytes: used,
            avail_bytes: avail,
            mountpoint,
        });
    }
    mounts
}

fn parse_lsblk_json(raw: &[u8]) -> Vec<BlockDeviceInfo> {
    let Ok(val) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    fn visit(arr: &[Value], prefix: &str, out: &mut Vec<BlockDeviceInfo>) {
        for item in arr {
            let raw_name = item.get("name").and_then(Value::as_str).unwrap_or("");
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            let size_bytes = item
                .get("size")
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(0);
            let s = |k: &str| {
                item.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned()
            };
            let rota = item
                .get("rota")
                .and_then(|v| v.as_bool().or_else(|| v.as_u64().map(|n| n != 0)))
                .unwrap_or(false);

            out.push(BlockDeviceInfo {
                name: format!("{prefix}{raw_name}"),
                raw_name: raw_name.to_owned(),
                kind: kind.to_owned(),
                size_bytes,
                fstype: s("fstype"),
                mountpoint: s("mountpoint"),
                model: s("model"),
                serial: s("serial"),
                tran: s("tran"),
                rota,
                uuid: s("uuid"),
                label: s("label"),
                state: s("state"),
                smart_health: None,
                smart_temp_c: None,
                smart_power_on_hours: None,
            });
            if let Some(children) = item.get("children").and_then(Value::as_array) {
                visit(children, &format!("{prefix}  "), out);
            }
        }
    }
    if let Some(arr) = val.get("blockdevices").and_then(Value::as_array) {
        visit(arr, "", &mut out);
    }
    out
}

#[derive(Debug, Default, PartialEq, Eq)]
struct SmartSummary {
    health: Option<String>,
    temp_c: Option<i64>,
    power_on_hours: Option<u64>,
}

fn parse_smartctl_blocks(text: &str) -> HashMap<String, SmartSummary> {
    let mut out = HashMap::new();
    let mut current_dev: Option<String> = None;
    let mut buf = String::new();

    let flush = |dev: Option<String>, raw: &mut String, out: &mut HashMap<String, SmartSummary>| {
        if let Some(d) = dev
            && !raw.trim().is_empty()
            && let Some(parsed) = parse_smartctl_json(raw.as_bytes())
        {
            out.insert(d, parsed);
        }
        raw.clear();
    };

    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("===SMART:")
            && let Some(dev) = rest.strip_suffix("===")
        {
            flush(current_dev.take(), &mut buf, &mut out);
            current_dev = Some(dev.trim().to_owned());
        } else if current_dev.is_some() {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    flush(current_dev, &mut buf, &mut out);
    out
}

fn parse_smartctl_json(raw: &[u8]) -> Option<SmartSummary> {
    let val: Value = serde_json::from_slice(raw).ok()?;
    let health = val
        .get("smart_status")
        .and_then(|s| s.get("passed"))
        .and_then(Value::as_bool)
        .map(|passed| {
            if passed {
                "PASSED".to_owned()
            } else {
                "FAILED".to_owned()
            }
        });
    let temp_c = val
        .get("temperature")
        .and_then(|t| t.get("current"))
        .and_then(Value::as_i64)
        .or_else(|| {
            val.get("nvme_smart_health_information_log")
                .and_then(|l| l.get("temperature"))
                .and_then(Value::as_i64)
        });
    let power_on_hours = val
        .get("power_on_time")
        .and_then(|p| p.get("hours"))
        .and_then(Value::as_u64)
        .or_else(|| {
            val.get("nvme_smart_health_information_log")
                .and_then(|l| l.get("power_on_hours"))
                .and_then(Value::as_u64)
        });
    if health.is_none() && temp_c.is_none() && power_on_hours.is_none() {
        return None;
    }
    Some(SmartSummary {
        health,
        temp_c,
        power_on_hours,
    })
}

fn parse_lvs_json(raw: &[u8]) -> Vec<LvmVolumeInfo> {
    let Ok(val) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Some(reports) = val.get("report").and_then(Value::as_array) else {
        return out;
    };
    for rep in reports {
        let Some(lvs) = rep.get("lv").and_then(Value::as_array) else {
            continue;
        };
        for item in lvs {
            let s = |k: &str| {
                item.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned()
            };
            let vg_name = s("vg_name");
            let lv_name = s("lv_name");
            if vg_name.is_empty() && lv_name.is_empty() {
                continue;
            }
            let size_str = s("lv_size");
            let size_bytes = size_str
                .trim_end_matches('B')
                .parse::<f64>()
                .map(|v| v.max(0.0) as u64)
                .unwrap_or(0);
            let lv_path = {
                let p = s("lv_path");
                if p.is_empty() && !vg_name.is_empty() && !lv_name.is_empty() {
                    format!("/dev/{vg_name}/{lv_name}")
                } else {
                    p
                }
            };
            out.push(LvmVolumeInfo {
                vg_name,
                lv_name,
                lv_path,
                size_bytes,
                attr: s("lv_attr"),
                pool_lv: s("pool_lv"),
            });
        }
    }
    out
}

fn parse_proc_mdstat(text: &str) -> Vec<MdRaidArrayInfo> {
    let mut out = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i].trim();
        if line.starts_with("md")
            && let Some((dev, rest)) = line.split_once(':')
        {
            let mut tokens = rest.split_whitespace();
            let state = tokens.next().unwrap_or("unknown").to_owned();
            let level = tokens
                .next()
                .filter(|t| t.starts_with("raid") || *t == "linear" || *t == "multipath")
                .unwrap_or("-")
                .to_owned();
            let members: Vec<String> = rest
                .split_whitespace()
                .filter(|t| t.contains('['))
                .map(|t| t.to_owned())
                .collect();
            let mut details = Vec::new();
            if i + 1 < lines.len() {
                let next = lines[i + 1].trim();
                if !next.is_empty() && !next.starts_with("md") && !next.starts_with("unused") {
                    details.push(next.to_owned());
                    i += 1;
                }
            }
            if i + 1 < lines.len() {
                let third = lines[i + 1].trim();
                if (third.contains("recovery")
                    || third.contains("resync")
                    || third.contains("check"))
                    && !third.starts_with("md")
                {
                    details.push(third.to_owned());
                    i += 1;
                }
            }
            out.push(MdRaidArrayInfo {
                device: format!("/dev/{}", dev.trim()),
                state,
                level,
                members,
                status_summary: details.join(" · "),
            });
        }
        i += 1;
    }
    out
}

fn parse_fstab(text: &str) -> Vec<FstabEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 4 {
            out.push(FstabEntry {
                source: cols[0].to_owned(),
                mountpoint: cols[1].to_owned(),
                fstype: cols[2].to_owned(),
                options: cols[3].to_owned(),
            });
        }
    }
    out
}

fn parse_proc_net_dev(text: &str) -> HashMap<String, (u64, u64)> {
    let mut map = HashMap::new();
    for line in text.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if cols.len() >= 9 {
            map.insert(iface.trim().to_owned(), (cols[0], cols[8]));
        }
    }
    map
}

fn parse_ip_addr_json(raw: &[u8]) -> Vec<NetInterfaceInfo> {
    let Ok(Value::Array(arr)) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let name = item
            .get("ifname")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let kind = item
            .get("linkinfo")
            .and_then(|l| l.get("info_kind"))
            .and_then(Value::as_str)
            .or_else(|| item.get("link_type").and_then(Value::as_str))
            .unwrap_or("ether")
            .to_owned();
        let operstate = item
            .get("operstate")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_owned();
        let mac = item
            .get("address")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mtu = item.get("mtu").and_then(Value::as_u64).unwrap_or(0);
        let mut addresses = Vec::new();
        if let Some(infos) = item.get("addr_info").and_then(Value::as_array) {
            for ai in infos {
                if let Some(local) = ai.get("local").and_then(Value::as_str) {
                    let prefix = ai.get("prefixlen").and_then(Value::as_u64);
                    match prefix {
                        Some(p) => addresses.push(format!("{local}/{p}")),
                        None => addresses.push(local.to_owned()),
                    }
                }
            }
        }
        out.push(NetInterfaceInfo {
            name,
            kind,
            operstate,
            mac,
            mtu,
            addresses,
            rx_bytes: 0,
            tx_bytes: 0,
            rx_bytes_per_sec: 0.0,
            tx_bytes_per_sec: 0.0,
            ipv4_method: String::new(),
            ipv4_addresses: Vec::new(),
            gateway: String::new(),
            dns: Vec::new(),
            nm_connection: None,
        });
    }
    out
}

fn parse_ip_route_json(raw: &[u8]) -> Vec<NetRouteInfo> {
    let Ok(Value::Array(arr)) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    arr.into_iter()
        .map(|item| NetRouteInfo {
            dst: item
                .get("dst")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned(),
            gateway: item
                .get("gateway")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned(),
            dev: item
                .get("dev")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned(),
            protocol: item
                .get("protocol")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned(),
            metric: item.get("metric").and_then(Value::as_u64),
        })
        .collect()
}

fn parse_ss_output(text: &str) -> Vec<ListeningSocketInfo> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        let proto = cols[0].to_owned();
        let local_addr = cols[4].to_owned();
        let process = if cols.len() >= 7 {
            cols[6..].join(" ")
        } else {
            String::new()
        };
        out.push(ListeningSocketInfo {
            proto,
            local_addr,
            process,
        });
    }
    out
}

#[derive(Default)]
struct NmIpv4Config {
    method: String,
    addresses: Vec<String>,
    gateway: String,
    dns: Vec<String>,
}

fn split_csv_tokens(raw: &str) -> Vec<String> {
    raw.split([',', ';', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "--")
        .map(str::to_owned)
        .collect()
}

fn parse_nmcli_output(text: &str) -> (HashMap<String, String>, HashMap<String, NmIpv4Config>) {
    let mut nm_map = HashMap::new();
    let mut cfg_map = HashMap::new();
    let mut in_cons = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "---NMCON---" {
            in_cons = true;
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if !in_cons {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() >= 4 && !parts[0].is_empty() && parts[3] != "--" {
                nm_map.insert(parts[0].to_owned(), parts[3].to_owned());
            }
        } else {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 6 && !cols[0].is_empty() {
                let dev = cols[0].trim().to_owned();
                let conn = cols[1].trim();
                if !conn.is_empty() {
                    nm_map.entry(dev.clone()).or_insert_with(|| conn.to_owned());
                }
                let gateway = cols[4].trim().trim_end_matches(',').trim();
                cfg_map.insert(
                    dev,
                    NmIpv4Config {
                        method: cols[2].trim().trim_end_matches(',').trim().to_owned(),
                        addresses: split_csv_tokens(cols[3]),
                        gateway: if gateway == "--" {
                            String::new()
                        } else {
                            gateway.to_owned()
                        },
                        dns: split_csv_tokens(cols[5]),
                    },
                );
            }
        }
    }
    (nm_map, cfg_map)
}

fn parse_resolv_conf(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let cleaned = line.split('#').next().unwrap_or("").trim();
            cleaned
                .strip_prefix("nameserver")
                .map(str::trim)
                .filter(|ip| !ip.is_empty())
                .map(str::to_owned)
        })
        .collect()
}

fn parse_ufw_numbered_line(line: &str) -> Option<FirewallRule> {
    let trimmed = line.trim();
    let after_open = trimmed.strip_prefix('[')?;
    let (id_part, rest) = after_open.split_once(']')?;
    let id = id_part.trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let cols: Vec<&str> = rest.split_whitespace().collect();
    if cols.is_empty() {
        return None;
    }
    let target = cols[0].to_owned();
    let action_idx = cols
        .iter()
        .position(|c| matches!(*c, "ALLOW" | "DENY" | "REJECT" | "LIMIT"));
    let (action, source) = if let Some(idx) = action_idx {
        let mut act = cols[idx].to_owned();
        if let Some(dir) = cols
            .get(idx + 1)
            .filter(|d| matches!(**d, "IN" | "OUT" | "FWD"))
        {
            act.push(' ');
            act.push_str(dir);
            let src = cols[idx + 2..].join(" ");
            (act, src)
        } else {
            let src = cols[idx + 1..].join(" ");
            (act, src)
        }
    } else {
        ("RULE".to_owned(), cols[1..].join(" "))
    };
    Some(FirewallRule {
        id: id.to_owned(),
        target,
        action,
        source,
        raw: trimmed.to_owned(),
    })
}

fn parse_firewall_output(text: &str) -> FirewallStatus {
    let mut lines = text.lines();
    let backend = lines
        .next()
        .and_then(|l| l.strip_prefix("BACKEND:"))
        .unwrap_or("none")
        .to_owned();
    let rest: String = lines.collect::<Vec<_>>().join("\n");
    let lower = rest.to_ascii_lowercase();
    let active = if lower.contains("status: active")
        || lower.contains("(active)")
        || rest
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case("running"))
    {
        Some(true)
    } else if lower.contains("status: inactive")
        || lower.contains("not running")
        || lower.contains("inactive")
    {
        Some(false)
    } else {
        None
    };

    let mut rules = Vec::new();
    match backend.as_str() {
        "ufw" => {
            for line in rest.lines() {
                if let Some(rule) = parse_ufw_numbered_line(line) {
                    rules.push(rule);
                }
            }
        }
        "firewalld" => {
            let zone = rest
                .lines()
                .find_map(|l| {
                    l.split_whitespace()
                        .next()
                        .filter(|_| l.contains("(active)") || l.contains("(default)"))
                })
                .unwrap_or("default");
            for line in rest.lines() {
                let trimmed = line.trim();
                if let Some(svcs) = trimmed.strip_prefix("services:") {
                    for s in svcs.split_whitespace() {
                        rules.push(FirewallRule {
                            id: format!("service:{s}"),
                            target: s.to_owned(),
                            action: "ALLOW SERVICE".to_owned(),
                            source: format!("zone:{zone}"),
                            raw: format!("service {s}"),
                        });
                    }
                } else if let Some(ports) = trimmed.strip_prefix("ports:") {
                    for p in ports.split_whitespace() {
                        rules.push(FirewallRule {
                            id: format!("port:{p}"),
                            target: p.to_owned(),
                            action: "ALLOW PORT".to_owned(),
                            source: format!("zone:{zone}"),
                            raw: format!("port {p}"),
                        });
                    }
                }
            }
        }
        _ => {}
    }

    FirewallStatus {
        backend,
        active,
        summary: rest.trim().to_owned(),
        rules,
    }
}

pub(super) async fn collect_accounts(rt: &SessionRuntime) -> Result<Vec<UserAccountInfo>, String> {
    let su = rt.superuser_opt().await;
    let (passwd_res, group_res, who_res, lastlog_res) = tokio::join!(
        fs_read(&rt.client, "/etc/passwd", FsOpenOptions::default()),
        fs_read(&rt.client, "/etc/group", FsOpenOptions::default()),
        exec_capture(&rt.client, StreamOpenOptions::spawn(["who"])),
        exec_capture(&rt.client, {
            let mut o = StreamOpenOptions::spawn(["sh", "-c", "passwd -S -a 2>/dev/null || true"]);
            o.superuser = su;
            o.err = Some("ignore".into());
            o
        }),
    );

    let passwd_raw = passwd_res.map_err(|e| format!("failed to read /etc/passwd: {e}"))?;
    let group_raw = group_res.map_err(|e| format!("failed to read /etc/group: {e}"))?;

    let mut logged_in_users = HashSet::new();
    if let Ok(who) = who_res {
        for line in String::from_utf8_lossy(&who.stdout).lines() {
            if let Some(u) = line.split_whitespace().next() {
                logged_in_users.insert(u.to_owned());
            }
        }
    }

    let mut lock_map: HashMap<String, bool> = HashMap::new();
    if let Ok(pstat) = lastlog_res {
        for line in String::from_utf8_lossy(&pstat.stdout).lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 2 {
                lock_map.insert(cols[0].to_owned(), cols[1] == "L" || cols[1] == "LK");
            }
        }
    }

    let mut user_groups: HashMap<String, Vec<String>> = HashMap::new();
    for line in String::from_utf8_lossy(&group_raw.data).lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 4 && !parts[3].is_empty() {
            let gname = parts[0];
            for member in parts[3].split(',') {
                let m = member.trim();
                if !m.is_empty() {
                    user_groups
                        .entry(m.to_owned())
                        .or_default()
                        .push(gname.to_owned());
                }
            }
        }
    }

    let mut accounts = Vec::new();
    for line in String::from_utf8_lossy(&passwd_raw.data).lines() {
        let cols: Vec<&str> = line.split(':').collect();
        if cols.len() < 7 {
            continue;
        }
        let username = cols[0].to_owned();
        let uid: u32 = cols[2].parse().unwrap_or(u32::MAX);
        let gid: u32 = cols[3].parse().unwrap_or(u32::MAX);
        if uid != 0 && !(1000..65534).contains(&uid) {
            continue;
        }
        let gecos = cols[4].split(',').next().unwrap_or("").trim().to_owned();
        let home = cols[5].to_owned();
        let shell = cols[6].to_owned();
        let groups = user_groups.remove(&username).unwrap_or_default();
        let is_admin = uid == 0
            || groups
                .iter()
                .any(|g| g == "sudo" || g == "wheel" || g == "admin");
        let locked = *lock_map.get(&username).unwrap_or(&false);

        let ssh_path = format!("{}/.ssh/authorized_keys", home.trim_end_matches('/'));
        let ssh_keys = match fs_read(
            &rt.client,
            &ssh_path,
            FsOpenOptions {
                superuser: rt.superuser_opt().await,
                ..Default::default()
            },
        )
        .await
        {
            Ok(f) => String::from_utf8_lossy(&f.data)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_owned)
                .collect(),
            Err(_) => Vec::new(),
        };

        accounts.push(UserAccountInfo {
            logged_in: logged_in_users.contains(&username),
            username,
            uid,
            gid,
            full_name: gecos,
            home,
            shell,
            groups,
            is_admin,
            locked,
            last_login: String::new(),
            ssh_keys,
        });
    }
    accounts.sort_by_key(|a| a.uid);
    Ok(accounts)
}

pub(super) enum AccountOp {
    Create {
        username: String,
        full_name: String,
        password: String,
        make_admin: bool,
    },
    SetAdmin {
        username: String,
        admin: bool,
    },
    SetLocked {
        username: String,
        locked: bool,
    },
    SetPassword {
        username: String,
        password: String,
    },
    Delete {
        username: String,
    },
    AddSshKey {
        username: String,
        home: String,
        key: String,
    },
    RemoveSshKey {
        username: String,
        home: String,
        key_index: usize,
    },
}

pub(super) async fn run_account_command(
    rt: &Arc<SessionRuntime>,
    state: &Arc<BackendState>,
    session_id: u64,
    op: AccountOp,
) {
    let su = Some("try".to_owned());
    let res: Result<String, String> = match op {
        AccountOp::Create {
            username,
            full_name,
            password,
            make_admin,
        } => {
            let mut args = vec!["useradd".to_owned(), "-m".to_owned()];
            if !full_name.trim().is_empty() {
                args.push("-c".into());
                args.push(full_name.trim().to_owned());
            }
            if make_admin {
                args.push("-G".into());
                args.push("sudo".into());
            }
            args.push(username.trim().to_owned());
            let mut opts = StreamOpenOptions::spawn(args);
            opts.superuser = su.clone();
            opts.err = Some("out".into());
            match exec_capture(&rt.client, opts).await {
                Ok(out) if out.exit_status == Some(0) => {
                    if !password.is_empty() {
                        let _ = set_user_password(rt, username.trim(), &password).await;
                    }
                    Ok(format!("Created user `{}`", username.trim()))
                }
                Ok(out) => Err(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
                Err(e) => Err(e.to_string()),
            }
        }
        AccountOp::SetAdmin { username, admin } => {
            let cmd = if admin {
                format!("usermod -aG sudo {username} 2>/dev/null || usermod -aG wheel {username}")
            } else {
                format!("gpasswd -d {username} sudo 2>/dev/null || gpasswd -d {username} wheel")
            };
            let mut opts = StreamOpenOptions::spawn(["sh", "-c", &cmd]);
            opts.superuser = su;
            opts.err = Some("out".into());
            match exec_capture(&rt.client, opts).await {
                Ok(out) if out.exit_status == Some(0) => {
                    Ok(format!("Updated administrator role for `{username}`"))
                }
                Ok(out) => Err(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
                Err(e) => Err(e.to_string()),
            }
        }
        AccountOp::SetLocked { username, locked } => {
            let flag = if locked { "-L" } else { "-U" };
            let mut opts = StreamOpenOptions::spawn(["usermod", flag, &username]);
            opts.superuser = su;
            opts.err = Some("out".into());
            match exec_capture(&rt.client, opts).await {
                Ok(out) if out.exit_status == Some(0) => Ok(format!(
                    "{} account `{username}`",
                    if locked { "Locked" } else { "Unlocked" }
                )),
                Ok(out) => Err(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
                Err(e) => Err(e.to_string()),
            }
        }
        AccountOp::SetPassword { username, password } => {
            set_user_password(rt, &username, &password)
                .await
                .map(|_| format!("Updated password for `{username}`"))
        }
        AccountOp::Delete { username } => {
            let mut opts = StreamOpenOptions::spawn(["userdel", &username]);
            opts.superuser = su;
            opts.err = Some("out".into());
            match exec_capture(&rt.client, opts).await {
                Ok(out) if out.exit_status == Some(0) => {
                    Ok(format!("Deleted account `{username}`"))
                }
                Ok(out) => Err(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
                Err(e) => Err(e.to_string()),
            }
        }
        AccountOp::AddSshKey {
            username,
            home,
            key,
        } => {
            let trimmed = key.trim();
            if trimmed.is_empty() || trimmed.contains('\n') {
                Err("SSH key must be a single non-empty line".into())
            } else {
                let ssh_dir = format!("{}/.ssh", home.trim_end_matches('/'));
                let auth_keys = format!("{ssh_dir}/authorized_keys");
                let script = format!(
                    "mkdir -p '{ssh_dir}' && chmod 700 '{ssh_dir}' && touch '{auth_keys}' && chmod 600 '{auth_keys}' && chown -R '{username}:' '{ssh_dir}' 2>/dev/null || true"
                );
                let mut prep = StreamOpenOptions::spawn(["sh", "-c", &script]);
                prep.superuser = su.clone();
                let _ = exec_capture(&rt.client, prep).await;

                let existing = fs_read(
                    &rt.client,
                    &auth_keys,
                    FsOpenOptions {
                        superuser: su.clone(),
                        ..Default::default()
                    },
                )
                .await
                .map(|r| String::from_utf8_lossy(&r.data).into_owned())
                .unwrap_or_default();
                let mut new_body = existing.trim_end().to_owned();
                if !new_body.is_empty() {
                    new_body.push('\n');
                }
                new_body.push_str(trimmed);
                new_body.push('\n');
                cockpit_proto::fs_replace(
                    &rt.client,
                    &auth_keys,
                    bytes::Bytes::from(new_body.into_bytes()),
                    None,
                    FsOpenOptions {
                        superuser: su,
                        ..Default::default()
                    },
                )
                .await
                .map(|_| format!("Added SSH key for `{username}`"))
                .map_err(|e| e.to_string())
            }
        }
        AccountOp::RemoveSshKey {
            username,
            home,
            key_index,
        } => {
            let auth_keys = format!("{}/.ssh/authorized_keys", home.trim_end_matches('/'));
            let existing = fs_read(
                &rt.client,
                &auth_keys,
                FsOpenOptions {
                    superuser: su.clone(),
                    ..Default::default()
                },
            )
            .await
            .map(|r| String::from_utf8_lossy(&r.data).into_owned())
            .unwrap_or_default();
            let mut active_idx = 0usize;
            let mut kept = Vec::new();
            for line in existing.lines() {
                let t = line.trim();
                if !t.is_empty() && !t.starts_with('#') {
                    if active_idx != key_index {
                        kept.push(line);
                    }
                    active_idx += 1;
                } else {
                    kept.push(line);
                }
            }
            let mut body = kept.join("\n");
            if !body.is_empty() {
                body.push('\n');
            }
            cockpit_proto::fs_replace(
                &rt.client,
                &auth_keys,
                bytes::Bytes::from(body.into_bytes()),
                None,
                FsOpenOptions {
                    superuser: su,
                    ..Default::default()
                },
            )
            .await
            .map(|_| format!("Removed SSH key for `{username}`"))
            .map_err(|e| e.to_string())
        }
    };

    match res {
        Ok(msg) => {
            state.emit(UiEvent::ActionResult {
                session_id,
                message: msg,
                is_error: false,
            });
            if let Ok(accounts) = collect_accounts(rt).await {
                state.emit(UiEvent::AccountsUpdated {
                    session_id,
                    accounts,
                    error: None,
                });
            }
        }
        Err(err) => state.emit(UiEvent::ActionResult {
            session_id,
            message: format!("Account operation failed: {err}"),
            is_error: true,
        }),
    }
}

async fn set_user_password(rt: &SessionRuntime, user: &str, password: &str) -> Result<(), String> {
    let mut opts = StreamOpenOptions::spawn(["chpasswd"]);
    opts.superuser = Some("try".into());
    opts.err = Some("out".into());
    let mut ch = StreamChannel::open(&rt.client, opts)
        .await
        .map_err(|e| e.to_string())?;
    ch.write(format!("{user}:{password}\n").into_bytes())
        .await
        .map_err(|e| e.to_string())?;
    ch.done().await.map_err(|e| e.to_string())?;
    while let Some(ev) = ch.recv().await {
        if let StreamEvent::Closed {
            exit_status,
            message,
            ..
        } = ev
        {
            if exit_status == Some(0) {
                return Ok(());
            }
            return Err(message.unwrap_or_else(|| format!("chpasswd exited {exit_status:?}")));
        }
    }
    Ok(())
}

pub(super) async fn collect_updates(
    rt: &SessionRuntime,
    session_id: u64,
    refresh_metadata: bool,
) -> UiEvent {
    let su = rt.superuser_opt().await;
    if refresh_metadata {
        let mut ref_opts = StreamOpenOptions::spawn([
            "sh",
            "-c",
            "if command -v apt-get >/dev/null 2>&1; then apt-get update -q; elif command -v dnf >/dev/null 2>&1; then dnf makecache -q; fi",
        ]);
        ref_opts.superuser = Some("try".into());
        ref_opts.err = Some("out".into());
        let _ = exec_capture(&rt.client, ref_opts).await;
    }

    let mut list_opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "if command -v apt >/dev/null 2>&1; then echo BACKEND:apt; apt list --upgradable 2>/dev/null || true; elif command -v dnf >/dev/null 2>&1; then echo BACKEND:dnf; dnf check-update -q 2>/dev/null || true; else echo BACKEND:unknown; fi",
    ]);
    list_opts.superuser = su;
    list_opts.err = Some("ignore".into());

    let (list_res, reboot_req, reboot_pkgs) = tokio::join!(
        exec_capture(&rt.client, list_opts),
        fs_read(
            &rt.client,
            "/var/run/reboot-required",
            FsOpenOptions::default()
        ),
        fs_read(
            &rt.client,
            "/var/run/reboot-required.pkgs",
            FsOpenOptions::default()
        ),
    );

    let reboot_required = reboot_req.is_ok();
    let reboot_packages = reboot_pkgs
        .map(|r| {
            String::from_utf8_lossy(&r.data)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    match list_res {
        Ok(out) => {
            let txt = String::from_utf8_lossy(&out.stdout);
            let mut lines = txt.lines();
            let backend = lines
                .next()
                .and_then(|l| l.strip_prefix("BACKEND:"))
                .unwrap_or("unknown")
                .to_owned();
            let mut updates = Vec::new();
            if backend == "apt" {
                for line in lines {
                    if let Some(parsed) = parse_apt_upgradable_line(line) {
                        updates.push(parsed);
                    }
                }
            } else if backend == "dnf" {
                for line in lines {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() >= 3 {
                        let (name, arch) = cols[0]
                            .rsplit_once('.')
                            .map(|(n, a)| (n.to_owned(), a.to_owned()))
                            .unwrap_or_else(|| (cols[0].to_owned(), String::new()));
                        updates.push(PackageUpdateInfo {
                            name,
                            current_version: String::new(),
                            available_version: cols[1].to_owned(),
                            origin: cols[2].to_owned(),
                            arch,
                            is_security: cols[2].to_ascii_lowercase().contains("sec"),
                        });
                    }
                }
            }
            UiEvent::UpdatesUpdated {
                session_id,
                backend,
                updates,
                reboot_required,
                reboot_packages,
                error: None,
            }
        }
        Err(err) => UiEvent::UpdatesUpdated {
            session_id,
            backend: "unknown".into(),
            updates: Vec::new(),
            reboot_required,
            reboot_packages,
            error: Some(err.to_string()),
        },
    }
}

fn parse_apt_upgradable_line(line: &str) -> Option<PackageUpdateInfo> {
    // e.g. `linux-libc-dev/noble-updates,noble-security 6.8.0-45.45 amd64 [upgradable from: 6.8.0-44.44]`
    let (pkg_part, rest) = line.split_once('/')?;
    let cols: Vec<&str> = rest.split_whitespace().collect();
    if cols.len() < 3 {
        return None;
    }
    let origin = cols[0].to_owned();
    let available_version = cols[1].to_owned();
    let arch = cols[2].to_owned();
    let current_version = line
        .split("[upgradable from:")
        .nth(1)
        .map(|s| s.trim_end_matches(']').trim().to_owned())
        .unwrap_or_default();
    let is_security = origin.to_ascii_lowercase().contains("security");
    Some(PackageUpdateInfo {
        name: pkg_part.to_owned(),
        current_version,
        available_version,
        origin,
        arch,
        is_security,
    })
}

pub(super) async fn run_install_updates(
    rt: &Arc<SessionRuntime>,
    state: &Arc<BackendState>,
    session_id: u64,
) {
    let mut opts = StreamOpenOptions::spawn([
        "sh",
        "-c",
        "if command -v apt-get >/dev/null 2>&1; then DEBIAN_FRONTEND=noninteractive apt-get upgrade -y; elif command -v dnf >/dev/null 2>&1; then dnf upgrade -y; fi",
    ]);
    opts.superuser = Some("try".into());
    opts.err = Some("out".into());
    let mut stream = match StreamChannel::open(&rt.client, opts).await {
        Ok(s) => s,
        Err(err) => {
            state.emit(UiEvent::UpdatesInstallProgress {
                session_id,
                chunk: format!("Failed to start upgrade: {err}\n"),
                finished: true,
                is_error: true,
            });
            return;
        }
    };
    while let Some(ev) = stream.recv().await {
        match ev {
            StreamEvent::Data(bytes) => {
                state.emit(UiEvent::UpdatesInstallProgress {
                    session_id,
                    chunk: String::from_utf8_lossy(&bytes).into_owned(),
                    finished: false,
                    is_error: false,
                });
            }
            StreamEvent::Done => {}
            StreamEvent::Closed {
                exit_status,
                message,
                ..
            } => {
                let ok = exit_status == Some(0);
                let tail = if ok {
                    "\n[Package update finished]\n".to_owned()
                } else {
                    format!(
                        "\n[Package update exited with status {:?}: {}]\n",
                        exit_status,
                        message.unwrap_or_default()
                    )
                };
                state.emit(UiEvent::UpdatesInstallProgress {
                    session_id,
                    chunk: tail,
                    finished: true,
                    is_error: !ok,
                });
                let ev = collect_updates(rt, session_id, false).await;
                state.emit(ev);
                break;
            }
        }
    }
}

pub(super) async fn list_remote_dir(
    rt: &SessionRuntime,
    raw_path: &str,
) -> Result<(String, Vec<RemoteDirEntry>), String> {
    let trimmed = raw_path.trim();
    let path = if trimmed.is_empty() { "/" } else { trimmed };
    let su = rt.superuser_opt().await;

    let fs_fut = fs_list(
        &rt.client,
        path,
        FsOpenOptions {
            superuser: su.clone(),
            ..Default::default()
        },
    );
    let mut ls_opts =
        StreamOpenOptions::spawn(["ls", "-lAn", "--time-style=+%Y-%m-%d %H:%M", path]);
    ls_opts.superuser = su;
    ls_opts.err = Some("ignore".into());
    let ls_fut = exec_capture(&rt.client, ls_opts);

    let (fs_res, ls_res) = tokio::join!(fs_fut, ls_fut);

    let mut meta_map: HashMap<String, (u64, String, String, String)> = HashMap::new();
    if let Ok(ls_out) = ls_res
        && ls_out.exit_status == Some(0)
    {
        for line in String::from_utf8_lossy(&ls_out.stdout).lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 8 {
                continue;
            }
            let mode = cols[0].to_owned();
            let owner = format!("{}:{}", cols[2], cols[3]);
            let size: u64 = cols[4].parse().unwrap_or(0);
            let modified = format!("{} {}", cols[5], cols[6]);
            let raw_name = cols[7..].join(" ");
            let name = raw_name
                .split(" -> ")
                .next()
                .unwrap_or(&raw_name)
                .to_owned();
            meta_map.insert(name, (size, mode, owner, modified));
        }
    }

    let entries = match fs_res {
        Ok(list) => {
            let mut out: Vec<RemoteDirEntry> = list
                .into_iter()
                .map(|e| {
                    let meta = meta_map.get(&e.path);
                    RemoteDirEntry {
                        name: e.path,
                        kind: e.kind,
                        size_bytes: meta.map(|m| m.0),
                        mode: meta.map(|m| m.1.clone()).unwrap_or_default(),
                        owner: meta.map(|m| m.2.clone()).unwrap_or_default(),
                        modified: meta.map(|m| m.3.clone()).unwrap_or_default(),
                    }
                })
                .collect();
            out.sort_by(|a, b| {
                let ad = a.kind == "directory";
                let bd = b.kind == "directory";
                bd.cmp(&ad)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            out
        }
        Err(err) => {
            if meta_map.is_empty() {
                return Err(err.to_string());
            }
            let mut out: Vec<RemoteDirEntry> = meta_map
                .into_iter()
                .map(|(name, (size, mode, owner, modified))| {
                    let kind = if mode.starts_with('d') {
                        "directory"
                    } else if mode.starts_with('l') {
                        "link"
                    } else {
                        "file"
                    }
                    .to_owned();
                    RemoteDirEntry {
                        name,
                        kind,
                        size_bytes: Some(size),
                        mode,
                        owner,
                        modified,
                    }
                })
                .collect();
            out.sort_by(|a, b| {
                let ad = a.kind == "directory";
                let bd = b.kind == "directory";
                bd.cmp(&ad)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            out
        }
    };

    Ok((path.to_owned(), entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_meminfo_and_df_and_fstab() {
        let mut overview = SystemOverviewData::default();
        parse_meminfo(
            "MemTotal:        16384000 kB\nMemFree:          2000000 kB\nMemAvailable:    10000000 kB\nBuffers:           500000 kB\nCached:           3000000 kB\nSwapTotal:        4096000 kB\nSwapFree:         3096000 kB\n",
            &mut overview,
        );
        assert_eq!(overview.mem_total_bytes, 16_384_000 * 1024);
        assert_eq!(overview.mem_used_bytes, 6_384_000 * 1024);
        assert_eq!(overview.mem_cached_bytes, 3_500_000 * 1024);
        assert_eq!(overview.swap_used_bytes, 1_000_000 * 1024);

        let mounts = parse_df_output(
            "Filesystem     Type   1B-blocks        Used   Available Use% Mounted on\n/dev/nvme0n1p2 ext4  1000000000   400000000   550000000  43% /\ntmpfs          tmpfs  500000000           0   500000000   0% /run/user/1000\n",
        );
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0].mountpoint, "/");
        assert_eq!(mounts[0].used_bytes, 400_000_000);

        let fstab = parse_fstab("# comment\n\nUUID=abc-123 / ext4 defaults,noatime 0 1\n");
        assert_eq!(fstab.len(), 1);
        assert_eq!(fstab[0].fstype, "ext4");
        assert_eq!(fstab[0].options, "defaults,noatime");
    }

    #[test]
    fn parses_lsblk_ip_routes_sockets_firewall_and_apt() {
        let blk = parse_lsblk_json(
            br#"{"blockdevices":[{"name":"nvme0n1","type":"disk","size":500000000000,"rota":false,"tran":"nvme","model":"Samsung","children":[{"name":"nvme0n1p1","type":"part","size":500000000000,"fstype":"ext4","mountpoint":"/"}]}]}"#,
        );
        assert_eq!(blk.len(), 2);
        assert_eq!(blk[0].tran, "nvme");
        assert_eq!(blk[1].name, "  nvme0n1p1");

        let ifaces = parse_ip_addr_json(
            br#"[{"ifname":"eth0","operstate":"UP","address":"aa:bb:cc:dd:ee:ff","mtu":1500,"link_type":"ether","addr_info":[{"local":"192.168.1.10","prefixlen":24}]}]"#,
        );
        assert_eq!(ifaces.len(), 1);
        assert_eq!(ifaces[0].addresses, vec!["192.168.1.10/24"]);

        let routes = parse_ip_route_json(
            br#"[{"dst":"default","gateway":"192.168.1.1","dev":"eth0","protocol":"dhcp","metric":100}]"#,
        );
        assert_eq!(routes[0].gateway, "192.168.1.1");

        let socks = parse_ss_output(
            "Netid State Recv-Q Send-Q Local Address:Port Peer Address:Port Process\ntcp LISTEN 0 511 0.0.0.0:22 0.0.0.0:* users:((\"sshd\",pid=900,fd=3))\n",
        );
        assert_eq!(socks.len(), 1);
        assert_eq!(socks[0].local_addr, "0.0.0.0:22");

        let fw = parse_firewall_output(
            "BACKEND:ufw\nStatus: active\n[ 1] 22/tcp                     ALLOW IN    Anywhere\n[ 2] 8080/tcp                   DENY IN     10.0.0.0/8",
        );
        assert_eq!(fw.backend, "ufw");
        assert_eq!(fw.active, Some(true));
        assert_eq!(fw.rules.len(), 2);
        assert_eq!(fw.rules[0].id, "1");
        assert_eq!(fw.rules[0].target, "22/tcp");
        assert_eq!(fw.rules[0].action, "ALLOW IN");
        assert_eq!(fw.rules[1].id, "2");
        assert_eq!(fw.rules[1].action, "DENY IN");

        let fwd = parse_firewall_output(
            "BACKEND:firewalld\nrunning\npublic (active)\n  services: ssh dhcpv6-client\n  ports: 9090/tcp",
        );
        assert_eq!(fwd.backend, "firewalld");
        assert_eq!(fwd.active, Some(true));
        assert_eq!(fwd.rules.len(), 3);
        assert_eq!(fwd.rules[0].id, "service:ssh");
        assert_eq!(fwd.rules[2].id, "port:9090/tcp");

        let (nm_devs, nm_cfgs) = parse_nmcli_output(
            "eth0:ethernet:connected:Wired connection 1\n---NMCON---\neth0\tWired connection 1\tmanual\t10.0.0.10/24\t10.0.0.1\t1.1.1.1,8.8.8.8",
        );
        assert_eq!(
            nm_devs.get("eth0").map(String::as_str),
            Some("Wired connection 1")
        );
        let eth0 = nm_cfgs.get("eth0").unwrap();
        assert_eq!(eth0.method, "manual");
        assert_eq!(eth0.addresses, vec!["10.0.0.10/24"]);
        assert_eq!(eth0.gateway, "10.0.0.1");
        assert_eq!(eth0.dns, vec!["1.1.1.1", "8.8.8.8"]);
        assert_eq!(
            parse_resolv_conf("# comment\nnameserver 9.9.9.9\n"),
            vec!["9.9.9.9"]
        );

        let smart = parse_smartctl_blocks(
            "===SMART:nvme0n1===\n{\"smart_status\":{\"passed\":true},\"temperature\":{\"current\":39},\"power_on_time\":{\"hours\":1234}}\n",
        );
        let nvme = smart.get("nvme0n1").unwrap();
        assert_eq!(nvme.health.as_deref(), Some("PASSED"));
        assert_eq!(nvme.temp_c, Some(39));
        assert_eq!(nvme.power_on_hours, Some(1234));

        let lvs = parse_lvs_json(
            br#"{"report":[{"lv":[{"lv_name":"root","vg_name":"ubuntu-vg","lv_attr":"-wi-ao----","lv_size":"107374182400B","pool_lv":""}]}]}"#,
        );
        assert_eq!(lvs.len(), 1);
        assert_eq!(lvs[0].vg_name, "ubuntu-vg");
        assert_eq!(lvs[0].lv_path, "/dev/ubuntu-vg/root");
        assert_eq!(lvs[0].size_bytes, 107_374_182_400);

        let md = parse_proc_mdstat(
            "Personalities : [raid1]\nmd0 : active raid1 sdb1[1] sda1[0]\n      1953383424 blocks super 1.2 [2/2] [UU]\nunused devices: <none>\n",
        );
        assert_eq!(md.len(), 1);
        assert_eq!(md[0].device, "/dev/md0");
        assert_eq!(md[0].level, "raid1");
        assert_eq!(md[0].members, vec!["sdb1[1]", "sda1[0]"]);
        assert!(md[0].status_summary.contains("[UU]"));

        let upd = parse_apt_upgradable_line(
            "openssl/noble-updates,noble-security 3.0.13-0ubuntu3 amd64 [upgradable from: 3.0.13-0ubuntu2]",
        )
        .unwrap();
        assert_eq!(upd.name, "openssl");
        assert!(upd.is_security);
        assert_eq!(upd.current_version, "3.0.13-0ubuntu2");
    }
}
