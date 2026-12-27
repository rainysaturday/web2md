# Requirement 006: Library Integration Mode

**Status:** Implemented  
**Priority:** High  
**Depends on:** Requirement 001 (JavaScript engine), 002 (DOM bridge), 003 (page lifecycle), 004 (daemon mode)

---

## Description

`web2md` started as a single-binary CLI. It must also be usable as a Rust library
(`web2md = { path = "..." }` / a published crate) so that other applications can embed the
fetch → render → Markdown pipeline without shelling out to the CLI process.

Library integration mode has three layers of API surface:

1. **One-shot conversion** — fetch a URL (or accept already-fetched HTML) and receive Markdown,
   with optional JavaScript execution and render-lifecycle handling.
2. **Stateful page access** — a `Page` keeps its JavaScript context and DOM alive so pages can be
   re-rendered, scripted, and inspected repeatedly (the same primitives the daemon uses).
3. **HTTP access** — the daemon and its client functions remain available for consumers that
   prefer not to link the library at all.

The CLI becomes a thin wrapper over the library crate: argument parsing and output handling stay
in `src/main.rs`, while all fetching, rendering, and conversion logic lives in library modules.
This guarantees the CLI and library consumers share one implementation (no duplicated cleaning
pipeline, no behavioural drift).

---

## Acceptance Criteria

### AC-006-1: Library Target Exists
- The package builds a library target in addition to the binary (`src/lib.rs`).
- `cargo build --all-targets` succeeds and produces both `libweb2md.rlib` and the `web2md` binary.
- The binary links against the library crate (`use web2md::...`); no logic is duplicated in `main.rs`.

### AC-006-2: Public Module Surface
The following modules are public and documented:

| Module | Contents |
| --- | --- |
| `web2md::convert` | `ConvertConfig`, `ConvertError`, `convert_url`, `convert_html`, `fetch_html`, `html_to_markdown` |
| `web2md::page` | `Page`, `PageState`, `RenderConfig` |
| `web2md::js_engine` | `JsEngine` |
| `web2md::dom_bridge` | `DomBridge` |
| `web2md::html` | cleaning pipeline helpers and `render_markdown` |
| `web2md::user_agent` | `UA_PRESETS`, `user_agent_presets`, `resolve_user_agent` |
| `web2md::daemon` | `start_daemon`, `DaemonState`, request/response types, `client_*` functions |

### AC-006-3: Crate-Root Re-exports
The most-used items are re-exported at the crate root for ergonomic imports:
`Page`, `PageState`, `RenderConfig`, `ConvertConfig`, `ConvertError`, `convert_url`,
`convert_html`, `fetch_html`, `html_to_markdown`, `resolve_user_agent`, `user_agent_presets`,
`UA_PRESETS`.

### AC-006-4: One-Shot Conversion API
- `ConvertConfig` exposes every CLI conversion option (`enable_js`, `with_images`, `render_now`,
  `render_timeout`, `quiet_period`, `fetch_external_scripts`, `inject_scripts`, `inject_codes`,
  `user_agent`) plus builder-style methods (`without_js`, `with_images`, `inject_code`, …) and
  `to_render_config()`.
- `convert_url(url, &config)` fetches and converts; `convert_html(html, url, &config)` converts
  HTML the caller already has; both return `Result<String, ConvertError>`.
- `html_to_markdown(html, with_images)` is a synchronous, network-free conversion for callers
  who already have cleaned HTML.
- `ConvertError` implements `Display` and `std::error::Error`, and converts from `reqwest::Error`
  and `std::io::Error`.

### AC-006-5: Single Conversion Pipeline
- The HTML cleaning / ARIA / image-filtering pipeline exists exactly once (in `web2md::html`).
- `Page::to_markdown`, `convert::html_to_markdown` and the CLI's non-JS mode all build on it.
- The previously duplicated helper copies in `page.rs` and `main.rs` are removed.

### AC-006-6: CLI Backward Compatibility
- All existing flags and subcommands (`-o`, `--with-images`, `--disable-js`, `--render-timeout`,
  `--quiet-period`, `--render-now`, `--no-external-scripts`, `--user-agent`, `--inject-script`,
  `--inject-code`, `--daemon*`, `daemon`, `client`) behave as before.
- Simple mode is implemented by translating CLI flags into `ConvertConfig` and calling
  `convert_url`.

### AC-006-7: Tests Exercise the Public API
- Unit tests remain in the modules that own the code (`html`, `user_agent`, `page`, …).
- `tests/library_api.rs` contains integration tests that import only `web2md::` items, proving
  the public surface is usable by downstream crates.
- `cargo test` passes.

### AC-006-8: Documentation
- Crate-level and module-level Rust doc comments, including at least one compiling example.
- `README.md` documents the library API (modules, re-exports, a short example) and the new
  project layout.

### AC-006-9: Licensing
- The crate is published under `LGPL-2.1-only` (see the license change), which permits other
  programs — including proprietary ones — to link against it, subject to the LGPL relinking
  requirements. This requirement documents the intended usage model for library consumers.

### AC-006-10: Cargo Feature Flags
- Two features gate the heavy dependencies:
  - `js` (default) — Boa engine, `ureq`, `uuid`, and the `page` / `js_engine` / `dom_bridge` modules.
  - `daemon` (default) — actix-web, `serde`, `serde_json`, and the `daemon` module; implies `js`.
- `web2md = { default-features = false }` builds a minimal library (HTML → Markdown only) without
  compiling Boa or actix-web; `ConvertConfig::new()` then defaults to `enable_js = false` and an
  explicit JavaScript request returns `ConvertError::Unsupported`.
- The CLI still builds in every configuration: `main` uses the actix runtime when `daemon` is
  enabled and a plain tokio runtime otherwise; daemon flags report an error, and JavaScript flags
  produce a warning, when their features are compiled out.
- All four feature configurations (`default`, `--no-default-features`, `js` only, `daemon` only)
  build without warnings and pass `cargo test`.

---

## Out of Scope / Follow-ups

- A synchronous (blocking) convenience API on top of the async one.
- Implementing `Page::simulate_click` / `Page::simulate_fill` (currently stubs).
- Making the library independent of a specific async runtime.
