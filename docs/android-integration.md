# Integrating web2md into a Kotlin / Android app

This document describes how the Rust engine is exposed to Kotlin and how to
build and ship it in an Android app. The short version is in
[`android/README.md`](../android/README.md); this page goes into the details of
the ABI, the build and the trade-offs.

## Architecture

```
┌──────────────────────────┐
│ Kotlin app               │  com.web2md.Web2Md / Config / Page
│ (android/web2md/)        │
└────────────┬─────────────┘
             │ System.loadLibrary("web2md")
             │ JNI: Java_com_web2md_Web2Md_*
┌────────────▼─────────────┐
│ src/jni.rs               │  string marshalling, exceptions
└────────────┬─────────────┘
             │ web2md_* (extern "C")
┌────────────▼─────────────┐
│ src/ffi.rs + include/web2md.h
│ handles, owned strings, │
│ thread-local errors     │
└────────────┬─────────────┘
             │ crate::convert / crate::page
┌────────────▼─────────────┐
│ web2md core              │  fetch → render (Boa) → Markdown
└──────────────────────────┘
```

Three layers exist on purpose:

1. **`src/ffi.rs` — the C ABI.** Opaque handles, owned strings, thread-local
   error messages. It is a stable, language-neutral ABI documented in
   [`include/web2md.h`](../include/web2md.h) and testable from plain C
   (`tests/c/run.sh`).
2. **`src/jni.rs` — the JNI bindings.** A thin shim over the C ABI that
   converts JNI strings (including *modified UTF-8*) and turns failures into
   `Web2MdException`.
3. **The Kotlin wrapper.** `Web2Md`, `Config` and `Page` own native handles and
   close them deterministically.

Only one implementation of the conversion pipeline exists (`src/convert.rs`,
`src/page.rs`, `src/html.rs`); the CLI, the C ABI and the JNI bindings all call
it.

## Building for Android

```sh
scripts/build-android.sh /path/to/android-ndk
```

The script:

1. installs the Rust Android targets,
2. runs `cargo ndk … build --lib --profile mobile-release
   --no-default-features --features jni`,
3. writes each library to `android/web2md/src/main/jniLibs/<abi>/libweb2md.so`.

Notes on the build:

* `--no-default-features` drops the `daemon` feature (actix-web) from the
  Android binary. The `jni` feature implies `ffi` and `js`, so the JavaScript
  engine and the C ABI are always included.
* The `mobile-release` profile (`Cargo.toml`) uses LTO, `opt-level = "s"` and one
  codegen unit. The CLI keeps its normal `release` profile.
* The script builds all four ABIs: `arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`.
  Android 12+ requires a 64-bit ABI for new apps, so `arm64-v8a` must be there.
* The built libraries are git-ignored; regenerate them with the script.

## ABI and naming

| Name | Meaning |
| --- | --- |
| `libweb2md.so` | `System.loadLibrary("web2md")` |
| `Java_com_web2md_Web2Md_<method>` | JNI entry point for `com.web2md.Web2Md.<method>` |
| `web2md_*` | C ABI, declared in [`include/web2md.h`](../include/web2md.h) |
| `Web2MdConfig` / `Web2MdPage` | opaque handles |

The JNI names are derived from the Kotlin class, so the wrapper must stay in the
`com.web2md` package. If you move it, regenerate the bindings
(`javac -h` on the Kotlin class, or rename the exports in `src/jni.rs`).

`tests/jvm/check_symbols.py` compares the native methods declared in the Java
mirror of the wrapper with the symbols the library actually exports, which
catches a renamed method or a missing export.

## Memory and error contract

* Every `char *` returned by the C ABI is owned by the caller and released with
  `web2md_string_free`. `web2md_version` and `web2md_last_error` return borrowed
  pointers that must not be freed.
* A failed call returns `NULL` (pointers) or `-1` (ints) and records a message in
  a thread-local slot; read it with `web2md_last_error` and clear it with
  `web2md_clear_error`.
* Handles must be released with the matching `*_free` function and must not be
  used afterwards. The Kotlin wrapper enforces this with `close()`.
* Calls are blocking. The async core is driven by a shared tokio runtime; never
  call the bindings from the main thread.
* A panic inside the Rust code cannot unwind across the `extern "C"` boundary —
  Rust aborts the process instead. (The `mobile-release` profile therefore does
  not set `panic = "abort"`, because the precompiled Android standard library
  does not ship a `panic_abort` runtime.)

## Testing without a device

| Command | What it proves |
| --- | --- |
| `cargo test --features jni` | Rust unit tests, including the modified UTF-8 decoder |
| `cargo test --features ffi,js --test ffi_api` | the C ABI from Rust |
| `tests/c/run.sh` | the C ABI from plain C, against `include/web2md.h` |
| `tests/jvm/run.sh` | JNI exports + a Java mirror of the wrapper, in a real JVM |
| `tests/kotlin/run.sh` | the real Kotlin wrapper, compiled with `kotlinc`, in a JVM |

The JVM tests load the host build of `libweb2md.so` with `System.loadLibrary`,
which is exactly the loading path Android uses — the JNI symbols, string
marshalling and exception propagation are all exercised for real.

## Trade-offs

* **Blocking calls.** The Rust core is async; the JNI boundary is synchronous.
  Run conversions on `Dispatchers.IO` or a worker thread.
* **No click/fill simulation yet.** `Page::simulate_click` and
  `Page::simulate_fill` are stubs in the core library, so they are not exposed
  through the bindings either. The daemon's REST API has the same limitation.
* **JavaScript engine size.** Boa makes `libweb2md.so` large (~12–18 MB per ABI
  in `mobile-release`). If you only need static HTML → Markdown, build with
  `--no-default-features --features ffi` and drop the JNI layer; the Kotlin
  wrapper's one-shot calls would then have to avoid JavaScript.
* **LGPL-2.1.** Linking the library from a proprietary app is allowed, but the
  LGPL requires that users can relink a modified copy of the library. Ship the
  `.so` separately (or as a replaceable library) rather than baking it into a
  fat binary, and keep [`LICENSE`](../LICENSE) with the distribution.
