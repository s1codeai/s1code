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
        SessionScope::for_request(action, request.command.as_deref())
    }

    pub(super) fn on_question(&mut self, request_key: String, questions: Vec<Question>) {
        let Some(turn) = self.turn.clone() else {
            self.driver(DriverCommand::AnswerQuestion {
                request_key,
                answers: BTreeMap::new(),
            });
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
            },
            now_ms(),
        );
        self.emit(ThreadEvent::for_item(item.clone()));
        self.questions
            .insert(request_id.clone(), (request_key, item));
        self.set_status(ThreadStatus::WaitingApproval);
        self.shared
            .mcp
            .notices
            .question_asked(&self.thread_id, &request_id);
    }

    pub(super) fn settle_question(
        &mut self,
        request_id: &RequestId,
        status: ItemStatus,
        answers: Option<BTreeMap<String, Vec<String>>>,
    ) -> Option<String> {
        let (request_key, mut item) = self.questions.remove(request_id)?;
        if let ItemBody::Question {
            answers: stored, ..
        } = &mut item.body
        {
            *stored = answers;
        }
        item.status = status;
        item.updated_at = now_ms();
        self.emit(ThreadEvent::for_item(item));
        self.settle_status();
        self.shared
            .mcp
            .notices
            .question_settled(&self.thread_id, request_id);
        Some(request_key)
    }

    pub(super) fn settle_status(&self) {
        if self.turn.is_none() {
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
    ) -> Result<(), RpcError> {
        let request_key = self
            .settle_question(request_id, ItemStatus::Completed, Some(answers.clone()))
            .ok_or_else(|| RpcError::new(ErrorCode::NotFound).with("kind", "question"))?;
        self.driver(DriverCommand::AnswerQuestion {
            request_key,
            answers,
        });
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
        if !pending.always_ask
            && let Some(scope) = session_scope
        {
            self.session_allow.insert(scope.key);
        }
        if decision != Decision::Deny {
            self.approved_tools.insert(pending.tool_key.clone());
        }
        self.after_resolution(permission, outcome_code, &pending.tool_key);
        Ok(())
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
        self.shared.hub.publish_env(&EnvEvent::PermissionResolved {
            request_id,
            thread_id: self.thread_id.clone(),
            outcome: outcome_code,
        });
        self.settle_status();
        self.emit_tool(tool_key);
    }

    pub(super) fn cancel_questions(&mut self) {
        let pending: Vec<RequestId> = self.questions.keys().cloned().collect();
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
