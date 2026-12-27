//! Integration tests for the feature-independent parts of the public API.
//!
//! These tests run in every feature configuration: the default build, a build
//! with only `js`, and a minimal `--no-default-features` build.

use std::time::Duration;

use web2md::{html_to_markdown, resolve_user_agent, ConvertConfig};

#[test]
fn test_html_to_markdown_without_js() {
    let markdown = html_to_markdown(
        "<html><body><h1>Title</h1><p>Some <b>bold</b> text</p><script>var x = 1;</script></body></html>",
        false,
    );
    assert!(markdown.contains("Title"));
    assert!(markdown.contains("bold"));
    assert!(!markdown.contains("var x = 1;"));
}

#[test]
fn test_convert_config_builder() {
    let config = ConvertConfig::new()
        .without_js()
        .with_images(true)
        .render_timeout(Duration::from_secs(7))
        .quiet_period(Duration::from_millis(50))
        .fetch_external_scripts(false)
        .inject_code("var a = 1;")
        .user_agent("TestBot/1.0");

    assert!(!config.enable_js);
    assert!(config.with_images);
    assert_eq!(config.render_timeout, Duration::from_secs(7));
    assert_eq!(config.quiet_period, Duration::from_millis(50));
    assert!(!config.fetch_external_scripts);
    assert_eq!(config.inject_codes, vec!["var a = 1;".to_string()]);
    assert_eq!(config.user_agent.as_deref(), Some("TestBot/1.0"));
}

#[test]
fn test_default_config_respects_js_feature() {
    // JavaScript is enabled by default only when the engine is compiled in.
    assert_eq!(ConvertConfig::new().enable_js, cfg!(feature = "js"));
    assert!(!ConvertConfig::new().without_js().enable_js);
    assert!(ConvertConfig::new().enable_js(true).enable_js);
}

#[tokio::test]
async fn test_convert_html_without_js() {
    let config = ConvertConfig::new().without_js();
    let markdown = web2md::convert_html(
        "<html><body><h2>Heading</h2><p>Body text</p></body></html>",
        "http://example.com",
        &config,
    )
    .await
    .unwrap();

    assert!(markdown.contains("Heading"));
    assert!(markdown.contains("Body text"));
}

#[cfg(not(feature = "js"))]
#[tokio::test]
async fn test_convert_html_without_js_feature_reports_unsupported() {
    // Asking for JavaScript in a build without the `js` feature is an error,
    // not a silent fallback.
    let config = ConvertConfig::new().enable_js(true);
    let err = web2md::convert_html(
        "<html><body><p>Hi</p></body></html>",
        "http://example.com",
        &config,
    )
    .await
    .unwrap_err();

    assert!(matches!(err, web2md::ConvertError::Unsupported("js")));
    assert!(err.to_string().contains("`js`"));
}

#[test]
fn test_html_to_markdown_collapses_table_padding() {
    // Regression test for cosmetic table padding: without tidying, html2md
    // pads every cell to the widest cell and repeats the padding per row.
    let wide = "x".repeat(3000);
    let html = format!(
        "<html><body><table><tr><td>{}</td><td>a</td></tr><tr><td>b</td><td>c</td></tr></table></body></html>",
        wide
    );
    let md = html_to_markdown(&html, false);
    assert!(
        md.len() < 4000,
        "expected compact output, got {} bytes",
        md.len()
    );
}

#[test]
fn test_html_to_markdown_strips_citations_and_attributes() {
    let html = r##"<html><body><p class="lead" data-x="1">Rust is a language<sup class="reference" id="cite_ref-1"><a href="#cite_note-1">[1]</a></sup> with cargo.</p><!-- a comment --></body></html>"##;
    let md = html_to_markdown(html, false);
    assert!(md.contains("Rust is a language"), "got: {}", md);
    assert!(
        !md.contains("cite_ref"),
        "citation marker should be gone: {}",
        md
    );
    assert!(!md.contains("data-x"), "got: {}", md);
    assert!(!md.contains("class="), "got: {}", md);
    assert!(!md.contains("a comment"), "got: {}", md);
}

#[test]
fn test_html_to_markdown_dedupes_adjacent_lines() {
    let html =
        "<html><body><div>Main menu</div><div>Main menu</div><div>Content</div></body></html>";
    let md = html_to_markdown(html, false);
    assert_eq!(md.matches("Main menu").count(), 1, "got: {}", md);
}

#[test]
fn test_html_to_markdown_preserves_in_page_anchors() {
    let html = r##"<html><body><a name="top"></a><h2 id="sec">Section</h2><p><a href="#sec">jump</a> <a href="#top">top</a></p></body></html>"##;
    let md = html_to_markdown(html, false);
    assert!(md.contains("[jump](#sec)"), "got: {}", md);
    assert!(
        md.contains("<a name=\"sec\"></a>"),
        "anchor missing: {}",
        md
    );
    assert!(
        md.contains("<a name=\"top\"></a>"),
        "anchor missing: {}",
        md
    );
}

#[test]
fn test_crate_root_reexports() {
    // The crate-root re-exports are part of the public API surface.
    assert!(resolve_user_agent("chrome").contains("Chrome"));
    let _ = web2md::user_agent_presets();
    let _ = web2md::UA_PRESETS;
    let _: fn(&str, bool) -> String = html_to_markdown;
}
