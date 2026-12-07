#!/usr/bin/env bash
# Build Microsoft's cross-platform MSIX SDK (`makemsix`) on Linux.
#
#   bash deploy/windows/msix/bootstrap-makemsix.sh [install-dir]
#   bash deploy/windows/msix/bootstrap-makemsix.sh --digest-only <source-tree>
#
# The Store package is packed with Microsoft's own tooling rather than a
# home-grown zip writer, so the block map, content types and manifest
# validation come from the same code the ecosystem uses. The SDK is built
# from a pinned upstream commit; the worktree digest below pins the bytes we
# compile, so an upstream rewrite cannot slip into a package unnoticed.
#
# `--digest-only` hashes an already-fetched tree, prints the digest, compares
# it with the pinned value and stops (read-only).
#
# The digest is computed under forced `C` collation (`LC_ALL=C LANG=C
# LC_COLLATE=C LANGUAGE=`) so dictionary collation in en_US.UTF-8 cannot reorder
# files before `sha256sum`.
#
# Needs for a full build: git, cmake >= 3.29, a C/C++ toolchain, make. Prints
# the makemsix path on success.
set -euo pipefail

MSIX_SDK_COMMIT_DEFAULT="25a65f5c1690930813bcc10cdf1d59fa865f2bb1"
# Digest of the source worktree outside .git under forced `C` collation.
MSIX_SDK_SHA256_PINNED="5b850191232ff0034df1eaf8fc09642651ca38535d0113138e70e914cffc93b6"
# Override only when deliberately bumping the commit: a digest override is
# accepted only together with a non-default COCKPIT_MSIX_SDK_COMMIT.
MSIX_SDK_COMMIT="${COCKPIT_MSIX_SDK_COMMIT:-$MSIX_SDK_COMMIT_DEFAULT}"

usage() {
  cat >&2 <<'USAGE'
usage: bash deploy/windows/msix/bootstrap-makemsix.sh [install-dir]
       bash deploy/windows/msix/bootstrap-makemsix.sh --digest-only <source-tree>

Fetches and builds the pinned MSIX SDK, checking the source worktree digest
before compiling. --digest-only only hashes an existing tree and compares it
with the pin (read-only).

Environment (deliberate commit bumps only):
  COCKPIT_MSIX_SDK_COMMIT  upstream commit to build instead of the pinned one
  COCKPIT_MSIX_SDK_SHA256  expected digest; refused while the pinned commit is
                           in use, and refused when set but empty
USAGE
}

DIGEST_ONLY=0
DIGEST_DIR=""
INSTALL_DIR="${RUNNER_TEMP:-/tmp}/cockpit-msix-sdk"
INSTALL_DIR_SET=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --digest-only)
      [[ $# -ge 2 ]] || { echo "error: --digest-only needs a source tree" >&2; usage; exit 2; }
      DIGEST_ONLY=1
      DIGEST_DIR="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      break
      ;;
    -*)
      echo "error: unknown option: $1" >&2
      usage
      exit 2
      ;;
    *)
      [[ "$INSTALL_DIR_SET" -eq 0 ]] || { echo "error: more than one install dir" >&2; usage; exit 2; }
      INSTALL_DIR="$1"
      INSTALL_DIR_SET=1
      shift
      ;;
  esac
done
if [[ $# -gt 0 ]]; then
  echo "error: unexpected argument: $1" >&2
  usage
  exit 2
fi

if [[ -n "${COCKPIT_MSIX_SHA256+x}" ]]; then
  echo "error: COCKPIT_MSIX_SHA256 is not supported; it cannot disable the digest check" >&2
  echo "       use COCKPIT_MSIX_SDK_COMMIT + COCKPIT_MSIX_SDK_SHA256 for a deliberate bump" >&2
  exit 2
fi

MSIX_SDK_SHA256="$MSIX_SDK_SHA256_PINNED"
if [[ -n "${COCKPIT_MSIX_SDK_SHA256+x}" ]]; then
  if [[ -z "$COCKPIT_MSIX_SDK_SHA256" ]]; then
    echo "error: COCKPIT_MSIX_SDK_SHA256 is set but empty; an empty override cannot disable the digest check" >&2
    exit 2
  fi
  if [[ "$MSIX_SDK_COMMIT" == "$MSIX_SDK_COMMIT_DEFAULT" ]]; then
    echo "error: refusing COCKPIT_MSIX_SDK_SHA256 while building the built-in pinned commit" >&2
    echo "       $MSIX_SDK_COMMIT_DEFAULT" >&2
    echo "       a digest override is only valid together with a deliberate COCKPIT_MSIX_SDK_COMMIT bump" >&2
    exit 2
  fi
  MSIX_SDK_SHA256="$COCKPIT_MSIX_SDK_SHA256"
fi

# Digest of one worktree under forced C collation for the whole pipeline.
msix_sdk_worktree_digest() {
  local root="$1"
  (
    cd "$root"
    export LC_ALL=C LANG=C LC_COLLATE=C LANGUAGE=
    find . -path ./.git -prune -o -type f -print0 \
      | sort -z \
      | xargs -0 sha256sum \
      | sha256sum \
      | cut -d' ' -f1
  )
}

msix_sdk_check_digest() {
  local root="$1" actual="$2"
  if [[ "$actual" == "$MSIX_SDK_SHA256" ]]; then
    echo "msix-packaging worktree digest matches the pinned value: $actual"
    return 0
  fi
  {
    echo "error: msix-packaging worktree digest does not match the pinned value"
    echo "  tree:          $root"
    echo "  actual digest: $actual"
    echo "  pinned digest: $MSIX_SDK_SHA256"
  } >&2
  return 1
}

if [[ "$DIGEST_ONLY" -eq 1 ]]; then
  [[ -n "$DIGEST_DIR" ]] || { echo "error: --digest-only needs a source tree" >&2; usage; exit 2; }
  [[ -d "$DIGEST_DIR" ]] || { echo "error: not a directory: $DIGEST_DIR" >&2; exit 2; }
  actual="$(msix_sdk_worktree_digest "$DIGEST_DIR")"
  if ! msix_sdk_check_digest "$DIGEST_DIR" "$actual"; then
    exit 1
  fi
  exit 0
fi

command -v cmake >/dev/null || { echo "cmake is required (>= 3.29)" >&2; exit 2; }
command -v git >/dev/null || { echo "git is required" >&2; exit 2; }

WORK="$(mktemp -d)"
trap 'rm -rf -- "$WORK"' EXIT

echo "== fetching msix-packaging $MSIX_SDK_COMMIT"
git -C "$WORK" init -q sdk
git -C "$WORK/sdk" remote add origin https://github.com/microsoft/msix-packaging.git
git -C "$WORK/sdk" fetch -q --depth 1 origin "$MSIX_SDK_COMMIT"
git -C "$WORK/sdk" checkout -q FETCH_HEAD
# Drop the four stale vendored-openssl test gitlinks (no .gitmodules URLs) before
# initializing submodules; git rm --cached alters index only, leaving worktree untouched.
git -C "$WORK/sdk" rm -q --cached \
  lib/openssl/boringssl lib/openssl/krb5 \
  lib/openssl/pyca-cryptography lib/openssl/wycheproof 2>/dev/null || true
git -C "$WORK/sdk" submodule update --init --recursive --depth 1 -q

echo "== checking msix-packaging worktree digest"
actual="$(msix_sdk_worktree_digest "$WORK/sdk")"
if ! msix_sdk_check_digest "$WORK/sdk" "$actual"; then
  exit 1
fi

echo "== configuring (pack support on, gnuiconv transcoder, samples/tests off)"
TOOLCHAIN=()
CLANG_ENV=()
if command -v clang >/dev/null && command -v clang++ >/dev/null; then
  TOOLCHAIN=(-DCMAKE_TOOLCHAIN_FILE="$WORK/sdk/cmake/linux.cmake")
else
  CLANG_ENV=(CC=gcc CXX=g++)
fi
mkdir -p "$WORK/build"
(
  cd "$WORK/build"
  env "${CLANG_ENV[@]}" cmake -DCMAKE_BUILD_TYPE=Release \
    "${TOOLCHAIN[@]}" \
    -DSKIP_BUNDLES=on -DUSE_VALIDATION_PARSER=on \
    -DMSIX_PACK=on -DMSIX_SAMPLES=off -DMSIX_TESTS=off -DLINUX=on \
    -Dtranscoder=gnuiconv -Dmessage-loader=inmemory \
    "$WORK/sdk" >/dev/null
  make -j"$(nproc)" makemsix >/dev/null
)

mkdir -p "$INSTALL_DIR/bin" "$INSTALL_DIR/lib"
cp "$WORK/build/bin/makemsix" "$INSTALL_DIR/bin/"
cp "$WORK/build/lib/libmsix.so" "$INSTALL_DIR/lib/"
echo "makemsix: $INSTALL_DIR/bin/makemsix"
LD_LIBRARY_PATH="$INSTALL_DIR/lib" "$INSTALL_DIR/bin/makemsix" -? | head -3
