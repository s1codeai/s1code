use super::*;

const QUIET_REPLY: &str = "NO_REPLY";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quiet {
    Possible,
    Kept,
}

impl Runtime {
    pub(super) fn on_driver_event(&mut self, event: DriverEvent) {
        match event {
            DriverEvent::Question {
                request_key,
                tool_key: _,
                questions,
            } => self.on_question(request_key, questions),
            DriverEvent::QuestionWithdrawn { request_key } => {
                self.on_question_withdrawn(&request_key)
            }
            DriverEvent::MessageQuestion { key, questions } => {
                self.on_message_question(key, questions)
            }
            DriverEvent::Subagent { key, update } => self.on_subagent(key, update),
            DriverEvent::BackgroundTasks(tasks) => {
                self.retain_commands(&tasks);
                let items = self.link_commands(&tasks);
                self.shared
                    .mcp
                    .rosters
                    .replace_linked(&self.thread_id, tasks, items);
                self.publish_background();
                self.shared.mcp.notices.status_changed();
            }
            DriverEvent::Context(report) => self.on_context(report),
            DriverEvent::Generated(generated) => self.on_generated(generated),
            DriverEvent::Limits(limits) => self.on_limits(limits),
            DriverEvent::GitStatus(status) => self.on_git_status(status.as_ref()),
            DriverEvent::Ready { native_id } => self.on_ready(&native_id),
            DriverEvent::CloudAgent { url } => self.on_cloud_agent(url),
            DriverEvent::CloudFile { path, bytes } => self.on_cloud_file(&path, &bytes),
            DriverEvent::TurnCursor { native_id } => self.on_turn_cursor(&native_id),
            DriverEvent::ResumeFailed { detail } => self.on_resume_failed(&detail),
            DriverEvent::Text {
                key,
                channel,
                delta,
            } => self.on_text(key, channel, delta),
            DriverEvent::TextDone { key, channel, text } => self.finish_text(key, channel, text),
            DriverEvent::Phase { key, phase } => self.on_phase(key, phase),
            DriverEvent::Tool {
                key,
                status,
                body,
                urgent,
            } => self.on_tool(key, status, body, urgent),
            DriverEvent::Plan { entries } => {
                if self.turn.is_some() {
                    self.upsert_plan(entries);
                }
            }
            DriverEvent::Approval(request) => self.on_approval(request),
            DriverEvent::ApprovalWithdrawn { request_key } => {
                self.on_approval_withdrawn(&request_key)
            }
            DriverEvent::SteerRejected(prompt) => {
                tracing::warn!(thread = %self.thread_id, "steer rejected, carrying it to the next turn");
                self.rejected.push(prompt);
            }
            DriverEvent::WakeStarted => self.begin_wake(),
            DriverEvent::TurnEnded {
                stop,
                failure,
                usage,
            } => self.end_turn(stop, failure, usage),
            DriverEvent::Exited { detail } => {
                self.release_exited_driver();
                self.forget_kind_allows();
                self.fail_open_turn(detail);
            }
        }
    }

    pub(super) fn retain_commands(&mut self, tasks: &[s1_provider::BackgroundTask]) {
        let removed: Vec<_> = self
            .tools
            .iter()
            .filter(|(key, tool)| {
                tool.background && !tasks.iter().any(|task| task.tool_key.as_ref() == Some(key))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in removed {
            if let Some(tool) = self.tools.get_mut(&key)
                && !tool.status.is_terminal()
            {
                tool.status = ItemStatus::Cancelled;
                self.emit_tool(&key);
            }
            self.dirty_tools.remove(&key);
            self.tools.remove(&key);
        }
    }

    fn link_commands(&mut self, tasks: &[s1_provider::BackgroundTask]) -> HashMap<String, ItemId> {
        let mut items = HashMap::new();
        for task in tasks {
            let Some(key) = &task.tool_key else { continue };
            if task.kind != s1_protocol::task::BackgroundKind::Command {
                continue;
            }
            if !self.tools.contains_key(key)
                && let Some(command) = &task.command
            {
                self.restore_command(key, command);
            }
            if let Some(tool) = self.tools.get_mut(key)
                && matches!(tool.body, ItemBody::ExecCommand { .. })
                && !tool.status.is_terminal()
            {
                tool.background = true;
                items.insert(task.task_id.clone(), tool.item_id.clone());
            }
        }
        items
    }

    fn restore_command(&mut self, key: &str, command: &str) {
        let turn_id = match self.turn_id() {
            Some(turn) => turn,
            None => match self.store().last_run(&self.thread_id) {
                Ok(Some(turn)) => turn,
                Ok(None) => return,
                Err(error) => {
                    tracing::warn!(thread = %self.thread_id, %error, "background command recovery failed");
                    return;
                }
            },
        };
        self.tools.insert(
            key.to_owned(),
            Tool {
                item_id: ItemId::new(),
                turn_id,
                background: true,
                created_at: now_ms(),
                status: ItemStatus::Running,
                body: ItemBody::ExecCommand {
                    command: command.into(),
                    cwd: None,
                    exit_code: None,
                    duration_ms: None,
                    output: Default::default(),
                },
                settled: false,
            },
        );
        self.emit_tool(key);
    }

    pub(super) fn publish_background(&self) {
        crate::mcp::roster::publish(
            &self.shared.store,
            &self.shared.hub,
            &self.shared.mcp.rosters,
            &self.thread_id,
        );
    }

    pub(super) fn on_context(&self, mut report: s1_protocol::context::ContextReport) {
        report.updated_at = now_ms();
        self.record_context(Some(&report));
    }

    fn record_context(&self, report: Option<&s1_protocol::context::ContextReport>) {
        match self.store().set_context_report(&self.thread_id, report) {
            Ok(thread) => {
                self.shared.hub.thread_upserted(&thread);
            }
            Err(error) => tracing::warn!(%error, "failed to record context usage"),
        }
    }

    pub(super) fn on_generated(&mut self, generated: s1_provider::Generated) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        let (ms, tokens) = self.generated.unwrap_or_default();
        let ms = ms.saturating_add(generated.ms);
        let tokens = tokens.saturating_add(generated.tokens);
        self.generated = Some((ms, tokens));
        match self
            .store()
            .record_turn_pace(&turn_id, generated.model.as_deref(), ms, tokens)
        {
            Ok(model_id) => {
                self.emit(ThreadEvent::TurnProgress {
                    turn_id,
                    model_id,
                    stream_ms: ms,
                    stream_tokens: tokens,
                });
            }
            Err(error) => {
                tracing::warn!(thread = %self.thread_id, %error, "failed to record the output speed");
            }
        }
    }

    pub(super) fn on_limits(&self, limits: s1_protocol::model::UsageLimits) {
        if let Some(conn) = &self.conn
            && self.shared.launcher.record_limits(&conn.agent_id, limits)
        {
            self.shared.hub.publish_env(&EnvEvent::AgentsChanged {
                agents: self.shared.launcher.agents(),
            });
        }
    }

    pub(super) fn on_git_status(&self, status: Option<&s1_protocol::model::GitStatus>) {
        match self.store().set_git_status(&self.thread_id, status) {
            Ok(Some(thread)) => {
                self.shared.hub.thread_upserted(&thread);
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "failed to record workspace Git status"),
        }
        if status.is_some_and(|status| status.pr.is_some())
            && let Some(engine) = self.shared.engine.upgrade()
        {
            engine.pr_watches.refresh();
        }
    }

    pub(super) fn on_ready(&self, native_id: &str) {
        if let Err(err) = self
            .store()
            .set_agent_session(&self.thread_id, Some(native_id))
        {
            tracing::error!(thread = %self.thread_id, "agent session save failed: {err}");
        }
    }

    pub(super) fn on_turn_cursor(&self, native_id: &str) {
        if let Some(turn) = self.turn_id()
            && let Err(err) = self.store().set_turn_cursor(&turn, native_id)
        {
            tracing::error!(thread = %self.thread_id, "turn cursor save failed: {err}");
        }
        self.clear_resume_point();
    }

    pub(super) fn on_resume_failed(&mut self, detail: &str) {
        tracing::warn!(thread = %self.thread_id, "resume failed: {detail}");
        self.clear_resume_point();
        let turn = self.turn_id().unwrap_or_default();
        let item = Item::new(
            turn,
            ItemStatus::Completed,
            ItemBody::ContextReset {
                reason: ContextResetReason::ResumeFailed,
                handoff: None,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::ContextReset { item });
        self.record_context(None);
    }

    pub(super) fn clear_resume_point(&self) {
        if let Err(err) = self.store().set_resume_at(&self.thread_id, None) {
            tracing::error!(thread = %self.thread_id, "resume point clear failed: {err}");
        }
    }

    pub(super) fn on_text(&mut self, key: String, channel: DeltaChannel, delta: String) {
        if self.turn.is_none() {
            return;
        }
        self.stream_text(channel, delta, Some(key));
    }

    pub(super) fn on_driver_closed(&mut self) {
        self.release_exited_driver();
        self.fail_open_turn(String::new());
    }

    pub(super) fn release_exited_driver(&mut self) {
        self.drop_conn(Some(LossCause::Exit));
    }

    pub(super) fn release_background(&self, cause: LossCause) {
        if let Err(error) =
            self.shared
                .mcp
                .rosters
                .release(self.store(), &self.shared.hub, &self.thread_id, cause)
        {
            tracing::error!(thread = %self.thread_id, %error, "background work release failed");
        }
    }

    pub(super) fn fail_open_turn(&mut self, detail: String) {
        if self.turn.is_some() {
            self.end_turn(
                StopReason::Failed,
                Some((SystemCode::AgentExited, detail)),
                Usage::default(),
            );
        }
    }

    pub(super) fn upsert_plan(&mut self, entries: Vec<PlanEntry>) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        if let Some((_, previous)) = &self.plan
            && *previous == entries
        {
            return;
        }
        let item_id = self
            .plan
            .as_ref()
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        let item = plan_item(
            item_id.clone(),
            turn_id,
            ItemStatus::Running,
            entries.clone(),
            now_ms(),
        );
        self.emit(ThreadEvent::Plan { item });
        self.plan = Some((item_id, entries));
    }

    pub(super) fn arm(&mut self, after: Duration) {
        let at = Instant::now() + after;
        self.flush_at = Some(match self.flush_at {
            Some(existing) if existing <= at => existing,
            _ => at,
        });
    }

    pub(super) fn stream_text(&mut self, channel: DeltaChannel, text: String, key: Option<String>) {
        if text.is_empty() {
            return;
        }
        let switch = self
            .stream
            .as_ref()
            .is_some_and(|s| s.channel != channel || (key.is_some() && s.key != key));
        if switch {
            self.end_stream();
        }
        let first = self.stream.is_none();
        if first {
            let Some(turn_id) = self.turn_id() else {
                return;
            };
            let body = match channel {
                DeltaChannel::Message => ItemBody::AgentMsg {
                    text: String::new(),
                },
                DeltaChannel::Thought => ItemBody::Thought {
                    text: String::new(),
                    duration_ms: None,
                },
            };
            let mut item = Item::new(turn_id, ItemStatus::Running, body, now_ms());
            item.phase = self
                .next_phase
                .take_if(|(known, _)| key.as_ref() == Some(known))
                .map(|(_, phase)| phase);
            self.stream = Some(Stream {
                phase_told: item.phase.is_none(),
                item,
                channel,
                key,
                started: Instant::now(),
            });
        }
        if let Some(stream) = &mut self.stream {
            if let ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. } =
                &mut stream.item.body
            {
                acc.push_str(&text);
            }
            stream.item.updated_at = now_ms();
        }
        self.pending_delta.push_str(&text);
        if first {
            self.flush_delta();
        } else {
            self.arm(DELTA_FLUSH);
        }
    }

    pub(super) fn finish_text(&mut self, key: String, channel: DeltaChannel, text: Option<String>) {
        if self.turn.is_none() {
            return;
        }
        let streaming = self
            .stream
            .as_ref()
            .is_some_and(|s| s.key.as_deref() == Some(key.as_str()));
        if !streaming {
            if self.ended_text.contains_key(&key) {
                self.correct_ended_text(&key, text);
            } else if let Some(text) = text.filter(|t| !t.is_empty()) {
                self.stream_text(channel, text, Some(key));
                self.end_stream();
            }
            return;
        }
        self.flush_delta();
        if let Some(final_text) = text
            && let Some(stream) = &mut self.stream
            && let ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. } =
                &mut stream.item.body
            && *acc != final_text
        {
            *acc = final_text;
        }
        self.end_stream();
    }

    fn correct_ended_text(&mut self, key: &str, text: Option<String>) {
        let (Some(final_text), Some(item)) = (text, self.ended_text.get_mut(key)) else {
            return;
        };
        let (ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. }) =
            &mut item.body
        else {
            return;
        };
        if *acc == final_text {
            return;
        }
        *acc = final_text;
        item.updated_at = now_ms();
        let item = item.clone();
        self.publish_message(item);
    }

    fn on_phase(&mut self, key: String, phase: MessagePhase) {
        if self.turn.is_none() {
            return;
        }
        let streaming = self
            .stream
            .as_mut()
            .filter(|stream| stream.key.as_ref() == Some(&key));
        match streaming {
            Some(stream) if stream.item.phase == Some(phase) => {}
            Some(stream) => {
                stream.item.phase = Some(phase);
                stream.phase_told = false;
                self.arm(DELTA_FLUSH);
            }
            None if self.ended_text.contains_key(&key) => self.place_ended_text(&key, phase),
            None => self.next_phase = Some((key, phase)),
        }
    }

    fn place_ended_text(&mut self, key: &str, phase: MessagePhase) {
        let Some(item) = self.ended_text.get_mut(key) else {
            return;
        };
        if item.phase == Some(phase) {
            return;
        }
        item.phase = Some(phase);
        item.updated_at = now_ms();
        let item = item.clone();
        self.emit(ThreadEvent::for_item(item));
    }

    fn set_aside_quiet_notes(&mut self, since: Timestamp) {
        let mut notes: Vec<_> = self
            .ended_text
            .iter()
            .filter(|(_, item)| {
                item.created_at >= since
                    && item.phase.is_none()
                    && matches!(&item.body, ItemBody::AgentMsg { text } if !substantial(text))
            })
            .map(|(key, item)| (item.created_at, key.clone()))
            .collect();
        notes.sort();
        for (_, key) in notes {
            self.place_ended_text(&key, MessagePhase::Commentary);
        }
    }

    pub(super) fn publish_message(&mut self, item: Item) {
        if let ItemBody::AgentMsg { text } = &item.body
            && self.mirroring
            && !text.trim().is_empty()
        {
            self.last_message = Some(text.clone());
        }
        self.emit(ThreadEvent::for_item(item));
    }

    pub(super) fn said_nothing(&mut self) -> bool {
        std::mem::take(&mut self.kept_quiet)
            && !self.ended_text.values().any(|item| {
                matches!(item.body, ItemBody::AgentMsg { .. })
                    && item.phase != Some(MessagePhase::Commentary)
            })
    }

    fn reply_against_quiet(&self) -> Option<Quiet> {
        let stream = self.stream.as_ref()?;
        let ItemBody::AgentMsg { text } = &stream.item.body else {
            return None;
        };
        let text = text.trim();
        if !QUIET_REPLY.starts_with(text) || self.quiet_since().is_none() {
            return None;
        }
        Some(if text == QUIET_REPLY {
            Quiet::Kept
        } else {
            Quiet::Possible
        })
    }

    fn quiet_since(&self) -> Option<Timestamp> {
        self.may_stay_quiet.or_else(|| {
            let turn = self.turn.as_ref()?;
            self.store()
                .asked_in(&self.thread_id, turn)
                .inspect_err(|error| {
                    tracing::warn!(thread = %self.thread_id, %error, "open questions read failed");
                })
                .ok()?
        })
    }

    pub(super) fn flush_delta(&mut self) {
        if self.reply_against_quiet().is_none() {
            self.write_delta();
        }
    }

    fn write_delta(&mut self) {
        if let Some(stream) = self.stream.as_mut().filter(|stream| !stream.phase_told) {
            stream.phase_told = true;
            self.pending_delta.clear();
            let item = stream.item.clone();
            self.emit(ThreadEvent::for_item(item));
            return;
        }
        if self.pending_delta.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.pending_delta);
        let Some(stream) = &self.stream else { return };
        let event = ThreadEvent::AgentDelta {
            item_id: stream.item.item_id.clone(),
            turn_id: stream.item.turn_id.clone(),
            channel: stream.channel,
            text,
        };
        let appended =
            self.store()
                .append_with_item(&self.thread_id, &event, Some(&stream.item), now_ms());
        self.publish(&self.thread_id, appended, &event, "delta append");
    }

    pub(super) fn flush(&mut self) {
        self.flush_at = None;
        self.flush_delta();
        let dirty: Vec<String> = self.dirty_tools.drain().collect();
        for key in dirty {
            self.emit_tool(&key);
        }
    }

    pub(super) fn end_stream(&mut self) {
        if self.reply_against_quiet() == Some(Quiet::Kept)
            && let Some(since) = self.quiet_since()
        {
            self.pending_delta.clear();
            self.stream = None;
            self.set_aside_quiet_notes(since);
            self.kept_quiet = true;
            return;
        }
        self.write_delta();
        let Some(mut stream) = self.stream.take() else {
            return;
        };
        stream.item.status = ItemStatus::Completed;
        stream.item.updated_at = now_ms();
        if let ItemBody::Thought { duration_ms, .. } = &mut stream.item.body {
            *duration_ms = Some(stream.started.elapsed().as_millis() as u64);
        }
        if let Some(key) = stream.key {
            self.ended_text.insert(key, stream.item.clone());
        }
        self.publish_message(stream.item);
    }

    pub(super) fn on_tool(
        &mut self,
        key: String,
        status: ItemStatus,
        mut body: ItemBody,
        urgent: bool,
    ) {
        let background = self.tools.get(&key).filter(|tool| tool.background);
        if background.is_some_and(|tool| {
            tool.status.is_terminal() || !matches!(body, ItemBody::ExecCommand { .. })
        }) {
            return;
        }
        let Some(turn_id) = background
            .map(|tool| tool.turn_id.clone())
            .or_else(|| self.turn_id())
        else {
            return;
        };
        if let ItemBody::Generic { input, result, .. } = &mut body {
            if let Some(input) = input {
                crate::workbench::tool_input::bound(input);
            }
            if let Some(result) = result {
                crate::workbench::tool_images::retain_served_bytes(result);
            }
        }
        if matches!(&body, ItemBody::Generic { tool, .. } if tool == s1_protocol::item::COMPACTION_TOOL)
            && let Some(conn) = &mut self.conn
        {
            conn.workstream.compact();
        }
        let known = self.tools.contains_key(&key);
        if !known {
            self.end_stream();
        }
        let entry = self.tools.entry(key.clone()).or_insert_with(|| Tool {
            item_id: ItemId::new(),
            turn_id,
            background: false,
            created_at: now_ms(),
            status,
            body: body.clone(),
            settled: false,
        });
        entry.status = status;
        entry.body = body;
        if urgent || !known {
            self.dirty_tools.remove(&key);
            self.emit_tool(&key);
        } else {
            self.dirty_tools.insert(key);
            self.arm(TOOL_FLUSH);
        }
    }

    pub(super) fn emit_tool(&mut self, key: &str) {
        let approved = self.approved_tools.contains(key) && !self.has_pending_permission(key);
        let Some(tool) = self.tools.get(key) else {
            return;
        };
        let background = tool.background;
        let remote_task = match &tool.body {
            ItemBody::Delegation {
                task_id,
                child_environment_id: Some(_),
                ..
            } => Some(task_id.clone()),
            _ => None,
        };
        let mut status = tool.status;
        if status == ItemStatus::Pending && approved {
            status = ItemStatus::Running;
        }
        let body = match self.subagents.get(key) {
            Some(child) => self.linked_body(
                child,
                self.shared.mcp.rosters.native_running(&self.thread_id, key),
                status,
                &tool.body,
            ),
            None => tool.body.clone(),
        };
        let item = Item {
            item_id: tool.item_id.clone(),
            turn_id: tool.turn_id.clone(),
            status,
            body,
            created_at: tool.created_at,
            updated_at: now_ms(),
            ordinal: None,
            phase: None,
            omits_steps: false,
        };
        let item_id = item.item_id.clone();
        if let Some(seq) = self.emit(ThreadEvent::for_item(item))
            && (status.is_terminal() || background)
            && let Err(err) = self
                .store()
                .compact_item_events(&self.thread_id, &item_id, seq)
        {
            tracing::error!(thread = %self.thread_id, "item compaction failed: {err}");
        }
        if let Some(task_id) = remote_task
            && let Some(engine) = self.shared.engine.upgrade()
            && let Err(error) = engine.refresh_remote_item(&self.thread_id, &task_id)
        {
            tracing::error!(thread=%self.thread_id,%task_id,%error,"remote task update failed");
        }
        self.settle_tool(key, status);
    }

    fn settle_tool(&mut self, key: &str, status: ItemStatus) {
        let Some(tool) = self
            .tools
            .get_mut(key)
            .filter(|tool| status.is_terminal() && !tool.settled)
        else {
            return;
        };
        tool.settled = true;
        if let Some(engine) = self.shared.engine.upgrade() {
            engine.link_created_pull_requests(&self.thread_id, &tool.body);
        }
    }
}
