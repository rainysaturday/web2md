//! `web2md` command-line interface.
//!
//! The CLI is a thin wrapper around the library crate: fetching, JavaScript
//! execution, page lifecycle management and HTML → Markdown conversion all
//! live in `web2md::`. This file only parses arguments and handles output.
//!
//! Daemon support and JavaScript execution are cargo features (`daemon` and
//! `js`, both on by default); when they are compiled out, the corresponding
//! flags are accepted but report an error instead of doing nothing.

use clap::{Parser, Subcommand};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use web2md::convert::{convert_url, ConvertConfig};
#[cfg(feature = "daemon")]
use web2md::daemon;
use web2md::resolve_user_agent;

// ============================================================
// CLI Argument Parsing
// ============================================================

#[derive(Parser, Debug)]
#[command(name = "web2md")]
#[command(about = "Download a webpage and convert HTML to Markdown")]
#[command(version)]
#[command(long_about = "web2md - Webpage to Markdown converter\n\
    Fetches a webpage, optionally executes JavaScript, \
    and converts the HTML to clean Markdown.\n\
    Supports daemon mode for stateful page access.")]
struct Cli {
    /// URL to download and convert to Markdown (for simple mode)
    url: Option<String>,

    /// Output file path (defaults to stdout)
    #[arg(short = 'o', long = "output")]
    output: Option<PathBuf>,

    /// Include images in output (removed by default)
    #[arg(long = "with-images")]
    with_images: bool,

    // --- JavaScript / Render Lifecycle Flags ---

    /// Disable JavaScript execution for the fetched page
    #[arg(long = "disable-js")]
    disable_js: bool,

    /// Maximum time to wait for page stabilization (seconds, default: 30)
    #[arg(long = "render-timeout")]
    render_timeout: Option<u64>,

    /// Stability quiet period (milliseconds, default: 100)
    #[arg(long = "quiet-period")]
    quiet_period: Option<u64>,

    /// Capture the current DOM immediately without waiting for stability
    #[arg(long = "render-now")]
    render_now: bool,

    /// Do not fetch or execute external <script src="..."> references
    #[arg(long = "no-external-scripts")]
    no_external_scripts: bool,

    /// User agent string or preset (firefox, chrome, safari, edge, curl) for HTTP requests
    #[arg(long = "user-agent")]
    user_agent: Option<String>,

    // --- Script Injection ---

    /// Inject a JavaScript file into the page before execution (can be specified multiple times)
    #[arg(long = "inject-script")]
    inject_scripts: Vec<String>,

    /// Inject an inline JavaScript snippet before execution (can be specified multiple times)
    #[arg(long = "inject-code")]
    inject_codes: Vec<String>,

    // --- Daemon Flags ---

    /// Start web2md in daemon mode
    #[arg(long = "daemon")]
    daemon: bool,

    /// Daemon HTTP listen port (default: 8765)
    #[arg(long = "daemon-port")]
    daemon_port: Option<u16>,

    /// Daemon Unix socket path (mutually exclusive with --daemon-port)
    #[arg(long = "daemon-socket")]
    daemon_socket: Option<String>,

    /// Fork daemon to background
    #[arg(long = "daemon-background")]
    daemon_background: bool,

    /// Log file path for daemon mode
    #[arg(long = "daemon-log-file")]
    daemon_log_file: Option<PathBuf>,

    /// Daemon URL for client commands (default: http://localhost:8765)
    #[arg(long = "daemon-url")]
    daemon_url: Option<String>,

    // --- Subcommands ---
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Enter daemon mode (alternative to --daemon flag)
    Daemon {
        /// HTTP listen port
        #[arg(short = 'p', long = "port")]
        port: Option<u16>,

        /// Unix socket path
        #[arg(short = 's', long = "socket")]
        socket: Option<String>,

        /// Fork to background
        #[arg(short = 'b', long = "background")]
        background: bool,

        /// Log file path
        #[arg(short = 'l', long = "log-file")]
        log_file: Option<PathBuf>,
    },
    /// Client commands for daemon interaction
    Client {
        #[command(subcommand)]
        client_command: ClientCommand,
    },
}

#[derive(Subcommand, Debug)]
enum ClientCommand {
    /// Fetch a new page by URL
    Fetch {
        /// URL to fetch
        url: String,
    },
    /// Get rendered HTML of a page
    Render {
        /// Page ID
        page_id: String,
    },
    /// Get Markdown output of a page
    Markdown {
        /// Page ID
        page_id: String,
    },
    /// Execute JavaScript in a page's context
    Eval {
        /// Page ID
        page_id: String,
        /// JavaScript expression/statement to execute
        script: String,
    },
    /// Simulate a click on an element
    Click {
        /// Page ID
        page_id: String,
        /// CSS selector for the element to click
        selector: String,
    },
    /// Fill an input field
    Fill {
        /// Page ID
        page_id: String,
        /// CSS selector for the input element
        selector: String,
        /// Value to fill
        value: String,
    },
    /// Close a page
    Close {
        /// Page ID
        page_id: String,
    },
    /// Check daemon health
    Health,
}

// ============================================================
// Daemon support (cargo feature `daemon`)
// ============================================================

/// Report that daemon mode was requested from a build without the feature.
#[cfg(not(feature = "daemon"))]
fn daemon_unavailable() -> ! {
    eprintln!(
        "error: daemon mode is not available in this build \
         (web2md was built without the `daemon` cargo feature)"
    );
    std::process::exit(2);
}

/// Handle the `daemon` / `client` subcommands. Returns `true` when handled.
#[cfg(feature = "daemon")]
async fn handle_subcommand(args: &Cli) -> Result<bool, Box<dyn std::error::Error>> {
    match &args.command {
        Some(Command::Daemon {
            port,
            socket,
            background,
            log_file,
        }) => {
            // Daemon subcommand
            let listen_port = port.or(args.daemon_port);
            let socket_path = socket.clone().or_else(|| args.daemon_socket.clone());
            let is_background = *background || args.daemon_background;

            if let Some(_log_path) = log_file.clone().or(args.daemon_log_file.clone()) {
                // Redirect logs to file (simplified)
                let _ = _log_path;
            }

            daemon::start_daemon(listen_port, socket_path, is_background).await?;
            return Ok(true);
        }
        Some(Command::Client { client_command }) => {
            let daemon_url = args
                .daemon_url
                .clone()
                .unwrap_or_else(|| "http://localhost:8765".to_string());

            match client_command {
                ClientCommand::Fetch { url } => {
                    let ua = args.user_agent.clone().as_deref().map(resolve_user_agent);
                    match daemon::client_fetch_page(&daemon_url, url, ua).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Render { page_id } => {
                    match daemon::client_render_page(&daemon_url, page_id).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Markdown { page_id } => {
                    match daemon::client_markdown_page(&daemon_url, page_id).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Eval { page_id, script } => {
                    match daemon::client_eval_js(&daemon_url, page_id, script).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Click { page_id, selector } => {
                    match daemon::client_click_element(&daemon_url, page_id, selector).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Fill {
                    page_id,
                    selector,
                    value,
                } => {
                    match daemon::client_fill_element(&daemon_url, page_id, selector, value).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Close { page_id } => {
                    match daemon::client_close_page(&daemon_url, page_id).await {
                        Ok(response) => println!("{}", response),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                ClientCommand::Health => match daemon::client_health(&daemon_url).await {
                    Ok(response) => println!("{}", response),
                    Err(e) => eprintln!("Error: {}", e),
                },
            }
            return Ok(true);
        }
        None => {
            // No subcommand, proceed with normal mode
        }
    }
    Ok(false)
}

/// Handle the `daemon` / `client` subcommands when the feature is disabled.
#[cfg(not(feature = "daemon"))]
async fn handle_subcommand(args: &Cli) -> Result<bool, Box<dyn std::error::Error>> {
    if args.command.is_some() {
        daemon_unavailable();
    }
    Ok(false)
}

/// Start the daemon when requested via flags. Returns `true` when started.
#[cfg(feature = "daemon")]
async fn start_daemon_if_requested(args: &Cli) -> Result<bool, Box<dyn std::error::Error>> {
    if args.daemon {
        daemon::start_daemon(
            args.daemon_port,
            args.daemon_socket.clone(),
            args.daemon_background,
        )
        .await?;
        return Ok(true);
    }
    Ok(false)
}

/// Start the daemon when requested via flags (feature disabled).
#[cfg(not(feature = "daemon"))]
async fn start_daemon_if_requested(args: &Cli) -> Result<bool, Box<dyn std::error::Error>> {
    if args.daemon {
        daemon_unavailable();
    }
    Ok(false)
}

// ============================================================
// Conversion configuration
// ============================================================

/// Translate CLI flags into the library's conversion configuration.
fn convert_config(args: &Cli) -> ConvertConfig {
    let config = ConvertConfig {
        enable_js: !args.disable_js,
        with_images: args.with_images,
        render_now: args.render_now,
        render_timeout: Duration::from_secs(args.render_timeout.unwrap_or(30)),
        quiet_period: Duration::from_millis(args.quiet_period.unwrap_or(100)),
        fetch_external_scripts: !args.no_external_scripts,
        inject_scripts: args.inject_scripts.clone(),
        inject_codes: args.inject_codes.clone(),
        user_agent: args.user_agent.as_deref().map(resolve_user_agent),
    };

    // A build without the `js` feature can only perform static conversion.
    #[cfg(not(feature = "js"))]
    let config = ConvertConfig {
        enable_js: false,
        ..config
    };

    config
}

// ============================================================
// Main
// ============================================================

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = Cli::parse();

    // Initialize logging
    if args.daemon || args.command.is_some() {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    }

    // --- Handle subcommands ---
    if handle_subcommand(&args).await? {
        return Ok(());
    }

    // --- Daemon mode (via flags) ---
    if start_daemon_if_requested(&args).await? {
        return Ok(());
    }

    // --- Simple mode: fetch URL and convert to Markdown ---

    let url = match &args.url {
        Some(u) => u.clone(),
        None => {
            eprintln!("Error: No URL provided. Run 'web2md --help' for usage.");
            std::process::exit(1);
        }
    };

    #[cfg(not(feature = "js"))]
    if !args.disable_js {
        eprintln!(
            "warning: JavaScript execution is not available in this build \
             (web2md was built without the `js` cargo feature); converting without JavaScript."
        );
    }

    let markdown = convert_url(&url, &convert_config(&args)).await?;

    // Output to file or stdout
    if let Some(output_path) = args.output {
        let mut file = File::create(&output_path)?;
        file.write_all(markdown.as_bytes())?;
    } else {
        println!("{}", markdown);
    }

    Ok(())
}

// actix-web provides the async runtime the daemon needs; without the
// `daemon` feature a plain tokio runtime is sufficient.
#[cfg(feature = "daemon")]
#[actix_web::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    run().await
}

#[cfg(not(feature = "daemon"))]
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    run().await
}
