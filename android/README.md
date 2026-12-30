# web2md for Kotlin / Android

This folder contains everything needed to call the `web2md` engine from a Kotlin
Android app:

```
android/
├── web2md/                     ← Android library module (AAR) — the wrapper
│   ├── src/main/java/com/web2md/
│   │   ├── Web2Md.kt           ← entry point, loads libweb2md.so
│   │   ├── Config.kt           ← conversion options (builder)
│   │   ├── Page.kt             ← stateful page (JS context + DOM)
│   │   └── Web2MdException.kt  ← exception thrown on failure
│   └── src/main/jniLibs/       ← filled in by scripts/build-android.sh
├── app/                        ← tiny sample app using the module
└── README.md                   ← this file
```

The wrapper talks to the Rust engine through JNI, which talks to the C ABI in
`src/ffi.rs`, which in turn calls the normal `web2md` library API:

```
Kotlin app  →  Web2Md / Config / Page  →  JNI  →  C ABI (src/ffi.rs)  →  web2md core
```

## Prerequisites

* **Android SDK** (API 24+, the sample uses 34) — open `android/` in Android Studio.
* **Rust** with the Android targets:

  ```sh
  rustup target add aarch64-linux-android armv7-linux-androideabi \
      i686-linux-android x86_64-linux-android
  ```

* **cargo-ndk** and an **Android NDK**:

  ```sh
  cargo install cargo-ndk
  export ANDROID_NDK_HOME=/path/to/android-ndk   # or pass it to the script
  ```

## 1. Build the native libraries

```sh
scripts/build-android.sh            # or: scripts/build-android.sh /path/to/ndk
```

This builds `libweb2md.so` for `arm64-v8a`, `armeabi-v7a`, `x86_64` and `x86`
(with the optimised `mobile-release` profile: LTO, `opt-level = "s"`, no daemon)
and copies each one to
`android/web2md/src/main/jniLibs/<abi>/libweb2md.so`.

Then build the app:

```sh
cd android && ./gradlew :app:assembleDebug
```

## 2. Use it in an existing app

Copy the `android/web2md` module into your project (or publish it as an AAR) and
add it to your `settings.gradle.kts`:

```kotlin
include(":web2md")
```

and to your app's `build.gradle.kts`:

```kotlin
dependencies {
    implementation(project(":web2md"))
}
```

Your app needs the internet permission:

```xml
<uses-permission android:name="android.permission.INTERNET" />
```

and the sample app shows the required ProGuard rule (already shipped through
`consumer-rules.pro`, so it is usually not needed):

```proguard
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
```

## 3. API

### One-shot conversion

```kotlin
Config().use { config ->
    config.enableJs(false)              // default: on
    config.withImages(false)
    config.renderTimeoutSeconds(30)
    config.quietPeriodMillis(100)
    config.userAgent("chrome")          // presets: firefox, chrome, safari, edge, curl

    val markdown = Web2Md.convertUrl("https://example.com", config)
    println(markdown)
}
```

HTML that is already in memory (for example from a `WebView`):

```kotlin
val markdown = Web2Md.convertHtml(html, "https://example.com", config)

// No network and no JavaScript at all:
val text = Web2Md.htmlToMarkdown("<html><body><h1>Hi</h1></body></html>")
```

### Stateful pages

A `Page` keeps its JavaScript context and DOM alive, so it can be re-rendered,
scripted and inspected without downloading the document again:

```kotlin
Page.fromHtml("https://example.com", html, Config()).use { page ->
    page.render()                       // run scripts, wait for the DOM to settle
    println(page.markdown)
    println(page.eval("document.body.children.length"))
    page.execute("var x = 1;")
    println(page.state)                 // Page.State.STABLE
}
```

`Page.open(url, config)` fetches the document instead of taking HTML.

### Android host-name resolution

By default, web2md uses the HTTP clients' system DNS resolver. If Android's
resolver is needed (for example because of the app's network configuration),
enable it once during startup:

```kotlin
Web2Md.useAndroidDns()
```

This is **process-wide** and applies to subsequent page downloads, external
scripts, and JavaScript `fetch` requests. The JNI adapter calls
`java.net.InetAddress.getAllByName` and attaches Rust blocking threads to the
JVM when necessary. Restore the normal system resolver with:

```kotlin
Web2Md.useDefaultDns()
```

Call `useAndroidDns` before starting conversions. Existing `reqwest` clients
keep the resolver they were created with; new conversions use the current
setting. The Android sample enables it in `MainActivity`.

### Errors

Every failing call throws `Web2MdException` (a `RuntimeException` subclass) with
the message produced by the Rust engine:

```kotlin
try {
    Web2Md.convertUrl("https://example.com", config)
} catch (error: Web2MdException) {
    // error.message == "HTTP request failed: ..."
}
```

## Threading

Every native call is routed through a single dedicated worker thread with a
16 MB stack (`NativeExecutor.kt`). Two things depend on that:

* **Stack size.** Android gives Java threads a small stack (around 1 MB), which
  is not enough for the JavaScript engine and the HTML parser. A stack overflow
  there is a native crash.
* **Thread affinity.** A `Page` handle is bound to the thread that created it,
  because the native engine keeps a `!Send` JavaScript context inside it. The
  worker thread guarantees this; calling a page from a different thread throws
  instead of corrupting memory.

Calls are also **blocking** and serialised. You can call the API from any
thread, including the main thread, but the call itself will block until the
conversion finishes — use a background thread (`Dispatchers.IO`, a `Thread`, …)
for anything that might take noticeable time.

## How the bindings are wired

| Layer | Where | Notes |
| --- | --- | --- |
| Kotlin wrapper | `android/web2md/src/main/java/com/web2md/` | `Web2Md`, `Config`, `Page` |
| JNI exports | `src/jni.rs`, `src/android_dns.rs` | `Java_com_web2md_Web2Md_*` symbols and Android DNS setup |
| Resolver core | `src/dns.rs` | process-wide resolver registry and reqwest/ureq adapters |
| C ABI | `src/ffi.rs`, `include/web2md.h` | also usable from C / C++ / other languages |
| Core | `src/convert.rs`, `src/page.rs`, … | unchanged Rust library API |

The JNI symbols are derived from the Kotlin class name, so the wrapper must stay
in the `com.web2md` package (or the bindings must be regenerated for the new
package name).

## Testing without a device

The bindings are tested on the host — the JNI entry points are loaded by a plain
JVM exactly the way Android loads them:

```sh
tests/kotlin/run.sh   # compiles the real Kotlin wrapper and runs it (needs kotlinc)
tests/jvm/run.sh      # Java mirror of the wrapper + exported-symbol check
tests/c/run.sh        # compiles the C smoke test against include/web2md.h
cargo test --features jni   # Rust unit tests, incl. the modified UTF-8 decoder
```

See `docs/android-integration.md` for more detail and `README.md` for the rest of
the project.

## Troubleshooting

* **`UnsatisfiedLinkError: ... Web2Md.versionNative()`** — the `.so` is missing
  or was built without the `jni` feature. Re-run `scripts/build-android.sh` and
  check `android/web2md/src/main/jniLibs/<abi>/libweb2md.so` exists.
* **`libweb2md.so` not found for this ABI** — the APK only ships the ABIs that
  were built. Set `abiFilters` in `defaultConfig` or build all four ABIs.
* **Slow first conversion** — the first call initialises the JavaScript engine
  and the async runtime; measure after a warm-up.
* **64-bit only** — since Android 12 new apps must ship a 64-bit ABI
  (`arm64-v8a`), which the script builds by default.
