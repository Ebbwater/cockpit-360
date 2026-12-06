#!/usr/bin/env bash
# Builds a Linux AppImage for Cockpit 360 from an AppDir using appimagetool.
#
# Usage:
#   bash deploy/linux/package-appimage.sh --bin <path> --arch <x86_64|aarch64> [--asset-name <AppImage>] [--out-dir <dir>]
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO"

BIN=""
ARCH="x86_64"
ASSET_NAME=""
OUT_DIR="$REPO/dist/linux"
TOOL="${APPIMAGETOOL:-appimagetool}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin)
      [[ $# -ge 2 ]] || { echo "--bin requires a path" >&2; exit 1; }
      BIN="$2"
      shift 2
      ;;
    --arch)
      [[ $# -ge 2 ]] || { echo "--arch requires x86_64 or aarch64" >&2; exit 1; }
      ARCH="$2"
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
    --tool)
      [[ $# -ge 2 ]] || { echo "--tool requires a path" >&2; exit 1; }
      TOOL="$2"
      shift 2
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

[[ -n "$BIN" && -f "$BIN" ]] || { echo "error: compiled binary missing at '${BIN:-<unset>}'" >&2; exit 1; }
command -v "$TOOL" >/dev/null 2>&1 || [[ -x "$TOOL" ]] || {
  echo "error: appimagetool not found (set APPIMAGETOOL or --tool)" >&2
  exit 1
}

if [[ -z "$ASSET_NAME" ]]; then
  if [[ "$ARCH" == "aarch64" ]]; then
    ASSET_NAME="Cockpit-360-Linux-arm64.AppImage"
  else
    ASSET_NAME="Cockpit-360-Linux-x86_64.AppImage"
  fi
fi

WORK="$(mktemp -d)"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

APPDIR="$WORK/Cockpit-360.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/icons/hicolor/scalable/apps"

install -m 0755 "$BIN" "$APPDIR/usr/bin/cockpit-360"
install -m 0644 "$REPO/deploy/linux/cockpit-360.desktop" "$APPDIR/cockpit-360.desktop"
install -m 0644 "$REPO/deploy/linux/cockpit-360.svg" "$APPDIR/cockpit-360.svg"
install -m 0644 "$REPO/deploy/linux/cockpit-360.svg" "$APPDIR/usr/share/icons/hicolor/scalable/apps/cockpit-360.svg"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/cockpit-360" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

mkdir -p "$OUT_DIR"
OUT_IMAGE="$OUT_DIR/$ASSET_NAME"
rm -f "$OUT_IMAGE" "$OUT_IMAGE.sha256"

export ARCH
export APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}"
"$TOOL" "$APPDIR" "$OUT_IMAGE"
chmod 0755 "$OUT_IMAGE"
( cd "$OUT_DIR" && sha256sum "$ASSET_NAME" > "$ASSET_NAME.sha256" )
echo "Built AppImage: $OUT_IMAGE"
