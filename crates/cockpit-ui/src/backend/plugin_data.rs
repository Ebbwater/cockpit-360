use cockpit_proto::{FsOpenOptions, StreamOpenOptions, exec_capture, fs_list, fs_read};
use serde_json::{Value, json};

use crate::model::{
    CaddyInstanceStatus, CaddySiteStatus, DockerContainerStatus, DockerHostStatus,
    ExternalPluginStatus, HangarPluginState, HomelabHostStatus, HomelabServiceStatus, ProcessRow,
    RagChatTurn, RagHealthInfo, TailscalePeerRow, TailscalePluginState, TopologyEndpointStatus,
    TopologyInterfaceStatus,
};

use super::SessionRuntime;

pub(super) async fn fetch_processes(rt: &SessionRuntime) -> Result<Vec<ProcessRow>, String> {
    let mut opts = StreamOpenOptions::spawn([
        "ps",
        "-eo",
        "pid,user,stat,%cpu,%mem,rss,etime,args",
        "--sort=-%cpu",
    ]);
    opts.err = Some("out".into());
    let out = exec_capture(&rt.client, opts)
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse_ps_output(&String::from_utf8_lossy(&out.stdout)))
}

pub(crate) fn parse_ps_output(txt: &str) -> Vec<ProcessRow> {
    let mut rows = Vec::new();
    for line in txt.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 8 {
            continue;
        }
        let Ok(pid) = cols[0].parse::<u32>() else {
            continue;
        };
        rows.push(ProcessRow {
            pid,
            user: cols[1].to_owned(),
            state: cols[2].to_owned(),
            cpu: cols[3].parse().unwrap_or(0.0),
            mem: cols[4].parse().unwrap_or(0.0),
            rss_kb: cols[5].parse().unwrap_or(0),
            etime: cols[6].to_owned(),
            cmd: cols[7..].join(" "),
        });
    }
    rows
}

pub(super) async fn signal_process(
    rt: &SessionRuntime,
    pid: u32,
    signal: &str,
) -> Result<(), String> {
    let sig_arg = format!("-{signal}");
    let pid_arg = pid.to_string();
    let mut opts = StreamOpenOptions::spawn(["kill", &sig_arg, &pid_arg]);
    opts.superuser = Some("try".into());
    opts.err = Some("out".into());
    let out = exec_capture(&rt.client, opts)
        .await
        .map_err(|e| e.to_string())?;
    if out.exit_status == Some(0) {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
}

pub(super) async fn fetch_rag_health(rt: &SessionRuntime) -> Result<RagHealthInfo, String> {
    let mut opts = StreamOpenOptions::spawn(["curl", "-s", "-m", "5", "http://127.0.0.1:8931/health"]);
    opts.err = Some("out".into());
    let out = exec_capture(&rt.client, opts)
        .await
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        return Err("RAG service unreachable on http://127.0.0.1:8931".into());
    }
    let val: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("RAG /health returned non-JSON: {e}"))?;
    Ok(RagHealthInfo {
        ok: val.get("ok").and_then(Value::as_bool).unwrap_or(true),
        chunks: val.get("chunks").and_then(Value::as_u64).unwrap_or(0),
        chunk_version: val.get("chunk_version").and_then(Value::as_u64).unwrap_or(0),
        chat_model: val
            .get("chat_model")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_owned(),
        detail: String::from_utf8_lossy(&out.stdout).trim().to_owned(),
    })
}

pub(super) async fn fetch_rag_answer(rt: &SessionRuntime, question: &str) -> RagChatTurn {
    let body = json!({ "q": question, "top_k": 5 }).to_string();
    let mut opts = StreamOpenOptions::spawn([
        "curl",
        "-s",
        "-m",
        "180",
        "-X",
        "POST",
        "http://127.0.0.1:8931/chat",
        "-H",
        "Content-Type: application/json",
        "--data-binary",
        &body,
    ]);
    opts.err = Some("out".into());
    match exec_capture(&rt.client, opts).await {
        Ok(out) => match serde_json::from_slice::<Value>(&out.stdout) {
            Ok(val) => {
                let answer = val
                    .get("answer")
                    .and_then(Value::as_str)
                    .unwrap_or("(empty answer)")
                    .to_owned();
                let sources = val
                    .get("sources")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                RagChatTurn {
                    question: question.to_owned(),
                    answer,
                    sources,
                    is_error: false,
                }
            }
            Err(_) => RagChatTurn {
                question: question.to_owned(),
                answer: format!(
                    "Unexpected response from RAG: {}",
                    String::from_utf8_lossy(&out.stdout)
                ),
                sources: Vec::new(),
                is_error: true,
            },
        },
        Err(err) => RagChatTurn {
            question: question.to_owned(),
            answer: format!("Failed to reach RAG service: {err}"),
            sources: Vec::new(),
            is_error: true,
        },
    }
}

pub(super) async fn fetch_tailscale_plugin(rt: &SessionRuntime) -> TailscalePluginState {
    let mut st_opts = StreamOpenOptions::spawn(["tailscale", "status", "--json"]);
    st_opts.err = Some("ignore".into());
    let mut ver_opts = StreamOpenOptions::spawn(["tailscale", "version", "--json"]);
    ver_opts.err = Some("ignore".into());
    let mut svc_opts = StreamOpenOptions::spawn([
        "systemctl",
        "show",
        "tailscaled.service",
        "--property=ActiveState,SubState",
    ]);
    svc_opts.err = Some("ignore".into());

    let (st_res, ver_res, svc_res) = tokio::join!(
        exec_capture(&rt.client, st_opts),
        exec_capture(&rt.client, ver_opts),
        exec_capture(&rt.client, svc_opts),
    );

    let mut out = TailscalePluginState::default();
    if let Ok(v) = ver_res
        && let Ok(val) = serde_json::from_slice::<Value>(&v.stdout)
    {
        out.version = val
            .get("short")
            .or_else(|| val.get("majorMinorPatch"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
    }
    if let Ok(svc) = svc_res {
        let s = String::from_utf8_lossy(&svc.stdout);
        let mut active = "";
        let mut sub = "";
        for line in s.lines() {
            if let Some(v) = line.strip_prefix("ActiveState=") {
                active = v.trim();
            } else if let Some(v) = line.strip_prefix("SubState=") {
                sub = v.trim();
            }
        }
        if !active.is_empty() {
            out.daemon_state = format!("{active} ({sub})");
        }
    }

    match st_res {
        Ok(res) if res.exit_status == Some(0) => {
            if let Ok(val) = serde_json::from_slice::<Value>(&res.stdout) {
                parse_tailscale_status(&val, &mut out);
            } else {
                out.error = Some("Invalid JSON from `tailscale status --json`".into());
            }
        }
        Ok(res) => {
            out.error = Some(format!(
                "tailscale status exited {:?}: {}",
                res.exit_status,
                String::from_utf8_lossy(&res.stdout).trim()
            ));
        }
        Err(err) => {
            out.error = Some(format!("Failed to run tailscale: {err}"));
        }
    }
    out
}

pub(crate) fn parse_tailscale_status(val: &Value, out: &mut TailscalePluginState) {
    out.backend_state = val
        .get("BackendState")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    out.tailnet_name = val
        .get("CurrentTailnet")
        .and_then(|t| t.get("Name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if let Some(me) = val.get("Self") {
        out.self_hostname = me
            .get("HostName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        out.self_dns = me
            .get("DNSName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_end_matches('.')
            .to_owned();
        out.self_ips = me
            .get("TailscaleIPs")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
    }
    if let Some(peers) = val.get("Peer").and_then(Value::as_object) {
        for (_, p) in peers {
            out.peers.push(TailscalePeerRow {
                hostname: p
                    .get("HostName")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                dns_name: p
                    .get("DNSName")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim_end_matches('.')
                    .to_owned(),
                ips: p
                    .get("TailscaleIPs")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
                os: p
                    .get("OS")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                online: p.get("Online").and_then(Value::as_bool).unwrap_or(false),
                exit_node: p.get("ExitNode").and_then(Value::as_bool).unwrap_or(false),
                exit_node_option: p
                    .get("ExitNodeOption")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                relay: p
                    .get("Relay")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                rx_bytes: p.get("RxBytes").and_then(Value::as_u64).unwrap_or(0),
                tx_bytes: p.get("TxBytes").and_then(Value::as_u64).unwrap_or(0),
            });
        }
        out.peers.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| a.hostname.cmp(&b.hostname))
        });
    }
}

pub(super) async fn fetch_hangar_state(rt: &SessionRuntime) -> HangarPluginState {
    let su = rt.superuser_opt().await;
    let fs_opts = FsOpenOptions {
        superuser: su.clone(),
        ..Default::default()
    };

    let mut tmr_opts = StreamOpenOptions::spawn([
        "systemctl",
        "list-timers",
        "hangar*",
        "--all",
        "--no-pager",
        "--plain",
    ]);
    tmr_opts.superuser = su.clone();
    tmr_opts.err = Some("ignore".into());

    let mut log_opts = StreamOpenOptions::spawn([
        "journalctl",
        "--no-pager",
        "-n",
        "25",
        "-u",
        "hangar*",
        "--output=short-iso",
    ]);
    log_opts.superuser = su;
    log_opts.err = Some("ignore".into());

    let (ver_res, repos_res, jobs_res, tmr_res, log_res) = tokio::join!(
        fs_read(&rt.client, "/etc/hangar/VERSION", fs_opts.clone()),
        fs_list(&rt.client, "/etc/hangar/repos.d", fs_opts.clone()),
        fs_list(&rt.client, "/etc/hangar/jobs.d", fs_opts),
        exec_capture(&rt.client, tmr_opts),
        exec_capture(&rt.client, log_opts),
    );

    let mut st = HangarPluginState::default();
    if let Ok(v) = ver_res {
        st.version = String::from_utf8_lossy(&v.data).trim().to_owned();
    }
    match repos_res {
        Ok(entries) => {
            st.repo_files = entries.into_iter().map(|e| e.path).collect();
        }
        Err(err) => {
            let msg = err.to_string();
            if msg.contains("access-denied") || msg.contains("Permission") {
                st.admin_required = true;
            }
        }
    }
    if let Ok(entries) = jobs_res {
        st.job_files = entries.into_iter().map(|e| e.path).collect();
    }
    if let Ok(tmr) = tmr_res {
        for line in String::from_utf8_lossy(&tmr.stdout).lines().skip(1) {
            let t = line.trim();
            if t.is_empty() || t.starts_with("NEXT") || t.contains("timers listed") {
                continue;
            }
            let cols: Vec<&str> = t.split_whitespace().collect();
            if cols.len() >= 2 {
                let unit = cols
                    .iter()
                    .find(|c| c.ends_with(".timer"))
                    .copied()
                    .unwrap_or(cols[cols.len() - 1]);
                let activates = cols
                    .iter()
                    .find(|c| c.ends_with(".service"))
                    .copied()
                    .unwrap_or("");
                st.timers
                    .push((unit.to_owned(), activates.to_owned(), t.to_owned()));
            }
        }
    }
    if let Ok(logs) = log_res {
        st.logbook_tail = String::from_utf8_lossy(&logs.stdout).trim().to_owned();
    }
    st
}

pub(super) async fn fetch_external_plugin_status(
    rt: &SessionRuntime,
    package: &str,
) -> ExternalPluginStatus {
    let url = match package {
        "monitor" => "http://100.99.193.22:8922/api/status",
        "caddydash" => "http://100.99.193.22:8921/api/status",
        "dockermap" => "http://100.99.193.22:8920/api/status",
        "homelab" => "http://100.99.193.22:8900/api/status",
        "topology" => "http://100.99.193.22:8899/api/topology",
        "fleet" => "http://100.99.193.22:9320/api/helm/state",
        "ebbwater-api" => {
            let (h_res, t_res) = tokio::join!(
                curl_json(rt, "http://100.99.193.22:8902/api/health"),
                curl_json(rt, "http://100.99.193.22:8902/api/triage/state"),
            );
            return match (h_res, t_res) {
                (Ok(h), Ok(t)) => parse_ebbwater_json(&h, &t),
                (Err(e), _) | (_, Err(e)) => ExternalPluginStatus::Error(e),
            };
        }
        other => {
            return ExternalPluginStatus::Error(format!("No native status endpoint for {other}"));
        }
    };
    match curl_json(rt, url).await {
        Ok(v) => parse_external_plugin_json(package, &v),
        Err(e) => ExternalPluginStatus::Error(e),
    }
}

pub(crate) fn parse_ebbwater_json(h: &Value, t: &Value) -> ExternalPluginStatus {
    let triage_quiet = t.get("quiet").and_then(Value::as_bool);
    let triage_checked_at = t
        .get("checked_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let prefilter_hits = t
        .get("prefilter_hits")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|x| {
                    (
                        x.get("check")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        x.get("detail")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    ExternalPluginStatus::EbbwaterApi {
        health_json: serde_json::to_string_pretty(h).unwrap_or_default(),
        triage_quiet,
        triage_checked_at,
        prefilter_hits,
        raw_summary: serde_json::to_string_pretty(t).unwrap_or_default(),
    }
}

pub(crate) fn parse_external_plugin_json(package: &str, v: &Value) -> ExternalPluginStatus {
    match package {
        "monitor" => {
            let mut fail2ban = Vec::new();
            if let Some(obj) = v.get("fail2ban").and_then(Value::as_object) {
                for (jail, info) in obj {
                    if jail.starts_with('_') {
                        continue;
                    }
                    let bans = info.get("bans").and_then(Value::as_u64).unwrap_or(0);
                    let banned = info
                        .get("currently_banned")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    fail2ban.push((jail.clone(), bans, banned));
                }
            }
            let rb = v.get("reboot");
            let reboot_required = rb
                .and_then(|r| r.get("required"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let reboot_packages = rb
                .and_then(|r| r.get("packages"))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let disk = v.get("disk_root");
            let disk_pct = disk
                .and_then(|d| d.get("pct"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let disk_free_gb = disk
                .and_then(|d| d.get("free_gb"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let alerts_note = v
                .get("alerts")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ExternalPluginStatus::Monitor {
                fail2ban,
                reboot_required,
                reboot_packages,
                disk_pct,
                disk_free_gb,
                alerts_note,
            }
        }
        "caddydash" => {
            let mut instances = Vec::new();
            if let Some(arr) = v.get("instances").and_then(Value::as_array) {
                for inst in arr {
                    let sites = inst
                        .get("sites")
                        .and_then(Value::as_array)
                        .map(|sa| {
                            sa.iter()
                                .map(|s| CaddySiteStatus {
                                    domain: s
                                        .get("domain")
                                        .and_then(Value::as_str)
                                        .unwrap_or("-")
                                        .to_owned(),
                                    upstream: s
                                        .get("upstream")
                                        .and_then(Value::as_str)
                                        .unwrap_or("-")
                                        .to_owned(),
                                    cert_expiry: s
                                        .get("cert_expiry")
                                        .and_then(Value::as_str)
                                        .unwrap_or("-")
                                        .to_owned(),
                                    cert_days: s
                                        .get("cert_days")
                                        .and_then(Value::as_i64)
                                        .unwrap_or(-1),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    instances.push(CaddyInstanceStatus {
                        name: inst
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("caddy")
                            .to_owned(),
                        status: inst
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown")
                            .to_owned(),
                        caddyfile: inst
                            .get("caddyfile")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        sites,
                    });
                }
            }
            ExternalPluginStatus::Caddy { instances }
        }
        "dockermap" => {
            let mut hosts = Vec::new();
            if let Some(arr) = v.get("hosts").and_then(Value::as_array) {
                for h in arr {
                    let containers = h
                        .get("containers")
                        .and_then(Value::as_array)
                        .map(|ca| {
                            ca.iter()
                                .map(|c| DockerContainerStatus {
                                    name: c
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    image: c
                                        .get("image")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    status: c
                                        .get("status")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    ports: c
                                        .get("ports")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    up: c.get("up").and_then(Value::as_bool).unwrap_or(false),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    hosts.push(DockerHostStatus {
                        name: h
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        ip: h.get("ip").and_then(Value::as_str).unwrap_or("").to_owned(),
                        htype: h
                            .get("htype")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        error: h.get("error").and_then(Value::as_str).map(str::to_owned),
                        containers,
                    });
                }
            }
            ExternalPluginStatus::DockerMap { hosts }
        }
        "homelab" => {
            let mut hosts = Vec::new();
            if let Some(arr) = v.get("hosts").and_then(Value::as_array) {
                for h in arr {
                    let services = h
                        .get("services")
                        .and_then(Value::as_array)
                        .map(|sa| {
                            sa.iter()
                                .map(|s| HomelabServiceStatus {
                                    name: s
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    port: s
                                        .get("port")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(0)
                                        as u16,
                                    desc: s
                                        .get("desc")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    up: s.get("up").and_then(Value::as_bool).unwrap_or(false),
                                    url: s.get("url").and_then(Value::as_str).map(str::to_owned),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    hosts.push(HomelabHostStatus {
                        name: h
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        ip: h.get("ip").and_then(Value::as_str).unwrap_or("").to_owned(),
                        services,
                    });
                }
            }
            ExternalPluginStatus::HomelabCatalog { hosts }
        }
        "topology" => {
            let read_at = v
                .get("read_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let endpoints = v
                .get("endpoints")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|e| TopologyEndpointStatus {
                            id: e.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                            name: e
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            kind: e
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            url: e.get("url").and_then(Value::as_str).unwrap_or("").to_owned(),
                            healthy: e
                                .get("healthy")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            latency_ms: e
                                .get("latency_ms")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                            tool_count: e
                                .get("tool_count")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                            desc: e
                                .get("desc")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let interfaces = v
                .get("interfaces")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|i| TopologyInterfaceStatus {
                            name: i
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            role: i
                                .get("role")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            url: i.get("url").and_then(Value::as_str).unwrap_or("").to_owned(),
                            healthy: i
                                .get("healthy")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            latency_ms: i
                                .get("latency_ms")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                            detail: i
                                .get("detail")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            ExternalPluginStatus::Topology {
                read_at,
                endpoints,
                interfaces,
            }
        }
        "fleet" => ExternalPluginStatus::Fleet {
            raw_summary: serde_json::to_string_pretty(v).unwrap_or_default(),
        },
        other => ExternalPluginStatus::Error(format!("No native status endpoint for {other}")),
    }
}

async fn curl_json(rt: &SessionRuntime, url: &str) -> Result<Value, String> {
    let mut opts = StreamOpenOptions::spawn(["curl", "-s", "-m", "6", url]);
    opts.err = Some("out".into());
    let out = exec_capture(&rt.client, opts)
        .await
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        return Err(format!("No response from {url}"));
    }
    serde_json::from_slice::<Value>(&out.stdout)
        .map_err(|e| format!("Invalid JSON from {url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ps_and_tailscale_outputs() {
        let procs = parse_ps_output(
            "  PID USER     STAT %CPU %MEM   RSS ELAPSED COMMAND\n 1234 kyler    Ssl  12.5  3.1 98304 01:23:45 /usr/bin/python3 -m http.server\n",
        );
        assert_eq!(procs.len(), 1);
        assert_eq!(procs[0].pid, 1234);
        assert_eq!(procs[0].cmd, "/usr/bin/python3 -m http.server");

        let mut ts = TailscalePluginState::default();
        parse_tailscale_status(
            &json!({
                "BackendState": "Running",
                "CurrentTailnet": {"Name": "example.ts.net"},
                "Self": {"HostName": "k-server", "DNSName": "k-server.ts.net.", "TailscaleIPs": ["100.64.0.1"]},
                "Peer": {
                    "n1": {"HostName": "macbook", "DNSName": "macbook.ts.net.", "Online": true, "OS": "macOS", "TailscaleIPs": ["100.64.0.2"]}
                }
            }),
            &mut ts,
        );
        assert_eq!(ts.backend_state, "Running");
        assert_eq!(ts.self_dns, "k-server.ts.net");
        assert_eq!(ts.peers.len(), 1);
        assert_eq!(ts.peers[0].hostname, "macbook");
    }

    #[test]
    fn parses_external_plugin_json_schemas() {
        let mon = parse_external_plugin_json(
            "monitor",
            &json!({
                "fail2ban": {"sshd": {"bans": 4, "currently_banned": ["1.2.3.4"]}, "_meta": {}},
                "reboot": {"required": true, "packages": ["linux-image"]},
                "disk_root": {"pct": 42.5, "free_gb": 120.4}
            }),
        );
        assert!(matches!(
            mon,
            ExternalPluginStatus::Monitor {
                reboot_required: true,
                ..
            }
        ));

        let caddy = parse_external_plugin_json(
            "caddydash",
            &json!({"instances": [{"name": "edge", "status": "active", "sites": [{"domain": "cockpit.local", "upstream": ":9090", "cert_days": 45}]}]}),
        );
        assert!(matches!(caddy, ExternalPluginStatus::Caddy { instances } if instances.len() == 1));

        let dmap = parse_external_plugin_json(
            "dockermap",
            &json!({"hosts": [{"name": "local", "ip": "127.0.0.1", "htype": "docker", "containers": [{"name": "redis", "image": "redis:7", "up": true}]}]}),
        );
        assert!(matches!(dmap, ExternalPluginStatus::DockerMap { hosts } if hosts.len() == 1));

        let hlab = parse_external_plugin_json(
            "homelab",
            &json!({"hosts": [{"name": "k-server", "ip": "100.99.193.22", "services": [{"name": "Monitor", "port": 8922, "up": true}]}]}),
        );
        assert!(matches!(hlab, ExternalPluginStatus::HomelabCatalog { hosts } if hosts.len() == 1));

        let topo = parse_external_plugin_json(
            "topology",
            &json!({"read_at": "now", "endpoints": [{"id": "gw", "name": "Gateway", "healthy": true, "tool_count": 18}], "interfaces": []}),
        );
        assert!(matches!(topo, ExternalPluginStatus::Topology { endpoints, .. } if endpoints.len() == 1));

        let ebb = parse_ebbwater_json(&json!({"status": "ok"}), &json!({"quiet": true, "prefilter_hits": []}));
        assert!(matches!(ebb, ExternalPluginStatus::EbbwaterApi { triage_quiet: Some(true), .. }));
    }
}
