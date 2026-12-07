#!/usr/bin/env bash
# Regression proof for the Xerces configuration bootstrap-makemsix.sh uses.
#
#   bash deploy/windows/msix/test-sdk-config.sh
#   bash deploy/windows/msix/test-sdk-config.sh --negative-old-invocation
#   COCKPIT_MSIX_SDK_TREE=/tmp/msix-sdk bash deploy/windows/msix/test-sdk-config.sh
#
# Verifies that bootstrap-makemsix.sh pins -Dtranscoder=gnuiconv and
# -Dmessage-loader=inmemory so an ICU header installation on the runner cannot
# break the C++14 Xerces compile inside msix-packaging.
set -uo pipefail

HERE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
GATE="$HERE/bootstrap-makemsix.sh"
MSIX_SDK_COMMIT="25a65f5c1690930813bcc10cdf1d59fa865f2bb1"

MODE="all"
SDK_TREE="${COCKPIT_MSIX_SDK_TREE:-}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --negative-old-invocation) MODE="negative"; shift ;;
    --sdk-tree)
      [[ $# -ge 2 ]] || { echo "error: --sdk-tree needs a directory" >&2; exit 2; }
      SDK_TREE="$2"; shift 2 ;;
    -h|--help)
      sed -n '2,10p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *)
      echo "error: unknown argument: $1" >&2; exit 2 ;;
  esac
done

[[ -f "$GATE" ]] || { echo "error: bootstrap not found: $GATE" >&2; exit 2; }
for tool in cmake make git; do
  command -v "$tool" >/dev/null || { echo "error: $tool is required" >&2; exit 2; }
done

PASSED=0
FAILED=0
GAPS=0
pass() { PASSED=$((PASSED + 1)); printf '\nPASS %s\n' "$1"; }
fail() { FAILED=$((FAILED + 1)); printf '\nFAIL %s\n     %s\n' "$1" "$2"; }
gap()  { GAPS=$((GAPS + 1));   printf '\nGAP  %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }

WORK="$(mktemp -d "${TMPDIR:-/tmp}/cockpit-msix-config-test.XXXXXX")"
cleanup() { rm -rf -- "$WORK"; }
trap cleanup EXIT

TREE=""
if [[ -n "$SDK_TREE" ]]; then
  [[ -d "$SDK_TREE" ]] || { echo "error: --sdk-tree is not a directory: $SDK_TREE" >&2; exit 2; }
  TREE="$(cd -- "$SDK_TREE" && pwd)"
  echo "== sdk tree: $TREE (supplied)"
else
  TREE="$WORK/sdk"
  echo "== fetching msix-packaging $MSIX_SDK_COMMIT into $TREE"
  git -C "$WORK" init -q sdk
  git -C "$TREE" remote add origin https://github.com/microsoft/msix-packaging.git
  git -C "$TREE" fetch -q --depth 1 origin "$MSIX_SDK_COMMIT"
  git -C "$TREE" checkout -q FETCH_HEAD
  git -C "$TREE" rm -q --cached \
    lib/openssl/boringssl lib/openssl/krb5 \
    lib/openssl/pyca-cryptography lib/openssl/wycheproof 2>/dev/null || true
  git -C "$TREE" submodule update --init --recursive --depth 1 -q
fi

HEAD_SHA="$(git -C "$TREE" rev-parse HEAD 2>/dev/null || echo unknown)"
echo "== sdk commit: $HEAD_SHA"
echo "== verifying the tree with the bootstrap's own digest gate"
if DIGEST_OUT="$(bash "$GATE" --digest-only "$TREE" 2>&1)"; then
  note "$DIGEST_OUT"
else
  printf '%s\n' "$DIGEST_OUT" >&2
  echo "error: the supplied tree is not the pinned source" >&2
  exit 2
fi

CONFIG_TREE="$WORK/sdk-config-copy"
mkdir -p "$CONFIG_TREE"
if ! tar -C "$TREE" --exclude=./.git -cf - . | tar -C "$CONFIG_TREE" -xf -; then
  echo "error: could not copy the pinned tree" >&2
  exit 2
fi

extract_configure_flags() {
  awk '
    /cmake -DCMAKE_BUILD_TYPE=Release/ { inblock = 1 }
    inblock { print }
    inblock && /"\$WORK\/sdk"/ { exit }
  ' "$GATE" | grep -oE -- '-D[A-Za-z0-9_-]+=[^ \\]*' | sort -u
}

mapfile -t ALL_FLAGS < <(extract_configure_flags)
REPAIR_FLAGS=()
BASE_FLAGS=()
for flag in "${ALL_FLAGS[@]}"; do
  case "$flag" in
    -Dtranscoder=*|-Dmessage-loader=*) REPAIR_FLAGS+=("$flag") ;;
    *) BASE_FLAGS+=("$flag") ;;
  esac
done

CONFIG_ENV=()
TOOLCHAIN=()
HAVE_CLANG=0
if command -v clang >/dev/null 2>&1 && command -v clang++ >/dev/null 2>&1; then
  HAVE_CLANG=1
  TOOLCHAIN=(-DCMAKE_TOOLCHAIN_FILE="$CONFIG_TREE/cmake/linux.cmake")
  COMPILER_DESC="clang/clang++ via cmake/linux.cmake"
else
  CONFIG_ENV=(CC=gcc CXX=g++)
  COMPILER_DESC="gcc/g++ fallback"
fi

P2_OK=1
cite() {
  local rel="$1" needle="$2" hit
  hit="$(grep -n -F -- "$needle" "$TREE/$rel" 2>/dev/null | head -1)"
  if [[ -n "$hit" ]]; then
    note "$rel:$hit"
  else
    note "MISSING: $rel does not contain: $needle"
    P2_OK=0
  fi
}

citations() {
  cite "CMakeLists.txt" 'set(CMAKE_CXX_STANDARD 14)'
  cite "lib/xerces/CMakeLists.txt" 'set(CMAKE_CXX_STANDARD 14)'
  cite "lib/xerces/CMakeLists.txt" 'include(XercesICU)'
  cite "lib/xerces/CMakeLists.txt" 'include(XercesTranscoderSelection)'
  cite "lib/xerces/cmake/XercesICU.cmake" 'find_package(ICU COMPONENTS uc data)'
  cite "lib/xerces/cmake/XercesTranscoderSelection.cmake" 'if(ICU_FOUND)'
  cite "lib/xerces/cmake/XercesTranscoderSelection.cmake" 'list(APPEND transcoders icu)'
  cite "lib/xerces/src/xercesc/util/regx/RangeToken.cpp" '#if XERCES_USE_TRANSCODER_ICU'
}

make_synthetic_icu() {
  local prefix="$1" cc="${CC:-cc}"
  mkdir -p "$prefix/include/unicode" "$prefix/lib"
  cat > "$prefix/include/unicode/uvernum.h" <<'H'
#define U_ICU_VERSION "74.2"
#define U_ICU_VERSION_MAJOR_NUM 74
#define U_ICU_VERSION_MINOR_NUM 2
H
  cat > "$prefix/include/unicode/utypes.h" <<'H'
#ifndef FIXTURE_UTYPES_H
#define FIXTURE_UTYPES_H
#include "unicode/uvernum.h"
typedef char16_t UChar;
#endif
H
  cat > "$prefix/include/unicode/char16ptr.h" <<'H'
#ifndef FIXTURE_CHAR16PTR_H
#define FIXTURE_CHAR16PTR_H
#include <string_view>
#include <type_traits>
#include "unicode/utypes.h"
namespace icu_fixture {
template <typename T, typename U>
constexpr bool same = std::is_same_v<T, U>;
inline std::u16string_view view(const UChar* p, std::size_t n) { return std::u16string_view(p, n); }
}
#endif
H
  cat > "$prefix/include/unicode/uchar.h" <<'H'
#ifndef FIXTURE_UCHAR_H
#define FIXTURE_UCHAR_H
#include "unicode/utypes.h"
#include "unicode/char16ptr.h"
#include "unicode/uvernum.h"
#endif
H
  cat > "$prefix/include/unicode/uset.h" <<'H'
#ifndef FIXTURE_USET_H
#define FIXTURE_USET_H
#include "unicode/utypes.h"
#endif
H
  printf 'void icu_fixture_uc(void) {}\n' > "$prefix/uc.c"
  printf 'void icu_fixture_data(void) {}\n' > "$prefix/dt.c"
  "$cc" -shared -fPIC -o "$prefix/lib/libicuuc.so" "$prefix/uc.c" || return 1
  "$cc" -shared -fPIC -o "$prefix/lib/libicudata.so" "$prefix/dt.c" || return 1
}

configure() {
  local build="$1"; shift 2
  mkdir -p "$build"
  (
    cd "$build" || exit 1
    env "${CONFIG_ENV[@]}" cmake "${BASE_FLAGS[@]}" "${TOOLCHAIN[@]}" \
      -DCMAKE_EXPORT_COMPILE_COMMANDS=ON "$@" "$CONFIG_TREE"
  ) > "$build/configure.log" 2>&1
}

cache_field() {
  grep -E "^$2:" "$1/CMakeCache.txt" 2>/dev/null | head -1 | sed "s/^$2://"
}

config_macro() {
  local file="$1/lib/xerces/config.h"
  if grep -qE "^#define $2 " "$file" 2>/dev/null; then echo defined
  elif grep -qE "^/\* #undef $2 \*/" "$file" 2>/dev/null; then echo undefined
  else echo absent; fi
}

compiler_std() {
  local flags="$1/lib/xerces/src/CMakeFiles/xerces-c.dir/flags.make"
  grep -E '^CXX_FLAGS =' "$flags" 2>/dev/null | grep -oE '\-std=[A-Za-z0-9+]+' | tail -1
}

compile_rangetoken() {
  local build="$1" log="$1/rangetoken.log"
  (
    cd "$build/lib/xerces/src" || exit 1
    make xercesc/util/regx/RangeToken.cpp.o
  ) > "$log" 2>&1
}

property_p1() {
  local have_transcoder="" have_msgloader="" missing=()
  for flag in "${ALL_FLAGS[@]}"; do
    case "$flag" in
      -Dtranscoder=gnuiconv) have_transcoder="$flag" ;;
      -Dmessage-loader=inmemory) have_msgloader="$flag" ;;
    esac
  done
  for want in -DUSE_VALIDATION_PARSER=on -DMSIX_PACK=on -DSKIP_BUNDLES=on -DLINUX=on; do
    local seen=0
    for flag in "${BASE_FLAGS[@]}"; do [[ "$flag" == "$want" ]] && seen=1; done
    [[ "$seen" -eq 1 ]] || missing+=("$want")
  done
  if [[ -n "$have_transcoder" && -n "$have_msgloader" && ${#missing[@]} -eq 0 ]]; then
    pass "P1: bootstrap cmake invocation sets $have_transcoder $have_msgloader and pack options"
  else
    fail "P1" "flags=${ALL_FLAGS[*]}"
  fi
}

property_p2() {
  citations
  if [[ "$P2_OK" -eq 1 ]]; then
    pass "P2: pinned-tree ICU selection and C++14 rules verified"
  else
    fail "P2" "expected lines missing in $TREE"
  fi
}

property_p3_p4() {
  local fake="$WORK/synthetic-icu"
  make_synthetic_icu "$fake" || { fail "P3/P4" "synthetic ICU build failed"; return; }
  local fake_flag="-DICU_ROOT=$fake"

  configure "$WORK/build-old" "old" "$fake_flag"
  local old_rc=$?
  local old_transcoder old_icu_macro old_std old_compile_rc
  old_transcoder="$(cache_field "$WORK/build-old" transcoder)"
  old_icu_macro="$(config_macro "$WORK/build-old" XERCES_USE_TRANSCODER_ICU)"
  old_std="$(compiler_std "$WORK/build-old")"
  compile_rangetoken "$WORK/build-old"
  old_compile_rc=$?
  if [[ "$old_rc" -eq 0 && "$old_transcoder" == "STRING=icu" && "$old_icu_macro" == "defined" && "$old_std" == "-std=c++14" && "$old_compile_rc" -ne 0 ]]; then
    pass "P3: pre-repair invocation picks ICU and fails C++14 compile"
  else
    fail "P3" "old_rc=$old_rc transcoder=$old_transcoder icu=$old_icu_macro std=$old_std compile_rc=$old_compile_rc"
  fi

  configure "$WORK/build-new" "new" "$fake_flag" "${REPAIR_FLAGS[@]}"
  local new_rc=$?
  local new_transcoder new_msgloader new_icu_macro new_gnu_macro new_std new_compile_rc
  new_transcoder="$(cache_field "$WORK/build-new" transcoder)"
  new_msgloader="$(cache_field "$WORK/build-new" message-loader)"
  new_icu_macro="$(config_macro "$WORK/build-new" XERCES_USE_TRANSCODER_ICU)"
  new_gnu_macro="$(config_macro "$WORK/build-new" XERCES_USE_TRANSCODER_GNUICONV)"
  new_std="$(compiler_std "$WORK/build-new")"
  compile_rangetoken "$WORK/build-new"
  new_compile_rc=$?
  if [[ "$new_rc" -eq 0 && "$new_transcoder" == "STRING=gnuiconv" && "$new_msgloader" == "STRING=inmemory" && "$new_icu_macro" == "undefined" && "$new_gnu_macro" == "defined" && "$new_std" == "-std=c++14" && "$new_compile_rc" -eq 0 ]]; then
    pass "P4: repaired invocation picks gnuiconv+inmemory and compiles RangeToken.cpp"
  else
    fail "P4" "new_rc=$new_rc transcoder=$new_transcoder msgloader=$new_msgloader icu=$new_icu_macro gnu=$new_gnu_macro std=$new_std compile_rc=$new_compile_rc"
  fi
}

if [[ "$MODE" == "negative" ]]; then
  property_p2
  local_fake="$WORK/synthetic-icu"
  make_synthetic_icu "$local_fake" || exit 2
  configure "$WORK/build-old" "old" "-DICU_ROOT=$local_fake"
  compile_rangetoken "$WORK/build-old"
  old_compile_rc=$?
  [[ "$(cache_field "$WORK/build-old" transcoder)" == "STRING=icu" && "$old_compile_rc" -ne 0 ]]
  exit $?
fi

property_p1
property_p2
property_p3_p4

gap "Real hosted ubuntu-latest image compile uses clang ($COMPILER_DESC here)"
echo "== $PASSED passed, $FAILED failed, $GAPS gap(s)"
[[ "$FAILED" -eq 0 ]]
