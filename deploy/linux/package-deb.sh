#!/usr/bin/env bash
# Builds a Debian .deb package for Cockpit 360 using dpkg-deb.
#
# Usage:
#   bash deploy/linux/package-deb.sh --bin <path> --deb-arch <amd64|arm64> --asset-name <deb> [--out-dir <dir>]
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO"

BIN=""
DEB_ARCH="amd64"
ASSET_NAME=""
OUT_DIR="$REPO/dist/linux"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin)
      [[ $# -ge 2 ]] || { echo "--bin requires a path" >&2; exit 1; }
      BIN="$2"
      shift 2
      ;;
    --deb-arch)
      [[ $# -ge 2 ]] || { echo "--deb-arch requires amd64 or arm64" >&2; exit 1; }
      DEB_ARCH="$2"
      shift 2
      ;;
    --asset-name)
      [[ $# -ge 2 ]] || { echo "--asset-name requires a filename" >&2; exit 1; }
      ASSET_NAME="$2"
      shift 2
      ;;
    --out-dir)
      [[ $# -ge 2 ]] || { echo "--out-dir requires a directory" >&2; exit 1; }
      OUT_DIR="$2"
      shift 2
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

[[ -n "$BIN" && -f "$BIN" ]] || { echo "error: compiled binary missing at '${BIN:-<unset>}'" >&2; exit 1; }
command -v dpkg-deb >/dev/null || { echo "error: dpkg-deb not found" >&2; exit 1; }

VERSION="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
[[ -n "$VERSION" ]] || VERSION="0.1.0"

if [[ -z "$ASSET_NAME" ]]; then
  if [[ "$DEB_ARCH" == "arm64" ]]; then
    ASSET_NAME="Cockpit-360-Linux-arm64.deb"
  else
    ASSET_NAME="Cockpit-360-Linux-x86_64.deb"
  fi
fi

WORK="$(mktemp -d)"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

PKG="$WORK/pkg"
mkdir -p \
  "$PKG/DEBIAN" \
  "$PKG/usr/bin" \
  "$PKG/usr/share/applications" \
  "$PKG/usr/share/icons/hicolor/scalable/apps" \
  "$PKG/usr/share/doc/cockpit-360"

install -m 0755 "$BIN" "$PKG/usr/bin/cockpit-360"
install -m 0644 "$REPO/deploy/linux/cockpit-360.desktop" "$PKG/usr/share/applications/cockpit-360.desktop"
install -m 0644 "$REPO/deploy/linux/cockpit-360.svg" "$PKG/usr/share/icons/hicolor/scalable/apps/cockpit-360.svg"
install -m 0644 "$REPO/README.md" "$PKG/usr/share/doc/cockpit-360/README.md"
install -m 0644 "$REPO/LICENSE-MIT" "$PKG/usr/share/doc/cockpit-360/LICENSE-MIT"
install -m 0644 "$REPO/LICENSE-APACHE" "$PKG/usr/share/doc/cockpit-360/LICENSE-APACHE"

INSTALLED_KB="$(du -sk "$PKG/usr" | awk '{print $1}')"
cat > "$PKG/DEBIAN/control" <<EOF
Package: cockpit-360
Version: $VERSION
Section: admin
Priority: optional
Architecture: $DEB_ARCH
Installed-Size: $INSTALLED_KB
Depends: libc6, libgl1, libxkbcommon0, libxkbcommon-x11-0
Suggests: openssh-client, tailscale
Maintainer: Ebbwater <maintainers@ebbwater.net>
Homepage: https://github.com/Ebbwater/cockpit-360
Description: Native desktop client for Linux Cockpit
 Fast, standalone native egui desktop client for Linux Cockpit connecting
 over SSH tunnels (OpenSSH + built-in russh) or wss:// WebSocket endpoints
 without requiring custom server-side agents.
EOF

mkdir -p "$OUT_DIR"
OUT_DEB="$OUT_DIR/$ASSET_NAME"
rm -f "$OUT_DEB" "$OUT_DEB.sha256"
dpkg-deb --build --root-owner-group "$PKG" "$OUT_DEB"
( cd "$OUT_DIR" && sha256sum "$ASSET_NAME" > "$ASSET_NAME.sha256" )
echo "Built Debian package: $OUT_DEB"
