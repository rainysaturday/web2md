//! End-to-end tests for the public pluggable host resolver API.

#![cfg(feature = "js")]

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use web2md::js_engine::JsEngine;
use web2md::{clear_host_resolver, fetch_html, set_host_resolver, HostResolver};

static TEST_LOCK: Mutex<()> = Mutex::new(());

struct ResetResolver;

impl Drop for ResetResolver {
    fn drop(&mut self) {
        clear_host_resolver();
    }
}

#[derive(Default)]
struct LoopbackResolver {
    hosts: Mutex<Vec<String>>,
}

impl HostResolver for LoopbackResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        self.hosts
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(host.to_string());
        if host != "web2md.test" {
            return Err(format!("unexpected test host: {host}"));
        }
        Ok(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)])
    }
}

fn serve_one(body: &'static str) -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = [0_u8; 2048];
        let _ = stream.read(&mut request);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    (port, handle)
}

#[tokio::test]
async fn installed_resolver_covers_reqwest_and_javascript_fetch() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _reset = ResetResolver;
    let resolver = Arc::new(LoopbackResolver::default());
    set_host_resolver(resolver.clone());

    // reqwest is used by fetch_html for the document itself.
    let (port, server) = serve_one("reqwest resolver ok");
    let html = fetch_html(&format!("http://web2md.test:{port}/"), None)
        .await
        .expect("reqwest should use the installed resolver");
    assert_eq!(html, "reqwest resolver ok");
    server.join().unwrap();

    // The JavaScript engine uses ureq for __nativeFetch.
    let (port, server) = serve_one("ureq resolver ok");
    let mut engine = JsEngine::new(Duration::from_secs(5));
    let result = engine
        .eval_expression(&format!("__nativeFetch('http://web2md.test:{port}/')"))
        .expect("JavaScript native fetch should evaluate");
    assert!(
        result.starts_with("200|"),
        "ureq did not use the installed resolver: {result}"
    );
    server.join().unwrap();

    let hosts = resolver
        .hosts
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    assert_eq!(hosts.len(), 2, "both HTTP stacks should call the resolver");
    assert!(hosts.iter().all(|host| host == "web2md.test"));
}
