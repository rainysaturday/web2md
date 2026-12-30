//! # web2md
//!
//! `web2md` downloads a webpage and converts its HTML into clean Markdown.
//! The crate can be used in four ways:
//!
//! * **Command line** — the `web2md` binary in `src/main.rs`.
//! * **Rust library** — [`convert::convert_url`] / [`convert::convert_html`]
//!   fetch (or accept) HTML and return Markdown, optionally executing
//!   JavaScript first. `Page` keeps a JavaScript context and DOM alive so pages
//!   can be re-rendered, scripted, and inspected repeatedly.
//! * **C ABI** — [`ffi`] exposes the same pipeline through `extern "C"`
//!   functions, for C, C++, and other languages.
//! * **Kotlin / Android** — [`jni`] exposes JNI entry points, so an Android app
//!   can call `System.loadLibrary("web2md")`. See `android/` for the Kotlin
//!   wrapper and the Gradle integration.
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
//! | `ffi` | off | The C ABI in [`ffi`], usable from C and other languages. |
//! | `jni` | off | The JNI bindings in [`jni`] for Kotlin/Android. Implies `ffi` and `js`. |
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
//! * [`dns`] — pluggable process-wide host-name resolution. Use
//!   [`set_host_resolver`] to provide a custom resolver, or
//!   [`clear_host_resolver`] to restore the system default.
//! * [`user_agent`] — user-agent presets and resolution (always available).
//! * `js_engine` / `dom_bridge` — the embedded JavaScript runtime and the
//!   JavaScript ↔ HTML bridge (require the `js` feature).
//! * `daemon` — the HTTP server and client (require the `daemon` feature).

pub mod convert;
pub mod dns;
#[cfg(feature = "jni")]
mod android_dns;
#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(feature = "js")]
pub mod dom_bridge;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod html;
#[cfg(feature = "jni")]
pub mod jni;
#[cfg(feature = "js")]
pub mod js_engine;
#[cfg(feature = "js")]
pub mod page;
pub mod user_agent;

pub use convert::{
    convert_html, convert_url, fetch_html, html_to_markdown, ConvertConfig, ConvertError,
};
pub use dns::{clear_host_resolver, set_host_resolver, HostResolver};
#[cfg(feature = "js")]
pub use page::{Page, PageState, RenderConfig};
pub use user_agent::{resolve_user_agent, user_agent_presets, UA_PRESETS};
