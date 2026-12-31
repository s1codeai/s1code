use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use http::{Request, Uri};
use http_body_util::Full;
use hyper::body::Bytes;
use s1_protocol::pull_request::GitStatusPullRequest;
use serde::{Deserialize, Serialize};

use super::sandbox::{REQUIRED, git_status, head_sha, sandbox_repo};
use super::{DriverEvent, Stop, Turn};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Open,
    CiFail,
    CiPass,
    Review,
    Issue,
    Merge,
}

impl Action {
    pub(super) fn from_prompt(prompt: &str) -> Option<Self> {
        match prompt.trim() {
            "/pr" => Some(Self::Open),
            "/ci fail" => Some(Self::CiFail),
            "/ci pass" => Some(Self::CiPass),
            "/review" => Some(Self::Review),
            "/issue" => Some(Self::Issue),
            "/merge" => Some(Self::Merge),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Open => "Open fixture pull request",
            Self::CiFail => "Fail fixture check",
            Self::CiPass => "Pass fixture check",
            Self::Review => "Post fixture review",
            Self::Issue => "Find fixture issue",
            Self::Merge => "gh pr merge",
        }
    }
}

pub(super) fn origin(value: &str) -> Option<SocketAddr> {
    let uri = value.parse::<Uri>().ok()?;
    if uri.scheme_str() != Some("http") || uri.path() != "/" || uri.query().is_some() {
        return None;
    }
    let address = uri.authority()?.as_str().parse::<SocketAddr>().ok()?;
    (address.ip().is_loopback() && address.port() != 0).then_some(address)
}

#[derive(Serialize)]
struct Scenario<'a> {
    action: Action,
    seed: bool,
    head: &'a str,
    head_sha: &'a str,
    base: &'static str,
    title: &'static str,
}

#[derive(Deserialize)]
struct FixtureReply {
    pull: Option<Box<GitStatusPullRequest>>,
    issue: Option<Issue>,
}

#[derive(Deserialize)]
struct Issue {
    url: String,
}

async fn run(address: SocketAddr, scenario: &Scenario<'_>) -> io::Result<FixtureReply> {
    let authority = address.to_string();
    let request = Request::post("/_s1/scenario")
        .header("host", &authority)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(serde_json::to_vec(scenario)?)))
        .map_err(io::Error::other)?;
    tokio::time::timeout(Duration::from_secs(5), async {
        let response = crate::http::send(&authority, request).await?;
        if !response.status().is_success() {
            return Err(io::Error::other(format!(
                "The GitHub fixture returned HTTP {}.",
                response.status().as_u16(),
            )));
        }
        serde_json::from_slice(&crate::http::body(response).await?).map_err(io::Error::other)
    })
    .await?
}

impl Turn<'_> {
    pub(super) async fn github(&mut self, action: Action, seed: bool) -> Result<(), Stop> {
        if sandbox_repo(self.cwd).await.is_none() {
            return self.message(REQUIRED).await;
        }
        let Some(address) = self.github_fixture else {
            return self
                .message("Set S1_FAKE_GITHUB_URL to the running GitHub fixture.")
                .await;
        };
        let Some(mut status) = git_status(self.cwd).await else {
            return self.message("Could not read the Git sandbox status.").await;
        };
        let Some(head) = status.branch.as_deref() else {
            return self
                .message("Switch the sandbox to a branch before running this scenario.")
                .await;
        };
        let outcome = async {
            let head_sha = head_sha(self.cwd).await?;
            run(
                address,
                &Scenario {
                    action,
                    seed,
                    head,
                    head_sha: &head_sha,
                    base: "main",
                    title: "Repair the parser",
                },
            )
            .await
        }
        .await;
        let cwd = self.cwd.display().to_string();
        match outcome {
            Ok(reply) => {
                let output = match (&reply.issue, &reply.pull) {
                    (Some(issue), _) => issue.url.as_str(),
                    (None, Some(pull)) => pull.url.as_str(),
                    (None, None) => {
                        return self
                            .command(
                                &cwd,
                                action.label(),
                                "The fixture returned no pull request.",
                                1,
                            )
                            .await;
                    }
                };
                self.command(&cwd, action.label(), output, 0).await?;
                if let Some(issue) = reply.issue {
                    return self
                        .mcp_call("link_issue", serde_json::json!({ "url": issue.url }))
                        .await;
                }
                status.pr = reply.pull;
                self.emit(DriverEvent::GitStatus(Some(status)));
                Ok(())
            }
            Err(error) => {
                self.command(&cwd, action.label(), &error.to_string(), 1)
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::origin;

    #[test]
    fn fixture_origin_accepts_only_absolute_loopback_http_addresses() {
        assert!(origin("http://127.0.0.1:1234").is_some());
        assert!(origin("http://[::1]:1234").is_some());
        for url in [
            "https://127.0.0.1:1234",
            "http://localhost:1234",
            "http://192.0.2.1:1234",
            "http://127.0.0.1:0",
            "http://127.0.0.1:1234/path",
            "http://127.0.0.1:1234/?query",
            "http://credential@127.0.0.1:1234",
        ] {
            assert!(origin(url).is_none(), "{url}");
        }
    }
}
