use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use cockpit_proto::{
    ChannelEvent, CockpitClient, CockpitCodec, ControlMessage, FsOpenOptions, ServerInfo,
    fetch_package_resource, fs_read,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tracing::warn;

/// JavaScript bridge injected into a sandboxed `wry` WebView so standard Cockpit
/// HTML/JS plugins communicating via `window.parent.postMessage` (`cockpit1:` protocol)
/// can talk directly to a [`cockpit_proto::CockpitClient`] / `CockpitSession`.
pub const COCKPIT_IFRAME_BRIDGE_JS: &str = r#"
(function() {
  if (window.__cockpitEguiBridgeInstalled) return;
  window.__cockpitEguiBridgeInstalled = true;
  if (!window.name || !window.name.startsWith('cockpit1:')) {
    window.name = 'cockpit1:host';
  }
  window.addEventListener('message', function(ev) {
    if (window.ipc && typeof window.ipc.postMessage === 'function') {
      window.ipc.postMessage(typeof ev.data === 'string' ? ev.data : '');
    }
  });
})();
"#;

const FALLBACK_BRANDING_CSS: &str = r#"
:root:where(.pf-v6-theme-dark) {
  --pf-t--global--dark--color--brand--300: #3bc4b6;
  --pf-t--global--dark--background--color--100: #121617;
  --pf-t--global--dark--background--color--200: #1a1f22;
  --pf-t--global--dark--background--color--300: #232a2e;
}
"#;

/// Localhost HTTP + WebSocket loopback proxy serving remote Cockpit packages (`http-stream1`
/// `internal: "packages"`) and relaying `/cockpit/socket` channels over an existing [`CockpitClient`].
pub struct PluginProxyHandle {
    pub base_url: String,
    pub token: String,
    task: JoinHandle<()>,
}

static PROXY_TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

fn generate_proxy_token(port: u16) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = PROXY_TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(port.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(32);
    for b in &digest[..16] {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Returns `true` when `path` carries the active `/p/<token>/` session prefix.
pub fn proxy_request_authorized(path: &str, token: &str) -> bool {
    !token.is_empty() && path.starts_with(&format!("/p/{token}/"))
}

/// Returns `true` when `origin` is absent or matches `http://<expected_authority>`.
pub fn proxy_origin_allowed(origin: Option<&str>, expected_authority: &str) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    origin.trim() == format!("http://{expected_authority}")
}

fn strip_proxy_prefix<'a>(path: &'a str, token: &str) -> Option<&'a str> {
    if !proxy_request_authorized(path, token) {
        return None;
    }
    Some(&path[3 + token.len()..])
}

impl Drop for PluginProxyHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Normalizes browser-facing Cockpit URLs (e.g. `/cockpit/@localhost/processes/index.html`)
/// into the package path expected by `cockpit-bridge`'s `http-stream1` (`internal: "packages"`).
pub fn normalize_package_path(path_only: &str) -> String {
    let mut p = path_only;
    if let Some(rest) = p.strip_prefix("/cockpit")
        && (rest.is_empty() || rest.starts_with('/'))
    {
        p = if rest.is_empty() { "/" } else { rest };
    }
    if let Some(rest) = p.strip_prefix("/@").or_else(|| p.strip_prefix("/+")) {
        if let Some((_, tail)) = rest.split_once('/') {
            return format!("/{tail}");
        }
        return "/".to_owned();
    }
    if p.is_empty() {
        "/".to_owned()
    } else {
        p.to_owned()
    }
}

/// Starts a loopback HTTP + WebSocket server bound to `127.0.0.1:0` backed by `client`.
pub async fn start_plugin_proxy(client: CockpitClient) -> Result<PluginProxyHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("failed to bind plugin proxy: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("failed to read plugin proxy address: {e}"))?;
    let token = generate_proxy_token(addr.port());
    let base_url = format!("http://{addr}/p/{token}");
    let host_header = addr.to_string();
    let handle_token = token.clone();

    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let c = client.clone();
            let hh = host_header.clone();
            let tok = token.clone();
            tokio::spawn(async move {
                if let Err(err) = serve_proxy_socket_or_http(stream, c, hh, tok).await {
                    warn!(%err, "plugin proxy error");
                }
            });
        }
    });

    Ok(PluginProxyHandle {
        base_url,
        token: handle_token,
        task,
    })
}

/// Peeks the HTTP request line/headers before deciding between WebSocket upgrade and static HTTP fetch.
pub async fn serve_proxy_socket_or_http(
    stream: TcpStream,
    client: CockpitClient,
    host_header: String,
    token: String,
) -> Result<(), String> {
    let mut peek_buf = vec![0u8; 8192];
    let n = stream
        .peek(&mut peek_buf)
        .await
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(());
    }
    let head = String::from_utf8_lossy(&peek_buf[..n]);
    let mut lines = head.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let raw_target = req_line.split_whitespace().nth(1).unwrap_or("/");
    let path_only = raw_target.split('?').next().unwrap_or("/").to_owned();

    let mut is_ws_upgrade = false;
    let mut origin: Option<String> = None;
    let mut req_headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("upgrade") && val.eq_ignore_ascii_case("websocket") {
                is_ws_upgrade = true;
            }
            if key.eq_ignore_ascii_case("origin") {
                origin = Some(val.to_owned());
            } else if key.eq_ignore_ascii_case("accept-language") {
                req_headers.insert("Accept-Language".to_owned(), val.to_owned());
            } else if key.eq_ignore_ascii_case("accept-encoding") {
                req_headers.insert("Accept-Encoding".to_owned(), val.to_owned());
            } else if key.eq_ignore_ascii_case("host") {
                req_headers.insert("Host".to_owned(), val.to_owned());
            }
        }
    }

    let Some(inner_path) = strip_proxy_prefix(&path_only, &token) else {
        if is_ws_upgrade {
            drop(stream);
            return Ok(());
        }
        return reject_forbidden_http(stream).await;
    };

    if is_ws_upgrade && inner_path.ends_with("/socket") {
        if !proxy_origin_allowed(origin.as_deref(), &host_header) {
            drop(stream);
            return Ok(());
        }
        relay_plugin_websocket(stream, client, host_header).await
    } else {
        if !proxy_origin_allowed(origin.as_deref(), &host_header) {
            return reject_forbidden_http(stream).await;
        }
        serve_package_http(stream, client, inner_path, req_headers, &host_header).await
    }
}

async fn consume_http_request_head(stream: &mut TcpStream) -> Result<bool, String> {
    let mut req_buf = vec![0u8; 8192];
    let mut total = 0usize;
    loop {
        if total >= req_buf.len() {
            break;
        }
        let n = stream
            .read(&mut req_buf[total..])
            .await
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(false);
        }
        total += n;
        if req_buf[..total].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    Ok(true)
}

async fn reject_forbidden_http(mut stream: TcpStream) -> Result<(), String> {
    if !consume_http_request_head(&mut stream).await? {
        return Ok(());
    }
    write_http_response(
        &mut stream,
        403,
        "Forbidden",
        "text/plain; charset=utf-8",
        b"Forbidden",
    )
    .await
}

async fn serve_package_http(
    mut stream: TcpStream,
    client: CockpitClient,
    path_only: &str,
    mut headers: BTreeMap<String, String>,
    host_header: &str,
) -> Result<(), String> {
    if !consume_http_request_head(&mut stream).await? {
        return Ok(());
    }

    let pkg_path = normalize_package_path(path_only);

    // Handle Cockpit `/cockpit/static/*` / `/static/*` branding assets served by cockpit-ws in production.
    if let Some(asset) = pkg_path.strip_prefix("/static/")
        && !asset.contains("..")
    {
        let remote_path = format!("/etc/cockpit/branding/{asset}");
        if let Ok(file) = fs_read(&client, &remote_path, FsOpenOptions::default()).await {
            let ctype = guess_content_type(asset);
            return write_http_response(&mut stream, 200, "OK", ctype, &file.data).await;
        }
        if asset == "branding.css" {
            return write_http_response(
                &mut stream,
                200,
                "OK",
                "text/css; charset=utf-8",
                FALLBACK_BRANDING_CSS.as_bytes(),
            )
            .await;
        }
    }

    headers
        .entry("Host".to_owned())
        .or_insert_with(|| host_header.to_owned());
    headers.insert("X-Forwarded-Proto".to_owned(), "http".to_owned());
    headers.insert("X-Forwarded-Host".to_owned(), host_header.to_owned());

    match fetch_package_resource(&client, &pkg_path, headers).await {
        Ok(resp) => {
            let mut out = format!(
                "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                resp.status,
                resp.reason,
                resp.body.len()
            );
            for (k, v) in &resp.headers {
                if !k.eq_ignore_ascii_case("content-length")
                    && !k.eq_ignore_ascii_case("connection")
                {
                    out.push_str(&format!("{k}: {v}\r\n"));
                }
            }
            out.push_str("\r\n");
            stream
                .write_all(out.as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            stream
                .write_all(&resp.body)
                .await
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(err) => {
            let msg = format!("Cockpit package error ({pkg_path}): {err}");
            write_http_response(
                &mut stream,
                502,
                "Bad Gateway",
                "text/plain; charset=utf-8",
                msg.as_bytes(),
            )
            .await
        }
    }
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    stream.write_all(body).await.map_err(|e| e.to_string())?;
    Ok(())
}

fn guess_content_type(name: &str) -> &'static str {
    if name.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if name.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if name.ends_with(".svg") {
        "image/svg+xml"
    } else if name.ends_with(".png") {
        "image/png"
    } else if name.ends_with(".ico") {
        "image/x-icon"
    } else if name.ends_with(".ttf") {
        "font/ttf"
    } else if name.ends_with(".woff2") {
        "font/woff2"
    } else {
        "application/octet-stream"
    }
}

async fn relay_plugin_websocket(
    stream: TcpStream,
    client: CockpitClient,
    expected_authority: String,
) -> Result<(), String> {
    let ws = accept_hdr_async(stream, |req: &Request, mut resp: Response| {
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if !proxy_origin_allowed(origin, &expected_authority) {
            return Err(
                tokio_tungstenite::tungstenite::handshake::server::ErrorResponse::new(Some(
                    "Forbidden Origin".into(),
                )),
            );
        }
        if req.headers().get("sec-websocket-protocol").is_some() {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "cockpit1".parse().unwrap());
        }
        Ok(resp)
    })
    .await
    .map_err(|e| e.to_string())?;

    let (mut ws_tx, mut ws_rx) = ws.split();
    let (out_tx, mut out_rx) = mpsc::channel::<cockpit_proto::Frame>(128);

    // Send Cockpit `init` message matching upstream `cockpit-ws` shape.
    let mut init_extra = Map::new();
    if let Some(sys) = client.server_info().extra.get("system") {
        init_extra.insert("system".into(), sys.clone());
    }
    let init = ControlMessage::Init(ServerInfo {
        version: 1,
        host: client
            .server_info()
            .host
            .clone()
            .or_else(|| Some("localhost".into())),
        channel_seed: Some("px:".into()),
        os_release: client.server_info().os_release.clone(),
        packages: client.server_info().packages.clone(),
        capabilities: Value::Array(vec![
            Value::String("multi".into()),
            Value::String("binary".into()),
        ]),
        extra: init_extra,
        ..Default::default()
    });
    if let Ok(bytes) = init.to_json_bytes() {
        let _ = out_tx.send(cockpit_proto::Frame::control(bytes)).await;
    }

    let writer = tokio::spawn(async move {
        let mut codec = CockpitCodec::new();
        while let Some(frame) = out_rx.recv().await {
            let Ok(body) = codec.encode_ws_frame(frame) else {
                continue;
            };
            let msg = match Utf8Bytes::try_from(body.clone()) {
                Ok(u) => Message::Text(u),
                Err(_) => Message::Binary(body),
            };
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    enum ProxyChannelMsg {
        Data(Bytes),
        Options(Map<String, Value>),
        Done,
        Close,
    }

    let mut codec = CockpitCodec::new();
    let mut open_channels: HashMap<String, mpsc::Sender<ProxyChannelMsg>> = HashMap::new();

    while let Some(Ok(msg)) = ws_rx.next().await {
        let raw_bytes = match msg {
            Message::Text(t) => Bytes::from(t),
            Message::Binary(b) => b,
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(frame) = codec.decode_ws_bytes(raw_bytes) else {
            continue;
        };
        if frame.is_control() {
            let Ok(ctrl) = ControlMessage::from_json_bytes(&frame.payload) else {
                continue;
            };
            match ctrl {
                ControlMessage::Init(_) => {}
                ControlMessage::Ping {
                    channel: None,
                    extra,
                } => {
                    if let Ok(b) = (ControlMessage::Pong {
                        channel: None,
                        extra,
                    })
                    .to_json_bytes()
                    {
                        let _ = out_tx.send(cockpit_proto::Frame::control(b)).await;
                    }
                }
                ControlMessage::Open {
                    channel,
                    payload,
                    options,
                } => {
                    let (ch_tx, mut ch_rx) = mpsc::channel::<ProxyChannelMsg>(128);
                    open_channels.insert(channel.clone(), ch_tx);
                    let c = client.clone();
                    let ws_out = out_tx.clone();
                    tokio::spawn(async move {
                        match c.open_raw_channel(&payload, options).await {
                            Ok((mut raw, ready_info)) => {
                                if let Ok(b) = (ControlMessage::Ready {
                                    channel: channel.clone(),
                                    extra: ready_info,
                                })
                                .to_json_bytes()
                                {
                                    let _ = ws_out.send(cockpit_proto::Frame::control(b)).await;
                                }
                                loop {
                                    tokio::select! {
                                        cmd = ch_rx.recv() => match cmd {
                                            Some(ProxyChannelMsg::Data(d)) => {
                                                if raw.send_data(d).await.is_err() { break; }
                                            }
                                            Some(ProxyChannelMsg::Options(opts)) => {
                                                let _ = raw.send_options(opts).await;
                                            }
                                            Some(ProxyChannelMsg::Done) => {
                                                let _ = raw.send_done().await;
                                            }
                                            Some(ProxyChannelMsg::Close) | None => {
                                                let _ = raw.close().await;
                                                break;
                                            }
                                        },
                                        ev = raw.recv() => match ev {
                                            Some(ChannelEvent::Data(d)) => {
                                                if ws_out.send(cockpit_proto::Frame::channel(channel.clone(), d)).await.is_err() {
                                                    break;
                                                }
                                            }
                                            Some(ChannelEvent::Done(extra)) => {
                                                if let Ok(b) = (ControlMessage::Done { channel: channel.clone(), extra }).to_json_bytes() {
                                                    let _ = ws_out.send(cockpit_proto::Frame::control(b)).await;
                                                }
                                            }
                                            Some(ChannelEvent::Ack { bytes, extra }) => {
                                                if let Ok(b) = (ControlMessage::Ack { channel: channel.clone(), bytes, extra }).to_json_bytes() {
                                                    let _ = ws_out.send(cockpit_proto::Frame::control(b)).await;
                                                }
                                            }
                                            Some(ChannelEvent::Close { problem, message, extra }) => {
                                                if let Ok(b) = (ControlMessage::Close { channel: Some(channel.clone()), problem, message, extra }).to_json_bytes() {
                                                    let _ = ws_out.send(cockpit_proto::Frame::control(b)).await;
                                                }
                                                break;
                                            }
                                            None => break,
                                            _ => {}
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                if let Ok(b) = (ControlMessage::Close {
                                    channel: Some(channel),
                                    problem: Some("not-supported".into()),
                                    message: Some(err.to_string()),
                                    extra: Map::new(),
                                })
                                .to_json_bytes()
                                {
                                    let _ = ws_out.send(cockpit_proto::Frame::control(b)).await;
                                }
                            }
                        }
                    });
                }
                ControlMessage::Options { channel, options } => {
                    if let Some(tx) = open_channels.get(&channel) {
                        let _ = tx.send(ProxyChannelMsg::Options(options)).await;
                    }
                }
                ControlMessage::Done { channel, .. } => {
                    if let Some(tx) = open_channels.get(&channel) {
                        let _ = tx.send(ProxyChannelMsg::Done).await;
                    }
                }
                ControlMessage::Close {
                    channel: Some(channel),
                    ..
                } => {
                    if let Some(tx) = open_channels.remove(&channel) {
                        let _ = tx.send(ProxyChannelMsg::Close).await;
                    }
                }
                _ => {}
            }
        } else if let Some(tx) = open_channels.get(&frame.channel) {
            let _ = tx.send(ProxyChannelMsg::Data(frame.payload)).await;
        }
    }

    drop(out_tx);
    writer.abort();
    Ok(())
}

/// Validates that a URL is safe to open in a plugin WebView (`http://` or `https://`).
pub fn validate_webview_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Ok(trimmed)
    } else {
        Err("Refusing to open non-HTTP(S) URL in WebView".to_owned())
    }
}

/// Runs a blocking native `wry` + `winit` sandboxed WebView window on the OS main thread.
#[cfg(feature = "webview")]
pub fn run_webview_window(title: &str, url: &str) -> Result<(), String> {
    let target_url = validate_webview_url(url)?.to_owned();
    let window_title = title.trim().to_owned();

    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
    ))]
    {
        gtk::init().map_err(|e| format!("failed to initialize GTK for WebView: {e}"))?;
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title(&window_title);
        window.set_default_size(1180, 780);
        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
        {
            use gtk::prelude::*;
            window.add(&vbox);
            window.connect_delete_event(|_, _| {
                gtk::main_quit();
                gtk::glib::Propagation::Proceed
            });
        }
        let _webview = {
            use wry::WebViewBuilderExtUnix;
            build_cockpit_webview(&target_url)
                .build_gtk(&vbox)
                .map_err(|e| format!("failed to create WebKitGTK webview: {e}"))?
        };
        {
            use gtk::prelude::*;
            window.show_all();
        }
        gtk::main();
        Ok(())
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        use winit::application::ApplicationHandler;
        use winit::dpi::LogicalSize;
        use winit::event::WindowEvent;
        use winit::event_loop::{ActiveEventLoop, EventLoop};
        use winit::window::{Window, WindowId};

        struct WebViewApp {
            title: String,
            url: String,
            window: Option<Window>,
            webview: Option<wry::WebView>,
            init_err: Option<String>,
        }

        impl ApplicationHandler for WebViewApp {
            fn resumed(&mut self, event_loop: &ActiveEventLoop) {
                if self.window.is_some() {
                    return;
                }
                let mut attrs = Window::default_attributes();
                attrs.title = self.title.clone();
                attrs.inner_size = Some(LogicalSize::new(1180.0_f64, 780.0_f64).into());
                let window = match event_loop.create_window(attrs) {
                    Ok(w) => w,
                    Err(e) => {
                        self.init_err = Some(format!("failed to create webview window: {e}"));
                        event_loop.exit();
                        return;
                    }
                };
                match build_cockpit_webview(&self.url).build(&window) {
                    Ok(wv) => {
                        self.window = Some(window);
                        self.webview = Some(wv);
                    }
                    Err(e) => {
                        self.init_err = Some(format!("failed to build native webview: {e}"));
                        event_loop.exit();
                    }
                }
            }

            fn window_event(
                &mut self,
                event_loop: &ActiveEventLoop,
                _window_id: WindowId,
                event: WindowEvent,
            ) {
                if matches!(event, WindowEvent::CloseRequested) {
                    self.webview = None;
                    self.window = None;
                    event_loop.exit();
                }
            }
        }

        let event_loop =
            EventLoop::new().map_err(|e| format!("failed to create winit event loop: {e}"))?;
        let mut app = WebViewApp {
            title: window_title,
            url: target_url,
            window: None,
            webview: None,
            init_err: None,
        };
        event_loop
            .run_app(&mut app)
            .map_err(|e| format!("webview event loop error: {e}"))?;
        if let Some(err) = app.init_err {
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(feature = "webview")]
fn build_cockpit_webview<'a>(url: &str) -> wry::WebViewBuilder<'a> {
    wry::WebViewBuilder::new()
        .with_url(url)
        .with_initialization_script(COCKPIT_IFRAME_BRIDGE_JS)
        .with_ipc_handler(|req| {
            tracing::debug!(body = %req.body(), "cockpit plugin webview IPC");
        })
        .with_new_window_req_handler(|target, _features| {
            let _ = crate::plugins::open_url_in_browser(&target, false);
            wry::NewWindowResponse::Deny
        })
}

/// Optional `wry` WebView host launched via `--webview-url` subprocess (main thread safe)
/// with automatic browser app-window fallback if spawning fails.
#[cfg(feature = "webview")]
pub fn spawn_plugin_webview(pkg: &str, url: &str) -> Result<(), String> {
    let target_url = validate_webview_url(url)?;
    let title = format!("Cockpit 360 — {pkg}");
    if let Ok(exe) = std::env::current_exe()
        && std::process::Command::new(exe)
            .args(["--webview-url", target_url, "--webview-title", &title])
            .stdin(std::process::Stdio::null())
            .spawn()
            .is_ok()
    {
        return Ok(());
    }
    crate::plugins::open_url_in_browser(target_url, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cockpit_host_prefixes_cleanly() {
        assert_eq!(
            normalize_package_path("/cockpit/@localhost/processes/index.html"),
            "/processes/index.html"
        );
        assert_eq!(
            normalize_package_path("/cockpit/@localhost/base1/cockpit.js"),
            "/base1/cockpit.js"
        );
        assert_eq!(
            normalize_package_path("/cockpit/static/branding.css"),
            "/static/branding.css"
        );
        assert_eq!(normalize_package_path("/manifests.json"), "/manifests.json");
    }

    #[test]
    fn validates_webview_urls_safely() {
        assert_eq!(
            validate_webview_url(" http://127.0.0.1:9090/cockpit ").unwrap(),
            "http://127.0.0.1:9090/cockpit"
        );
        assert!(validate_webview_url("https://localhost:9090").is_ok());
        assert!(validate_webview_url("javascript:alert(1)").is_err());
        assert!(validate_webview_url("file:///etc/passwd").is_err());
    }
}
