use std::future::Future;
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::Bytes;
use cockpit_proto::{CockpitCodec, ControlMessage, Frame};
use futures_util::{SinkExt, StreamExt};
use http::HeaderValue;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as RustlsError, RootCertStore, SignatureScheme,
};
use serde_json::{Map, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tokio_tungstenite::{Connector, connect_async_tls_with_config};
use tracing::{debug, trace, warn};
use url::Url;

use crate::CockpitSession;
use crate::error::TransportError;

static INSTALL_CRYPTO: Once = Once::new();

fn ensure_rustls_provider() {
    INSTALL_CRYPTO.call_once(|| {
        if CryptoProvider::get_default().is_none() {
            let _ = aws_lc_rs::default_provider().install_default();
        }
    });
}

/// Interactive challenge emitted by `cockpit-ws` `/cockpit/login` (`WWW-Authenticate: X-Conversation`).
#[derive(Debug, Clone)]
pub struct ConversationChallenge {
    pub id: String,
    pub prompt: String,
    pub echo: bool,
    pub message: Option<String>,
    pub host_key: Option<String>,
}

/// Configuration for connecting to Cockpit's WebSocket endpoint (`ws://` or `wss://`).
#[derive(Debug, Clone)]
pub struct WsConfig {
    /// Target URL (`wss://host:9090`, `ws://host/cockpit/socket`, etc.).
    pub url: String,
    /// Optional username for HTTP Basic authentication.
    pub username: Option<String>,
    /// Optional password for HTTP Basic authentication.
    pub password: Option<String>,
    /// Accept self-signed or otherwise untrusted TLS certificates (common on port `9090`).
    pub accept_invalid_certs: bool,
    /// Optional explicit `Origin` header (defaults to the normalized `http(s)://host:port`).
    pub origin: Option<String>,
    /// Optional `X-Superuser` hint during `/cockpit/login` (e.g. `"any"` or `"none"`).
    pub superuser: Option<String>,
    /// Interval for sending WebSocket protocol keepalive `Ping` frames (`None` disables keepalive).
    pub keepalive_interval: Option<Duration>,
    /// Maximum time without any incoming WebSocket frame/`Pong` before closing (`None` disables timeout).
    pub keepalive_timeout: Option<Duration>,
}

impl WsConfig {
    /// Creates a [`WsConfig`] targeting `url` with strict TLS verification and 30s/90s keepalive.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            username: None,
            password: None,
            accept_invalid_certs: false,
            origin: None,
            superuser: None,
            keepalive_interval: Some(Duration::from_secs(30)),
            keepalive_timeout: Some(Duration::from_secs(90)),
        }
    }

    /// Sets username and password for HTTP Basic authentication.
    pub fn with_basic_auth(
        mut self,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        self.username = Some(username.into());
        self.password = Some(password.into());
        self
    }

    /// Opts in to accepting self-signed TLS certificates.
    pub fn accept_invalid_certs(mut self, accept: bool) -> Self {
        self.accept_invalid_certs = accept;
        self
    }

    /// Configures WebSocket keepalive ping interval and liveness timeout.
    pub fn with_keepalive(
        mut self,
        interval: Option<Duration>,
        timeout: Option<Duration>,
    ) -> Self {
        self.keepalive_interval = interval;
        self.keepalive_timeout = timeout;
        self
    }
}

#[derive(Debug)]
struct ParsedWsEndpoint {
    ws_url: Url,
    is_tls: bool,
    host: String,
    port: u16,
    host_header: String,
    origin: String,
    login_path: String,
}

fn parse_endpoint(config: &WsConfig) -> Result<ParsedWsEndpoint, TransportError> {
    let mut parsed = Url::parse(config.url.trim()).map_err(|e| TransportError::InvalidUrl {
        url: config.url.clone(),
        reason: e.to_string(),
    })?;

    match parsed.scheme() {
        "ws" | "wss" => {}
        "http" => {
            let _ = parsed.set_scheme("ws");
        }
        "https" => {
            let _ = parsed.set_scheme("wss");
        }
        other => {
            return Err(TransportError::InvalidUrl {
                url: config.url.clone(),
                reason: format!("unsupported URL scheme `{other}`"),
            });
        }
    }

    let is_tls = parsed.scheme() == "wss";
    let host = parsed
        .host_str()
        .ok_or_else(|| TransportError::InvalidUrl {
            url: config.url.clone(),
            reason: "missing host".into(),
        })?
        .to_owned();
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| TransportError::InvalidUrl {
            url: config.url.clone(),
            reason: "missing port".into(),
        })?;

    let path = parsed.path().to_owned();
    if matches!(path.as_str(), "" | "/" | "/cockpit" | "/cockpit/") {
        parsed.set_path("/cockpit/socket");
    }

    let login_path = if let Some(prefix) = parsed.path().strip_suffix("/socket") {
        format!("{prefix}/login")
    } else {
        "/cockpit/login".to_owned()
    };

    let host_header = match parsed.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.clone(),
    };
    let origin = config.origin.clone().unwrap_or_else(|| {
        let http_scheme = if is_tls { "https" } else { "http" };
        format!("{http_scheme}://{host_header}")
    });

    Ok(ParsedWsEndpoint {
        ws_url: parsed,
        is_tls,
        host,
        port,
        host_header,
        origin,
        login_path,
    })
}

/// Connects to a Cockpit WebSocket endpoint (`/cockpit/socket`) without interactive
/// `X-Conversation` prompts.
pub async fn connect_ws(config: WsConfig) -> Result<CockpitSession, TransportError> {
    connect_ws_interactive(config, |_| async { None }).await
}

/// Connects to a Cockpit WebSocket endpoint (`/cockpit/socket`), handling HTTP Basic auth,
/// `/cockpit/login` session cookie exchange (including `X-Conversation` challenges),
/// `rustls` TLS (`accept_invalid_certs`), and WebSocket keepalive watchdog.
///
/// Incoming and outgoing WebSocket messages are normalized zero-copy through [`CockpitCodec`].
pub async fn connect_ws_interactive<F, Fut>(
    config: WsConfig,
    mut on_conversation: F,
) -> Result<CockpitSession, TransportError>
where
    F: FnMut(ConversationChallenge) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let endpoint = parse_endpoint(&config)?;
    let tls_config = build_rustls_config(config.accept_invalid_certs)?;

    let basic_header = match (&config.username, &config.password) {
        (Some(user), Some(pass)) => {
            let encoded = BASE64.encode(format!("{user}:{pass}"));
            Some(format!("Basic {encoded}"))
        }
        (Some(user), None) => {
            let encoded = BASE64.encode(format!("{user}:"));
            Some(format!("Basic {encoded}"))
        }
        _ => None,
    };

    let mut cookie_header: Option<String> = None;
    if let Some(auth) = &basic_header {
        cookie_header = exchange_login_cookie(
            &endpoint,
            Arc::clone(&tls_config),
            auth,
            config.superuser.as_deref(),
            &mut on_conversation,
        )
        .await?;
    }

    let mut req = endpoint.ws_url.as_str().into_client_request()?;
    {
        let headers = req.headers_mut();
        headers.insert(
            http::header::ORIGIN,
            HeaderValue::from_str(&endpoint.origin).map_err(http::Error::from)?,
        );
        headers.insert(
            "Sec-WebSocket-Protocol",
            HeaderValue::from_static("cockpit1"),
        );
        if let Some(auth) = &basic_header {
            headers.insert(
                http::header::AUTHORIZATION,
                HeaderValue::from_str(auth).map_err(http::Error::from)?,
            );
        }
        if let Some(cookie) = &cookie_header {
            headers.insert(
                http::header::COOKIE,
                HeaderValue::from_str(cookie).map_err(http::Error::from)?,
            );
        }
    }

    let connector = if endpoint.is_tls {
        Connector::Rustls(tls_config)
    } else {
        Connector::Plain
    };

    let (ws_stream, _resp) = connect_async_tls_with_config(req, None, false, Some(connector))
        .await
        .map_err(TransportError::WebSocket)?;

    let (mut ws_sink, mut ws_source) = ws_stream.split();
    let (tx, mut out_rx) = mpsc::channel::<Frame>(256);
    let (in_tx, rx) = mpsc::channel::<Frame>(256);
    let (keepalive_tx, mut keepalive_rx) = mpsc::channel::<Message>(8);

    let writer_handle = tokio::spawn(async move {
        let mut codec = CockpitCodec::new();
        loop {
            let msg = tokio::select! {
                biased;
                ka = keepalive_rx.recv() => match ka {
                    Some(m) => m,
                    None => continue,
                },
                frame = out_rx.recv() => match frame {
                    Some(frame) => {
                        let ws_bytes = match codec.encode_ws_frame(frame) {
                            Ok(b) => b,
                            Err(err) => {
                                warn!(%err, "failed to encode outgoing WS frame");
                                continue;
                            }
                        };
                        match Utf8Bytes::try_from(ws_bytes.clone()) {
                            Ok(u) => Message::Text(u),
                            Err(_) => Message::Binary(ws_bytes),
                        }
                    }
                    None => break,
                },
            };
            if let Err(err) = ws_sink.send(msg).await {
                debug!(%err, "ws write error");
                break;
            }
        }
        let _ = ws_sink.close().await;
    });

    let keepalive_interval = config.keepalive_interval;
    let keepalive_timeout = config.keepalive_timeout;

    tokio::spawn(async move {
        let mut codec = CockpitCodec::new();
        let mut last_rx = Instant::now();
        let mut ping_ticker = keepalive_interval.map(|d| {
            let mut intv = tokio::time::interval_at(tokio::time::Instant::now() + d, d);
            intv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            intv
        });

        loop {
            let next = if let Some(ticker) = ping_ticker.as_mut() {
                tokio::select! {
                    biased;
                    _ = in_tx.closed() => break,
                    _ = ticker.tick() => {
                        if let Some(timeout) = keepalive_timeout
                            && last_rx.elapsed() > timeout
                        {
                            let ctrl = ControlMessage::Close {
                                channel: None,
                                problem: Some("timeout".into()),
                                message: Some("WebSocket keepalive timed out".into()),
                                extra: Map::new(),
                            };
                            if let Ok(bytes) = ctrl.to_json_bytes() {
                                let _ = in_tx.send(Frame::control(bytes)).await;
                            }
                            break;
                        }
                        let _ = keepalive_tx.try_send(Message::Ping(Bytes::from_static(b"cockpit")));
                        continue;
                    }
                    msg = ws_source.next() => match msg {
                        Some(m) => m,
                        None => break,
                    },
                }
            } else {
                tokio::select! {
                    biased;
                    _ = in_tx.closed() => break,
                    msg = ws_source.next() => match msg {
                        Some(m) => m,
                        None => break,
                    },
                }
            };

            match next {
                Ok(Message::Text(text)) => {
                    last_rx = Instant::now();
                    match codec.decode_ws_bytes(Bytes::from(text)) {
                        Ok(frame) => {
                            trace!(channel = %frame.channel, len = frame.payload.len(), "ws recv text frame");
                            if in_tx.send(frame).await.is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            warn!(%err, "invalid cockpit ws text frame");
                        }
                    }
                }
                Ok(Message::Binary(bin)) => {
                    last_rx = Instant::now();
                    match codec.decode_ws_bytes(bin) {
                        Ok(frame) => {
                            trace!(channel = %frame.channel, len = frame.payload.len(), "ws recv bin frame");
                            if in_tx.send(frame).await.is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            warn!(%err, "invalid cockpit ws binary frame");
                        }
                    }
                }
                Ok(Message::Pong(_)) => {
                    last_rx = Instant::now();
                }
                Ok(Message::Ping(data)) => {
                    last_rx = Instant::now();
                    let _ = keepalive_tx.try_send(Message::Pong(data));
                }
                Ok(Message::Close(close_frame)) => {
                    if let Some(cf) = close_frame
                        && !cf.reason.is_empty()
                    {
                        let ctrl = ControlMessage::Close {
                            channel: None,
                            problem: Some(cf.reason.to_string()),
                            message: None,
                            extra: Map::new(),
                        };
                        if let Ok(bytes) = ctrl.to_json_bytes() {
                            let _ = in_tx.send(Frame::control(bytes)).await;
                        }
                    }
                    break;
                }
                Ok(Message::Frame(_)) => {}
                Err(err) => {
                    debug!(%err, "ws read error");
                    let ctrl = ControlMessage::Close {
                        channel: None,
                        problem: Some("disconnected".into()),
                        message: Some(err.to_string()),
                        extra: Map::new(),
                    };
                    if let Ok(bytes) = ctrl.to_json_bytes() {
                        let _ = in_tx.send(Frame::control(bytes)).await;
                    }
                    break;
                }
            }
        }
        drop(in_tx);
        writer_handle.abort();
    });

    Ok(CockpitSession { tx, rx })
}

struct HttpLoginResponse {
    status_code: u16,
    status_reason: String,
    cookies: Vec<String>,
    www_authenticate: Option<String>,
    body: Vec<u8>,
}

async fn exchange_login_cookie<F, Fut>(
    endpoint: &ParsedWsEndpoint,
    tls_config: Arc<ClientConfig>,
    initial_auth: &str,
    superuser: Option<&str>,
    on_conversation: &mut F,
) -> Result<Option<String>, TransportError>
where
    F: FnMut(ConversationChallenge) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let mut auth_header = initial_auth.to_owned();

    for _round in 0..4 {
        let resp = send_login_request(
            endpoint,
            Arc::clone(&tls_config),
            &auth_header,
            superuser,
        )
        .await?;

        match resp.status_code {
            200 => {
                return Ok((!resp.cookies.is_empty()).then(|| resp.cookies.join("; ")));
            }
            401 => {
                if let Some(www) = resp.www_authenticate.as_deref()
                    && let Some(challenge) = parse_x_conversation(www, &resp.body)
                {
                    if let Some(reply) = on_conversation(challenge.clone()).await {
                        let b64_reply = BASE64.encode(reply.as_bytes());
                        auth_header = format!("X-Conversation {} {}", challenge.id, b64_reply);
                        continue;
                    }
                    return Err(TransportError::AuthFailed(format!(
                        "interactive prompt required: {}",
                        challenge.prompt
                    )));
                }
                let detail = extract_error_detail(&resp.body, &resp.status_reason);
                return Err(TransportError::AuthFailed(format!(
                    "HTTP 401 ({detail})"
                )));
            }
            403 => {
                let detail = extract_error_detail(&resp.body, &resp.status_reason);
                return Err(TransportError::AuthFailed(format!(
                    "HTTP 403 ({detail})"
                )));
            }
            // Fallback for non-cockpit-ws proxies/servers that don't expose `/cockpit/login`
            // and expect `Authorization: Basic` directly on `/cockpit/socket`.
            404 => return Ok(None),
            other => {
                debug!(
                    status = other,
                    reason = %resp.status_reason,
                    "unexpected /cockpit/login status; falling back to direct WS upgrade"
                );
                return Ok(None);
            }
        }
    }

    Err(TransportError::AuthFailed(
        "too many X-Conversation rounds".into(),
    ))
}

async fn send_login_request(
    endpoint: &ParsedWsEndpoint,
    tls_config: Arc<ClientConfig>,
    auth_header: &str,
    superuser: Option<&str>,
) -> Result<HttpLoginResponse, TransportError> {
    let tcp = tokio::time::timeout(
        Duration::from_secs(15),
        TcpStream::connect((endpoint.host.as_str(), endpoint.port)),
    )
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "TCP connect timed out"))??;
    let mut request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAuthorization: {}\r\nConnection: close\r\n",
        endpoint.login_path, endpoint.host_header, auth_header
    );
    if let Some(su) = superuser {
        request.push_str(&format!("X-Superuser: {su}\r\n"));
    }
    request.push_str("\r\n");

    let raw_resp = if endpoint.is_tls {
        let server_name = ServerName::try_from(endpoint.host.clone())
            .map_err(|e| TransportError::TlsConfig(e.to_string()))?;
        let connector = TlsConnector::from(tls_config);
        let mut tls = tokio::time::timeout(
            Duration::from_secs(15),
            connector.connect(server_name, tcp),
        )
        .await
        .map_err(|_| TransportError::TlsConfig("TLS handshake timed out".into()))?
        .map_err(|e| TransportError::TlsConfig(e.to_string()))?;
        tls.write_all(request.as_bytes()).await?;
        tls.flush().await?;
        tokio::time::timeout(Duration::from_secs(15), read_http_response(&mut tls))
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "HTTP login response timed out")
            })??
    } else {
        let mut tcp = tcp;
        tcp.write_all(request.as_bytes()).await?;
        tcp.flush().await?;
        tokio::time::timeout(Duration::from_secs(15), read_http_response(&mut tcp))
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "HTTP login response timed out")
            })??
    };

    Ok(parse_http_login_response(&raw_resp))
}

fn parse_http_login_response(raw: &[u8]) -> HttpLoginResponse {
    let split_pos = raw.windows(4).position(|w| w == b"\r\n\r\n");
    let (head_bytes, body_bytes) = match split_pos {
        Some(idx) => (&raw[..idx], &raw[idx + 4..]),
        None => (raw, &[][..]),
    };

    let head_str = String::from_utf8_lossy(head_bytes);
    let mut lines = head_str.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let status_reason = status_line
        .splitn(3, ' ')
        .nth(2)
        .unwrap_or("")
        .trim()
        .to_owned();

    let mut cookies = Vec::new();
    let mut www_authenticate = None;
    let mut is_chunked = false;

    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let key = name.trim();
            let val = val.trim();
            if key.eq_ignore_ascii_case("set-cookie") {
                if let Some(kv) = val.split(';').next() {
                    cookies.push(kv.trim().to_owned());
                }
            } else if key.eq_ignore_ascii_case("www-authenticate") {
                www_authenticate = Some(val.to_owned());
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    let body = if is_chunked {
        decode_chunked_body(body_bytes)
    } else {
        body_bytes.to_vec()
    };

    HttpLoginResponse {
        status_code,
        status_reason,
        cookies,
        www_authenticate,
        body,
    }
}

fn decode_chunked_body(mut raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(nl) = raw.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(&raw[..nl]);
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex_part, 16) else {
            break;
        };
        raw = &raw[nl + 2..];
        if len == 0 || raw.len() < len {
            break;
        }
        out.extend_from_slice(&raw[..len]);
        raw = &raw[len..];
        if raw.starts_with(b"\r\n") {
            raw = &raw[2..];
        }
    }
    out
}

fn parse_x_conversation(www_auth: &str, body: &[u8]) -> Option<ConversationChallenge> {
    let mut parts = www_auth.split_whitespace();
    let scheme = parts.next()?;
    if !scheme.eq_ignore_ascii_case("x-conversation") {
        return None;
    }
    let id = parts.next()?.to_owned();
    let prompt_b64 = parts.next()?;
    let prompt_bytes = BASE64.decode(prompt_b64).ok()?;
    let prompt = String::from_utf8_lossy(&prompt_bytes).into_owned();

    let json_body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let echo = json_body
        .get("echo")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let message = json_body
        .get("error")
        .or_else(|| json_body.get("message"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let host_key = json_body
        .get("host-key")
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(ConversationChallenge {
        id,
        prompt,
        echo,
        message,
        host_key,
    })
}

fn extract_error_detail(body: &[u8], fallback_reason: &str) -> String {
    if let Ok(val) = serde_json::from_slice::<Value>(body) {
        if let Some(msg) = val.get("message").and_then(Value::as_str)
            && !msg.is_empty()
        {
            return msg.to_owned();
        }
        if let Some(prob) = val.get("problem").and_then(Value::as_str)
            && !prob.is_empty()
        {
            return prob.to_owned();
        }
    }
    if !fallback_reason.is_empty() {
        fallback_reason.to_owned()
    } else {
        "Authentication failed".to_owned()
    }
}

async fn read_http_response<S: AsyncReadExt + Unpin>(
    stream: &mut S,
) -> Result<Vec<u8>, std::io::Error> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() >= 65536 || http_response_complete(&buf) {
            break;
        }
    }
    Ok(buf)
}

fn http_response_complete(buf: &[u8]) -> bool {
    let Some(split_pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head_str = String::from_utf8_lossy(&buf[..split_pos]);
    let body = &buf[split_pos + 4..];

    let mut content_len: Option<usize> = None;
    let mut is_chunked = false;
    for line in head_str.split("\r\n").skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().ok();
            } else if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    if let Some(len) = content_len {
        return body.len() >= len;
    }
    if is_chunked {
        return body.starts_with(b"0\r\n\r\n") || body.windows(5).any(|w| w == b"\r\n0\r\n");
    }
    false
}

fn build_rustls_config(accept_invalid_certs: bool) -> Result<Arc<ClientConfig>, TransportError> {
    ensure_rustls_provider();

    if accept_invalid_certs {
        let config = ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoCertificateVerification::new()))
            .with_no_client_auth();
        return Ok(Arc::new(config));
    }

    let mut roots = RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for cert in native.certs {
        let _ = roots.add(cert);
    }
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

#[derive(Debug)]
struct NoCertificateVerification {
    supported: rustls::crypto::WebPkiSupportedAlgorithms,
}

impl NoCertificateVerification {
    fn new() -> Self {
        Self {
            supported: aws_lc_rs::default_provider().signature_verification_algorithms,
        }
    }
}

impl ServerCertVerifier for NoCertificateVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls12_signature(message, cert, dss, &self.supported)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls13_signature(message, cert, dss, &self.supported)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported.supported_schemes()
    }
}
