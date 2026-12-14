use std::collections::BTreeMap;
use std::num::NonZeroU32;

use reqwest::{Method, Url};
use s1_protocol::pull_request::tools::{CheckLog, RerunCheck};
use serde::Deserialize;

use super::{
    Error, Forge, Priority, PullRequestCheck, PullRequestCheckStatus, Repository, RestRequest,
};

const NOT_A_JOB: &str = "This check is not a GitHub Actions job.";
const MAX_LOG_TAIL: usize = 32_000;

#[derive(Deserialize)]
struct Job {
    id: u64,
    run_id: u64,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct JobPage {
    total_count: usize,
    jobs: Vec<Job>,
}

impl crate::engine::Engine {
    pub(crate) async fn pull_request_check_logs(
        &self,
        input: s1_protocol::review::CheckLogsInput,
    ) -> Result<s1_protocol::review::CheckLogs, s1_protocol::RpcError> {
        let repo = self.forge_list_repository(&input.target).await?;
        let number = input.target.number;
        let forge = self.forge();
        let failure = |error: Error| error.rpc("check_logs");
        let mut pull = forge.action_detail(&repo, number).await.map_err(failure)?;
        if pull.head_sha() != Some(&input.expected_head_sha) {
            return Err(
                s1_protocol::RpcError::new(s1_protocol::ErrorCode::InvalidParams)
                    .with("reason", "head_changed"),
            );
        }
        let (checks, _) = forge
            .watch_checks(&repo, number, &mut pull.node, Priority::Interactive)
            .await;
        let selected = checks
            .into_iter()
            .filter(|check| {
                matches!(
                    check.status,
                    PullRequestCheckStatus::Failure
                        | PullRequestCheckStatus::Cancelled
                        | PullRequestCheckStatus::ActionRequired
                ) && input
                    .name
                    .as_ref()
                    .is_none_or(|name| name == &check.name && input.url == check.url)
            })
            .collect();
        let checks = forge
            .check_logs(&repo, selected, 12)
            .await
            .map_err(failure)?;
        Ok(s1_protocol::review::CheckLogs { checks })
    }
}

impl Forge {
    pub(crate) async fn selected_checks(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        name: Option<&str>,
    ) -> Result<Vec<PullRequestCheck>, Error> {
        let mut pull = self.action_detail(repo, number).await?;
        let (checks, incomplete) = self
            .watch_checks(repo, number, &mut pull.node, Priority::Interactive)
            .await;
        let matches: Vec<_> = checks
            .into_iter()
            .filter(|check| {
                name.map_or_else(
                    || {
                        matches!(
                            check.status,
                            PullRequestCheckStatus::Failure | PullRequestCheckStatus::Cancelled
                        )
                    },
                    |name| check.name.eq_ignore_ascii_case(name.trim()),
                )
            })
            .collect();
        if name.is_some() && matches.is_empty() && incomplete {
            return Err(Error::Unreachable);
        }
        if name.is_some() && matches.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(matches)
    }

    pub(crate) async fn check_logs(
        &self,
        repo: &Repository,
        checks: Vec<PullRequestCheck>,
        lines: usize,
    ) -> Result<Vec<CheckLog>, Error> {
        let mut logs = Vec::new();
        for (index, check) in checks.into_iter().enumerate() {
            let body = match actions_job(repo, check.url.as_deref()) {
                Some(job) if index < 5 => {
                    self.job_log(
                        &repo.host,
                        &[
                            "repos",
                            &repo.owner,
                            &repo.name,
                            "actions",
                            "jobs",
                            &job.to_string(),
                            "logs",
                        ],
                    )
                    .await
                }
                Some(_) => {
                    logs.push(log_detail(
                        check,
                        "Choose this check by name to read its log.",
                    ));
                    continue;
                }
                None => {
                    logs.push(log_detail(check, NOT_A_JOB));
                    continue;
                }
            };
            match body {
                Ok(body) => {
                    let (log, clipped) = tail(&body.bytes, lines);
                    logs.push(CheckLog {
                        name: check.name,
                        url: check.url,
                        log: Some(log),
                        truncated: body.truncated || clipped,
                        detail: body
                            .truncated
                            .then(|| "The log is too large; this is from its start.".into()),
                    });
                }
                Err(
                    error @ (Error::Authentication
                    | Error::CliMissing
                    | Error::CliUnauthenticated
                    | Error::RateLimited { .. }),
                ) => return Err(error),
                Err(
                    Error::Invalid
                    | Error::IssueStatusesUnavailable
                    | Error::NotFound
                    | Error::Forbidden
                    | Error::Unreachable,
                ) => {
                    logs.push(log_detail(check, "GitHub did not return the job log."));
                }
            }
        }
        Ok(logs)
    }

    pub(crate) async fn rerun_checks(
        &self,
        repo: &Repository,
        checks: Vec<PullRequestCheck>,
    ) -> Result<Vec<RerunCheck>, Error> {
        let mut results = Vec::with_capacity(checks.len());
        let mut runs = BTreeMap::<u64, Vec<(usize, u64)>>::new();
        for check in checks {
            let found = match actions_job(repo, check.url.as_deref()) {
                Some(job) => self.actions_job(repo, job).await,
                None => {
                    results.push(rerun_detail(check.name, Some(NOT_A_JOB.into())));
                    continue;
                }
            };
            let detail = match found {
                Ok(job) => {
                    runs.entry(job.run_id)
                        .or_default()
                        .push((results.len(), job.id));
                    None
                }
                Err(
                    error @ (Error::Authentication
                    | Error::CliMissing
                    | Error::CliUnauthenticated
                    | Error::RateLimited { .. }),
                ) => return Err(error),
                Err(
                    Error::Invalid
                    | Error::IssueStatusesUnavailable
                    | Error::NotFound
                    | Error::Forbidden
                    | Error::Unreachable,
                ) => Some("GitHub did not return this job.".into()),
            };
            results.push(rerun_detail(check.name, detail));
        }
        for (run, jobs) in runs {
            let run = run.to_string();
            let (first, job) = jobs[0];
            if jobs.len() > 1 && self.covers_failed_jobs(repo, &run, &jobs).await? {
                let detail = self
                    .request_rerun(repo, &["runs", &run, "rerun-failed-jobs"])
                    .await?;
                for (index, _) in jobs {
                    results[index].rerun = detail.is_none();
                    results[index].detail = detail.clone();
                }
            } else {
                let detail = self
                    .request_rerun(repo, &["jobs", &job.to_string(), "rerun"])
                    .await?;
                results[first].rerun = detail.is_none();
                results[first].detail = detail;
                for (index, _) in &jobs[1..] {
                    results[*index].rerun = false;
                    results[*index].detail =
                        Some("GitHub accepts one job at a time on this run.".into());
                }
            }
        }
        Ok(results)
    }

    async fn actions_job(&self, repo: &Repository, job: u64) -> Result<Job, Error> {
        let raw = self
            .rest(
                &repo.host,
                RestRequest::get(&[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "actions",
                    "jobs",
                    &job.to_string(),
                ]),
            )
            .await?;
        let entry: Job = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
        (entry.id == job).then_some(entry).ok_or(Error::Invalid)
    }

    async fn covers_failed_jobs(
        &self,
        repo: &Repository,
        run: &str,
        selection: &[(usize, u64)],
    ) -> Result<bool, Error> {
        let response = self
            .rest(
                &repo.host,
                RestRequest {
                    query: &[("filter", "latest"), ("per_page", "100")],
                    ..RestRequest::get(&[
                        "repos",
                        &repo.owner,
                        &repo.name,
                        "actions",
                        "runs",
                        run,
                        "jobs",
                    ])
                },
            )
            .await;
        let raw = match response {
            Ok(raw) => raw,
            Err(
                error @ (Error::Authentication
                | Error::CliMissing
                | Error::CliUnauthenticated
                | Error::RateLimited { .. }),
            ) => return Err(error),
            Err(
                Error::Invalid
                | Error::IssueStatusesUnavailable
                | Error::NotFound
                | Error::Forbidden
                | Error::Unreachable,
            ) => {
                return Ok(false);
            }
        };
        let page: JobPage = serde_json::from_slice(&raw).map_err(|_| Error::Invalid)?;
        let failed: Vec<_> = page
            .jobs
            .iter()
            .filter(|job| {
                matches!(
                    job.conclusion.as_deref(),
                    Some("failure" | "cancelled" | "timed_out" | "startup_failure" | "stale")
                )
            })
            .collect();
        Ok(page.total_count == page.jobs.len()
            && failed.len() == selection.len()
            && failed
                .iter()
                .all(|job| selection.iter().any(|(_, id)| job.id == *id)))
    }

    async fn request_rerun(
        &self,
        repo: &Repository,
        route: &[&str],
    ) -> Result<Option<String>, Error> {
        let mut path = vec!["repos", &repo.owner, &repo.name, "actions"];
        path.extend_from_slice(route);
        match self
            .rest(
                &repo.host,
                RestRequest {
                    method: Method::POST,
                    ..RestRequest::get(&path)
                },
            )
            .await
        {
            Ok(_) => Ok(None),
            Err(
                error @ (Error::Authentication
                | Error::CliMissing
                | Error::CliUnauthenticated
                | Error::RateLimited { .. }),
            ) => Err(error),
            Err(
                Error::Invalid
                | Error::IssueStatusesUnavailable
                | Error::NotFound
                | Error::Forbidden
                | Error::Unreachable,
            ) => Ok(Some("GitHub did not accept the rerun.".into())),
        }
    }
}

fn log_detail(check: PullRequestCheck, detail: &str) -> CheckLog {
    CheckLog {
        name: check.name,
        url: check.url,
        log: None,
        truncated: false,
        detail: Some(detail.into()),
    }
}

fn rerun_detail(name: String, detail: Option<String>) -> RerunCheck {
    RerunCheck {
        name,
        rerun: false,
        detail,
    }
}

fn actions_job(repo: &Repository, link: Option<&str>) -> Option<u64> {
    let url = Url::parse(link?).ok()?;
    if url.scheme() != "https" || url.host_str()? != repo.host.as_str() || url.port().is_some() {
        return None;
    }
    let path: Vec<_> = url.path_segments()?.collect();
    let [owner, name, "actions", "runs", run, "job", id] = path.as_slice() else {
        return None;
    };
    if !owner.eq_ignore_ascii_case(&repo.owner)
        || !name.eq_ignore_ascii_case(&repo.name)
        || run.parse::<u64>().ok()? == 0
    {
        return None;
    }
    id.parse::<u64>().ok().filter(|id| *id > 0)
}

fn tail(bytes: &[u8], lines: usize) -> (String, bool) {
    let lossless = String::from_utf8_lossy(bytes);
    let text = lossless.strip_suffix('\n').unwrap_or(&lossless);
    let start = text
        .rmatch_indices('\n')
        .nth(lines.saturating_sub(1))
        .map_or(0, |(at, _)| at + 1);
    let start = start.max(text.ceil_char_boundary(text.len().saturating_sub(MAX_LOG_TAIL)));
    (text[start..].to_owned(), start != 0)
}
