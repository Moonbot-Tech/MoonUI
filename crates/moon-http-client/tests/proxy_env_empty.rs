//! An empty proxy variable must not hide the proxy a later variable configures.

/// Catches `http_client.rs:read_proxy_from_env` stopping at the first proxy variable that is
/// *present*, even when its value is empty, so `ALL_PROXY=` (exported empty, a common way to
/// "unset" it in a shell profile or a container) hides `HTTPS_PROXY=http://proxy.example:3128`
/// and the function reports no proxy at all.
///
/// curl, whose `ALL_PROXY` / `HTTPS_PROXY` / `HTTP_PROXY` conventions these variables follow,
/// reads them through `curl_getenv`, which returns NULL for an empty value: an empty variable is
/// treated exactly like an unset one. With `ALL_PROXY` unset this function already returns the
/// `HTTPS_PROXY` URL, so the expected value is that same URL.
#[test]
fn empty_proxy_env_value_does_not_hide_the_next_one() {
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
    unsafe {
        std::env::set_var("ALL_PROXY", "");
        std::env::set_var("HTTPS_PROXY", "http://proxy.example:3128");
    }

    let proxy = moon_http_client::read_proxy_from_env();

    assert_eq!(
        proxy.as_ref().and_then(|url| url.host_str()),
        Some("proxy.example")
    );
    assert_eq!(
        proxy.as_ref().and_then(|url| url.port_or_known_default()),
        Some(3128)
    );
}
