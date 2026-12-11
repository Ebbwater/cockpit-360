//! Read-only ZFS collector (`zpool list -j` / `zfs list -j`).
//!
//! First non-EbbTop full-native plugin slice: collection and parsing only,
//! no writes. Registration in `backend/mod.rs` / `model.rs` is left to the
//! integrator.

use cockpit_proto::{StreamOpenOptions, exec_capture};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct ZfsPoolRow {
    pub name: String,
    pub health: String,
    pub size_bytes: u64,
    pub alloc_bytes: u64,
    pub frag_pct: Option<f64>,
    pub cap_pct: Option<f64>,
    pub dedup: f64,
    pub scan: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZfsDatasetRow {
    pub name: String,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub refer_bytes: u64,
    pub mountpoint: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZfsState {
    pub pools: Vec<ZfsPoolRow>,
    pub datasets: Vec<ZfsDatasetRow>,
    pub error: Option<String>,
    pub loaded: bool,
}

/// Unwraps a libzfs `{"value": ...}` property wrapper when present; plain
/// values (older zpool/zfs versions) pass through unchanged.
fn unwrap_value(v: &Value) -> &Value {
    v.get("value").unwrap_or(v)
}

fn field<'a>(obj: &'a Value, key: &str) -> Option<&'a Value> {
    obj.get(key).map(unwrap_value)
}

fn value_as_u64(v: &Value) -> u64 {
    match unwrap_value(v) {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .unwrap_or(0),
        Value::String(s) => {
            let t = s.trim().trim_end_matches('%').trim();
            t.parse::<u64>().ok().unwrap_or_else(|| {
                t.parse::<f64>()
                    .ok()
                    .filter(|f| *f >= 0.0)
                    .map(|f| f as u64)
                    .unwrap_or(0)
            })
        }
        _ => 0,
    }
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match unwrap_value(v) {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim().trim_end_matches('%').trim();
            if t.is_empty() || t == "-" {
                None
            } else {
                t.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

fn value_as_string(v: &Value) -> String {
    match unwrap_value(v) {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn is_none_token(s: &str) -> bool {
    s.is_empty() || s.eq_ignore_ascii_case("none")
}

/// Renders the polymorphic `scan` field to display text. Handles a plain
/// string (`"none"`), a wrapped string, and the detailed object form
/// (`{"function": ..., "state": ..., "percentage": ..., "errors": ...}`
/// whose sub-fields may each be `{"value": ...}`-wrapped or plain).
fn scan_text(raw: Option<&Value>) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    match unwrap_value(raw) {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        Value::Array(_) => unwrap_value(raw).to_string(),
        Value::Object(obj) => {
            let known_keys = ["function", "state", "percentage", "errors"];
            if !known_keys.iter().any(|&k| obj.contains_key(k)) {
                return Value::Object(obj.clone()).to_string();
            }
            let function = obj.get("function").map(value_as_string).unwrap_or_default();
            let state = obj.get("state").map(value_as_string).unwrap_or_default();
            let percentage = obj.get("percentage").and_then(value_as_f64);
            let errors = obj.get("errors").map(value_as_u64).unwrap_or(0);
            if is_none_token(&function) && is_none_token(&state) {
                return "none".to_owned();
            }
            let mut parts: Vec<String> = Vec::new();
            if !is_none_token(&function) {
                parts.push(function);
            }
            if !is_none_token(&state) {
                parts.push(state);
            }
            if let Some(p) = percentage {
                parts.push(format!("{p:.1}%"));
            }
            if errors > 0 {
                parts.push(format!("errors: {errors}"));
            }
            parts.join(" ")
        }
    }
}

/// Parses `zpool list -j` output.
///
/// Decision on emptiness: a missing `pools` key is an error
/// (`Err("no pools in zpool output")`) because real `zpool list -j` always
/// emits the key; its absence means the output is not zpool JSON at all.
/// An explicit empty pool map (`{"pools": {}}` — zpool present, nothing
/// imported) yields `Ok(vec![])`. Garbage/non-JSON yields `Err`.
/// Missing fields on an individual pool default (empty string / 0 /
/// `None` / `"none"` scan); rows are sorted by pool name.
pub fn parse_zpool_list_j(stdout: &[u8]) -> Result<Vec<ZfsPoolRow>, String> {
    let val: Value =
        serde_json::from_slice(stdout).map_err(|e| format!("invalid zpool JSON: {e}"))?;
    let pools = val
        .get("pools")
        .and_then(Value::as_object)
        .ok_or_else(|| "no pools in zpool output".to_owned())?;

    let mut rows: Vec<ZfsPoolRow> = Vec::with_capacity(pools.len());
    for (key, pool) in pools {
        let empty = Value::Object(Default::default());
        let pool = if pool.is_object() { pool } else { &empty };
        let name = field(pool, "name")
            .map(value_as_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| key.clone());
        rows.push(ZfsPoolRow {
            name,
            health: field(pool, "health")
                .map(value_as_string)
                .unwrap_or_default(),
            size_bytes: field(pool, "size").map(value_as_u64).unwrap_or(0),
            alloc_bytes: field(pool, "alloc").map(value_as_u64).unwrap_or(0),
            frag_pct: field(pool, "frag").and_then(value_as_f64),
            cap_pct: field(pool, "cap").and_then(value_as_f64),
            dedup: field(pool, "dedup").and_then(value_as_f64).unwrap_or(0.0),
            scan: scan_text(pool.get("scan")),
        });
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(rows)
}

/// Parses `zfs list -j` output (`{"<ds>": {"name", "used", "avail",
/// "refer", "mountpoint", ...}}`).
///
/// Sizes arrive as byte integers rendered as strings (numbers and
/// `{"value": ...}` wrappers are also accepted); unparseable/`"-"` sizes
/// default to 0. Entries with an `"error"` field or without a `name` key
/// (even if the map key looks like a dataset name) are skipped. A
/// mountpoint of `"-"` or `"none"` (not mounted) normalizes to `""`.
/// Garbage/non-JSON yields `Err`; `{}` yields `Ok(vec![])`. Rows are
/// sorted by dataset name.
pub fn parse_zfs_list_j(stdout: &[u8]) -> Result<Vec<ZfsDatasetRow>, String> {
    let val: Value =
        serde_json::from_slice(stdout).map_err(|e| format!("invalid zfs JSON: {e}"))?;
    let datasets = val
        .as_object()
        .ok_or_else(|| "no datasets in zfs output".to_owned())?;

    let mut rows: Vec<ZfsDatasetRow> = Vec::new();
    for (_key, ds) in datasets {
        if !ds.is_object() {
            continue;
        }
        let has_error = ds
            .get("error")
            .is_some_and(|e| !matches!(unwrap_value(e), Value::Null));
        if has_error {
            continue;
        }
        let Some(name_val) = ds.get("name") else {
            continue;
        };
        let name = value_as_string(name_val);
        if name.is_empty() {
            continue;
        }
        let mountpoint = field(ds, "mountpoint")
            .map(value_as_string)
            .unwrap_or_default();
        let mountpoint = if mountpoint == "-" || mountpoint.eq_ignore_ascii_case("none") {
            String::new()
        } else {
            mountpoint
        };
        rows.push(ZfsDatasetRow {
            name,
            used_bytes: field(ds, "used").map(value_as_u64).unwrap_or(0),
            avail_bytes: field(ds, "avail").map(value_as_u64).unwrap_or(0),
            refer_bytes: field(ds, "refer").map(value_as_u64).unwrap_or(0),
            mountpoint,
        });
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(rows)
}

fn zfs_error_state(message: String) -> ZfsState {
    ZfsState {
        pools: Vec::new(),
        datasets: Vec::new(),
        error: Some(message),
        loaded: true,
    }
}

fn exec_diagnostic(out: &cockpit_proto::ExecOutput) -> String {
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim();
    if !text.is_empty() {
        return text.chars().take(500).collect();
    }
    out.message.clone().unwrap_or_default()
}

/// Fetches pool and top-level dataset state via `exec_capture`.
///
/// Runs `zpool list -j` (superuser `try`, stderr ignored) first. Any
/// failure there — tool missing, non-zero exit, unparseable output — yields
/// `ZfsState { error: Some("zpool not available or not installed: ..."),
/// loaded: true }` and never panics. On success it additionally runs
/// `zfs list -j -t filesystem,volume` (top-level only in this MVP slice:
/// no snapshots, no per-pool `-r` recursion yet); a datasets-only failure
/// keeps the pools and surfaces the shorter `zfs datasets unavailable: ...`
/// error instead of discarding them.
pub async fn fetch_zfs(client: &cockpit_proto::CockpitClient) -> ZfsState {
    let mut opts = StreamOpenOptions::spawn(["zpool", "list", "-j"]);
    opts.superuser = Some("try".into());
    opts.err = Some("ignore".into());
    let pools = match exec_capture(client, opts).await {
        Ok(out) if out.exit_status == Some(0) => match parse_zpool_list_j(&out.stdout) {
            Ok(pools) => pools,
            Err(e) => {
                return zfs_error_state(format!("zpool not available or not installed: {e}"));
            }
        },
        Ok(out) => {
            let detail = exec_diagnostic(&out);
            let message = if detail.is_empty() {
                format!(
                    "zpool not available or not installed: zpool list exited {:?}",
                    out.exit_status
                )
            } else {
                format!(
                    "zpool not available or not installed: zpool list exited {:?}: {}",
                    out.exit_status, detail
                )
            };
            return zfs_error_state(message);
        }
        Err(err) => {
            return zfs_error_state(format!("zpool not available or not installed: {err}"));
        }
    };

    let mut ds_opts = StreamOpenOptions::spawn(["zfs", "list", "-j", "-t", "filesystem,volume"]);
    ds_opts.superuser = Some("try".into());
    ds_opts.err = Some("ignore".into());
    let (datasets, error) = match exec_capture(client, ds_opts).await {
        Ok(out) if out.exit_status == Some(0) => match parse_zfs_list_j(&out.stdout) {
            Ok(datasets) => (datasets, None),
            Err(e) => (Vec::new(), Some(format!("zfs datasets unavailable: {e}"))),
        },
        Ok(out) => {
            let detail = exec_diagnostic(&out);
            let message = if detail.is_empty() {
                format!(
                    "zfs datasets unavailable: zfs list exited {:?}",
                    out.exit_status
                )
            } else {
                format!(
                    "zfs datasets unavailable: zfs list exited {:?}: {}",
                    out.exit_status, detail
                )
            };
            (Vec::new(), Some(message))
        }
        Err(err) => (Vec::new(), Some(format!("zfs datasets unavailable: {err}"))),
    };

    ZfsState {
        pools,
        datasets,
        error,
        loaded: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zpool_wrapped_values_and_scan_object() {
        let json = br#"{
          "pools": {
            "tank": {
              "name": {"value": "tank"},
              "health": {"value": "ONLINE"},
              "size": {"value": 1099511627776},
              "alloc": {"value": "274877906944"},
              "frag": {"value": "3%"},
              "cap": {"value": "25%"},
              "dedup": {"value": 1.15},
              "scan": {"value": {
                "function": {"value": "SCRUB"},
                "state": {"value": "SCANNING"},
                "percentage": {"value": "45.2%"},
                "errors": {"value": 0}
              }}
            }
          }
        }"#;
        let rows = parse_zpool_list_j(json).expect("wrapped zpool JSON parses");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.name, "tank");
        assert_eq!(row.health, "ONLINE");
        assert_eq!(row.size_bytes, 1_099_511_627_776);
        assert_eq!(row.alloc_bytes, 274_877_906_944);
        assert_eq!(row.frag_pct, Some(3.0));
        assert_eq!(row.cap_pct, Some(25.0));
        assert!((row.dedup - 1.15).abs() < f64::EPSILON);
        assert_eq!(row.scan, "SCRUB SCANNING 45.2%");
    }

    #[test]
    fn zpool_plain_values_percent_strings_and_scan_string() {
        let json = br#"{
          "pools": {
            "backup": {
              "name": "backup",
              "health": "DEGRADED",
              "size": "2048",
              "alloc": 512,
              "frag": "12%",
              "cap": 87.5,
              "dedup": "1.00",
              "scan": "none"
            },
            "alpha": {
              "name": "alpha",
              "health": "FAULTED",
              "size": 100,
              "alloc": 100,
              "frag": 99,
              "cap": "100%",
              "dedup": 2.5,
              "scan": {"function": "RESILVER", "state": "RUNNING", "percentage": 10, "errors": 3}
            }
          }
        }"#;
        let rows = parse_zpool_list_j(json).expect("plain zpool JSON parses");
        // Sorted by name regardless of JSON member order.
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "alpha");
        assert_eq!(rows[0].health, "FAULTED");
        assert_eq!(rows[0].frag_pct, Some(99.0));
        assert_eq!(rows[0].cap_pct, Some(100.0));
        assert_eq!(rows[0].scan, "RESILVER RUNNING 10.0% errors: 3");
        assert_eq!(rows[1].name, "backup");
        assert_eq!(rows[1].health, "DEGRADED");
        assert_eq!(rows[1].size_bytes, 2048);
        assert_eq!(rows[1].alloc_bytes, 512);
        assert_eq!(rows[1].frag_pct, Some(12.0));
        assert_eq!(rows[1].cap_pct, Some(87.5));
        assert_eq!(rows[1].dedup, 1.0);
        assert_eq!(rows[1].scan, "none");
    }

    #[test]
    fn zpool_missing_fields_default_and_name_falls_back_to_key() {
        let json = br#"{"pools": {"bare": {"health": {"value": "ONLINE"}}}}"#;
        let rows = parse_zpool_list_j(json).expect("sparse pool parses");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.name, "bare");
        assert_eq!(row.health, "ONLINE");
        assert_eq!(row.size_bytes, 0);
        assert_eq!(row.alloc_bytes, 0);
        assert_eq!(row.frag_pct, None);
        assert_eq!(row.cap_pct, None);
        assert_eq!(row.dedup, 0.0);
        assert_eq!(row.scan, "");
    }

    #[test]
    fn zpool_missing_pools_key_and_garbage_are_errors_empty_map_is_ok() {
        assert_eq!(
            parse_zpool_list_j(br"{}").unwrap_err(),
            "no pools in zpool output"
        );
        assert_eq!(
            parse_zpool_list_j(br#"{"something_else": {}}"#).unwrap_err(),
            "no pools in zpool output"
        );
        assert!(parse_zpool_list_j(b"not json at all").is_err());
        let empty = parse_zpool_list_j(br#"{"pools": {}}"#).expect("empty pools map is Ok");
        assert!(empty.is_empty());
    }

    #[test]
    fn zpool_idle_scan_object_reports_none() {
        let json = br#"{
          "pools": {
            "tank": {
              "name": "tank",
              "scan": {
                "function": {"value": "NONE"},
                "state": {"value": "NONE"},
                "percentage": {"value": 0},
                "errors": {"value": 0}
              }
            }
          }
        }"#;
        let rows = parse_zpool_list_j(json).expect("idle scan parses");
        assert_eq!(rows[0].scan, "none");
    }

    #[test]
    fn zfs_wrapped_values() {
        let json = br#"{
          "tank": {
            "name": {"value": "tank", "source": "local"},
            "used": {"value": "123456789", "source": "local"},
            "avail": {"value": "987654321"},
            "refer": {"value": 111222333},
            "mountpoint": {"value": "/tank", "source": "local"}
          }
        }"#;
        let rows = parse_zfs_list_j(json).expect("wrapped zfs JSON parses");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.name, "tank");
        assert_eq!(row.used_bytes, 123_456_789);
        assert_eq!(row.avail_bytes, 987_654_321);
        assert_eq!(row.refer_bytes, 111_222_333);
        assert_eq!(row.mountpoint, "/tank");
    }

    #[test]
    fn zfs_plain_mixed_types_skips_error_and_nameless_entries() {
        let json = br#"{
          "tank/data": {
            "name": "tank/data",
            "used": "4096",
            "avail": 8192,
            "refer": "4096",
            "mountpoint": "/tank/data"
          },
          "tank/bad": {
            "name": "tank/bad",
            "error": {"code": 1, "message": "dataset does not exist"},
            "used": "999"
          },
          "tank/vol": {
            "name": "tank/vol",
            "used": 2048,
            "avail": "-",
            "refer": "2048",
            "mountpoint": "-"
          },
          "tank/no-name": {"used": "1", "avail": "2", "refer": "3"},
          "tank/sparse": {"name": "tank/sparse"}
        }"#;
        let rows = parse_zfs_list_j(json).expect("plain zfs JSON parses");
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["tank/data", "tank/sparse", "tank/vol"]);
        assert_eq!(rows[0].used_bytes, 4096);
        assert_eq!(rows[0].avail_bytes, 8192);
        assert_eq!(rows[0].refer_bytes, 4096);
        assert_eq!(rows[0].mountpoint, "/tank/data");
        // Missing fields default to zero/empty.
        assert_eq!(rows[1].used_bytes, 0);
        assert_eq!(rows[1].mountpoint, "");
        assert_eq!(rows[2].avail_bytes, 0);
        assert_eq!(rows[2].mountpoint, "");
    }

    #[test]
    fn zfs_garbage_is_error_and_empty_object_is_ok() {
        assert!(parse_zfs_list_j(b"not json at all").is_err());
        assert!(parse_zfs_list_j(br"[]").is_err());
        let empty = parse_zfs_list_j(br"{}").expect("empty zfs object is Ok");
        assert!(empty.is_empty());
    }
}
