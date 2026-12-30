//! Pluggable host-name resolution.
//!
//! By default, web2md uses the HTTP clients' normal system resolver. Applications
//! can install a process-wide [`HostResolver`] with [`set_host_resolver`] to use
//! a different mechanism, such as Android's `java.net.InetAddress` resolver.
//!
//! The installed resolver is used by every web2md HTTP client created afterwards:
//!
//! * `reqwest` for page downloads and external scripts;
//! * `ureq` for the JavaScript engine's native `fetch` (with the `js` feature).
//!
//! Call [`clear_host_resolver`] to restore the default behaviour. Existing
//! clients keep the resolver they were built with; JavaScript requests look up
//! the current agent when they are made.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, RwLock};

/// A synchronous host-name resolver.
///
/// Implementations must be safe to call from multiple threads. `port` is the
/// port that will be used for the connection, or `0` when the HTTP client will
/// fill it in later (as `reqwest` does). Returned addresses should use that
/// port; a port of `0` is also accepted by `reqwest`.
///
/// The resolver is called on a blocking thread, never on an async executor
/// thread. This is important for JNI resolvers, which may need to attach the
/// current thread to a Java VM.
pub trait HostResolver: Send + Sync + 'static {
    /// Resolve `host` into socket addresses.
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String>;
}

struct ResolverState {
    resolver: Arc<dyn HostResolver>,
    #[cfg(feature = "js")]
    ureq_agent: ureq::Agent,
}

static RESOLVER: RwLock<Option<ResolverState>> = RwLock::new(None);

/// Install `resolver` as the process-wide host resolver.
///
/// This replaces any previously installed resolver. Call this before starting
/// conversions if you want all subsequently created HTTP clients to use it.
/// The default system resolver is used when no resolver is installed.
pub fn set_host_resolver(resolver: Arc<dyn HostResolver>) {
    #[cfg(feature = "js")]
    let ureq_agent = ureq::Agent::with_parts(
        ureq::config::Config::default(),
        ureq::unversioned::transport::DefaultConnector::new(),
        UreqResolver {
            resolver: Arc::clone(&resolver),
        },
    );

    let state = ResolverState {
        resolver,
        #[cfg(feature = "js")]
        ureq_agent,
    };
    *RESOLVER.write().unwrap_or_else(|error| error.into_inner()) = Some(state);
}

/// Remove the installed resolver and restore the HTTP clients' defaults.
pub fn clear_host_resolver() {
    *RESOLVER.write().unwrap_or_else(|error| error.into_inner()) = None;
}

fn installed_resolver() -> Option<Arc<dyn HostResolver>> {
    RESOLVER
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .map(|state| Arc::clone(&state.resolver))
}

#[cfg(feature = "js")]
fn installed_ureq_agent() -> Option<ureq::Agent> {
    RESOLVER
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .map(|state| state.ureq_agent.clone())
}

/// Build a `reqwest` client builder with the installed resolver, if any.
pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    match installed_resolver() {
        Some(resolver) => builder.dns_resolver(Arc::new(ReqwestResolver { resolver })),
        None => builder,
    }
}

/// Build a `ureq` agent with the installed resolver, if any.
#[cfg(feature = "js")]
pub(crate) fn ureq_agent() -> Option<ureq::Agent> {
    installed_ureq_agent()
}

/// Resolve an IP literal without calling the custom resolver, or delegate a
/// host name to the installed resolver.
fn resolve_with(
    resolver: &Arc<dyn HostResolver>,
    host: &str,
    port: u16,
) -> Result<Vec<SocketAddr>, String> {
    // `http::Uri` includes brackets around IPv6 literals. They are not part of
    // an `IpAddr`, and Android's InetAddress API does not need them either.
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    resolver.resolve(host, port)
}

type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;

fn io_error(message: String) -> BoxError {
    Box::new(std::io::Error::new(std::io::ErrorKind::Other, message))
}

struct ReqwestResolver {
    resolver: Arc<dyn HostResolver>,
}

async fn resolve_reqwest(
    resolver: Arc<dyn HostResolver>,
    host: String,
) -> Result<reqwest::dns::Addrs, BoxError> {
    // HostResolver is synchronous. Keep blocking DNS/JNI work off Tokio's
    // async worker threads, just as reqwest's built-in resolver does.
    let lookup_host = host.clone();
    let addresses = tokio::task::spawn_blocking(move || resolve_with(&resolver, &lookup_host, 0))
        .await
        .map_err(|error| Box::new(error) as BoxError)?
        .map_err(io_error)?;
    if addresses.is_empty() {
        return Err(io_error(format!(
            "DNS resolver returned no addresses for {host}"
        )));
    }
    Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
}

impl reqwest::dns::Resolve for ReqwestResolver {
    fn resolve(&self, name: hyper::client::connect::dns::Name) -> reqwest::dns::Resolving {
        let resolver = Arc::clone(&self.resolver);
        let host = name.as_str().to_string();
        Box::pin(resolve_reqwest(resolver, host))
    }
}

#[cfg(feature = "js")]
mod ureq_support {
    use super::{resolve_with, HostResolver};
    use std::fmt;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::sync::Arc;
    use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver as UreqResolverTrait};
    use ureq::unversioned::transport::NextTimeout;

    pub(super) struct UreqResolver {
        pub(super) resolver: Arc<dyn HostResolver>,
    }

    impl fmt::Debug for UreqResolver {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.debug_struct("UreqResolver").finish()
        }
    }

    impl UreqResolverTrait for UreqResolver {
        fn resolve(
            &self,
            uri: &ureq::http::Uri,
            config: &ureq::config::Config,
            timeout: NextTimeout,
        ) -> Result<ResolvedSocketAddrs, ureq::Error> {
            let host = uri
                .host()
                .ok_or_else(|| ureq::Error::BadUri("URI has no host".to_string()))?;
            let port = uri.port_u16().or_else(|| match uri.scheme_str() {
                Some("http") => Some(80),
                Some("https") => Some(443),
                _ => None,
            });
            let port =
                port.ok_or_else(|| ureq::Error::BadUri(format!("URI has no known port: {uri}")))?;
            let host = host.to_string();
            let resolver = Arc::clone(&self.resolver);

            let resolved = if timeout.after.is_not_happening() {
                resolve_with(&resolver, &host, port)
            } else {
                // Match ureq's default resolver: a timeout must be able to
                // interrupt a blocking resolver, including a JNI callback.
                let (sender, receiver) = mpsc::sync_channel(1);
                let lookup_host = host.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(resolve_with(&resolver, &lookup_host, port));
                });
                match receiver.recv_timeout(*timeout.after) {
                    Ok(result) => result,
                    Err(RecvTimeoutError::Timeout) => {
                        return Err(ureq::Error::Timeout(timeout.reason));
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(ureq::Error::HostNotFound);
                    }
                }
            };

            let addresses = resolved.map_err(|message| {
                log::debug!("host resolution failed for {host}: {message}");
                ureq::Error::HostNotFound
            })?;
            let mut result = self.empty();
            for address in config
                .ip_family()
                .keep_wanted(addresses.into_iter())
                .take(16)
            {
                result.push(address);
            }
            if result.is_empty() {
                Err(ureq::Error::HostNotFound)
            } else {
                Ok(result)
            }
        }
    }
}

#[cfg(feature = "js")]
use ureq_support::UreqResolver;

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddrV4};

    struct Loopback;

    impl HostResolver for Loopback {
        fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
            assert_eq!(host, "web2md.test");
            Ok(vec![SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::LOCALHOST,
                port,
            ))])
        }
    }

    #[test]
    fn ip_literals_bypass_the_custom_resolver() {
        let resolver: Arc<dyn HostResolver> = Arc::new(Loopback);
        let addresses = resolve_with(&resolver, "127.0.0.1", 8080).unwrap();
        assert_eq!(addresses[0].port(), 8080);
        let addresses = resolve_with(&resolver, "[::1]", 8080).unwrap();
        assert!(addresses[0].is_ipv6());
    }

    #[tokio::test]
    async fn reqwest_adapter_delegates_to_the_host_resolver() {
        let resolver: Arc<dyn HostResolver> = Arc::new(Loopback);
        let addresses = resolve_reqwest(resolver, "web2md.test".to_string())
            .await
            .unwrap();
        assert_eq!(addresses.count(), 1);
    }
}
