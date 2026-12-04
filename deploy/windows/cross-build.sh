#!/usr/bin/env bash
# Cross-builds Cockpit 360 for Windows (`x86_64-pc-windows-gnullvm`) on Linux
# with static CRT/unwind and embedded `.ico` + `VERSIONINFO`, into dist/windows/.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
LM="${COCKPIT_LLVM_MINGW_BIN:-$HOME/.local/opt/llvm-mingw/llvm-mingw-20261020-ucrt-ubuntu-22.04-x86_64/bin}"
TARGET="x86_64-pc-windows-gnullvm"

[[ -x "$LM/llvm-windres" ]] || {
  echo "llvm-mingw not found in $LM" >&2
  exit 1
}

export PATH="$LM:$HOME/.cargo/bin:$PATH"
export WINDRES="$LM/llvm-windres"
export AR="$LM/llvm-ar"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="x86_64-w64-mingw32-clang"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static"

cd "$REPO"
cargo build --release --locked --target "$TARGET" -p cockpit-ui

OUT_EXE="${COCKPIT_WIN_OUT:-$REPO/dist/windows/cockpit-360.exe}"
mkdir -p "$(dirname "$OUT_EXE")"
cp "$REPO/target/$TARGET/release/cockpit-360.exe" "$OUT_EXE"

extra=$("$LM/llvm-objdump" -p "$OUT_EXE" | awk '/DLL Name/{print $3}' | sort -u |
  grep -viE '^(api-ms-win-|advapi32|bcrypt|bcryptprimitives|combase|crypt32|dwmapi|gdi32|imm32|kernel32|ntdll|ole32|oleaut32|opengl32|shell32|uiautomationcore|user32|uxtheme|ws2_32)' || true)
if [[ -n "$extra" ]]; then
  echo "ERROR: $OUT_EXE imports non-system DLLs: $extra" >&2
  exit 1
fi

echo "Built static Windows binary: $OUT_EXE ($(du -sh "$OUT_EXE" | awk '{print $1}'))"
"$LM/llvm-objdump" -h "$OUT_EXE" | grep -E '\.rsrc' || {
  echo "ERROR: $OUT_EXE missing .rsrc resource section (icon/VERSIONINFO)" >&2
  exit 1
}
