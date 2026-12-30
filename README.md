# web2md

`web2md` is a small Rust-based tool that downloads a webpage and converts the HTML into
Markdown, making it easy to get a minimal, readable representation of a page from the command
line. It is a CLI and a library crate, so the same conversion pipeline can be embedded in other
Rust programs, called from C through a C ABI, and used from Kotlin / Android through JNI.

Beyond simple fetching, it embeds a JavaScript engine (via [Boa](https://github.com/boa-dev/Boa))
so that pages are rendered the way a browser would render them: scripts run, DOM changes are
reflected in the output, and the tool waits for the page to stabilize before converting. It also
ships with a daemon mode for stateful, repeated access to pages.

## Features

- **HTML → Markdown conversion** — fetches a URL and outputs clean Markdown to stdout or a file
- **JavaScript execution** — runs page scripts by default (disable with `--disable-js`)
- **DOM bridge** — standard DOM APIs (`document.createElement`, `innerHTML`, `appendChild`, …)
  update the document that gets converted to Markdown
- **Render lifecycle** — waits for asynchronous content to load and the DOM to stabilize, with
  configurable timeout and quiet period
- **Script injection** — inject extra JavaScript files or inline snippets before page execution
- **User agent control** — named presets (`firefox`, `chrome`, `safari`, `edge`, `curl`) or a
  custom string
- **Daemon mode** — persistent HTTP server that keeps pages (with their JS context and DOM state)
  open for repeated interaction: re-rendering, evaluating JS, clicking, filling forms
- **Client subcommands** — interact with a running daemon from the CLI
- **C ABI** (`ffi` feature) — the same pipeline through `extern "C"` functions, for C, C++ and
  other languages (`include/web2md.h`)
- **Kotlin / Android bindings** (`jni` feature) — JNI entry points plus a ready-made Kotlin
  wrapper in [`android/`](android/README.md)

## Building

Requires Rust (edition 2021).

```sh
cargo build --release
```

The binary is produced at `target/release/web2md`.

## Usage

### Simple mode

Convert a webpage and print the result to stdout:

```sh
web2md https://example.com
```

Write the output to a file instead:

```sh
web2md -o page.md https://example.com
```

### Options

| Option | Description |
| --- | --- |
| `-o, --output <file>` | Output file path (defaults to stdout) |
| `--with-images` | Include images in output (removed by default) |
| `--disable-js` | Disable JavaScript execution for the fetched page |
| `--render-timeout <secs>` | Maximum time to wait for page stabilization (default: 30) |
| `--quiet-period <ms>` | Stability quiet period (default: 100) |
| `--render-now` | Capture the DOM immediately without waiting for stability |
| `--no-external-scripts` | Do not fetch or execute external `<script src="...">` references |
| `--user-agent <ua>` | User agent string or preset (`firefox`, `chrome`, `safari`, `edge`, `curl`) |
| `--inject-script <file>` | Inject a JavaScript file before execution (repeatable) |
| `--inject-code <code>` | Inject an inline JavaScript snippet before execution (repeatable) |

### Daemon mode

Start the daemon (listens on `http://127.0.0.1:8765` by default):

```sh
web2md --daemon
```

The daemon keeps open pages in memory — each with its own JS context, DOM state, and lifecycle
manager — so clients can fetch once and then interact repeatedly without re-fetching.

Daemon options (both via flags and the `daemon` subcommand):

```sh
web2md --daemon --daemon-port 9000
# equivalent to:
web2md daemon --port 9000 --background --log-file daemon.log
```

> **Note:** The `--daemon-socket` flag is currently accepted but Unix socket support is not yet
> implemented; the daemon listens over HTTP on TCP only.

### Client commands

Interact with a running daemon using the `client` subcommand (default daemon URL:
`http://localhost:8765`, override with `--daemon-url`):

```sh
# Fetch a new page; prints its page ID
web2md client fetch https://example.com

# Get the rendered HTML of a page
web2md client render <page-id>

# Get the Markdown output of a page
web2md client markdown <page-id>

# Execute JavaScript in a page's context
web2md client eval <page-id> "document.title"

# Simulate a click on an element (CSS selector)
web2md client click <page-id> "button#load-more"

# Fill an input field
web2md client fill <page-id> "input[name=q]" "rust cli"

# Close a page and free its resources
web2md client close <page-id>

# Check daemon health
web2md client health
```

### REST API

The daemon exposes a small REST API on `127.0.0.1` (default port `8765`):

| Method | Endpoint | Description |
| --- | --- | --- |
| `GET` | `/health` | Health check |
| `GET` | `/metrics` | Requests handled, pages created, uptime |
| `POST` | `/shutdown` | Request daemon shutdown |
| `POST` | `/page` | Fetch a new page (JSON body: `{"url": "..."}`) |
| `GET` | `/pages` | List open pages |
| `DELETE` | `/pages` | Close all pages |
| `GET` | `/page/{id}` | Get page info |
| `DELETE` | `/page/{id}` | Close a page |
| `GET` | `/page/{id}/render` | Get rendered HTML |
| `GET` | `/page/{id}/markdown` | Get Markdown output |
| `POST` | `/page/{id}/render-now` | Capture the DOM immediately |
| `POST` | `/page/{id}/eval` | Evaluate a JavaScript snippet |
| `POST` | `/page/{id}/eval-file` | Evaluate a JavaScript file |
| `POST` | `/page/{id}/click` | Click an element (CSS selector) |
| `POST` | `/page/{id}/fill` | Fill an input field |

## Library usage

The crate is also a library, so the same pipeline can be embedded in another Rust program:

```toml
[dependencies]
web2md = { path = "../web2md" }
tokio = { version = "1", features = ["full"] }
```

```rust
use web2md::convert::{convert_url, ConvertConfig};

#[tokio::main]
async fn main() -> Result<(), web2md::ConvertError> {
    let markdown = convert_url("https://example.com", &ConvertConfig::new().without_js()).await?;
    println!("{}", markdown);
    Ok(())
}
```

### Custom DNS resolution

Rust applications can install a process-wide resolver for all web2md HTTP
requests. The resolver runs on blocking threads and is used by both `reqwest`
and the JavaScript engine's `ureq` client:

```rust
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use web2md::HostResolver;

struct MyResolver;

impl HostResolver for MyResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        // Replace this example with the application's resolver.
        let _ = host;
        Ok(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)])
    }
}

web2md::set_host_resolver(Arc::new(MyResolver));
// Later, restore the normal system resolver if needed:
web2md::clear_host_resolver();
```

Install the resolver before starting conversions. Android apps normally use
`Web2Md.useAndroidDns()` instead of implementing this trait themselves.

Three API layers are available:

| Layer | API |
| --- | --- |
| One-shot conversion | `convert_url`, `convert_html`, `fetch_html`, `html_to_markdown`, `ConvertConfig`, `ConvertError` |
| Stateful pages | `Page`, `PageState`, `RenderConfig` (`process`, `render_now`, `eval_js`, `execute_js`, `to_markdown`, …) |
| HTTP | `daemon::start_daemon` and the `daemon::client_*` functions |

Lower-level building blocks are public as well: `web2md::html` (the cleaning pipeline),
`web2md::js_engine`, `web2md::dom_bridge`, and `web2md::user_agent`. Most-used items are also
re-exported at the crate root (`web2md::Page`, `web2md::ConvertConfig`, …).

See `requirements/006-library-integration-mode.md` for the API contract.

## Kotlin / Android

The crate also builds as a C dynamic library (`libweb2md.so`) with a C ABI and JNI
bindings, so a Kotlin Android app can call it directly:

```sh
# build the native library (see scripts/build-android.sh):
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -t x86 \
  build --lib --profile mobile-release --no-default-features --features jni
```

```kotlin
import com.web2md.Config
import com.web2md.Page
import com.web2md.Web2Md

// Optional: use Android's InetAddress resolver for all web2md requests.
Web2Md.useAndroidDns()

Config().use { config ->
    config.enableJs(false)
    val markdown = Web2Md.convertUrl("https://example.com", config)
}

Page.fromHtml("https://example.com", html, Config()).use { page ->
    page.render()
    println(page.markdown)
    println(page.eval("document.title"))
}
```

`Web2Md.useDefaultDns()` restores the normal system resolver. The resolver
setting is process-wide and covers document fetches, external scripts, and
JavaScript `fetch`.

`android/` contains a ready-made Android library module (`com.web2md.Web2Md`,
`Config`, `Page`, `Web2MdException`) plus a sample app. See
[`android/README.md`](android/README.md) for the build steps and
[`docs/android-integration.md`](docs/android-integration.md) for the ABI details.

The C ABI can be used from any language; the public header is
[`include/web2md.h`](include/web2md.h) and `tests/c/run.sh` compiles a C program
against it.

## Cargo features

| Feature | Default | Enables |
| --- | --- | --- |
| `js` | on | Boa JavaScript engine and the stateful API (`page`, `js_engine`, `dom_bridge` modules, `Page`, `RenderConfig`). |
| `daemon` | on | HTTP daemon (`daemon` module: actix-web server and the `client_*` functions). Implies `js`. |
| `ffi` | off | The C ABI in `src/ffi.rs` (`web2md_*` `extern "C"` functions; page functions also require `js`). |
| `jni` | off | The JNI bindings in `src/jni.rs` (`Java_com_web2md_Web2Md_*` exports). Implies `ffi` and `js`. |

Both features are on by default, so the CLI is unchanged. For a minimal library that only
converts HTML to Markdown — without compiling Boa or actix-web — disable default features:

```toml
[dependencies]
web2md = { version = "...", default-features = false }
```

In such a build `ConvertConfig::new()` defaults to `enable_js = false`, and explicitly asking
for JavaScript returns `web2md::ConvertError::Unsupported`. The CLI still builds: `--daemon`
and the `client` subcommands report that daemon mode is unavailable, and JavaScript flags
produce a warning instead of being silently ignored.

```sh
cargo build --no-default-features
```

## Testing

```sh
cargo test            # unit tests + integration tests in tests/
cargo test --doc      # documentation examples
cargo test --features ffi,js --test ffi_api   # the C ABI
```

Binding smoke tests (each builds a host copy of `libweb2md.so` and runs it):

```sh
tests/c/run.sh        # C program compiled against include/web2md.h
tests/jvm/run.sh      # Java mirror of the wrapper + exported-symbol check
tests/kotlin/run.sh   # the real Kotlin wrapper, compiled with kotlinc
```

## Project layout

```
src/
├── lib.rs         # library crate root: public modules and re-exports
├── main.rs        # thin CLI wrapper (argument parsing, output handling)
├── convert.rs     # one-shot conversion API (ConvertConfig, convert_url, …)
├── dns.rs         # pluggable host resolver and reqwest/ureq adapters
├── android_dns.rs # JNI adapter for java.net.InetAddress (jni feature)
├── html.rs        # HTML cleaning pipeline and Markdown conversion helpers
├── page.rs        # Page fetching and render lifecycle management
├── js_engine.rs   # Boa-based JavaScript runtime integration
├── dom_bridge.rs  # JS runtime ↔ HTML document bridge
├── user_agent.rs  # user-agent presets and resolution
├── daemon.rs      # Daemon HTTP server (actix-web) and client functions
├── ffi.rs         # C ABI (cargo feature `ffi`), used by the JNI layer
└── jni.rs         # JNI bindings for Kotlin/Android (cargo feature `jni`)
include/
└── web2md.h       # public header for the C ABI
android/           # Kotlin / Android wrapper (AAR module) + sample app
scripts/
└── build-android.sh  # builds libweb2md.so for all Android ABIs
docs/
└── android-integration.md
tests/
├── library_api.rs # integration tests written against the public API
├── ffi_api.rs     # integration tests for the C ABI
├── c/             # C smoke test (tests/c/run.sh)
├── jvm/           # Java mirror of the Kotlin wrapper (tests/jvm/run.sh)
└── kotlin/        # Kotlin wrapper smoke test (tests/kotlin/run.sh)
requirements/      # Requirement specifications for major features
```

## License

This project is licensed under the [GNU Lesser General Public License v2.1](LICENSE)
(`LGPL-2.1-only`). You may link to `web2md` from other programs, including proprietary ones,
provided you comply with the LGPL (notably the requirement to let users relink a modified
copy of this library).
