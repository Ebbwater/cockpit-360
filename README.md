# Cockpit 360

**Cockpit 360** is a fast, lightweight, cross-platform (Windows, macOS, Linux) native desktop client for **Linux Cockpit**, written in Rust with `eframe`/`egui`.

Unlike browser tabs or WebKitGTK/Electron wrappers, Cockpit 360 renders natively on the GPU and connects directly to standard **`cockpit-bridge`** (over SSH / Tailscale SSH / local stdio) or **`cockpit-ws`** (over `ws://` / `wss://` `/cockpit/socket`) with **zero custom server-side daemons**.

> Independent open-source client compatible with Linux Cockpit. Not affiliated with or endorsed by Red Hat or the Cockpit Project.

## Highlights

- **Zero Custom Agent:** Talks directly to distro-packaged `cockpit-bridge` or `cockpit-ws`.
- **Dual Transport + Tailscale Ready:** Native SSH tunnel (`ssh -T <target> cockpit-bridge`, honoring `~/.ssh/config` and Tailscale SSH) with built-in pure-Rust `russh` fallback and interactive GUI host-key / password / passphrase / keyboard-interactive prompts, plus WebSocket client (`ws://` / `wss://` with `/cockpit/login`, `X-Conversation`, `rustls` self-signed opt-in, and RFC 6455 keepalive).
- **Real Cockpit Protocol:** Speaks length-prefixed & WebSocket normalized framing with `flow-control` backpressure, `dbus-json3`, `metrics1`, `stream`, `fsread1`/`fswatch1`/`fsreplace1`, `cockpit.Superuser`, and `http-stream1` (`packages`).
- **Tailscale Peer Auto-Discovery:** Detects local Linux peers via `tailscale status --json` for one-click SSH or `wss://:9090` setup.
- **Native Views:** System Overview (`metrics1` live sparkline + host snapshot), `systemd` Unit Manager (instant `ListUnits` + background `ListUnitFiles` merge + live D-Bus signals), Live Journal Logs (`journalctl -f`), Storage (filesystems mount/remount/unmount, SMART health, LVM/MD RAID visibility), Networking (NetworkManager IPv4/DNS editing, `ufw`/`firewalld` rule management, per-NIC throughput charts), Multi-Tab Interactive PTY Terminal + Resizable Bottom Drawer (`` Ctrl+` ``), Remote Files Explorer (create, rename, chmod, delete, upload/download, atomic `fsreplace1` save), and Legacy Plugin Loopback Proxy + optional `wry` WebView host (`--features webview`).
- **Settings, Themes & Scaling:** In-app Settings (`Ctrl+,`) featuring built-in Cockpit Dark/Light plus 17 `herdr-cli`-inspired themes, adjustable UI text size, terminal font size, overall app scale (`Ctrl+=`/`Ctrl-`/`Ctrl+0`), and integrated GitHub Releases version check & self-updater.

## Workspace Layout

- [`crates/cockpit-proto`](crates/cockpit-proto): Zero-UI Cockpit wire codec, lock-free channel multiplexer, `cockpit.Superuser`, and typed channel APIs.
- [`crates/cockpit-transport`](crates/cockpit-transport): Unified `CockpitSession` over SSH (`connect_ssh`, optional `russh`), WebSocket (`connect_ws`, `connect_ws_interactive`), and local stdio (`connect_local`).
- [`crates/cockpit-ui`](crates/cockpit-ui): Native `eframe`/`egui` desktop frontend building the `cockpit-360` binary.

## Quick Start

```bash
# Build release binary (`target/release/cockpit-360`)
cargo build --release -p cockpit-ui

# Launch Connection Manager + Tailscale host discovery
cargo run --release -p cockpit-ui

# Connect directly via SSH / Tailscale SSH URI (optionally focusing a systemd unit)
cargo run --release -p cockpit-ui -- "ssh://user@host?unit=nginx.service"

# Connect via WebSocket (self-signed Cockpit TLS on port 9090)
cargo run --release -p cockpit-ui -- "wss://user@host:9090?accept_invalid_certs=true"

# Connect directly to local cockpit-bridge
cargo run --release -p cockpit-ui -- "local://"
```

## Verification

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p cockpit-transport --features russh
```

## Install & Packaging (macOS, Windows, Linux)

- **macOS (Apple Silicon `arm64` & Intel `x86_64`, zero-quarantine):**
  ```bash
  curl -fsSL https://raw.githubusercontent.com/Ebbwater/cockpit-360/main/deploy/mac/install.sh | bash
  ```
  Or use the Homebrew Cask definition in [`deploy/homebrew/cockpit-360.rb`](deploy/homebrew/cockpit-360.rb).
  To build and package `Cockpit 360.app` locally with embedded `wry` WebView support:
  ```bash
  bash deploy/mac/package.sh
  ```
- **Windows (`x86_64`):** Portable archive (`Cockpit-360-Windows-x86_64.zip`) built with WebView2 support (`--features webview`) and WinGet manifests in [`deploy/winget`](deploy/winget).
- **Linux (`x86_64` & `arm64`):** Release tarballs (`.tar.gz`), Debian/Ubuntu packages (`.deb` via [`deploy/linux/package-deb.sh`](deploy/linux/package-deb.sh)), and AppImage packages ([`deploy/linux/package-appimage.sh`](deploy/linux/package-appimage.sh)).
- **Security & Releases:** Report vulnerabilities per [`SECURITY.md`](SECURITY.md) and review release history in [`CHANGELOG.md`](CHANGELOG.md).
