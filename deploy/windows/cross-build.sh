#!/usr/bin/env bash
# Cross-builds Cockpit 360 for Windows (`x86_64-pc-windows-gnullvm`) on Linux
# with static CRT/unwind, embedded `.ico` + `VERSIONINFO`, license notices,
# and PE metadata + DLL readback gates, into dist/windows/.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
LM="${COCKPIT_LLVM_MINGW_BIN:-$HOME/.local/opt/llvm-mingw/llvm-mingw-20261020-ucrt-ubuntu-22.04-x86_64/bin}"
TARGET="x86_64-pc-windows-gnullvm"

[[ -x "$LM/llvm-windres" ]] || {
  echo "llvm-mingw binaries not found in $LM (expected llvm-mingw 20261020 ucrt; set COCKPIT_LLVM_MINGW_BIN to its bin/)" >&2
  exit 1
}

VERSION="$(grep -m1 '^version' "$REPO/Cargo.toml" | cut -d'"' -f2)"
[[ -n "$VERSION" ]] || {
  echo "ERROR: could not read workspace version from $REPO/Cargo.toml" >&2
  exit 1
}

export PATH="$LM:$HOME/.cargo/bin:$PATH"
export WINDRES="$LM/llvm-windres"
export AR="$LM/llvm-ar"
export COCKPIT_REQUIRE_VERSIONINFO=1
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="x86_64-w64-mingw32-clang"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static"

# Optional feature passthrough: deploy/windows/msix/package-msix.sh sets
# COCKPIT_CARGO_FEATURES=store for the sealed Microsoft Store build.
FEATURES="${COCKPIT_CARGO_FEATURES:-}"

cd "$REPO"
rustup target add "$TARGET" >/dev/null
cargo build --release --locked --target "$TARGET" -p cockpit-ui ${FEATURES:+--features "$FEATURES"}

OUT_EXE="${COCKPIT_WIN_OUT:-$REPO/dist/windows/cockpit-360.exe}"
OUT_DIR="$(dirname "$OUT_EXE")"
mkdir -p "$OUT_DIR"
cp "$REPO/target/$TARGET/release/cockpit-360.exe" "$OUT_EXE"
cp "$REPO/LICENSE-MIT" "$OUT_DIR/LICENSE-MIT"
cp "$REPO/LICENSE-APACHE" "$OUT_DIR/LICENSE-APACHE"
cp "$REPO/THIRD-PARTY-NOTICES" "$OUT_DIR/THIRD-PARTY-NOTICES"

extra=$("$LM/llvm-objdump" -p "$OUT_EXE" | awk '/DLL Name/{print $3}' | sort -u |
  grep -viE '^(api-ms-win-|advapi32|bcrypt|bcryptprimitives|combase|crypt32|dwmapi|gdi32|imm32|kernel32|ntdll|ole32|oleaut32|opengl32|secur32|shell32|uiautomationcore|user32|userenv|uxtheme|ws2_32)' || true)
if [[ -n "$extra" ]]; then
  echo "ERROR: $OUT_EXE imports non-system DLLs: $extra" >&2
  exit 1
fi

python3 "$REPO/deploy/windows/versioninfo.py" \
  --require-product-name "Cockpit 360" \
  --require-version "$VERSION" \
  --require-company Ebbwater \
  --require-file-description "Cockpit 360 native desktop client for Linux Cockpit" \
  "$OUT_EXE"

(
  cd "$OUT_DIR"
  sha256sum "$(basename "$OUT_EXE")" LICENSE-MIT LICENSE-APACHE THIRD-PARTY-NOTICES > SHA256SUMS
)
{
  echo "version $VERSION"
  echo "commit $(git rev-parse --short HEAD)$(git diff --quiet || echo -dirty)"
} > "$OUT_DIR/BUILD"

echo "Built static Windows binary: $OUT_EXE ($(du -sh "$OUT_EXE" | awk '{print $1}'))"
"$LM/llvm-objdump" -h "$OUT_EXE" | grep -E '\.rsrc' || {
  echo "ERROR: $OUT_EXE missing .rsrc resource section (icon/VERSIONINFO)" >&2
  exit 1
}
