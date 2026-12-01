//! Zed Cloud URLs must map every known Zed base URL to the same cloud host, with or without query.

use std::sync::Arc;

use moon_http_client::{BlockedHttpClient, HttpClientWithUrl};

/// Builds a client whose base URL is `base_url`; it never sends a request.
fn client_with_base(base_url: &str) -> HttpClientWithUrl {
    HttpClientWithUrl::new(Arc::new(BlockedHttpClient::new()), base_url, None)
}

/// Each known Zed base URL and the cloud host both builders must resolve it to; an unknown base
/// URL is used as the cloud host unchanged.
const CLOUD_HOSTS: &[(&str, &str)] = &[
    ("https://zed.dev", "https://cloud.zed.dev"),
    ("https://staging.zed.dev", "https://cloud.zed.dev"),
    ("http://localhost:3000", "http://localhost:8787"),
    ("https://self-hosted.example", "https://self-hosted.example"),
];

/// Catches `build_zed_cloud_url` and `build_zed_cloud_url_with_query` drifting apart in how they
/// map a base URL to its cloud host — say, staging resolving to an `llm-staging` host for one of
/// them — so the same client would reach two different servers depending on whether the request
/// carries query parameters. The expected hosts are the base-URL table both builders spell out.
#[test]
fn cloud_url_builders_share_one_base_url_mapping() {
    for (base_url, cloud_host) in CLOUD_HOSTS {
        let client = client_with_base(base_url);

        let plain = client
            .build_zed_cloud_url("/client/users/me")
            .expect("plain cloud URL parses");
        assert_eq!(plain.as_str(), format!("{cloud_host}/client/users/me"));

        let with_query = client
            .build_zed_cloud_url_with_query("/client/users/me", [("a", "1"), ("b", "x y")])
            .expect("cloud URL with query parses");
        assert_eq!(
            with_query.as_str(),
            format!("{cloud_host}/client/users/me?a=1&b=x+y")
        );
    }
}

/// Catches the query builder dropping its `?` when the serialized query is empty, which would
/// change the URL a caller signs or caches. `serde_urlencoded` serializes an empty sequence to an
/// empty string, and the builder appends `?` followed by that string.
#[test]
fn cloud_url_with_empty_query_keeps_its_separator() {
    let client = client_with_base("https://zed.dev");
    let empty: [(&str, &str); 0] = [];

    let url = client
        .build_zed_cloud_url_with_query("/x", empty)
        .expect("cloud URL with empty query parses");

    assert_eq!(url.as_str(), "https://cloud.zed.dev/x?");
}
