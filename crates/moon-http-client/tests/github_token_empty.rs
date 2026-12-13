//! An empty `GITHUB_TOKEN` must not turn every GitHub release lookup into a failed login.
#![cfg(not(target_family = "wasm"))]

use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use moon_http_client::github::get_release_by_tag_name;
use moon_http_client::http::HeaderValue;
use moon_http_client::{AsyncBody, HttpClient, Request, Response, Url};

const RELEASE_JSON: &str = r#"{
    "tag_name": "v1.0.0",
    "prerelease": false,
    "assets": [],
    "tarball_url": "https://api.github.com/repos/owner/repo/tarball/v1.0.0",
    "zipball_url": "https://api.github.com/repos/owner/repo/zipball/v1.0.0"
}"#;

/// Records the `Authorization` header of the last request and answers like the GitHub API: a
/// request carrying an `Authorization` header with no credentials gets `401 Bad credentials`,
/// any other request gets the release.
struct RecordingGitHub {
    authorization: Arc<Mutex<Option<String>>>,
}

impl HttpClient for RecordingGitHub {
    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let authorization = req
            .headers()
            .get("Authorization")
            .map(|value| value.to_str().unwrap().to_owned());
        let rejected = authorization
            .as_deref()
            .is_some_and(|value| value.trim() == "Bearer");
        *self.authorization.lock().unwrap() = authorization;
        Box::pin(async move {
            Ok(if rejected {
                Response::builder()
                    .status(401)
                    .body(AsyncBody::from(r#"{"message":"Bad credentials"}"#))
                    .unwrap()
            } else {
                Response::builder()
                    .status(200)
                    .body(AsyncBody::from(RELEASE_JSON))
                    .unwrap()
            })
        })
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }
}

/// Catches `github.rs:fetch_github_api_body` treating a *present but empty* `GITHUB_TOKEN`
/// (exported empty, or a CI secret that is not configured) as a token and sending
/// `Authorization: Bearer ` with no credentials. RFC 6750 §2.1 requires at least one character of
/// token after `Bearer `, and the GitHub API answers such a request with `401 Bad credentials`
/// (checked against api.github.com: the same releases request returns 200 without the header and
/// 401 with `Authorization: Bearer `), so every release lookup fails where an unset variable works.
///
/// The expected request is the one an unset `GITHUB_TOKEN` produces: no `Authorization` header,
/// treating the empty value as unset the way `read_proxy_from_env` treats an empty proxy variable.
#[test]
fn empty_github_token_sends_no_authorization_header() {
    // SAFETY: this test binary runs this single test, so no other thread reads the environment.
    unsafe { std::env::set_var("GITHUB_TOKEN", "") };
    let authorization = Arc::new(Mutex::new(None));
    let http = Arc::new(RecordingGitHub {
        authorization: authorization.clone(),
    });

    let release =
        futures::executor::block_on(get_release_by_tag_name("owner/repo", "v1.0.0", http));

    assert_eq!(*authorization.lock().unwrap(), None);
    assert_eq!(release.expect("the release is fetched").tag_name, "v1.0.0");
}
