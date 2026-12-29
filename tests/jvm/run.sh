#!/usr/bin/env bash
#
# Host-side smoke test for the JNI bindings.
#
# It builds `libweb2md.so` for the host, checks that the symbols exported by the
# library match the native methods declared in the Java mirror of the Kotlin
# wrapper, and then runs that smoke test inside a real JVM.
#
# This exercises exactly the code path an Android app uses — `System.loadLibrary`
# plus the `Java_com_web2md_Web2Md_*` exports — without needing an Android SDK.
# It needs a `java` runtime that can compile single-file source programs
# (Java 11+; the full JDK is not required).
#
# Usage: tests/jvm/run.sh

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

echo "==> Building libweb2md.so (host, ffi + jni)"
cargo build --no-default-features --features jni

case "$(uname -s)" in
  Darwin) LIB_NAME="libweb2md.dylib" ;;
  MINGW*|MSYS*|CYGWIN*) LIB_NAME="web2md.dll" ;;
  *) LIB_NAME="libweb2md.so" ;;
esac
LIB_DIR="$ROOT/target/debug"
LIB="$LIB_DIR/$LIB_NAME"
[[ -f "$LIB" ]] || { echo "native library not found at $LIB_DIR" >&2; exit 1; }

JAVA_SOURCE="$ROOT/tests/jvm/src/com/web2md/Web2Md.java"

echo "==> Checking exported JNI symbols against the Java mirror"
python3 "$ROOT/tests/jvm/check_symbols.py" "$JAVA_SOURCE" "$LIB"

echo "==> Running the smoke test inside a JVM"
# The smoke test prints non-ASCII text; make sure the console can show it.
export LANG="${LANG:-C.UTF-8}"
java -Dfile.encoding=UTF-8 -Djava.library.path="$LIB_DIR" "$JAVA_SOURCE"
