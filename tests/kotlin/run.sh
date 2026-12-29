#!/usr/bin/env bash
#
# Host-side smoke test for the Kotlin wrapper in `android/web2md`.
#
# It compiles the actual Kotlin wrapper (the same sources an Android app uses)
# plus `tests/kotlin/SmokeTest.kt`, loads the host build of `libweb2md.so` and
# runs the smoke test inside a JVM. This is the closest thing to an Android
# device that is available without an Android SDK: the JNI entry points, the
# string marshalling and the Kotlin API are all exercised for real.
#
# Requirements: a `kotlinc` on the PATH (or `KOTLINC=/path/to/kotlinc/bin/kotlinc`)
# and a Java runtime (11+).
#
# Usage: tests/kotlin/run.sh

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

echo "==> Building libweb2md.so (host, jni)"
cargo build --no-default-features --features jni

case "$(uname -s)" in
  Darwin) LIB_NAME="libweb2md.dylib" ;;
  MINGW*|MSYS*|CYGWIN*) LIB_NAME="web2md.dll" ;;
  *) LIB_NAME="libweb2md.so" ;;
esac
LIB_DIR="$ROOT/target/debug"
[[ -f "$LIB_DIR/$LIB_NAME" ]] || { echo "native library not found at $LIB_DIR" >&2; exit 1; }

KOTLINC_BIN="${KOTLINC:-}"
if [[ -z "$KOTLINC_BIN" ]]; then
  KOTLINC_BIN="$(command -v kotlinc || true)"
fi
if [[ -z "$KOTLINC_BIN" ]]; then
  echo "kotlinc not found; set KOTLINC=/path/to/kotlinc/bin/kotlinc" >&2
  exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "==> Compiling the Kotlin wrapper and the smoke test with kotlinc"
"$KOTLINC_BIN" \
  "$ROOT"/android/web2md/src/main/java/com/web2md/*.kt \
  "$ROOT/tests/kotlin/SmokeTest.kt" \
  -include-runtime \
  -d "$WORK/smoke.jar"

echo "==> Running the smoke test inside a JVM"
# The smoke test prints non-ASCII text; make sure the console can show it.
export LANG="${LANG:-C.UTF-8}"
java -Dfile.encoding=UTF-8 \
  -Djava.library.path="$LIB_DIR" \
  -cp "$WORK/smoke.jar" \
  com.web2md.smoke.SmokeTestKt
