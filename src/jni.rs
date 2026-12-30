//! JNI bindings for Kotlin / Android.
//!
//! Every function in this module is a thin wrapper around the C ABI in
//! [`crate::ffi`]: it converts JNI strings and handles, calls the matching
//! `web2md_*` function, and turns failures into Java exceptions.
//!
//! # Loading the library
//!
//! The native library is named `libweb2md.so` (built with
//! `--no-default-features --features jni`, see `scripts/build-android.sh`).
//! Load it once, before any call:
//!
//! ```kotlin
//! object Web2Md {
//!     init { System.loadLibrary("web2md") }
//! }
//! ```
//!
//! The shipped Kotlin wrapper in `android/web2md` does this for you.
//!
//! # Naming
//!
//! The exported symbols follow the JNI naming convention for the Kotlin class
//! `com.web2md.Web2Md`:
//!
//! ```text
//! Java_com_web2md_Web2Md_<methodName>
//! ```
//!
//! All native methods are instance methods of the `Web2Md` singleton, so the
//! class name never changes as long as the wrapper stays in the
//! `com.web2md` package. If you move the wrapper to another package, regenerate
//! the bindings with `javac -h` (see `docs/android-integration.md`).
//!
//! # Errors
//!
//! A failed call throws `com.web2md.Web2MdException` (a `RuntimeException`
//! subclass shipped with the Kotlin wrapper). If that class is not on the
//! classpath — for example when only the native library is distributed — the
//! binding falls back to `java.lang.RuntimeException`.
//!
//! # Strings
//!
//! JNI hands strings over in *modified UTF-8*, which differs from standard
//! UTF-8 for NUL characters and for supplementary code points (they are sent as
//! UTF-16 surrogate pairs). [`decode_modified_utf8`] converts them back to a
//! proper Rust `String`, so non-ASCII page content survives the round trip.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::ptr;

use jni::objects::{JObject, JString};
use jni::sys::{jboolean, jint, jlong, jstring};
use jni::JNIEnv;

use crate::ffi;

// ============================================================
// Error and string helpers
// ============================================================

/// Throw a Java exception with `message`.
fn throw_error(env: &mut JNIEnv, message: &str) {
    // Prefer the exception type shipped with the Kotlin wrapper; fall back to
    // `RuntimeException` when that class is not on the classpath.
    if env
        .throw_new("com/web2md/Web2MdException", message)
        .is_err()
    {
        let _ = env.exception_clear();
        let _ = env.throw_new("java/lang/RuntimeException", message);
    }
}

/// Read and clear the error message the C ABI recorded on this thread.
fn take_last_error() -> String {
    let raw = ffi::web2md_last_error();
    if raw.is_null() {
        return "web2md failed without an error message".to_string();
    }
    let message = unsafe { CStr::from_ptr(raw) }
        .to_string_lossy()
        .into_owned();
    ffi::web2md_clear_error();
    message
}

/// Convert a raw C string returned by the C ABI into a Java `String`.
///
/// The C string is always freed, whichever branch is taken.
fn finish_string(env: &mut JNIEnv, raw: *mut c_char) -> jstring {
    if raw.is_null() {
        throw_error(env, &take_last_error());
        return ptr::null_mut();
    }
    let owned = unsafe { CString::from_raw(raw) };
    let value = owned.to_string_lossy().into_owned();
    match env.new_string(value) {
        Ok(string) => string.into_raw(),
        Err(error) => {
            throw_error(env, &format!("could not create a Java string: {}", error));
            ptr::null_mut()
        }
    }
}

/// Convert a configuration handle returned by the C ABI into a `jlong`.
fn finish_config(env: &mut JNIEnv, raw: *mut ffi::Web2MdConfig) -> jlong {
    if raw.is_null() {
        throw_error(env, &take_last_error());
        0
    } else {
        raw as jlong
    }
}

/// Convert a page handle returned by the C ABI into a `jlong`.
fn finish_page(env: &mut JNIEnv, raw: *mut ffi::Web2MdPage) -> jlong {
    if raw.is_null() {
        throw_error(env, &take_last_error());
        0
    } else {
        raw as jlong
    }
}

/// Convert a `0` / `-1` status code returned by the C ABI into a `jint`.
fn finish_int(env: &mut JNIEnv, code: c_int) -> jint {
    if code == 0 {
        0
    } else {
        throw_error(env, &take_last_error());
        -1
    }
}

/// Convert a Java `String` into an owned, NUL-free C string.
fn read_string(env: &mut JNIEnv, value: &JString) -> Result<CString, String> {
    let java_string = env
        .get_string(value)
        .map_err(|error| format!("could not read a Java string: {}", error))?;
    let raw = java_string.get_raw();
    if raw.is_null() {
        return Err("received a null Java string".to_string());
    }
    let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes();
    let decoded = decode_modified_utf8(bytes);
    CString::new(decoded.replace('\0', " ")).map_err(|error| error.to_string())
}

/// Decode JNI *modified UTF-8* into a standard Rust `String`.
///
/// Modified UTF-8 differs from UTF-8 in two ways that matter here:
///
/// * U+0000 is encoded as the two bytes `0xC0 0x80` instead of `0x00`.
/// * Code points above U+FFFF are encoded as a UTF-16 surrogate pair, i.e. two
///   three-byte sequences, instead of a single four-byte sequence.
///
/// Both are handled by decoding every sequence to a UTF-16 code unit and then
/// letting [`String::from_utf16_lossy`] combine surrogate pairs.
fn decode_modified_utf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first & 0x80 == 0 {
            // One-byte sequence (0x01..=0x7F).
            units.push(first as u16);
            index += 1;
        } else if first & 0xE0 == 0xC0 {
            // Two-byte sequence.
            if index + 1 >= bytes.len() {
                // Truncated sequence: emit a replacement character.
                units.push(0xFFFD);
                break;
            }
            let second = bytes[index + 1];
            units.push((((first & 0x1F) as u16) << 6) | ((second & 0x3F) as u16));
            index += 2;
        } else if first & 0xF0 == 0xE0 {
            // Three-byte sequence (one UTF-16 code unit).
            if index + 2 >= bytes.len() {
                // Truncated sequence: emit a replacement character.
                units.push(0xFFFD);
                break;
            }
            let second = bytes[index + 1];
            let third = bytes[index + 2];
            units.push(
                (((first & 0x0F) as u16) << 12)
                    | (((second & 0x3F) as u16) << 6)
                    | ((third & 0x3F) as u16),
            );
            index += 3;
        } else {
            // Four-byte sequences are never produced by modified UTF-8; skip
            // the lead byte rather than aborting the whole conversion.
            index += 1;
        }
    }
    String::from_utf16_lossy(&units)
}

// ============================================================
// Host-name resolution
// ============================================================

/// `Web2Md.useAndroidDnsNative()` — resolve host names through Android's
/// `java.net.InetAddress` implementation.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_useAndroidDnsNative(
    mut env: JNIEnv,
    _this: JObject,
) {
    if let Err(error) = crate::android_dns::install(&mut env) {
        let _ = env.exception_clear();
        throw_error(&mut env, &error);
    }
}

/// `Web2Md.useDefaultDnsNative()` — restore the HTTP clients' system resolver.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_useDefaultDnsNative(
    _env: JNIEnv,
    _this: JObject,
) {
    crate::dns::clear_host_resolver();
}

// ============================================================
// One-shot conversion
// ============================================================

/// `Web2Md.versionNative()` — the `web2md` crate version.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_versionNative(
    mut env: JNIEnv,
    _this: JObject,
) -> jstring {
    // `web2md_version` points at a static string, so it must be copied rather
    // than freed.
    let raw = ffi::web2md_version();
    if raw.is_null() {
        throw_error(&mut env, "web2md version is unavailable");
        return ptr::null_mut();
    }
    let value = unsafe { CStr::from_ptr(raw) }
        .to_string_lossy()
        .into_owned();
    match env.new_string(value) {
        Ok(string) => string.into_raw(),
        Err(error) => {
            throw_error(
                &mut env,
                &format!("could not create a Java string: {}", error),
            );
            ptr::null_mut()
        }
    }
}

/// `Web2Md.htmlToMarkdownNative(html, withImages)` — convert HTML in memory.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_htmlToMarkdownNative(
    mut env: JNIEnv,
    _this: JObject,
    html: JString,
    with_images: jboolean,
) -> jstring {
    let html = match read_string(&mut env, &html) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return ptr::null_mut();
        }
    };
    let raw = unsafe { ffi::web2md_html_to_markdown(html.as_ptr(), with_images as c_int) };
    finish_string(&mut env, raw)
}

/// `Web2Md.convertUrlNative(url, config)` — fetch a URL and convert it.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_convertUrlNative(
    mut env: JNIEnv,
    _this: JObject,
    url: JString,
    config: jlong,
) -> jstring {
    let url = match read_string(&mut env, &url) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return ptr::null_mut();
        }
    };
    let raw = unsafe { ffi::web2md_convert_url(url.as_ptr(), config as *mut ffi::Web2MdConfig) };
    finish_string(&mut env, raw)
}

/// `Web2Md.convertHtmlNative(html, url, config)` — convert HTML that is in memory.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_convertHtmlNative(
    mut env: JNIEnv,
    _this: JObject,
    html: JString,
    url: JString,
    config: jlong,
) -> jstring {
    let html = match read_string(&mut env, &html) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return ptr::null_mut();
        }
    };
    let url = match read_string(&mut env, &url) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return ptr::null_mut();
        }
    };
    let raw = unsafe {
        ffi::web2md_convert_html(
            html.as_ptr(),
            url.as_ptr(),
            config as *mut ffi::Web2MdConfig,
        )
    };
    finish_string(&mut env, raw)
}

/// `Web2Md.fetchHtmlNative(url, config)` — download a page without converting it.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_fetchHtmlNative(
    mut env: JNIEnv,
    _this: JObject,
    url: JString,
    config: jlong,
) -> jstring {
    let url = match read_string(&mut env, &url) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return ptr::null_mut();
        }
    };
    let raw = unsafe { ffi::web2md_fetch_html(url.as_ptr(), config as *mut ffi::Web2MdConfig) };
    finish_string(&mut env, raw)
}

// ============================================================
// Configuration
// ============================================================

/// `Web2Md.configCreateNative()` — create a configuration handle.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configCreateNative(
    mut env: JNIEnv,
    _this: JObject,
) -> jlong {
    let raw = ffi::web2md_config_new();
    finish_config(&mut env, raw)
}

/// `Web2Md.configDestroyNative(handle)` — release a configuration handle.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configDestroyNative(
    _env: JNIEnv,
    _this: JObject,
    handle: jlong,
) {
    if handle != 0 {
        unsafe { ffi::web2md_config_free(handle as *mut ffi::Web2MdConfig) };
    }
}

/// `Web2Md.configSetEnableJsNative(handle, enabled)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetEnableJsNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    enabled: jboolean,
) {
    let code = unsafe {
        ffi::web2md_config_set_enable_js(handle as *mut ffi::Web2MdConfig, enabled as c_int)
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configSetWithImagesNative(handle, enabled)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetWithImagesNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    enabled: jboolean,
) {
    let code = unsafe {
        ffi::web2md_config_set_with_images(handle as *mut ffi::Web2MdConfig, enabled as c_int)
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configSetRenderNowNative(handle, enabled)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetRenderNowNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    enabled: jboolean,
) {
    let code = unsafe {
        ffi::web2md_config_set_render_now(handle as *mut ffi::Web2MdConfig, enabled as c_int)
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configSetFetchExternalScriptsNative(handle, enabled)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetFetchExternalScriptsNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    enabled: jboolean,
) {
    let code = unsafe {
        ffi::web2md_config_set_fetch_external_scripts(
            handle as *mut ffi::Web2MdConfig,
            enabled as c_int,
        )
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configSetRenderTimeoutSecNative(handle, seconds)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetRenderTimeoutSecNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    seconds: jlong,
) {
    let code = unsafe {
        ffi::web2md_config_set_render_timeout_secs(handle as *mut ffi::Web2MdConfig, seconds as u64)
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configSetQuietPeriodMsNative(handle, millis)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetQuietPeriodMsNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    millis: jlong,
) {
    let code = unsafe {
        ffi::web2md_config_set_quiet_period_ms(handle as *mut ffi::Web2MdConfig, millis as u64)
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configSetUserAgentNative(handle, userAgent)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configSetUserAgentNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    user_agent: JString,
) {
    let user_agent = match read_string(&mut env, &user_agent) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return;
        }
    };
    let code = unsafe {
        ffi::web2md_config_set_user_agent(handle as *mut ffi::Web2MdConfig, user_agent.as_ptr())
    };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configClearUserAgentNative(handle)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configClearUserAgentNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) {
    let code = unsafe { ffi::web2md_config_clear_user_agent(handle as *mut ffi::Web2MdConfig) };
    let _ = finish_int(&mut env, code);
}

/// `Web2Md.configAddInjectCodeNative(handle, code)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configAddInjectCodeNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    code: JString,
) {
    let code_string = match read_string(&mut env, &code) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return;
        }
    };
    let status = unsafe {
        ffi::web2md_config_add_inject_code(handle as *mut ffi::Web2MdConfig, code_string.as_ptr())
    };
    let _ = finish_int(&mut env, status);
}

/// `Web2Md.configAddInjectScriptNative(handle, path)`
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_configAddInjectScriptNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    path: JString,
) {
    let path = match read_string(&mut env, &path) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return;
        }
    };
    let code = unsafe {
        ffi::web2md_config_add_inject_script(handle as *mut ffi::Web2MdConfig, path.as_ptr())
    };
    let _ = finish_int(&mut env, code);
}

// ============================================================
// Pages
// ============================================================

/// `Web2Md.pageOpenNative(url, config)` — open a page, fetching it from `url`.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageOpenNative(
    mut env: JNIEnv,
    _this: JObject,
    url: JString,
    config: jlong,
) -> jlong {
    let url = match read_string(&mut env, &url) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return 0;
        }
    };
    let raw = unsafe {
        ffi::web2md_page_open(url.as_ptr(), ptr::null(), config as *mut ffi::Web2MdConfig)
    };
    finish_page(&mut env, raw)
}

/// `Web2Md.pageOpenFromHtmlNative(url, html, config)` — open a page from HTML.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageOpenFromHtmlNative(
    mut env: JNIEnv,
    _this: JObject,
    url: JString,
    html: JString,
    config: jlong,
) -> jlong {
    let url = match read_string(&mut env, &url) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return 0;
        }
    };
    let html = match read_string(&mut env, &html) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return 0;
        }
    };
    let raw = unsafe {
        ffi::web2md_page_open_from_html(
            url.as_ptr(),
            html.as_ptr(),
            config as *mut ffi::Web2MdConfig,
        )
    };
    finish_page(&mut env, raw)
}

/// `Web2Md.pageFreeNative(handle)` — release a page handle.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageFreeNative(
    _env: JNIEnv,
    _this: JObject,
    handle: jlong,
) {
    if handle != 0 {
        unsafe { ffi::web2md_page_free(handle as *mut ffi::Web2MdPage) };
    }
}

/// `Web2Md.pageRenderNative(handle)` — run the render lifecycle.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageRenderNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jint {
    let code = unsafe { ffi::web2md_page_render(handle as *mut ffi::Web2MdPage) };
    finish_int(&mut env, code)
}

/// `Web2Md.pageRenderNowNative(handle)` — capture the DOM immediately.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageRenderNowNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jstring {
    let raw = unsafe { ffi::web2md_page_render_now(handle as *mut ffi::Web2MdPage) };
    finish_string(&mut env, raw)
}

/// `Web2Md.pageMarkdownNative(handle)` — the page as Markdown.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageMarkdownNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jstring {
    let raw = unsafe { ffi::web2md_page_markdown(handle as *mut ffi::Web2MdPage) };
    finish_string(&mut env, raw)
}

/// `Web2Md.pageHtmlNative(handle)` — the current page HTML.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageHtmlNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jstring {
    let raw = unsafe { ffi::web2md_page_html(handle as *mut ffi::Web2MdPage) };
    finish_string(&mut env, raw)
}

/// `Web2Md.pageEvalNative(handle, script)` — evaluate a JavaScript expression.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageEvalNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    script: JString,
) -> jstring {
    let script = match read_string(&mut env, &script) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return ptr::null_mut();
        }
    };
    let raw = unsafe { ffi::web2md_page_eval(handle as *mut ffi::Web2MdPage, script.as_ptr()) };
    finish_string(&mut env, raw)
}

/// `Web2Md.pageExecuteNative(handle, script)` — execute a JavaScript statement.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageExecuteNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    script: JString,
) -> jint {
    let script = match read_string(&mut env, &script) {
        Ok(value) => value,
        Err(error) => {
            throw_error(&mut env, &error);
            return -1;
        }
    };
    let code = unsafe { ffi::web2md_page_execute(handle as *mut ffi::Web2MdPage, script.as_ptr()) };
    finish_int(&mut env, code)
}

/// `Web2Md.pageIdNative(handle)` — the page identifier.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageIdNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jstring {
    let raw = unsafe { ffi::web2md_page_id(handle as *mut ffi::Web2MdPage) };
    finish_string(&mut env, raw)
}

/// `Web2Md.pageUrlNative(handle)` — the page URL.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageUrlNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jstring {
    let raw = unsafe { ffi::web2md_page_url(handle as *mut ffi::Web2MdPage) };
    finish_string(&mut env, raw)
}

/// `Web2Md.pageStateNative(handle)` — the page lifecycle state.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageStateNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jint {
    let code = unsafe { ffi::web2md_page_state(handle as *mut ffi::Web2MdPage) };
    // A negative code means the call failed; the state is never negative.
    if code < 0 {
        throw_error(&mut env, &take_last_error());
        return -1;
    }
    code as jint
}

/// `Web2Md.pageErrorsNative(handle)` — errors collected while rendering.
#[no_mangle]
pub extern "system" fn Java_com_web2md_Web2Md_pageErrorsNative(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
) -> jstring {
    let raw = unsafe { ffi::web2md_page_errors(handle as *mut ffi::Web2MdPage) };
    finish_string(&mut env, raw)
}

// ============================================================
// Tests
// ============================================================

#[cfg(test)]
mod tests {
    use super::decode_modified_utf8;

    #[test]
    fn ascii_is_unchanged() {
        assert_eq!(decode_modified_utf8(b"hello world"), "hello world");
    }

    #[test]
    fn nul_is_encoded_as_c0_80() {
        assert_eq!(decode_modified_utf8(&[b'a', 0xC0, 0x80, b'b']), "a\0b");
    }

    #[test]
    fn accented_characters_decode() {
        // "café" in modified UTF-8.
        assert_eq!(
            decode_modified_utf8(&[b'c', b'a', b'f', 0xC3, 0xA9]),
            "café"
        );
    }

    #[test]
    fn supplementary_characters_use_surrogate_pairs() {
        // U+1F600 (😀) is U+D83D U+DE00 in UTF-16, which modified UTF-8
        // encodes as two three-byte sequences.
        let bytes = [0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80];
        assert_eq!(decode_modified_utf8(&bytes), "😀");
    }

    #[test]
    fn cjk_text_decodes() {
        // "日本語" = U+65E5 U+672C U+8A9E.
        let bytes = [
            0xE6, 0x97, 0xA5, // 日
            0xE6, 0x9C, 0xAC, // 本
            0xE8, 0xAA, 0x9E, // 語
        ];
        assert_eq!(decode_modified_utf8(&bytes), "日本語");
    }

    #[test]
    fn truncated_input_does_not_panic() {
        assert_eq!(decode_modified_utf8(&[0xE6, 0x97]), "\u{FFFD}");
        assert_eq!(decode_modified_utf8(&[0xC3]), "\u{FFFD}");
        assert_eq!(decode_modified_utf8(&[]), "");
    }
}
