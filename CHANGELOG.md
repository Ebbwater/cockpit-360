# Changelog

## [Unreleased]

- EbbTop integration: optional per-host EbbTop agent monitoring via pinned `ebbtop-core` (git rev in `docs/ebbtop-dependency.md`). When enabled on a profile, native panels appear on Overview (agent card, probe/pair/install actions), Metrics (CPU/mem/swap/GPU history with gap bands), Storage (per-disk IO), and Network (per-interface rates), and the Processes plugin renders the native EbbTop process table with workload roll-up, pinning, per-process detail, and confirmed TERM/INT kills. The agent token is stored separately in the OS credential store; pairing codes can be minted on the host and agents installed/upgraded over the Cockpit connection. Hosts without an agent keep the existing metrics1/ps fallbacks. EbbTop URLs are plain `ws://` only (token-safety guidance in the connection form).
- Plugins: ZFS pools/datasets now have a native read-only view (`zpool list -j` / `zfs list -j`); removed the hardcoded `btop` PTY fallback in plugin discovery (terminal.js spawn detection remains).

## [0.2.3] - 2026-12-11

- Packaging: include the automatic Microsoft Store publisher in the tagged release, so this release can publish to the Store from its own tag. The first Store submission is manual in Partner Center; automation covers later releases.
- Logs: allow selection and copy-paste of journal entries in the Live Journal Logs list.

## [0.2.2] - 2026-12-08

- Release integrity: sign the release `SHA256SUMS` manifest with Ed25519 (`SHA256SUMS.sig`) and pin the public key in the updater. The updater and the macOS installer verify the signature against the pinned key before use.
- Accessibility: meet WCAG 2.2 AA contrast for all 19 themes and status pills, allow 200% interface scale, and expose AccessKit roles, a keyboard-operable splitter, live status, and a terminal summary.
- Protocol: bound channel overflow and close cancelled pending channels.
- Packaging and CI: add an Xvfb smoke check and declare `libxkbcommon-x11-0` in the `.deb` package, enforce rustfmt, and run installer checksum tests in CI.

## [0.2.1] - 2026-12-07

- Require a verifiable SHA-256 digest before self-update extraction and restrict release API and asset downloads to HTTPS on `github.com`.
- Require a per-session path token and same-origin `Origin` checks on the plugin loopback proxy, and preserve upstream `X-Frame-Options` headers.
- Require user confirmation before adding, deleting, or toggling firewall rules.
- Honor user `~/.ssh/config` defaults for `StrictHostKeyChecking` and `ConnectTimeout` when not explicitly overridden.
- Label the Linux credential fallback file in the connection form and warn in logs when `secret-tool` is unavailable.
- Require `.sha256` sidecar download and verification in `deploy/mac/install.sh`, and print replacement steps before `sudo`.
- Add `SECURITY.md`, `CHANGELOG.md`, and apply workspace rustfmt formatting.

## [0.2.0] - 2026-12-06

- Add the in-app Settings panel with 19 built-in themes (Cockpit Dark/Light and 17 `herdr-cli` themes), text scaling, and overall app scaling.
- Add GitHub Releases version check and self-updater UI for standalone builds.
- Add `russh` fallback transport, WebView plugin proxy support, and multi-target packaging scripts.
