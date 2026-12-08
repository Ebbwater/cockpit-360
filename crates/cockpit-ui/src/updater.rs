#[cfg(not(feature = "store"))]
use std::fmt::Write as _;
#[cfg(not(feature = "store"))]
use std::fs;
#[cfg(not(feature = "store"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(not(feature = "store"))]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(feature = "store"))]
use serde::Deserialize;
#[cfg(not(feature = "store"))]
use sha2::{Digest, Sha256};
#[cfg(not(feature = "store"))]
use tokio::process::Command;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_REPO: &str = "Ebbwater/cockpit-360";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallTarget {
    MacAppBundle { app_dir: PathBuf },
    StandaloneBinary { exe_path: PathBuf },
    MicrosoftStoreManaged,
    ManualOnly { reason: String },
}

impl InstallTarget {
    pub fn label(&self) -> &'static str {
        match self {
            Self::MacAppBundle { .. } => "macOS App Bundle",
            Self::StandaloneBinary { .. } => "Standalone Binary",
            Self::MicrosoftStoreManaged => "Microsoft Store (MSIX)",
            Self::ManualOnly { .. } => "Manual / Source Build",
        }
    }

    pub fn can_self_update(&self) -> bool {
        matches!(
            self,
            Self::MacAppBundle { .. } | Self::StandaloneBinary { .. }
        )
    }
}

#[cfg(not(feature = "store"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub sha256_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub manifest_url: Option<String>,
    pub manifest_sig_url: Option<String>,
}

#[cfg(not(feature = "store"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppUpdateStatus {
    Idle,
    Checking,
    UpToDate {
        checked_version: String,
    },
    Available(ReleaseInfo),
    Downloading {
        version: String,
    },
    Installed {
        version: String,
        target: InstallTarget,
    },
    Error(String),
}

#[cfg(not(feature = "store"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Semver {
    major: u64,
    minor: u64,
    patch: u64,
    is_prerelease: bool,
}

#[cfg(not(feature = "store"))]
fn parse_semver(raw: &str) -> Option<Semver> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let (core, is_prerelease) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(Semver {
        major,
        minor,
        patch,
        is_prerelease,
    })
}

#[cfg(not(feature = "store"))]
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    match (cand.major, cand.minor, cand.patch).cmp(&(cur.major, cur.minor, cur.patch)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cur.is_prerelease && !cand.is_prerelease,
    }
}

#[cfg(not(feature = "store"))]
pub fn expected_asset_name() -> Option<&'static str> {
    expected_asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

#[cfg(not(feature = "store"))]
pub fn expected_assets_for(os: &str, arch: &str) -> &'static [&'static str] {
    match (os, arch) {
        ("macos", "aarch64") => &["Cockpit-360-macOS.zip", "Cockpit-360-macOS-arm64.zip"],
        ("macos", "x86_64") => &["Cockpit-360-macOS-x86_64.zip", "Cockpit-360-macOS.zip"],
        ("windows", "x86_64") => &["Cockpit-360-Windows-x86_64.zip"],
        ("windows", "aarch64") => &[
            "Cockpit-360-Windows-arm64.zip",
            "Cockpit-360-Windows-x86_64.zip",
        ],
        ("linux", "x86_64") => &["Cockpit-360-Linux-x86_64.tar.gz"],
        ("linux", "aarch64") => &["Cockpit-360-Linux-arm64.tar.gz"],
        _ => &[],
    }
}

#[cfg(not(feature = "store"))]
pub fn expected_asset_for(os: &str, arch: &str) -> Option<&'static str> {
    expected_assets_for(os, arch).first().copied()
}

fn endpoint_for(allow_override: bool, override_value: Option<&str>, default_url: &str) -> String {
    if allow_override && let Some(val) = override_value.map(str::trim).filter(|s| !s.is_empty()) {
        return val.to_owned();
    }
    default_url.to_owned()
}

pub fn configured_repo() -> String {
    let env_repo = std::env::var("COCKPIT360_REPO").ok();
    endpoint_for(cfg!(debug_assertions), env_repo.as_deref(), DEFAULT_REPO)
}

#[cfg(not(feature = "store"))]
pub fn update_api_url() -> String {
    let default_url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        configured_repo()
    );
    let env_url = std::env::var("COCKPIT360_UPDATE_API_URL").ok();
    endpoint_for(cfg!(debug_assertions), env_url.as_deref(), &default_url)
}

#[cfg(not(feature = "store"))]
pub fn is_trusted_release_asset_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.host_str() == Some("github.com")
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

#[cfg(not(feature = "store"))]
pub fn releases_page_url() -> String {
    let default_url = format!("https://github.com/{DEFAULT_REPO}/releases");
    let custom_url = format!("https://github.com/{}/releases", configured_repo());
    endpoint_for(cfg!(debug_assertions), Some(&custom_url), &default_url)
}

#[cfg(not(feature = "store"))]
pub fn mac_curl_install_command() -> String {
    format!(
        "curl -fsSL https://raw.githubusercontent.com/{}/main/deploy/mac/install.sh | bash",
        configured_repo()
    )
}

pub fn detect_install_target() -> InstallTarget {
    #[cfg(feature = "store")]
    {
        InstallTarget::MicrosoftStoreManaged
    }
    #[cfg(not(feature = "store"))]
    {
        let Ok(exe) = std::env::current_exe() else {
            return InstallTarget::ManualOnly {
                reason: "Could not locate current executable path".into(),
            };
        };
        let canonical = fs::canonicalize(&exe).unwrap_or(exe);
        detect_install_target_from_path(&canonical, std::env::consts::OS, std::env::consts::ARCH)
    }
}

#[cfg(not(feature = "store"))]
pub fn detect_install_target_from_path(exe: &Path, os: &str, arch: &str) -> InstallTarget {
    if expected_asset_for(os, arch).is_none() {
        return InstallTarget::ManualOnly {
            reason: format!("No prebuilt release archive for {os}/{arch}"),
        };
    }

    if os == "windows" {
        let lower = exe.to_string_lossy().to_ascii_lowercase();
        if lower.contains("\\windowsapps\\") || lower.contains("/windowsapps/") {
            return InstallTarget::MicrosoftStoreManaged;
        }
        return InstallTarget::StandaloneBinary {
            exe_path: exe.to_path_buf(),
        };
    }

    if os == "macos" {
        if let Some(app_dir) = mac_app_bundle_for_exe(exe) {
            return InstallTarget::MacAppBundle { app_dir };
        }
        return InstallTarget::ManualOnly {
            reason: "Running outside a Cockpit 360.app bundle; use the curl installer to update /Applications/Cockpit 360.app".into(),
        };
    }

    InstallTarget::StandaloneBinary {
        exe_path: exe.to_path_buf(),
    }
}

#[cfg(not(feature = "store"))]
pub fn mac_app_bundle_for_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    if app_dir.extension()?.to_str()? == "app" {
        Some(app_dir.to_path_buf())
    } else {
        None
    }
}

/// Removes leftover `.old` executable left behind by a prior Windows self-update.
#[cfg(not(feature = "store"))]
pub fn cleanup_stale_old_binary() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old = old_backup_path(&exe);
    if old.is_file() {
        let _ = fs::remove_file(old);
    }
}

#[cfg(not(feature = "store"))]
fn old_backup_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

#[cfg(not(feature = "store"))]
#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[cfg(not(feature = "store"))]
#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

#[cfg(not(feature = "store"))]
pub fn parse_github_release(
    json_bytes: &[u8],
    os: &str,
    arch: &str,
) -> Result<ReleaseInfo, String> {
    let rel: GithubRelease =
        serde_json::from_slice(json_bytes).map_err(|e| format!("Invalid release JSON: {e}"))?;
    let candidates = expected_assets_for(os, arch);
    let mut asset_name = None;
    let mut asset_url = None;
    let mut sha256_url = None;
    let mut expected_sha256 = None;
    let mut manifest_url = None;
    let mut manifest_sig_url = None;

    for &target_name in candidates {
        if let Some(a) = rel.assets.iter().find(|a| a.name == target_name) {
            if !is_trusted_release_asset_url(&a.browser_download_url) {
                return Err(format!("Untrusted release asset URL for {target_name}"));
            }
            asset_name = Some(a.name.clone());
            asset_url = Some(a.browser_download_url.clone());
            if let Some(d) = &a.digest
                && let Some(hex) = d.strip_prefix("sha256:")
                && hex.len() == 64
                && hex.chars().all(|c| c.is_ascii_hexdigit())
            {
                expected_sha256 = Some(hex.to_ascii_lowercase());
            }
            let sha_name = format!("{target_name}.sha256");
            if let Some(sa) = rel.assets.iter().find(|a| a.name == sha_name) {
                if !is_trusted_release_asset_url(&sa.browser_download_url) {
                    return Err(format!("Untrusted release checksum URL for {sha_name}"));
                }
                sha256_url = Some(sa.browser_download_url.clone());
            }
            break;
        }
    }

    if let Some(m) = rel.assets.iter().find(|a| a.name == "SHA256SUMS") {
        if !is_trusted_release_asset_url(&m.browser_download_url) {
            return Err("Untrusted release manifest URL for SHA256SUMS".to_owned());
        }
        manifest_url = Some(m.browser_download_url.clone());
    }
    if let Some(ms) = rel.assets.iter().find(|a| a.name == "SHA256SUMS.sig") {
        if !is_trusted_release_asset_url(&ms.browser_download_url) {
            return Err("Untrusted release signature URL for SHA256SUMS.sig".to_owned());
        }
        manifest_sig_url = Some(ms.browser_download_url.clone());
    }

    let html_url = if is_trusted_release_asset_url(&rel.html_url) {
        rel.html_url
    } else {
        String::new()
    };

    let version = rel
        .tag_name
        .trim()
        .strip_prefix('v')
        .unwrap_or(rel.tag_name.trim())
        .to_owned();

    Ok(ReleaseInfo {
        version,
        tag_name: rel.tag_name,
        html_url,
        notes: rel.body,
        asset_name,
        asset_url,
        sha256_url,
        expected_sha256,
        manifest_url,
        manifest_sig_url,
    })
}

#[cfg(not(feature = "store"))]
pub fn parse_sha256_file(text: &str, expected_filename: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        if let Some(name) = parts.next() {
            let clean_name = name.trim_start_matches('*');
            if clean_name == expected_filename
                || clean_name.ends_with(&format!("/{expected_filename}"))
            {
                return Some(hash.to_ascii_lowercase());
            }
        } else {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(not(feature = "store"))]
pub fn resolve_release_sha256(
    info: &ReleaseInfo,
    sidecar_text: Option<&str>,
) -> Result<String, String> {
    let release_hash = info
        .expected_sha256
        .as_deref()
        .map(str::trim)
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let sidecar_hash = match (sidecar_text, info.asset_name.as_deref()) {
        (Some(text), Some(asset_name)) => parse_sha256_file(text, asset_name),
        _ => None,
    };
    if let Some(hex) = release_hash {
        if let Some(sidecar) = sidecar_hash
            && sidecar != hex
        {
            return Err("Release SHA-256 digest and .sha256 sidecar disagree".to_owned());
        }
        return Ok(hex);
    }
    if let Some(hex) = sidecar_hash {
        return Ok(hex);
    }
    Err("Release has no verifiable SHA-256 digest".to_owned())
}

/// Pinned Ed25519 public keys trusted to sign release `SHA256SUMS` manifests.
/// Multiple entries support overlap windows during key rotation.
#[cfg(not(feature = "store"))]
pub const RELEASE_PUBLIC_KEYS: &[[u8; 32]] = &[[
    0xb4, 0x74, 0x19, 0x0c, 0xd5, 0x0d, 0x48, 0x10, 0x2d, 0x03, 0x3d, 0xcf, 0xb4, 0xa5, 0xa0, 0xfb,
    0x75, 0xc9, 0x58, 0xe3, 0x2b, 0xc8, 0xd6, 0x4a, 0x8e, 0x84, 0xcd, 0x5e, 0x9c, 0x2e, 0xcb, 0xad,
]];

#[cfg(not(feature = "store"))]
fn parse_hex_pubkey(raw: &str) -> Result<[u8; 32], String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Ed25519 public key override must be 64 hex characters".to_owned());
    }
    let mut out = [0u8; 32];
    for (idx, dst) in out.iter_mut().enumerate() {
        let hex_pair = &trimmed[idx * 2..idx * 2 + 2];
        *dst = u8::from_str_radix(hex_pair, 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(not(feature = "store"))]
pub fn active_release_public_keys(
    allow_override: bool,
    override_hex: Option<&str>,
) -> Result<Vec<[u8; 32]>, String> {
    if allow_override && let Some(raw) = override_hex.map(str::trim).filter(|s| !s.is_empty()) {
        return raw.split(',').map(parse_hex_pubkey).collect();
    }
    Ok(RELEASE_PUBLIC_KEYS.to_vec())
}

#[cfg(not(feature = "store"))]
pub fn verify_signed_manifest(
    manifest_bytes: &[u8],
    sig_b64: &str,
    pubkeys: &[[u8; 32]],
    asset_name: &str,
    expected_sha256: &str,
) -> Result<(), String> {
    use base64::Engine as _;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    if pubkeys.is_empty() {
        return Err("No embedded release public keys configured".to_owned());
    }
    let sig_raw = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|e| format!("Invalid release signature encoding: {e}"))?;
    let sig_arr: [u8; 64] = sig_raw
        .try_into()
        .map_err(|_| "Release signature must be 64 bytes".to_owned())?;
    let sig = Signature::from_bytes(&sig_arr);

    let verified = pubkeys.iter().any(|pk| {
        VerifyingKey::from_bytes(pk).is_ok_and(|vk| vk.verify(manifest_bytes, &sig).is_ok())
    });
    if !verified {
        return Err("Release manifest Ed25519 signature verification failed".to_owned());
    }

    let manifest_text = std::str::from_utf8(manifest_bytes)
        .map_err(|_| "Release manifest is not valid UTF-8".to_owned())?;
    let signed_hash = parse_sha256_file(manifest_text, asset_name)
        .ok_or_else(|| format!("Signed manifest lacks entry for {asset_name}"))?;
    if signed_hash != expected_sha256.to_ascii_lowercase() {
        return Err("Archive SHA-256 does not match signed manifest".to_owned());
    }
    Ok(())
}

#[cfg(not(feature = "store"))]
async fn fetch_trusted_https_bytes(curl: &str, url: &str, label: &str) -> Result<Vec<u8>, String> {
    if !is_trusted_release_asset_url(url) {
        return Err(format!("Untrusted {label} URL: {url}"));
    }
    let mut cmd = Command::new(curl);
    configure_hidden_command(&mut cmd);
    cmd.args([
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-time",
        "15",
        url,
    ]);
    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to fetch {label}: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("Failed to download {label} (curl exited {})", out.status)
        } else {
            format!("Failed to download {label}: {stderr}")
        });
    }
    Ok(out.stdout)
}

#[cfg(not(feature = "store"))]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest.as_slice() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(not(feature = "store"))]
pub fn verify_sha256_file(path: &Path, expected_hex: &str) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed to read downloaded archive: {e}"))?;
    let actual = sha256_hex(&bytes);
    if actual != expected_hex.to_ascii_lowercase() {
        return Err(format!(
            "SHA-256 mismatch: expected {expected_hex}, got {actual}"
        ));
    }
    Ok(())
}

#[cfg(not(feature = "store"))]
fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

#[cfg(not(feature = "store"))]
fn resolve_curl_binary() -> String {
    #[cfg(windows)]
    {
        let sys = std::env::var("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("curl.exe");
        if sys.is_file() {
            return sys.to_string_lossy().into_owned();
        }
    }
    "curl".to_owned()
}

#[cfg(not(feature = "store"))]
pub async fn check_for_update() -> Result<AppUpdateStatus, String> {
    let api_url = update_api_url();

    let curl = resolve_curl_binary();
    let mut cmd = Command::new(&curl);
    configure_hidden_command(&mut cmd);
    cmd.args([
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-time",
        "10",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &format!("User-Agent: cockpit-360/{CURRENT_VERSION}"),
        &api_url,
    ]);

    let out = cmd.output().await.map_err(|e| {
        format!(
            "Failed to run curl to check updates ({e}). You can check {releases}",
            releases = releases_page_url()
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("Update check failed (curl exited {})", out.status)
        } else {
            format!("Update check failed: {stderr}")
        });
    }

    let info = parse_github_release(&out.stdout, std::env::consts::OS, std::env::consts::ARCH)?;
    if is_newer_version(CURRENT_VERSION, &info.version) {
        Ok(AppUpdateStatus::Available(info))
    } else {
        Ok(AppUpdateStatus::UpToDate {
            checked_version: info.version,
        })
    }
}

#[cfg(not(feature = "store"))]
struct TempWorkDir(PathBuf);

#[cfg(not(feature = "store"))]
impl TempWorkDir {
    fn new(prefix: &str) -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(not(feature = "store"))]
impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(not(feature = "store"))]
pub async fn download_and_install_update(info: &ReleaseInfo) -> Result<InstallTarget, String> {
    let target = detect_install_target();
    if !target.can_self_update() {
        return Err(match &target {
            InstallTarget::MicrosoftStoreManaged => {
                "Updates are managed automatically by the Microsoft Store.".into()
            }
            InstallTarget::ManualOnly { reason } => reason.clone(),
            _ => "Self-update is unavailable for this installation.".into(),
        });
    }

    let asset_url = info
        .asset_url
        .as_deref()
        .ok_or_else(|| "Release has no matching binary asset for this platform".to_owned())?;
    if !is_trusted_release_asset_url(asset_url) {
        return Err(format!("Untrusted release asset URL: {asset_url}"));
    }
    let asset_name = info
        .asset_name
        .as_deref()
        .unwrap_or("cockpit-360-update.archive");

    let work = TempWorkDir::new("cockpit360-update")?;
    let archive_path = work.path().join(asset_name);

    let curl = resolve_curl_binary();
    let mut dl = Command::new(&curl);
    configure_hidden_command(&mut dl);
    dl.args([
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--retry",
        "2",
        "--max-time",
        "120",
        "-o",
    ])
    .arg(&archive_path)
    .arg(asset_url);
    let dl_out = dl
        .output()
        .await
        .map_err(|e| format!("Failed to launch curl for download: {e}"))?;
    if !dl_out.status.success() {
        let err = String::from_utf8_lossy(&dl_out.stderr).trim().to_owned();
        return Err(format!("Failed to download release archive: {err}"));
    }

    // Require a verifiable SHA-256 via release asset digest or .sha256 sidecar before extraction.
    let mut sidecar_text: Option<String> = None;
    if let Some(sha_url) = &info.sha256_url {
        if !is_trusted_release_asset_url(sha_url) {
            return Err(format!("Untrusted release checksum URL: {sha_url}"));
        }
        if let Ok(bytes) = fetch_trusted_https_bytes(&curl, sha_url, "release checksum").await {
            sidecar_text = Some(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    let hex = resolve_release_sha256(info, sidecar_text.as_deref())?;
    verify_sha256_file(&archive_path, &hex)?;

    let env_pubkeys = std::env::var("COCKPIT360_RELEASE_PUBKEY").ok();
    let pubkeys = active_release_public_keys(cfg!(debug_assertions), env_pubkeys.as_deref())?;
    if !pubkeys.is_empty() {
        let manifest_url = info
            .manifest_url
            .as_deref()
            .ok_or_else(|| "Release has no signed SHA256SUMS manifest".to_owned())?;
        let manifest_sig_url = info
            .manifest_sig_url
            .as_deref()
            .ok_or_else(|| "Release has no SHA256SUMS.sig signature".to_owned())?;
        let manifest_bytes =
            fetch_trusted_https_bytes(&curl, manifest_url, "release manifest").await?;
        let sig_bytes =
            fetch_trusted_https_bytes(&curl, manifest_sig_url, "release manifest signature")
                .await?;
        let sig_text = String::from_utf8_lossy(&sig_bytes);
        let signed_asset = info.asset_name.as_deref().ok_or_else(|| {
            "Release lacks an asset filename for signature verification".to_owned()
        })?;
        verify_signed_manifest(&manifest_bytes, &sig_text, &pubkeys, signed_asset, &hex)?;
    }

    let extract_dir = work.path().join("extract");
    fs::create_dir_all(&extract_dir)
        .map_err(|e| format!("Failed to create extract directory: {e}"))?;

    match &target {
        InstallTarget::MacAppBundle { app_dir } => {
            install_macos_bundle(&archive_path, &extract_dir, app_dir).await?;
        }
        InstallTarget::StandaloneBinary { exe_path } => {
            if cfg!(windows) {
                install_windows_exe(&archive_path, &extract_dir, exe_path).await?;
            } else {
                install_linux_binary(&archive_path, &extract_dir, exe_path).await?;
            }
        }
        _ => unreachable!(),
    }

    Ok(target)
}

#[cfg(not(feature = "store"))]
async fn install_macos_bundle(
    archive_path: &Path,
    extract_dir: &Path,
    app_dir: &Path,
) -> Result<(), String> {
    let mut ditto_x = Command::new("ditto");
    ditto_x
        .args(["-x", "-k"])
        .arg(archive_path)
        .arg(extract_dir);
    let out = ditto_x
        .output()
        .await
        .map_err(|e| format!("ditto extract failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ditto extract failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }

    let new_app = extract_dir.join("Cockpit 360.app");
    if !new_app.is_dir() {
        return Err("Extracted archive does not contain Cockpit 360.app".into());
    }

    let verify = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&new_app)
        .output()
        .await
        .map_err(|e| format!("codesign verify failed: {e}"))?;
    if !verify.status.success() {
        return Err(format!(
            "Downloaded Cockpit 360.app failed code signature check: {}",
            String::from_utf8_lossy(&verify.stderr).trim()
        ));
    }

    let parent = app_dir
        .parent()
        .ok_or_else(|| "Invalid macOS .app parent directory".to_owned())?;
    let probe = parent.join(format!(".cockpit360-write-test-{}", std::process::id()));
    if fs::write(&probe, b"").is_err() {
        return Err(format!(
            "{} is not writable without admin privileges. Update via Terminal instead:\n{}",
            parent.display(),
            mac_curl_install_command()
        ));
    }
    let _ = fs::remove_file(&probe);

    let backup = parent.join(format!(".Cockpit 360.app.bak-{}", std::process::id()));
    let _ = fs::remove_dir_all(&backup);
    if app_dir.exists() {
        fs::rename(app_dir, &backup)
            .map_err(|e| format!("Failed to stage existing app backup: {e}"))?;
    }

    let copy_res = Command::new("ditto")
        .arg(&new_app)
        .arg(app_dir)
        .output()
        .await;
    match copy_res {
        Ok(o) if o.status.success() => {
            let _ = fs::remove_dir_all(&backup);
            Ok(())
        }
        other => {
            let _ = fs::remove_dir_all(app_dir);
            if backup.exists() {
                let _ = fs::rename(&backup, app_dir);
            }
            let detail = match other {
                Ok(o) => String::from_utf8_lossy(&o.stderr).trim().to_owned(),
                Err(e) => e.to_string(),
            };
            Err(format!("Failed to install updated app bundle: {detail}"))
        }
    }
}

#[cfg(not(feature = "store"))]
async fn install_windows_exe(
    archive_path: &Path,
    extract_dir: &Path,
    exe_path: &Path,
) -> Result<(), String> {
    let mut tar_cmd = Command::new("tar");
    configure_hidden_command(&mut tar_cmd);
    tar_cmd
        .arg("-xf")
        .arg(archive_path)
        .arg("-C")
        .arg(extract_dir);
    let out = tar_cmd
        .output()
        .await
        .map_err(|e| format!("Failed to extract Windows archive via tar: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Failed to extract archive: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }

    let new_exe = find_file_named(extract_dir, "cockpit-360.exe")
        .ok_or_else(|| "cockpit-360.exe not found inside update archive".to_owned())?;

    let backup = old_backup_path(exe_path);
    let _ = fs::remove_file(&backup);
    fs::rename(exe_path, &backup).map_err(|e| {
        format!(
            "Cannot replace {} (directory may require Administrator permissions): {e}",
            exe_path.display()
        )
    })?;

    if let Err(err) = fs::copy(&new_exe, exe_path) {
        let _ = fs::rename(&backup, exe_path);
        return Err(format!("Failed to write updated executable: {err}"));
    }
    Ok(())
}

#[cfg(not(feature = "store"))]
async fn install_linux_binary(
    archive_path: &Path,
    extract_dir: &Path,
    exe_path: &Path,
) -> Result<(), String> {
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(archive_path)
        .arg("-C")
        .arg(extract_dir)
        .output()
        .await
        .map_err(|e| format!("Failed to run tar: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "tar extract failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }

    let new_bin = find_file_named(extract_dir, "cockpit-360")
        .ok_or_else(|| "cockpit-360 binary not found inside update archive".to_owned())?;

    let parent = exe_path
        .parent()
        .ok_or_else(|| "Invalid executable parent directory".to_owned())?;
    let staged = parent.join(format!(".cockpit-360.new-{}", std::process::id()));
    fs::copy(&new_bin, &staged).map_err(|e| {
        format!(
            "Cannot write updated binary into {} ({e})",
            parent.display()
        )
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&staged);
            return Err(format!("Failed to mark updated binary executable: {e}"));
        }
    }

    if let Err(e) = fs::rename(&staged, exe_path) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Failed to replace executable: {e}"));
    }
    Ok(())
}

#[cfg(not(feature = "store"))]
fn find_file_named(root: &Path, file_name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some(file_name) {
            return Some(p);
        }
        if p.is_dir()
            && let Some(found) = find_file_named(&p, file_name)
        {
            return Some(found);
        }
    }
    None
}

#[cfg(not(feature = "store"))]
pub fn relaunch_current_app() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Failed to locate exe: {e}"))?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(exe)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to relaunch Cockpit 360: {e}"))
}

#[cfg(all(test, not(feature = "store")))]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prereleases() {
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.2.0", "v0.10.0"));
        assert!(is_newer_version("0.2.0-rc.1", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0-rc.1"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
        assert!(!is_newer_version("0.1.0", "not-a-version"));
    }

    #[test]
    fn parses_github_release_and_matches_platform_assets() {
        let payload = br#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/Ebbwater/cockpit-360/releases/tag/v0.2.0",
            "body": "Faster metrics + self-updater",
            "assets": [
                {
                    "name": "Cockpit-360-macOS.zip",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-macOS.zip",
                    "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                },
                {
                    "name": "Cockpit-360-macOS.zip.sha256",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-macOS.zip.sha256"
                },
                {
                    "name": "Cockpit-360-Linux-x86_64.tar.gz",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-Linux-x86_64.tar.gz"
                },
                {
                    "name": "Cockpit-360-Linux-arm64.tar.gz",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-Linux-arm64.tar.gz"
                },
                {
                    "name": "Cockpit-360-macOS-x86_64.zip",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-macOS-x86_64.zip"
                }
            ]
        }"#;

        let mac = parse_github_release(payload, "macos", "aarch64").unwrap();
        assert_eq!(mac.version, "0.2.0");
        assert_eq!(mac.asset_name.as_deref(), Some("Cockpit-360-macOS.zip"));
        assert_eq!(
            mac.sha256_url.as_deref(),
            Some(
                "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-macOS.zip.sha256"
            )
        );
        assert_eq!(
            mac.expected_sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );

        let mac_intel = parse_github_release(payload, "macos", "x86_64").unwrap();
        assert_eq!(
            mac_intel.asset_name.as_deref(),
            Some("Cockpit-360-macOS-x86_64.zip")
        );

        let linux = parse_github_release(payload, "linux", "x86_64").unwrap();
        assert_eq!(
            linux.asset_name.as_deref(),
            Some("Cockpit-360-Linux-x86_64.tar.gz")
        );

        let linux_arm = parse_github_release(payload, "linux", "aarch64").unwrap();
        assert_eq!(
            linux_arm.asset_name.as_deref(),
            Some("Cockpit-360-Linux-arm64.tar.gz")
        );
    }

    #[test]
    fn parses_sha256_sidecar_and_verifies_bytes() {
        let data = b"cockpit-360-binary";
        let hex = sha256_hex(data);
        let sidecar = format!("{hex}  Cockpit-360-macOS.zip\n");
        assert_eq!(
            parse_sha256_file(&sidecar, "Cockpit-360-macOS.zip").as_deref(),
            Some(hex.as_str())
        );
        assert_eq!(parse_sha256_file(&sidecar, "other.zip"), None);
    }

    #[test]
    fn detects_mac_app_bundle_and_windows_store_paths() {
        let mac_app = detect_install_target_from_path(
            Path::new("/Applications/Cockpit 360.app/Contents/MacOS/cockpit-360"),
            "macos",
            "aarch64",
        );
        assert_eq!(
            mac_app,
            InstallTarget::MacAppBundle {
                app_dir: PathBuf::from("/Applications/Cockpit 360.app"),
            }
        );

        let mac_dev = detect_install_target_from_path(
            Path::new("/Users/dev/cockpit/target/release/cockpit-360"),
            "macos",
            "aarch64",
        );
        assert!(matches!(mac_dev, InstallTarget::ManualOnly { .. }));

        let win_store = detect_install_target_from_path(
            Path::new(
                r"C:\Program Files\WindowsApps\Ebbwater.Cockpit360_0.1.0_x64\cockpit-360.exe",
            ),
            "windows",
            "x86_64",
        );
        assert_eq!(win_store, InstallTarget::MicrosoftStoreManaged);

        let win_standalone = detect_install_target_from_path(
            Path::new(r"C:\Users\alice\bin\cockpit-360.exe"),
            "windows",
            "x86_64",
        );
        assert!(matches!(
            win_standalone,
            InstallTarget::StandaloneBinary { .. }
        ));
    }

    fn test_release_info(digest: Option<&str>, asset: Option<&str>) -> ReleaseInfo {
        ReleaseInfo {
            version: "0.2.0".into(),
            tag_name: "v0.2.0".into(),
            html_url: String::new(),
            notes: String::new(),
            asset_name: asset.map(str::to_owned),
            asset_url: None,
            sha256_url: None,
            expected_sha256: digest.map(str::to_owned),
            manifest_url: None,
            manifest_sig_url: None,
        }
    }

    #[test]
    fn missing_digest_and_unparsable_sidecar_refuse_install() {
        let info = test_release_info(None, Some("Cockpit-360-Linux-x86_64.tar.gz"));
        let first = resolve_release_sha256(&info, None).unwrap_err();
        assert!(first.contains("no verifiable SHA-256"), "{first}");
        let second = resolve_release_sha256(&info, Some("not a checksum\n")).unwrap_err();
        assert!(second.contains("no verifiable SHA-256"), "{second}");
    }

    #[test]
    fn digest_from_release_or_sidecar_is_returned() {
        let hash = "a".repeat(64);
        let from_release = test_release_info(Some(&hash), None);
        assert_eq!(resolve_release_sha256(&from_release, None).unwrap(), hash);
        let from_sidecar = test_release_info(None, Some("Cockpit-360-Linux-x86_64.tar.gz"));
        let text = format!("{hash}  Cockpit-360-Linux-x86_64.tar.gz\n");
        assert_eq!(
            resolve_release_sha256(&from_sidecar, Some(&text)).unwrap(),
            hash
        );
    }

    #[test]
    fn trusted_asset_urls_are_accepted_and_others_rejected() {
        let good = "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.0/Cockpit-360-Linux-x86_64.tar.gz";
        assert!(is_trusted_release_asset_url(good));
        assert!(!is_trusted_release_asset_url(
            "http://github.com/Ebbwater/cockpit-360/x"
        ));
        assert!(!is_trusted_release_asset_url("file:///etc/passwd"));
        assert!(!is_trusted_release_asset_url(
            "https://evil.test/Cockpit-360-Linux-x86_64.tar.gz"
        ));
    }

    #[test]
    fn endpoint_override_is_ignored_when_overrides_are_disabled() {
        assert_eq!(
            endpoint_for(
                false,
                Some("https://evil.test/api"),
                "https://api.github.com/default"
            ),
            "https://api.github.com/default"
        );
        assert_eq!(
            endpoint_for(
                true,
                Some("https://fixture.test/api"),
                "https://api.github.com/default"
            ),
            "https://fixture.test/api"
        );
    }

    #[test]
    fn untrusted_asset_url_fails_release_parse() {
        let payload = br#"{
            "tag_name": "v0.2.0",
            "assets": [
                {
                    "name": "Cockpit-360-Linux-x86_64.tar.gz",
                    "browser_download_url": "https://evil.test/Cockpit-360-Linux-x86_64.tar.gz"
                }
            ]
        }"#;
        let err = parse_github_release(payload, "linux", "x86_64").unwrap_err();
        assert!(err.contains("Untrusted release asset URL"), "{err}");
    }

    #[test]
    fn signed_manifest_verifies_valid_key_and_rotation_list() {
        use base64::Engine as _;
        use ed25519_dalek::{Signer as _, SigningKey};

        let old_key = SigningKey::from_bytes(&[1u8; 32]);
        let new_key = SigningKey::from_bytes(&[2u8; 32]);
        let payload = b"0123456789abcdef0123456789abcdef  Cockpit-360-Linux-x86_64.tar.gz\n";
        let expected = sha256_hex(b"dummy");
        let manifest = format!("{expected}  Cockpit-360-Linux-x86_64.tar.gz\n");
        let _ = payload;
        let sig = new_key.sign(manifest.as_bytes());
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.to_bytes());

        let ring = [
            old_key.verifying_key().to_bytes(),
            new_key.verifying_key().to_bytes(),
        ];
        verify_signed_manifest(
            manifest.as_bytes(),
            &sig_b64,
            &ring,
            "Cockpit-360-Linux-x86_64.tar.gz",
            &expected,
        )
        .expect("rotation ring should accept newly signed manifest");
    }

    #[test]
    fn signed_manifest_rejects_wrong_key_tampered_manifest_and_mismatched_hash() {
        use base64::Engine as _;
        use ed25519_dalek::{Signer as _, SigningKey};

        let signer = SigningKey::from_bytes(&[3u8; 32]);
        let other = SigningKey::from_bytes(&[4u8; 32]);
        let expected = "b".repeat(64);
        let manifest = format!("{expected}  Cockpit-360-Linux-x86_64.tar.gz\n");
        let sig = signer.sign(manifest.as_bytes());
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.to_bytes());

        let wrong_ring = [other.verifying_key().to_bytes()];
        assert!(
            verify_signed_manifest(
                manifest.as_bytes(),
                &sig_b64,
                &wrong_ring,
                "Cockpit-360-Linux-x86_64.tar.gz",
                &expected,
            )
            .is_err()
        );

        let right_ring = [signer.verifying_key().to_bytes()];
        assert!(
            verify_signed_manifest(
                b"tampered",
                &sig_b64,
                &right_ring,
                "Cockpit-360-Linux-x86_64.tar.gz",
                &expected,
            )
            .is_err()
        );
        assert!(
            verify_signed_manifest(
                manifest.as_bytes(),
                &sig_b64,
                &right_ring,
                "Cockpit-360-Linux-x86_64.tar.gz",
                &"c".repeat(64),
            )
            .is_err()
        );
        assert!(
            verify_signed_manifest(
                manifest.as_bytes(),
                &sig_b64,
                &[],
                "Cockpit-360-Linux-x86_64.tar.gz",
                &expected,
            )
            .is_err()
        );
    }

    #[test]
    fn active_release_public_keys_ignores_override_when_disabled() {
        let key_hex = "11".repeat(32);
        let disabled = active_release_public_keys(false, Some(&key_hex)).unwrap();
        assert_eq!(disabled, RELEASE_PUBLIC_KEYS);
        assert!(
            !RELEASE_PUBLIC_KEYS.is_empty(),
            "production release public keys must stay pinned"
        );
        for raw in RELEASE_PUBLIC_KEYS {
            ed25519_dalek::VerifyingKey::from_bytes(raw)
                .expect("pinned Ed25519 public key must decode cleanly");
        }

        let enabled = active_release_public_keys(true, Some(&key_hex)).unwrap();
        assert_eq!(enabled, vec![[0x11u8; 32]]);
    }

    #[test]
    fn parse_github_release_captures_signed_manifest_urls() {
        let payload = br#"{
            "tag_name": "v0.2.2",
            "assets": [
                {
                    "name": "Cockpit-360-Linux-x86_64.tar.gz",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.2/Cockpit-360-Linux-x86_64.tar.gz"
                },
                {
                    "name": "SHA256SUMS",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.2/SHA256SUMS"
                },
                {
                    "name": "SHA256SUMS.sig",
                    "browser_download_url": "https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.2/SHA256SUMS.sig"
                }
            ]
        }"#;
        let rel = parse_github_release(payload, "linux", "x86_64").unwrap();
        assert_eq!(
            rel.manifest_url.as_deref(),
            Some("https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.2/SHA256SUMS")
        );
        assert_eq!(
            rel.manifest_sig_url.as_deref(),
            Some("https://github.com/Ebbwater/cockpit-360/releases/download/v0.2.2/SHA256SUMS.sig")
        );
    }
}

#[cfg(all(test, feature = "store"))]
mod store_tests {
    use super::*;

    #[test]
    fn store_feature_forces_microsoft_store_managed_target() {
        let target = detect_install_target();
        assert_eq!(target, InstallTarget::MicrosoftStoreManaged);
        assert_eq!(target.label(), "Microsoft Store (MSIX)");
        assert!(!target.can_self_update());
    }
}
