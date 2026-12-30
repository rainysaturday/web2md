# Requirement 007: Kotlin / Android Integration

**Status:** Implemented  
**Priority:** Medium  
**Depends on:** Requirement 006 (library integration mode)

---

## Description

`web2md` is a Rust crate. A Kotlin Android app cannot link an `rlib`, so the
conversion pipeline must be exposed through a native shared library. This
requirement adds the bindings and the build plumbing that make the library usable
from an Android app with a small amount of setup.

The integration has four layers:

1. **C ABI** (`ffi` cargo feature, `src/ffi.rs`) — opaque handles, owned strings
   and thread-local error messages behind `extern "C"` functions. It is the
   language-neutral contract; the public header lives in `include/web2md.h`.
2. **JNI bindings** (`jni` cargo feature, `src/jni.rs`) — 30 exported
   `Java_com_web2md_Web2Md_*` symbols that convert JNI strings (including modified
   UTF-8) and turn failures into `Web2MdException`.
3. **Kotlin wrapper** (`android/web2md`) — `Web2Md`, `Config` and `Page` own the
   native handles and close them deterministically.
4. **Build script** (`scripts/build-android.sh`) — builds `libweb2md.so` for
   `arm64-v8a`, `armeabi-v7a`, `x86_64` and `x86` with `cargo ndk` and writes the
   libraries to `android/web2md/src/main/jniLibs/<abi>/`.

The library target is now built as both `rlib` (CLI, Rust consumers) and
`cdylib` (`libweb2md.so`), so a single `cargo build` produces everything.

---

## Acceptance Criteria

### AC-007-1: Shared library target
- `[lib] crate-type = ["rlib", "cdylib"]`.
- `cargo build --features jni` produces `target/debug/libweb2md.so`.

### AC-007-2: C ABI
- `src/ffi.rs` exposes `web2md_config_*`, `web2md_convert_*`,
  `web2md_html_to_markdown`, `web2md_fetch_html`, `web2md_page_*` (with `js`),
  `web2md_last_error`, `web2md_clear_error`, `web2md_string_free`,
  `web2md_version` and `web2md_abi_version`.
- Strings returned to the caller are owned and freed with `web2md_string_free`;
  failures return `NULL` / `-1` and record a message in a thread-local slot.
- `include/web2md.h` declares the complete ABI and is compiled with
  `-Wall -Wextra -Werror` by `tests/c/run.sh`.

### AC-007-3: JNI bindings
- `src/jni.rs` exports `Java_com_web2md_Web2Md_*` for every method of the Kotlin
  wrapper, and falls back to `java.lang.RuntimeException` when
  `com.web2md.Web2MdException` is not on the classpath.
- JNI modified UTF-8 is decoded correctly (NUL, BMP and surrogate pairs) — see
  the unit tests in `src/jni.rs`.

### AC-007-4: Kotlin wrapper
- `android/web2md/src/main/java/com/web2md/` contains `Web2Md.kt`, `Config.kt`,
  `Page.kt` and `Web2MdException.kt`.
- The wrapper compiles with `kotlinc` (no Android SDK required) and runs on a
  plain JVM against the host build of `libweb2md.so` (`tests/kotlin/run.sh`).

### AC-007-5: Android build script
- `scripts/build-android.sh` builds all four ABIs with `cargo ndk` and the
  `mobile-release` profile and writes them to `android/web2md/src/main/jniLibs/`.
- The script was executed with NDK r26d and produced valid ELF files for
  AArch64, ARM, x86-64 and i386.

### AC-007-6: Documentation
- `README.md` documents the Kotlin / Android usage, the new cargo features and
  the project layout.
- `android/README.md` is the step-by-step integration guide.
- `docs/android-integration.md` describes the ABI contract, the build and the
  trade-offs.

### AC-007-7: Tests
- `tests/ffi_api.rs` exercises the C ABI from Rust.
- `tests/c/run.sh` compiles and runs a C program against `include/web2md.h`.
- `tests/jvm/run.sh` checks that the exported JNI symbols match the Java mirror
  of the wrapper and runs a smoke test in a JVM.
- `tests/kotlin/run.sh` compiles the real Kotlin wrapper and runs it in a JVM.
- All of them pass, as does `cargo test` for every feature combination
  (`default`, `--no-default-features`, `js`, `daemon`, `ffi`, `ffi,js`, `jni`).

### AC-007-8: Crash resistance
- Every exported C ABI function runs its body through `guard`
  (`std::panic::catch_unwind`), so a panic in the library is reported through
  `web2md_last_error` instead of unwinding across the `extern "C"` boundary,
  which would abort the process.
- A page handle is bound to the thread that created it: the native engine keeps
  a `!Send` JavaScript context (`boa_engine::Context` uses `Rc`), so moving a
  page between threads is undefined behaviour. Cross-thread calls are rejected
  with an error (see `page_handles_are_bound_to_the_creating_thread`).
- The Kotlin wrapper routes every native call through a single worker thread
  with a 16 MB stack (`NativeExecutor.kt`), which avoids the small default
  Java-thread stack on Android and keeps page handles on one thread.
- Global mutexes in `js_engine` no longer use `lock().unwrap()`; a poisoned lock
  is recovered instead of panicking.

### AC-007-9: Backward compatibility
- The CLI and the Rust library API are unchanged.
- The default feature set (`daemon`, `js`) behaves as before; `ffi` and `jni`
  are opt-in and add no dependencies to a default build.
- The pre-existing daemon tests that did not compile (`#[test]` shadowed by the
  `actix_web::test` import, `TestRequest::header`) were fixed so that
  `cargo test` passes with the `daemon` feature.

---

## Out of Scope / Follow-ups

- Click / fill simulation: `Page::simulate_click` and `Page::simulate_fill` are
  still stubs in the core library, so they are not exposed through the bindings.
- Running the daemon on Android (actix-web is intentionally left out of the
  mobile build).
- `uniffi` bindings as an alternative to the hand-written JNI layer.
- Dynamic JNI registration (`RegisterNatives`) to decouple the exports from the
  `com.web2md` package name.
