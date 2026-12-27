//! Integration tests for the JavaScript-enabled parts of the public API.
//!
//! Requires the `js` cargo feature (enabled by default); the whole test crate
//! is compiled out otherwise. See `tests/conversion_api.rs` for the tests that
//! run in every feature configuration.

#![cfg(feature = "js")]

use std::time::Duration;

use web2md::dom_bridge::DomBridge;
use web2md::js_engine::JsEngine;
use web2md::{ConvertConfig, Page, PageState, RenderConfig};

fn render_config(enable_js: bool) -> RenderConfig {
    RenderConfig {
        enable_js,
        render_timeout: Duration::from_secs(5),
        quiet_period: Duration::from_millis(10),
        fetch_external_scripts: false,
        with_images: false,
        inject_scripts: Vec::new(),
        inject_codes: Vec::new(),
        ..Default::default()
    }
}

// --- JavaScript engine -----------------------------------------------------

#[test]
fn test_js_engine_create() {
    let engine = JsEngine::new(Duration::from_secs(10));
    assert_eq!(engine.pending_timer_count(), 0);
}

#[test]
fn test_js_engine_execute() {
    let mut engine = JsEngine::new(Duration::from_secs(10));
    let result = engine.execute("var x = 42;", "test");
    assert!(result.is_ok());
}

#[test]
fn test_js_engine_eval() {
    let mut engine = JsEngine::new(Duration::from_secs(10));
    let result = engine.eval_expression("1 + 2");
    assert!(result.is_ok());
    assert_eq!(result.unwrap(), "3");
}

// --- DOM bridge ------------------------------------------------------------

#[test]
fn test_dom_bridge_create() {
    let bridge = DomBridge::new("<html><body><p>Test</p></body></html>".to_string());
    assert!(!bridge.html().is_empty());
    assert_eq!(bridge.pending_count(), 0);
}

#[test]
fn test_page_lifecycle_states() {
    let page = Page::new(
        "https://example.com".to_string(),
        "<html><body><p>Hello</p></body></html>".to_string(),
        render_config(false),
    );
    assert_eq!(page.state(), PageState::Fetching);
    assert!(!page.id().is_empty());
    assert_eq!(page.url(), "https://example.com");
}

#[tokio::test]
async fn test_page_no_js() {
    let mut page = Page::new(
        "https://example.com".to_string(),
        "<html><body><p>Hello</p></body></html>".to_string(),
        render_config(false),
    );
    let result = page.process().await;
    assert!(result.is_ok());
    assert_eq!(page.state(), PageState::Stable);
}

#[test]
fn test_convert_config_to_render_config() {
    let config = ConvertConfig::new()
        .with_images(true)
        .render_timeout(Duration::from_secs(7))
        .inject_code("var a = 1;")
        .user_agent("TestBot/1.0");
    let render_config = config.to_render_config();

    assert!(render_config.enable_js);
    assert!(render_config.with_images);
    assert_eq!(render_config.render_timeout, Duration::from_secs(7));
    assert_eq!(render_config.inject_codes, vec!["var a = 1;".to_string()]);
    assert_eq!(render_config.user_agent.as_deref(), Some("TestBot/1.0"));
}

// --- Page + DOM bridge interaction ----------------------------------------

#[test]
fn test_dom_bridge_js_changes_reflected_in_html() {
    let html =
        String::from(r#"<html><head></head><body><div id="content">Original</div></body></html>"#);
    let mut page = Page::new(
        String::from("http://example.com"),
        html,
        render_config(true),
    );

    let js_code = String::from(
        r#"
            var div = document.getElementById('content');
            if (div) {
                div.textContent = 'Modified by JS';
                div.setAttribute('data-modified', 'true');
            }
            var newEl = document.createElement('p');
            newEl.textContent = 'New paragraph';
            document.body.appendChild(newEl);
        "#,
    );

    let result = page.execute_js(&js_code, "test_modify");
    assert!(result.is_ok(), "JS execution failed: {:?}", result);

    let rendered_html = page.render_now();

    assert!(
        rendered_html.contains("Modified by JS"),
        "Expected rendered HTML to contain 'Modified by JS', got: {}",
        rendered_html
    );
    assert!(
        rendered_html.contains("New paragraph"),
        "Expected rendered HTML to contain 'New paragraph', got: {}",
        rendered_html
    );
    // Verify no <#text> tags leak into output
    assert!(
        !rendered_html.contains("<#text>"),
        "HTML should not contain <#text> tags, got: {}",
        rendered_html
    );
}

#[test]
fn test_dom_bridge_create_element() {
    let html = String::from(r#"<html><head></head><body></body></html>"#);
    let mut page = Page::new(
        String::from("http://example.com"),
        html,
        render_config(true),
    );

    let js_code = String::from(
        r#"
            var div = document.createElement('div');
            div.textContent = 'Hello World';
            div.setAttribute('class', 'greeting');
            document.body.appendChild(div);
        "#,
    );

    let result = page.execute_js(&js_code, "test_create");
    assert!(result.is_ok(), "JS execution failed: {:?}", result);

    let rendered_html = page.render_now();

    assert!(
        rendered_html.contains("Hello World"),
        "Expected 'Hello World' in rendered HTML, got: {}",
        rendered_html
    );
    assert!(
        rendered_html.contains("greeting"),
        "Expected 'greeting' in rendered HTML, got: {}",
        rendered_html
    );
    assert!(
        !rendered_html.contains("<#text>"),
        "HTML should not contain <#text> tags, got: {}",
        rendered_html
    );
}

#[test]
fn test_serialize_dom_full() {
    let html =
        String::from(r#"<html><head></head><body><h1>Title</h1><p>Content</p></body></html>"#);
    let mut page = Page::new(
        String::from("http://example.com"),
        html,
        render_config(true),
    );

    let rendered_html = page.render_now();

    assert!(
        rendered_html.contains("Title"),
        "Expected 'Title' in rendered HTML"
    );
    assert!(
        rendered_html.contains("Content"),
        "Expected 'Content' in rendered HTML"
    );
    assert!(
        !rendered_html.contains("<#text>"),
        "HTML should not contain <#text> tags"
    );
}

#[tokio::test]
async fn test_js_inline_scripts_executed_during_process() {
    let html = String::from(
        r#"<html><body><div id="content">Original</div><script>document.getElementById('content').textContent = 'Modified by JS process';</script></body></html>"#,
    );
    let mut page = Page::new(
        String::from("http://example.com"),
        html,
        render_config(true),
    );

    let _ = page.process().await;
    let rendered_html = page.render_now();

    assert!(
        rendered_html.contains("Modified by JS process"),
        "Expected 'Modified by JS process' in rendered HTML, got: {}",
        rendered_html
    );
}

// --- High-level conversion API with JavaScript -----------------------------

#[tokio::test]
async fn test_convert_html_with_js() {
    let config = ConvertConfig::new()
        .fetch_external_scripts(false)
        .render_timeout(Duration::from_secs(2))
        .quiet_period(Duration::from_millis(10));

    let markdown = web2md::convert_html(
        "<html><body><div id=\"content\">Original</div><script>document.getElementById('content').textContent = 'Changed by JS';</script></body></html>",
        "http://example.com",
        &config,
    )
    .await
    .unwrap();

    assert!(
        markdown.contains("Changed by JS"),
        "Expected JS-modified content in Markdown, got: {}",
        markdown
    );
}
