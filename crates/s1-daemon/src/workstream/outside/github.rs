use s1_protocol::model::Timestamp;
use s1_protocol::workstream::watch::WatchBlock;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::forge::{Error, Forge, GitHubHost, Priority, RestRequest};

const PULLS: &str = "100";
const FEW: &str = "20";
const STARS: u32 = 20;

pub(super) struct GitHub<'a> {
    pub forge: &'a Forge,
    pub host: GitHubHost,
}

pub(super) fn block(error: Error) -> WatchBlock {
    match error {
        Error::CliMissing | Error::CliUnauthenticated | Error::Authentication => WatchBlock::SignIn,
        Error::Forbidden
        | Error::NotFound
        | Error::RateLimited { .. }
        | Error::Invalid
        | Error::IssueStatusesUnavailable
        | Error::Unreachable => WatchBlock::Unavailable,
    }
}

fn millis(time: &str) -> Option<Timestamp> {
    Some(time.parse::<jiff::Timestamp>().ok()?.as_millisecond())
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct About {
    pub full_name: String,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    license: Option<License>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub stargazers_count: u64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub default_branch: String,
}

#[derive(Clone, Debug, Deserialize)]
struct License {
    spdx_id: Option<String>,
}

impl About {
    pub(super) fn license(&self) -> Option<String> {
        self.license
            .as_ref()?
            .spdx_id
            .clone()
            .filter(|id| id != "NOASSERTION")
    }

    pub(super) fn news(&self) -> Option<News> {
        Some(News {
            title: format!(
                "{}: {}",
                self.full_name,
                self.description.as_deref().unwrap_or_default()
            ),
            url: format!("https://github.com/{}", self.full_name),
            text: format!("A new repository with {} stars.", self.stargazers_count),
            version: None,
            at: millis(self.created_at.as_deref()?)?,
        })
    }
}

#[derive(Deserialize)]
struct Found {
    items: Vec<About>,
}

#[derive(Deserialize)]
struct Person {
    login: String,
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Deserialize)]
struct RawChange {
    title: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    user: Option<Person>,
    #[serde(default)]
    author_association: String,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    merged_at: Option<String>,
    #[serde(default)]
    closed_at: Option<String>,
    #[serde(default)]
    state: String,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    workflow_id: u64,
    name: Option<String>,
    html_url: String,
    conclusion: Option<String>,
    #[serde(default)]
    display_title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct News {
    pub title: String,
    pub url: String,
    pub text: String,
    pub version: Option<String>,
    pub at: Timestamp,
}

pub(super) struct Issue {
    pub title: String,
    pub url: String,
    pub text: String,
    pub closed_at: Option<Timestamp>,
}

fn news(raw: RawChange, at: Option<&str>) -> Option<News> {
    Some(News {
        at: millis(at?)?,
        title: raw.title,
        url: raw.html_url,
        text: raw.body.unwrap_or_default(),
        version: None,
    })
}

fn release(raw: RawRelease) -> Option<News> {
    if raw.draft || raw.prerelease {
        return None;
    }
    let name = raw
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| raw.tag_name.clone());
    Some(News {
        at: millis(raw.published_at.as_deref()?)?,
        title: name,
        url: raw.html_url,
        text: raw.body.unwrap_or_default(),
        version: Some(raw.tag_name),
    })
}

fn from_outside(raw: &RawChange, viewer: &str) -> bool {
    raw.user
        .as_ref()
        .is_some_and(|user| user.kind != "Bot" && !user.login.eq_ignore_ascii_case(viewer))
        && !matches!(
            raw.author_association.as_str(),
            "OWNER" | "MEMBER" | "COLLABORATOR"
        )
}

fn broken(runs: Vec<Run>) -> Option<News> {
    let mut seen = Vec::new();
    runs.into_iter()
        .filter(|run| {
            let first = !seen.contains(&run.workflow_id);
            seen.push(run.workflow_id);
            first
        })
        .find(|run| {
            matches!(
                run.conclusion.as_deref(),
                Some("failure" | "timed_out" | "startup_failure")
            )
        })
        .map(|run| News {
            title: run.name.unwrap_or_else(|| "Checks".into()),
            url: run.html_url,
            text: run.display_title,
            version: None,
            at: 0,
        })
}

impl GitHub<'_> {
    async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        let body = self
            .forge
            .rest(
                &self.host,
                RestRequest {
                    query,
                    priority: Priority::Background,
                    ..RestRequest::get(path)
                },
            )
            .await?;
        serde_json::from_slice(&body).map_err(|_| Error::Invalid)
    }

    async fn of<T: DeserializeOwned>(
        &self,
        repository: &str,
        rest: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        let (owner, name) = repository.split_once('/').ok_or(Error::Invalid)?;
        let path = [&["repos", owner, name], rest].concat();
        self.get(&path, query).await
    }

    pub async fn viewer(&self) -> Result<String, Error> {
        Ok(self.get::<Person>(&["user"], &[]).await?.login)
    }

    pub async fn about(&self, repository: &str) -> Result<About, Error> {
        self.of(repository, &[], &[]).await
    }

    pub async fn about_owned(&self, repository: String) -> Result<About, Error> {
        self.about(&repository).await
    }

    pub async fn newcomers(&self, topic: &str, since: &str) -> Result<Vec<About>, Error> {
        self.find(&format!(
            "topic:{topic} archived:false fork:false created:>{since} stars:>{STARS}"
        ))
        .await
    }

    pub async fn search(&self, topic: &str) -> Result<Vec<About>, Error> {
        self.find(&format!("topic:{topic} archived:false fork:false"))
            .await
    }

    async fn find(&self, query: &str) -> Result<Vec<About>, Error> {
        let found: Found = self
            .get(
                &["search", "repositories"],
                &[("q", query), ("sort", "stars"), ("per_page", FEW)],
            )
            .await?;
        Ok(found.items)
    }

    pub async fn merged(&self, repository: &str, since: Timestamp) -> Result<Vec<News>, Error> {
        let query = [
            ("state", "closed"),
            ("sort", "updated"),
            ("direction", "desc"),
            ("per_page", PULLS),
        ];
        let pulls: Vec<RawChange> = self.of(repository, &["pulls"], &query).await?;
        Ok(pulls
            .into_iter()
            .filter_map(|mut pull| {
                let at = pull.merged_at.take();
                news(pull, at.as_deref())
            })
            .filter(|news| news.at > since)
            .collect())
    }

    pub async fn releases(&self, repository: &str) -> Result<Vec<News>, Error> {
        let releases: Vec<RawRelease> = self
            .of(repository, &["releases"], &[("per_page", FEW)])
            .await?;
        Ok(releases.into_iter().filter_map(release).collect())
    }

    pub async fn opened_by_others(
        &self,
        repository: &str,
        viewer: &str,
        since: Timestamp,
    ) -> Result<Vec<News>, Error> {
        let query = [
            ("state", "open"),
            ("sort", "created"),
            ("direction", "desc"),
            ("per_page", FEW),
        ];
        let opened: Vec<RawChange> = self.of(repository, &["issues"], &query).await?;
        Ok(opened
            .into_iter()
            .filter(|raw| from_outside(raw, viewer))
            .filter_map(|mut raw| {
                let at = raw.created_at.take();
                news(raw, at.as_deref())
            })
            .filter(|news| news.at > since)
            .collect())
    }

    pub async fn failing_checks(
        &self,
        repository: &str,
        branch: &str,
    ) -> Result<Option<News>, Error> {
        let query = [
            ("branch", branch),
            ("event", "push"),
            ("status", "completed"),
            ("per_page", FEW),
        ];
        let runs: Runs = self.of(repository, &["actions", "runs"], &query).await?;
        Ok(broken(runs.workflow_runs))
    }

    pub async fn issue(&self, repository: &str, number: u64) -> Result<Issue, Error> {
        let raw: RawChange = self
            .of(repository, &["issues", &number.to_string()], &[])
            .await?;
        let closed = raw.state == "closed";
        Ok(Issue {
            closed_at: raw.closed_at.as_deref().and_then(millis).filter(|_| closed),
            title: raw.title,
            url: raw.html_url,
            text: raw.body.unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(workflow_id: u64, conclusion: &str) -> Run {
        Run {
            workflow_id,
            name: Some(format!("Flow {workflow_id}")),
            html_url: "https://github.com/a/b/actions/runs/1".into(),
            conclusion: Some(conclusion.into()),
            display_title: "Change".into(),
        }
    }

    #[test]
    fn only_the_newest_run_of_each_workflow_counts() {
        assert_eq!(broken(vec![run(1, "success"), run(1, "failure")]), None);
        let broken = broken(vec![run(1, "success"), run(2, "failure")]).unwrap();
        assert_eq!(broken.title, "Flow 2");
    }

    #[test]
    fn people_of_the_repository_and_bots_are_not_outside() {
        let raw = |login: &str, kind: &str, role: &str| -> RawChange {
            serde_json::from_value(serde_json::json!({
                "title": "t", "html_url": "u", "author_association": role,
                "user": { "login": login, "type": kind }
            }))
            .unwrap()
        };
        for (login, kind, role, outside) in [
            ("someone", "User", "NONE", true),
            ("someone", "User", "CONTRIBUTOR", true),
            ("me", "User", "NONE", false),
            ("mate", "User", "MEMBER", false),
            ("renovate[bot]", "Bot", "NONE", false),
        ] {
            assert_eq!(
                from_outside(&raw(login, kind, role), "Me"),
                outside,
                "{login}"
            );
        }
    }

    #[test]
    fn a_release_needs_a_date_and_must_be_final() {
        let raw = |value: serde_json::Value| -> RawRelease {
            let mut base = serde_json::json!({
                "tag_name": "v1.2.0", "html_url": "u", "published_at": "2026-12-30T01:00:00Z"
            });
            base.as_object_mut()
                .unwrap()
                .extend(value.as_object().unwrap().clone());
            serde_json::from_value(base).unwrap()
        };
        assert_eq!(
            release(raw(serde_json::json!({ "name": "" })))
                .unwrap()
                .title,
            "v1.2.0"
        );
        assert!(release(raw(serde_json::json!({ "prerelease": true }))).is_none());
        assert!(release(raw(serde_json::json!({ "published_at": null }))).is_none());
    }
}
