mod input;
mod normalize;

use crate::engine::Engine;
use crate::git::text_generation::TextGenerator;
use crate::sync::LockExt;
use s1_protocol::forge_list::{ForgeListTarget, ForgePullRequestInput};
use s1_protocol::model::now_ms;
use s1_protocol::pull_request::panel::{PullRequestPanel, PullRequestPanelTab};
use s1_protocol::review_guide::{
    GuideFailure, GuideRun, GuideStatus, ReviewGuide, ReviewGuideResult,
};
use s1_protocol::{EnvEvent, ErrorCode, RpcError};
use std::sync::Arc;

impl Engine {
    pub(crate) fn background_generator(&self) -> Option<TextGenerator> {
        self.generator_that(|_| true)
    }

    pub(crate) fn online_generator(&self) -> Option<TextGenerator> {
        self.generator_that(TextGenerator::goes_online)
    }

    fn generator_that(&self, fits: impl Fn(&TextGenerator) -> bool) -> Option<TextGenerator> {
        let settings = self.settings();
        let selected = TextGenerator::resolve(
            self.launcher(),
            settings.text_generation_model_selection.as_ref(),
            None,
        );
        if let Some(selected) = selected.filter(&fits) {
            return Some(selected);
        }
        let mut agents = self.agents();
        let default = settings.defaults.agent_id.as_deref();
        agents.sort_by_key(|agent| Some(agent.agent_id.as_str()) != default);
        agents
            .iter()
            .filter(|agent| agent.enabled && agent.available && agent.text_model.is_some())
            .filter_map(|agent| TextGenerator::for_agent(self.launcher(), &agent.agent_id))
            .find(fits)
    }

    async fn guide_head(&self, target: &ForgeListTarget) -> Result<Option<String>, RpcError> {
        let repo = self.forge_list_repository(target).await?;
        let pr = self
            .forge()
            .action_detail(&repo, target.number)
            .await
            .map_err(super::failure)?;
        Ok(pr.head_sha().map(str::to_owned))
    }

    pub(crate) async fn review_guide(
        &self,
        target: ForgeListTarget,
    ) -> Result<ReviewGuideResult, RpcError> {
        let head = self.guide_head(&target).await?;
        let can_generate =
            self.settings().review_guides_enabled && self.background_generator().is_some();
        let runs = self.review_guides.locked();
        Ok(ReviewGuideResult {
            guide: self.store().review_guide(&target, head.as_deref())?,
            run: runs.iter().find(|run| run.matches(&target)).cloned(),
            current_head_sha: head,
            can_generate,
        })
    }

    pub(crate) async fn generate_review_guide(
        self: &Arc<Self>,
        target: ForgeListTarget,
    ) -> Result<ReviewGuideResult, RpcError> {
        Ok(self.start_review_guide(target).await?.0)
    }

    pub(crate) async fn start_review_guide(
        self: &Arc<Self>,
        target: ForgeListTarget,
    ) -> Result<(ReviewGuideResult, bool), RpcError> {
        let invalid = |reason| RpcError::new(ErrorCode::InvalidParams).with("reason", reason);
        if !self.settings().review_guides_enabled {
            return Err(invalid("guides_disabled"));
        }
        let generator = self
            .background_generator()
            .ok_or_else(|| invalid("no_text_generator"))?;
        let _claim = self
            .reserve_pull_request(&target.host, &target.repository, target.number)
            .await;
        let detail = self
            .forge_pull_request(ForgePullRequestInput {
                target: target.clone(),
                tab: PullRequestPanelTab::Description,
                cursor: None,
            })
            .await?;
        let head_sha = detail
            .head_sha
            .clone()
            .filter(|sha| !sha.is_empty())
            .ok_or_else(|| invalid("missing_head"))?;
        let mut runs = self.review_guides.locked();
        let guide = self.store().review_guide(&target, Some(&head_sha))?;
        let current = runs.iter().find(|run| run.matches(&target));
        let (run, started) = if let Some(run) =
            current.filter(|run| run.status == GuideStatus::Running && run.head_sha == head_sha)
        {
            (run.clone(), false)
        } else {
            let run = GuideRun {
                target,
                head_sha: head_sha.clone(),
                started_at: now_ms().max(current.map_or(0, |run| run.started_at + 1)),
                status: GuideStatus::Running,
                failure: None,
                finished_at: None,
            };
            runs.retain(|prev| !prev.matches(&run.target));
            runs.push(run.clone());
            self.hub()
                .publish_env(&EnvEvent::ReviewGuideChanged { run: run.clone() });
            let engine = self.clone();
            let owner = run.clone();
            tokio::spawn(async move {
                let result = engine.write_guide(&owner, &detail, generator).await;
                engine.finish_guide(owner, result);
            });
            (run, true)
        };
        let result = ReviewGuideResult {
            guide,
            run: Some(run),
            current_head_sha: Some(head_sha),
            can_generate: true,
        };
        Ok((result, started))
    }

    async fn write_guide(
        &self,
        run: &GuideRun,
        detail: &PullRequestPanel,
        generator: TextGenerator,
    ) -> Result<ReviewGuide, GuideFailure> {
        let target = &run.target;
        let project = self
            .store()
            .project(&target.project_id)
            .map_err(|_| GuideFailure::ReadChange)?;
        let (files, remarks) = input::read(self, target).await.map_err(|err| {
            tracing::warn!(?err, ?target, "reading review guide input failed");
            GuideFailure::ReadChange
        })?;
        if self
            .guide_head(target)
            .await
            .map_err(|_| GuideFailure::ReadChange)?
            .as_deref()
            != Some(&run.head_sha)
        {
            return Err(GuideFailure::HeadChanged);
        }
        let prompt = input::prompt(target, detail, &files, &remarks);
        let (agent_id, model_id) = generator.selection();
        let (agent_id, model_id) = (agent_id.to_owned(), model_id.to_owned());
        let output = generator
            .generate(project.workspace_root.into(), prompt, input::schema())
            .await
            .map_err(|err| {
                tracing::warn!(?target, %agent_id, %err, "review guide generation failed");
                GuideFailure::Generation
            })?;
        let stops = normalize::normalize(output, &files)?;
        Ok(ReviewGuide {
            head_sha: run.head_sha.clone(),
            generated_at: now_ms(),
            agent_id,
            model_id,
            stops,
        })
    }

    fn finish_guide(&self, owner: GuideRun, result: Result<ReviewGuide, GuideFailure>) {
        let mut runs = self.review_guides.locked();
        let Some(run) = runs.iter_mut().find(|run| **run == owner) else {
            return;
        };
        let saved = result.and_then(|guide| {
            self.store()
                .save_review_guide(&owner.target, &guide)
                .map_err(|err| {
                    tracing::warn!(target=?owner.target, %err, "saving review guide failed");
                    GuideFailure::Save
                })
        });
        run.failure = saved.err();
        run.finished_at = Some(now_ms());
        run.status = if run.failure.is_some() {
            GuideStatus::Failed
        } else {
            GuideStatus::Ready
        };
        self.hub()
            .publish_env(&EnvEvent::ReviewGuideChanged { run: run.clone() });
    }
}
