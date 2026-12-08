#!/usr/bin/env bash
# Headless Xvfb startup smoke check for the compiled cockpit-360 desktop binary.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_PATH=""
WAIT_SECS="3"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin)
      [[ $# -ge 2 ]] || { echo "--bin requires a path" >&2; exit 1; }
      BIN_PATH="$2"
      shift 2
      ;;
    --wait-secs)
      [[ $# -ge 2 ]] || { echo "--wait-secs requires an integer" >&2; exit 1; }
      WAIT_SECS="$2"
      shift 2
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

command -v xvfb-run >/dev/null || { echo "error: xvfb-run is required for headless smoke test" >&2; exit 1; }
if command -v ldconfig >/dev/null || [[ -x /sbin/ldconfig ]]; then
  LDCONFIG_BIN="$(command -v ldconfig || echo /sbin/ldconfig)"
  if ! "$LDCONFIG_BIN" -p | grep -q 'libxkbcommon-x11\.so\.0'; then
    echo "error: missing libxkbcommon-x11.so.0 runtime library (install package libxkbcommon-x11-0)" >&2
    exit 1
  fi
fi

if [[ -z "$BIN_PATH" ]]; then
  TARGET_BASE="${CARGO_TARGET_DIR:-$REPO_ROOT/target}"
  cargo build --locked -p cockpit-ui --bin cockpit-360 --manifest-path "$REPO_ROOT/Cargo.toml"
  BIN_PATH="$TARGET_BASE/debug/cockpit-360"
fi

[[ -x "$BIN_PATH" ]] || { echo "error: binary not executable at $BIN_PATH" >&2; exit 1; }

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/home" "$tmp/config"
LOG_FILE="$tmp/smoke.log"

set +e
env \
  -u WAYLAND_DISPLAY \
  HOME="$tmp/home" \
  XDG_CONFIG_HOME="$tmp/config" \
  COCKPIT360_NO_UPDATE_CHECK=1 \
  COCKPIT360_DISABLE_KEYCHAIN=1 \
  LIBGL_ALWAYS_SOFTWARE=1 \
  RUST_LOG=info \
  xvfb-run -a -s "-screen 0 1280x800x24" \
    timeout -k 2s "${WAIT_SECS}s" "$BIN_PATH" >"$LOG_FILE" 2>&1
rc=$?
set -e

if grep -Eqi "panicked at|fatal error|SIGSEGV|SIGABRT" "$LOG_FILE"; then
  cat "$LOG_FILE" >&2
  echo "error: cockpit-360 crashed or panicked under Xvfb (exit=$rc)" >&2
  exit 1
fi

# 124/137/143 = terminated by timeout after staying alive for WAIT_SECS; 0 = clean exit.
if [[ "$rc" -ne 124 && "$rc" -ne 137 && "$rc" -ne 143 && "$rc" -ne 0 ]]; then
  cat "$LOG_FILE" >&2
  echo "error: cockpit-360 exited prematurely under Xvfb (exit=$rc)" >&2
  exit 1
fi

echo "smoke-xvfb: cockpit-360 stayed alive for ${WAIT_SECS}s under Xvfb with zero panics (exit=$rc)"
cat "$LOG_FILE"
