//! EbbTop agent discovery and pairing-code enrollment client.
//!
//! Wire types and error classification live in `ebbtop-core::pairing`; this
//! module only moves bytes:
//!
//! * [`discover_unicast`] sends the `EBBTOP-DISCOVER/1` UDP probe to one
//!   host and decodes the first valid reply. Private-source filtering is the
//!   agent's job (it ignores public sources), so the client simply decodes
//!   whatever answers via `decode_discovery_reply`.
//! * [`pair_with_agent`] performs one raw-TCP `POST /pair` exchange. The
//!   code travels in the JSON body, never a query string, and no error
//!   returned from here ever contains the code or a token: every failure is
//!   built through `PairError::from_status` / `from_transport`, which scrub
//!   with `scrub_pair_detail`.
//! * [`mint_pair_code`] asks a Cockpit host to run `ebbtop-agent --pair`
//!   over an exec channel and parses the printed code out of its stdout.

use std::time::Duration;

use ebbtop_core::pairing::{
    DISCOVERY_PORT, DISCOVERY_REQUEST, DiscoveredAgent, PAIR_PATH, PairError, PairRequest,
    PairResponse, SCAN_PROBE_GAP_MS, SCAN_PROBES, clean_pair_code, decode_discovery_reply,
    pair_response, pair_url, scrub_pair_detail,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::Instant;

/// Total unicast discovery window, including the final reply wait.
const DISCOVER_TOTAL_WINDOW: Duration = Duration::from_millis(1500);

/// Bound on one `/pair` exchange step (connect, write, read).
const PAIR_TIMEOUT: Duration = Duration::from_secs(5);

/// Bound on a `/pair` reply. The agent's reply is one small JSON object;
/// this is generous headroom for a proxy in between, not a download.
const MAX_PAIR_RESPONSE_BYTES: usize = 256 * 1024;

/// Probe one host for an EbbTop agent over UDP unicast.
///
/// Resolves `host` (a bare IP or hostname) at [`DISCOVERY_PORT`], binds an
/// ephemeral UDP socket (`0.0.0.0:0`, or `[::]:0` for an IPv6 target so the
/// families match), sends [`DISCOVERY_REQUEST`] three times 450 ms apart
/// inside a 1500 ms total window, and returns the first datagram that
/// [`decode_discovery_reply`] accepts, as a [`DiscoveredAgent`] built from
/// the datagram's source address. Anything else is ignored until the window
/// closes, in which case this returns `None`.
pub async fn discover_unicast(host: &str) -> Option<DiscoveredAgent> {
    let host = host.trim();
    if host.is_empty() {
        return None;
    }
    // `lookup_host` wants a `host:port` string; bracket IPv6 literals.
    let hostport = if host.starts_with('[') {
        format!("{host}:{DISCOVERY_PORT}")
    } else if host.contains(':') {
        format!("[{host}]:{DISCOVERY_PORT}")
    } else {
        format!("{host}:{DISCOVERY_PORT}")
    };
    let target = tokio::net::lookup_host(&hostport).await.ok()?.next()?;
    let bind = if target.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let socket = UdpSocket::bind(bind).await.ok()?;

    let start = Instant::now();
    let mut buf = vec![0u8; 2048];
    for probe in 0..SCAN_PROBES {
        socket.send_to(DISCOVERY_REQUEST, target).await.ok()?;
        let window_end = if probe + 1 == SCAN_PROBES {
            start + DISCOVER_TOTAL_WINDOW
        } else {
            start + Duration::from_millis(SCAN_PROBE_GAP_MS * (probe as u64 + 1))
        };
        loop {
            let now = Instant::now();
            if now >= window_end {
                break;
            }
            match tokio::time::timeout(window_end - now, socket.recv_from(&mut buf)).await {
                Ok(Ok((n, src))) => {
                    if let Some(reply) = decode_discovery_reply(&buf[..n]) {
                        return Some(DiscoveredAgent::from_reply(src.ip(), &reply));
                    }
                    // Not an ebbtop reply: keep waiting out this window.
                }
                Ok(Err(_)) => return None,
                Err(_) => break,
            }
        }
    }
    None
}

/// Exchange a six-digit pairing code for a credential at `base`.
///
/// `base` is any source address the UI already stored: a `ws://`/`wss://`
/// URL, an `http://`/`https://` URL, or a bare `host[:port]`. It is mapped
/// to the agent's `/pair` endpoint with [`pair_url`] (which drops any path
/// or query, so a stored token can never ride along), then called with a
/// plain-TCP HTTP/1.1 `POST` carrying `{"code":…,"label":…}` in the body.
///
/// Timeouts are 5 s for connect, write, and the whole read. The reply is
/// read by `Content-Length` or `Transfer-Encoding: chunked` (dechunked
/// simply, below) or, failing both, until the agent closes the connection
/// (`Connection: close` is sent). A 200 reply is parsed with
/// [`pair_response`]; any other status becomes
/// [`PairError::from_status`], and transport failures become
/// [`PairError::from_transport`]. The submitted code is cleaned with
/// [`clean_pair_code`] first, so a formatting typo never reaches the
/// network or spends one of the agent's five attempts.
///
/// `https://`/`wss://` bases are refused with a transport error: this is a
/// raw-TCP client with no TLS stack, and quietly speaking plaintext to a
/// TLS port would only produce a misleading failure.
pub async fn pair_with_agent(
    base: &str,
    code: &str,
    label: &str,
) -> Result<PairResponse, PairError> {
    let code = clean_pair_code(code).map_err(|e| PairError::bad_reply(&e))?;
    let (scheme, hostport, path) = pair_endpoint(base)?;
    if scheme == "https" {
        return Err(PairError::from_transport(
            "pairing over https/wss needs TLS, which this raw-TCP client does not do",
        ));
    }

    let request_body = PairRequest {
        code,
        label: (!label.trim().is_empty()).then(|| label.to_owned()),
    };
    let body = serde_json::to_string(&request_body)
        .map_err(|e| PairError::bad_reply(&format!("pair request did not serialize: {e}")))?;
    let request = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: {hostport}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len()
    );

    let mut stream = match tokio::time::timeout(PAIR_TIMEOUT, TcpStream::connect(&hostport)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(e)) => {
            return Err(PairError::from_transport(&format!(
                "error sending request: {e}"
            )));
        }
        Err(_) => {
            return Err(PairError::from_transport(
                "error sending request: operation timed out",
            ));
        }
    };

    match tokio::time::timeout(PAIR_TIMEOUT, stream.write_all(request.as_bytes())).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            return Err(PairError::from_transport(&format!(
                "error sending request: {e}"
            )));
        }
        Err(_) => {
            return Err(PairError::from_transport(
                "error sending request: operation timed out",
            ));
        }
    }

    let raw = read_http_response(&mut stream).await?;
    let (status, response_body) = parse_http_response(&raw)?;
    if status == 200 {
        pair_response(&response_body)
    } else {
        Err(PairError::from_status(status, &response_body))
    }
}

/// Map a stored source address to the `/pair` endpoint's scheme, host:port
/// and path, using [`pair_url`] for the mapping and a manual split for the
/// pieces the raw request needs.
fn pair_endpoint(base: &str) -> Result<(String, String, String), PairError> {
    let base = base.trim();
    if base.is_empty() {
        return Err(PairError::from_transport("pairing address is empty"));
    }
    // `pair_url` only accepts ws/wss bases; translate the http equivalents
    // so callers may hand over either spelling of the same agent address.
    let rewritten = match base.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => {
            format!("ws://{rest}")
        }
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => {
            format!("wss://{rest}")
        }
        _ => base.to_owned(),
    };
    let url =
        pair_url(&rewritten).map_err(|e| PairError::from_transport(&scrub_pair_detail(&e)))?;
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(PairError::bad_reply("pairing endpoint had no scheme"));
    };
    let (hostport, raw_path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, PAIR_PATH),
    };
    if hostport.is_empty() {
        return Err(PairError::from_transport("pairing address has no host"));
    }
    let path = raw_path
        .split(['?', '#'])
        .next()
        .filter(|p| !p.is_empty())
        .unwrap_or(PAIR_PATH)
        .to_owned();
    Ok((scheme.to_owned(), hostport.to_owned(), path))
}

/// Read one HTTP reply under a single 5 s deadline, stopping early once a
/// `Content-Length` or terminal-chunk-framed body is complete instead of
/// always waiting for the peer to close.
async fn read_http_response(stream: &mut TcpStream) -> Result<Vec<u8>, PairError> {
    let deadline = Instant::now() + PAIR_TIMEOUT;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if response_complete(&raw) || raw.len() > MAX_PAIR_RESPONSE_BYTES {
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(PairError::from_transport(
                "error sending request: operation timed out",
            ));
        }
        match tokio::time::timeout(remaining, stream.read(&mut chunk)).await {
            Err(_) => {
                return Err(PairError::from_transport(
                    "error sending request: operation timed out",
                ));
            }
            Ok(Err(e)) => {
                return Err(PairError::from_transport(&format!(
                    "error reading reply: {e}"
                )));
            }
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => raw.extend_from_slice(&chunk[..n]),
        }
    }
    if raw.len() > MAX_PAIR_RESPONSE_BYTES {
        return Err(PairError::bad_reply(
            "the host's pairing reply was too large",
        ));
    }
    Ok(raw)
}

/// Parsed response head: the pieces framing the body needs.
struct HttpHead {
    content_length: Option<usize>,
    chunked: bool,
    body_start: usize,
}

/// Split head and body at the `\r\n\r\n` (or bare `\n\n`) terminator.
fn split_head(raw: &[u8]) -> Option<(HttpHead, String)> {
    let (head_end, body_start) = find_header_end(raw)?;
    let head_text = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut content_length = None;
    let mut chunked = false;
    for line in head_text.lines().skip(1) {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.trim().eq_ignore_ascii_case("content-length") {
            content_length = value.parse::<usize>().ok();
        } else if name.trim().eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }
    Some((
        HttpHead {
            content_length,
            chunked,
            body_start,
        },
        head_text,
    ))
}

fn find_header_end(raw: &[u8]) -> Option<(usize, usize)> {
    raw.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, i + 4))
        .or_else(|| {
            raw.windows(2)
                .position(|w| w == b"\n\n")
                .map(|i| (i, i + 2))
        })
}

/// True once the buffered bytes carry a whole framed body.
fn response_complete(raw: &[u8]) -> bool {
    let Some((head, _)) = split_head(raw) else {
        return false;
    };
    let body = &raw[head.body_start..];
    if head.chunked {
        matches!(dechunk(body), Some((_, true)))
    } else if let Some(len) = head.content_length {
        body.len() >= len
    } else {
        false
    }
}

/// Turn a framed reply into `(status, body)`. A reply whose status line does
/// not parse is classified `NotAgent` (something answered, but it is not the
/// agent's HTTP), and its body is never quoted into the error.
fn parse_http_response(raw: &[u8]) -> Result<(u16, String), PairError> {
    let Some((head, head_text)) = split_head(raw) else {
        return Err(PairError::from_transport(
            "HTTP format error: invalid status line (no header terminator)",
        ));
    };
    let status = head_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|token| token.parse::<u16>().ok())
        .ok_or_else(|| PairError::from_transport("HTTP format error: invalid status line"))?;

    let framed = &raw[head.body_start..];
    let body: Vec<u8> = if head.chunked {
        match dechunk(framed) {
            Some((decoded, _)) => decoded,
            None => {
                return Err(PairError::bad_reply(
                    "the host's chunked pairing reply did not decode",
                ));
            }
        }
    } else if let Some(len) = head.content_length {
        framed[..len.min(framed.len())].to_vec()
    } else {
        framed.to_vec()
    };
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

/// Minimal chunked-transfer decoder for the agent's tiny replies.
///
/// Handles hex chunk sizes with `;extensions`, `\r\n` (or bare `\n`) line
/// endings, and stops at the zero-size terminal chunk (trailers after it
/// are ignored). Returns `(decoded, terminal_chunk_seen)`; a body that ends
/// mid-chunk yields `(decoded_so_far, false)` rather than an error, and a
/// structurally broken size line or missing chunk CRLF yields `None`.
fn dechunk(input: &[u8]) -> Option<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        let line_end = input[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|rel| pos + rel)?;
        let line = &input[pos..line_end];
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let size_text = std::str::from_utf8(line).ok()?.split(';').next()?.trim();
        let size = usize::from_str_radix(size_text, 16).ok()?;
        pos = line_end + 1;
        if size == 0 {
            return Some((out, true));
        }
        if input.len() < pos + size {
            return Some((out, false));
        }
        out.extend_from_slice(&input[pos..pos + size]);
        pos += size;
        if input[pos..].starts_with(b"\r\n") {
            pos += 2;
        } else if input[pos..].starts_with(b"\n") {
            pos += 1;
        } else if pos == input.len() {
            return Some((out, false));
        } else {
            return None;
        }
    }
}

/// Find the pairing code in `ebbtop-agent --pair` stdout.
///
/// Preference order, strongest evidence first:
///
/// 1. a line that is exactly six digits (`123456`);
/// 2. a standalone six-digit token on a `Pairing code:` line (the line the
///    agent actually prints the code on: `Pairing code: 123456`);
/// 3. the first standalone six-digit token anywhere.
///
/// "Standalone" is a word-boundary match (`\b\d{6}\b`): the digit run must
/// be exactly six long and flanked by non-word characters, so dates
/// (`2026-12-11`), ports (`45978`), longer numbers (`20261211`,
/// `1234567`) and digit runs glued to letters (`abc123456`) never match.
pub fn parse_pair_code_output(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let line = line.trim();
        if line.len() == 6 && line.bytes().all(|b| b.is_ascii_digit()) {
            return Some(line.to_owned());
        }
    }
    for line in stdout.lines() {
        if line.to_ascii_lowercase().contains("pairing code")
            && let Some(code) = first_standalone_code(line)
        {
            return Some(code);
        }
    }
    first_standalone_code(stdout)
}

/// First standalone `\b\d{6}\b` run in `text`, per [`parse_pair_code_output`].
fn first_standalone_code(text: &str) -> Option<String> {
    fn is_word_byte(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let before_ok = start == 0 || !is_word_byte(bytes[start - 1]);
            let after_ok = i == bytes.len() || !is_word_byte(bytes[i]);
            if i - start == 6 && before_ok && after_ok {
                return Some(text[start..i].to_owned());
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Mint a pairing code on a remote host by running `ebbtop-agent --pair`
/// there over a Cockpit exec channel.
///
/// The binary's home-relative install location is never hardcoded: one
/// shell command tries `$HOME/services/ebbtop-agent/bin/ebbtop-agent --pair`
/// first (the default Linux install layout, expanded by the *remote* shell)
/// and falls back to `ebbtop-agent` on its `PATH`. Stderr is merged into
/// the captured output (`err = "out"`, as the other collectors do), the
/// stdout is searched with [`parse_pair_code_output`], and any failure —
/// transport error, nonzero exit, or no code in the output — is reported
/// as `ebbtop-agent --pair not available on host (install the agent first)`.
/// The minted code itself is the return value and is never logged here.
pub async fn mint_pair_code(client: &cockpit_proto::CockpitClient) -> Result<String, String> {
    const UNAVAILABLE: &str = "ebbtop-agent --pair not available on host (install the agent first)";
    let mut opts = cockpit_proto::StreamOpenOptions::spawn([
        "sh",
        "-c",
        "$HOME/services/ebbtop-agent/bin/ebbtop-agent --pair 2>/dev/null || ebbtop-agent --pair",
    ]);
    opts.err = Some("out".into());
    let out = cockpit_proto::exec_capture(client, opts)
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    if out.exit_status != Some(0) {
        return Err(UNAVAILABLE.to_owned());
    }
    parse_pair_code_output(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| UNAVAILABLE.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ebbtop_core::pairing::PairFailure;
    use std::net::IpAddr;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    // ---- parse_pair_code_output ------------------------------------------

    /// The agent's real `--pair` stdout: the code on a labelled line, a
    /// one-digit validity line, and a state-directory path.
    const AGENT_PAIR_OUTPUT: &str = "Pairing code: 424242\n\
        Valid for 5 minutes, single use. Enter it in EbbTop to add this host.\n\
        (State directory: /home/alice/services/ebbtop-agent)\n";

    #[test]
    fn parses_the_agents_real_pair_output() {
        assert_eq!(
            parse_pair_code_output(AGENT_PAIR_OUTPUT).as_deref(),
            Some("424242")
        );
    }

    #[test]
    fn a_line_that_is_only_the_code_wins_over_earlier_numbers() {
        let out = "session 999888 started on port 45978\n123321\n";
        assert_eq!(parse_pair_code_output(out).as_deref(), Some("123321"));
    }

    #[test]
    fn pairing_code_line_wins_over_an_earlier_standalone_number() {
        let out = "build 202612 session 111222\nPairing code: 333444\n";
        assert_eq!(parse_pair_code_output(out).as_deref(), Some("333444"));
    }

    #[test]
    fn decoy_numbers_never_match() {
        // Dates, ports, longer numbers, and letters glued to digits are not
        // standalone six-digit tokens.
        let out =
            "listening on 45978 since 2026-12-11, build 20261211, pid 1234567, ref abc123456\n";
        assert_eq!(parse_pair_code_output(out), None);
        assert_eq!(parse_pair_code_output(""), None);
        assert_eq!(parse_pair_code_output("no code here\n"), None);
    }

    #[test]
    fn falls_back_to_the_first_standalone_token() {
        assert_eq!(
            parse_pair_code_output("your code is 555444 today\n").as_deref(),
            Some("555444")
        );
        // Punctuation around the token is still a word boundary.
        assert_eq!(
            parse_pair_code_output("code: [112233].\n").as_deref(),
            Some("112233")
        );
    }

    // ---- pairing reply classification ------------------------------------

    const PAIR_RESPONSE_FIXTURE: &str = r#"{"token":"test-token-value","host":"host-lab","agent_version":"0.2.8","nonce":"00112233445566778899aabbccddeeff","scope":"read_only"}"#;

    #[test]
    fn pair_response_fixture_parses() {
        let resp = pair_response(PAIR_RESPONSE_FIXTURE).expect("agent fixture must parse");
        assert_eq!(resp.token, "test-token-value");
        assert_eq!(resp.host, "host-lab");
        assert_eq!(resp.scope, "read_only");
        assert_eq!(
            resp.nonce.as_deref(),
            Some("00112233445566778899aabbccddeeff")
        );
    }

    #[test]
    fn empty_token_reply_is_refused() {
        let err = pair_response(r#"{"token":"","host":"h","agent_version":"0.2.8"}"#)
            .expect_err("an empty token is not a credential");
        assert_eq!(err.kind, PairFailure::Ambiguous);
    }

    #[test]
    fn status_classification_matches_the_agent_contract() {
        assert_eq!(
            PairError::from_status(404, "no pending pairing code").kind,
            PairFailure::NoPendingCode
        );
        assert_eq!(
            PairError::from_status(403, "invalid pairing code").kind,
            PairFailure::InvalidCode
        );
        assert_eq!(
            PairError::from_status(403, "pairing code expired").kind,
            PairFailure::ExpiredCode
        );
        assert_eq!(
            PairError::from_status(429, "too many attempts; run ebbtop-agent --pair again").kind,
            PairFailure::LockedOut
        );
        assert_eq!(
            PairError::from_status(400, "bad pair request").kind,
            PairFailure::BadRequest
        );
        assert_eq!(
            PairError::from_status(500, "boom").kind,
            PairFailure::Ambiguous
        );
        // The same classes are reachable through the bare classifier.
        assert_eq!(
            PairFailure::classify_status(401, "unauthorized"),
            PairFailure::Ambiguous
        );
        assert_eq!(
            PairFailure::classify_transport("Connection refused (os error 111)"),
            PairFailure::Unreachable
        );
        assert_eq!(
            PairFailure::classify_transport("operation timed out"),
            PairFailure::Timeout
        );
        assert_eq!(
            PairFailure::classify_transport("HTTP format error: invalid status line"),
            PairFailure::NotAgent
        );
    }

    #[test]
    fn status_errors_never_echo_the_submitted_code() {
        let err = PairError::from_status(400, "bad request ?code=424242&label=x");
        assert!(!err.detail.contains("424242"), "detail: {}", err.detail);
        assert!(
            !err.log_line().contains("424242"),
            "log: {}",
            err.log_line()
        );
    }

    // ---- discovery decode --------------------------------------------------

    const DISCOVERY_FIXTURE: &str = r#"{"ebbtop_discovery":1,"name":"host-lab","agent_version":"0.2.8","nonce":"00112233445566778899aabbccddeeff","port":45976}"#;

    #[test]
    fn discovery_fixture_decodes_to_a_discovered_agent() {
        let reply = decode_discovery_reply(DISCOVERY_FIXTURE.as_bytes())
            .expect("the agent's own reply must decode");
        let src: IpAddr = "192.168.1.10".parse().unwrap();
        let agent = DiscoveredAgent::from_reply(src, &reply);
        assert_eq!(agent.name, "host-lab");
        assert_eq!(agent.agent_version, "0.2.8");
        assert_eq!(agent.port, 45976);
        assert_eq!(agent.url(), "ws://192.168.1.10:45976/ws");
        // Foreign datagrams never become a row.
        assert!(decode_discovery_reply(br#"{"hello":"world"}"#).is_none());
        assert!(decode_discovery_reply(b"").is_none());
    }

    // ---- dechunk -----------------------------------------------------------

    #[test]
    fn dechunk_handles_extensions_and_a_missing_terminal() {
        let wire = b"5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Trailer: t\r\n\r\n";
        let (decoded, done) = dechunk(wire).expect("well-formed chunked body");
        assert_eq!(decoded, b"hello world");
        assert!(done);

        let truncated = b"5\r\nhello\r\n6\r\n wo";
        let (decoded, done) = dechunk(truncated).expect("truncated body still decodes");
        assert_eq!(decoded, b"hello");
        assert!(!done);

        assert!(dechunk(b"zz\r\nhello\r\n0\r\n\r\n").is_none());
    }

    // ---- loopback pair server ----------------------------------------------

    /// Whether a captured request holds its whole `Content-Length` body.
    fn request_complete(buf: &[u8]) -> bool {
        let Some((head, _)) = split_head(buf) else {
            return false;
        };
        match head.content_length {
            Some(len) => buf.len() >= head.body_start + len,
            None => false,
        }
    }

    /// Accept one connection, capture the request, reply with `response`.
    async fn pair_server(response: Vec<u8>) -> (u16, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                match tokio::time::timeout(Duration::from_secs(2), sock.read(&mut chunk)).await {
                    Ok(Ok(0)) | Err(_) => break,
                    Ok(Ok(n)) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if request_complete(&buf) {
                            break;
                        }
                    }
                    Ok(Err(_)) => break,
                }
            }
            sock.write_all(&response).await.unwrap();
            let _ = sock.shutdown().await;
            String::from_utf8_lossy(&buf).into_owned()
        });
        (port, handle)
    }

    fn length_framed(status_line: &str, body: &str) -> Vec<u8> {
        format!(
            "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    #[tokio::test]
    async fn pair_with_agent_posts_the_code_and_parses_the_token() {
        let (port, server) =
            pair_server(length_framed("HTTP/1.1 200 OK", PAIR_RESPONSE_FIXTURE)).await;
        let base = format!("http://127.0.0.1:{port}");
        let resp = tokio::time::timeout(
            Duration::from_secs(10),
            pair_with_agent(&base, "123456", "laptop"),
        )
        .await
        .expect("pairing must finish inside the test deadline")
        .expect("canned 200 must parse");
        assert_eq!(resp.token, "test-token-value");
        assert_eq!(resp.scope, "read_only");
        assert_eq!(resp.host, "host-lab");

        let request = tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("server task must finish")
            .expect("server task must not panic");
        let request_line = request.lines().next().unwrap_or("");
        assert_eq!(request_line, "POST /pair HTTP/1.1", "request: {request}");
        assert!(
            request.contains(&format!("Host: 127.0.0.1:{port}\r\n")),
            "request: {request}"
        );
        assert!(
            request.contains("\"code\":\"123456\""),
            "code must be in the JSON body: {request}"
        );
        assert!(
            request.contains("\"label\":\"laptop\""),
            "label must be in the JSON body: {request}"
        );
        assert!(
            !request_line.contains("123456"),
            "code must never ride the request line: {request_line}"
        );
    }

    #[tokio::test]
    async fn pair_with_agent_dechunks_a_chunked_reply() {
        let split = PAIR_RESPONSE_FIXTURE.len() / 2;
        let (a, b) = PAIR_RESPONSE_FIXTURE.split_at(split);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
             Transfer-Encoding: chunked\r\n\r\n\
             {:x};ext=1\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
            a.len(),
            b.len()
        )
        .into_bytes();
        let (port, server) = pair_server(response).await;
        let base = format!("ws://127.0.0.1:{port}/ws");
        let resp = tokio::time::timeout(
            Duration::from_secs(10),
            pair_with_agent(&base, "654321", "phone"),
        )
        .await
        .expect("pairing must finish inside the test deadline")
        .expect("chunked 200 must parse");
        assert_eq!(resp.token, "test-token-value");
        let _ = server.await;
    }

    #[tokio::test]
    async fn pair_with_agent_classifies_a_refusal() {
        let (port, server) = pair_server(length_framed(
            "HTTP/1.1 403 Forbidden",
            "invalid pairing code",
        ))
        .await;
        let base = format!("http://127.0.0.1:{port}");
        let err = tokio::time::timeout(
            Duration::from_secs(10),
            pair_with_agent(&base, "123456", "laptop"),
        )
        .await
        .expect("pairing must finish inside the test deadline")
        .expect_err("a 403 must be an error");
        assert_eq!(err.kind, PairFailure::InvalidCode);
        assert!(
            !err.detail.contains("123456"),
            "code leaked into the error: {}",
            err.detail
        );
        let _ = server.await;
    }
}
