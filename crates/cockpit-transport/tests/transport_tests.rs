use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cockpit_proto::{
    CockpitClient, CockpitCodec, ControlMessage, DbusChannel, DbusOpenOptions, Frame, InitOptions,
    MetricSpec, MetricsChannel, MetricsEvent, ServerInfo,
};
use cockpit_transport::{
    SshConfig, WsConfig, connect_local, connect_ssh, connect_ws, connect_ws_interactive,
};
use futures_util::{SinkExt, StreamExt};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_util::codec::{FramedRead, FramedWrite};

#[tokio::test]
async fn local_bridge_handshake_and_dbus_query() {
    let Ok(session) = connect_local(None).await else {
        // Skip if cockpit-bridge is absent in test environment.
        return;
    };

    let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
        .await
        .expect("init handshake over local cockpit-bridge");
    assert_eq!(client.server_info().version, 1);

    let dbus = DbusChannel::open(&client, DbusOpenOptions::system("org.freedesktop.systemd1"))
        .await
        .expect("open systemd dbus-json3 channel");
    let reply = dbus
        .call(
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "ListUnits",
            vec![],
            Some(""),
        )
        .await
        .expect("ListUnits call");
    assert!(!reply.is_empty());
    client.shutdown().await;
}

#[tokio::test]
async fn ws_backend_auth_headers_and_cockpit_bridge_relay() {
    // Skip only if cockpit-bridge binary is unavailable.
    if Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_err()
    {
        return;
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        // Connection 1: handle GET /cockpit/login (Basic Auth -> Set-Cookie)
        let (mut login_stream, _) = listener.accept().await.unwrap();
        let mut req_buf = [0u8; 2048];
        let n = login_stream.read(&mut req_buf).await.unwrap();
        let req_str = String::from_utf8_lossy(&req_buf[..n]);
        assert!(req_str.starts_with("GET /cockpit/login "));
        assert!(req_str.contains("Authorization: Basic dGVzdHVzZXI6dGVzdHBhc3M="));
        login_stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nSet-Cookie: cockpit=mock-token; Path=/; HttpOnly\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            )
            .await
            .unwrap();
        drop(login_stream);

        // Connection 2: handle WebSocket upgrade on /cockpit/socket
        let (stream, _) = listener.accept().await.unwrap();
        let ws = accept_hdr_async(stream, |req: &Request, mut resp: Response| {
            let auth = req
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert_eq!(auth, "Basic dGVzdHVzZXI6dGVzdHBhc3M=");
            let cookie = req
                .headers()
                .get("cookie")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(cookie.contains("cockpit=mock-token"));
            let proto = req
                .headers()
                .get("sec-websocket-protocol")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert_eq!(proto, "cockpit1");
            resp.headers_mut()
                .insert("sec-websocket-protocol", "cockpit1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();

        let mut bridge = Command::new("cockpit-bridge")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut to_bridge = FramedWrite::new(bridge.stdin.take().unwrap(), CockpitCodec::new());
        let mut from_bridge = FramedRead::new(bridge.stdout.take().unwrap(), CockpitCodec::new());

        let (mut ws_tx, mut ws_rx) = ws.split();
        let mut codec_out = CockpitCodec::new();
        let mut codec_in = CockpitCodec::new();

        loop {
            tokio::select! {
                ws_msg = ws_rx.next() => {
                    match ws_msg {
                        Some(Ok(Message::Text(txt))) => {
                            let frame = codec_in.decode_ws_frame(txt.as_bytes()).unwrap();
                            if to_bridge.send(frame).await.is_err() {
                                break;
                            }
                        }
                        Some(Ok(Message::Binary(bin))) => {
                            let frame = codec_in.decode_ws_frame(&bin).unwrap();
                            if to_bridge.send(frame).await.is_err() {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                br_frame = from_bridge.next() => {
                    match br_frame {
                        Some(Ok(frame)) => {
                            let body = codec_out.encode_ws_frame(frame).unwrap();
                            let msg = match std::str::from_utf8(&body) {
                                Ok(s) => Message::text(s.to_owned()),
                                Err(_) => Message::Binary(body),
                            };
                            if ws_tx.send(msg).await.is_err() {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            }
        }
        let _ = bridge.kill().await;
    });

    let cfg = WsConfig::new(format!("ws://{addr}")).with_basic_auth("testuser", "testpass");
    let session = connect_ws(cfg)
        .await
        .expect("connect_ws to mock cockpit-ws");

    let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
        .await
        .expect("init handshake over ws");
    assert_eq!(client.server_info().version, 1);

    let dbus = DbusChannel::open(&client, DbusOpenOptions::system("org.freedesktop.systemd1"))
        .await
        .expect("dbus over ws");
    let props = dbus
        .get_all_properties(
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
        )
        .await
        .expect("systemd GetAll properties over ws");
    assert!(props.contains_key("Version"));

    client.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn ssh_tunnel_via_stdio_wrapper_handshake_and_dbus() {
    if Command::new("cockpit-bridge")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_err()
    {
        return;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let tmp_dir = std::env::temp_dir().join(format!(
            "cockpit_ssh_mock_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let script = tmp_dir.join("mock-ssh.sh");
        let args_log = tmp_dir.join("args.txt");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexec cockpit-bridge\n",
                args_log.display()
            ),
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let mut cfg = SshConfig::new("alice@example-host");
        cfg.ssh_binary = script.to_string_lossy().into_owned();
        cfg.port = Some(2222);
        let session = connect_ssh(cfg).await.expect("connect_ssh wrapper");

        let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
            .await
            .expect("init handshake via ssh transport");
        let dbus = DbusChannel::open(&client, DbusOpenOptions::system("org.freedesktop.systemd1"))
            .await
            .expect("systemd dbus over ssh transport");
        let version = dbus
            .get_property(
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "Version",
            )
            .await
            .expect("systemd Version over ssh transport");
        assert!(version.as_str().is_some());

        let logged = std::fs::read_to_string(&args_log).unwrap();
        let lines: Vec<&str> = logged.lines().collect();
        assert!(lines.contains(&"-T"));
        assert!(
            !lines
                .iter()
                .any(|l| l.starts_with("StrictHostKeyChecking="))
        );
        assert!(!lines.iter().any(|l| l.starts_with("ConnectTimeout=")));
        assert!(lines.contains(&"-p"));
        assert!(lines.contains(&"2222"));
        assert!(lines.contains(&"alice@example-host"));
        assert!(lines.contains(&"cockpit-bridge"));

        client.shutdown().await;
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

#[tokio::test]
async fn empty_ssh_target_is_rejected() {
    let err = connect_ssh(SshConfig::new("   ")).await;
    assert!(err.is_err());
}

#[test]
fn ssh_args_do_not_override_user_config() {
    let config = cockpit_transport::ssh::SshConfig::new("example.invalid");
    let args = cockpit_transport::ssh::ssh_command_args(&config);
    assert!(!args.iter().any(|a| a.starts_with("StrictHostKeyChecking=")));
    assert!(!args.iter().any(|a| a.starts_with("ConnectTimeout=")));
    assert!(!args.iter().any(|a| a == "-o"));
    assert!(args.iter().any(|a| a == "-T"));

    let mut batch_cfg = cockpit_transport::ssh::SshConfig::new("example.invalid");
    batch_cfg.batch_mode = true;
    let batch_args = cockpit_transport::ssh::ssh_command_args(&batch_cfg);
    assert!(
        !batch_args
            .iter()
            .any(|a| a.starts_with("StrictHostKeyChecking="))
    );
    assert!(!batch_args.iter().any(|a| a.starts_with("ConnectTimeout=")));
    assert!(batch_args.iter().any(|a| a == "BatchMode=yes"));

    let mut explicit_cfg = cockpit_transport::ssh::SshConfig::new("example.invalid");
    explicit_cfg.connect_timeout_secs = 30;
    explicit_cfg.strict_host_key_checking = Some("yes".to_owned());
    let explicit_args = cockpit_transport::ssh::ssh_command_args(&explicit_cfg);
    assert!(
        explicit_args
            .iter()
            .any(|a| a == "StrictHostKeyChecking=yes")
    );
    assert!(explicit_args.iter().any(|a| a == "ConnectTimeout=30"));
}

#[test]
fn frame_reexport_matches_proto() {
    let f = Frame::control(b"{}".as_slice());
    assert!(f.is_control());
}

#[tokio::test]
async fn live_cockpit_ws_local_session_handshake_dbus_and_metrics() {
    let ws_bin = "/usr/lib/cockpit/cockpit-ws";
    let bridge_bin = "/usr/bin/cockpit-bridge";
    if !std::path::Path::new(ws_bin).exists() || !std::path::Path::new(bridge_bin).exists() {
        return;
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut ws_proc = Command::new(ws_bin)
        .args([
            &format!("--local-session={bridge_bin}"),
            "-a",
            "127.0.0.1",
            "-p",
            &port.to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("spawn cockpit-ws --local-session");

    let url = format!("ws://127.0.0.1:{port}");
    let mut session = None;
    for _ in 0..25 {
        let cfg = WsConfig::new(&url).with_keepalive(
            Some(Duration::from_millis(150)),
            Some(Duration::from_secs(5)),
        );
        if let Ok(s) = connect_ws(cfg).await {
            session = Some(s);
            break;
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    let session = session.expect("connect_ws to live cockpit-ws --local-session");

    let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
        .await
        .expect("init handshake with real cockpit-ws");
    assert_eq!(client.server_info().version, 1);
    assert!(client.server_info().has_capability("multi"));
    assert!(client.server_info().channel_seed.is_some());

    // Keepalive ping/pong runs cleanly across live cockpit-ws while issuing RPCs.
    tokio::time::sleep(Duration::from_millis(250)).await;

    let dbus = DbusChannel::open(&client, DbusOpenOptions::system("org.freedesktop.systemd1"))
        .await
        .expect("dbus over live cockpit-ws");
    let reply = dbus
        .call(
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "ListUnits",
            vec![],
            Some(""),
        )
        .await
        .expect("ListUnits over live cockpit-ws");
    assert!(!reply.is_empty());

    let mut metrics = MetricsChannel::open(
        &client,
        150,
        vec![
            MetricSpec::rate("cpu.basic.user"),
            MetricSpec::instant("memory.used"),
        ],
    )
    .await
    .expect("metrics1 over live cockpit-ws");
    assert!(matches!(metrics.recv().await, Some(MetricsEvent::Meta(_))));
    assert!(matches!(
        metrics.recv().await,
        Some(MetricsEvent::Samples(_))
    ));
    let _ = metrics.close().await;

    client.shutdown().await;
    let _ = ws_proc.kill().await;
}

#[tokio::test]
async fn ws_x_conversation_interactive_challenge_succeeds() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        // Round 1: Basic Auth -> 401 WWW-Authenticate: X-Conversation
        let (mut s1, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 2048];
        let n = s1.read(&mut buf).await.unwrap();
        let req1 = String::from_utf8_lossy(&buf[..n]);
        assert!(req1.contains("Authorization: Basic"));
        let prompt_b64 = BASE64.encode(b"OTP code:");
        let resp1 = format!(
            "HTTP/1.1 401 Authentication required\r\nWWW-Authenticate: X-Conversation cid42 {prompt_b64}\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{{\"echo\":true}}"
        );
        s1.write_all(resp1.as_bytes()).await.unwrap();
        drop(s1);

        // Round 2: X-Conversation reply -> 200 Set-Cookie
        let (mut s2, _) = listener.accept().await.unwrap();
        let n = s2.read(&mut buf).await.unwrap();
        let req2 = String::from_utf8_lossy(&buf[..n]);
        let expected_auth = format!(
            "Authorization: X-Conversation cid42 {}",
            BASE64.encode(b"991122")
        );
        assert!(req2.contains(&expected_auth), "unexpected req2: {req2}");
        s2.write_all(
            b"HTTP/1.1 200 OK\r\nSet-Cookie: cockpit=conv-cookie; Path=/\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        )
        .await
        .unwrap();
        drop(s2);

        // Round 3: WebSocket upgrade
        let (stream, _) = listener.accept().await.unwrap();
        let ws = accept_hdr_async(stream, |req: &Request, mut resp: Response| {
            let cookie = req
                .headers()
                .get("cookie")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(cookie.contains("cockpit=conv-cookie"));
            resp.headers_mut()
                .insert("sec-websocket-protocol", "cockpit1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();

        let (mut ws_tx, mut ws_rx) = ws.split();
        let _ = ws_rx.next().await;
        let init_json = ControlMessage::Init(ServerInfo {
            version: 1,
            host: Some("conv-host".into()),
            ..Default::default()
        })
        .to_json_bytes()
        .unwrap();
        let mut frame_str = String::from("\n");
        frame_str.push_str(std::str::from_utf8(&init_json).unwrap());
        ws_tx.send(Message::text(frame_str)).await.unwrap();
        let _ = ws_rx.next().await;
    });

    let cfg = WsConfig::new(format!("ws://{addr}")).with_basic_auth("alice", "pw");
    let session = connect_ws_interactive(cfg, |ch| async move {
        assert_eq!(ch.id, "cid42");
        assert_eq!(ch.prompt, "OTP code:");
        assert!(ch.echo);
        Some("991122".to_owned())
    })
    .await
    .expect("interactive X-Conversation connect_ws");

    let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
        .await
        .expect("init after X-Conversation");
    assert_eq!(client.server_info().host.as_deref(), Some("conv-host"));
    client.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn wss_self_signed_tls_respects_accept_invalid_certs_flag() {
    if std::process::Command::new("openssl")
        .arg("version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return;
    }

    let tmp = std::env::temp_dir().join(format!(
        "cockpit_tls_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    let cert_path = tmp.join("cert.pem");
    let key_path = tmp.join("key.pem");

    let status = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key_path.to_str().unwrap(),
            "-out",
            cert_path.to_str().unwrap(),
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());

    let certs = vec![CertificateDer::from_pem_file(&cert_path).unwrap()];
    let key = PrivateKeyDer::from_pem_file(&key_path).unwrap();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let server_cfg = std::sync::Arc::new(
        rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .unwrap(),
    );
    let acceptor = TlsAcceptor::from(server_cfg);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let server_task = tokio::spawn(async move {
        // First connection: strict client fails TLS handshake
        if let Ok((tcp1, _)) = listener.accept().await {
            let _ = acceptor.accept(tcp1).await;
        }
        // Second connection: insecure opt-in succeeds
        let (tcp2, _) = listener.accept().await.unwrap();
        let tls2 = acceptor.accept(tcp2).await.unwrap();
        let ws = accept_hdr_async(tls2, |_req: &Request, mut resp: Response| {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "cockpit1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();
        let (mut ws_tx, mut ws_rx) = ws.split();
        let _ = ws_rx.next().await;
        let init_json = ControlMessage::Init(ServerInfo {
            version: 1,
            host: Some("tls-host".into()),
            ..Default::default()
        })
        .to_json_bytes()
        .unwrap();
        let mut s = String::from("\n");
        s.push_str(std::str::from_utf8(&init_json).unwrap());
        ws_tx.send(Message::text(s)).await.unwrap();
        let _ = ws_rx.next().await;
    });

    // Strict mode must reject the self-signed certificate.
    let strict_res = connect_ws(WsConfig::new(format!("wss://localhost:{port}"))).await;
    assert!(
        strict_res.is_err(),
        "strict TLS should reject self-signed cert"
    );

    // Opt-in accept_invalid_certs = true must succeed.
    let session =
        connect_ws(WsConfig::new(format!("wss://localhost:{port}")).accept_invalid_certs(true))
            .await
            .expect("accept_invalid_certs should allow self-signed cert");
    let client = CockpitClient::connect(session.tx, session.rx, InitOptions::default())
        .await
        .expect("init over self-signed wss");
    assert_eq!(client.server_info().host.as_deref(), Some("tls-host"));

    client.shutdown().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}
