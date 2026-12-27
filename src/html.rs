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

    // Tidy the Markdown: collapse the cosmetic whitespace that `html2md`
    // emits (most notably the per-cell padding it adds to tables, which can
    // bloat table-heavy pages by orders of magnitude).
    tidy_markdown(&html2md::parse_html(&body))
}

/// Collapse cosmetic whitespace in a single line of Markdown.
///
/// Runs of two or more spaces/tabs are collapsed to a single space, except:
///
/// * leading whitespace, so indented code blocks keep their indentation,
/// * inside inline code spans (`` `...` ``), whose content is literal.
fn collapse_spaces(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut in_code = false;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            in_code = !in_code;
            out.push(c);
            i += 1;
            continue;
        }
        if (c == ' ' || c == '\t') && !in_code {
            let start = i;
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                i += 1;
            }
            let run = i - start;
            if start == 0 || run == 1 {
                // Leading whitespace and single spaces are kept as-is.
                for k in start..i {
                    out.push(chars[k]);
                }
            } else {
                out.push(' ');
            }
            continue;
        }
        out.push(c);
        i += 1;
    }

    out
}

/// Does this line look like a Markdown table separator row (`|---|---|`)?
fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty()
        && trimmed.contains('-')
        && trimmed
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

/// Shorten a Markdown table separator row without changing its meaning.
///
/// Alignment markers (`:` on either side) are preserved; only the cosmetic
/// width of the dashes is reduced.
fn compact_table_separator(line: &str) -> String {
    let dashes = Regex::new(r"-{2,}").unwrap();
    let spaces = Regex::new(r"[ \t]{2,}").unwrap();
    let line = dashes.replace_all(line, "---");
    spaces.replace_all(&line, " ").to_string()
}

/// Tidy Markdown produced by `html2md`.
///
/// * collapses runs of blank lines into a single blank line,
/// * trims trailing whitespace (lines ending in two spaces are hard line
///   breaks and are kept verbatim),
/// * collapses cosmetic whitespace padding inside lines — most notably the
///   per-cell padding `html2md` adds to Markdown tables, which can otherwise
///   bloat table-heavy pages by orders of magnitude — and shortens table
///   separator rows,
/// * leaves fenced code blocks, indented code blocks and inline code spans
///   untouched, so no content is lost.
pub fn tidy_markdown(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    let mut blank_pending = false;

    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line.trim_end());
            out.push('\n');
            blank_pending = false;
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        // Hard line break: keep the line verbatim.
        if line.ends_with("  ") {
            out.push_str(line);
            out.push('\n');
            blank_pending = false;
            continue;
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if !out.is_empty() {
                blank_pending = true;
            }
            continue;
        }
        if blank_pending {
            out.push('\n');
            blank_pending = false;
        }
        if is_table_separator(trimmed) {
            out.push_str(&compact_table_separator(trimmed));
        } else {
            let indented_code = line.starts_with("    ") || line.starts_with('\t');
            if indented_code {
                out.push_str(trimmed);
            } else {
                out.push_str(&collapse_spaces(trimmed));
            }
        }
        out.push('\n');
    }

    // Normalize to at most one trailing newline, matching the input.
    while out.ends_with('\n') {
        out.pop();
    }
    if markdown.ends_with('\n') {
        out.push('\n');
    }
    out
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

    #[test]
    fn test_tidy_markdown_collapses_blank_lines() {
        assert_eq!(tidy_markdown("a\n\n\n\n\nb\n"), "a\n\nb\n");
    }

    #[test]
    fn test_tidy_markdown_collapses_table_padding() {
        let md = "| a                   | b |\n|---------------------|----|\n| c                   | d |\n";
        let out = tidy_markdown(md);
        assert!(out.contains("| a | b |"), "got: {}", out);
        assert!(out.contains("| c | d |"), "got: {}", out);
        assert!(out.len() < md.len());
    }

    #[test]
    fn test_tidy_markdown_keeps_fenced_code_verbatim() {
        let md = "```rust\nlet   x  =  1;   \n```\n";
        assert_eq!(tidy_markdown(md), md);
    }

    #[test]
    fn test_tidy_markdown_keeps_indented_code() {
        let md = "    a    b\n";
        assert_eq!(tidy_markdown(md), md);
    }

    #[test]
    fn test_tidy_markdown_keeps_inline_code_spans() {
        let md = "use `a  b` here\n";
        assert_eq!(tidy_markdown(md), md);
    }

    #[test]
    fn test_tidy_markdown_keeps_hard_breaks() {
        let md = "line one  \nline two\n";
        assert_eq!(tidy_markdown(md), md);
    }

    #[test]
    fn test_render_markdown_collapses_table_padding() {
        // Regression test: html2md pads table cells to the widest cell, which
        // can bloat the output far beyond the size of the source HTML.
        let wide = "x".repeat(3000);
        let html = format!(
            "<html><body><table><tr><td>{}</td><td>a</td></tr><tr><td>b</td><td>c</td></tr></table></body></html>",
            wide
        );
        let md = render_markdown(&html, false, true);
        assert!(
            md.len() < 4000,
            "expected compact output, got {} bytes",
            md.len()
        );
    }
}
