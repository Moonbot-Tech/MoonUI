//! A proxy passed to the client constructor must not be replaced by one from the environment.

use std::sync::Arc;

use moon_http_client::{BlockedHttpClient, HttpClient, HttpClientWithProxy};

/// Returns the host and port of the proxy a client built with the proxy argument `value` reports.
fn proxy_for(value: &str) -> Option<(String, Option<u16>)> {
    let client =
        HttpClientWithProxy::new(Arc::new(BlockedHttpClient::new()), Some(value.to_string()));
    let url = client.proxy()?;
    Some((url.host_str()?.to_string(), url.port_or_known_default()))
}

/// Catches `http_client.rs:HttpClientWithProxy::new` dropping a scheme-less IP proxy such as
/// `127.0.0.1:3128`, which `Url::parse` rejects because a scheme cannot start with a digit, and
/// using the environment's proxy instead, so traffic leaves through a proxy nobody asked for.
///
/// curl documents a proxy string as `[protocol://]host[:port]`, HTTP when no scheme is given. An
/// empty argument names no proxy, so it still takes the environment's.
#[test]
fn ip_proxy_argument_is_not_replaced_by_the_environment() {
    for var in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        // SAFETY: this test binary runs this single test, so no other thread reads the environment.
        unsafe { std::env::remove_var(var) };
    }
    // SAFETY: as above.
    unsafe { std::env::set_var("HTTPS_PROXY", "http://env.example:9999") };

    assert_eq!(
        proxy_for("127.0.0.1:3128"),
        Some(("127.0.0.1".to_string(), Some(3128)))
    );
    assert_eq!(proxy_for(""), Some(("env.example".to_string(), Some(9999))));
}
