//! C ABI for `web2md`.
//!
//! This module exposes the whole conversion pipeline through a plain
//! `extern "C"` API, so that the library can be called from languages that
//! cannot link a Rust `rlib` directly. The Kotlin / Android bindings in
//! [`crate::jni`] are a thin JNI wrapper over exactly these functions.
//!
//! # Building
//!
//! ```sh
//! cargo build --no-default-features --features ffi,js   # libweb2md.so
//! ```
//!
//! # Design
//!
//! * **Handles instead of structs.** Configuration and pages are opaque
//!   pointers (`Web2MdConfig`, `Web2MdPage`). The caller owns a handle and must
//!   release it with the matching `*_free` function.
//! * **Owned strings.** Every `*mut c_char` returned by this module is heap
//!   allocated by Rust and must be released with [`web2md_string_free`].
//! * **Errors through a thread-local slot.** Functions that can fail return
//!   `NULL` (or `-1`) and record a message; read it with
//!   [`web2md_last_error`] and clear it with [`web2md_clear_error`]. The message
//!   stays valid until the next call on the same thread.
//! * **Blocking.** The Rust core is async; this module drives it with a shared
//!   tokio runtime, so every call blocks the calling thread until it finishes.
//!   This is deliberate: FFI callers (JNI threads, C threads) have no async
//!   runtime of their own.
//! * **Panics become errors.** Every exported function runs its body through
//!   [`guard`], so a panic in the library is reported through
//!   [`web2md_last_error`] instead of unwinding across the `extern "C"`
//!   boundary, which would abort the process.
//!
//! # Safety
//!
//! All functions taking pointers require that those pointers are either `NULL`
//! or valid for the duration of the call, and handles must not be used after
//! their `*_free` function.
//!
//! **Page handles are bound to the thread that created them.** The JavaScript
//! engine inside a page contains a `boa_engine::Context`, which uses `Rc`
//! pointers and is therefore `!Send`. Using a page from another thread is
//! undefined behaviour, so the C ABI rejects such calls with an error instead
//! of moving the page. The Kotlin wrapper routes every call through a single
//! worker thread to guarantee this.

#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::convert::{ConvertConfig, ConvertError};
use crate::user_agent;

/// Version of this C ABI. Bump it whenever the ABI changes.
pub const WEB2MD_ABI_VERSION: c_int = 1;

// ============================================================
// Error reporting
// ============================================================

thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

fn set_last_error(message: impl Into<String>) {
    // A C string cannot contain interior NUL bytes; replace them so the
    // message never gets silently truncated.
    let message = message.into().replace('\0', " ");
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = CString::new(message).ok();
    });
}

fn clear_last_error() {
    LAST_ERROR.with(|slot| *slot.borrow_mut() = None);
}

/// Return the error message recorded by the last failed call on this thread.
///
/// The returned pointer is owned by the library and stays valid until the next
/// call that records an error on the same thread (or [`web2md_clear_error`]).
/// Returns `NULL` when there is no error.
#[no_mangle]
pub extern "C" fn web2md_last_error() -> *const c_char {
    match guard(|| web2md_last_error_impl()) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
fn web2md_last_error_impl() -> *const c_char {
    LAST_ERROR.with(|slot| match slot.borrow().as_ref() {
        Some(message) => message.as_ptr(),
        None => std::ptr::null(),
    })
}

/// Clear the error message recorded on this thread.
#[no_mangle]
pub extern "C" fn web2md_clear_error() {
    match guard(|| web2md_clear_error_impl()) {
        Ok(value) => value,
        Err(message) => {
            set_last_error(message);
        }
    }
}
fn web2md_clear_error_impl() {
    clear_last_error();
}

/// Return the version of this C ABI (currently [`WEB2MD_ABI_VERSION`]).
#[no_mangle]
pub extern "C" fn web2md_abi_version() -> c_int {
    match guard(|| web2md_abi_version_impl()) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
fn web2md_abi_version_impl() -> c_int {
    WEB2MD_ABI_VERSION
}

/// Return the `web2md` crate version as a static string.
///
/// The returned pointer must **not** be freed.
#[no_mangle]
pub extern "C" fn web2md_version() -> *const c_char {
    match guard(|| web2md_version_impl()) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
fn web2md_version_impl() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char
}

// ============================================================
// String and error helpers
// ============================================================

/// Take ownership of a Rust `String` and hand it to the caller as a C string.
fn into_raw_string(value: String) -> *mut c_char {
    let value = value.replace('\0', " ");
    match CString::new(value) {
        Ok(c) => c.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Free a string previously returned by one of the `web2md_*` functions.
///
/// Passing `NULL` is a no-op. Passing a pointer that was not returned by this
/// module, or freeing it twice, is a bug.
#[no_mangle]
pub unsafe extern "C" fn web2md_string_free(ptr: *mut c_char) {
    match guard(|| unsafe { web2md_string_free_impl(ptr) }) {
        Ok(value) => value,
        Err(message) => {
            set_last_error(message);
        }
    }
}
unsafe fn web2md_string_free_impl(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

/// Read a UTF-8 C string into an owned Rust `String`.
unsafe fn read_c_string(ptr: *const c_char) -> Result<String, String> {
    if ptr.is_null() {
        return Err("received a null string".to_string());
    }
    match CStr::from_ptr(ptr).to_str() {
        Ok(value) => Ok(value.to_string()),
        Err(error) => Err(format!("string is not valid UTF-8: {}", error)),
    }
}

fn fail<T>(message: impl Into<String>) -> *mut T {
    set_last_error(message);
    std::ptr::null_mut()
}

fn fail_int(message: impl Into<String>) -> c_int {
    set_last_error(message);
    -1
}

/// Extracts a human-readable message from a panic payload.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Runs `f`, converting a panic into an error instead of letting it unwind
/// across the `extern "C"` boundary, which would abort the process.
fn guard<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(panic_message)
}

/// Format a [`ConvertError`] for the caller.
fn error_message(error: ConvertError) -> String {
    error.to_string()
}

// ============================================================
// Async runtime
// ============================================================

/// Shared tokio runtime used to drive the async core from blocking FFI calls.
///
/// A multi-threaded runtime is used so that several FFI threads can call into
/// the library at the same time.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("web2md-ffi")
            .enable_all()
            .build()
            .expect("web2md: failed to create the async runtime")
    })
}

// ============================================================
// Configuration handles
// ============================================================

/// Opaque handle to a [`ConvertConfig`].
///
/// Create with [`web2md_config_new`], release with [`web2md_config_free`].
pub struct Web2MdConfig {
    config: Mutex<ConvertConfig>,
}

/// Create a configuration handle with the default options.
///
/// The returned handle must be released with [`web2md_config_free`].
#[no_mangle]
pub extern "C" fn web2md_config_new() -> *mut Web2MdConfig {
    match guard(|| web2md_config_new_impl()) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
fn web2md_config_new_impl() -> *mut Web2MdConfig {
    Box::into_raw(Box::new(Web2MdConfig {
        config: Mutex::new(ConvertConfig::new()),
    }))
}

/// Release a configuration handle.
///
/// Passing `NULL` is a no-op.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_free(config: *mut Web2MdConfig) {
    match guard(|| unsafe { web2md_config_free_impl(config) }) {
        Ok(value) => value,
        Err(message) => {
            set_last_error(message);
        }
    }
}
unsafe fn web2md_config_free_impl(config: *mut Web2MdConfig) {
    if !config.is_null() {
        drop(Box::from_raw(config));
    }
}

/// Lock the configuration handle and apply `update` to it.
unsafe fn update_config(
    handle: *mut Web2MdConfig,
    update: impl FnOnce(&mut ConvertConfig),
) -> c_int {
    let handle = match handle.as_mut() {
        Some(handle) => handle,
        None => return fail_int("null configuration handle"),
    };
    let mut config = match handle.config.lock() {
        Ok(config) => config,
        Err(_) => return fail_int("configuration lock is poisoned"),
    };
    update(&mut config);
    0
}

/// Copy the configuration out of a handle.
unsafe fn clone_config(handle: *mut Web2MdConfig) -> Result<ConvertConfig, String> {
    let handle = handle
        .as_ref()
        .ok_or_else(|| "null configuration handle".to_string())?;
    let config = handle
        .config
        .lock()
        .map_err(|_| "configuration lock is poisoned".to_string())?;
    Ok(config.clone())
}

/// Enable or disable JavaScript execution (default: enabled).
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_enable_js(
    config: *mut Web2MdConfig,
    enabled: c_int,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_enable_js_impl(config, enabled) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_enable_js_impl(config: *mut Web2MdConfig, enabled: c_int) -> c_int {
    update_config(config, |c| c.enable_js = enabled != 0)
}

/// Keep `<img>` tags in the Markdown output (default: removed).
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_with_images(
    config: *mut Web2MdConfig,
    enabled: c_int,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_with_images_impl(config, enabled) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_with_images_impl(config: *mut Web2MdConfig, enabled: c_int) -> c_int {
    update_config(config, |c| c.with_images = enabled != 0)
}

/// Capture the DOM immediately instead of waiting for it to stabilise.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_render_now(
    config: *mut Web2MdConfig,
    enabled: c_int,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_render_now_impl(config, enabled) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_render_now_impl(config: *mut Web2MdConfig, enabled: c_int) -> c_int {
    update_config(config, |c| c.render_now = enabled != 0)
}

/// Enable or disable fetching external `<script src="...">` references.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_fetch_external_scripts(
    config: *mut Web2MdConfig,
    enabled: c_int,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_fetch_external_scripts_impl(config, enabled) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_fetch_external_scripts_impl(
    config: *mut Web2MdConfig,
    enabled: c_int,
) -> c_int {
    update_config(config, |c| c.fetch_external_scripts = enabled != 0)
}

/// Set the maximum time (in seconds) to wait for the page to stabilise.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_render_timeout_secs(
    config: *mut Web2MdConfig,
    seconds: u64,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_render_timeout_secs_impl(config, seconds) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_render_timeout_secs_impl(
    config: *mut Web2MdConfig,
    seconds: u64,
) -> c_int {
    update_config(config, |c| c.render_timeout = Duration::from_secs(seconds))
}

/// Set the stability quiet period (in milliseconds).
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_quiet_period_ms(
    config: *mut Web2MdConfig,
    millis: u64,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_quiet_period_ms_impl(config, millis) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_quiet_period_ms_impl(config: *mut Web2MdConfig, millis: u64) -> c_int {
    update_config(config, |c| c.quiet_period = Duration::from_millis(millis))
}

/// Set the user-agent string used for HTTP requests.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_set_user_agent(
    config: *mut Web2MdConfig,
    user_agent: *const c_char,
) -> c_int {
    match guard(|| unsafe { web2md_config_set_user_agent_impl(config, user_agent) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_set_user_agent_impl(
    config: *mut Web2MdConfig,
    user_agent: *const c_char,
) -> c_int {
    let user_agent = match read_c_string(user_agent) {
        Ok(value) => value,
        Err(error) => return fail_int(error),
    };
    update_config(config, |c| c.user_agent = Some(user_agent))
}

/// Clear the user-agent string so requests use the HTTP client's default.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_clear_user_agent(config: *mut Web2MdConfig) -> c_int {
    match guard(|| unsafe { web2md_config_clear_user_agent_impl(config) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_clear_user_agent_impl(config: *mut Web2MdConfig) -> c_int {
    update_config(config, |c| c.user_agent = None)
}

/// Inject an inline JavaScript snippet before page execution (repeatable).
#[no_mangle]
pub unsafe extern "C" fn web2md_config_add_inject_code(
    config: *mut Web2MdConfig,
    code: *const c_char,
) -> c_int {
    match guard(|| unsafe { web2md_config_add_inject_code_impl(config, code) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_add_inject_code_impl(
    config: *mut Web2MdConfig,
    code: *const c_char,
) -> c_int {
    let code = match read_c_string(code) {
        Ok(value) => value,
        Err(error) => return fail_int(error),
    };
    update_config(config, |c| c.inject_codes.push(code))
}

/// Inject a JavaScript file before page execution (repeatable).
///
/// The path is read by the library when the page is rendered, so it must exist
/// on the device at that time.
#[no_mangle]
pub unsafe extern "C" fn web2md_config_add_inject_script(
    config: *mut Web2MdConfig,
    path: *const c_char,
) -> c_int {
    match guard(|| unsafe { web2md_config_add_inject_script_impl(config, path) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
unsafe fn web2md_config_add_inject_script_impl(
    config: *mut Web2MdConfig,
    path: *const c_char,
) -> c_int {
    let path = match read_c_string(path) {
        Ok(value) => value,
        Err(error) => return fail_int(error),
    };
    update_config(config, |c| c.inject_scripts.push(path))
}

// ============================================================
// User-agent helpers
// ============================================================

/// Resolve a user-agent specifier to a full user-agent string.
///
/// Recognises the presets `firefox`, `chrome`, `safari`, `edge` and `curl`
/// (case-insensitive); any other value is returned unchanged.
///
/// The returned string is owned by the caller and must be released with
/// [`web2md_string_free`].
#[no_mangle]
pub unsafe extern "C" fn web2md_resolve_user_agent(spec: *const c_char) -> *mut c_char {
    match guard(|| unsafe { web2md_resolve_user_agent_impl(spec) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
unsafe fn web2md_resolve_user_agent_impl(spec: *const c_char) -> *mut c_char {
    let spec = match read_c_string(spec) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    into_raw_string(user_agent::resolve_user_agent(&spec))
}

/// List the built-in user-agent presets.
///
/// The result is a single string with one `name<TAB>user-agent` pair per line.
/// The returned string is owned by the caller and must be released with
/// [`web2md_string_free`].
#[no_mangle]
pub extern "C" fn web2md_user_agent_presets() -> *mut c_char {
    match guard(|| web2md_user_agent_presets_impl()) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
fn web2md_user_agent_presets_impl() -> *mut c_char {
    let mut output = String::new();
    for (name, agent) in user_agent::UA_PRESETS {
        output.push_str(name);
        output.push('\t');
        output.push_str(agent);
        output.push('\n');
    }
    into_raw_string(output)
}

// ============================================================
// One-shot conversion
// ============================================================

/// Convert HTML that is already in memory to Markdown.
///
/// No network access and no JavaScript execution; this is the synchronous,
/// side-effect free counterpart of [`web2md_convert_html`].
///
/// The returned string is owned by the caller and must be released with
/// [`web2md_string_free`].
#[no_mangle]
pub unsafe extern "C" fn web2md_html_to_markdown(
    html: *const c_char,
    with_images: c_int,
) -> *mut c_char {
    match guard(|| unsafe { web2md_html_to_markdown_impl(html, with_images) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
unsafe fn web2md_html_to_markdown_impl(html: *const c_char, with_images: c_int) -> *mut c_char {
    let html = match read_c_string(html) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    into_raw_string(crate::convert::html_to_markdown(&html, with_images != 0))
}

/// Fetch a URL and convert the page to Markdown.
///
/// The returned string is owned by the caller and must be released with
/// [`web2md_string_free`]. On failure returns `NULL` and records an error.
#[no_mangle]
pub unsafe extern "C" fn web2md_convert_url(
    url: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut c_char {
    match guard(|| unsafe { web2md_convert_url_impl(url, config) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
unsafe fn web2md_convert_url_impl(url: *const c_char, config: *mut Web2MdConfig) -> *mut c_char {
    let url = match read_c_string(url) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let config = match clone_config(config) {
        Ok(config) => config,
        Err(error) => return fail(error),
    };
    match runtime().block_on(crate::convert::convert_url(&url, &config)) {
        Ok(markdown) => into_raw_string(markdown),
        Err(error) => fail(error_message(error)),
    }
}

/// Convert HTML that the caller already has to Markdown.
///
/// `url` is used to resolve relative `<script src>` references and as the page
/// identifier. When the configuration enables JavaScript the page is rendered
/// first (inline scripts, timers, external scripts, stabilisation).
///
/// The returned string is owned by the caller and must be released with
/// [`web2md_string_free`]. On failure returns `NULL` and records an error.
#[no_mangle]
pub unsafe extern "C" fn web2md_convert_html(
    html: *const c_char,
    url: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut c_char {
    match guard(|| unsafe { web2md_convert_html_impl(html, url, config) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
unsafe fn web2md_convert_html_impl(
    html: *const c_char,
    url: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut c_char {
    let html = match read_c_string(html) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let url = match read_c_string(url) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let config = match clone_config(config) {
        Ok(config) => config,
        Err(error) => return fail(error),
    };
    match runtime().block_on(crate::convert::convert_html(&html, &url, &config)) {
        Ok(markdown) => into_raw_string(markdown),
        Err(error) => fail(error_message(error)),
    }
}

/// Fetch a URL and return the raw HTML body.
///
/// The returned string is owned by the caller and must be released with
/// [`web2md_string_free`]. On failure returns `NULL` and records an error.
#[no_mangle]
pub unsafe extern "C" fn web2md_fetch_html(
    url: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut c_char {
    match guard(|| unsafe { web2md_fetch_html_impl(url, config) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
unsafe fn web2md_fetch_html_impl(url: *const c_char, config: *mut Web2MdConfig) -> *mut c_char {
    let url = match read_c_string(url) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let config = match clone_config(config) {
        Ok(config) => config,
        Err(error) => return fail(error),
    };
    let user_agent = config.user_agent.clone();
    match runtime().block_on(crate::convert::fetch_html(&url, user_agent.as_deref())) {
        Ok(html) => into_raw_string(html),
        Err(error) => fail(error_message(error)),
    }
}

// ============================================================
// Stateful pages (require the `js` cargo feature)
// ============================================================

/// Opaque handle to a [`crate::page::Page`].
///
/// Create with [`web2md_page_open`] or [`web2md_page_open_from_html`], release
/// with [`web2md_page_free`].
///
/// A page is single-use at a time: while one thread is rendering it, other
/// calls get an "already in use" error instead of blocking.
///
/// The handle is also bound to the thread that created it (see the module
/// documentation for why).
#[cfg(feature = "js")]
pub struct Web2MdPage {
    slot: Mutex<Option<crate::page::Page>>,
    /// Thread that created the page.
    ///
    /// `boa_engine::Context` contains `Rc` pointers and is therefore `!Send`.
    /// A page may only ever be touched from the thread that created it; the
    /// mutex only serialises access, it does not make moving a page between
    /// threads sound.
    owner: std::thread::ThreadId,
}

#[cfg(feature = "js")]
unsafe fn take_page(handle: *mut Web2MdPage) -> Result<crate::page::Page, String> {
    let handle = unsafe { handle.as_ref() }.ok_or_else(|| "null page handle".to_string())?;
    if std::thread::current().id() != handle.owner {
        return Err(
            "page handle was created on a different thread; use the same thread".to_string(),
        );
    }
    let mut slot = handle
        .slot
        .lock()
        .map_err(|_| "page lock is poisoned".to_string())?;
    slot.take()
        .ok_or_else(|| "page is already in use by another call".to_string())
}

#[cfg(feature = "js")]
unsafe fn put_page(handle: *mut Web2MdPage, page: crate::page::Page) {
    if let Some(handle) = unsafe { handle.as_ref() } {
        if let Ok(mut slot) = handle.slot.lock() {
            *slot = Some(page);
        }
    }
}

#[cfg(feature = "js")]
unsafe fn with_page<R>(
    handle: *mut Web2MdPage,
    f: impl FnOnce(&mut crate::page::Page) -> Result<R, String>,
) -> Result<R, String> {
    let mut page = unsafe { take_page(handle) }?;
    let result = f(&mut page);
    unsafe { put_page(handle, page) };
    result
}

/// Open a page for a URL.
///
/// If `html` is `NULL` or empty, the page is fetched from `url`; otherwise the
/// supplied HTML is used as the initial document (useful when the caller already
/// downloaded the page, for example through a WebView).
///
/// The returned handle must be released with [`web2md_page_free`]. Returns
/// `NULL` and records an error on failure.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_open(
    url: *const c_char,
    html: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut Web2MdPage {
    match guard(|| unsafe { web2md_page_open_impl(url, html, config) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_open_impl(
    url: *const c_char,
    html: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut Web2MdPage {
    let url = match read_c_string(url) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let html = if html.is_null() {
        None
    } else {
        match read_c_string(html) {
            Ok(value) => Some(value),
            Err(error) => return fail(error),
        }
    };
    let config = match clone_config(config) {
        Ok(config) => config,
        Err(error) => return fail(error),
    };

    let body = match html {
        Some(body) if !body.is_empty() => body,
        _ => {
            let user_agent = config.user_agent.clone();
            match runtime().block_on(crate::convert::fetch_html(&url, user_agent.as_deref())) {
                Ok(body) => body,
                Err(error) => return fail(error_message(error)),
            }
        }
    };

    let page = crate::page::Page::new(url, body, config.to_render_config());
    Box::into_raw(Box::new(Web2MdPage {
        slot: Mutex::new(Some(page)),
        owner: std::thread::current().id(),
    }))
}

/// Open a page from HTML that is already in memory.
///
/// Equivalent to [`web2md_page_open`] with a non-empty `html` argument.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_open_from_html(
    url: *const c_char,
    html: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut Web2MdPage {
    match guard(|| unsafe { web2md_page_open_from_html_impl(url, html, config) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_open_from_html_impl(
    url: *const c_char,
    html: *const c_char,
    config: *mut Web2MdConfig,
) -> *mut Web2MdPage {
    unsafe { web2md_page_open(url, html, config) }
}

/// Release a page handle and free its JavaScript context and DOM state.
///
/// Passing `NULL` is a no-op.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_free(page: *mut Web2MdPage) {
    match guard(|| unsafe { web2md_page_free_impl(page) }) {
        Ok(value) => value,
        Err(message) => {
            set_last_error(message);
        }
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_free_impl(page: *mut Web2MdPage) {
    if page.is_null() {
        return;
    }
    if std::thread::current().id() != unsafe { (*page).owner } {
        set_last_error("page handle was created on a different thread; close it there");
        return;
    }
    drop(Box::from_raw(page));
}

/// Run the page through its render lifecycle (inline scripts, timers, external
/// scripts, wait for the DOM to stabilise).
///
/// Returns `0` on success and `-1` on failure.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_render(handle: *mut Web2MdPage) -> c_int {
    match guard(|| unsafe { web2md_page_render_impl(handle) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_render_impl(handle: *mut Web2MdPage) -> c_int {
    let mut page = match unsafe { take_page(handle) } {
        Ok(page) => page,
        Err(error) => return fail_int(error),
    };
    let result = runtime().block_on(async { page.process().await });
    unsafe { put_page(handle, page) };
    match result {
        Ok(_) => 0,
        Err(error) => fail_int(error),
    }
}

/// Capture the current DOM immediately, without waiting for stabilisation.
///
/// Returns the rendered HTML, owned by the caller.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_render_now(page: *mut Web2MdPage) -> *mut c_char {
    match guard(|| unsafe { web2md_page_render_now_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_render_now_impl(page: *mut Web2MdPage) -> *mut c_char {
    match with_page(page, |p| Ok(p.render_now())) {
        Ok(html) => into_raw_string(html),
        Err(error) => fail(error),
    }
}

/// Return the current page rendered as Markdown.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_markdown(page: *mut Web2MdPage) -> *mut c_char {
    match guard(|| unsafe { web2md_page_markdown_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_markdown_impl(page: *mut Web2MdPage) -> *mut c_char {
    match with_page(page, |p| Ok(p.to_markdown())) {
        Ok(markdown) => into_raw_string(markdown),
        Err(error) => fail(error),
    }
}

/// Return the current page HTML.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_html(page: *mut Web2MdPage) -> *mut c_char {
    match guard(|| unsafe { web2md_page_html_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_html_impl(page: *mut Web2MdPage) -> *mut c_char {
    match with_page(page, |p| Ok(p.html().to_string())) {
        Ok(html) => into_raw_string(html),
        Err(error) => fail(error),
    }
}

/// Evaluate a JavaScript expression in the page's context.
///
/// Returns the stringified result, owned by the caller.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_eval(
    page: *mut Web2MdPage,
    script: *const c_char,
) -> *mut c_char {
    match guard(|| unsafe { web2md_page_eval_impl(page, script) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_eval_impl(page: *mut Web2MdPage, script: *const c_char) -> *mut c_char {
    let script = match read_c_string(script) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    match with_page(page, |p| p.eval_js(&script)) {
        Ok(value) => into_raw_string(value),
        Err(error) => fail(error),
    }
}

/// Execute a JavaScript statement in the page's context (no return value).
///
/// Returns `0` on success and `-1` on failure.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_execute(
    page: *mut Web2MdPage,
    script: *const c_char,
) -> c_int {
    match guard(|| unsafe { web2md_page_execute_impl(page, script) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_execute_impl(page: *mut Web2MdPage, script: *const c_char) -> c_int {
    let script = match read_c_string(script) {
        Ok(value) => value,
        Err(error) => return fail_int(error),
    };
    match with_page(page, |p| p.execute_js(&script, "ffi")) {
        Ok(()) => 0,
        Err(error) => fail_int(error),
    }
}

/// Return the page identifier.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_id(page: *mut Web2MdPage) -> *mut c_char {
    match guard(|| unsafe { web2md_page_id_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_id_impl(page: *mut Web2MdPage) -> *mut c_char {
    match with_page(page, |p| Ok(p.id().to_string())) {
        Ok(value) => into_raw_string(value),
        Err(error) => fail(error),
    }
}

/// Return the page URL.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_url(page: *mut Web2MdPage) -> *mut c_char {
    match guard(|| unsafe { web2md_page_url_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_url_impl(page: *mut Web2MdPage) -> *mut c_char {
    match with_page(page, |p| Ok(p.url().to_string())) {
        Ok(value) => into_raw_string(value),
        Err(error) => fail(error),
    }
}

/// Return the page lifecycle state as an integer.
///
/// | Value | State |
/// | --- | --- |
/// | 0 | fetching |
/// | 1 | parsing |
/// | 2 | rendering |
/// | 3 | stable |
/// | 4 | error |
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_state(page: *mut Web2MdPage) -> c_int {
    match guard(|| unsafe { web2md_page_state_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail_int(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_state_impl(page: *mut Web2MdPage) -> c_int {
    match with_page(page, |p| Ok(p.state() as c_int)) {
        Ok(state) => state,
        Err(error) => fail_int(error),
    }
}

/// Return every error the page collected while rendering, one per line.
#[cfg(feature = "js")]
#[no_mangle]
pub unsafe extern "C" fn web2md_page_errors(page: *mut Web2MdPage) -> *mut c_char {
    match guard(|| unsafe { web2md_page_errors_impl(page) }) {
        Ok(value) => value,
        Err(message) => fail(message),
    }
}
#[cfg(feature = "js")]
unsafe fn web2md_page_errors_impl(page: *mut Web2MdPage) -> *mut c_char {
    match with_page(page, |p| Ok(p.errors().join("\n"))) {
        Ok(errors) => into_raw_string(errors),
        Err(error) => fail(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_passes_values_through() {
        assert_eq!(guard(|| 42), Ok(42));
        assert_eq!(guard(|| "hello"), Ok("hello"));
    }

    #[test]
    fn guard_turns_a_panic_into_an_error() {
        let result = guard(|| -> i32 { panic!("intentional test panic") });
        let message = result.expect_err("a panic must become an error");
        assert!(
            message.contains("intentional test panic"),
            "unexpected message: {message:?}"
        );
    }

    #[test]
    fn guard_handles_non_string_panics() {
        let result = guard(|| -> i32 { std::panic::panic_any(42) });
        assert!(result.is_err());
    }
}
