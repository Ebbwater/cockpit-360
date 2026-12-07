#!/usr/bin/env bash
# Cockpit 360.app bundle builder for macOS (arm64 and x86_64; run ON macOS).
#
# Usage:
#   bash deploy/mac/package.sh [--target-dir <dir>] [--skip-build] [--seed-profiles <path>] [--rust-target <triple>] [--asset-name <zip>] [--sign-identity <id>]
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "deploy/mac/package.sh must run on macOS (requires iconutil & ditto)." >&2
  exit 1
fi
for tool in cargo iconutil ditto python3 codesign shasum; do
  command -v "$tool" >/dev/null || { echo "missing tool: $tool" >&2; exit 1; }
done

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO"

TARGET_DIR="$REPO/target"
SKIP_BUILD=false
SEED_PROFILES=""
RUST_TARGET=""
ASSET_NAME=""
SIGN_IDENTITY="${APPLE_SIGNING_IDENTITY:-}"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --target-dir)
      [[ $# -ge 2 ]] || { echo "--target-dir requires a path" >&2; exit 1; }
      TARGET_DIR="$2"
      shift 2
      ;;
    --skip-build)
      SKIP_BUILD=true
      shift
      ;;
    --seed-profiles)
      [[ $# -ge 2 ]] || { echo "--seed-profiles requires a path" >&2; exit 1; }
      SEED_PROFILES="$2"
      shift 2
      ;;
    --rust-target)
      [[ $# -ge 2 ]] || { echo "--rust-target requires a target triple" >&2; exit 1; }
      RUST_TARGET="$2"
      shift 2
      ;;
    --asset-name)
      [[ $# -ge 2 ]] || { echo "--asset-name requires a filename" >&2; exit 1; }
      ASSET_NAME="$2"
      shift 2
      ;;
    --sign-identity)
      [[ $# -ge 2 ]] || { echo "--sign-identity requires an identity" >&2; exit 1; }
      SIGN_IDENTITY="$2"
      shift 2
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

VERSION="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
[[ -n "$VERSION" ]] || VERSION="0.1.0"
BUILD="$(date +%Y%m%d%H%M%S)"

if [[ "$SKIP_BUILD" != true ]]; then
  echo "== release build (cockpit-360 $VERSION${RUST_TARGET:+ [$RUST_TARGET]})"
  BUILD_ARGS=(--release --locked --features webview -p cockpit-ui --target-dir "$TARGET_DIR")
  if [[ -n "$RUST_TARGET" ]]; then
    BUILD_ARGS+=(--target "$RUST_TARGET")
  fi
  CARGO_INCREMENTAL=0 \
  CARGO_PROFILE_RELEASE_DEBUG=0 \
  CARGO_PROFILE_RELEASE_STRIP=symbols \
    cargo build "${BUILD_ARGS[@]}"
fi

if [[ -n "$RUST_TARGET" ]]; then
  BIN="$TARGET_DIR/$RUST_TARGET/release/cockpit-360"
else
  BIN="$TARGET_DIR/release/cockpit-360"
fi
[[ -x "$BIN" ]] || { echo "missing compiled binary at $BIN" >&2; exit 1; }

if [[ -z "$ASSET_NAME" ]]; then
  if [[ "$RUST_TARGET" == x86_64-apple-darwin ]] || [[ -z "$RUST_TARGET" && "$(uname -m)" == "x86_64" ]]; then
    ASSET_NAME="Cockpit-360-macOS-x86_64.zip"
  else
    ASSET_NAME="Cockpit-360-macOS.zip"
  fi
fi

OUT_DIR="$REPO/dist/mac"
APP="$OUT_DIR/Cockpit 360.app"
CONTENTS="$APP/Contents"
mkdir -p "$OUT_DIR"
rm -rf "$APP"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"

echo "== binary"
cp "$BIN" "$CONTENTS/MacOS/cockpit-360"
chmod +x "$CONTENTS/MacOS/cockpit-360"

if [[ -n "$SEED_PROFILES" ]]; then
  [[ -f "$SEED_PROFILES" ]] || { echo "missing seed profiles file: $SEED_PROFILES" >&2; exit 1; }
  cp "$SEED_PROFILES" "$CONTENTS/MacOS/cockpit-360-profiles.json"
fi

echo "== icon (.icns)"
ICON_WORK="$(mktemp -d)"
ICONSET="$ICON_WORK/Cockpit360.iconset"
python3 "$REPO/deploy/mac/icon_gen.py" "$ICONSET"
iconutil -c icns "$ICONSET" -o "$CONTENTS/Resources/Cockpit360.icns"
rm -rf "$ICON_WORK"

echo "== Info.plist"
cat > "$CONTENTS/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Cockpit 360</string>
  <key>CFBundleDisplayName</key>
  <string>Cockpit 360</string>
  <key>CFBundleIdentifier</key>
  <string>net.ebbwater.cockpit360</string>
  <key>CFBundleVersion</key>
  <string>$BUILD</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleExecutable</key>
  <string>cockpit-360</string>
  <key>CFBundleIconFile</key>
  <string>Cockpit360</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

if [[ -n "$SIGN_IDENTITY" && "$SIGN_IDENTITY" != "-" ]]; then
  echo "== codesign (Developer ID: $SIGN_IDENTITY)"
  codesign --force --deep --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
else
  echo "== codesign (ad-hoc)"
  codesign -s - --deep --force "$APP"
fi
codesign --verify --deep --strict "$APP"

ZIP="$OUT_DIR/$ASSET_NAME"
rm -f "$ZIP" "$ZIP.sha256"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"

if [[ -n "$SIGN_IDENTITY" && "$SIGN_IDENTITY" != "-" ]]; then
  if [[ -n "${APPLE_NOTARY_KEY_JSON:-}" ]]; then
    echo "== notarize (App Store Connect API key)"
    NOTARY_KEY_FILE="$(mktemp)"
    printf '%s' "$APPLE_NOTARY_KEY_JSON" > "$NOTARY_KEY_FILE"
    xcrun notarytool submit "$ZIP" --key "$NOTARY_KEY_FILE" --wait
    rm -f "$NOTARY_KEY_FILE"
    xcrun stapler staple "$APP"
    rm -f "$ZIP"
    ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
  elif [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
    echo "== notarize (keychain profile: $APPLE_NOTARY_PROFILE)"
    xcrun notarytool submit "$ZIP" --keychain-profile "$APPLE_NOTARY_PROFILE" --wait
    xcrun stapler staple "$APP"
    rm -f "$ZIP"
    ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
  fi
fi

( cd "$OUT_DIR" && shasum -a 256 "$(basename "$ZIP")" > "$(basename "$ZIP").sha256" )

unzip -tq "$ZIP" >/dev/null
magic="$(head -c 4 "$CONTENTS/MacOS/cockpit-360" | od -An -tx1 | tr -d ' \n')"
echo "packaged: $APP (Mach-O magic=$magic, zip=$(du -sh "$ZIP" | awk '{print $1}'))"
