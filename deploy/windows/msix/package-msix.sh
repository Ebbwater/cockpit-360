#!/usr/bin/env bash
# Build and pack the Microsoft Store MSIX for Cockpit 360.
#
#   bash deploy/windows/msix/package-msix.sh
#
# Output: dist/msix/Cockpit-360-<version>-x64.msix (+ .sha256 and BUILD).
# Runs on Linux (the hosted ubuntu-latest job or local Linux with llvm-mingw
# and makemsix built by bootstrap-makemsix.sh).
#
# The package is deliberately UNSIGNED. The Microsoft Store re-signs every
# submitted MSIX with a Microsoft certificate during publishing. A self-signed
# certificate is only used inside the WACK gate to side-load on a throwaway
# Windows runner.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$REPO"
HERE="$REPO/deploy/windows/msix"
OUT="$REPO/dist/msix"
STAGE="$OUT/stage"

VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
case "$VERSION" in
  *.*.*) MSIX_VERSION="$VERSION.0" ;;
  *.*)   MSIX_VERSION="$VERSION.0.0" ;;
  *)     MSIX_VERSION="$VERSION.0.0.0" ;;
esac

MAKEMSIX="${COCKPIT_MAKEMSIX:-$(command -v makemsix || true)}"
[[ -n "$MAKEMSIX" && -x "$MAKEMSIX" ]] || {
  echo "makemsix not found; run deploy/windows/msix/bootstrap-makemsix.sh or set COCKPIT_MAKEMSIX" >&2
  exit 1
}
MAKEMSIX_DIR="$(cd "$(dirname "$MAKEMSIX")" && pwd)"
export LD_LIBRARY_PATH="$MAKEMSIX_DIR/../lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

# 0. Refuse to pack when AppxManifest.xml Identity/Version disagrees with Cargo.toml.
MANIFEST_VERSION="$(python3 - "$HERE/AppxManifest.xml" <<'PY'
import sys
import xml.etree.ElementTree as ET
ns = {"f": "http://schemas.microsoft.com/appx/manifest/foundation/windows10"}
ident = ET.parse(sys.argv[1]).getroot().find("f:Identity", ns)
print(ident.get("Version"))
PY
)"
[[ "$MANIFEST_VERSION" == "$MSIX_VERSION" ]] || {
  echo "AppxManifest.xml Identity/Version $MANIFEST_VERSION != workspace $MSIX_VERSION" >&2
  echo "bump Identity/Version in $HERE/AppxManifest.xml with the release" >&2
  exit 1
}

# 1. Cross-build cockpit-360.exe with the `store` feature enabled (updater out).
echo "== building cockpit-360.exe with --features store (llvm-mingw cross-build)"
COCKPIT_CARGO_FEATURES=store bash deploy/windows/cross-build.sh >/dev/null

# 2. Stage package contents.
echo "== staging $STAGE"
rm -rf "$STAGE"
mkdir -p "$STAGE/Assets"
cp dist/windows/cockpit-360.exe "$STAGE/cockpit-360.exe"
cp THIRD-PARTY-NOTICES "$STAGE/THIRD-PARTY-NOTICES"
cp LICENSE-MIT "$STAGE/LICENSE-MIT"
cp LICENSE-APACHE "$STAGE/LICENSE-APACHE"
cp "$HERE/AppxManifest.xml" "$STAGE/AppxManifest.xml"
python3 "$HERE/make-assets.py" "$STAGE" >/dev/null

# 3. Cross-check staged binary against manifest and confirm updater compiled out.
grep -q 'Executable="cockpit-360.exe"' "$STAGE/AppxManifest.xml"
python3 deploy/windows/versioninfo.py \
  --require-product-name "Cockpit 360" \
  --require-version "$VERSION" \
  --require-company Ebbwater \
  --require-file-description "Cockpit 360 native desktop client for Linux Cockpit" \
  "$STAGE/cockpit-360.exe" >/dev/null

for forbidden in 'api.github.com/repos' '/releases/latest' 'Check for updates automatically'; do
  if strings -a "$STAGE/cockpit-360.exe" | grep -qF "$forbidden"; then
    echo "store build still references '$forbidden' (updater not compiled out)" >&2
    exit 1
  fi
done

# 4. Pack unsigned MSIX via Microsoft makemsix.
MSIX="$OUT/Cockpit-360-$VERSION-x64.msix"
echo "== packing $MSIX"
rm -f "$MSIX"
"$MAKEMSIX" pack -d "$STAGE" -p "$MSIX" >/dev/null

# 5. Verify package OPC parts, manifest, assets, block map, notices, and unsigned posture.
python3 "$HERE/verify-msix.py" "$MSIX" --expect-version "$MSIX_VERSION"

(cd "$OUT" && sha256sum "$(basename "$MSIX")" > "$(basename "$MSIX").sha256")
{
  echo "version $VERSION"
  echo "msix $MSIX_VERSION"
  echo "identity Ebbwater.Cockpit360"
  echo "publisher CN=32700780-5AAE-4D15-A591-B49543B86C16"
  echo "pfn Ebbwater.Cockpit360_46f4w9xy8kqdr"
  echo "store_id 9N5QNDF4S3WJ"
  echo "feature store"
  echo "commit $(git rev-parse --short HEAD)$(git diff --quiet || echo -dirty)"
} > "$OUT/BUILD"
sha256sum "$MSIX"
