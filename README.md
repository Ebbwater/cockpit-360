# Cockpit 360

**Cockpit 360** is a fast, lightweight, cross-platform (Windows, macOS, Linux) native desktop client for **Linux Cockpit**, written in Rust with `eframe`/`egui`.

Unlike browser tabs or WebKitGTK/Electron wrappers, Cockpit 360 renders natively on the GPU and connects directly to standard **`cockpit-bridge`** (over SSH / Tailscale SSH / local stdio) or **`cockpit-ws`** (over `ws://` / `wss://` `/cockpit/socket`) with **zero custom server-side daemons**.

> Independent open-source client compatible with Linux Cockpit. Not affiliated with or endorsed by Red Hat or the Cockpit Project.

## Highlights

- **Zero Custom Agent:** Talks directly to distro-packaged `cockpit-bridge` or `cockpit-ws`.
- **Dual Transport + Tailscale Ready:** Native SSH tunnel (`ssh -T <target> cockpit-bridge`, honoring `~/.ssh/config` and Tailscale SSH; optional pure-Rust `--features russh` fallback) and WebSocket client (`ws://` / `wss://` with `/cockpit/login`, `X-Conversation`, `rustls` self-signed opt-in, and RFC 6455 keepalive).
- **Real Cockpit Protocol:** Speaks length-prefixed & WebSocket normalized framing with `flow-control` backpressure, `dbus-json3`, `metrics1`, `stream`, `fsread1`/`fswatch1`/`fsreplace1`, `cockpit.Superuser`, and `http-stream1` (`packages`).
- **Tailscale Peer Auto-Discovery:** Detects local Linux peers via `tailscale status --json` for one-click SSH or `wss://:9090` setup.
- **Native Views:** System Overview (`metrics1` live sparkline + host snapshot), `systemd` Unit Manager (instant `ListUnits` + background `ListUnitFiles` merge + live D-Bus signals), Live Journal Logs (`journalctl -f`), Storage, Networking, Interactive PTY Terminal (`vt100` with cached `Galley` rows), Remote File Editor/Watcher, and Legacy Plugin Loopback Proxy (`127.0.0.1` + `/cockpit/socket`).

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

## macOS Install (No Gatekeeper Prompt)

Because `curl` does not attach `com.apple.quarantine` and [`deploy/mac/package.sh`](deploy/mac/package.sh) ad-hoc signs `Cockpit 360.app` for Apple Silicon, macOS users can install directly via Terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/cockpit-360/cockpit-360/main/deploy/mac/install.sh | bash
```

To build and package the `.app` bundle locally on macOS:

```bash
bash deploy/mac/package.sh
```
