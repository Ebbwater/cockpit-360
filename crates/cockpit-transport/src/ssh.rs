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
    /// TCP connection timeout in seconds (`-o ConnectTimeout=...`).
    pub connect_timeout_secs: u64,
    /// Disable interactive SSH prompts (`-o BatchMode=yes`).
    pub batch_mode: bool,
    /// OpenSSH `StrictHostKeyChecking` policy (defaults to `Some("accept-new")`).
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
            connect_timeout_secs: 15,
            batch_mode: false,
            strict_host_key_checking: Some("accept-new".to_owned()),
        }
    }
}

/// Connects to a remote host by spawning `ssh -T <target> cockpit-bridge` and wrapping
/// its stdio pipes in [`CockpitCodec`].
///
/// Automatically respects `~/.ssh/config`, SSH agents, and Tailscale SSH without
/// requiring any custom server-side daemon or open ports beyond SSH.
pub async fn connect_ssh(config: SshConfig) -> Result<CockpitSession, TransportError> {
    let target = config.target.trim();
    if target.is_empty() {
        return Err(TransportError::EmptyTarget);
    }

    let ssh_bin = resolve_ssh_binary(&config.ssh_binary);
    let mut cmd = Command::new(&ssh_bin);
    cmd.arg("-T")
        .arg("-o")
        .arg(format!("ConnectTimeout={}", config.connect_timeout_secs));
    if let Some(policy) = &config.strict_host_key_checking {
        cmd.arg("-o").arg(format!("StrictHostKeyChecking={policy}"));
    }
    if config.batch_mode {
        cmd.arg("-o").arg("BatchMode=yes");
    }
    if let Some(port) = config.port {
        cmd.arg("-p").arg(port.to_string());
    }
    if let Some(identity) = &config.identity_file {
        cmd.arg("-i").arg(identity);
    }
    for arg in &config.extra_args {
        cmd.arg(arg);
    }
    cmd.arg(target).arg(&config.bridge_command);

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
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| dir.join(name).is_file())
    })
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

    let stdin = child.stdin.take().ok_or_else(|| {
        TransportError::Io(std::io::Error::other("child stdin pipe unavailable"))
    })?;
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

/// Optional pure-Rust `russh` native SSH fallback (enabled via Cargo feature `russh`).
#[cfg(feature = "russh")]
pub mod native_russh {
    use std::path::PathBuf;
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

    struct ClientHandler {
        host: String,
        port: u16,
        strict_host_key: bool,
    }

    impl russh::client::Handler for ClientHandler {
        type Error = russh::Error;

        async fn check_server_key(
            &mut self,
            server_public_key: &russh::keys::PublicKeyOrCertificate,
        ) -> Result<bool, Self::Error> {
            if !self.strict_host_key {
                return Ok(true);
            }
            let pk = server_public_key.public_key();
            match russh::keys::check_known_hosts(&self.host, self.port, &pk) {
                Ok(trusted) => Ok(trusted),
                Err(_) => Ok(false),
            }
        }
    }

    /// Connects directly using pure-Rust `russh` and executes `cockpit-bridge` over an exec channel.
    pub async fn connect_russh(
        config: RusshConfig,
        password: Option<&str>,
    ) -> Result<CockpitSession, TransportError> {
        let ssh_config = Arc::new(russh::client::Config::default());
        let handler = ClientHandler {
            host: config.host.clone(),
            port: config.port,
            strict_host_key: config.strict_host_key,
        };
        let mut handle = russh::client::connect(ssh_config, (config.host.as_str(), config.port), handler)
            .await
            .map_err(|e| TransportError::Russh(e.to_string()))?;

        let auth_ok = if let Some(key_path) = &config.identity_file {
            let key = russh::keys::load_secret_key(key_path, password)
                .map_err(|e| TransportError::AuthFailed(format!("failed to load key: {e}")))?;
            let key_with_alg = russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), None);
            handle
                .authenticate_publickey(&config.username, key_with_alg)
                .await
                .map_err(|e| TransportError::Russh(e.to_string()))?
                .success()
        } else if let Some(pw) = password {
            handle
                .authenticate_password(&config.username, pw)
                .await
                .map_err(|e| TransportError::Russh(e.to_string()))?
                .success()
        } else {
            return Err(TransportError::AuthFailed(
                "russh fallback requires identity_file or password auth".into(),
            ));
        };
        if !auth_ok {
            return Err(TransportError::AuthFailed("SSH authentication rejected".into()));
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
        // Keep handle alive until session closes by spawning a background drop holder.
        tokio::spawn(async move {
            let _keep_alive = handle;
            futures_util::future::pending::<()>().await;
        });
        Ok(session)
    }
}
