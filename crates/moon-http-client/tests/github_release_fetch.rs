//! Both GitHub release lookups must build the same request and report failures the same way.
#![cfg(not(target_family = "wasm"))]

use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use moon_http_client::github::{GithubRelease, get_release_by_tag_name, latest_github_release};
use moon_http_client::http::HeaderValue;
use moon_http_client::{AsyncBody, HttpClient, RedirectPolicy, Request, Response, Url};

/// What one request carried: its URI, its redirect policy and its `Authorization` header.
#[derive(Debug, Clone, PartialEq)]
struct SeenRequest {
    uri: String,
    redirect: Option<RedirectPolicy>,
    authorization: Option<String>,
}

/// Records every request and answers it with a fixed status and body, or with a transport error
/// when `status` is `None`.
struct ScriptedClient {
    status: Option<u16>,
    body: &'static str,
    seen: Arc<Mutex<Vec<SeenRequest>>>,
}

impl HttpClient for ScriptedClient {
    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        self.seen.lock().unwrap().push(SeenRequest {
            uri: req.uri().to_string(),
            redirect: req.extensions().get::<RedirectPolicy>().cloned(),
            authorization: req
                .headers()
                .get("Authorization")
                .map(|value| value.to_str().unwrap().to_owned()),
        });
        let status = self.status;
        let body = self.body;
        Box::pin(async move {
            match status {
                Some(status) => Ok(Response::builder()
                    .status(status)
                    .body(AsyncBody::from(body))
                    .unwrap()),
                None => Err(anyhow::anyhow!("connection refused")),
            }
        })
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }
}

/// Builds a client answering `status` (or a transport error for `None`) with `body`, plus the
/// shared log of the requests it saw.
fn scripted(
    status: Option<u16>,
    body: &'static str,
) -> (Arc<ScriptedClient>, Arc<Mutex<Vec<SeenRequest>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let client = Arc::new(ScriptedClient {
        status,
        body,
        seen: seen.clone(),
    });
    (client, seen)
}

/// Runs `latest_github_release` for `owner/repo` against a scripted response.
fn latest(
    status: Option<u16>,
    body: &'static str,
    require_assets: bool,
    pre_release: bool,
) -> (anyhow::Result<GithubRelease>, Vec<SeenRequest>) {
    let (client, seen) = scripted(status, body);
    let result = futures::executor::block_on(latest_github_release(
        "owner/repo",
        require_assets,
        pre_release,
        client,
    ));
    let seen = seen.lock().unwrap().clone();
    (result, seen)
}

/// Runs `get_release_by_tag_name` for `owner/repo` and tag `v1.0.0` against a scripted response.
fn by_tag(
    status: Option<u16>,
    body: &'static str,
) -> (anyhow::Result<GithubRelease>, Vec<SeenRequest>) {
    let (client, seen) = scripted(status, body);
    let result =
        futures::executor::block_on(get_release_by_tag_name("owner/repo", "v1.0.0", client));
    let seen = seen.lock().unwrap().clone();
    (result, seen)
}

/// The `Authorization` header both lookups attach: a bearer token when `GITHUB_TOKEN` is set.
fn expected_authorization() -> Option<String> {
    std::env::var("GITHUB_TOKEN")
        .ok()
        .map(|token| format!("Bearer {token}"))
}

const ONE_RELEASE: &str = r#"{
    "tag_name": "v1.0.0",
    "prerelease": false,
    "assets": [
        {"name": "a", "browser_download_url": "https://example.com/a", "digest": "sha256:aa11"},
        {"name": "b", "browser_download_url": "https://example.com/b", "digest": "bb22"},
        {"name": "c", "browser_download_url": "https://example.com/c", "digest": null}
    ],
    "tarball_url": "https://example.com/tarball",
    "zipball_url": "https://example.com/zipball"
}"#;

const RELEASE_LIST: &str = r#"[
    {
        "tag_name": "v3.0.0-rc1",
        "prerelease": true,
        "assets": [{"name": "rc", "browser_download_url": "https://example.com/rc", "digest": null}],
        "tarball_url": "https://example.com/t3",
        "zipball_url": "https://example.com/z3"
    },
    {
        "tag_name": "v2.0.0",
        "prerelease": false,
        "assets": [],
        "tarball_url": "https://example.com/t2",
        "zipball_url": "https://example.com/z2"
    },
    {
        "tag_name": "v1.0.0",
        "prerelease": false,
        "assets": [
            {"name": "a", "browser_download_url": "https://example.com/a", "digest": "sha256:aa11"},
            {"name": "b", "browser_download_url": "https://example.com/b", "digest": "bb22"},
            {"name": "c", "browser_download_url": "https://example.com/c", "digest": null}
        ],
        "tarball_url": "https://example.com/t1",
        "zipball_url": "https://example.com/z1"
    }
]"#;

/// Catches either lookup losing the redirect policy or the `GITHUB_TOKEN` bearer header, or asking
/// a different endpoint: GitHub answers a renamed repository with a redirect, and an
/// unauthenticated request runs into the 60-requests-an-hour anonymous rate limit.
///
/// The endpoints are the GitHub REST API's documented `GET /repos/{owner}/{repo}/releases` and
/// `GET /repos/{owner}/{repo}/releases/tags/{tag}`.
#[test]
fn both_lookups_send_the_same_request_shape() {
    let (_, latest_seen) = latest(Some(200), "[]", false, false);
    let (_, tag_seen) = by_tag(Some(200), ONE_RELEASE);

    assert_eq!(
        latest_seen,
        vec![SeenRequest {
            uri: "https://api.github.com/repos/owner/repo/releases".into(),
            redirect: Some(RedirectPolicy::FollowAll),
            authorization: expected_authorization(),
        }]
    );
    assert_eq!(
        tag_seen,
        vec![SeenRequest {
            uri: "https://api.github.com/repos/owner/repo/releases/tags/v1.0.0".into(),
            redirect: Some(RedirectPolicy::FollowAll),
            authorization: expected_authorization(),
        }]
    );
}

/// Catches either lookup dropping the 4xx check, or the body from its message, so a missing
/// repository (HTTP 404) surfaces as a confusing JSON error instead of GitHub's own explanation.
#[test]
fn both_lookups_report_a_client_error_with_its_body() {
    let body = r#"{"message":"Not Found"}"#;
    let expected = r#"status error 404, response: "{\"message\":\"Not Found\"}""#;

    let (latest_result, _) = latest(Some(404), body, false, false);
    let (tag_result, _) = by_tag(Some(404), body);

    assert_eq!(latest_result.unwrap_err().to_string(), expected);
    assert_eq!(tag_result.unwrap_err().to_string(), expected);
}

/// Catches either lookup treating a 5xx as a client error or no longer naming what it failed to
/// deserialize: a server error is not a 4xx (RFC 9110 section 15.6), so its body reaches the JSON
/// parser, and each lookup names its own failure.
#[test]
fn both_lookups_report_an_unparsable_body_by_name() {
    let (latest_result, _) = latest(Some(500), "<html>oops</html>", false, false);
    let (tag_result, _) = by_tag(Some(500), "<html>oops</html>");

    let latest_error = latest_result.unwrap_err().to_string();
    let tag_error = tag_result.unwrap_err().to_string();
    assert!(
        latest_error.starts_with("error deserializing latest release: "),
        "{latest_error}"
    );
    assert!(
        tag_error.starts_with("error deserializing GitHub release: "),
        "{tag_error}"
    );
}

/// Catches either lookup losing the context on a failed send, so a network failure reaches the
/// caller as a bare transport error with no word of what was being fetched.
#[test]
fn both_lookups_name_a_failed_send() {
    let (latest_result, _) = latest(None, "", false, false);
    let (tag_result, _) = by_tag(None, "");

    assert_eq!(
        latest_result.unwrap_err().to_string(),
        "error fetching latest release"
    );
    assert_eq!(
        tag_result.unwrap_err().to_string(),
        "error fetching latest release"
    );
}

/// Catches either lookup stripping a digest it should leave alone, or leaving the `sha256:` prefix
/// on: the download functions in `github_download.rs` compare against a bare lowercase hex digest.
/// The GitHub REST API documents the digest as `sha256:` followed by the hex hash.
#[test]
fn both_lookups_strip_only_the_sha256_prefix() {
    let (latest_result, _) = latest(Some(200), RELEASE_LIST, true, false);
    let (tag_result, _) = by_tag(Some(200), ONE_RELEASE);

    for release in [latest_result.unwrap(), tag_result.unwrap()] {
        let digests: Vec<Option<&str>> = release
            .assets
            .iter()
            .map(|asset| asset.digest.as_deref())
            .collect();
        assert_eq!(digests, vec![Some("aa11"), Some("bb22"), None]);
    }
}

/// Catches `latest_github_release` picking a release by the wrong rule: the first release in the
/// API's newest-first list whose pre-release flag matches, skipping asset-less ones only when
/// assets are required, and an error when none qualifies.
#[test]
fn latest_release_picks_the_first_matching_release() {
    let tag = |require_assets, pre_release| {
        latest(Some(200), RELEASE_LIST, require_assets, pre_release)
            .0
            .map(|release| release.tag_name)
    };

    assert_eq!(tag(true, false).unwrap(), "v1.0.0");
    assert_eq!(tag(false, false).unwrap(), "v2.0.0");
    assert_eq!(tag(true, true).unwrap(), "v3.0.0-rc1");

    let (none, _) = latest(Some(200), "[]", false, false);
    assert_eq!(none.unwrap_err().to_string(), "finding a prerelease");
}
