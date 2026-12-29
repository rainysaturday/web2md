#!/usr/bin/env python3
"""Check that the JNI symbols exported by `libweb2md.so` match the native
methods declared in the Java mirror of the Kotlin wrapper.

The expected symbol names are derived from the Java source exactly the way the
JVM derives them (JNI name mangling: `.`/`/` become `_`, `_` becomes `_1`), so
this catches both missing exports and exports that nothing declares.

Usage: check_symbols.py <java-source> <shared-library>
"""

import re
import subprocess
import sys

# A native method declaration is a single line such as
#     private native String pageMarkdownNative(long handle);
# Anchoring to the start of a line keeps doc comments (which may mention the
# word "native") out of the match.
NATIVE_RE = re.compile(
    r"^[ \t]*(?:private|protected|public)?[ \t]*native[ \t]+[\w\[\]]+[ \t]+(\w+)[ \t]*\(",
    re.MULTILINE,
)
PACKAGE_RE = re.compile(r"^[ \t]*package[ \t]+([\w.]+)[ \t]*;", re.MULTILINE)


def mangle(name: str) -> str:
    """JNI name mangling for a fully qualified class or method name."""
    return name.replace("_", "_1").replace(".", "_").replace("/", "_")


def declared_symbols(java_source: str, file_name: str) -> set:
    package_match = PACKAGE_RE.search(java_source)
    package = package_match.group(1) if package_match else ""
    class_name = file_name[:-len(".java")] if file_name.endswith(".java") else file_name
    qualified = f"{package}.{class_name}" if package else class_name
    methods = NATIVE_RE.findall(java_source)
    return {f"Java_{mangle(qualified)}_{mangle(method)}" for method in methods}


def exported_symbols(library: str) -> set:
    output = subprocess.run(
        ["nm", "-D", "--defined-only", library],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    return {symbol for symbol in re.findall(r"\b(?:Java|web2md)_\w+\b", output)}


def main() -> int:
    java_path, library_path = sys.argv[1], sys.argv[2]
    with open(java_path, encoding="utf-8") as handle:
        declared = declared_symbols(handle.read(), java_path.split("/")[-1])
    exported = {s for s in exported_symbols(library_path) if s.startswith("Java_")}

    missing = sorted(declared - exported)
    extra = sorted(exported - declared)

    if missing:
        print("JNI symbols declared in Java but missing from the library:", file=sys.stderr)
        for symbol in missing:
            print(f"  {symbol}", file=sys.stderr)
    if extra:
        print("JNI symbols exported but not declared in the Java mirror:", file=sys.stderr)
        for symbol in extra:
            print(f"  {symbol}", file=sys.stderr)

    if missing or extra:
        return 1

    print(f"{len(declared)} JNI symbols match between Java and {library_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
