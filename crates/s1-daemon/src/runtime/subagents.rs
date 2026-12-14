use super::*;

impl Runtime {
    pub(super) fn on_subagent(&mut self, key: String, update: SubagentUpdate) {
        let known = self.subagents.contains_key(&key);
        let Some(child) = self.subagent_thread(&key, &update) else {
            return;
        };
        let rosters = &self.shared.mcp.rosters;
        let ended = matches!(&update, SubagentUpdate::Event(event) if matches!(**event, DriverEvent::TurnEnded { .. }));
        let mut changed = false;
        if ended {
            changed = rosters.end_native(&self.thread_id, &key);
        } else if !rosters.native_running(&self.thread_id, &key) {
            match self.store().thread(&child) {
                Ok(summary) => {
                    rosters.start_native(
                        &self.thread_id,
                        s1_protocol::task::BackgroundWork::subagent(
                            key.clone(),
                            Some(child.clone()),
                            summary.title,
                            now_ms(),
                        ),
                    );
                    changed = true;
                }
                Err(error) => {
                    tracing::warn!(thread = %child, %error, "subagent background lookup failed")
                }
            }
        }
        if let SubagentUpdate::Event(event) = &update
            && let DriverEvent::TextDone {
                channel: DeltaChannel::Message,
                text: Some(text),
                ..
            }
            | DriverEvent::Tool {
                body:
                    ItemBody::ExecCommand { command: text, .. }
                    | ItemBody::EditDiff { path: text, .. }
                    | ItemBody::ReadSearch { target: text, .. },
                ..
            } = &**event
        {
            changed |= rosters.progress(&self.thread_id, &key, text);
        }
        if changed {
            self.publish_background();
        }
        if !known && self.tools.contains_key(&key) {
            self.emit_tool(&key);
        }
        if matches!(update, SubagentUpdate::Started { .. }) {
            return;
        }
        handle(&self.shared, &child).send(Command::Mirror {
            parent: self.thread_id.clone(),
            proxy: self.conn.as_ref().map(|c| c.commands.clone()),
            update,
        });
    }

    pub(super) fn subagent_thread(
        &mut self,
        key: &str,
        update: &SubagentUpdate,
    ) -> Option<ThreadId> {
        if let Some(child) = self.subagents.get(key) {
            return Some(child.clone());
        }
        let (title, model) = match update {
            SubagentUpdate::Started { title, model } => (title.clone(), model.clone()),
            SubagentUpdate::Prompt(_) | SubagentUpdate::Event(_) => (None, None),
        };
        let parent = self.store().thread(&self.thread_id).ok()?;
        let title = title
            .or_else(|| match self.tools.get(key).map(|t| &t.body) {
                Some(ItemBody::Generic { target, .. }) => target.clone(),
                _ => None,
            })
            .unwrap_or_default();
        let created = self.store().create_thread(
            NewThread {
                title,
                model_id: model.or(parent.model_id.clone()),
                effort: None,
                service_tier: None,
                ..NewThread::child_of(&parent, Actor::Agent, CreationSource::Provider)
            },
            now_ms(),
        );
        let child = match created {
            Ok(child) => child,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "subagent thread create failed: {err}");
                return None;
            }
        };
        let placed = self.store().inherit_checkout(&child.thread_id, &parent);
        self.shared
            .hub
            .thread_upserted(placed.as_ref().unwrap_or(&child));
        self.subagents
            .insert(key.to_owned(), child.thread_id.clone());
        Some(child.thread_id)
    }

    pub(super) fn linked_body(
        &self,
        child: &ThreadId,
        working: bool,
        status: ItemStatus,
        body: &ItemBody,
    ) -> ItemBody {
        let ItemBody::Generic {
            action: ActionCode::Delegate,
            target,
            result,
            ..
        } = body
        else {
            return body.clone();
        };
        let task_status = match status {
            ItemStatus::Pending => DelegationStatus::Starting,
            ItemStatus::Failed => DelegationStatus::Failed,
            ItemStatus::Cancelled => DelegationStatus::Cancelled,
            ItemStatus::Completed if !working => DelegationStatus::Completed,
            ItemStatus::Running | ItemStatus::Completed => DelegationStatus::Running,
        };
        ItemBody::Delegation {
            task_id: TaskId::from_raw(""),
            child_thread_id: Some(child.clone()),
            agent_id: self
                .store()
                .thread(&self.thread_id)
                .map(|t| t.agent_id)
                .unwrap_or_default(),
            task: target.clone().unwrap_or_default(),
            task_status,
            conclusion: result
                .as_ref()
                .and_then(Value::as_str)
                .filter(|_| !working)
                .map(str::to_owned),
        }
    }

    pub(super) fn report_to_parent(&mut self, stop: StopReason) {
        let message = self.last_message.take();
        let Some(parent) = self
            .store()
            .thread(&self.thread_id)
            .ok()
            .and_then(|t| t.parent_thread_id)
        else {
            return;
        };
        let mut item = match self.store().latest_delegation(&parent, &self.thread_id) {
            Ok(Some(item)) => item,
            Ok(None) => return,
            Err(error) => {
                tracing::error!(thread = %parent, %error, "subagent delegation lookup failed");
                return;
            }
        };
        let (status, settled) = match stop {
            StopReason::Failed => (ItemStatus::Failed, DelegationStatus::Failed),
            StopReason::Cancelled => (ItemStatus::Cancelled, DelegationStatus::Cancelled),
            StopReason::EndTurn
            | StopReason::MaxTokens
            | StopReason::MaxTurnRequests
            | StopReason::Refusal => (ItemStatus::Completed, DelegationStatus::Completed),
        };
        if let ItemBody::Delegation {
            task_status,
            conclusion,
            ..
        } = &mut item.body
        {
            *task_status = settled;
            if message.is_some() {
                *conclusion = message;
            }
        }
        item.status = status;
        item.updated_at = now_ms();
        let event = ThreadEvent::for_item(item);
        let appended = self.store().append(&parent, &event, now_ms());
        self.publish(&parent, appended, &event, "subagent row update");
    }

    pub(super) fn end_subagents(&mut self) {
        let ended = DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            failure: None,
            usage: Usage::default(),
        };
        for (key, child) in self.subagents.drain() {
            if !self
                .shared
                .mcp
                .rosters
                .native_running(&self.thread_id, &key)
            {
                continue;
            }
            if let Some(runtime) = self.shared.runtimes.locked().get(&child) {
                runtime.send(Command::Mirror {
                    parent: self.thread_id.clone(),
                    proxy: None,
                    update: SubagentUpdate::Event(Box::new(ended.clone())),
                });
            }
        }
    }

    pub(super) fn on_mirror(
        &mut self,
        parent: ThreadId,
        proxy: Option<mpsc::UnboundedSender<DriverCommand>>,
        update: SubagentUpdate,
    ) {
        if self.turn.is_some() && !self.mirroring {
            return;
        }
        if proxy.is_some() {
            self.proxy = proxy;
        }
        match update {
            SubagentUpdate::Started { .. } => {}
            SubagentUpdate::Prompt(text) => {
                self.begin_mirror();
                self.mirror_prompt(parent, text);
            }
            SubagentUpdate::Event(event) => match *event {
                DriverEvent::TurnEnded { .. } if self.turn.is_none() => {}
                DriverEvent::Ready { .. }
                | DriverEvent::ResumeFailed { .. }
                | DriverEvent::TurnCursor { .. }
                | DriverEvent::Exited { .. }
                | DriverEvent::SteerRejected { .. }
                | DriverEvent::WakeStarted
                | DriverEvent::BackgroundTasks(_)
                | DriverEvent::GitStatus(_)
                | DriverEvent::Limits(_)
                | DriverEvent::Subagent { .. } => {}
                event @ (DriverEvent::Text { .. }
                | DriverEvent::TextDone { .. }
                | DriverEvent::Tool { .. }
                | DriverEvent::Plan { .. }
                | DriverEvent::Approval(_)
                | DriverEvent::ApprovalWithdrawn { .. }
                | DriverEvent::TurnEnded { .. }
                | DriverEvent::Context(_)
                | DriverEvent::Question { .. }
                | DriverEvent::QuestionWithdrawn { .. }) => {
                    self.begin_mirror();
                    self.on_driver_event(event);
                }
            },
        }
    }

    pub(super) fn begin_mirror(&mut self) {
        if self.open_driver_turn() {
            self.mirroring = true;
        }
    }

    pub(super) fn begin_wake(&mut self) {
        if self.mirroring || self.conn.is_none() {
            return;
        }
        self.open_driver_turn();
    }

    fn open_driver_turn(&mut self) -> bool {
        if self.turn.is_some() {
            return false;
        }
        let turn_id = TurnId::new();
        let at = now_ms();
        if let Err(err) = self
            .store()
            .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)
        {
            tracing::error!(thread = %self.thread_id, "driver-started turn insert failed: {err}");
            return false;
        }
        self.announce_turn(&turn_id, TurnTrigger::User, at);
        self.turn = Some(turn_id);
        self.output_window = None;
        self.last_message = None;
        self.set_status(ThreadStatus::Running);
        true
    }

    pub(super) fn mirror_prompt(&mut self, parent: ThreadId, text: String) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        self.end_stream();
        let agent_id = self
            .store()
            .thread(&parent)
            .map(|t| t.agent_id)
            .unwrap_or_default();
        let item = Item::new(
            turn_id,
            ItemStatus::Completed,
            ItemBody::UserMsg {
                text,
                client_msg_id: None,
                delegated_from: Some(DelegatedFrom {
                    parent_thread_id: parent,
                    agent_id,
                }),
                attachments: Vec::new(),
                context: None,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::for_item(item));
    }

    pub(super) fn seed_own_history(&self) {
        let Ok(thread) = self.store().thread(&self.thread_id) else {
            return;
        };
        if thread.creation_source != CreationSource::Provider
            || self
                .store()
                .agent_session(&self.thread_id)
                .ok()
                .flatten()
                .is_some()
        {
            return;
        }
        let Some(source_run_id) = self.store().last_run(&self.thread_id).ok().flatten() else {
            return;
        };
        let transfer = ContextTransfer::pending(
            TransferKind::Fork,
            &self.thread_id,
            &self.thread_id,
            Some(source_run_id),
            Actor::System,
            now_ms(),
        );
        if let Err(err) = self.store().insert_transfer(&transfer) {
            tracing::warn!(thread = %self.thread_id, "subagent history seed failed: {err}");
        }
    }
}
