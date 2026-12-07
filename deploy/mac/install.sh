#!/usr/bin/env bash
# Zero-quarantine macOS installer for Cockpit 360.
# Downloads via curl and extracts with ditto so macOS does not attach
# com.apple.quarantine, allowing the ad-hoc signed app to launch cleanly.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/Ebbwater/cockpit-360/main/deploy/mac/install.sh | bash
#
# Optional environment variables:
#   COCKPIT360_URL          Direct URL to Cockpit-360-macOS.zip
#   COCKPIT360_REPO         GitHub repo (default: Ebbwater/cockpit-360)
#   COCKPIT360_VERSION      Release tag, e.g. v0.1.0 (default: latest)
#   COCKPIT360_INSTALL_DIR  Target Applications dir (default: /Applications)
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: this installer is for macOS only." >&2
  exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
  arm64)
    DEFAULT_ASSET="Cockpit-360-macOS.zip"
    ;;
  x86_64)
    DEFAULT_ASSET="Cockpit-360-macOS-x86_64.zip"
    ;;
  *)
    if [[ -z "${COCKPIT360_URL:-}" ]]; then
      echo "error: unsupported macOS architecture '$ARCH'." >&2
      exit 1
    fi
    DEFAULT_ASSET="Cockpit-360-macOS.zip"
    ;;
esac

for tool in curl ditto codesign shasum; do
  command -v "$tool" >/dev/null || { echo "error: missing required tool: $tool" >&2; exit 1; }
done

REPO="${COCKPIT360_REPO:-Ebbwater/cockpit-360}"
VERSION="${COCKPIT360_VERSION:-latest}"
ASSET="${COCKPIT360_ASSET:-$DEFAULT_ASSET}"
INSTALL_DIR="${COCKPIT360_INSTALL_DIR:-/Applications}"
APP_NAME="Cockpit 360.app"

if [[ -n "${COCKPIT360_URL:-}" ]]; then
  URL="$COCKPIT360_URL"
elif [[ "$VERSION" == "latest" ]]; then
  URL="https://github.com/$REPO/releases/latest/download/$ASSET"
else
  URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"
fi

WORK_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

ARCHIVE="$WORK_DIR/$ASSET"
SHA_FILE="$WORK_DIR/$ASSET.sha256"

echo "==> Downloading Cockpit 360 from $URL"
curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 "$URL" -o "$ARCHIVE"

echo "==> Downloading and verifying SHA-256 checksum"
if ! curl -fsSL --proto '=https' --proto-redir '=https' --retry 2 "${URL}.sha256" -o "$SHA_FILE"; then
  echo "error: failed to download SHA-256 checksum from ${URL}.sha256" >&2
  exit 1
fi
(
  cd "$WORK_DIR"
  shasum -a 256 -c "$SHA_FILE"
)

echo "==> Extracting $APP_NAME"
mkdir -p "$WORK_DIR/extract"
ditto -x -k "$ARCHIVE" "$WORK_DIR/extract"

APP_SRC="$WORK_DIR/extract/$APP_NAME"
if [[ ! -d "$APP_SRC" ]]; then
  echo "error: $APP_NAME not found in archive" >&2
  exit 1
fi

echo "==> Verifying ad-hoc code signature"
codesign --verify --deep --strict "$APP_SRC"

DEST="$INSTALL_DIR/$APP_NAME"
echo "==> Installing to $DEST"
mkdir -p "$INSTALL_DIR" 2>/dev/null || true

if [[ -w "$INSTALL_DIR" ]]; then
  echo "==> Replacing $DEST"
  rm -rf "$DEST"
  ditto "$APP_SRC" "$DEST"
else
  echo "Administrator privileges are required to write to $INSTALL_DIR"
  echo "==> Removing existing $DEST (sudo rm -rf)"
  sudo rm -rf "$DEST"
  echo "==> Installing $APP_NAME to $DEST (sudo ditto)"
  sudo ditto "$APP_SRC" "$DEST"
fi

echo "==> Done! Launch with:"
echo "    open -a \"Cockpit 360\""
