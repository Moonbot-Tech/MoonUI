//! A proxy passed to the client constructor must keep the host and port the user wrote.

use std::sync::Arc;

use moon_http_client::{BlockedHttpClient, HttpClient, HttpClientWithProxy};

/// Catches `http_client.rs:HttpClientWithProxy::new` parsing a scheme-less proxy argument such as
/// `proxy.example:3128` as a URL whose *scheme* is `proxy.example` and which has no host, so
/// `HttpClient::proxy()` reports a proxy URL nobody can connect to.
///
/// curl documents a proxy string as `[protocol://]host[:port]` and treats a value with no scheme
/// as an HTTP proxy; `read_proxy_from_env` already reads the same value that way.
#[test]
fn schemeless_proxy_argument_is_an_http_proxy() {
    let client = HttpClientWithProxy::new(
        Arc::new(BlockedHttpClient::new()),
        Some("proxy.example:3128".to_string()),
    );

    let proxy = client.proxy().expect("a proxy is configured");

    assert_eq!(proxy.scheme(), "http");
    assert_eq!(proxy.host_str(), Some("proxy.example"));
    assert_eq!(proxy.port_or_known_default(), Some(3128));
}
