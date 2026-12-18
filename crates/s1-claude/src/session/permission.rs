use s1_protocol::item::{ActionCode, ItemStatus};
use s1_protocol::permission::Decision;
use s1_provider::json::str_of;
use s1_provider::output::{C1Controls, strip_vt};
use s1_provider::question;
use s1_provider::{ApprovalRequest, DriverEvent};
use serde_json::Value;
use serde_json::value::RawValue;

use super::{Session, owned, take};
use crate::tools::{
    approval_action, command_text, file_name, summarize_request, write_creates_file,
};
use crate::wire::{
    CANCELLED_MESSAGE, CanUseToolEnvelope, DecisionInput, NO_ACTIVE_TURN_MESSAGE, OrderedObject,
    PLAN_CAPTURED_MESSAGE, UserChoice, parse_can_use_tool, permission_result, plain_deny,
};

pub(super) struct PendingQuestion {
    pub(super) request_id: String,
    pub(super) tool_use_id: String,
    pub(super) input: Value,
    pub(super) owner: Option<String>,
}

pub(super) struct PendingApproval {
    pub(super) request_id: String,
    pub(super) tool_name: String,
    pub(super) tool_use_id: String,
    pub(super) input: Option<Box<RawValue>>,
    pub(super) suggestions: Option<Vec<OrderedObject>>,
    pub(super) owner: Option<String>,
}

pub(super) fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub(super) fn boundary_after(text: &str, end: usize) -> bool {
    text[end..].chars().next().is_none_or(|c| !is_word_char(c))
}

pub fn is_dangerous_removal(reason: &str) -> bool {
    let lower = reason.to_lowercase();
    let starts = lower.strip_prefix("dangerous rm").is_some_and(|rest| {
        let base = lower.len() - rest.len();
        boundary_after(&lower, base)
            || (rest.starts_with("dir") && boundary_after(&lower, base + 3))
    });
    let needle = "dangerous removal";
    let contains = lower.match_indices(needle).any(|(i, _)| {
        lower[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c))
            && boundary_after(&lower, i + needle.len())
    });
    starts
        || contains
        || reason == "This shell -c script runs rm and could not be checked"
        || reason == "A permission rule denies a command in this shell -c script"
}

pub fn removal_denial_message(reason: &str) -> String {
    format!(
        "Claude Code's removal safety check denied this command; the user did not reject it. The command did not run. Do not bypass the check by splitting the removal, putting it in a script, or using another tool or shell. If the warning below supplies a safe rewrite, use it and let the same check evaluate it. Otherwise continue the rest of the task without the removal and tell the user what you needed to delete and why. Warning: {reason}"
    )
}

impl PendingApproval {
    fn decision(&self) -> DecisionInput<'_> {
        DecisionInput {
            tool_name: &self.tool_name,
            tool_input: self.input.as_deref(),
            tool_use_id: &self.tool_use_id,
            suggestions: self.suggestions.as_deref(),
        }
    }
}

impl Session {
    pub(super) fn withdraw_pending(&mut self, owner: Option<&str>) {
        for pending in self.pending.extract_if(.., |p| p.owner.as_deref() == owner) {
            self.events.emit(owned(
                pending.owner.as_deref(),
                DriverEvent::ApprovalWithdrawn {
                    request_key: pending.request_id,
                },
            ));
        }
        for question in self
            .questions
            .extract_if(.., |p| p.owner.as_deref() == owner)
        {
            self.events.emit(owned(
                question.owner.as_deref(),
                DriverEvent::QuestionWithdrawn {
                    request_key: question.request_id,
                },
            ));
        }
    }

    pub(super) fn on_answer_question(
        &mut self,
        request_key: &str,
        answers: &std::collections::BTreeMap<String, Vec<String>>,
    ) {
        let Some(question) = take(&mut self.questions, |question| {
            question.request_id == request_key
        }) else {
            return;
        };
        let updated = crate::wire::question_input(&question.input, answers);
        self.write(crate::wire::question_answer(
            &question.request_id,
            &question.tool_use_id,
            &updated,
        ));
    }

    pub(super) fn on_answer(&mut self, request_key: &str, decision: Decision) {
        let Some(pending) = take(&mut self.pending, |p| p.request_id == request_key) else {
            return;
        };
        let choice = match decision {
            Decision::AllowOnce => UserChoice::Accept,
            Decision::AllowSession => UserChoice::AcceptForSession,
            Decision::Deny => UserChoice::Decline,
        };
        self.write(permission_result(
            &pending.request_id,
            choice,
            &pending.decision(),
        ));
        if matches!(choice, UserChoice::Accept | UserChoice::AcceptForSession) {
            let mut out = Vec::new();
            if let Some(owner) = pending.owner.as_deref() {
                self.subagents.set_tool_status(
                    owner,
                    &pending.tool_use_id,
                    ItemStatus::Running,
                    &mut out,
                );
            } else if let Some(turn) = self.turn.as_mut() {
                turn.set_tool_status(&pending.tool_use_id, ItemStatus::Running, &mut out);
            }
            self.emit_all(out);
        }
    }

    pub(super) fn on_can_use_tool(&mut self, request_id: &str, request: &Value, line: &str) {
        let tool_name = str_of(request, "tool_name").unwrap_or_default().to_owned();
        let tool_use_id = str_of(request, "tool_use_id")
            .unwrap_or_default()
            .to_owned();
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        let raw = parse_can_use_tool(line);
        let owner = self.subagents.owner_of(&tool_use_id);
        if self.turn.is_none() && owner.is_none() {
            self.write(plain_deny(request_id, NO_ACTIVE_TURN_MESSAGE, &tool_use_id));
            return;
        }
        let ask = !matches!(tool_name.as_str(), "AskUserQuestion" | "ExitPlanMode");
        let reason = strip_vt(
            str_of(request, "decision_reason").unwrap_or_default(),
            C1Controls::Strip,
        )
        .trim()
        .to_owned();
        let auto_deny = self.denies_bypassed_removal(&tool_name, request, &reason);
        let status = if ask && !auto_deny {
            ItemStatus::Pending
        } else {
            ItemStatus::Running
        };
        self.show_requested_tool(owner.as_deref(), &tool_use_id, &tool_name, &input, status);
        match tool_name.as_str() {
            "AskUserQuestion" => {
                self.ask_question(request_id, &tool_use_id, &input, owner);
                return;
            }
            "ExitPlanMode" => {
                self.write(plain_deny(request_id, PLAN_CAPTURED_MESSAGE, &tool_use_id));
                return;
            }
            _ => {}
        }
        if auto_deny {
            self.write(plain_deny(
                request_id,
                &removal_denial_message(&reason),
                &tool_use_id,
            ));
            return;
        }
        let approval = self.approval_request(
            request_id,
            request,
            &tool_name,
            &tool_use_id,
            &input,
            &reason,
        );
        let (raw_input, suggestions) = Self::raw_approval_input(raw, &input);
        self.pending.push(PendingApproval {
            request_id: request_id.to_owned(),
            tool_name,
            tool_use_id,
            input: raw_input,
            suggestions,
            owner: owner.clone(),
        });
        self.events
            .emit(owned(owner.as_deref(), DriverEvent::Approval(approval)));
    }

    fn denies_bypassed_removal(&self, tool_name: &str, request: &Value, reason: &str) -> bool {
        let active_mode = self
            .process
            .as_ref()
            .map(|p| p.active_mode.clone())
            .unwrap_or_default();
        tool_name == "Bash"
            && active_mode == "bypassPermissions"
            && request.get("matched_ask_rule").is_none_or(Value::is_null)
            && is_dangerous_removal(reason)
    }

    fn show_requested_tool(
        &mut self,
        owner: Option<&str>,
        tool_use_id: &str,
        tool_name: &str,
        input: &Value,
        status: ItemStatus,
    ) {
        let mut out = Vec::new();
        if let Some(key) = owner {
            self.subagents.ensure_tool(
                key,
                tool_use_id,
                tool_name,
                input.clone(),
                status,
                &mut out,
            );
        } else if let Some(turn) = self.turn.as_mut() {
            turn.ensure_tool(tool_use_id, tool_name, input.clone(), status, &mut out);
        }
        self.emit_all(out);
    }

    fn ask_question(
        &mut self,
        request_id: &str,
        tool_use_id: &str,
        input: &Value,
        owner: Option<String>,
    ) {
        let questions = question::parse(input, None, Some("multiSelect"));
        if questions.is_empty() {
            self.write(plain_deny(request_id, CANCELLED_MESSAGE, tool_use_id));
            return;
        }
        self.questions.push(PendingQuestion {
            request_id: request_id.to_owned(),
            tool_use_id: tool_use_id.to_owned(),
            input: input.clone(),
            owner: owner.clone(),
        });
        self.events.emit(owned(
            owner.as_deref(),
            DriverEvent::Question {
                request_key: request_id.to_owned(),
                tool_key: Some(tool_use_id.to_owned()),
                questions,
            },
        ));
    }

    fn approval_request(
        &self,
        request_id: &str,
        request: &Value,
        tool_name: &str,
        tool_use_id: &str,
        input: &Value,
        reason: &str,
    ) -> ApprovalRequest {
        let creates = write_creates_file(tool_name, input, &self.config.cwd);
        let action = approval_action(tool_name, input, creates);
        let command = command_text(input)
            .filter(|c| !c.trim().is_empty())
            .map(str::to_owned);
        let non_empty = |key: &str| {
            str_of(request, key)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        };
        let title = non_empty("title")
            .or_else(|| non_empty("description"))
            .or_else(|| (!reason.is_empty()).then(|| reason.to_owned()))
            .or_else(|| {
                command
                    .is_none()
                    .then(|| summarize_request(tool_name, input))
            });
        let path = non_empty("blocked_path").or_else(|| file_name(input).map(str::to_owned));
        let cwd_text = matches!(action, ActionCode::Execute | ActionCode::Delete)
            .then(|| self.config.cwd.display().to_string());
        let offers_session = request
            .get("suppress_always_allow_rule")
            .and_then(Value::as_bool)
            != Some(true);
        ApprovalRequest {
            tool_key: Some(tool_use_id.to_owned()),
            title,
            command,
            path,
            cwd: cwd_text,
            offers_session,
            ..ApprovalRequest::new(request_id, action)
        }
    }

    fn raw_approval_input(
        raw: Option<CanUseToolEnvelope>,
        input: &Value,
    ) -> (Option<Box<RawValue>>, Option<Vec<OrderedObject>>) {
        match raw {
            Some(envelope) => (
                envelope.request.input,
                envelope.request.permission_suggestions,
            ),
            None => (
                serde_json::to_string(input)
                    .ok()
                    .and_then(|s| RawValue::from_string(s).ok()),
                None,
            ),
        }
    }

    pub(super) fn on_cancel(&mut self, request_id: &str) {
        let Some(pending) = take(&mut self.pending, |p| p.request_id == request_id) else {
            return;
        };
        self.write(permission_result(
            &pending.request_id,
            UserChoice::Cancel,
            &pending.decision(),
        ));
        self.events.emit(owned(
            pending.owner.as_deref(),
            DriverEvent::ApprovalWithdrawn {
                request_key: pending.request_id,
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_removal_patterns_match_t3() {
        assert!(is_dangerous_removal("Dangerous rm -rf of /"));
        assert!(is_dangerous_removal("dangerous rmdir target"));
        assert!(!is_dangerous_removal("Dangerous rmx"));
        assert!(is_dangerous_removal("This is a dangerous removal."));
        assert!(!is_dangerous_removal("undangerous removals"));
        assert!(is_dangerous_removal(
            "This shell -c script runs rm and could not be checked"
        ));
        assert!(!is_dangerous_removal("Reads a file"));
    }
}
