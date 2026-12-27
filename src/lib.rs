//! # web2md
//!
//! `web2md` downloads a webpage and converts its HTML into clean Markdown.
//! The crate can be used as a library in two ways:
//!
//! * **One-shot conversion** — [`convert::convert_url`] / [`convert::convert_html`]
//!   fetch (or accept) HTML and return Markdown, optionally executing
//!   JavaScript first.
//! * **Stateful page access** — [`Page`] keeps a JavaScript context and DOM
//!   alive so pages can be re-rendered, scripted, and inspected repeatedly.
//!   [`daemon`] exposes the same functionality over HTTP for clients that
//!   should not link the library at all.
//!
//! ```no_run
//! use web2md::convert::{convert_url, ConvertConfig};
//!
//! # async fn example() -> Result<(), web2md::ConvertError> {
//! let markdown = convert_url(
//!     "https://example.com",
//!     &ConvertConfig::new().without_js().with_images(false),
//! )
//! .await?;
//! println!("{}", markdown);
//! # Ok(())
//! # }
//! ```
//!
//! The lower-level building blocks are public as well:
//!
//! * [`html`] — the HTML cleaning / Markdown pipeline.
//! * [`js_engine`] — the embedded JavaScript runtime.
//! * [`dom_bridge`] — the JavaScript ↔ HTML document bridge.
//! * [`user_agent`] — user-agent presets and resolution.

pub mod convert;
pub mod daemon;
pub mod dom_bridge;
pub mod html;
pub mod js_engine;
pub mod page;
pub mod user_agent;

pub use convert::{
    convert_html, convert_url, fetch_html, html_to_markdown, ConvertConfig, ConvertError,
};
pub use page::{Page, PageState, RenderConfig};
pub use user_agent::{resolve_user_agent, user_agent_presets, UA_PRESETS};
