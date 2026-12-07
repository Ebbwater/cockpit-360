# Changelog

## [Unreleased]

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
