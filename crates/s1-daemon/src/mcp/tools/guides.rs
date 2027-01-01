use std::num::NonZeroU32;
use std::sync::Arc;

use s1_protocol::RpcError;
use s1_protocol::forge_list::ForgeListTarget;
use s1_protocol::ids::ProjectId;
use s1_protocol::pull_request::PullRequestIdentity;
use s1_protocol::pull_request::tools::{PullRequestTargetInput, ReviewLineSide};
use s1_protocol::review_guide::{
    GuideAttention, GuideFailure, GuideNote, GuideRun, GuideStatus, GuideStop, ReviewGuide,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::Context;
use crate::engine::Engine;
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local, rpc_detail};
use crate::mcp::time::IsoTime;

const MAX_GUIDES: usize = 20;
const CONCURRENT_GUIDES: usize = 4;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuideTarget {
    url: Option<String>,
    repository: Option<String>,
    number: Option<NonZeroU32>,
    host: Option<String>,
}

impl From<&GuideTarget> for PullRequestTargetInput {
    fn from(target: &GuideTarget) -> Self {
        Self {
            thread: Default::default(),
            url: target.url.clone(),
            repository: target.repository.clone(),
            number: target.number,
            host: target.host.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteArgs {
    environment_id: Option<String>,
    pull_requests: Vec<GuideTarget>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadArgs {
    environment_id: Option<String>,
    url: Option<String>,
    repository: Option<String>,
    number: Option<NonZeroU32>,
    host: Option<String>,
}

s1_protocol::string_enum! {
    pub enum Outcome {
        Started => "started",
        Running => "running",
        Failed => "failed",
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideOutcome {
    host: String,
    repository: String,
    number: u32,
    url: String,
    outcome: Outcome,
    detail: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WriteResult {
    guides: Vec<GuideOutcome>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadResult {
    host: String,
    repository: String,
    number: u32,
    url: String,
    guide: Option<GuideView>,
    run: Option<RunView>,
    current_head_sha: Option<String>,
    stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideView {
    head_sha: String,
    generated_at: IsoTime,
    model_selection: ModelSelectionView,
    stops: Vec<StopView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionView {
    instance_id: String,
    model: String,
}

#[derive(Debug, Serialize)]
pub struct StopView {
    title: String,
    summary: String,
    attention: Option<GuideAttention>,
    excerpts: Vec<ExcerptView>,
    files: Vec<FileView>,
    notes: Vec<GuideNote>,
    questions: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ExcerptView {
    path: String,
    side: ReviewLineSide,
    start: u32,
    end: u32,
    caption: String,
}

#[derive(Debug, Serialize)]
pub struct FileView {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "_tag", rename_all_fields = "camelCase")]
pub enum RunView {
    Running {
        head_sha: String,
        started_at: IsoTime,
    },
    Failed {
        head_sha: String,
        failed_at: IsoTime,
        detail: &'static str,
    },
}

impl From<ReviewGuide> for GuideView {
    fn from(guide: ReviewGuide) -> Self {
        Self {
            head_sha: guide.head_sha,
            generated_at: IsoTime(guide.generated_at),
            model_selection: ModelSelectionView {
                instance_id: guide.agent_id,
                model: guide.model_id,
            },
            stops: guide.stops.into_iter().map(StopView::from).collect(),
        }
    }
}

impl From<GuideStop> for StopView {
    fn from(stop: GuideStop) -> Self {
        Self {
            title: stop.title,
            summary: stop.summary,
            attention: stop.attention,
            excerpts: stop
                .excerpts
                .into_iter()
                .map(|excerpt| ExcerptView {
                    path: excerpt.path,
                    side: excerpt.side,
                    start: excerpt.start,
                    end: excerpt.end,
                    caption: excerpt.caption,
                })
                .collect(),
            files: stop
                .files
                .into_iter()
                .map(|file| FileView {
                    path: file.path,
                    note: file.note,
                })
                .collect(),
            notes: stop.notes,
            questions: stop.questions,
        }
    }
}

fn run_view(run: GuideRun) -> Option<RunView> {
    match run.status {
        GuideStatus::Running => Some(RunView::Running {
            head_sha: run.head_sha,
            started_at: IsoTime(run.started_at),
        }),
        GuideStatus::Failed => Some(RunView::Failed {
            head_sha: run.head_sha,
            failed_at: IsoTime(run.finished_at.unwrap_or(run.started_at)),
            detail: run.failure.map_or(UNWRITTEN, failure_detail),
        }),
        GuideStatus::Ready => None,
    }
}

const UNWRITTEN: &str = "The review guide could not be written.";

fn failure_detail(failure: GuideFailure) -> &'static str {
    match failure {
        GuideFailure::ReadChange => "Could not load the diff or review activity.",
        GuideFailure::HeadChanged => "The head commit changed while the guide was being prepared.",
        GuideFailure::Generation => "The text generation model could not write the guide.",
        GuideFailure::InvalidGuide => "The model returned an invalid guide.",
        GuideFailure::Save => "Could not save the guide.",
    }
}

fn start_detail(error: &RpcError) -> String {
    match error.params.get("reason").and_then(Value::as_str) {
        Some("guides_disabled") => {
            "Review guides are off. Turn them on in Settings → Source control.".to_owned()
        }
        Some("no_text_generator") => {
            "No text generation model is available. Choose one in Settings → Source control."
                .to_owned()
        }
        Some("missing_head") => {
            "This host did not report the pull request's head commit.".to_owned()
        }
        _ => rpc_detail(error),
    }
}

fn project_not_found(repository: &str) -> String {
    format!(
        "No project in this environment is a checkout of {repository}, so its pull requests cannot be read here. Add one with s1_workspace_create."
    )
}

fn outcome(
    identity: &PullRequestIdentity,
    outcome: Outcome,
    detail: Option<String>,
) -> GuideOutcome {
    GuideOutcome {
        host: identity.key.host.clone(),
        repository: identity.key.repository.clone(),
        number: identity.key.number.get(),
        url: identity.url.clone(),
        outcome,
        detail,
    }
}

async fn start(
    engine: Arc<Engine>,
    caller_project: Option<ProjectId>,
    identity: PullRequestIdentity,
) -> GuideOutcome {
    let key = &identity.key;
    let project = match engine
        .repository_project(caller_project.as_ref(), &key.host, &key.repository)
        .await
    {
        Ok(Some(project)) => project,
        Ok(None) => {
            let detail = project_not_found(&key.repository);
            return outcome(&identity, Outcome::Failed, Some(detail));
        }
        Err(error) => return outcome(&identity, Outcome::Failed, Some(rpc_detail(&error))),
    };
    let target = ForgeListTarget {
        project_id: project,
        host: key.host.clone(),
        repository: key.repository.clone(),
        number: key.number,
    };
    match engine.start_review_guide(target).await {
        Ok((_, true)) => outcome(&identity, Outcome::Started, None),
        Ok((_, false)) => outcome(&identity, Outcome::Running, None),
        Err(error) => outcome(&identity, Outcome::Failed, Some(start_detail(&error))),
    }
}

pub async fn write(cx: &Context<'_>, args: WriteArgs) -> ToolResult<WriteResult> {
    ensure_local(args.environment_id.as_deref())?;
    if args.pull_requests.is_empty() || args.pull_requests.len() > MAX_GUIDES {
        return Err(ToolError::invalid(format!(
            "pullRequests takes 1 to {MAX_GUIDES} pull requests."
        )));
    }
    let caller = cx.live_caller()?;
    let slots = Arc::new(Semaphore::new(CONCURRENT_GUIDES));
    let mut guides: Vec<Option<GuideOutcome>> = Vec::with_capacity(args.pull_requests.len());
    let mut runs = JoinSet::new();
    for (index, input) in args.pull_requests.iter().enumerate() {
        match super::pull_requests::target(cx, &caller.thread_id, &input.into()).await {
            Ok(identity) => {
                guides.push(None);
                let engine = cx.engine.clone();
                let slots = slots.clone();
                let project = Some(caller.project_id.clone());
                runs.spawn(async move {
                    let _slot = slots.acquire_owned().await;
                    (index, start(engine, project, identity).await)
                });
            }
            Err(error) => guides.push(Some(GuideOutcome {
                host: input.host.clone().unwrap_or_default(),
                repository: input.repository.clone().unwrap_or_default(),
                number: input.number.map_or(0, NonZeroU32::get),
                url: input.url.clone().unwrap_or_default(),
                outcome: Outcome::Failed,
                detail: Some(error.message),
            })),
        }
    }
    while let Some(finished) = runs.join_next().await {
        let (index, outcome) = finished.map_err(|error| ToolError::refused(error.to_string()))?;
        guides[index] = Some(outcome);
    }
    Ok(WriteResult {
        guides: guides.into_iter().flatten().collect(),
    })
}

pub async fn read(cx: &Context<'_>, args: ReadArgs) -> ToolResult<ReadResult> {
    ensure_local(args.environment_id.as_deref())?;
    let input = PullRequestTargetInput {
        thread: Default::default(),
        url: args.url,
        repository: args.repository,
        number: args.number,
        host: args.host,
    };
    let caller = cx.caller().ok();
    let identity = super::pull_requests::target(cx, &cx.scope.thread_id, &input).await?;
    let key = &identity.key;
    let project = cx
        .engine
        .repository_project(
            caller.as_ref().map(|thread| &thread.project_id),
            &key.host,
            &key.repository,
        )
        .await?
        .ok_or_else(|| {
            ToolError::new(
                FailureCode::ProjectNotFound,
                project_not_found(&key.repository),
            )
        })?;
    let result = cx
        .engine
        .review_guide(ForgeListTarget {
            project_id: project,
            host: key.host.clone(),
            repository: key.repository.clone(),
            number: key.number,
        })
        .await
        .map_err(|error| ToolError::new(FailureCode::OperationFailed, rpc_detail(&error)))?;
    let stale = result
        .guide
        .as_ref()
        .zip(result.current_head_sha.as_deref())
        .is_some_and(|(guide, head)| guide.head_sha != head);
    Ok(ReadResult {
        host: key.host.clone(),
        repository: key.repository.clone(),
        number: key.number.get(),
        url: identity.url.clone(),
        guide: result.guide.map(GuideView::from),
        run: result.run.and_then(run_view),
        current_head_sha: result.current_head_sha,
        stale,
    })
}
