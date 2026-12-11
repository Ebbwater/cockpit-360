# ebbtop-core dependency

Cockpit 360 depends on `ebbtop-core` (the EbbTop client library) as a pinned
git dependency. `ebbtop-core` is MIT-licensed (Copyright (c) 2026 Ebbwater);
Cockpit 360 itself is MIT OR Apache-2.0, so the MIT terms are compatible with
either of Cockpit 360's licenses. This document records the pin, the one
feature-unification caveat that comes with it, and how to bump or patch it.

## Pin

Declared once in the workspace root `Cargo.toml` under
`[workspace.dependencies]`:

```toml
ebbtop-core = { git = "https://github.com/Ebbwater/ebbtop", rev = "0bfde2ac8039684f23947ba76bebb0a12a47052c" }
```

Consumed by `cockpit-ui` in `crates/cockpit-ui/Cargo.toml`:

```toml
ebbtop-core.workspace = true
```

At this revision `ebbtop-core` is version 0.5.0. `Cargo.lock` records the
fully resolved source as
`git+https://github.com/Ebbwater/ebbtop?rev=0bfde2ac8039684f23947ba76bebb0a12a47052c#0bfde2ac8039684f23947ba76bebb0a12a47052c`.

## Bumping the pin

1. Edit the `rev` in the root `Cargo.toml` `[workspace.dependencies]` entry
   to the new commit in `Ebbwater/ebbtop` (`cargo update` alone will not move
   an explicitly pinned `rev`).
2. Run `cargo update -p ebbtop-core` to re-resolve `Cargo.lock`.
3. Run `cargo check -p cockpit-ui` and re-check feature unification (below):
   `cargo tree -f "{p} {f}" -i tokio-tungstenite -p cockpit-ui`.
4. Review the `Cargo.lock` diff for new transitive crates and their licenses.
5. Regenerate `THIRD-PARTY-NOTICES` with cargo-about in the same commit (see
   the header of that file / `deploy/third-party/about.toml`).

## Feature unification: `wss://` and tokio-tungstenite TLS

This is the one behavioural caveat of linking `ebbtop-core` into Cockpit 360.

- Upstream, `ebbtop-core` deliberately has **no TLS**: it depends on
  `tokio-tungstenite = "0.30"` with default features only (`connect`,
  `handshake`, `stream`) and an explicit comment that there is no
  `rustls-tls-*`/`native-tls` backend, so a `wss://` address fails at connect
  with tungstenite's `TlsFeatureNotEnabled`. The monitoring transport is
  plain `ws://` on a private network, and upstream pins that behaviour with
  the `wss_is_not_supported_by_this_build` test in `client.rs`.
- Cockpit 360, by contrast, needs TLS WebSockets for Cockpit itself. The
  workspace root enables `rustls-tls-webpki-roots` and
  `rustls-tls-native-roots` on `tokio-tungstenite`, and both
  `cockpit-transport` and `cockpit-ui` consume it via
  `tokio-tungstenite.workspace = true`.

Cargo features are additive and unified across the whole dependency graph of
a single build, and there is only one `tokio-tungstenite 0.30.0` instance in
the merged `cockpit-ui` binary. Verified with:

```sh
cargo tree -f "{p} {f}" -i tokio-tungstenite -p cockpit-ui
# tokio-tungstenite v0.30.0 __rustls-tls,connect,default,handshake,rustls,
#   rustls-native-certs,rustls-pki-types,rustls-tls-native-roots,
#   rustls-tls-webpki-roots,stream,tokio-rustls,webpki-roots
# (dependents: cockpit-transport, cockpit-ui, and ebbtop-core)
```

Consequence: in the merged Cockpit 360 binary, a `wss://` URL handed to
`ebbtop-core` **would attempt a TLS upgrade** (via the rustls backend pulled
in by Cockpit's own WebSocket support) instead of failing with
`TlsFeatureNotEnabled` as it does in a standalone EbbTop build. That silently
contradicts ebbtop-core's design contract (plain `ws://` only, and UI
guidance strings that say `wss://` cannot be monitored), and it means
upstream's `wss_is_not_supported_by_this_build` test premise does not hold
under Cockpit 360's unified features.

Mitigation (coordinator's plan, not done in this dependency spike): the
Cockpit 360 UI layer rejects `wss://` EbbTop URLs itself — only `ws://` is
accepted for EbbTop — rather than relying on `ebbtop-core` to refuse them.
Do not remove that UI-side rejection on the assumption that the library will
fail safely; under feature unification, it would not.

## Transitive crates added

`Cargo.lock` gains exactly three packages from this pin:

- `ebbtop-core 0.5.0` (MIT, git source above)
- `prost 0.14.6` (Apache-2.0)
- `prost-derive 0.14.6` (Apache-2.0, proc-macro)

Regenerating `THIRD-PARTY-NOTICES` with cargo-about (config in
`deploy/third-party/`) adds `ebbtop-core`, `prost`, and `prost-derive` to the
crate list; it also newly lists `itertools 0.13.0` (MIT OR Apache-2.0), which
was already in `Cargo.lock` but is now pulled in by `prost-derive`. No new
license texts were needed: MIT and Apache-2.0 were already present.

`ebbtop-core`'s other direct dependencies were already in the lockfile and
gain a new dependent rather than a new version: `anyhow`, `flate2` 1.1.11
(MIT OR Apache-2.0; previously present via other crates, now also used by
ebbtop-core with `rust_backend`), `futures-util`, `serde`, `serde_json`,
`tokio`, `tokio-tungstenite`, and `url`. Its build-only dependency
`winresource` was likewise already present (as `cockpit-ui`'s own
build-dependency).

## Windows build script (`winresource`) note

`ebbtop-core` ships a `build.rs` that uses `winresource` to stamp Windows
`VERSIONINFO` (ProductName "EbbTop", FileDescription "EbbTop connection
probe", OriginalFilename "ebbtop-probe.exe") onto its standalone probe
binary. It gates on `CARGO_CFG_TARGET_OS == "windows"`, so on Linux/macOS it
returns immediately and the binary is unaffected; it is a build-dependency
only, never linked at runtime.

Text-only caution for a future Windows build of `cockpit-360.exe` (not
exercised here): `cockpit-ui`'s own `build.rs` stamps its own `VERSIONINFO`
("Cockpit 360") on the same final executable, so on Windows the two build
scripts' resource blocks could conflict and the EbbTop probe metadata would
be wrong for `cockpit-360.exe`. Verify the embedded resources on a Windows
build before shipping; upstream may want to gate that build script to its
own binaries. Failure mode is benign by default: `winresource` failure warns
and continues unless `EBBTOP_REQUIRE_VERSIONINFO=1` is set.

## Local development with a patched ebbtop checkout

To develop against a local EbbTop checkout, temporarily add a `[patch]`
section to the workspace root `Cargo.toml` (adjust the path to your
checkout), then remove it before committing:

```toml
[patch."https://github.com/Ebbwater/ebbtop"]
ebbtop-core = { path = "/path/to/ebbtop/crates/ebbtop-core" }
```

Run `cargo update -p ebbtop-core` after adding or removing the patch so
`Cargo.lock` follows, and re-run the feature-unification check above. Do not
commit the `[patch]` section or a lockfile resolved against a local path.
