# Cockpit 360 Code Signing Policy

This document states how Cockpit 360 Windows artifacts are distributed and signed today, how MSIX packages trace back to source, and what remains unsigned. It describes the current posture, not an aspirational plan.

## Summary

- **GitHub Releases integrity & detached Ed25519 manifest signing:** Direct archives on [GitHub Releases](https://github.com/Ebbwater/cockpit-360/releases) publish per-asset `.sha256` sidecars and a sorted `SHA256SUMS` manifest. `.github/workflows/release.yml` signs `SHA256SUMS` into `SHA256SUMS.sig` using `COCKPIT360_RELEASE_SIGNING_KEY` in GitHub Secrets, and `updater.rs` (`RELEASE_PUBLIC_KEYS: &[[u8; 32]]`) and `deploy/mac/install.sh` (`RELEASE_PUBKEY_PEM`) verify `SHA256SUMS.sig` against the pinned Ed25519 public key (with `RELEASE_PUBLIC_KEYS` supporting an overlap key list for rotations). Windows direct downloads remain unsigned with Authenticode.
- **macOS optional Developer ID & notarization hook:** `deploy/mac/package.sh` and `.github/workflows/release.yml` support `APPLE_SIGNING_IDENTITY` / `APPLE_SIGNING_CERT_P12` and `APPLE_NOTARY_KEY_JSON` when provisioned in GitHub Secrets, falling back to ad-hoc signing (`codesign -s -`) until paid Apple credentials are configured.
- **The Microsoft Store MSIX channel is signed by Microsoft.** The workflow builds and verifies an unsigned MSIX package (`Cockpit-360-<version>-x64.msix`), and Microsoft re-signs submitted packages with a Microsoft certificate during Partner Center publishing.
- **No paid Authenticode certificate is held.** There is no OV/EV certificate or cloud HSM signing key in use for direct Windows downloads.

## Direct GitHub Downloads (Unsigned)

Direct Windows downloads from GitHub Releases carry no Authenticode signature: Microsoft Defender SmartScreen or browser heuristics may display a warning on download until reputation accumulates. Verify downloaded archives against the published `.sha256` checksum over HTTPS.

Two Windows build recipes exist in this repository:

- `.github/workflows/release.yml` (`package-windows` on `windows-latest`) builds the portable ZIP with `--features webview` (embedding WebView2 loader support alongside the standard GitHub release updater).
- `deploy/windows/cross-build.sh` (and `.github/workflows/windows-build.yml` `windows-x64` / `store-package`) cross-builds a static-CRT pure-native `cockpit-360.exe` on Linux using pinned `llvm-mingw` `20261020`, importing only inbox Windows system DLLs (verified via `llvm-objdump -p`).

## Microsoft Store Channel

- **Package:** `Cockpit-360-<version>-x64.msix` (packaged Win32 full-trust desktop app running `cockpit-360.exe`, `x64`, `en-US`), built from the tagged release commit by `.github/workflows/windows-build.yml` (`store-package`) with `--features store` (and without `webview`, avoiding non-system `WebView2Loader.dll` and read-only `WindowsApps` WebView2 user-data directory issues).
- **Partner Center Identity:**

  | Field | Value |
  |---|---|
  | Package/Identity Name | `Ebbwater.Cockpit360` |
  | Publisher | `CN=32700780-5AAE-4D15-A591-B49543B86C16` |
  | Publisher Display Name | `Ebbwater` |
  | Package Family Name (PFN) | `Ebbwater.Cockpit360_46f4w9xy8kqdr` |
  | Package SID | `S-1-15-2-2773524343-4064908155-3829490526-1618151766-3206878962-1953778669-2984390340` |
  | Store ID | `9N5QNDF4S3WJ` |

  Source of truth: `deploy/windows/msix/AppxManifest.xml`.
- **Unsigned submission artifact:** Partner Center rejects self-signed packages uploaded for Store submission and re-signs accepted packages with a Microsoft certificate. The `store-package` job emits an unsigned `.msix` verified by `deploy/windows/msix/verify-msix.py`.
- **Hosted WACK verification:** The `wack-gate` job in `.github/workflows/windows-build.yml` copies the unsigned MSIX to `wack-test.msix` on a disposable `windows-latest` runner, creates a one-day self-signed certificate whose subject equals `CN=32700780-5AAE-4D15-A591-B49543B86C16`, validates it with `deploy/windows/msix/wack-cert.ps1`, signs `wack-test.msix` by `/sha1` thumbprint using `deploy/windows/msix/resolve-signtool.ps1`, trusts it in `TrustedPeople`, installs via `Add-AppxPackage`, runs `appcert.exe`, evaluates `wack-report.xml` with `deploy/windows/msix/parse-wack-report.ps1`, and uploads `wack-report.xml`. The throwaway cert disappears with the ephemeral runner and never signs any release artifact.
- **Hosted WACK verification result (`v0.2.1`):** Hosted `wack-gate` execution on `windows-latest` (`windows-build` run `47773099145` for tag `v0.2.1`) passed with `appcert exit: 0` (`24 tests: 23 PASS, 0 WARNING, 1 FAIL` optional/non-blocking, zero blocking `FAIL` rows).

## Automatic Store Publishing

Publishing runs in its own workflow, `.github/workflows/store-publish.yml`, so a Store problem can never fail a release or a `windows-build` run. It triggers on completion of a successful `windows-build` run for a `vX.Y.Z` tag, and it runs only when the owner has opted in. The wrapper is `deploy/windows/msix/store_publish.py` with tests in `deploy/windows/msix/test_store_publish.py`; it re-verifies the MSIX digest, `BUILD` version, and `BUILD` commit against the triggering run before any Partner Center call, patches the draft listing from `docs/store-listing.md` and `docs/store-art/`, and reads the submission status once after committing. Certification takes up to three business days and is never waited for.

The job runs only when the repository variable `STORE_PUBLISH_ENABLED` is `true` and the `store-publish` environment holds `AZURE_AD_TENANT_ID`, `SELLER_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, and either `AZURE_AD_APPLICATION_SECRET` or the pair `AZURE_AD_APPLICATION_CERT_B64` and `AZURE_AD_APPLICATION_CERT_PASSWORD`. Half-provisioned credentials skip the publish with a notice and make no Store call. The publisher is checked out at the tag commit, so the wrapper version that publishes a release is the one reviewed with that release. A publisher fix therefore needs a new version cut from a tree that contains it.

The wrapper refuses to publish over an open submission: the current submission must read `Published`. The first Cockpit 360 submission is therefore manual in Partner Center. After that first submission is published, later releases publish automatically. Rollback for a bad automated submission is to delete the pending submission in Partner Center or with `msstore submission delete 9N5QNDF4S3WJ`, then fix and re-dispatch `store-publish.yml` with the tag run id.

Cockpit 360 has its own dedicated publisher Entra application, `Cockpit-360 Store Publisher`, created 2026-12-08 and granted the Partner Center Manager role. EbbTop has a separate dedicated one; never reuse the EbbTop application id or secret for this product. The tenant id and seller id come from the same Partner Center account. The client id and secret or certificate are the new application alone. All four environment secrets were set on 2026-12-11 (`AZURE_AD_TENANT_ID`, `SELLER_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, `AZURE_AD_APPLICATION_SECRET`).

Record for `v0.2.3` (tag commit `9328c90`): `windows-build` run `48863664046` and Release run `48863664094` both succeeded; the release Ed25519 signature verified against the pinned key in `crates/cockpit-ui/src/updater.rs`; dry dispatch `48865756746` passed credential preflight and printed the planned commands with credentials redacted, making no Store call. The automatic attempt `48865300986` failed before any submission on a UTF-8 decode bug in the wrapper (locale cp1252 decoding of CLI output), fixed on main by PR #18 (`4cbcedc`); a publisher fix merged after a tag applies from the next tag. First manual submission status: pending (Partner Center, MSIX `Cockpit-360-0.2.3-x64.msix`).

To enable, in this order:

1. Create a dedicated Entra application named `Cockpit-360 Store Publisher`. Register it in Partner Center under Account settings, User management, Microsoft Entra applications, and give it the Manager role. The name is only a label for audit. The client id is the identifier the workflow sends.
2. In the `store-publish` environment in this repository, set `AZURE_AD_TENANT_ID`, `SELLER_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, and either `AZURE_AD_APPLICATION_SECRET` or the pair `AZURE_AD_APPLICATION_CERT_B64` and `AZURE_AD_APPLICATION_CERT_PASSWORD`. Certificate auth wins when both are present.
3. The repository variable `STORE_PUBLISH_ENABLED` is already `true`, the `store-publish` environment already exists, and its secrets are set (2026-12-11).
4. Dispatch `store-publish.yml` with `dry_run` on against a green tag run to see the planned commands. Then cut the next real `v*` tag.

## Build Provenance & Integrity Gates

- **Toolchain pins:** `.github/workflows/windows-build.yml` and `deploy/windows/cross-build.sh` share the pinned `llvm-mingw-20261020-ucrt-ubuntu-22.04-x86_64.tar.xz` (`sha256: 55064b60b991a1e1e8090b8c2f84e82b22cfe5903d12c159d65064cf5e8ae335`).
- **MSIX SDK pin:** `deploy/windows/msix/bootstrap-makemsix.sh` checks out pinned `microsoft/msix-packaging` commit `25a65f5c1690930813bcc10cdf1d59fa865f2bb1`, verifies the worktree SHA-256 digest `5b850191232ff0034df1eaf8fc09642651ca38535d0113138e70e914cffc93b6` under forced `C` locale collation (`test-sdk-digest.sh` proves tamper/locale invariants offline), and configures Xerces with `-Dtranscoder=gnuiconv -Dmessage-loader=inmemory`.
- **Fail-closed binary metadata:** `crates/cockpit-ui/build.rs` fails the build when `COCKPIT_REQUIRE_VERSIONINFO=1` and resource compilation fails, and `deploy/windows/versioninfo.py` parses the built PE `RT_VERSION` block directly to enforce `ProductName="Cockpit 360"`, `CompanyName="Ebbwater"`, `FileDescription`, `OriginalFilename="cockpit-360.exe"`, and matching workspace version.
- **Store feature verification:** `package-msix.sh` builds with `COCKPIT_CARGO_FEATURES=store`, rejects any Store binary containing `api.github.com/repos`, `/releases/latest`, or `Check for updates automatically`, packs via `makemsix`, and runs `verify-msix.py` over the OPC structure, manifest identity/version/language (`en-US`), referenced `Assets/*`, block-map SHA-256 hashes, `THIRD-PARTY-NOTICES`, `LICENSE-MIT`, `LICENSE-APACHE`, and absence of `AppxSignature.p7x`.
