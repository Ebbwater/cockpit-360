use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const SERVICE_NAME: &str = "net.ebbwater.cockpit360";

/// Stores a profile password in the OS credential manager (macOS Keychain, Windows
/// Credential Manager, or Linux Secret Service with a 0600 local fallback).
pub fn store_password(profile_id: &str, password: &str) {
    if profile_id.trim().is_empty() || password.is_empty() || keychain_disabled() {
        return;
    }
    let _ = store_password_inner(profile_id, password);
}

/// Loads a previously saved password for `profile_id` from the OS credential manager.
pub fn load_password(profile_id: &str) -> Option<String> {
    if profile_id.trim().is_empty() || keychain_disabled() {
        return None;
    }
    load_password_inner(profile_id)
}

/// Deletes any saved password for `profile_id` from the OS credential manager.
pub fn delete_password(profile_id: &str) {
    if profile_id.trim().is_empty() || keychain_disabled() {
        return;
    }
    let _ = delete_password_inner(profile_id);
}

/// Returns the credential-store account holding a profile's EbbTop token, so
/// it is stored separately from the profile's Cockpit password.
pub fn ebbtop_account(profile_id: &str) -> String {
    format!("{profile_id}:ebbtop")
}

fn keychain_disabled() -> bool {
    std::env::var_os("COCKPIT360_DISABLE_KEYCHAIN").is_some()
}

/// Returns the checkbox label matching whether credentials are stored in the local fallback file.
pub fn password_checkbox_label(using_fallback: bool) -> &'static str {
    if using_fallback {
        "Remember password (local file, see privacy policy)"
    } else {
        "Remember password (OS keychain)"
    }
}

/// Returns `true` when the Linux plaintext-equivalent fallback credentials file exists on disk.
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub fn fallback_credentials_present() -> bool {
    fallback_secrets_path().is_some_and(|p| p.is_file())
}

/// Returns `false` on platforms that do not use the Linux fallback credentials file.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn fallback_credentials_present() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn store_password_inner(account: &str, password: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let hex_pw = encode_hex(password.as_bytes());
    let escaped_acct = account.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!(
        "add-generic-password -U -a \"{escaped_acct}\" -s \"{SERVICE_NAME}\" -X \"{hex_pw}\"\n"
    );

    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn security: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(script.as_bytes())
            .map_err(|e| format!("failed to write to security stdin: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("security failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

#[cfg(target_os = "macos")]
fn load_password_inner(account: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-a",
            account,
            "-s",
            SERVICE_NAME,
            "-w",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let trimmed = s.trim_end_matches(['\r', '\n']);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(target_os = "macos")]
fn delete_password_inner(account: &str) -> Result<(), String> {
    let _ = std::process::Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-a", account, "-s", SERVICE_NAME])
        .output();
    Ok(())
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        out.push(u8::from_str_radix(&s[i..i + 2], 16).ok()?);
    }
    Some(out)
}

#[cfg(target_os = "windows")]
mod win_cred {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

    #[repr(C)]
    struct FileTime {
        dw_low_date_time: u32,
        dw_high_date_time: u32,
    }

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        type_: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            type_: u32,
            flags: u32,
            credential: *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, type_: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn target_key(account: &str) -> String {
        format!("{}/{account}", super::SERVICE_NAME)
    }

    pub fn store(account: &str, password: &str) -> Result<(), String> {
        let mut target = to_wide(&target_key(account));
        let mut user = to_wide(account);
        let mut blob = password.as_bytes().to_vec();
        let cred = CredentialW {
            flags: 0,
            type_: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: ptr::null_mut(),
            last_written: FileTime {
                dw_low_date_time: 0,
                dw_high_date_time: 0,
            },
            credential_blob_size: u32::try_from(blob.len()).map_err(|_| "password too long")?,
            credential_blob: blob.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null_mut(),
            target_alias: ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok != 0 {
            Ok(())
        } else {
            Err(format!(
                "CredWriteW failed: {}",
                std::io::Error::last_os_error()
            ))
        }
    }

    pub fn load(account: &str) -> Option<String> {
        let target = to_wide(&target_key(account));
        let mut cred_ptr: *mut CredentialW = ptr::null_mut();
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
        if ok == 0 || cred_ptr.is_null() {
            return None;
        }
        let result = unsafe {
            let cred = &*cred_ptr;
            if cred.credential_blob.is_null() || cred.credential_blob_size == 0 {
                None
            } else {
                let slice = std::slice::from_raw_parts(
                    cred.credential_blob,
                    cred.credential_blob_size as usize,
                );
                String::from_utf8(slice.to_vec()).ok()
            }
        };
        unsafe { CredFree(cred_ptr.cast()) };
        result
    }

    pub fn delete(account: &str) {
        let target = to_wide(&target_key(account));
        unsafe {
            CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0);
        }
    }
}

#[cfg(target_os = "windows")]
fn store_password_inner(account: &str, password: &str) -> Result<(), String> {
    win_cred::store(account, password)
}

#[cfg(target_os = "windows")]
fn load_password_inner(account: &str) -> Option<String> {
    win_cred::load(account)
}

#[cfg(target_os = "windows")]
fn delete_password_inner(account: &str) -> Result<(), String> {
    win_cred::delete(account);
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn store_password_inner(account: &str, password: &str) -> Result<(), String> {
    if try_secret_tool_store(account, password) {
        return Ok(());
    }
    if let Some(path) = fallback_secrets_path() {
        tracing::warn!(
            path = %path.display(),
            "secret-tool unavailable; storing password in local hex-encoded credentials file (mode 0600)"
        );
        store_fallback_file(&path, account, password)?;
    }
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn load_password_inner(account: &str) -> Option<String> {
    if let Some(pw) = try_secret_tool_lookup(account) {
        return Some(pw);
    }
    fallback_secrets_path().and_then(|path| load_fallback_file(&path, account))
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn delete_password_inner(account: &str) -> Result<(), String> {
    try_secret_tool_clear(account);
    if let Some(path) = fallback_secrets_path() {
        delete_fallback_file(&path, account)?;
    }
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn try_secret_tool_store(account: &str, password: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let Ok(mut child) = Command::new("secret-tool")
        .args([
            "store",
            "--label",
            &format!("Cockpit 360 ({account})"),
            "service",
            SERVICE_NAME,
            "account",
            account,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(password.as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn try_secret_tool_lookup(account: &str) -> Option<String> {
    let out = std::process::Command::new("secret-tool")
        .args(["lookup", "service", SERVICE_NAME, "account", account])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let trimmed = s.trim_end_matches(['\r', '\n']);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn try_secret_tool_clear(account: &str) {
    let _ = std::process::Command::new("secret-tool")
        .args(["clear", "service", SERVICE_NAME, "account", account])
        .output();
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn fallback_secrets_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("cockpit-360").join("credentials.json"))
}

#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn store_fallback_file(path: &Path, account: &str, password: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut map = read_fallback_map(path);
    map.insert(account.to_owned(), encode_hex(password.as_bytes()));
    write_fallback_map(path, &map)
}

#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn load_fallback_file(path: &Path, account: &str) -> Option<String> {
    let map = read_fallback_map(path);
    let encoded = map.get(account)?;
    let bytes = decode_hex(encoded)?;
    String::from_utf8(bytes).ok()
}

#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn delete_fallback_file(path: &Path, account: &str) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    let mut map = read_fallback_map(path);
    map.remove(account);
    if map.is_empty() {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    write_fallback_map(path, &map)
}

#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn read_fallback_map(path: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn write_fallback_map(path: &Path, map: &BTreeMap<String, String>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| e.to_string())?;
        f.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        fs::write(path, json).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_credentials_file_roundtrips_and_deletes() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("cockpit360-sec-test-{nanos}"));
        let path = dir.join("credentials.json");

        store_fallback_file(&path, "ws:wss://host:9090", "s3cr3t!").unwrap();
        assert_eq!(
            load_fallback_file(&path, "ws:wss://host:9090").as_deref(),
            Some("s3cr3t!")
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        delete_fallback_file(&path, "ws:wss://host:9090").unwrap();
        assert_eq!(load_fallback_file(&path, "ws:wss://host:9090"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn password_checkbox_label_names_fallback_store() {
        let normal = password_checkbox_label(false);
        let fallback = password_checkbox_label(true);
        assert_eq!(normal, "Remember password (OS keychain)");
        assert_eq!(
            fallback,
            "Remember password (local file, see privacy policy)"
        );
        assert!(!fallback.contains("keychain"));
    }

    #[test]
    fn ebbtop_account_suffixes_profile_id() {
        assert_eq!(ebbtop_account("ssh:alice@box"), "ssh:alice@box:ebbtop");
        assert_eq!(
            ebbtop_account("local:cockpit-bridge"),
            "local:cockpit-bridge:ebbtop"
        );
    }
}
