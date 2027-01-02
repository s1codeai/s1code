use super::*;
use crate::agent::launcher::Start;
use crate::mcp::Role;
use crate::store::StoreError;
use crate::workstream::chats;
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
        if !self.save_unsaved() {
            return None;
        }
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
                Ok(None) => self.shared.mcp.notices.slots_changed(&self.thread_id),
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
        let (turn_id, trigger, at) = match self.prepare_turn(&mut next) {
            Ok(prepared) => prepared,
            Err(StoreError::ThreadChanged) => return true,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, "turn insert failed: {error}");
                if let Next::Rejected(prompts) = next {
                    self.rejected = prompts;
                }
                return false;
            }
        };
        self.announce_turn(&turn_id, trigger, at);
        let selection_refused =
            selected && matches!(&next, Next::Queued(entry) if entry.transition.is_none());
        let transfer = matches!(&next, Next::Queued(entry) if entry.transfers_history() || entry.moved_from.is_some());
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
                self.may_stay_quiet = self.reports_to_a_project(&entry).then_some(at);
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

    fn with_transferred_context(&mut self, turn: &TurnId, text: String) -> String {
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

    fn reject_dispatch(&mut self, turn: &TurnId) {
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

    fn prepare_turn(
        &mut self,
        next: &mut Next,
    ) -> crate::store::StoreResult<(TurnId, TurnTrigger, Timestamp)> {
        let (turn_id, fresh, schema) = match next {
            Next::Restart(turn) => return Ok((turn.id.clone(), TurnTrigger::Restart, turn.at)),
            Next::Queued(entry) => (
                entry.turn_id.clone(),
                entry.fresh_context,
                entry.output_schema.clone(),
            ),
            Next::Rejected(..) => (TurnId::new(), false, None),
        };
        if let Err(error) = self.seed_own_history() {
            tracing::warn!(thread = %self.thread_id, %error, "subagent history seed failed");
        }
        let at = now_ms();
        match next {
            Next::Queued(entry) if entry.transition.is_some() => self.start_selected(entry, at)?,
            Next::Queued(entry) => self.store().start_queued_turn(entry, at)?,
            Next::Rejected(_) | Next::Restart(_) => {
                self.store()
                    .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)?;
            }
        }
        let fresh = fresh && matches!(next, Next::Queued(entry) if entry.fresh_context);
        self.store()
            .record_turn_request(&turn_id, fresh, schema.as_ref())?;
        if fresh {
            self.reset_driver();
        }
        Ok((turn_id, TurnTrigger::User, at))
    }

    fn start_selected(
        &mut self,
        entry: &mut QueuedMessage,
        at: Timestamp,
    ) -> crate::store::StoreResult<()> {
        let caps = self.selected_capabilities(entry);
        if let Some(thread) = self.store().start_selected_turn(entry, &caps, at)? {
            if entry.transfers_history() {
                self.reset_driver();
            }
            self.announce_selection(entry, &thread);
        } else {
            entry.transition = None;
            entry.fresh_context = false;
        }
        Ok(())
    }

    fn selected_capabilities(&self, entry: &QueuedMessage) -> s1_protocol::model::Capabilities {
        entry
            .transition
            .as_ref()
            .and_then(|change| {
                self.shared
                    .launcher
                    .capabilities(&change.handoff.to.agent_id)
            })
            .unwrap_or_default()
    }

    fn announce_selection(&self, entry: &QueuedMessage, thread: &ThreadSummary) {
        self.shared.hub.thread_upserted(thread);
        if let (Some(engine), Some(change)) = (self.shared.engine.upgrade(), &entry.transition)
            && !change.automatic
        {
            engine.remember_thread_selection(thread, !change.changes_model());
        }
    }

    fn select_for_steer(&mut self, entry: &mut QueuedMessage) -> bool {
        if entry.transition.is_none() {
            return true;
        }
        let caps = self.selected_capabilities(entry);
        match self.store().select_queued(entry, &caps, now_ms()) {
            Ok(Some(thread)) => {
                self.announce_selection(entry, &thread);
                self.follow(DriverSettings::from(&thread));
                true
            }
            Ok(None) => false,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "steered model change failed");
                false
            }
        }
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
        let mut told = None;
        if !prompt.text.trim_start().starts_with('/')
            && let Some(news) = self.project_news()
        {
            prompt.text = format!("{}\n\n{}", news.text, prompt.text);
            told = news.revision;
        }
        if self.driver(DriverCommand::Prompt(prompt)) {
            self.background_note = note;
            self.workstream_note = told;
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
        let mut extra_roots = session_extra_roots(&project, thread.worktree_path.as_deref());
        extra_roots.extend(self.workstream_folder(&thread));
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
        let work = self.shared.launcher.provider_work(&thread.agent_id);
        let work = unless_abandoned(self.abandoned.clone(), work)
            .await
            .ok_or_else(abandoned)?;
        let installation_revision = work.revision();
        self.provider_work = Some(work);
        if let Some(conn) = &self.conn {
            if conn.agent_id == thread.agent_id
                && conn.installation_revision == installation_revision
                && conn.extra_roots == extra_roots
                && !self.holds_old_context(&thread, &conn.workstream)
            {
                return Ok(());
            }
            self.drop_conn(Some(LossCause::Exit));
        }
        let mut config = self.session_config(&thread, spec.kind, extra_roots.clone());
        let rendered = self.add_workstream_context(&thread, &mut config);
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
        let handle = started(self.abandoned.clone(), start)
            .await
            .ok_or_else(abandoned)?
            .map_err(|error| start_failure(&thread.agent_id, &error))?;
        self.conn = Some(Conn {
            installation_revision,
            agent_id: thread.agent_id.clone(),
            extra_roots,
            workstream: WorkstreamView {
                rendered,
                seen: rendered,
                ..WorkstreamView::default()
            },
            steer: self
                .shared
                .launcher
                .capabilities(&thread.agent_id)
                .is_some_and(|c| c.steer),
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

    fn workstream_folder(&self, thread: &ThreadSummary) -> Option<PathBuf> {
        let home = self.shared.mcp.attachments.home();
        crate::workstream::folder::all(&home).filter(|_| thread.cloud.is_none())?;
        let project = self.store().workstream_root(&thread.thread_id).ok()??;
        let folder = crate::workstream::folder::Folder::of(&home, &project);
        folder
            .prepare()
            .inspect_err(|error| {
                tracing::warn!(thread = %self.thread_id, %error, "the project's folder is unavailable");
            })
            .ok()?;
        canonicalize(folder.root()).ok()
    }

    fn add_workstream_context(&self, thread: &ThreadSummary, config: &mut SessionConfig) -> u64 {
        let home = self.shared.mcp.attachments.home();
        match crate::workstream::prompt::context(self.store(), &home, thread) {
            Ok(Some(context)) => {
                config.instructions.extend(context.instructions);
                config.instructions_change = true;
                context.revision
            }
            Ok(None) => 0,
            Err(error) => {
                tracing::warn!(thread = %self.thread_id, %error, "project context read failed");
                0
            }
        }
    }

    fn holds_old_context(&self, thread: &ThreadSummary, view: &WorkstreamView) -> bool {
        view.uncached()
            && thread.background.is_empty()
            && crate::workstream::prompt::revision(self.store(), &thread.thread_id)
                .is_ok_and(|now| now.is_some_and(|now| now != view.rendered))
    }

    fn project_news(&mut self) -> Option<ProjectNews> {
        let role = Role::of(self.store(), &self.thread_id)
            .inspect_err(|error| {
                tracing::warn!(thread = %self.thread_id, %error, "project lookup failed");
            })
            .ok()?;
        let mut parts = match role {
            Role::Chat => return None,
            Role::ProjectLead => self.news_for_the_lead(),
            Role::ProjectChat => Vec::new(),
        };
        let (revision, changes) = self.project_changes().unzip();
        parts.extend(changes);
        (!parts.is_empty()).then(|| ProjectNews {
            revision,
            text: format!("[s1code, not the user]\n{}", parts.join("\n")),
        })
    }

    fn project_changes(&self) -> Option<(u64, String)> {
        let since = self.conn.as_ref()?.workstream.seen;
        let home = self.shared.mcp.attachments.home();
        crate::workstream::prompt::changes(self.store(), &home, &self.thread_id, since)
            .unwrap_or_else(|error| {
                tracing::warn!(thread = %self.thread_id, %error, "project changes read failed");
                None
            })
    }

    fn news_for_the_lead(&mut self) -> Vec<String> {
        let now = now_ms();
        let store = &self.shared.store;
        let wrote = store
            .user_wrote_before(&self.thread_id, self.turn.as_ref())
            .unwrap_or_else(|error| {
                tracing::warn!(thread = %self.thread_id, %error, "the user's last message could not be read");
                None
            });
        let mut parts = vec![chats::now_line(now, wrote)];
        let standings = match chats::standings(store, &self.thread_id, now) {
            Ok(standings) => standings,
            Err(error) => {
                tracing::warn!(thread = %self.thread_id, %error, "a project's chats could not be read");
                return parts;
            }
        };
        if let Some(conn) = &mut self.conn {
            let view = &mut conn.workstream;
            if *view.told.get_or_insert_default() != standings.told {
                view.told = Some(standings.told);
                parts.push(standings.text);
            }
        }
        parts
    }

    fn session_config(
        &self,
        thread: &ThreadSummary,
        kind: AgentKind,
        extra_roots: Vec<PathBuf>,
    ) -> SessionConfig {
        let mounted = match thread.cloud {
            Some(_) => None,
            None => self.shared.engine.upgrade().and_then(|engine| {
                let role = Role::of(self.store(), &thread.thread_id)
                    .inspect_err(|error| {
                        tracing::error!(thread = %self.thread_id, %error, "project lookup failed");
                    })
                    .ok()?;
                self.shared.mcp.mount(thread, role, kind, &engine.name())
            }),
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
            leads: thread.workstream.is_some(),
            instructions_change: false,
            version: None,
        }
    }

    fn steerable(&self) -> Option<TurnId> {
        if self.mirroring || self.interrupting || !self.conn.as_ref().is_some_and(|conn| conn.steer)
        {
            return None;
        }
        match self.store().steerable_turn(&self.thread_id) {
            Ok(open) => open.filter(|open| self.turn.as_ref() == Some(open)),
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "open turn read failed: {err}");
                None
            }
        }
    }

    pub(super) fn steer(&mut self) {
        let Some(turn_id) = self.steerable() else {
            return;
        };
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
                Ok(Some(entry)) if !entry.own_turn && !entry.is_maintenance() => entry,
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

    pub(super) fn steer_into(
        &mut self,
        update: &s1_protocol::ops::QueueUpdateParams,
    ) -> Result<(), RpcError> {
        let entry = self
            .store()
            .queued(&self.thread_id)?
            .into_iter()
            .find(|entry| entry.item_id == update.item_id && crate::engine::editable(entry))
            .ok_or(ErrorCode::AlreadyResolved)?;
        let target = self.steerable();
        if target.is_none()
            || target != update.target
            || entry.fresh_context
            || entry.changes_agent()
            || entry.is_maintenance()
        {
            return Err(ErrorCode::ThreadBusy.into());
        }
        if !self.can_dispatch(&entry.item_id) {
            return Err(ErrorCode::ThreadChanged.into());
        }
        self.steer_queued(&entry.turn_id);
        Ok(())
    }

    pub(super) fn steer_queued(&mut self, queued: &TurnId) {
        let Some(turn_id) = self.steerable() else {
            return;
        };
        match self.store().queued_run(&self.thread_id, queued) {
            Ok(Some(mut entry)) if !entry.changes_agent() && !entry.is_maintenance() => {
                if self.select_for_steer(&mut entry) {
                    self.deliver_into_turn(entry, &turn_id);
                }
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
                led: thread.parent_thread_id.as_ref() == Some(&self.thread_id)
                    && thread.project_chat.is_some(),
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

    fn reports_to_a_project(&self, entry: &QueuedMessage) -> bool {
        crate::mcp::wake::is_wake(entry)
            && self
                .store()
                .thread(&self.thread_id)
                .is_ok_and(|thread| thread.workstream.is_some())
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
        let at = now_ms();
        if !self.deliver_message(&entry, turn_id, at) {
            return false;
        }
        if self.reports_to_a_project(&entry) {
            self.may_stay_quiet = Some(at);
        }
        self.shared.mcp.notices.status_changed();
        if entry.is_user_authored() {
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

    pub(super) fn finish_turn(&mut self, turn: &TurnId, stop: StopReason, usage: Usage) {
        let at = now_ms();
        self.may_stay_quiet = None;
        if !self.said_nothing()
            && let Err(error) = self.store().note_reply(&self.thread_id, at)
        {
            tracing::error!(thread = %self.thread_id, %error, "reply time save failed");
        }
        if matches!(stop, StopReason::Failed | StopReason::Cancelled)
            && let Some(conn) = &mut self.conn
        {
            conn.workstream.told = None;
        }
        if let Some(conn) = &mut self.conn {
            conn.workstream.ended = Some(Instant::now());
        }
        if let Some(note) = self.background_note.take()
            && !matches!(stop, StopReason::Failed | StopReason::Cancelled)
            && let Err(error) = self
                .store()
                .delivered_background_note(&self.thread_id, turn, note)
        {
            tracing::error!(thread = %self.thread_id, %error, "background note delivery save failed");
        }
        if let Some(revision) = self.workstream_note.take()
            && !matches!(stop, StopReason::Failed | StopReason::Cancelled)
            && let Some(conn) = &mut self.conn
        {
            conn.workstream.seen = revision;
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
        let saved = self
            .emit(ThreadEvent::TurnEnded {
                turn_id: turn.clone(),
                stop_reason: stop,
                at,
                usage,
            })
            .is_some();
        self.turn = None;
        self.provider_work = None;
        self.interrupting = false;
        if std::mem::take(&mut self.mirroring) {
            self.report_to_parent(stop);
        }
        self.tools.retain(|_, tool| tool.background);
        self.ended_text.clear();
        self.next_phase = None;
        self.dirty_tools.clear();
        self.approved_tools.clear();
        if std::mem::take(&mut self.reload_pending) {
            self.drop_conn(Some(LossCause::Exit));
        }
        self.set_status(stop.into());
        self.shared.worktree_sizes.invalidate(&self.cwd);
        self.request_checkout_cleanup();
        if saved {
            self.shared.mcp.notices.turn_ended(&self.thread_id, stop);
        }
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
        if self.turn.is_some()
            || !self.save_unsaved()
            || self.store().queue_len(&self.thread_id)? > 0
        {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        let current = shared.store.thread(&thread)?;
        if current.handoff_frozen() {
            return Err(ErrorCode::ThreadBusy.into());
        }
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

fn abandoned() -> (RpcError, SystemCode) {
    (RpcError::new(ErrorCode::ThreadBusy), SystemCode::AgentError)
}

async fn unless_abandoned<T>(
    mut abandoned: watch::Receiver<bool>,
    work: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        Ok(_) = abandoned.wait_for(|abandoned| *abandoned) => None,
        done = work => Some(done),
    }
}

async fn started(
    abandoned: watch::Receiver<bool>,
    start: Start,
) -> Option<Result<s1_provider::DriverHandle, StartError>> {
    let mut start = tokio::spawn(start);
    if let Some(outcome) = unless_abandoned(abandoned, &mut start).await {
        return Some(outcome.unwrap_or_else(|error| Err(StartError::Failed(error.to_string()))));
    }
    tokio::spawn(async move {
        if let Ok(Ok(handle)) = start.await {
            let _ = handle.commands.send(DriverCommand::Shutdown);
        }
    });
    None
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
