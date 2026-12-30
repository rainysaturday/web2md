//! Integration tests for the C ABI in `src/ffi.rs`.
//!
//! These tests call the exported `web2md_*` functions exactly the way a C or JNI
//! consumer would, which proves the ABI works without the Rust API. They also
//! cover the error-reporting contract (`NULL` / `-1` plus [`web2md_last_error`]).

#![cfg(feature = "ffi")]

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

use web2md::ffi::*;

// ============================================================
// Helpers
// ============================================================

fn cstring(value: &str) -> CString {
    CString::new(value).expect("test string contains a NUL byte")
}

/// Take ownership of a string returned by the C ABI.
unsafe fn take_string(raw: *mut c_char) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    let owned = CString::from_raw(raw);
    Some(owned.to_string_lossy().into_owned())
}

/// Read the thread-local error message and clear it.
unsafe fn take_last_error() -> String {
    let raw = web2md_last_error();
    if raw.is_null() {
        return String::new();
    }
    let message = CStr::from_ptr(raw).to_string_lossy().into_owned();
    web2md_clear_error();
    message
}

// ============================================================
// Library metadata
// ============================================================

#[test]
fn abi_and_version_are_reported() {
    assert_eq!(web2md_abi_version(), 1);

    unsafe {
        let version = web2md_version();
        assert!(!version.is_null(), "web2md_version returned NULL");
        let text = CStr::from_ptr(version).to_string_lossy().into_owned();
        assert!(!text.is_empty(), "web2md_version returned an empty string");
        // The returned pointer is static and must never be freed.
    }
}

// ============================================================
// Strings
// ============================================================

#[test]
fn string_free_accepts_null() {
    unsafe { web2md_string_free(ptr::null_mut()) };
}

#[test]
fn html_to_markdown_roundtrip() {
    unsafe {
        let html = cstring("<html><body><h1>Hello</h1><p>world</p></body></html>");
        let markdown = web2md_html_to_markdown(html.as_ptr(), 0);
        let text = take_string(markdown).expect("web2md_html_to_markdown returned NULL");
        assert!(text.contains("Hello"), "got: {text:?}");
        assert!(text.contains("world"), "got: {text:?}");
    }
}

#[test]
fn html_to_markdown_preserves_non_ascii_text() {
    unsafe {
        let html = cstring("<html><body><p>日本語 😀 café</p></body></html>");
        let markdown = web2md_html_to_markdown(html.as_ptr(), 0);
        let text = take_string(markdown).expect("web2md_html_to_markdown returned NULL");
        assert!(text.contains("日本語"), "got: {text:?}");
        assert!(text.contains("😀"), "got: {text:?}");
        assert!(text.contains("café"), "got: {text:?}");
    }
}

#[test]
fn html_to_markdown_rejects_null_input() {
    unsafe {
        let markdown = web2md_html_to_markdown(ptr::null(), 0);
        assert!(markdown.is_null(), "NULL input must return NULL");
        let message = take_last_error();
        assert!(
            message.contains("null string"),
            "unexpected error message: {message:?}"
        );
    }
}

// ============================================================
// Configuration handles
// ============================================================

#[test]
fn configuration_handles_apply_every_option() {
    unsafe {
        let config = web2md_config_new();
        assert!(!config.is_null());

        assert_eq!(web2md_config_set_enable_js(config, 0), 0);
        assert_eq!(web2md_config_set_with_images(config, 1), 0);
        assert_eq!(web2md_config_set_render_now(config, 0), 0);
        assert_eq!(web2md_config_set_fetch_external_scripts(config, 0), 0);
        assert_eq!(web2md_config_set_render_timeout_secs(config, 5), 0);
        assert_eq!(web2md_config_set_quiet_period_ms(config, 10), 0);

        let agent = cstring("curl");
        assert_eq!(web2md_config_set_user_agent(config, agent.as_ptr()), 0);
        assert_eq!(web2md_config_clear_user_agent(config), 0);

        let code = cstring("var injected = 1;");
        assert_eq!(web2md_config_add_inject_code(config, code.as_ptr()), 0);

        let path = cstring("/nonexistent/inject.js");
        assert_eq!(web2md_config_add_inject_script(config, path.as_ptr()), 0);

        web2md_config_free(config);
        web2md_config_free(ptr::null_mut());
    }
}

#[test]
fn invalid_handles_report_an_error_instead_of_crashing() {
    unsafe {
        assert_eq!(
            web2md_config_set_enable_js(ptr::null_mut(), 1),
            -1,
            "a NULL handle must return -1"
        );
        let message = take_last_error();
        assert!(
            message.contains("null configuration handle"),
            "unexpected error message: {message:?}"
        );
        assert!(
            web2md_last_error().is_null(),
            "the error slot must be empty"
        );
    }
}

// ============================================================
// One-shot conversion
// ============================================================

#[test]
fn convert_html_without_javascript() {
    unsafe {
        let config = web2md_config_new();
        assert_eq!(web2md_config_set_enable_js(config, 0), 0);

        let html = cstring("<html><body><h2>Title</h2><p>Body</p></body></html>");
        let url = cstring("https://example.com");
        let markdown = web2md_convert_html(html.as_ptr(), url.as_ptr(), config);
        let text = take_string(markdown)
            .unwrap_or_else(|| panic!("web2md_convert_html returned NULL: {}", take_last_error()));
        assert!(text.contains("Title"), "got: {text:?}");
        assert!(text.contains("Body"), "got: {text:?}");

        web2md_config_free(config);
    }
}

#[cfg(feature = "js")]
#[test]
fn convert_html_with_javascript_applies_dom_changes() {
    unsafe {
        let config = web2md_config_new();
        assert_eq!(web2md_config_set_enable_js(config, 1), 0);
        assert_eq!(web2md_config_set_render_timeout_secs(config, 5), 0);

        let html = cstring(
            "<html><body><div id=\"out\"></div><script>\n\
             var p = document.createElement('p');\n\
             p.textContent = 'Injected by JS';\n\
             document.body.appendChild(p);\n\
             </script></body></html>",
        );
        let url = cstring("https://example.com");
        let markdown = web2md_convert_html(html.as_ptr(), url.as_ptr(), config);
        let text = take_string(markdown)
            .unwrap_or_else(|| panic!("web2md_convert_html returned NULL: {}", take_last_error()));
        assert!(
            text.contains("Injected by JS"),
            "the inline script should have changed the DOM; got: {text:?}"
        );

        web2md_config_free(config);
    }
}

#[test]
fn convert_url_reports_network_errors() {
    unsafe {
        let config = web2md_config_new();
        assert_eq!(web2md_config_set_enable_js(config, 0), 0);
        assert_eq!(web2md_config_set_render_timeout_secs(config, 2), 0);

        // Port 1 on loopback refuses connections immediately and never reaches
        // the network, so this test works offline.
        let url = cstring("http://127.0.0.1:1/unreachable");
        let markdown = web2md_convert_url(url.as_ptr(), config);
        assert!(markdown.is_null(), "an unreachable URL must return NULL");

        let message = take_last_error();
        assert!(
            !message.is_empty(),
            "a failed call must record an error message"
        );

        web2md_config_free(config);
    }
}

// ============================================================
// User-agent helpers
// ============================================================

#[test]
fn user_agent_presets_resolve() {
    unsafe {
        let spec = cstring("Firefox");
        let resolved = take_string(web2md_resolve_user_agent(spec.as_ptr()))
            .expect("web2md_resolve_user_agent returned NULL");
        assert!(resolved.contains("Firefox"), "got: {resolved:?}");

        let literal = cstring("MyBot/1.0");
        let resolved = take_string(web2md_resolve_user_agent(literal.as_ptr()))
            .expect("web2md_resolve_user_agent returned NULL");
        assert_eq!(resolved, "MyBot/1.0");

        let presets = take_string(web2md_user_agent_presets())
            .expect("web2md_user_agent_presets returned NULL");
        assert!(presets.contains("firefox"), "got: {presets:?}");
        assert!(presets.contains("chrome"), "got: {presets:?}");
    }
}

// ============================================================
// Stateful pages
// ============================================================

#[cfg(feature = "js")]
#[test]
fn page_lifecycle_through_the_c_abi() {
    unsafe {
        let config = web2md_config_new();
        assert_eq!(web2md_config_set_enable_js(config, 1), 0);
        assert_eq!(web2md_config_set_render_timeout_secs(config, 5), 0);

        let url = cstring("https://example.com");
        let html =
            cstring("<html><body><h1>Page body</h1><script>var x = 1 + 1;</script></body></html>");
        let page = web2md_page_open_from_html(url.as_ptr(), html.as_ptr(), config);
        assert!(
            !page.is_null(),
            "web2md_page_open_from_html returned NULL: {}",
            take_last_error()
        );

        assert!(!take_string(web2md_page_id(page)).unwrap().is_empty());
        assert_eq!(
            take_string(web2md_page_url(page)).unwrap(),
            "https://example.com"
        );
        assert_eq!(web2md_page_state(page), 0, "a new page starts fetching");

        assert_eq!(web2md_page_render(page), 0, "{}", take_last_error());
        assert_eq!(web2md_page_state(page), 3, "a rendered page is stable");

        let markdown = take_string(web2md_page_markdown(page)).expect("page markdown");
        assert!(markdown.contains("Page body"), "got: {markdown:?}");

        assert!(!take_string(web2md_page_html(page)).unwrap().is_empty());
        assert!(!take_string(web2md_page_render_now(page))
            .unwrap()
            .is_empty());

        let script = cstring("x");
        assert_eq!(
            take_string(web2md_page_eval(page, script.as_ptr())).unwrap(),
            "2",
            "the inline script should have defined `x`"
        );

        let statement = cstring("var y = 41;");
        assert_eq!(web2md_page_execute(page, statement.as_ptr()), 0);
        let expression = cstring("y + 1");
        assert_eq!(
            take_string(web2md_page_eval(page, expression.as_ptr())).unwrap(),
            "42"
        );

        let errors = take_string(web2md_page_errors(page)).unwrap();
        assert!(errors.is_empty(), "unexpected page errors: {errors:?}");

        web2md_page_free(page);
        web2md_page_free(ptr::null_mut());
        web2md_config_free(config);
    }
}

#[cfg(feature = "js")]
#[test]
fn page_open_fetches_when_html_is_missing() {
    unsafe {
        let config = web2md_config_new();
        assert_eq!(web2md_config_set_enable_js(config, 0), 0);
        assert_eq!(web2md_config_set_render_timeout_secs(config, 2), 0);

        let url = cstring("http://127.0.0.1:1/unreachable");
        let page = web2md_page_open(url.as_ptr(), ptr::null(), config);
        assert!(page.is_null(), "fetching an unreachable URL must fail");
        assert!(!take_last_error().is_empty());

        web2md_config_free(config);
    }
}

#[cfg(feature = "js")]
#[test]
fn page_handles_validate_arguments() {
    unsafe {
        assert_eq!(web2md_page_render(ptr::null_mut()), -1);
        assert!(take_last_error().contains("null page handle"));

        assert!(web2md_page_markdown(ptr::null_mut()).is_null());
        assert!(take_last_error().contains("null page handle"));

        assert_eq!(web2md_page_state(ptr::null_mut()), -1);
        assert!(take_last_error().contains("null page handle"));

        web2md_page_free(ptr::null_mut());
    }
}

#[cfg(feature = "js")]
#[test]
fn page_handles_are_bound_to_the_creating_thread() {
    unsafe {
        let config = web2md_config_new();
        assert_eq!(web2md_config_set_enable_js(config, 0), 0);

        let url = cstring("https://example.com");
        let html = cstring("<html><body><p>hi</p></body></html>");
        let page = web2md_page_open_from_html(url.as_ptr(), html.as_ptr(), config);
        assert!(!page.is_null(), "{}", take_last_error());

        // `boa_engine::Context` is `!Send`, so using a page from another thread
        // is undefined behaviour. The C ABI must turn that into an error.
        let handle = page as usize;
        let (is_null, error) = std::thread::spawn(move || {
            let markdown = web2md_page_markdown(handle as *mut _);
            let is_null = markdown.is_null();
            if !is_null {
                web2md_string_free(markdown);
            }
            (is_null, take_last_error())
        })
        .join()
        .expect("worker thread panicked");

        assert!(is_null, "cross-thread use must fail");
        assert!(
            error.contains("different thread"),
            "unexpected error: {error:?}"
        );

        // The page is still usable on the thread that created it.
        let markdown = take_string(web2md_page_markdown(page)).expect("page markdown");
        assert!(markdown.contains("hi"), "got: {markdown:?}");

        web2md_page_free(page);
        web2md_config_free(config);
    }
}
