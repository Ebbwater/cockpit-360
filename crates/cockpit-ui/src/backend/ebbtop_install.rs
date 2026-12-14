//! EbbTop agent install / upgrade runner helpers.
//!
//! The remote command is fixed (only the pinned-by-URL installer script and
//! its `--yes` / `--update` flag vary); the bind address is never interpolated
//! into the `sh -c` string. It travels separately in the stream channel's
//! `environ` array as `EBBTOP_ADDR=...`, and callers must pass it through
//! [`validate_bind_addr`] first (whitelist validation, see below).
//! [`display_command`] renders exactly that fixed command (plus the environ
//! prefix) as a human one-liner for the confirmation dialog, so the user
//! sees the `curl ... | bash` pipeline they are about to approve.
//!
//! This whole module is compiled out of Microsoft Store builds
//! (`#[cfg(not(feature = "store"))]` on the `mod` declaration in
//! `backend/mod.rs`): downloading and executing a remote script fails Store
//! certification, like the built-in updater.

use std::net::{Ipv4Addr, Ipv6Addr};

use cockpit_proto::{CockpitClient, StreamChannel, StreamEvent, StreamOpenOptions};

/// Installer script URL fetched with `curl -fsSL` and piped to `bash`.
pub const INSTALL_URL: &str =
    "https://github.com/Ebbwater/ebbtop/releases/latest/download/ebbtop-install.sh";

/// Maximum accepted bind-address length (DNS name limit without trailing dot).
const MAX_BIND_ADDR_LEN: usize = 253;
/// Maximum accepted hostname label length (DNS limit).
const MAX_LABEL_LEN: usize = 63;
/// Lines longer than this are truncated to this length; the rest is dropped.
const MAX_LINE_BYTES: usize = 64 * 1024;

/// Validates a user-supplied EbbTop bind address and returns the trimmed value.
///
/// Accepted forms:
///
/// * IPv4 addresses (e.g. `100.87.92.26`),
/// * bare IPv6 addresses without brackets (e.g. `::1`, `fd7a:115c:a1e0::1`),
/// * hostnames made of `[a-zA-Z0-9-]` labels separated by dots, including
///   Tailscale MagicDNS names (e.g. `my-host.tail1234.ts.net`).
///
/// Rejected: empty input, anything over 253 bytes, leading `-`, whitespace
/// or control characters anywhere inside the trimmed value, shell
/// metacharacters (`; & | $ \` " ' \\ < > ( ) { } [ ]` and friends),
/// underscores, empty labels, and labels starting or ending with a dot or
/// hyphen. Validation is a whitelist: anything that is not a well-formed
/// IPv4 address, bare IPv6 address, or hostname per the rules above fails,
/// so metacharacters are rejected by construction rather than by blocklist.
/// Error messages are static and never echo the offending input.
pub fn validate_bind_addr(addr: &str) -> Result<String, String> {
    let trimmed = addr.trim();
    if trimmed.is_empty() {
        return Err("bind address must not be empty".to_owned());
    }
    if trimmed.len() > MAX_BIND_ADDR_LEN {
        return Err("bind address is too long (max 253 characters)".to_owned());
    }
    if trimmed.starts_with('-') {
        return Err("bind address must not start with '-'".to_owned());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("bind address must not contain whitespace or control characters".to_owned());
    }
    // Explicit shell-metacharacter rejection (defense in depth; the
    // whitelist checks below would reject these anyway). The value is only
    // ever passed via `environ`, never interpolated into the shell command,
    // but rejecting here keeps that invariant obvious at the API boundary.
    if trimmed.chars().any(|c| {
        matches!(
            c,
            ';' | '&'
                | '|'
                | '$'
                | '`'
                | '"'
                | '\''
                | '\\'
                | '<'
                | '>'
                | '('
                | ')'
                | '{'
                | '}'
                | '['
                | ']'
        )
    }) {
        return Err("bind address contains invalid characters".to_owned());
    }

    // IPv6: a colon can only appear here, and only bare (unbracketed) form
    // is accepted. Any colon-containing value that does not parse as IPv6
    // (host:port, zone ids, malformed literals) is rejected outright.
    if trimmed.contains(':') {
        return trimmed
            .parse::<Ipv6Addr>()
            .map(|_| trimmed.to_owned())
            .map_err(|_| "invalid IPv6 bind address".to_owned());
    }

    if trimmed.parse::<Ipv4Addr>().is_ok() {
        return Ok(trimmed.to_owned());
    }
    // Digits-and-dots strings are IPv4 attempts; reject malformed ones
    // instead of letting them fall through as numeric hostnames.
    if trimmed.contains('.') && trimmed.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err("invalid IPv4 bind address".to_owned());
    }

    // Hostname: dot-separated labels of ASCII alphanumerics and hyphens,
    // each 1..=63 chars and neither starting nor ending with a hyphen.
    // This rejects empty labels (leading/trailing/consecutive dots),
    // underscores, and percent-escapes, while accepting MagicDNS names.
    for label in trimmed.split('.') {
        if label.is_empty() || label.len() > MAX_LABEL_LEN {
            return Err("invalid hostname label in bind address".to_owned());
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err("hostname labels must not start or end with '-'".to_owned());
        }
        if !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("bind address contains invalid characters".to_owned());
        }
    }
    Ok(trimmed.to_owned())
}

/// [`StreamOpenOptions`] for a fresh EbbTop agent install (`--yes`).
///
/// `bind_addr` is assumed already validated with [`validate_bind_addr`]
/// (enforced with a `debug_assert`); it is passed via `environ` only and
/// never interpolated into the spawned shell command.
pub fn install_options(bind_addr: &str) -> StreamOpenOptions {
    debug_assert!(
        validate_bind_addr(bind_addr).is_ok(),
        "install_options called with unvalidated bind_addr"
    );
    let cmd = format!("curl -fsSL {INSTALL_URL} | bash -s -- --yes");
    let mut opts = StreamOpenOptions::spawn(["sh", "-c", cmd.as_str()]);
    opts.environ = vec![format!("EBBTOP_ADDR={}", bind_addr.trim())];
    opts.err = Some("out".to_owned());
    opts
}

/// [`StreamOpenOptions`] for an EbbTop agent upgrade (`--update`).
///
/// The installer's `--update` mode preserves the existing
/// `agent.env`/token, so no `EBBTOP_ADDR` environ is sent.
pub fn upgrade_options() -> StreamOpenOptions {
    let cmd = format!("curl -fsSL {INSTALL_URL} | bash -s -- --update");
    let mut opts = StreamOpenOptions::spawn(["sh", "-c", cmd.as_str()]);
    opts.err = Some("out".to_owned());
    opts
}

/// Renders `opts` as a human-readable one-liner for the confirmation dialog.
///
/// For the `sh -c <script>` shape produced by [`install_options`] /
/// [`upgrade_options`] this shows the environ assignments followed by the
/// script itself, e.g.
/// `EBBTOP_ADDR=100.87.92.26 curl -fsSL <url> | bash -s -- --yes`.
/// Any other spawn shape falls back to the space-joined argv.
pub fn display_command(opts: &StreamOpenOptions) -> String {
    let body = if opts.spawn.len() >= 3 && opts.spawn[0] == "sh" && opts.spawn[1] == "-c" {
        opts.spawn[2..].join(" ")
    } else {
        opts.spawn.join(" ")
    };
    if opts.environ.is_empty() {
        body
    } else {
        format!("{} {body}", opts.environ.join(" "))
    }
}

/// Truncates `line` to at most [`MAX_LINE_BYTES`] bytes on a char boundary.
fn truncate_line(line: &str) -> String {
    if line.len() <= MAX_LINE_BYTES {
        return line.to_owned();
    }
    let mut end = MAX_LINE_BYTES;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line[..end].to_owned()
}

/// Incremental line splitter for streaming output: keeps a partial-line
/// buffer across chunks, strips `\r\n` terminators, emits each complete
/// line once, and truncates over-long lines to [`MAX_LINE_BYTES`]
/// (dropping the remainder of such a line until its newline arrives).
#[derive(Default)]
struct LineSplitter {
    buffer: String,
    /// `true` while dropping the tail of an over-long line whose truncated
    /// prefix has already been emitted.
    discarding: bool,
}

impl LineSplitter {
    fn push<F: FnMut(String) + Send>(&mut self, text: &str, on_line: &mut F) {
        self.buffer.push_str(text);
        loop {
            if self.discarding {
                match self.buffer.find('\n') {
                    Some(idx) => {
                        self.buffer.drain(..=idx);
                        self.discarding = false;
                        continue;
                    }
                    None => {
                        self.buffer.clear();
                        break;
                    }
                }
            }
            let Some(idx) = self.buffer.find('\n') else {
                if self.buffer.len() > MAX_LINE_BYTES {
                    let line = truncate_line(&self.buffer);
                    self.buffer.clear();
                    self.discarding = true;
                    on_line(line);
                }
                break;
            };
            let mut line_end = idx;
            if line_end > 0 && self.buffer.as_bytes()[line_end - 1] == b'\r' {
                line_end -= 1;
            }
            let line = truncate_line(&self.buffer[..line_end]);
            self.buffer.drain(..=idx);
            on_line(line);
        }
    }

    /// Flushes any non-empty partial line left at end-of-stream.
    fn finish<F: FnMut(String) + Send>(&mut self, on_line: &mut F) {
        if !self.discarding && !self.buffer.is_empty() {
            let line = self.buffer.strip_suffix('\r').unwrap_or(&self.buffer);
            let line = truncate_line(line);
            on_line(line);
        }
        self.buffer.clear();
        self.discarding = false;
    }
}

/// Runs `opts` as a streaming channel, invoking `on_line` for each output
/// line (lossy UTF-8, partial lines buffered across chunks, lines over
/// 64 KiB truncated) as it arrives.
///
/// Returns the remote exit status when the channel reports one. If the
/// channel closes without an exit status, returns `Err` carrying the
/// close `message`/`problem` (or exit signal) when available.
pub async fn run_streaming<F: FnMut(String) + Send>(
    client: &CockpitClient,
    opts: StreamOpenOptions,
    mut on_line: F,
) -> Result<i32, String> {
    let mut stream = StreamChannel::open(client, opts)
        .await
        .map_err(|err| err.to_string())?;
    let mut splitter = LineSplitter::default();
    while let Some(ev) = stream.recv().await {
        match ev {
            StreamEvent::Data(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                splitter.push(&text, &mut on_line);
            }
            StreamEvent::Done => {}
            StreamEvent::Closed {
                exit_status,
                exit_signal,
                problem,
                message,
            } => {
                splitter.finish(&mut on_line);
                if let Some(status) = exit_status {
                    return Ok(i32::try_from(status).unwrap_or(if status < 0 {
                        i32::MIN
                    } else {
                        i32::MAX
                    }));
                }
                let mut detail = String::new();
                if let Some(message) = message.filter(|m| !m.is_empty()) {
                    detail.push_str(&message);
                }
                if let Some(problem) = problem.filter(|p| !p.is_empty()) {
                    if !detail.is_empty() {
                        detail.push_str(": ");
                    }
                    detail.push_str(&problem);
                }
                if let Some(signal) = exit_signal.filter(|s| !s.is_empty()) {
                    if !detail.is_empty() {
                        detail.push_str(": ");
                    }
                    detail.push_str("terminated by signal ");
                    detail.push_str(&signal);
                }
                if detail.is_empty() {
                    detail.push_str("stream closed without exit status");
                }
                return Err(detail);
            }
        }
    }
    splitter.finish(&mut on_line);
    Err("stream closed without exit status".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_bind_addr_accepts_valid_table() {
        let cases: &[(&str, &str)] = &[
            ("100.87.92.26", "100.87.92.26"),
            ("  100.87.92.26  ", "100.87.92.26"),
            ("192.168.1.10", "192.168.1.10"),
            ("my-host.tail1234.ts.net", "my-host.tail1234.ts.net"),
            ("localhost", "localhost"),
            ("host-1.example.com", "host-1.example.com"),
            ("a.example.com", "a.example.com"),
            ("::1", "::1"),
            ("::", "::"),
            ("fd7a:115c:a1e0::1", "fd7a:115c:a1e0::1"),
            ("2001:db8::1", "2001:db8::1"),
            ("  my-host.example.com\t", "my-host.example.com"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                validate_bind_addr(input),
                Ok((*expected).to_owned()),
                "input: {input:?}"
            );
        }
    }

    #[test]
    fn validate_bind_addr_rejects_invalid_table() {
        let long_label = format!("{}.com", "a".repeat(MAX_LABEL_LEN + 1));
        let too_long_total = vec!["a".repeat(63); 4].join(".");
        let cases: Vec<&str> = vec![
            "",
            "   ",
            "-rf",
            "--yes",
            "host; rm -rf /",
            "$(curl evil)",
            "`curl evil`",
            "host|id",
            "host&id",
            "host\"id\"",
            "host'id'",
            "host\\id",
            "host<id>",
            "(host)",
            "{host}",
            "[::1]",
            "a_b",
            "host name",
            "host\tname",
            "host\nname",
            "host\rname",
            ".example.com",
            "example.com.",
            "host..example.com",
            "-host.example.com",
            "host-.example.com",
            "host.-evil.com",
            "999.999.999.999",
            "256.0.0.1",
            "1.2.3",
            "host:8080",
            "100.87.92.26:9000",
            "host/evil",
            "host@example.com",
            "host%25evil",
            "höst.example.com",
            long_label.as_str(),
            too_long_total.as_str(),
        ];
        for input in cases {
            assert!(
                validate_bind_addr(input).is_err(),
                "input should be rejected: {input:?}"
            );
        }
    }

    #[test]
    fn install_options_spawn_shape() {
        let opts = install_options("100.87.92.26");
        assert_eq!(
            opts.spawn,
            vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("curl -fsSL {INSTALL_URL} | bash -s -- --yes")
            ]
        );
        assert_eq!(opts.environ, vec!["EBBTOP_ADDR=100.87.92.26".to_owned()]);
        assert_eq!(opts.err.as_deref(), Some("out"));
        assert!(!opts.pty);
        assert!(opts.superuser.is_none());
    }

    #[test]
    fn upgrade_options_spawn_shape() {
        let opts = upgrade_options();
        assert_eq!(
            opts.spawn,
            vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("curl -fsSL {INSTALL_URL} | bash -s -- --update")
            ]
        );
        assert!(opts.environ.is_empty());
        assert_eq!(opts.err.as_deref(), Some("out"));
        assert!(!opts.pty);
    }

    #[test]
    fn display_command_shows_url_flag_and_addr() {
        let install = display_command(&install_options("100.87.92.26"));
        assert!(install.contains(INSTALL_URL), "install display: {install}");
        assert!(install.contains("--yes"), "install display: {install}");
        assert!(
            install.contains("EBBTOP_ADDR=100.87.92.26"),
            "install display: {install}"
        );
        assert!(
            install.starts_with("EBBTOP_ADDR=100.87.92.26 "),
            "install display: {install}"
        );

        let upgrade = display_command(&upgrade_options());
        assert!(upgrade.contains(INSTALL_URL), "upgrade display: {upgrade}");
        assert!(upgrade.contains("--update"), "upgrade display: {upgrade}");
        assert!(
            !upgrade.contains("EBBTOP_ADDR"),
            "upgrade display: {upgrade}"
        );
    }

    #[test]
    fn line_splitter_buffers_partials_and_strips_crlf() {
        let mut splitter = LineSplitter::default();
        let mut lines: Vec<String> = Vec::new();
        {
            let mut on_line = |line: String| lines.push(line);
            splitter.push("hel", &mut on_line);
            splitter.push("lo\nwor", &mut on_line);
            splitter.push("ld\r\nthird\n", &mut on_line);
            splitter.finish(&mut on_line);
        }
        assert_eq!(lines, vec!["hello", "world", "third"]);
    }

    #[test]
    fn line_splitter_flushes_trailing_partial_once() {
        let mut splitter = LineSplitter::default();
        let mut lines: Vec<String> = Vec::new();
        {
            let mut on_line = |line: String| lines.push(line);
            splitter.push("tail-without-newline", &mut on_line);
            splitter.finish(&mut on_line);
            // Second finish must not re-emit.
            splitter.finish(&mut on_line);
        }
        assert_eq!(lines, vec!["tail-without-newline"]);
    }

    #[test]
    fn line_splitter_truncates_overlong_lines_and_resyncs() {
        let mut splitter = LineSplitter::default();
        let mut lines: Vec<String> = Vec::new();
        {
            let mut on_line = |line: String| lines.push(line);
            let overlong = "x".repeat(MAX_LINE_BYTES + 16);
            splitter.push(&format!("{overlong}\nshort\n"), &mut on_line);
        }
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), MAX_LINE_BYTES);
        assert_eq!(lines[1], "short");

        // Over-long line split across chunks (no newline yet) is truncated
        // promptly and its tail dropped until the newline.
        lines.clear();
        {
            let mut on_line = |line: String| lines.push(line);
            splitter.push(&"y".repeat(MAX_LINE_BYTES + 8), &mut on_line);
            splitter.push("still-same-line\nnext\n", &mut on_line);
            splitter.finish(&mut on_line);
        }
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), MAX_LINE_BYTES);
        assert_eq!(lines[1], "next");
    }
}
