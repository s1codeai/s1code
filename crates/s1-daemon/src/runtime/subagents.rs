use s1_protocol::tool_result::failure_text;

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
        handle(&self.shared, &child).send(Command::Mirror {
            parent: self.thread_id.clone(),
            parent_item: self.tools.get(&key).map(|tool| tool.item_id.clone()),
            proxy: self.conn.as_ref().map(|conn| Proxy {
                key,
                commands: conn.commands.clone(),
            }),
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
        let (launch, title, model) = match update {
            SubagentUpdate::Started { title, model } => (key, title.clone(), model.clone()),
            SubagentUpdate::Resumed { launch_key } => (launch_key.as_str(), None, None),
            SubagentUpdate::Prompt(_) | SubagentUpdate::Event(_) => (key, None, None),
        };
        if let Some(child) = self.subagents.get(launch).cloned() {
            self.subagents.insert(key.to_owned(), child.clone());
            return Some(child);
        }
        let title = title
            .or_else(|| match self.tools.get(key).map(|t| &t.body) {
                Some(ItemBody::Generic { target, .. }) => target.clone(),
                _ => None,
            })
            .unwrap_or_default();
        let created = self.store().thread(&self.thread_id).and_then(|parent| {
            self.store()
                .native_child(&parent, launch, title, model, now_ms())
        });
        let child = match created {
            Ok(child) => child,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "subagent thread create failed: {err}");
                return None;
            }
        };
        self.shared.hub.thread_upserted(&child);
        if launch != key {
            self.subagents
                .insert(launch.to_owned(), child.thread_id.clone());
        }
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
            action: ActionCode::Call | ActionCode::Delegate,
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
            child_environment_id: None,
            agent_id: self
                .store()
                .thread(&self.thread_id)
                .map(|t| t.agent_id)
                .unwrap_or_default(),
            task: target.clone().unwrap_or_default(),
            task_status,
            conclusion: match (status, result) {
                (ItemStatus::Failed, Some(result)) => failure_text(result),
                (_, Some(Value::String(text))) if !working => Some(text.clone()),
                _ => None,
            },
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
        let row = match self.mirror_item.take() {
            Some(id) => self.store().item(&parent, &id),
            None => self.store().latest_delegation(&parent, &self.thread_id),
        };
        let mut item = match row {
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
        let ItemBody::Delegation {
            task_status,
            conclusion,
            child_thread_id,
            ..
        } = &mut item.body
        else {
            return;
        };
        if child_thread_id.as_ref() != Some(&self.thread_id) {
            return;
        }
        *task_status = settled;
        if message.is_some() {
            *conclusion = message;
        }
        item.status = status;
        item.updated_at = now_ms();
        let mut event = ThreadEvent::for_item(item);
        let appended = self.store().append_live(&parent, &mut event, now_ms());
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
                    parent_item: None,
                    proxy: None,
                    update: SubagentUpdate::Event(Box::new(ended.clone())),
                });
            }
        }
    }

    pub(super) fn on_mirror(
        &mut self,
        parent: ThreadId,
        parent_item: Option<ItemId>,
        proxy: Option<Proxy>,
        update: SubagentUpdate,
    ) {
        if self.turn.is_some() && !self.mirroring {
            return;
        }
        if proxy.is_some() {
            self.proxy = proxy;
        }
        match update {
            SubagentUpdate::Started { .. } | SubagentUpdate::Resumed { .. } => {
                self.begin_mirror(parent_item);
            }
            SubagentUpdate::Prompt(text) => {
                self.begin_mirror(parent_item);
                self.mirror_prompt(parent, text);
            }
            SubagentUpdate::Event(event) => match *event {
                DriverEvent::TurnEnded { .. } if self.turn.is_none() => {}
                DriverEvent::Ready { .. }
                | DriverEvent::ResumeFailed { .. }
                | DriverEvent::CloudAgent { .. }
                | DriverEvent::TurnCursor { .. }
                | DriverEvent::Exited { .. }
                | DriverEvent::SteerRejected(_)
                | DriverEvent::WakeStarted
                | DriverEvent::BackgroundTasks(_)
                | DriverEvent::GitStatus(_)
                | DriverEvent::Limits(_)
                | DriverEvent::Subagent { .. } => {}
                event @ (DriverEvent::Text { .. }
                | DriverEvent::TextDone { .. }
                | DriverEvent::Phase { .. }
                | DriverEvent::Tool { .. }
                | DriverEvent::CloudFile { .. }
                | DriverEvent::Plan { .. }
                | DriverEvent::Approval(_)
                | DriverEvent::ApprovalWithdrawn { .. }
                | DriverEvent::TurnEnded { .. }
                | DriverEvent::Context(_)
                | DriverEvent::Generated(_)
                | DriverEvent::Question { .. }
                | DriverEvent::QuestionWithdrawn { .. }
                | DriverEvent::MessageQuestion { .. }) => {
                    self.begin_mirror(parent_item);
                    self.on_driver_event(event);
                }
            },
        }
    }

    pub(super) fn stop_mirrored(&self) {
        let supported = self.store().thread(&self.thread_id).is_ok_and(|thread| {
            self.shared
                .launcher
                .capabilities(&thread.agent_id)
                .is_some_and(|caps| caps.stop_subagent)
        });
        if !supported {
            tracing::debug!(thread = %self.thread_id, "the agent cannot stop one subagent");
            return;
        }
        if let Some(proxy) = &self.proxy {
            let _ = proxy.commands.send(DriverCommand::StopSubagent {
                key: proxy.key.clone(),
            });
        }
    }

    fn begin_mirror(&mut self, parent_item: Option<ItemId>) {
        if self.open_driver_turn() {
            self.mirroring = true;
            self.mirror_item = parent_item;
        } else if self.mirroring && self.mirror_item.is_none() {
            self.mirror_item = parent_item;
        }
    }

    pub(super) fn begin_wake(&mut self) {
        if self.mirroring || self.conn.is_none() {
            return;
        }
        self.open_driver_turn();
    }

    fn open_driver_turn(&mut self) -> bool {
        if self.turn.is_some() || !self.save_unsaved() {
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
        self.generated = None;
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
                moved_from: None,
                delegated_from: Some(DelegatedFrom {
                    parent_thread_id: parent,
                    agent_id,
                }),
                attachments: Vec::new(),
                context: None,
                selection: None,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::for_item(item));
    }

    pub(super) fn seed_own_history(&self) -> crate::store::StoreResult<()> {
        let store = self.store();
        let thread = store.thread(&self.thread_id)?;
        if (thread.creation_source != CreationSource::Provider && thread.cloud.is_none())
            || store.agent_session(&self.thread_id)?.is_some()
            || store
                .pending_transfers_into(&self.thread_id)?
                .iter()
                .any(|transfer| transfer.source_thread_id == self.thread_id)
        {
            return Ok(());
        }
        let Some(source_run_id) = store.last_run(&self.thread_id)? else {
            return Ok(());
        };
        store.insert_transfer(&ContextTransfer::pending(
            TransferKind::Fork,
            &self.thread_id,
            &self.thread_id,
            Some(source_run_id),
            Actor::System,
            now_ms(),
        ))
    }
}
