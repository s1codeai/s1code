use crate::bridge::view_from;
use crate::codes::{FailureCode, GuideAttentionKind, GuideFailure, GuideStatus, ReviewLineSide};
use crate::forge_list::ForgeTargetView;
use crate::rpc;
use crate::state::with_store;
use nsh_core::prelude::*;
use s1_protocol::{Op, forge_list::ForgeListTarget, review_guide as g};

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GuideAttentionView {
    pub kind: GuideAttentionKind,
    pub note: String,
}
view_from!(g::GuideAttention => GuideAttentionView { kind, note });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GuideExcerptView {
    pub path: String,
    pub side: ReviewLineSide,
    pub start: u32,
    pub end: u32,
    pub caption: String,
    pub lines: Vec<String>,
}
view_from!(g::GuideExcerpt => GuideExcerptView { path, side, start, end, caption, lines });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GuideFileView {
    pub path: String,
    pub note: Option<String>,
}
view_from!(g::GuideFile => GuideFileView { path, note });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GuideNoteView {
    pub path: String,
    pub line: u32,
    pub title: String,
    pub body: String,
}
view_from!(g::GuideNote => GuideNoteView { path, line, title, body });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GuideStopView {
    pub title: String,
    pub summary: String,
    pub attention: Option<GuideAttentionView>,
    pub excerpts: Vec<GuideExcerptView>,
    pub files: Vec<GuideFileView>,
    pub notes: Vec<GuideNoteView>,
    pub questions: Vec<String>,
    pub other_files: bool,
}
view_from!(g::GuideStop => GuideStopView { title, summary, attention, excerpts, files, notes, questions, other_files });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewGuideView {
    pub head_sha: String,
    pub generated_at: f64,
    pub agent_id: String,
    pub model_id: String,
    pub stops: Vec<GuideStopView>,
}
view_from!(g::ReviewGuide => ReviewGuideView { head_sha, generated_at, agent_id, model_id, stops });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GuideRunView {
    pub target: ForgeTargetView,
    pub started_at: f64,
    pub head_sha: String,
    pub status: GuideStatus,
    pub failure: Option<GuideFailure>,
}

fn run_view(env_id: &str, run: &g::GuideRun) -> GuideRunView {
    GuideRunView {
        target: ForgeTargetView {
            env_id: env_id.to_owned(),
            project_id: run.target.project_id.to_string(),
            host: run.target.host.clone(),
            repository: run.target.repository.clone(),
            number: run.target.number.get(),
        },
        started_at: run.started_at as f64,
        head_sha: run.head_sha.clone(),
        status: run.status.into(),
        failure: run.failure.map(Into::into),
    }
}

#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct GuideRunsView {
    pub runs: Vec<GuideRunView>,
    pub finished: Vec<GuideRunView>,
}

pub fn runs(env_id: &str, finished: &[g::GuideRun]) -> GuideRunsView {
    let views = |runs: &[g::GuideRun]| runs.iter().map(|r| run_view(env_id, r)).collect();
    with_store(env_id, |store| GuideRunsView {
        runs: views(store.env().review_guide_runs()),
        finished: views(finished),
    })
    .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct ReviewGuideLoad {
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
    pub guide: Option<ReviewGuideView>,
    pub run: Option<GuideRunView>,
    pub current_head_sha: Option<String>,
    pub can_generate: bool,
}

impl rpc::Fallible for ReviewGuideLoad {
    fn failed(failure: rpc::Failure) -> Self {
        Self {
            error: Some(failure.code),
            reason: failure.text("reason").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn load<O: Op<Params = ForgeListTarget, Output = g::ReviewGuideResult>>(
    target: ForgeTargetView,
) -> ReviewGuideLoad {
    let env = target.env_id.clone();
    let Some(target) = target.target() else {
        return ReviewGuideLoad {
            error: Some(FailureCode::InvalidParams),
            ..Default::default()
        };
    };
    rpc::read::<O, _>(&env, &target, |result| ReviewGuideLoad {
        guide: result.guide.map(Into::into),
        run: result.run.as_ref().map(|run| run_view(&env, run)),
        current_head_sha: result.current_head_sha,
        can_generate: result.can_generate,
        ..Default::default()
    })
    .await
}
