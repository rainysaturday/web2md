//! High-level, one-shot conversion API.
//!
//! This module is the most convenient entry point for library consumers:
//! fetch a URL (or accept already-fetched HTML) and get Markdown back, with
//! optional JavaScript execution and render-lifecycle handling.
//!
//! ```
//! use web2md::convert::{html_to_markdown, ConvertConfig};
//!
//! let markdown = html_to_markdown("<html><body><h1>Hi</h1></body></html>", false);
//! assert!(markdown.contains("Hi"));
//!
//! let config = ConvertConfig::new().without_js();
//! assert!(!config.enable_js);
//! ```
//!
//! For stateful use (re-rendering, evaluating JavaScript, simulating clicks)
//! use `Page` directly (requires the `js` feature), or the `daemon` client
//! functions (requires the `daemon` feature).

use std::fmt;
use std::time::Duration;

use crate::html;
#[cfg(feature = "js")]
use crate::page::{Page, RenderConfig};

/// Options controlling a single HTML → Markdown conversion.
#[derive(Debug, Clone)]
pub struct ConvertConfig {
    /// Execute JavaScript found in the page (default: `true`).
    pub enable_js: bool,
    /// Keep `<img>` tags in the Markdown output (default: `false`).
    pub with_images: bool,
    /// Capture the DOM immediately instead of waiting for stabilization
    /// (only applies when `enable_js` is `true`).
    pub render_now: bool,
    /// Maximum time to wait for the page to stabilize.
    pub render_timeout: Duration,
    /// Quiet period required before the page is considered stable.
    pub quiet_period: Duration,
    /// Fetch and execute external `<script src="...">` references.
    pub fetch_external_scripts: bool,
    /// JavaScript files injected before page execution.
    pub inject_scripts: Vec<String>,
    /// Inline JavaScript snippets injected before page execution.
    pub inject_codes: Vec<String>,
    /// User-agent string sent with HTTP requests.
    pub user_agent: Option<String>,
}

impl Default for ConvertConfig {
    fn default() -> Self {
        Self {
            // JavaScript is only on by default when the engine is compiled in.
            enable_js: cfg!(feature = "js"),
            with_images: false,
            render_now: false,
            render_timeout: Duration::from_secs(30),
            quiet_period: Duration::from_millis(100),
            fetch_external_scripts: true,
            inject_scripts: Vec::new(),
            inject_codes: Vec::new(),
            user_agent: None,
        }
    }
}

impl ConvertConfig {
    /// Start from the default configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Disable JavaScript execution (plain HTML → Markdown conversion).
    pub fn without_js(mut self) -> Self {
        self.enable_js = false;
        self
    }

    /// Enable or disable JavaScript execution.
    pub fn enable_js(mut self, enabled: bool) -> Self {
        self.enable_js = enabled;
        self
    }

    /// Keep images in the Markdown output.
    pub fn with_images(mut self, enabled: bool) -> Self {
        self.with_images = enabled;
        self
    }

    /// Capture the DOM immediately, without waiting for stabilization.
    pub fn render_now(mut self, enabled: bool) -> Self {
        self.render_now = enabled;
        self
    }

    /// Set the maximum render time.
    pub fn render_timeout(mut self, timeout: Duration) -> Self {
        self.render_timeout = timeout;
        self
    }

    /// Set the stability quiet period.
    pub fn quiet_period(mut self, quiet: Duration) -> Self {
        self.quiet_period = quiet;
        self
    }

    /// Enable or disable fetching external `<script src="...">` references.
    pub fn fetch_external_scripts(mut self, enabled: bool) -> Self {
        self.fetch_external_scripts = enabled;
        self
    }

    /// Inject a JavaScript file before page execution (repeatable).
    pub fn inject_script(mut self, path: impl Into<String>) -> Self {
        self.inject_scripts.push(path.into());
        self
    }

    /// Inject an inline JavaScript snippet before page execution (repeatable).
    pub fn inject_code(mut self, code: impl Into<String>) -> Self {
        self.inject_codes.push(code.into());
        self
    }

    /// Set the user-agent string used for HTTP requests.
    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = Some(ua.into());
        self
    }

    /// Build the [`RenderConfig`] used by the page lifecycle.
    ///
    /// Only available with the `js` feature, which provides [`RenderConfig`].
    #[cfg(feature = "js")]
    pub fn to_render_config(&self) -> RenderConfig {
        RenderConfig {
            render_timeout: self.render_timeout,
            quiet_period: self.quiet_period,
            fetch_external_scripts: self.fetch_external_scripts,
            with_images: self.with_images,
            inject_scripts: self.inject_scripts.clone(),
            inject_codes: self.inject_codes.clone(),
            enable_js: self.enable_js,
            user_agent: self.user_agent.clone(),
        }
    }
}

/// Errors that can occur during a conversion.
#[derive(Debug)]
pub enum ConvertError {
    /// An HTTP request failed.
    Http(reqwest::Error),
    /// Reading or writing an injected script file failed.
    Io(std::io::Error),
    /// The render lifecycle failed.
    Render(String),
    /// A requested capability is not compiled in (missing cargo feature).
    ///
    /// The value is the name of the cargo feature that provides it.
    Unsupported(&'static str),
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConvertError::Http(e) => write!(f, "HTTP request failed: {}", e),
            ConvertError::Io(e) => write!(f, "I/O error: {}", e),
            ConvertError::Render(e) => write!(f, "render failed: {}", e),
            ConvertError::Unsupported(feature) => write!(
                f,
                "this capability requires the `{}` cargo feature, which is not enabled in this build",
                feature
            ),
        }
    }
}

impl std::error::Error for ConvertError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConvertError::Http(e) => Some(e),
            ConvertError::Io(e) => Some(e),
            ConvertError::Render(_) | ConvertError::Unsupported(_) => None,
        }
    }
}

impl From<reqwest::Error> for ConvertError {
    fn from(e: reqwest::Error) -> Self {
        ConvertError::Http(e)
    }
}

impl From<std::io::Error> for ConvertError {
    fn from(e: std::io::Error) -> Self {
        ConvertError::Io(e)
    }
}

/// Fetch a URL and return the raw HTML body.
///
/// `user_agent` is an optional literal user-agent string.
pub async fn fetch_html(url: &str, user_agent: Option<&str>) -> Result<String, ConvertError> {
    let mut builder = crate::dns::client_builder();
    if let Some(ua) = user_agent {
        builder = builder.user_agent(ua);
    }
    let client = builder.build()?;
    let response = client.get(url).send().await?;
    let html = response.text().await?;
    Ok(html)
}

/// Convert HTML to Markdown without executing JavaScript.
///
/// This is the synchronous counterpart of [`convert_url`]; it applies the same
/// cleaning pipeline the CLI uses (body extraction, script/style removal,
/// ARIA handling, image filtering) and then converts to Markdown.
pub fn html_to_markdown(html: &str, with_images: bool) -> String {
    html::render_markdown(html, with_images, true)
}

/// Convert already-fetched HTML to Markdown.
///
/// When `config.enable_js` is set, the page is run through the full render
/// lifecycle (inline scripts, timers, external scripts, stabilization) before
/// conversion. `url` is used to resolve relative script URLs and as the page
/// identifier.
///
/// JavaScript execution requires the `js` cargo feature; without it,
/// `enable_js = true` returns [`ConvertError::Unsupported`].
pub async fn convert_html(
    html: &str,
    url: &str,
    config: &ConvertConfig,
) -> Result<String, ConvertError> {
    #[cfg(not(feature = "js"))]
    {
        // Without the `js` feature there is no JavaScript engine at all, so
        // the page URL is only needed for script resolution.
        let _ = url;
        if config.enable_js {
            return Err(ConvertError::Unsupported("js"));
        }
        return Ok(html_to_markdown(html, config.with_images));
    }

    #[cfg(feature = "js")]
    {
        if !config.enable_js {
            return Ok(html_to_markdown(html, config.with_images));
        }

        let mut page = Page::new(url.to_string(), html.to_string(), config.to_render_config());

        if config.fetch_external_scripts {
            let _ = page.fetch_external_scripts().await;
        }

        if config.render_now {
            let _ = page.render_now();
        } else {
            page.process().await.map_err(ConvertError::Render)?;
        }

        Ok(page.to_markdown())
    }
}

/// Fetch a URL and convert the page to Markdown.
///
/// This is the main library entry point and mirrors the CLI's simple mode:
///
/// ```no_run
/// # async fn example() -> Result<(), web2md::ConvertError> {
/// use web2md::convert::{convert_url, ConvertConfig};
///
/// let markdown = convert_url(
///     "https://example.com",
///     &ConvertConfig::new().without_js(),
/// )
/// .await?;
/// println!("{}", markdown);
/// # Ok(())
/// # }
/// ```
pub async fn convert_url(url: &str, config: &ConvertConfig) -> Result<String, ConvertError> {
    let html = fetch_html(url, config.user_agent.as_deref()).await?;
    convert_html(&html, url, config).await
}
