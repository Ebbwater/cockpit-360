#!/usr/bin/env bash
# Zero-quarantine macOS installer for Cockpit 360.
# Downloads via curl and extracts with ditto so macOS does not attach
# com.apple.quarantine, allowing the ad-hoc signed app to launch cleanly.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/Ebbwater/cockpit-360/main/deploy/mac/install.sh | bash
#
# Optional environment variables:
#   COCKPIT360_URL                Direct URL to Cockpit-360-macOS.zip
#   COCKPIT360_REPO               GitHub repo (default: Ebbwater/cockpit-360)
#   COCKPIT360_VERSION            Release tag, e.g. v0.1.0 (default: latest)
#   COCKPIT360_INSTALL_DIR        Target Applications dir (default: /Applications)
#   COCKPIT360_RELEASE_PUBKEY_PEM Optional PEM Ed25519 public key for SHA256SUMS.sig verification
set -euo pipefail

# Pinned PEM Ed25519 public key for SHA256SUMS.sig verification.
RELEASE_PUBKEY_PEM="-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAtHQZDNUNSBAtAz3PtKWg+3XJWOMryNZKjoTNXpwuy60=
-----END PUBLIC KEY-----"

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

PUBKEY_PEM="${COCKPIT360_RELEASE_PUBKEY_PEM:-$RELEASE_PUBKEY_PEM}"
if [[ -n "$PUBKEY_PEM" ]]; then
  command -v openssl >/dev/null || { echo "error: missing openssl required for signature verification" >&2; exit 1; }
  MANIFEST_URL="${URL%/*}/SHA256SUMS"
  SIG_URL="${URL%/*}/SHA256SUMS.sig"
  MANIFEST_FILE="$WORK_DIR/SHA256SUMS"
  SIG_FILE="$WORK_DIR/SHA256SUMS.sig"
  SIG_BIN="$WORK_DIR/SHA256SUMS.sig.bin"
  PUB_FILE="$WORK_DIR/release-pub.pem"

  echo "==> Downloading and verifying Ed25519 release signature"
  if ! curl -fsSL --proto '=https' --proto-redir '=https' --retry 2 "$MANIFEST_URL" -o "$MANIFEST_FILE"; then
    echo "error: failed to download signed manifest from $MANIFEST_URL" >&2
    exit 1
  fi
  if ! curl -fsSL --proto '=https' --proto-redir '=https' --retry 2 "$SIG_URL" -o "$SIG_FILE"; then
    echo "error: failed to download release signature from $SIG_URL" >&2
    exit 1
  fi
  printf '%s\n' "$PUBKEY_PEM" > "$PUB_FILE"
  tr -d '\r\n' < "$SIG_FILE" | openssl base64 -d -A > "$SIG_BIN"
  if ! openssl pkeyutl -verify -rawin -pubin -inkey "$PUB_FILE" -in "$MANIFEST_FILE" -sigfile "$SIG_BIN" >/dev/null 2>&1; then
    echo "error: Ed25519 release manifest signature verification failed" >&2
    exit 1
  fi
  MANIFEST_LINE="$WORK_DIR/manifest-entry.sha256"
  grep -E "[[:space:]](\\*?)${ASSET}$" "$MANIFEST_FILE" | head -n 1 > "$MANIFEST_LINE" || true
  if [[ ! -s "$MANIFEST_LINE" ]]; then
    echo "error: signed SHA256SUMS lacks entry for $ASSET" >&2
    exit 1
  fi
  (
    cd "$WORK_DIR"
    shasum -a 256 -c "$MANIFEST_LINE"
  )
fi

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
