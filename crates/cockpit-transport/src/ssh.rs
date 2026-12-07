use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use cockpit_proto::{CockpitCodec, ControlMessage, Frame};
use futures_util::{SinkExt, StreamExt};
use serde_json::Map;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc};
use tokio_util::codec::{FramedRead, FramedWrite};
use tracing::{debug, trace, warn};

use crate::CockpitSession;
use crate::error::TransportError;

/// Configuration for connecting to a remote host over SSH (`ssh -T <target> cockpit-bridge`).
#[derive(Debug, Clone)]
pub struct SshConfig {
    /// SSH destination (`user@host` or host alias from `~/.ssh/config` / Tailscale SSH).
    pub target: String,
    /// Optional SSH port (`-p`).
    pub port: Option<u16>,
    /// Optional private key path (`-i`).
    pub identity_file: Option<PathBuf>,
    /// Remote command to invoke (defaults to `"cockpit-bridge"`).
    pub bridge_command: String,
    /// Path/name of the `ssh` client executable (defaults to `"ssh"`).
    pub ssh_binary: String,
    /// Additional raw SSH CLI arguments.
    pub extra_args: Vec<String>,
    /// Optional TCP connection timeout in seconds (`-o ConnectTimeout=...`; `0` omits it to honor OpenSSH config).
    pub connect_timeout_secs: u64,
    /// Disable interactive SSH prompts (`-o BatchMode=yes`).
    pub batch_mode: bool,
    /// Optional OpenSSH `StrictHostKeyChecking` policy (defaults to `None`, honoring `~/.ssh/config`).
    pub strict_host_key_checking: Option<String>,
}

impl SshConfig {
    /// Creates an [`SshConfig`] targeting `<target>` using system `ssh` and `cockpit-bridge`.
    pub fn new(target: impl Into<String>) -> Self {
        Self {
            target: target.into(),
            port: None,
            identity_file: None,
            bridge_command: "cockpit-bridge".to_owned(),
            ssh_binary: "ssh".to_owned(),
            extra_args: Vec::new(),
            connect_timeout_secs: 0,
            batch_mode: false,
            strict_host_key_checking: None,
        }
    }
}

/// Builds the OpenSSH CLI argument vector for `config` without overriding `~/.ssh/config` defaults.
pub fn ssh_command_args(config: &SshConfig) -> Vec<String> {
    let mut args = vec!["-T".to_owned()];
    if config.connect_timeout_secs > 0 {
        args.push("-o".to_owned());
        args.push(format!("ConnectTimeout={}", config.connect_timeout_secs));
    }
    if let Some(policy) = config
        .strict_host_key_checking
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        args.push("-o".to_owned());
        args.push(format!("StrictHostKeyChecking={policy}"));
    }
    if config.batch_mode {
        args.push("-o".to_owned());
        args.push("BatchMode=yes".to_owned());
    }
    if let Some(port) = config.port {
        args.push("-p".to_owned());
        args.push(port.to_string());
    }
    if let Some(identity) = &config.identity_file {
        args.push("-i".to_owned());
        args.push(identity.to_string_lossy().into_owned());
    }
    args.extend(config.extra_args.iter().cloned());
    args.push(config.target.trim().to_owned());
    args.push(config.bridge_command.clone());
    args
}

/// Connects to a remote host by spawning `ssh -T <target> cockpit-bridge` and wrapping
/// its stdio pipes in [`CockpitCodec`].
///
/// Automatically respects `~/.ssh/config`, SSH agents, and Tailscale SSH without
/// requiring any custom server-side daemon or open ports beyond SSH.
pub async fn connect_ssh(config: SshConfig) -> Result<CockpitSession, TransportError> {
    if config.target.trim().is_empty() {
        return Err(TransportError::EmptyTarget);
    }

    let ssh_bin = resolve_ssh_binary(&config.ssh_binary);
    let mut cmd = Command::new(&ssh_bin);
    cmd.args(ssh_command_args(&config));

    spawn_stdio_bridge(cmd, &ssh_bin)
}

/// Spawns `cockpit-bridge` directly as a local subprocess without SSH.
///
/// Useful for managing the local Linux machine or running integration tests against
/// an installed `cockpit-bridge`.
pub async fn connect_local(bridge_command: Option<&str>) -> Result<CockpitSession, TransportError> {
    let bin = bridge_command.unwrap_or("cockpit-bridge");
    let cmd = Command::new(bin);
    spawn_stdio_bridge(cmd, bin)
}

fn resolve_ssh_binary(configured: &str) -> String {
    #[cfg(windows)]
    if configured == "ssh" && !binary_in_path("ssh.exe") {
        let sys_ssh = r"C:\Windows\System32\OpenSSH\ssh.exe";
        if std::path::Path::new(sys_ssh).is_file() {
            return sys_ssh.to_owned();
        }
    }
    configured.to_owned()
}

#[cfg(windows)]
fn binary_in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

fn spawn_stdio_bridge(
    mut cmd: Command,
    binary_label: &str,
) -> Result<CockpitSession, TransportError> {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|source| TransportError::SshSpawn {
        binary: binary_label.to_owned(),
        source,
    })?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| TransportError::Io(std::io::Error::other("child stdin pipe unavailable")))?;
    let stdout = child.stdout.take().ok_or_else(|| {
        TransportError::Io(std::io::Error::other("child stdout pipe unavailable"))
    })?;
    let stderr = child.stderr.take();

    Ok(bridge_io_to_session(stdin, stdout, stderr, Some(child)))
}

/// Bridges an arbitrary `AsyncWrite` + `AsyncRead` stdio pair via [`CockpitCodec`] into a [`CockpitSession`].
pub fn bridge_io_to_session<W, R>(
    writer: W,
    reader: R,
    stderr: Option<tokio::process::ChildStderr>,
    child: Option<Child>,
) -> CockpitSession
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncRead + Unpin + Send + 'static,
{
    let (tx, mut out_rx) = mpsc::channel::<Frame>(128);
    let (in_tx, rx) = mpsc::channel::<Frame>(128);

    let stderr_buf: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let stderr_task = stderr.map(|err| {
        let buf = Arc::clone(&stderr_buf);
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                debug!(stderr = %line, "cockpit stdio bridge stderr");
                let mut g = buf.lock().await;
                if g.len() < 4096 {
                    if !g.is_empty() {
                        g.push('\n');
                    }
                    g.push_str(&line);
                }
            }
        })
    });

    let writer_handle = tokio::spawn(async move {
        let mut framed_out = FramedWrite::new(writer, CockpitCodec::new());
        while let Some(frame) = out_rx.recv().await {
            if let Err(err) = framed_out.send(frame).await {
                debug!(%err, "stdio write error");
                break;
            }
        }
        let _ = framed_out.close().await;
    });

    let reader_handle = tokio::spawn(async move {
        let mut framed_in = FramedRead::new(reader, CockpitCodec::new());
        let mut received_any = false;
        loop {
            let item = tokio::select! {
                biased;
                _ = in_tx.closed() => break,
                next = framed_in.next() => match next {
                    Some(item) => item,
                    None => break,
                },
            };
            match item {
                Ok(frame) => {
                    received_any = true;
                    trace!(channel = %frame.channel, len = frame.payload.len(), "ssh recv frame");
                    if in_tx.send(frame).await.is_err() {
                        break;
                    }
                }
                Err(err) => {
                    warn!(%err, "stdio codec decode error");
                    let close = ControlMessage::Close {
                        channel: None,
                        problem: Some("protocol-error".into()),
                        message: Some(err.to_string()),
                        extra: Map::new(),
                    };
                    if let Ok(bytes) = close.to_json_bytes() {
                        let _ = in_tx.send(Frame::control(bytes)).await;
                    }
                    break;
                }
            }
        }

        // If EOF happened before any frame arrived, surface stderr/exit status as a clean close frame.
        if !received_any && !in_tx.is_closed() {
            if let Some(h) = stderr_task {
                let _ = tokio::time::timeout(std::time::Duration::from_millis(300), h).await;
            }
            let err_text = stderr_buf.lock().await.trim().to_owned();
            if !err_text.is_empty() {
                let close = ControlMessage::Close {
                    channel: None,
                    problem: Some("terminated".into()),
                    message: Some(err_text),
                    extra: Map::new(),
                };
                if let Ok(bytes) = close.to_json_bytes() {
                    let _ = in_tx.send(Frame::control(bytes)).await;
                }
            }
        }

        drop(in_tx);
        writer_handle.abort();
        drop(child);
    });

    // Ensure reader task runs independently and cleans up child when session ends.
    std::mem::drop(reader_handle);

    CockpitSession { tx, rx }
}

/// Parsed SSH endpoint components after resolving optional `~/.ssh/config` host blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSshTarget {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub identity_file: Option<PathBuf>,
}

/// Resolves an SSH target string (`user@host`, `host:port`, `[::1]:2222`, or `~/.ssh/config`
/// alias) into concrete connection fields for native SSH transports.
pub fn resolve_ssh_target(
    raw: &str,
    port_override: Option<u16>,
    identity_override: Option<&std::path::Path>,
) -> Result<ParsedSshTarget, TransportError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(TransportError::EmptyTarget);
    }

    let (explicit_user, host_part) = match trimmed.split_once('@') {
        Some((u, h)) if !u.trim().is_empty() => (Some(u.trim().to_owned()), h.trim()),
        _ => (None, trimmed),
    };

    let (raw_host, inline_port) = split_host_and_port(host_part);
    if raw_host.is_empty() {
        return Err(TransportError::EmptyTarget);
    }

    let config_match = dirs::home_dir()
        .map(|h| h.join(".ssh").join("config"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|txt| lookup_ssh_config_host(&txt, &raw_host))
        .unwrap_or_default();

    let host = config_match.hostname.unwrap_or(raw_host);
    let port = port_override
        .or(inline_port)
        .or(config_match.port)
        .unwrap_or(22);
    let username = explicit_user
        .or(config_match.user)
        .or_else(default_local_username)
        .unwrap_or_else(|| "root".to_owned());
    let identity_file = identity_override
        .filter(|p| !p.as_os_str().is_empty())
        .map(std::path::Path::to_path_buf)
        .or(config_match.identity_file);

    Ok(ParsedSshTarget {
        host,
        port,
        username,
        identity_file,
    })
}

fn split_host_and_port(raw: &str) -> (String, Option<u16>) {
    if let Some(rest) = raw.strip_prefix('[')
        && let Some((h, tail)) = rest.split_once(']')
    {
        let p = tail.strip_prefix(':').and_then(|s| s.parse::<u16>().ok());
        return (h.to_owned(), p);
    }
    if raw.matches(':').count() == 1
        && let Some((h, p_str)) = raw.split_once(':')
        && let Ok(p) = p_str.parse::<u16>()
    {
        return (h.to_owned(), Some(p));
    }
    (raw.to_owned(), None)
}

fn default_local_username() -> Option<String> {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[derive(Default)]
pub(crate) struct SshConfigMatch {
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<PathBuf>,
}

pub(crate) fn lookup_ssh_config_host(config_text: &str, alias: &str) -> SshConfigMatch {
    let mut out = SshConfigMatch::default();
    let mut in_matching_host = false;

    for raw_line in config_text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(key_raw) = parts.next() else {
            continue;
        };
        let key = key_raw.to_ascii_lowercase();
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }
        let val = rest.join(" ");
        let val_unquoted = val.trim_matches('"').trim();

        if key == "host" {
            in_matching_host = rest.iter().any(|pat| wildcard_match(pat, alias));
            continue;
        }
        if key == "match" {
            in_matching_host = false;
            continue;
        }
        if !in_matching_host {
            continue;
        }

        match key.as_str() {
            "hostname" if out.hostname.is_none() => {
                out.hostname = Some(val_unquoted.to_owned());
            }
            "user" if out.user.is_none() => {
                out.user = Some(val_unquoted.to_owned());
            }
            "port" if out.port.is_none() => {
                out.port = val_unquoted.parse::<u16>().ok();
            }
            "identityfile" if out.identity_file.is_none() => {
                let p = expand_tilde_path(val_unquoted);
                if p.is_file() {
                    out.identity_file = Some(p);
                }
            }
            _ => {}
        }
    }
    out
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some((prefix, suffix)) = pattern.split_once('*') {
        text.starts_with(prefix)
            && text.ends_with(suffix)
            && text.len() >= prefix.len() + suffix.len()
    } else {
        pattern == text
    }
}

fn expand_tilde_path(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

/// Optional pure-Rust `russh` native SSH fallback (enabled via Cargo feature `russh`).
#[cfg(feature = "russh")]
pub mod native_russh {
    use std::future::Future;
    use std::path::PathBuf;
    use std::pin::Pin;
    use std::sync::Arc;

    use crate::CockpitSession;
    use crate::error::TransportError;

    /// Configuration for the optional native `russh` SSH fallback.
    #[derive(Debug, Clone)]
    pub struct RusshConfig {
        pub host: String,
        pub port: u16,
        pub username: String,
        pub bridge_command: String,
        pub identity_file: Option<PathBuf>,
        pub strict_host_key: bool,
    }

    /// Host key verification prompt surfaced to interactive callers (e.g. GUI dialog).
    #[derive(Debug, Clone)]
    pub struct HostKeyPrompt {
        pub host: String,
        pub port: u16,
        pub algorithm: String,
        pub fingerprint: String,
        pub changed_line: Option<usize>,
    }

    /// User decision for an unknown or changed SSH host key.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum HostKeyDecision {
        TrustAndSave,
        AcceptOnce,
        Reject,
    }

    /// Interactive credential prompt surfaced during `russh` authentication.
    #[derive(Debug, Clone)]
    pub struct SshAuthPrompt {
        pub prompt: String,
        pub message: Option<String>,
        pub echo: bool,
    }

    type HostKeyCallback = Arc<
        dyn Fn(HostKeyPrompt) -> Pin<Box<dyn Future<Output = HostKeyDecision> + Send>>
            + Send
            + Sync,
    >;

    struct ClientHandler {
        host: String,
        port: u16,
        strict_host_key: bool,
        on_host_key: Option<HostKeyCallback>,
    }

    impl russh::client::Handler for ClientHandler {
        type Error = russh::Error;

        async fn check_server_key(
            &mut self,
            server_public_key: &russh::keys::PublicKeyOrCertificate,
        ) -> Result<bool, Self::Error> {
            let pk = server_public_key.public_key();
            if !self.strict_host_key {
                return Ok(true);
            }

            let changed_line = match russh::keys::check_known_hosts(&self.host, self.port, &pk) {
                Ok(true) => return Ok(true),
                Ok(false) => None,
                Err(russh::keys::Error::KeyChanged { line }) => Some(line),
                Err(_) => None,
            };

            let Some(cb) = &self.on_host_key else {
                return Ok(false);
            };

            let prompt = HostKeyPrompt {
                host: self.host.clone(),
                port: self.port,
                algorithm: pk.algorithm().as_str().to_owned(),
                fingerprint: pk.fingerprint(russh::keys::HashAlg::Sha256).to_string(),
                changed_line,
            };
            match cb(prompt).await {
                HostKeyDecision::TrustAndSave => {
                    if changed_line.is_none() {
                        let _ =
                            russh::keys::known_hosts::learn_known_hosts(&self.host, self.port, &pk);
                    }
                    Ok(true)
                }
                HostKeyDecision::AcceptOnce => Ok(true),
                HostKeyDecision::Reject => Ok(false),
            }
        }
    }

    /// Connects directly using pure-Rust `russh` and executes `cockpit-bridge` over an exec channel.
    pub async fn connect_russh(
        config: RusshConfig,
        password: Option<&str>,
    ) -> Result<CockpitSession, TransportError> {
        connect_russh_interactive(
            config,
            password.map(str::to_owned),
            |_hk| async { HostKeyDecision::Reject },
            |_prompt| async { None },
        )
        .await
    }

    /// Connects directly using pure-Rust `russh` with interactive callbacks for unknown/changed
    /// host keys and password / passphrase / keyboard-interactive prompts.
    pub async fn connect_russh_interactive<HK, HKFut, PR, PRFut>(
        config: RusshConfig,
        initial_password: Option<String>,
        on_host_key: HK,
        mut on_prompt: PR,
    ) -> Result<CockpitSession, TransportError>
    where
        HK: Fn(HostKeyPrompt) -> HKFut + Send + Sync + 'static,
        HKFut: Future<Output = HostKeyDecision> + Send + 'static,
        PR: FnMut(SshAuthPrompt) -> PRFut + Send,
        PRFut: Future<Output = Option<String>> + Send,
    {
        let ssh_config = Arc::new(russh::client::Config::default());
        let cb: HostKeyCallback = Arc::new(move |hk| Box::pin(on_host_key(hk)));
        let handler = ClientHandler {
            host: config.host.clone(),
            port: config.port,
            strict_host_key: config.strict_host_key,
            on_host_key: Some(cb),
        };
        let mut handle =
            russh::client::connect(ssh_config, (config.host.as_str(), config.port), handler)
                .await
                .map_err(|e| TransportError::Russh(e.to_string()))?;

        let mut authenticated = false;

        // 1. Explicit identity file (prompting for passphrase if encrypted).
        if let Some(key_path) = &config.identity_file {
            authenticated =
                try_key_file(&mut handle, &config.username, key_path, &mut on_prompt).await?;
        }

        // 2. Local SSH agent (Unix SSH_AUTH_SOCK / Windows OpenSSH named pipe or Pageant).
        if !authenticated {
            authenticated = try_ssh_agent(&mut handle, &config.username).await;
        }

        // 3. Default unencrypted keys in ~/.ssh/ (when no explicit key was requested).
        if !authenticated
            && config.identity_file.is_none()
            && let Some(home) = dirs::home_dir()
        {
            for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
                let candidate = home.join(".ssh").join(name);
                if candidate.is_file()
                    && let Ok(key) = russh::keys::load_secret_key(&candidate, None)
                    && authenticate_with_key(&mut handle, &config.username, key)
                        .await
                        .unwrap_or(false)
                {
                    authenticated = true;
                    break;
                }
            }
        }

        // 4. Initial password if supplied (e.g. from keychain or launch URI).
        if !authenticated && let Some(pw) = initial_password.as_deref().filter(|s| !s.is_empty()) {
            authenticated = handle
                .authenticate_password(&config.username, pw)
                .await
                .map_err(|e| TransportError::Russh(e.to_string()))?
                .success();
        }

        // 5. Keyboard-interactive authentication (PAM / 2FA / OTP).
        if !authenticated {
            authenticated =
                try_keyboard_interactive(&mut handle, &config.username, &mut on_prompt).await?;
        }

        // 6. Interactive password prompt fallback (up to 2 attempts).
        if !authenticated {
            for attempt in 0..2 {
                let msg = if attempt == 0 {
                    None
                } else {
                    Some("Authentication failed, please try again.".to_owned())
                };
                let Some(pw) = on_prompt(SshAuthPrompt {
                    prompt: format!("SSH password for {}@{}:", config.username, config.host),
                    message: msg,
                    echo: false,
                })
                .await
                else {
                    return Err(TransportError::AuthFailed(
                        "SSH authentication cancelled".into(),
                    ));
                };
                if handle
                    .authenticate_password(&config.username, &pw)
                    .await
                    .map_err(|e| TransportError::Russh(e.to_string()))?
                    .success()
                {
                    authenticated = true;
                    break;
                }
            }
        }

        if !authenticated {
            return Err(TransportError::AuthFailed(
                "SSH authentication rejected".into(),
            ));
        }

        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| TransportError::Russh(e.to_string()))?;
        channel
            .exec(true, config.bridge_command.as_bytes())
            .await
            .map_err(|e| TransportError::Russh(e.to_string()))?;

        let stream = channel.into_stream();
        let (reader, writer) = tokio::io::split(stream);
        let session = crate::ssh::bridge_io_to_session(writer, reader, None, None);
        let tx_watch = session.tx.clone();
        tokio::spawn(async move {
            tx_watch.closed().await;
            drop(handle);
        });
        Ok(session)
    }

    async fn authenticate_with_key(
        handle: &mut russh::client::Handle<ClientHandler>,
        username: &str,
        key: russh::keys::PrivateKey,
    ) -> Result<bool, TransportError> {
        let hash_alg = if key.algorithm().is_rsa() {
            handle
                .best_supported_rsa_hash()
                .await
                .ok()
                .flatten()
                .flatten()
        } else {
            None
        };
        let key_with_alg = russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg);
        Ok(handle
            .authenticate_publickey(username, key_with_alg)
            .await
            .map_err(|e| TransportError::Russh(e.to_string()))?
            .success())
    }

    async fn try_key_file<PR, PRFut>(
        handle: &mut russh::client::Handle<ClientHandler>,
        username: &str,
        key_path: &std::path::Path,
        on_prompt: &mut PR,
    ) -> Result<bool, TransportError>
    where
        PR: FnMut(SshAuthPrompt) -> PRFut + Send,
        PRFut: Future<Output = Option<String>> + Send,
    {
        match russh::keys::load_secret_key(key_path, None) {
            Ok(key) => authenticate_with_key(handle, username, key).await,
            Err(_) => {
                let Some(passphrase) = on_prompt(SshAuthPrompt {
                    prompt: format!("Passphrase for {}:", key_path.display()),
                    message: None,
                    echo: false,
                })
                .await
                else {
                    return Ok(false);
                };
                let key = russh::keys::load_secret_key(key_path, Some(&passphrase))
                    .map_err(|e| TransportError::AuthFailed(format!("failed to load key: {e}")))?;
                authenticate_with_key(handle, username, key).await
            }
        }
    }

    async fn try_ssh_agent(
        handle: &mut russh::client::Handle<ClientHandler>,
        username: &str,
    ) -> bool {
        #[cfg(unix)]
        let Ok(mut agent) = russh::keys::agent::client::AgentClient::connect_env().await else {
            return false;
        };
        #[cfg(windows)]
        let Ok(mut agent) = connect_windows_agent().await else {
            return false;
        };
        #[cfg(not(any(unix, windows)))]
        return false;

        #[cfg(any(unix, windows))]
        {
            if let Some(binding) = handle.agent_session_binding() {
                let _ = agent.bind_session(binding, false).await;
            }
            let Ok(identities) = agent.request_identities().await else {
                return false;
            };
            for identity in identities {
                let res = match identity {
                    russh::keys::agent::AgentIdentity::PublicKey { key, .. } => {
                        let hash_alg = if key.algorithm().is_rsa() {
                            handle
                                .best_supported_rsa_hash()
                                .await
                                .ok()
                                .flatten()
                                .flatten()
                        } else {
                            None
                        };
                        handle
                            .authenticate_publickey_with(username, key, hash_alg, &mut agent)
                            .await
                    }
                    russh::keys::agent::AgentIdentity::Certificate { certificate, .. } => {
                        let hash_alg = if certificate.algorithm().is_rsa() {
                            handle
                                .best_supported_rsa_hash()
                                .await
                                .ok()
                                .flatten()
                                .flatten()
                        } else {
                            None
                        };
                        handle
                            .authenticate_certificate_with(
                                username,
                                certificate,
                                hash_alg,
                                &mut agent,
                            )
                            .await
                    }
                };
                if res.map(|r| r.success()).unwrap_or(false) {
                    return true;
                }
            }
            false
        }
    }

    #[cfg(windows)]
    async fn connect_windows_agent() -> Result<
        russh::keys::agent::client::AgentClient<
            Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>,
        >,
        (),
    > {
        if let Ok(client) = russh::keys::agent::client::AgentClient::connect_named_pipe(
            r"\\.\pipe\openssh-ssh-agent",
        )
        .await
        {
            return Ok(client.dynamic());
        }
        if let Ok(client) = russh::keys::agent::client::AgentClient::connect_pageant().await {
            return Ok(client.dynamic());
        }
        Err(())
    }

    async fn try_keyboard_interactive<PR, PRFut>(
        handle: &mut russh::client::Handle<ClientHandler>,
        username: &str,
        on_prompt: &mut PR,
    ) -> Result<bool, TransportError>
    where
        PR: FnMut(SshAuthPrompt) -> PRFut + Send,
        PRFut: Future<Output = Option<String>> + Send,
    {
        use russh::client::KeyboardInteractiveAuthResponse;

        let mut resp = match handle
            .authenticate_keyboard_interactive_start(username, None)
            .await
        {
            Ok(r) => r,
            Err(_) => return Ok(false),
        };

        for _ in 0..6 {
            match resp {
                KeyboardInteractiveAuthResponse::Success => return Ok(true),
                KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
                KeyboardInteractiveAuthResponse::InfoRequest {
                    name,
                    instructions,
                    prompts,
                } => {
                    let mut answers = Vec::with_capacity(prompts.len());
                    let banner = [name.trim(), instructions.trim()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    for p in prompts {
                        let Some(ans) = on_prompt(SshAuthPrompt {
                            prompt: p.prompt,
                            message: (!banner.is_empty()).then(|| banner.clone()),
                            echo: p.echo,
                        })
                        .await
                        else {
                            return Ok(false);
                        };
                        answers.push(ans);
                    }
                    resp = handle
                        .authenticate_keyboard_interactive_respond(answers)
                        .await
                        .map_err(|e| TransportError::Russh(e.to_string()))?;
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssh_config_host_blocks_and_ports() {
        let cfg = r#"
Host prod-*
    User deploy
    Port 2222

Host web-01
    HostName 10.20.30.40
    User ops
"#;
        let m1 = lookup_ssh_config_host(cfg, "prod-api");
        assert_eq!(m1.user.as_deref(), Some("deploy"));
        assert_eq!(m1.port, Some(2222));
        assert_eq!(m1.hostname, None);

        let m2 = lookup_ssh_config_host(cfg, "web-01");
        assert_eq!(m2.hostname.as_deref(), Some("10.20.30.40"));
        assert_eq!(m2.user.as_deref(), Some("ops"));

        let parsed = resolve_ssh_target("alice@[2001:db8::1]:2200", None, None).unwrap();
        assert_eq!(parsed.username, "alice");
        assert_eq!(parsed.host, "2001:db8::1");
        assert_eq!(parsed.port, 2200);
    }
}
