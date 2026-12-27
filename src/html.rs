//! HTML cleaning and Markdown conversion helpers.
//!
//! These helpers turn raw (or JS-rendered) HTML into a clean, minimal
//! representation before it is handed to `html2md`. They are public so that
//! library consumers can reuse the exact pipeline the CLI uses.

use regex::Regex;

/// Extract the inner HTML of the `<body>` element.
///
/// Falls back to the input unchanged when no `<body>` is present.
pub fn extract_body_html(html: &str) -> String {
    let document = scraper::Html::parse_document(html);
    let body_selector = scraper::Selector::parse("body").unwrap();

    if let Some(body) = document.select(&body_selector).next() {
        body.html()
    } else {
        html.to_string()
    }
}

/// Remove all `<img>` tags.
pub fn remove_images(html: &str) -> String {
    let re = Regex::new(r"<img[^>]*>").unwrap();
    re.replace_all(html, "").to_string()
}

/// Remove scripts, styles, noscript blocks and other non-content markup.
pub fn clean_html(html: &str) -> String {
    let mut cleaned = html.to_string();

    // Remove script tags and their content
    let script_re = Regex::new(r"(?s)<script[^>]*>.*?</script>").unwrap();
    cleaned = script_re.replace_all(&cleaned, "").to_string();

    // Remove style tags and their content
    let style_re = Regex::new(r"(?s)<style[^>]*>.*?</style>").unwrap();
    cleaned = style_re.replace_all(&cleaned, "").to_string();

    // Remove noscript tags and their content
    let noscript_re = Regex::new(r"(?s)<noscript[^>]*>.*?</noscript>").unwrap();
    cleaned = noscript_re.replace_all(&cleaned, "").to_string();

    // Remove inline event handlers (onclick, onload, etc.)
    let event_re = Regex::new(r#"\s+on\w+\s*=\s*["'][^"']*["']"#).unwrap();
    cleaned = event_re.replace_all(&cleaned, "").to_string();

    // Remove inline style attributes
    let style_attr_re = Regex::new(r#"\s+style\s*=\s*["'][^"']*["']"#).unwrap();
    cleaned = style_attr_re.replace_all(&cleaned, "").to_string();

    // Remove CSS class definitions that appear as text (e.g., .cls-1{fill:#fff})
    let css_def_re = Regex::new(r"\.[a-zA-Z_][a-zA-Z0-9_-]*\s*\{[^}]*\}").unwrap();
    cleaned = css_def_re.replace_all(&cleaned, "").to_string();

    // Remove window.* assignments (e.g., window.Di.bamData = {...})
    let window_re =
        Regex::new(r"window\.[a-zA-Z_][a-zA-Z0-9_]*\s*=\s*\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\};?")
            .unwrap();
    cleaned = window_re.replace_all(&cleaned, "").to_string();

    // Remove standalone CSS-like patterns (class definitions at start of text)
    let css_start_re = Regex::new(r"^\s*\.[a-zA-Z_][a-zA-Z0-9_-]*\s*\{[^}]*\}\s*").unwrap();
    cleaned = css_start_re.replace_all(&cleaned, "").to_string();

    cleaned
}

/// Remove entire HTML elements that have `aria-hidden="true"`.
pub fn remove_aria_hidden_elements(html: &str) -> String {
    let document = scraper::Html::parse_document(html);
    let selector = match scraper::Selector::parse(r#"[aria-hidden="true"]"#) {
        Ok(s) => s,
        Err(_) => return html.to_string(),
    };

    let mut matches: Vec<String> = Vec::new();
    for element in document.select(&selector) {
        matches.push(element.html());
    }

    if matches.is_empty() {
        return html.to_string();
    }

    let mut result = html.to_string();
    for outer_html in &matches {
        result = result.replacen(outer_html, "", 1);
    }

    result
}

/// Apply `aria-label` as alt text for `<img>` tags that lack an `alt` attribute.
pub fn apply_aria_labels_to_images(html: &str) -> String {
    let mut result = String::new();
    let mut pos = 0;
    let s = html;

    let img_re = Regex::new(r"<img\b[^>]*>").unwrap();
    let aria_label_re =
        Regex::new(r#"\s+aria-label\s*=\s*"([^"]*)"|aria-label\s*=\s*'([^']*)'"#).unwrap();
    let alt_check_re = Regex::new(r"\s+alt\s*=\s*").unwrap();

    while let Some(m) = img_re.find(&s[pos..]) {
        let abs_start = pos + m.start();
        let abs_end = pos + m.end();

        result.push_str(&s[pos..abs_start]);

        let img_tag = &s[abs_start..abs_end];

        let has_alt = alt_check_re.is_match(img_tag);

        if !has_alt {
            if let Some(caps) = aria_label_re.captures(img_tag) {
                let label_value = caps
                    .get(1)
                    .or_else(|| caps.get(2))
                    .map(|m| m.as_str())
                    .unwrap_or("");

                if !label_value.is_empty() {
                    let after_img = 4;
                    let modified = format!(
                        "{} alt=\"{}\"{}",
                        &img_tag[..after_img],
                        label_value.replace('"', "&quot;"),
                        &img_tag[after_img..]
                    );
                    result.push_str(&modified);
                } else {
                    result.push_str(img_tag);
                }
            } else {
                result.push_str(img_tag);
            }
        } else {
            result.push_str(img_tag);
        }

        pos = abs_end;
    }

    result.push_str(&s[pos..]);
    result
}

/// Strip all ARIA attributes (`aria-*`) from the HTML.
pub fn strip_aria_attributes(html: &str) -> String {
    let re_double =
        Regex::new(r#"\s+aria-[a-zA-Z_][a-zA-Z0-9_-]*\s*=\s*"(?:[^"\\]|\\.)*""#).unwrap();
    let re_single =
        Regex::new(r#"\s+aria-[a-zA-Z_][a-zA-Z0-9_-]*\s*=\s*'(?:[^'\\]|\\.)*'"#).unwrap();

    let mut result = re_double.replace_all(html, "").to_string();
    result = re_single.replace_all(&result, "").to_string();
    result
}

/// Run the full cleaning pipeline and convert the result to Markdown.
///
/// * `html` — the HTML to convert (raw source or JS-rendered DOM).
/// * `with_images` — keep `<img>` tags in the output.
/// * `extract_body` — reduce the document to its `<body>` contents first.
///
/// This is the single canonical cleaning pipeline; both `Page::to_markdown`
/// (requires the `js` feature) and [`crate::convert::html_to_markdown`]
/// build on it.
pub fn render_markdown(html: &str, with_images: bool, extract_body: bool) -> String {
    let mut body = if extract_body {
        extract_body_html(html)
    } else {
        html.to_string()
    };

    body = clean_html(&body);
    body = remove_aria_hidden_elements(&body);
    body = apply_aria_labels_to_images(&body);

    if !with_images {
        body = remove_images(&body);
    }

    body = strip_aria_attributes(&body);

    html2md::parse_html(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remove_aria_hidden_simple() {
        let html = r#"<div><span aria-hidden="true">hidden</span><span>visible</span></div>"#;
        let result = remove_aria_hidden_elements(html);
        assert_eq!(result, "<div><span>visible</span></div>");
    }

    #[test]
    fn test_remove_aria_hidden_nested() {
        let html =
            r#"<div aria-hidden="true"><div>nested</div><p>text</p></div><span>visible</span>"#;
        let result = remove_aria_hidden_elements(html);
        assert_eq!(result, "<span>visible</span>");
    }

    #[test]
    fn test_remove_aria_hidden_no_match() {
        let html = r#"<div><span>visible</span></div>"#;
        let result = remove_aria_hidden_elements(html);
        assert_eq!(result, html);
    }

    #[test]
    fn test_aria_label_on_img() {
        let html = r#"<img src="test.jpg" aria-label="A test image">"#;
        let result = apply_aria_labels_to_images(html);
        assert!(result.contains(r#"alt="A test image""#));
    }

    #[test]
    fn test_aria_label_not_applied_when_alt_exists() {
        let html = r#"<img src="test.jpg" alt="Existing" aria-label="Should not be used">"#;
        let result = apply_aria_labels_to_images(html);
        assert!(result.contains(r#"alt="Existing""#));
        assert!(!result.contains(r#"alt="Should not be used""#));
    }

    #[test]
    fn test_aria_label_single_quotes() {
        let html = r#"<img src='test.jpg' aria-label='A test image'>"#;
        let result = apply_aria_labels_to_images(html);
        assert!(result.contains(r#"alt="A test image""#));
    }

    #[test]
    fn test_strip_aria_attributes() {
        let html = r#"<div aria-hidden="true" aria-label="test" class="foo">content</div>"#;
        let result = strip_aria_attributes(html);
        assert!(!result.contains("aria-hidden"));
        assert!(!result.contains("aria-label"));
        assert!(result.contains("class=\"foo\""));
        assert!(result.contains("content"));
    }

    #[test]
    fn test_strip_aria_multiple() {
        let html = r#"<div aria-hidden="true"><span aria-label="test">text</span></div>"#;
        let result = strip_aria_attributes(html);
        assert!(!result.contains("aria-hidden"));
        assert!(!result.contains("aria-label"));
    }

    #[test]
    fn test_full_pipeline() {
        let html = r#"<body><div aria-hidden="true"><p>hidden text</p></div><p aria-label="hello">visible</p><img src="x.jpg" aria-label="photo"></body>"#;
        let mut body_html = extract_body_html(html);
        body_html = clean_html(&body_html);
        body_html = remove_aria_hidden_elements(&body_html);
        body_html = apply_aria_labels_to_images(&body_html);
        body_html = strip_aria_attributes(&body_html);

        assert!(!body_html.contains("hidden text"));
        assert!(body_html.contains("visible"));
        assert!(body_html.contains(r#"alt="photo""#));
        assert!(!body_html.contains("aria-hidden"));
        assert!(!body_html.contains("aria-label"));
    }

    #[test]
    fn test_render_markdown_removes_images_by_default() {
        let html = "<html><body><h1>Title</h1><img src=\"a.png\"><p>Body</p></body></html>";
        let md = render_markdown(html, false, true);
        assert!(md.contains("Title"));
        assert!(!md.contains("a.png"));

        let md_with_images = render_markdown(html, true, true);
        assert!(md_with_images.contains("a.png"));
    }
}
