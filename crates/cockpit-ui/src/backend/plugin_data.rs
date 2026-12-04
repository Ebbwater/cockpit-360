use cockpit_proto::{StreamOpenOptions, exec_capture};
use serde_json::Value;

use crate::model::{ProcessRow, TailscalePeerRow, TailscalePluginState};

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_ps_and_tailscale_outputs() {
        let procs = parse_ps_output(
            "  PID USER     STAT %CPU %MEM   RSS ELAPSED COMMAND\n 1234 alice    Ssl  12.5  3.1 98304 01:23:45 /usr/bin/python3 -m http.server\n",
        );
        assert_eq!(procs.len(), 1);
        assert_eq!(procs[0].pid, 1234);
        assert_eq!(procs[0].cmd, "/usr/bin/python3 -m http.server");

        let mut ts = TailscalePluginState::default();
        parse_tailscale_status(
            &json!({
                "BackendState": "Running",
                "CurrentTailnet": {"Name": "example.ts.net"},
                "Self": {"HostName": "linux-box", "DNSName": "linux-box.ts.net.", "TailscaleIPs": ["100.64.0.1"]},
                "Peer": {
                    "n1": {"HostName": "macbook", "DNSName": "macbook.ts.net.", "Online": true, "OS": "macOS", "TailscaleIPs": ["100.64.0.2"]}
                }
            }),
            &mut ts,
        );
        assert_eq!(ts.backend_state, "Running");
        assert_eq!(ts.self_dns, "linux-box.ts.net");
        assert_eq!(ts.peers.len(), 1);
        assert_eq!(ts.peers[0].hostname, "macbook");
    }
}
