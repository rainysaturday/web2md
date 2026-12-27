//! # web2md
//!
//! `web2md` downloads a webpage and converts its HTML into clean Markdown.
//! The crate can be used as a library in two ways:
//!
//! * **One-shot conversion** — [`convert::convert_url`] / [`convert::convert_html`]
//!   fetch (or accept) HTML and return Markdown, optionally executing
//!   JavaScript first.
//! * **Stateful page access** — `Page` keeps a JavaScript context and DOM
//!   alive so pages can be re-rendered, scripted, and inspected repeatedly.
//!   `daemon` exposes the same functionality over HTTP for clients that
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
//! # Feature flags
//!
//! | Feature | Default | Enables |
//! | --- | --- | --- |
//! | `js` | on | The Boa JavaScript engine and the stateful API: `page`, `js_engine`, `dom_bridge` modules, `Page`, `RenderConfig`. |
//! | `daemon` | on | The HTTP daemon: `daemon` module with the actix-web server and the `client_*` functions. Implies `js`. |
//!
//! Disabling default features yields a minimal library that only performs
//! HTML → Markdown conversion, without compiling Boa or actix-web:
//!
//! ```toml
//! [dependencies]
//! web2md = { version = "...", default-features = false }
//! ```
//!
//! In such a build `ConvertConfig::new()` defaults to `enable_js = false`,
//! and requesting JavaScript explicitly returns [`ConvertError::Unsupported`].
//!
//! The lower-level building blocks are public as well:
//!
//! * [`html`] — the HTML cleaning / Markdown pipeline (always available).
//! * [`user_agent`] — user-agent presets and resolution (always available).
//! * `js_engine` / `dom_bridge` — the embedded JavaScript runtime and the
//!   JavaScript ↔ HTML bridge (require the `js` feature).
//! * `daemon` — the HTTP server and client (require the `daemon` feature).

pub mod convert;
#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(feature = "js")]
pub mod dom_bridge;
pub mod html;
#[cfg(feature = "js")]
pub mod js_engine;
#[cfg(feature = "js")]
pub mod page;
pub mod user_agent;

pub use convert::{
    convert_html, convert_url, fetch_html, html_to_markdown, ConvertConfig, ConvertError,
};
#[cfg(feature = "js")]
pub use page::{Page, PageState, RenderConfig};
pub use user_agent::{resolve_user_agent, user_agent_presets, UA_PRESETS};
