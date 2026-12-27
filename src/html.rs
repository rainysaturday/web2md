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

/// Remove elements whose opening tag satisfies `predicate`.
///
/// Works on the raw HTML with a small tag scanner: it understands nesting of
/// the same tag, void elements and quoted attribute values, and does not depend
/// on how a parser would serialize the document (attribute order in serialized
/// output is not guaranteed to match the source text).
fn remove_elements_matching(html: &str, predicate: impl Fn(&str, &str) -> bool) -> String {
    let tag_re =
        Regex::new(r#"(?s)<(/?)([a-zA-Z][a-zA-Z0-9]*)\b(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap();
    const VOID_ELEMENTS: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];

    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    let mut skipping: Option<(String, usize)> = None;

    for caps in tag_re.captures_iter(html) {
        let whole = caps.get(0).unwrap();
        let tag = whole.as_str();
        let closing = caps.get(1).unwrap().as_str() == "/";
        let name = caps.get(2).unwrap().as_str().to_ascii_lowercase();
        let self_closing = tag.trim_end_matches('>').trim_end().ends_with('/');

        if skipping.is_some() {
            let mut ended = false;
            if let Some((ref skip_name, ref mut depth)) = skipping {
                if name == *skip_name {
                    if closing {
                        *depth -= 1;
                        ended = *depth == 0;
                    } else if !self_closing && !VOID_ELEMENTS.contains(&name.as_str()) {
                        *depth += 1;
                    }
                }
            }
            if ended {
                last = whole.end();
                skipping = None;
            }
            continue;
        }

        if !closing && predicate(tag, &name) {
            out.push_str(&html[last..whole.start()]);
            if self_closing || VOID_ELEMENTS.contains(&name.as_str()) {
                // Void/self-closing element: remove just the tag.
                last = whole.end();
            } else {
                skipping = Some((name, 1));
            }
        }
    }

    if skipping.is_none() {
        out.push_str(&html[last..]);
    }
    // An unterminated skipped element swallows the rest of the document, which
    // is what a browser would do with the same markup.
    out
}

/// Remove entire HTML elements that have `aria-hidden="true"`.
///
/// The removal is done with a small tag scanner rather than by parsing and
/// re-serializing: a parser may emit attributes in a different order than the
/// source text, which makes substring replacement unreliable.
pub fn remove_aria_hidden_elements(html: &str) -> String {
    let aria_hidden =
        Regex::new(r#"(?i)aria-hidden\s*=\s*("true"|'true'|true)[^a-zA-Z0-9]"#).unwrap();
    remove_elements_matching(html, |tag, _name| aria_hidden.is_match(tag))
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

    body = remove_citation_markers(&body);
    body = remove_html_comments(&body);
    // Also removes aria-*, so the explicit ARIA stripping step is subsumed.
    body = strip_presentation_attributes(&body);
    body = insert_anchor_anchors(&body);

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

/// Attributes worth keeping when converting HTML to Markdown.
///
/// Everything else (`class`, `id`, `style`, `data-*`, `aria-*`, `rel`, …) only
/// adds noise to the Markdown output.
const KEEP_ATTRIBUTES: &[&str] = &[
    "href", "src", "alt", "title", "colspan", "rowspan", "datetime", "start",
];

/// Attributes that are kept only when the page actually links to them.
///
/// `html2md` emits `<a name="...">` elements unchanged as raw HTML anchors, so
/// keeping a referenced `name` preserves in-page navigation in the Markdown
/// output. `id` is kept for the same reason (and for fidelity), although
/// `html2md` does not emit it.
const ANCHOR_ATTRIBUTES: &[&str] = &["id", "name"];

/// Collect the fragments of in-page links (`href="#..."`, `href="page#..."`).
///
/// These are the targets that `id`/`name` attributes must match for in-page
/// navigation to keep working in the Markdown output.
fn collect_anchor_targets(html: &str) -> std::collections::HashSet<String> {
    let href_re = Regex::new(r#"(?i)href\s*=\s*("[^"]*"|'[^']*')"#).unwrap();
    let mut targets = std::collections::HashSet::new();
    for caps in href_re.captures_iter(html) {
        let value = caps.get(1).unwrap().as_str();
        let value = value.trim_matches(|c| c == '"' || c == '\'');
        if let Some((_, fragment)) = value.split_once('#') {
            if !fragment.is_empty() {
                targets.insert(fragment.to_string());
            }
        }
    }
    targets
}

/// Remove citation/reference markers such as Wikipedia's
/// `<sup class="reference">` elements.
///
/// These markers carry large amounts of metadata (Wikipedia attaches `data-mw`
/// JSON blobs to them) and add noise to the Markdown without contributing to
/// the readable content. Ordinary `<sup>` usage (exponents, footnotes without
/// reference classes) is left alone.
pub fn remove_citation_markers(html: &str) -> String {
    const CITATION_MARKERS: &[&str] = &["reference", "mw-ref", "cite_ref", "fnref", "citation"];
    remove_elements_matching(html, |tag, name| {
        if name != "sup" {
            return false;
        }
        let lower = tag.to_ascii_lowercase();
        CITATION_MARKERS.iter().any(|marker| lower.contains(marker))
    })
}

/// Remove HTML comments (`<!-- ... -->`).
pub fn remove_html_comments(html: &str) -> String {
    let re = Regex::new(r"(?s)<!--.*?-->").unwrap();
    re.replace_all(html, "").to_string()
}

/// Remove attributes that only add noise to the Markdown output.
///
/// Attributes inside tags are filtered against [`KEEP_ATTRIBUTES`]; everything
/// else (`class`, `style`, `data-*`, `aria-*`, `rel`, …) is dropped, except
/// [`ANCHOR_ATTRIBUTES`], which are kept when an in-page link points at them so
/// that in-page navigation survives the conversion. Text content is never
/// modified, and quoted attribute values may contain `>` characters.
pub fn strip_presentation_attributes(html: &str) -> String {
    // Matches a tag while respecting quoted attribute values.
    let tag_re = Regex::new(r#"(?s)<(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap();
    let attr_re =
        Regex::new(r#"\s+([a-zA-Z_:][-a-zA-Z0-9_:.]*)\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)"#).unwrap();
    let anchor_targets = collect_anchor_targets(html);

    tag_re
        .replace_all(html, |caps: &regex::Captures| {
            let tag = caps.get(0).unwrap().as_str();
            attr_re
                .replace_all(tag, |attrs: &regex::Captures| {
                    let name = attrs.get(1).unwrap().as_str().to_ascii_lowercase();
                    let value = attrs.get(2).unwrap().as_str();
                    let keep = if KEEP_ATTRIBUTES.contains(&name.as_str()) {
                        true
                    } else if ANCHOR_ATTRIBUTES.contains(&name.as_str()) {
                        // Keep anchor targets only when a link points at them.
                        let target = value.trim_matches(|c| c == '"' || c == '\'');
                        anchor_targets.contains(target)
                    } else {
                        false
                    };
                    if keep {
                        attrs.get(0).unwrap().as_str().to_string()
                    } else {
                        String::new()
                    }
                })
                .to_string()
        })
        .to_string()
}

/// Insert `<a name="...">` anchors before elements whose `id` is the target of
/// an in-page link.
///
/// `html2md` only turns `<a name="...">` elements into raw HTML anchors, so
/// without this step a link such as `[section](#sec)` would point at a heading
/// that has no anchor in the Markdown output.
pub fn insert_anchor_anchors(html: &str) -> String {
    let targets = collect_anchor_targets(html);
    if targets.is_empty() {
        return html.to_string();
    }

    let tag_re = Regex::new(r#"(?s)<(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap();
    let id_re = Regex::new(r#"(?i)\sid\s*=\s*("([^"]*)"|'([^']*)'|([^\s>]+))"#).unwrap();

    let mut out = String::with_capacity(html.len());
    let mut last = 0;

    for caps in tag_re.captures_iter(html) {
        let whole = caps.get(0).unwrap();
        let tag = whole.as_str();
        if tag.starts_with("</") || tag.starts_with("<!") || tag.starts_with("<?") {
            continue;
        }
        let Some(id_caps) = id_re.captures(tag) else {
            continue;
        };
        let id = id_caps
            .get(2)
            .or_else(|| id_caps.get(3))
            .or_else(|| id_caps.get(4))
            .map(|m| m.as_str())
            .unwrap_or("");
        if id.is_empty() || !targets.contains(id) {
            continue;
        }
        // An `<a name="...">` element is already emitted as an anchor.
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("<a ") && lower.contains(&format!("name=\"{}\"", id)) {
            continue;
        }
        out.push_str(&html[last..whole.start()]);
        out.push_str(&format!("<a name=\"{}\"></a>", id));
        last = whole.start();
    }

    out.push_str(&html[last..]);
    out
}

/// Would dropping an adjacent duplicate of this line lose information?
///
/// Duplicates are only removed for plain prose lines: table rows, list items,
/// headings and indented code are always kept.
fn is_dedupe_safe(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with('|') || trimmed.starts_with('#') {
        return false; // tables and headings
    }
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return false; // bullet lists
    }
    if trimmed.starts_with(|c: char| c.is_ascii_digit()) && trimmed.contains(". ") {
        return false; // ordered lists
    }
    if line.starts_with("    ") || line.starts_with('\t') {
        return false; // indented code
    }
    true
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
    let mut last_line: Option<String> = None;

    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line.trim_end());
            out.push('\n');
            blank_pending = false;
            last_line = None;
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            last_line = None;
            continue;
        }
        // Hard line break: keep the line verbatim.
        if line.ends_with("  ") {
            out.push_str(line);
            out.push('\n');
            blank_pending = false;
            last_line = None;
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

        let content = if is_table_separator(trimmed) {
            compact_table_separator(trimmed)
        } else {
            let indented_code = line.starts_with("    ") || line.starts_with('\t');
            if indented_code {
                trimmed.to_string()
            } else {
                collapse_spaces(trimmed)
            }
        };

        // Drop adjacent duplicate lines, but only where repetition is almost
        // certainly boilerplate: never in tables, lists, headings or code.
        if is_dedupe_safe(&content) {
            if last_line.as_deref() == Some(content.as_str()) {
                continue;
            }
            last_line = Some(content.clone());
        } else {
            last_line = None;
        }

        out.push_str(&content);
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

    #[test]
    fn test_remove_citation_markers() {
        let html = r##"<p>Text<sup class="reference" id="cite_ref-1"><a href="#cite_note-1">[1]</a></sup> more</p><p>x<sup>2</sup></p>"##;
        let result = remove_citation_markers(html);
        assert!(!result.contains("cite_ref-1"), "got: {}", result);
        assert!(!result.contains("class=\"reference\""), "got: {}", result);
        assert!(
            result.contains("x<sup>2</sup>"),
            "ordinary <sup> must be kept: {}",
            result
        );
        assert!(result.contains("Text"));
    }

    #[test]
    fn test_remove_html_comments() {
        let html = "<p>a</p><!-- a huge comment --><p>b</p>";
        let result = remove_html_comments(html);
        assert!(!result.contains("huge comment"));
        assert!(result.contains("<p>a</p>") && result.contains("<p>b</p>"));
    }

    #[test]
    fn test_strip_presentation_attributes() {
        let html = r#"<p class="foo" id="bar" style="color:red" data-x="1" aria-hidden="true">Text</p><a href="https://example.com" title="t" rel="nofollow">link</a><img src="a.png" alt="A" class="icon">"#;
        let result = strip_presentation_attributes(html);
        assert!(
            result.contains(r#"href="https://example.com""#),
            "got: {}",
            result
        );
        assert!(result.contains(r#"title="t""#));
        assert!(result.contains(r#"src="a.png""#));
        assert!(result.contains(r#"alt="A""#));
        assert!(!result.contains("class="), "got: {}", result);
        assert!(!result.contains("id="), "got: {}", result);
        assert!(!result.contains("style="), "got: {}", result);
        assert!(!result.contains("data-x"), "got: {}", result);
        assert!(!result.contains("aria-hidden"), "got: {}", result);
        assert!(!result.contains("rel="), "got: {}", result);
        assert!(result.contains("Text"));
    }

    #[test]
    fn test_strip_presentation_attributes_keeps_text_with_equals() {
        // Text content must never be modified, even if it looks like attributes.
        let html = r#"<p>Use x="y" here</p>"#;
        let result = strip_presentation_attributes(html);
        assert!(result.contains(r#"x="y""#), "got: {}", result);
    }

    #[test]
    fn test_strip_presentation_attributes_handles_quoted_gt() {
        let html = r#"<a href="https://example.com/?a=1>b=2" class="x">link</a>"#;
        let result = strip_presentation_attributes(html);
        assert!(
            result.contains(r#"href="https://example.com/?a=1>b=2""#),
            "got: {}",
            result
        );
        assert!(!result.contains("class="), "got: {}", result);
    }

    #[test]
    fn test_tidy_markdown_dedupes_adjacent_duplicates() {
        assert_eq!(
            tidy_markdown("Main menu\nMain menu\nMain menu\nNext\n"),
            "Main menu\nNext\n"
        );
    }

    #[test]
    fn test_tidy_markdown_dedupe_across_blank_lines() {
        assert_eq!(
            tidy_markdown("Main menu\n\n\nMain menu\nNext\n"),
            "Main menu\n\nNext\n"
        );
    }

    #[test]
    fn test_tidy_markdown_keeps_duplicate_table_rows() {
        let md = "| a | b |\n|---|---|\n| 1 | 2 |\n| 1 | 2 |\n";
        let out = tidy_markdown(md);
        assert_eq!(out.matches("| 1 | 2 |").count(), 2, "got: {}", out);
    }

    #[test]
    fn test_tidy_markdown_keeps_duplicate_list_items() {
        let md = "- one\n- one\n- two\n";
        let out = tidy_markdown(md);
        assert_eq!(out.matches("- one").count(), 2, "got: {}", out);
    }

    #[test]
    fn test_tidy_markdown_keeps_duplicate_headings() {
        let md = "## Section\n## Section\n";
        let out = tidy_markdown(md);
        assert_eq!(out.matches("## Section").count(), 2, "got: {}", out);
    }

    #[test]
    fn test_tidy_markdown_keeps_duplicates_in_fenced_code() {
        let md = "```text\na\na\n```\n";
        assert_eq!(tidy_markdown(md), md);
    }

    #[test]
    fn test_remove_aria_hidden_with_multiple_attributes() {
        // Removal must not depend on the order a parser would serialize the
        // attributes in.
        let html = r#"<div class="box" id="main" aria-hidden="true" data-x="1"><p>hidden</p></div><p>visible</p>"#;
        assert_eq!(remove_aria_hidden_elements(html), "<p>visible</p>");
    }

    #[test]
    fn test_remove_aria_hidden_nested_same_tag() {
        let html = r#"<div aria-hidden="true"><div>deep</div></div><p>visible</p>"#;
        assert_eq!(remove_aria_hidden_elements(html), "<p>visible</p>");
    }

    #[test]
    fn test_remove_aria_hidden_void_element() {
        // A void element is removed as a whole (there is no closing tag).
        let html = r#"<p>a<img src="x.png" aria-hidden="true">b</p>"#;
        assert_eq!(remove_aria_hidden_elements(html), "<p>ab</p>");
    }

    #[test]
    fn test_remove_citation_markers_with_multiple_attributes() {
        let html = r##"<p>a<sup id="cite_ref-2" class="reference" data-mw="{&quot;x&quot;}">[2]</sup>b</p>"##;
        assert_eq!(remove_citation_markers(html), "<p>ab</p>");
    }

    #[test]
    fn test_strip_presentation_attributes_keeps_referenced_anchors() {
        let html = r##"<p><a href="#sec">jump</a></p><h2 id="sec">Section</h2><a name="top"></a><p><a href="#top">top</a></p><h2 id="unused">Other</h2>"##;
        let result = strip_presentation_attributes(html);
        assert!(result.contains(r#"id="sec""#), "got: {}", result);
        assert!(result.contains(r#"name="top""#), "got: {}", result);
        assert!(!result.contains(r#"id="unused""#), "got: {}", result);
        assert!(result.contains(r##"href="#sec""##), "got: {}", result);
    }

    #[test]
    fn test_strip_presentation_attributes_drops_unreferenced_anchors() {
        let html = r##"<h2 id="unused">Other</h2><a name="lonely"></a>"##;
        let result = strip_presentation_attributes(html);
        assert!(!result.contains("id="), "got: {}", result);
        assert!(!result.contains("name="), "got: {}", result);
    }

    #[test]
    fn test_strip_presentation_attributes_keeps_anchors_from_path_links() {
        // Same-page links written as "/page#fragment" also keep their target.
        let html = r##"<a href="/wiki/Page#sec">jump</a><h2 id="sec">S</h2>"##;
        let result = strip_presentation_attributes(html);
        assert!(result.contains(r#"id="sec""#), "got: {}", result);
    }

    #[test]
    fn test_insert_anchor_anchors_adds_anchor_before_referenced_id() {
        let html = r##"<h2 id="sec">Section</h2><p><a href="#sec">jump</a></p>"##;
        let result = insert_anchor_anchors(html);
        assert!(
            result.contains(r#"<a name="sec"></a><h2 id="sec">"#),
            "got: {}",
            result
        );
    }

    #[test]
    fn test_insert_anchor_anchors_skips_unreferenced_ids() {
        let html = r##"<h2 id="other">Other</h2><p>text</p>"##;
        assert_eq!(insert_anchor_anchors(html), html);
    }

    #[test]
    fn test_insert_anchor_anchors_skips_existing_named_anchors() {
        let html = r##"<a name="top" id="top"></a><p><a href="#top">top</a></p>"##;
        assert_eq!(insert_anchor_anchors(html), html);
    }
}
