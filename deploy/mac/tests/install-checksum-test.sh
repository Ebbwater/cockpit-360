#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
INSTALLER="$REPO_ROOT/deploy/mac/install.sh"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/apps"

make_common_stubs() {
  local dir="$1"
  mkdir -p "$dir"
  cat >"$dir/uname" <<'EOF'
#!/usr/bin/env bash
case "${1:-}" in
  -s) echo "Darwin" ;;
  -m) echo "arm64" ;;
  *) echo "Darwin" ;;
esac
EOF
  cat >"$dir/ditto" <<'EOF'
#!/usr/bin/env bash
if [[ "${1:-}" == "-x" ]]; then
  mkdir -p "${4}/Cockpit 360.app"
else
  mkdir -p "${2}"
fi
EOF
  cat >"$dir/codesign" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
  cat >"$dir/sudo" <<'EOF'
#!/usr/bin/env bash
exec "$@"
EOF
  chmod +x "$dir/uname" "$dir/ditto" "$dir/codesign" "$dir/sudo"
}

# 1. Passing stub: valid archive + matching sidecar checksum
stub_good="$tmp/stub-good"
make_common_stubs "$stub_good"
cat >"$stub_good/curl" <<'EOF'
#!/usr/bin/env bash
out=""
url=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    --retry|--max-time|--proto|--proto-redir) shift 2 ;;
    -*) shift ;;
    *) url="$1"; shift ;;
  esac
done
if [[ "$url" == *.sha256 ]]; then
  printf '0000000000000000000000000000000000000000000000000000000000000000  Cockpit-360-macOS.zip\n' >"$out"
else
  printf 'fake-archive' >"$out"
fi
EOF
cat >"$stub_good/shasum" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
chmod +x "$stub_good/curl" "$stub_good/shasum"

# 2. Missing .sha256 stub: sidecar download fails
stub_missing_sha="$tmp/stub-missing-sha"
cp -r "$stub_good" "$stub_missing_sha"
cat >"$stub_missing_sha/curl" <<'EOF'
#!/usr/bin/env bash
out=""
url=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    --retry|--max-time|--proto|--proto-redir) shift 2 ;;
    -*) shift ;;
    *) url="$1"; shift ;;
  esac
done
if [[ "$url" == *.sha256 ]]; then
  exit 1
fi
printf 'fake-archive' >"$out"
EOF
chmod +x "$stub_missing_sha/curl"

# 3. Mismatch stub: sidecar downloads, shasum fails
stub_mismatch="$tmp/stub-mismatch"
cp -r "$stub_good" "$stub_mismatch"
cat >"$stub_mismatch/shasum" <<'EOF'
#!/usr/bin/env bash
echo "Cockpit-360-macOS.zip: FAILED" >&2
exit 1
EOF
chmod +x "$stub_mismatch/shasum"

set +e
env PATH="$stub_good:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" bash "$INSTALLER" >"$tmp/good.log" 2>&1
good_rc=$?
env PATH="$stub_missing_sha:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" bash "$INSTALLER" >"$tmp/bad.log" 2>&1
bad_rc=$?
env PATH="$stub_mismatch:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" bash "$INSTALLER" >"$tmp/mismatch.log" 2>&1
mismatch_rc=$?
set -e

test "$good_rc" -eq 0
test "$bad_rc" -ne 0
grep -qi 'checksum' "$tmp/bad.log"
test "$mismatch_rc" -ne 0
grep -qi 'checksum' "$tmp/mismatch.log"
