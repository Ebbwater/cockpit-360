use std::collections::BTreeMap;
use std::process::Stdio;

use cockpit_proto::{
    CockpitClient, CockpitCodec, DbusChannel, DbusOpenOptions, Frame, FsOpenOptions, InitOptions,
    MetricSpec, MetricsChannel, MetricsEvent, StreamOpenOptions, SuperuserController, exec_capture,
    fetch_package_resource, fs_list, fs_read,
};
use futures_util::{SinkExt, StreamExt};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::codec::{FramedRead, FramedWrite};

/// Helper verifying `cockpit-proto` end-to-end against real `cockpit-bridge` if installed.
#[tokio::test]
async fn live_cockpit_bridge_smoke_if_available() {
    let Ok(mut child) = Command::new("cockpit-bridge")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return;
    };

    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();

    let (tx, mut out_rx) = mpsc::channel::<Frame>(64);
    let (in_tx, rx) = mpsc::channel::<Frame>(64);

    let writer_task = tokio::spawn(async move {
        let mut sink = FramedWrite::new(stdin, CockpitCodec::new());
        while let Some(frame) = out_rx.recv().await {
            if sink.send(frame).await.is_err() {
                break;
            }
        }
    });

    let reader_task = tokio::spawn(async move {
        let mut stream = FramedRead::new(stdout, CockpitCodec::new());
        while let Some(Ok(frame)) = stream.next().await {
            if in_tx.send(frame).await.is_err() {
                break;
            }
        }
    });

    let client = CockpitClient::connect(tx, rx, InitOptions::default())
        .await
        .expect("init handshake against cockpit-bridge");
    assert_eq!(client.server_info().version, 1);
    assert!(!client.server_info().os_release.is_empty());

    // 1. fsread1
    let os_rel = fs_read(&client, "/etc/os-release", FsOpenOptions::default())
        .await
        .expect("fsread1 /etc/os-release");
    assert!(
        std::str::from_utf8(&os_rel.data)
            .unwrap()
            .contains("VERSION_ID")
    );

    // 1b. fslist1
    let dir_entries = fs_list(&client, "/etc", FsOpenOptions::default())
        .await
        .expect("fslist1 /etc");
    assert!(dir_entries.iter().any(|e| e.path == "os-release"));

    // 2. stream spawn
    let out = exec_capture(&client, StreamOpenOptions::spawn(["uname", "-s"]))
        .await
        .expect("stream uname");
    assert_eq!(out.exit_status, Some(0));
    assert_eq!(std::str::from_utf8(&out.stdout).unwrap().trim(), "Linux");

    // 3. dbus-json3 systemd1 ListUnits
    let systemd = DbusChannel::open(&client, DbusOpenOptions::system("org.freedesktop.systemd1"))
        .await
        .expect("open systemd dbus");
    let reply = systemd
        .call(
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "ListUnits",
            vec![],
            Some(""),
        )
        .await
        .expect("ListUnits");
    let units = reply[0].as_array().expect("units array");
    assert!(!units.is_empty());

    // 4. internal /superuser introspection via SuperuserController
    let su = SuperuserController::connect(&client)
        .await
        .expect("superuser controller");
    let state = su.status().await.expect("superuser status");
    assert!(!state.current.is_empty());

    // 5. internal metrics1 sampler channel
    let mut metrics = MetricsChannel::open(
        &client,
        200,
        vec![
            MetricSpec::rate("cpu.basic.user"),
            MetricSpec::instant("memory.used"),
        ],
    )
    .await
    .expect("open metrics1");
    let first = metrics.recv().await.expect("metrics1 meta");
    assert!(matches!(first, MetricsEvent::Meta(_)));
    let second = metrics.recv().await.expect("metrics1 samples");
    assert!(matches!(second, MetricsEvent::Samples(_)));
    let _ = metrics.close().await;

    // 6. internal packages http-stream1 asset fetch
    let pkg = fetch_package_resource(&client, "/manifests.json", BTreeMap::new())
        .await
        .expect("fetch /manifests.json");
    assert_eq!(pkg.status, 200);
    assert!(!pkg.body.is_empty());

    client.shutdown().await;
    drop(client);
    let _ = child.kill().await;
    writer_task.abort();
    reader_task.abort();
}
