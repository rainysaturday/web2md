#!/usr/bin/env bash
#
# Host-side smoke test for the C ABI.
#
# Builds `libweb2md.so` for the host, compiles `tests/c/ffi_smoke.c` against the
# public header in `include/web2md.h`, links it against the shared library and
# runs it. Proves the ABI is usable from plain C without any Rust code.
#
# Usage: tests/c/run.sh

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

echo "==> Building libweb2md.so (host, ffi + js)"
cargo build --no-default-features --features ffi,js

case "$(uname -s)" in
  Darwin) LIB_NAME="libweb2md.dylib" ;;
  MINGW*|MSYS*|CYGWIN*) LIB_NAME="web2md.dll" ;;
  *) LIB_NAME="libweb2md.so" ;;
esac
LIB_DIR="$ROOT/target/debug"
LIB="$LIB_DIR/$LIB_NAME"
[[ -f "$LIB" ]] || { echo "native library not found at $LIB_DIR" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "==> Compiling tests/c/ffi_smoke.c against include/web2md.h"
cc -std=c11 -Wall -Wextra -Werror \
  -I "$ROOT/include" \
  "$ROOT/tests/c/ffi_smoke.c" \
  -o "$WORK/ffi_smoke" \
  "$LIB" \
  -Wl,-rpath,"$LIB_DIR"

echo "==> Running the C smoke test"
"$WORK/ffi_smoke"
