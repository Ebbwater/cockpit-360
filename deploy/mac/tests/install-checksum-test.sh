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

# 1. Passing stub: valid archive + matching sidecar checksum (+ signed manifest when OpenSSL Ed25519 is present)
TEST_PUB_PEM=""
if command -v openssl >/dev/null && openssl genpkey -algorithm Ed25519 -out "$tmp/stub-priv.pem" 2>/dev/null; then
  openssl pkey -in "$tmp/stub-priv.pem" -pubout -out "$tmp/stub-pub.pem"
  TEST_PUB_PEM="$(cat "$tmp/stub-pub.pem")"
  printf '0000000000000000000000000000000000000000000000000000000000000000  Cockpit-360-macOS.zip\n' > "$tmp/STUB_SHA256SUMS"
  openssl pkeyutl -sign -rawin -inkey "$tmp/stub-priv.pem" -in "$tmp/STUB_SHA256SUMS" | openssl base64 -A > "$tmp/STUB_SHA256SUMS.sig"
  printf '\n' >> "$tmp/STUB_SHA256SUMS.sig"
fi

stub_good="$tmp/stub-good"
make_common_stubs "$stub_good"
cat >"$stub_good/curl" <<EOF
#!/usr/bin/env bash
out=""
url=""
while [[ \$# -gt 0 ]]; do
  case "\$1" in
    -o) out="\$2"; shift 2 ;;
    --retry|--max-time|--proto|--proto-redir) shift 2 ;;
    -*) shift ;;
    *) url="\$1"; shift ;;
  esac
done
case "\$url" in
  *SHA256SUMS)
    printf '0000000000000000000000000000000000000000000000000000000000000000  Cockpit-360-macOS.zip\n' >"\$out"
    ;;
  *SHA256SUMS.sig)
    cp "$tmp/STUB_SHA256SUMS.sig" "\$out"
    ;;
  *.sha256)
    printf '0000000000000000000000000000000000000000000000000000000000000000  Cockpit-360-macOS.zip\n' >"\$out"
    ;;
  *)
    printf 'fake-archive' >"\$out"
    ;;
esac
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
if [[ -n "$TEST_PUB_PEM" ]]; then
  env PATH="$stub_good:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" COCKPIT360_RELEASE_PUBKEY_PEM="$TEST_PUB_PEM" bash "$INSTALLER" >"$tmp/good.log" 2>&1
  good_rc=$?
else
  env PATH="$stub_good:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" bash "$INSTALLER" >"$tmp/good.log" 2>&1
  good_rc=$?
fi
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

# 4. Signed SHA256SUMS + SHA256SUMS.sig test via real OpenSSL Ed25519
if command -v openssl >/dev/null && openssl genpkey -algorithm Ed25519 -out "$tmp/priv.pem" 2>/dev/null; then
  openssl pkey -in "$tmp/priv.pem" -pubout -out "$tmp/pub.pem"
  PUB_PEM="$(cat "$tmp/pub.pem")"
  printf 'fake-archive' > "$tmp/real-archive"
  if command -v sha256sum >/dev/null; then
    REAL_HASH="$(sha256sum "$tmp/real-archive" | awk '{print $1}')"
  else
    REAL_HASH="$(shasum -a 256 "$tmp/real-archive" | awk '{print $1}')"
  fi
  printf '%s  Cockpit-360-macOS.zip\n' "$REAL_HASH" > "$tmp/SHA256SUMS"
  cp "$tmp/SHA256SUMS" "$tmp/ARCHIVE.sha256"
  openssl pkeyutl -sign -rawin -inkey "$tmp/priv.pem" -in "$tmp/SHA256SUMS" | openssl base64 -A > "$tmp/SHA256SUMS.sig"
  printf '\n' >> "$tmp/SHA256SUMS.sig"

  stub_signed="$tmp/stub-signed"
  cp -r "$stub_good" "$stub_signed"
  cat >"$stub_signed/shasum" <<'EOF'
#!/usr/bin/env bash
exec sha256sum -c "$4"
EOF
  if ! command -v sha256sum >/dev/null; then
    cp "$stub_good/shasum" "$stub_signed/shasum"
  fi
  chmod +x "$stub_signed/shasum"

  cat >"$stub_signed/curl" <<EOF
#!/usr/bin/env bash
out=""
url=""
while [[ \$# -gt 0 ]]; do
  case "\$1" in
    -o) out="\$2"; shift 2 ;;
    --retry|--max-time|--proto|--proto-redir) shift 2 ;;
    -*) shift ;;
    *) url="\$1"; shift ;;
  esac
done
case "\$url" in
  *SHA256SUMS) cp "$tmp/SHA256SUMS" "\$out" ;;
  *SHA256SUMS.sig) cp "$tmp/SHA256SUMS.sig" "\$out" ;;
  *.sha256) cp "$tmp/ARCHIVE.sha256" "\$out" ;;
  *) cp "$tmp/real-archive" "\$out" ;;
esac
EOF
  chmod +x "$stub_signed/curl"

  set +e
  env PATH="$stub_signed:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" COCKPIT360_RELEASE_PUBKEY_PEM="$PUB_PEM" bash "$INSTALLER" >"$tmp/signed-good.log" 2>&1
  signed_good_rc=$?
  printf '%s  Cockpit-360-macOS.zip\n' "0000000000000000000000000000000000000000000000000000000000000000" > "$tmp/SHA256SUMS"
  env PATH="$stub_signed:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" COCKPIT360_RELEASE_PUBKEY_PEM="$PUB_PEM" bash "$INSTALLER" >"$tmp/signed-bad.log" 2>&1
  signed_bad_rc=$?
  set -e

  test "$signed_good_rc" -eq 0
  test "$signed_bad_rc" -ne 0
  grep -qi 'signature verification failed' "$tmp/signed-bad.log"

  # 5. Pinned key enforcement: without override, manifest signed by untrusted key must fail.
  cp "$tmp/ARCHIVE.sha256" "$tmp/SHA256SUMS"
  set +e
  env PATH="$stub_signed:$PATH" COCKPIT360_INSTALL_DIR="$tmp/apps" bash "$INSTALLER" >"$tmp/pinned-reject.log" 2>&1
  pinned_reject_rc=$?
  set -e
  test "$pinned_reject_rc" -ne 0
  grep -qi 'signature verification failed' "$tmp/pinned-reject.log"
fi
echo "PASS: all install checksum and Ed25519 signature tests passed"
