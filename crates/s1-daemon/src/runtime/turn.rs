use super::*;
use s1_protocol::model::ProjectSummary;
use s1_protocol::platform::canonicalize;

fn session_extra_roots(project: &ProjectSummary, worktree_path: Option<&str>) -> Vec<PathBuf> {
    if worktree_path.is_some() || project.is_scratch() || project.tracked_folders.is_empty() {
        return Vec::new();
    }
    let Ok(root) = canonicalize(&project.workspace_root) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    project
        .tracked_folders
        .iter()
        .filter_map(|folder| {
            let stored = PathBuf::from(&folder.path);
            let real = canonicalize(&stored).ok()?;
            (stored.is_absolute()
                && real.is_dir()
                && real.to_str().is_some()
                && !real.starts_with(&root))
            .then_some([stored, real])
        })
        .flatten()
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

const KEPT_REMOVALS: usize = 8;
const CONTINUE_PROMPT: &str = "Continue where you left off. Your last turn was cut short, so a command or other action it started may have finished or may still be running. Before you repeat one that changes state, confirm it did not take effect and is not still running; if you cannot tell, say so instead of repeating it.";

impl Runtime {
    pub(super) async fn start_next(&mut self) {
        while let Some((next, checkout)) = self.next_turn().await {
            let refused = self.start_turn(next, checkout).await;
            if !refused {
                return;
            }
        }
    }

    async fn next_turn(&mut self) -> Option<(Next, tokio::sync::OwnedMutexGuard<()>)> {
        let restart = match self.store().pending_turn(&self.thread_id) {
            Ok(None) if self.rejected.is_empty() => return None,
            Ok(pending) => pending == Some(TurnTrigger::Restart),
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "pending turn lookup failed");
                return None;
            }
        };
        let (path, checkout) = self.shared.reserve_thread(&self.thread_id).await.ok()?;
        let thread = self.store().thread(&self.thread_id).ok()?;
        if thread.worktree_setup.is_some() {
            return None;
        }
        if checkout_missing(&thread, &path)
            && let Some(engine) = self.shared.engine.upgrade()
            && engine
                .restore_reserved_worktree(
                    &self.thread_id,
                    crate::worktree::recovery::RestoreRequest::Automatic,
                )
                .await
                .is_err()
        {
            return None;
        }
        if restart {
            let enabled = self.shared.launcher.can_continue_after_restart(&thread);
            match self
                .store()
                .start_restart_turn(&self.thread_id, enabled, now_ms())
            {
                Ok(Some(turn)) => return Some((Next::Restart(turn), checkout)),
                Ok(None) => {}
                Err(error) => {
                    tracing::error!(thread = %self.thread_id, %error, "restart admission failed");
                    return None;
                }
            }
        }
        if !self.rejected.is_empty() {
            let rejected = std::mem::take(&mut self.rejected);
            return Some((Next::Rejected(rejected), checkout));
        }
        match self.store().next_queued(&self.thread_id) {
            Ok(entry) => entry.map(|entry| (Next::Queued(Box::new(entry)), checkout)),
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                None
            }
        }
    }

    async fn start_turn(
        &mut self,
        mut next: Next,
        checkout: tokio::sync::OwnedMutexGuard<()>,
    ) -> bool {
        let selected = matches!(&next, Next::Queued(entry) if entry.transition.is_some());
        if let Next::Queued(entry) = &mut next {
            entry.fresh_context &= self.can_dispatch(&entry.item_id);
        }
        let Some((turn_id, trigger, at)) = self.prepare_turn(&mut next) else {
            if let Next::Rejected(prompts) = next {
                self.rejected = prompts;
            }
            return false;
        };
        self.announce_turn(&turn_id, trigger, at);
        let selection_refused =
            selected && matches!(&next, Next::Queued(entry) if entry.transition.is_none());
        let transfer = matches!(&next, Next::Queued(entry) if entry.transfers_history());
        let mut prompts = match next {
            Next::Restart(turn) => {
                self.system_item(&turn_id, SystemCode::RestartContinuation, Map::new());
                vec![Prompt {
                    wake: true,
                    text: if turn.cut_short {
                        CONTINUE_PROMPT.to_owned()
                    } else {
                        String::new()
                    },
                    ..Prompt::default()
                }]
            }
            Next::Queued(entry) => {
                if !self.deliver_message(&entry, &turn_id, at) {
                    self.finish_turn(&turn_id, StopReason::Failed, Usage::default());
                    return false;
                }
                vec![self.prompt_for(&entry)]
            }
            Next::Rejected(prompts) => prompts,
        };
        self.set_status(ThreadStatus::Running);
        self.turn = Some(turn_id.clone());
        self.generated = None;
        drop(checkout);
        if selection_refused {
            self.reject_dispatch(&turn_id);
            self.end_turn(StopReason::Failed, None, Usage::default());
            return true;
        }
        if self.admit(&turn_id, &mut prompts).is_none() {
            return true;
        }
        if let Some(prompt) = prompts.first().filter(|prompt| !prompt.wake)
            && let Some(branch) = crate::worktree::branch_naming::rename_first_branch(
                &self.shared,
                &self.thread_id,
                &turn_id,
                &prompt.text,
                &prompt.attachments,
            )
            .await
        {
            self.system_item(
                &turn_id,
                SystemCode::BranchNotRenamed,
                Map::from_iter([("branch".into(), json!(branch))]),
            );
        }
        if let Err((error, code)) = self.ensure_conn().await {
            let mut params = Map::new();
            params.insert("error".into(), json!(error.code.as_str()));
            for (k, v) in error.params {
                params.insert(k, v);
            }
            self.system_item(&turn_id, code, params);
            self.finish_turn(&turn_id, StopReason::Failed, Usage::default());
            return false;
        }
        self.remember_local_branch().await;
        self.checkpoint_baseline(&turn_id).await;
        let Some(settings) = self.admit(&turn_id, &mut prompts) else {
            return true;
        };
        tracing::debug!(
            setup_ms = now_ms().saturating_sub(at),
            "dispatching initial prompt"
        );
        let mut prompt = joined(prompts);
        prompt.text = self.with_transferred_context(&turn_id, prompt.text);
        if transfer && !self.add_handoff_context(&turn_id, &mut prompt) {
            return false;
        }
        self.follow(settings);
        self.send_initial_prompt(prompt);
        false
    }

    fn add_handoff_context(&mut self, turn: &TurnId, prompt: &mut Prompt) -> bool {
        match crate::mcp::context_transfer::handoff_context(self.store(), &self.thread_id, turn) {
            Ok(history) => {
                prompt.text.insert_str(0, &history);
                true
            }
            Err(error) => {
                self.end_turn(
                    StopReason::Failed,
                    Some((SystemCode::AgentError, error.to_string())),
                    Usage::default(),
                );
                false
            }
        }
    }

    fn with_transferred_context(&self, turn: &TurnId, text: String) -> String {
        match crate::mcp::context_transfer::transferred_context(self.store(), &self.thread_id) {
            Ok(Some(context)) => {
                if context.side_chat {
                    self.system_item(turn, SystemCode::SideChatContext, Map::new());
                }
                format!("{}\n\n{text}", context.text)
            }
            Ok(None) => text,
            Err(err) => {
                tracing::warn!(thread = %self.thread_id, "context transfer failed: {err}");
                text
            }
        }
    }

    fn reject_dispatch(&self, turn: &TurnId) {
        tracing::warn!(thread = %self.thread_id, "dispatch no longer valid");
        self.system_item(
            turn,
            SystemCode::AgentError,
            Map::from_iter([("error".into(), json!("dispatch_invalidated"))]),
        );
    }

    fn admit(&mut self, turn: &TurnId, prompts: &mut Vec<Prompt>) -> Option<DriverSettings> {
        let messages = prompts.iter().flat_map(|prompt| &prompt.messages);
        let (thread, refused) = match self.store().dispatchable(&self.thread_id, messages) {
            Ok(checked) => checked,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "dispatch validation failed");
                self.end_turn(
                    StopReason::Failed,
                    Some((SystemCode::AgentError, error.to_string())),
                    Usage::default(),
                );
                return None;
            }
        };
        if !refused.is_empty() {
            self.reject_dispatch(turn);
            prompts.retain(|prompt| prompt.messages.iter().all(|id| !refused.contains(id)));
        }
        if prompts.is_empty() {
            self.end_turn(StopReason::Failed, None, Usage::default());
            return None;
        }
        Some(DriverSettings::from(&thread))
    }

    fn prepare_turn(&mut self, next: &mut Next) -> Option<(TurnId, TurnTrigger, Timestamp)> {
        let (turn_id, fresh, schema) = match next {
            Next::Restart(turn) => return Some((turn.id.clone(), TurnTrigger::Restart, turn.at)),
            Next::Queued(entry) => (
                entry.turn_id.clone(),
                entry.fresh_context,
                entry.output_schema.clone(),
            ),
            Next::Rejected(..) => (TurnId::new(), false, None),
        };
        if let Err(error) = self.start_new_cloud_agent() {
            tracing::error!(thread = %self.thread_id, %error, "cloud agent reset failed");
            return None;
        }
        if let Err(error) = self.seed_own_history() {
            tracing::warn!(thread = %self.thread_id, %error, "subagent history seed failed");
        }
        let at = now_ms();
        let started = match next {
            Next::Queued(entry) if entry.transition.is_some() => self.start_selected(entry, at),
            Next::Queued(_) | Next::Rejected(_) | Next::Restart(_) => {
                self.store()
                    .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)
            }
        };
        let fresh = fresh && matches!(next, Next::Queued(entry) if entry.fresh_context);
        if let Err(err) = started.and_then(|()| {
            self.store()
                .record_turn_request(&turn_id, fresh, schema.as_ref())
        }) {
            tracing::error!(thread = %self.thread_id, "turn insert failed: {err}");
            return None;
        }
        if fresh {
            self.reset_driver();
        }
        Some((turn_id, TurnTrigger::User, at))
    }

    fn start_selected(
        &mut self,
        entry: &mut QueuedMessage,
        at: Timestamp,
    ) -> crate::store::StoreResult<()> {
        let Some(change) = &entry.transition else {
            return Err(crate::store::StoreError::ThreadChanged);
        };
        if let Some(thread) = self.store().start_selected_turn(entry, change, at)? {
            if change.handoff.from.agent_id != thread.agent_id && !entry.fresh_context {
                self.reset_driver();
            }
            self.shared.hub.thread_upserted(&thread);
            if let Some(engine) = self.shared.engine.upgrade() {
                engine.remember_thread_selection(&thread, !change.changes_model());
            }
        } else {
            entry.transition = None;
            entry.fresh_context = false;
        }
        Ok(())
    }

    fn send_initial_prompt(&mut self, mut prompt: Prompt) {
        let note = match self.store().background_note(&self.thread_id) {
            Ok(_) if prompt.text.trim_start().starts_with('/') => None,
            Ok(note) => note,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "background note read failed");
                self.end_turn(
                    StopReason::Failed,
                    Some((SystemCode::AgentError, error.to_string())),
                    Usage::default(),
                );
                return;
            }
        };
        if let Some(note) = &note {
            prompt.text = if prompt.text.is_empty() {
                note.text.clone()
            } else {
                format!("{}\n\n{}", note.text, prompt.text)
            };
        }
        if self.driver(DriverCommand::Prompt(prompt)) {
            self.background_note = note;
        } else {
            self.on_driver_closed();
        }
    }

    pub(super) async fn ensure_conn(&mut self) -> Result<(), (RpcError, SystemCode)> {
        let thread = self
            .store()
            .thread(&self.thread_id)
            .map_err(|e| (e.into(), SystemCode::AgentError))?;
        if self
            .shared
            .engine
            .upgrade()
            .is_some_and(|engine| engine.auth_in_progress(&thread.agent_id))
        {
            return Err((RpcError::new(ErrorCode::ThreadBusy), SystemCode::AgentError));
        }
        let project = self.enter_workspace(&thread)?;
        let extra_roots = session_extra_roots(&project, thread.worktree_path.as_deref());
        let Some(spec) = self.shared.launcher.spec(&thread.agent_id) else {
            return Err((
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", thread.agent_id),
                SystemCode::AgentNotFound,
            ));
        };
        if !self.shared.launcher.is_enabled(&thread.agent_id) {
            return Err((
                RpcError::new(ErrorCode::AgentDisabled).with("agent_id", thread.agent_id),
                SystemCode::AgentDisabled,
            ));
        }
        let work = self.shared.launcher.provider_work(&thread.agent_id).await;
        let installation_revision = work.revision();
        self.provider_work = Some(work);
        if let Some(conn) = &self.conn {
            if conn.agent_id == thread.agent_id
                && conn.installation_revision == installation_revision
                && conn.extra_roots == extra_roots
            {
                return Ok(());
            }
            self.drop_conn(Some(LossCause::Exit));
        }
        let mut config = self.session_config(&thread, spec.kind, extra_roots.clone());
        if config.mcp.is_some() {
            let has_forge = if let Some(engine) = self.shared.engine.upgrade() {
                engine.github_repository(&thread.thread_id).await.is_some()
            } else {
                false
            };
            if !has_forge {
                config
                    .instructions
                    .retain(|instruction| instruction.key != "pull_request_linking");
            }
        }
        let Some(start) = self.shared.launcher.start(&thread.agent_id, config) else {
            return Err((
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", thread.agent_id.clone()),
                SystemCode::AgentNotFound,
            ));
        };
        let handle = start
            .await
            .map_err(|error| start_failure(&thread.agent_id, &error))?;
        self.conn = Some(Conn {
            installation_revision,
            agent_id: thread.agent_id.clone(),
            extra_roots,
            steer: self
                .shared
                .launcher
                .capabilities(&thread.agent_id)
                .is_some_and(|c| c.steer && thread.cloud.is_none()),
            settings: DriverSettings::from(&thread),
            commands: handle.commands,
            events: handle.events,
        });
        self.shared.mcp.rosters.open(&self.thread_id);
        Ok(())
    }

    fn enter_workspace(
        &mut self,
        thread: &ThreadSummary,
    ) -> Result<ProjectSummary, (RpcError, SystemCode)> {
        if thread.worktree_removed
            || thread
                .worktree_path
                .as_deref()
                .is_some_and(|path| !Path::new(path).is_dir())
        {
            return Err((
                RpcError::not_found("worktree", &self.thread_id),
                SystemCode::AgentError,
            ));
        }
        let project = self
            .store()
            .project(&thread.project_id)
            .map_err(|error| (error.into(), SystemCode::AgentError))?;
        self.cwd = PathBuf::from(
            thread
                .worktree_path
                .as_deref()
                .unwrap_or(&project.workspace_root),
        );
        Ok(project)
    }

    fn session_config(
        &self,
        thread: &ThreadSummary,
        kind: AgentKind,
        extra_roots: Vec<PathBuf>,
    ) -> SessionConfig {
        let mounted = match thread.cloud {
            Some(_) => None,
            None => self.shared.mcp.mount(thread, kind),
        };
        let (mcp, instructions) = match mounted {
            Some(mount) => (Some(mount.server), mount.instructions),
            None => (None, Vec::new()),
        };
        SessionConfig {
            thread_key: self.thread_id.to_string(),
            cwd: self.cwd.clone(),
            extra_roots,
            env: Env::new(),
            program: String::new(),
            args: Vec::new(),
            mode: thread.permission_mode,
            resume: self.store().agent_session(&self.thread_id).ok().flatten(),
            resume_at: self.store().resume_at(&self.thread_id).ok().flatten(),
            model: thread.model_id.clone(),
            effort: thread.effort.clone(),
            service_tier: thread.service_tier.clone(),
            title: Some(thread.title.clone()).filter(|t| !t.is_empty()),
            client_name: CLIENT_NAME.into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            mcp,
            instructions,
            interaction_mode: thread.interaction_mode,
            auto_compact: true,
            cloud: thread.cloud.is_some(),
        }
    }

    fn steers(&self) -> bool {
        !self.mirroring && self.conn.as_ref().is_some_and(|conn| conn.steer)
    }

    pub(super) fn steer(&mut self) {
        let Some(turn_id) = self.turn.clone() else {
            return;
        };
        if !self.steers() || self.interrupting {
            return;
        }
        let project_id = match self.store().thread(&self.thread_id) {
            Ok(thread) => thread.project_id,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "thread read failed: {err}");
                return;
            }
        };
        if self
            .shared
            .launcher
            .settings()
            .get()
            .project_follow_up(&project_id)
            != FollowUp::Steer
        {
            return;
        }
        loop {
            let entry = match self.store().next_queued(&self.thread_id) {
                Ok(Some(entry)) if !entry.own_turn => entry,
                Ok(_) => return,
                Err(err) => {
                    tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                    return;
                }
            };
            if !self.deliver_into_turn(entry, &turn_id) {
                return;
            }
        }
    }

    pub(super) fn update_queued(
        &mut self,
        update: s1_protocol::ops::QueueUpdateParams,
    ) -> Result<(), RpcError> {
        use crate::store::QueueMutation;
        use s1_protocol::ops::QueueAction;
        if matches!(update.action, QueueAction::Restore) {
            return self.restore_queued(&update.item_id);
        }
        let entry = self
            .store()
            .queued(&self.thread_id)?
            .into_iter()
            .find(|e| {
                e.item_id == update.item_id
                    && e.is_user_authored()
                    && e.transition.is_none()
                    && e.client_msg_id.as_ref()
                        != Some(&s1_protocol::ids::ClientMsgId::initial(&self.thread_id))
            })
            .ok_or_else(|| RpcError::new(ErrorCode::AlreadyResolved))?;
        let mutation = match update.action {
            QueueAction::Edit => {
                let text = update
                    .text
                    .as_deref()
                    .filter(|text| {
                        !text.trim().is_empty()
                            && text.chars().count() <= 100_000
                            && !maintenance_command(text)
                    })
                    .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
                QueueMutation::Edit(&entry, text)
            }
            QueueAction::Restore => return Err(ErrorCode::AlreadyResolved.into()),
            QueueAction::Remove => return self.remove_queued(entry),
            QueueAction::Send => {
                if self.turn.is_some() {
                    return Err(ErrorCode::ThreadBusy.into());
                }
                if !self.can_dispatch(&entry.item_id) {
                    return Err(ErrorCode::ThreadChanged.into());
                }
                QueueMutation::Resume(&entry.queue_id)
            }
            QueueAction::Steer => {
                if self.interrupting
                    || self.turn.is_none()
                    || self.turn != update.target
                    || !self.steers()
                    || entry.fresh_context
                    || maintenance_command(&entry.text)
                {
                    return Err(ErrorCode::ThreadBusy.into());
                }
                if !self.can_dispatch(&entry.item_id) {
                    return Err(ErrorCode::ThreadChanged.into());
                }
                self.steer_queued(&entry.turn_id);
                return Ok(());
            }
        };
        self.change_queue(mutation)
    }

    fn remove_queued(&mut self, entry: QueuedMessage) -> Result<(), RpcError> {
        let removed = self.store().removable(entry)?;
        self.change_queue(crate::store::QueueMutation::Remove(&removed.entry.queue_id))?;
        self.removed.truncate(KEPT_REMOVALS - 1);
        self.removed.push_front(removed);
        Ok(())
    }

    fn restore_queued(&mut self, item: &ItemId) -> Result<(), RpcError> {
        let kept = self
            .removed
            .iter()
            .position(|removed| removed.entry.item_id == *item)
            .and_then(|index| self.removed.remove(index))
            .ok_or_else(|| RpcError::new(ErrorCode::AlreadyResolved))?;
        let removed = crate::store::RemovedMessage {
            held: kept.held || self.turn.is_none(),
            ..kept
        };
        let restored = self.change_queue(crate::store::QueueMutation::Restore(&removed));
        if restored.is_err() {
            self.removed.push_front(removed);
        }
        restored
    }

    fn change_queue(&self, mutation: crate::store::QueueMutation<'_>) -> Result<(), RpcError> {
        let engine = self
            .shared
            .engine
            .upgrade()
            .ok_or_else(|| RpcError::new(ErrorCode::Internal))?;
        if engine.mutate_queue(&self.thread_id, mutation)? == 0 {
            return Err(ErrorCode::AlreadyResolved.into());
        }
        Ok(())
    }

    pub(super) fn steer_queued(&mut self, queued: &TurnId) {
        let Some(turn_id) = self.turn.clone() else {
            return;
        };
        if !self.steers() {
            return;
        }
        match self.store().queued_run(&self.thread_id, queued) {
            Ok(Some(entry)) if entry.transition.is_none() => {
                self.deliver_into_turn(entry, &turn_id);
            }
            Ok(None | Some(_)) => {}
            Err(err) => tracing::error!(thread = %self.thread_id, "queue read failed: {err}"),
        }
    }

    pub(super) fn context_thread(&self, id: &str) -> Option<crate::runtime::context::ThreadRecord> {
        self.store()
            .thread(&ThreadId::from_raw(id))
            .ok()
            .map(|thread| crate::runtime::context::ThreadRecord {
                thread_id: thread.thread_id.to_string(),
                title: thread.title,
                environment_id: crate::mcp::LOCAL_ENVIRONMENT.into(),
            })
    }

    fn hears_audio(&self) -> bool {
        let Ok(thread) = self.store().thread(&self.thread_id) else {
            return false;
        };
        let agents = self.shared.launcher.agents();
        agents
            .iter()
            .find(|agent| agent.agent_id == thread.agent_id)
            .and_then(|agent| agent.chosen_model(thread.model_id.as_deref(), None))
            .is_some_and(|model| model.audio_input)
    }

    fn prompt_for(&self, entry: &QueuedMessage) -> Prompt {
        let dir = self.shared.mcp.attachments.dir();
        let saved = |attachment: &s1_protocol::attachment::Attachment| {
            let path = crate::attachments::path_of(&dir, attachment);
            SavedAttachment {
                text: path.as_deref().and_then(crate::attachments::text_of),
                path,
                attachment: attachment.clone(),
            }
        };
        Prompt {
            messages: vec![entry.item_id.clone()],
            wake: crate::mcp::wake::is_wake(entry),
            text: crate::mcp::prompt::provider_text(entry, |id| self.context_thread(id)),
            attachments: entry.attachments.iter().map(saved).collect(),
            audio_input: !entry.attachments.is_empty() && self.hears_audio(),
        }
    }

    pub(super) fn deliver_message(&self, entry: &QueuedMessage, turn_id: &TurnId, at: i64) -> bool {
        match self.store().deliver_queued(entry, turn_id, at) {
            Ok(events) => {
                for (seq, event) in events {
                    self.shared.hub.publish_thread(&self.thread_id, seq, &event);
                }
                true
            }
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "deliver failed: {err}");
                false
            }
        }
    }

    fn can_dispatch(&self, item: &ItemId) -> bool {
        self.store()
            .dispatch_current(&self.thread_id, item)
            .unwrap_or_else(|error| {
                tracing::warn!(%error,"dispatch validation failed");
                false
            })
    }

    pub(super) fn deliver_into_turn(&mut self, entry: QueuedMessage, turn_id: &TurnId) -> bool {
        if !self.can_dispatch(&entry.item_id) {
            return false;
        }
        let prompt = self.prompt_for(&entry);
        if !self.deliver_message(&entry, turn_id, now_ms()) {
            return false;
        }
        self.shared.mcp.notices.status_changed();
        self.end_stream();
        if !prompt.wake && entry.delegated_from.is_none() {
            self.cancel_secrets();
        }
        self.driver(DriverCommand::Prompt(prompt))
    }

    pub(super) fn end_turn(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        mut usage: Usage,
    ) {
        (usage.stream_ms, usage.stream_tokens) = self.generated.take().unzip();
        self.end_stream();
        self.flush();
        let Some(turn) = self.turn_id() else {
            return;
        };
        self.cancel_permissions(PermissionOutcome::Cancelled);
        self.cancel_questions();
        self.cancel_secrets();
        if let Some((code, text)) = failure {
            self.system_item(&turn, code, detail(&text));
        }
        self.finish_turn(&turn, stop, usage);
    }

    pub(super) fn finish_turn(&mut self, turn: &TurnId, stop: StopReason, mut usage: Usage) {
        let at = now_ms();
        match self.store().end_turn(turn, stop, usage.clone(), at) {
            Ok(model) => usage.model_id = model,
            Err(err) => tracing::error!(thread = %self.thread_id, "turn end save failed: {err}"),
        }
        if let Some(note) = self.background_note.take()
            && !matches!(stop, StopReason::Failed | StopReason::Cancelled)
            && let Err(error) = self
                .store()
                .delivered_background_note(&self.thread_id, turn, note)
        {
            tracing::error!(thread = %self.thread_id, %error, "background note delivery save failed");
        }
        if let Some(engine) = self.shared.engine.upgrade() {
            engine.browsers.release_agent(&self.thread_id);
        }
        self.capture_checkpoint(turn);
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        #[cfg(windows)]
        let reservation = (
            self.cwd.clone(),
            shared.checkout_lock(&self.cwd).try_lock_owned().ok(),
        );
        tokio::spawn(async move {
            #[cfg(windows)]
            let result = {
                let guard = match reservation {
                    (_, Some(guard)) => guard,
                    (cwd, None) => shared.checkout_lock(&cwd).lock_owned().await,
                };
                crate::git::thread_status::refresh_thread_reserved(&shared, &thread, Some(guard))
                    .await
            };
            #[cfg(not(windows))]
            let result = crate::git::thread_status::refresh_thread(&shared, &thread).await;
            if let Err(error) = result {
                tracing::debug!(%thread, "unable to refresh Git status: {error}");
            }
        });
        if let Some((item_id, entries)) = self.plan.take() {
            let item = plan_item(item_id, turn.clone(), ItemStatus::Completed, entries, at);
            self.emit(ThreadEvent::Plan { item });
        }
        self.emit(ThreadEvent::TurnEnded {
            turn_id: turn.clone(),
            stop_reason: stop,
            at,
            usage,
        });
        self.turn = None;
        self.provider_work = None;
        self.interrupting = false;
        if std::mem::take(&mut self.mirroring) {
            self.report_to_parent(stop);
        }
        self.tools.retain(|_, tool| tool.background);
        self.ended_text.clear();
        self.dirty_tools.clear();
        self.approved_tools.clear();
        if std::mem::take(&mut self.reload_pending) {
            self.drop_conn(Some(LossCause::Exit));
        }
        self.set_status(match stop {
            StopReason::Cancelled => ThreadStatus::Cancelled,
            StopReason::Failed => ThreadStatus::Failed,
            StopReason::EndTurn
            | StopReason::MaxTokens
            | StopReason::MaxTurnRequests
            | StopReason::Refusal => ThreadStatus::Completed,
        });
        self.shared.worktree_sizes.invalidate(&self.cwd);
        self.request_checkout_cleanup();
        self.shared.mcp.notices.turn_ended(&self.thread_id, stop);
    }

    pub(super) async fn checkpoint_baseline(&self, turn: &TurnId) {
        match self.store().turn_ordinal(turn) {
            Ok((thread, ordinal)) => {
                self.shared
                    .checkpoints
                    .baseline(self.store(), &thread, &self.cwd, ordinal.saturating_sub(1))
                    .await;
            }
            Err(err) => {
                tracing::warn!(thread = %self.thread_id, "checkpoint turn lookup failed: {err}")
            }
        }
    }

    pub(super) fn capture_checkpoint(&self, turn: &TurnId) {
        self.shared.checkpoints.spawn_capture(
            self.shared.store.clone(),
            turn.clone(),
            self.cwd.clone(),
        );
    }

    pub(super) async fn roll_back(
        &mut self,
        params: &s1_protocol::checkpoint::CheckpointRollbackParams,
    ) -> Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError> {
        let (_, _reservation) = self.shared.reserve_thread(&self.thread_id).await?;
        if self.turn.is_some() || self.store().queue_len(&self.thread_id)? > 0 {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        let current = shared.store.thread(&thread)?;
        if current.worktree_removed {
            return Err(RpcError::not_found("worktree", &thread));
        }
        let cwd = match current.worktree_path {
            Some(path) => PathBuf::from(path),
            None => PathBuf::from(shared.store.project(&current.project_id)?.workspace_root),
        };
        crate::checkpoint::rollback::roll_back(&shared, &thread, &cwd, params, || {
            self.reset_driver()
        })
        .await
    }
}

impl Runtime {
    async fn remember_local_branch(&self) {
        if let Ok(thread) = self.store().thread(&self.thread_id)
            && thread.worktree_path.is_none()
            && let Ok(path) = self.shared.checkout_path(&self.thread_id)
            && let Some(branch) = crate::git::repo::current_branch(&path).await
            && let Err(error) = self
                .store()
                .remember_local_checkout_branch(&self.thread_id, Some(&branch))
        {
            tracing::warn!(thread = %self.thread_id, %error, "could not remember the thread's checkout branch");
        }
    }
}

fn joined(prompts: Vec<Prompt>) -> Prompt {
    let texts: Vec<_> = prompts.iter().map(|prompt| prompt.text.as_str()).collect();
    Prompt {
        text: texts.join("\n\n"),
        wake: prompts.iter().all(|prompt| prompt.wake),
        audio_input: prompts.iter().any(|prompt| prompt.audio_input),
        messages: prompts
            .iter()
            .flat_map(|prompt| prompt.messages.clone())
            .collect(),
        attachments: prompts
            .into_iter()
            .flat_map(|prompt| prompt.attachments)
            .collect(),
    }
}

pub(super) fn start_failure(agent_id: &str, error: &StartError) -> (RpcError, SystemCode) {
    let (code, system) = match error {
        StartError::NotInstalled(_) => {
            return (
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent_id.to_owned()),
                SystemCode::AgentNotInstalled,
            );
        }
        StartError::AuthRequired(_) => {
            (ErrorCode::AgentAuthRequired, SystemCode::AgentAuthRequired)
        }
        StartError::Failed(_) => (ErrorCode::AgentStartFailed, SystemCode::AgentError),
    };
    (
        RpcError::new(code)
            .with("agent_id", agent_id.to_owned())
            .with("detail", error.to_string()),
        system,
    )
}

#[cfg(test)]
mod tracked_folder_tests {
    use super::*;
    use s1_protocol::model::ProjectTrackedFolder;

    #[test]
    fn only_workspace_threads_get_existing_external_directories() {
        let dir = tempfile::tempdir().unwrap();
        let base = canonicalize(dir.path()).unwrap();
        let root = base.join("workspace");
        let inside = root.join("inside");
        let outside = base.join("workspace-sibling");
        let file = base.join("file");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(&file, "").unwrap();
        let paths = vec![outside.clone(), inside, base.join("missing"), file];
        let expected = vec![outside.clone()];
        #[cfg(unix)]
        let (paths, expected) = {
            let (mut paths, mut expected) = (paths, expected);
            let alias = base.join("shared-link");
            std::os::unix::fs::symlink(&outside, &alias).unwrap();
            paths.insert(0, alias.clone());
            expected.insert(0, alias);
            (paths, expected)
        };
        let store = Store::open_in_memory().unwrap();
        let project = store
            .insert_project(
                s1_protocol::ProjectId::new(),
                root.to_str().unwrap(),
                "Workspace",
                None,
                paths
                    .into_iter()
                    .map(|path| ProjectTrackedFolder {
                        name: path.file_name().unwrap().to_str().unwrap().into(),
                        path: path.to_str().unwrap().into(),
                    })
                    .collect(),
                1,
            )
            .unwrap();
        assert_eq!(session_extra_roots(&project, None), expected);
        assert!(session_extra_roots(&project, Some("/worktree")).is_empty());
        std::fs::remove_dir(&outside).unwrap();
        assert!(session_extra_roots(&project, None).is_empty());
    }
}
