use super::*;

impl Runtime {
    pub(super) fn has_pending_permission(&self, tool_key: &str) -> bool {
        self.permissions.values().any(|p| p.tool_key == tool_key)
    }

    pub(super) fn scope_for(
        &self,
        request: &ApprovalRequest,
        action: ActionCode,
    ) -> Option<SessionScope> {
        if !request.offers_session || action == ActionCode::Delete {
            return None;
        }
        if request.session_covers_kind {
            return Some(SessionScope {
                key: format!("{KIND_SCOPE_PREFIX}{}", action.as_str()),
                label: None,
            });
        }
        if let Some(label) = &request.session_label {
            return Some(SessionScope {
                key: format!("{}:{label}", action.as_str()),
                label: Some(label.clone()),
            });
        }
        SessionScope::for_request(action, request.command.as_deref())
    }

    pub(super) fn on_question(&mut self, request_key: String, questions: Vec<Question>) {
        if self.turn.is_none() {
            self.driver(DriverCommand::AnswerQuestion {
                request_key,
                answers: BTreeMap::new(),
            });
            return;
        }
        self.ask(request_key, questions, false);
    }

    pub(super) fn on_message_question(&mut self, key: String, questions: Vec<Question>) {
        if self.turn.is_some() {
            self.ask(key, questions, true);
        }
    }

    fn ask(&mut self, request_key: String, questions: Vec<Question>, by_message: bool) {
        let Some(turn) = self.turn.clone() else {
            return;
        };
        self.end_stream();
        let request_id = RequestId::new();
        let item = Item::new(
            turn,
            ItemStatus::Pending,
            ItemBody::Question {
                request_id: request_id.clone(),
                questions,
                answers: None,
                by_message,
                answered_by_agent: false,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::for_item(item.clone()));
        self.asks_changed();
        self.questions
            .insert(request_id.clone(), (request_key, item));
        self.set_status(ThreadStatus::WaitingApproval);
        self.shared
            .mcp
            .notices
            .question_asked(&self.thread_id, &request_id);
    }

    pub(super) fn restore_message_questions(&mut self) {
        let items = match self.store().question_items(&self.thread_id) {
            Ok(items) => items,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "question restore failed");
                return;
            }
        };
        for item in items {
            if let ItemBody::Question { request_id, .. } = &item.body
                && item.body.answered_by_message()
                && !item.status.is_terminal()
            {
                self.questions
                    .insert(request_id.clone(), (String::new(), item));
            }
        }
    }

    pub(super) fn settle_question(
        &mut self,
        request_id: &RequestId,
        status: ItemStatus,
        answered: Option<(BTreeMap<String, Vec<String>>, Actor)>,
    ) -> Option<String> {
        let (request_key, mut item) = self.questions.remove(request_id)?;
        if let ItemBody::Question {
            answers,
            answered_by_agent,
            ..
        } = &mut item.body
        {
            let (given, by) = answered.unzip();
            *answers = given;
            *answered_by_agent = by == Some(Actor::Agent);
        }
        item.status = status;
        item.updated_at = now_ms();
        self.emit(ThreadEvent::for_item(item));
        self.asks_changed();
        self.settle_status();
        self.shared
            .mcp
            .notices
            .question_settled(&self.thread_id, request_id);
        Some(request_key)
    }

    pub(super) fn asks_changed(&self) {
        crate::workstream::asks::chat_changed(self.store(), &self.shared.hub, &self.thread_id);
    }

    pub(super) fn settle_status(&self) {
        if self.turn.is_none() {
            match self.store().thread(&self.thread_id) {
                Ok(thread) => self.shared.hub.thread_upserted(&thread),
                Err(err) => tracing::error!(thread = %self.thread_id, "thread read failed: {err}"),
            }
            return;
        }
        if self.questions.is_empty() && self.permissions.is_empty() && self.secret_cards.is_empty()
        {
            self.set_status(ThreadStatus::Running);
        } else {
            self.set_status(ThreadStatus::WaitingApproval);
        }
    }

    pub(super) fn answer_question(
        &mut self,
        request_id: &RequestId,
        answers: BTreeMap<String, Vec<String>>,
        by: Actor,
    ) -> Result<(), RpcError> {
        let reply = match self.questions.get(request_id).map(|(_, item)| &item.body) {
            Some(ItemBody::Question {
                questions,
                by_message: true,
                ..
            }) => Some(
                message_reply(questions, &answers)
                    .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?,
            ),
            _ => None,
        };
        let request_key = self
            .settle_question(
                request_id,
                ItemStatus::Completed,
                Some((answers.clone(), by)),
            )
            .ok_or_else(|| RpcError::new(ErrorCode::NotFound).with("kind", "question"))?;
        match reply {
            Some(text) => self.send_reply(text),
            None => {
                self.driver(DriverCommand::AnswerQuestion {
                    request_key,
                    answers,
                });
            }
        }
        Ok(())
    }

    fn send_reply(&mut self, text: String) {
        let prompt = Prompt {
            text,
            ..Prompt::default()
        };
        let steers = self.turn.is_some()
            && !self.interrupting
            && self.conn.as_ref().is_some_and(|conn| conn.steer);
        if steers {
            self.driver(DriverCommand::Prompt(prompt));
        } else {
            self.rejected.push(prompt);
        }
    }

    pub(super) fn dismiss_question(&mut self, request_id: &RequestId) -> Result<(), RpcError> {
        if !self
            .questions
            .get(request_id)
            .is_some_and(|(_, item)| item.body.answered_by_message())
        {
            return Err(RpcError::new(ErrorCode::NotFound).with("kind", "question"));
        }
        self.settle_question(request_id, ItemStatus::Cancelled, None);
        Ok(())
    }

    pub(super) fn on_question_withdrawn(&mut self, request_key: &str) {
        let found = self
            .questions
            .iter()
            .find(|(_, (key, _))| key == request_key)
            .map(|(id, _)| id.clone());
        if let Some(request_id) = found {
            self.settle_question(&request_id, ItemStatus::Cancelled, None);
        }
    }

    pub(super) fn on_approval(&mut self, request: ApprovalRequest) {
        if self.turn.is_none() {
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision: Decision::Deny,
            });
            return;
        }
        self.end_stream();
        let mut action = request.action;
        if action == ActionCode::Execute
            && request.command.as_deref().is_some_and(command_is_delete)
        {
            action = ActionCode::Delete;
        }
        let scope = self.scope_for(&request, action);
        let verdict = if request.always_ask {
            Verdict::Ask
        } else {
            self.mode().verdict(action)
        };
        let by_session = !request.always_ask
            && scope
                .as_ref()
                .is_some_and(|s| self.session_allow.contains(&s.key));
        let tool_key = request.tool_key.clone().unwrap_or_default();
        if verdict == Verdict::Allow || by_session {
            tracing::info!(
                target: "permission",
                thread = %self.thread_id,
                action = action.as_str(),
                command = request.command.as_deref().unwrap_or(""),
                by_session,
                "auto-allowed"
            );
            let decision = if by_session && request.session_covers_kind {
                Decision::AllowSession
            } else {
                Decision::AllowOnce
            };
            self.approved_tools.insert(tool_key.clone());
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision,
            });
            self.emit_tool(&tool_key);
            return;
        }
        let permission = PendingPermission {
            request_id: RequestId::new(),
            thread_id: self.thread_id.clone(),
            item_id: self.tools.get(&tool_key).map(|t| t.item_id.clone()),
            action,
            title: request.title.clone(),
            command: request.command.clone(),
            path: request.path.clone(),
            cwd: request
                .cwd
                .clone()
                .or_else(|| Some(self.cwd.display().to_string())),
            scope,
            created_at: now_ms(),
        };
        if let Err(err) = self.store().insert_permission(&permission, Some(&tool_key)) {
            tracing::error!(thread = %self.thread_id, "permission insert failed: {err}");
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision: Decision::Deny,
            });
            return;
        }
        self.permissions.insert(
            permission.request_id.clone(),
            Pending {
                always_ask: request.always_ask,
                request_key: request.request_key,
                tool_key: tool_key.clone(),
                permission: permission.clone(),
            },
        );
        self.emit(ThreadEvent::Permission {
            permission: permission.clone(),
            outcome: None,
        });
        self.asks_changed();
        self.shared
            .hub
            .publish_env(&EnvEvent::PermissionPending { permission });
        self.set_status(ThreadStatus::WaitingApproval);
        self.emit_tool(&tool_key);
    }

    pub(super) fn on_approval_withdrawn(&mut self, request_key: &str) {
        let found = self
            .permissions
            .iter()
            .find(|(_, p)| p.request_key == request_key)
            .map(|(id, _)| id.clone());
        let Some(request_id) = found else {
            return;
        };
        let Some(pending) = self.permissions.remove(&request_id) else {
            return;
        };
        match self.store().resolve_permission(
            &request_id,
            PermissionOutcome::Cancelled,
            None,
            now_ms(),
        ) {
            Ok(permission) => {
                self.after_resolution(permission, PermissionOutcome::Cancelled, &pending.tool_key)
            }
            Err(err) => tracing::warn!(thread = %self.thread_id, "withdraw permission: {err}"),
        }
    }

    pub(super) fn resolve(
        &mut self,
        request_id: &RequestId,
        decision: Decision,
        by: Option<&str>,
    ) -> Result<(), RpcError> {
        let Some(pending) = self.permissions.remove(request_id) else {
            return Err(match self.store().permission(request_id) {
                Ok((_, PermissionStatus::Pending)) => RpcError::new(ErrorCode::PermissionExpired),
                Ok(_) => RpcError::new(ErrorCode::AlreadyResolved),
                Err(err) => err.into(),
            });
        };
        let session_scope = match decision {
            Decision::AllowSession => pending.permission.scope.clone(),
            Decision::Deny | Decision::AllowOnce => None,
        };
        let outcome_code = match (decision, &session_scope) {
            (Decision::Deny, _) => PermissionOutcome::Denied,
            (Decision::AllowSession, Some(_)) => PermissionOutcome::ApprovedSession,
            _ => PermissionOutcome::ApprovedOnce,
        };
        let permission = self
            .store()
            .resolve_permission(request_id, outcome_code, by, now_ms())?;
        let answer = match (decision, &session_scope) {
            (Decision::AllowSession, None) => Decision::AllowOnce,
            (other, _) => other,
        };
        self.driver(DriverCommand::Answer {
            request_key: pending.request_key.clone(),
            decision: answer,
        });
        let mut covered = Vec::new();
        if !pending.always_ask
            && let Some(scope) = session_scope
        {
            covered = self.waiting_in(&scope);
            self.session_allow.insert(scope.key);
        }
        if decision != Decision::Deny {
            self.approved_tools.insert(pending.tool_key.clone());
        }
        self.after_resolution(permission, outcome_code, &pending.tool_key);
        for request_id in covered {
            self.resolve(&request_id, Decision::AllowOnce, by)?;
        }
        Ok(())
    }

    fn waiting_in(&self, scope: &SessionScope) -> Vec<RequestId> {
        self.permissions
            .iter()
            .filter(|(_, waiting)| {
                !waiting.always_ask
                    && waiting
                        .permission
                        .scope
                        .as_ref()
                        .is_some_and(|other| other.key == scope.key)
            })
            .map(|(request_id, _)| request_id.clone())
            .collect()
    }

    pub(super) fn after_resolution(
        &mut self,
        permission: PendingPermission,
        outcome_code: PermissionOutcome,
        tool_key: &str,
    ) {
        let request_id = permission.request_id.clone();
        self.emit(ThreadEvent::Permission {
            permission,
            outcome: Some(outcome_code),
        });
        self.asks_changed();
        self.shared.hub.publish_env(&EnvEvent::PermissionResolved {
            request_id,
            thread_id: self.thread_id.clone(),
            outcome: outcome_code,
        });
        self.settle_status();
        self.emit_tool(tool_key);
    }

    pub(super) fn cancel_questions(&mut self) {
        let pending: Vec<RequestId> = self
            .questions
            .iter()
            .filter(|(_, (_, item))| !item.body.answered_by_message())
            .map(|(id, _)| id.clone())
            .collect();
        for request_id in pending {
            self.settle_question(&request_id, ItemStatus::Cancelled, None);
        }
    }

    pub(super) fn cancel_permissions(&mut self, outcome_code: PermissionOutcome) {
        let pending: Vec<Pending> = self.permissions.drain().map(|(_, p)| p).collect();
        for p in pending {
            match self.store().resolve_permission(
                &p.permission.request_id,
                outcome_code,
                None,
                now_ms(),
            ) {
                Ok(permission) => self.after_resolution(permission, outcome_code, &p.tool_key),
                Err(err) => tracing::warn!(thread = %self.thread_id, "cancel permission: {err}"),
            }
        }
    }
}

fn message_reply(
    questions: &[Question],
    answers: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let replies: Vec<String> = questions
        .iter()
        .filter_map(|question| {
            let chosen: Vec<&str> = answers
                .get(&question.id)?
                .iter()
                .map(|answer| answer.trim())
                .filter(|answer| !answer.is_empty())
                .collect();
            (!chosen.is_empty()).then(|| format!("{}\n{}", question.question, chosen.join(", ")))
        })
        .collect();
    (!replies.is_empty()).then(|| replies.join("\n\n"))
}
