use std::collections::BTreeSet;

use s1_daemon::mcp::error::{FailurePayload, ToolError};
use s1_daemon::mcp::tools::messaging::{question_blocks_send, read_only_subagent_send};
use s1_daemon::mcp::tools::queue::normalize_answer_keys;
use s1_protocol::ids::{RequestId, ThreadId};
use serde_json::{Map, Value, json};

use super::case::PendingQuestion;
use super::matcher::value_text;
use super::sample::Sample;

const CALLER: &str = "mcp-tool-use-eval";

pub fn pending_question<'c>(sample: &Sample<'c>, thread_id: &str) -> Option<&'c PendingQuestion> {
    sample
        .case
        .world()
        .pending_questions
        .get(thread_id)
        .filter(|question| !sample.answered.contains(&question.request_id))
}

fn asking<'c>(sample: &Sample<'c>, thread_id: &str) -> Option<&'c PendingQuestion> {
    sample.case.world().pending_questions.get(thread_id)
}

fn thread_id(input: &Value) -> String {
    value_text(input.get("threadId"))
}

fn failure(error: &ToolError) -> String {
    serde_json::to_string(&FailurePayload::from(error)).unwrap_or_else(|_| error.message.clone())
}

pub fn is_read_only(thread: &Map<String, Value>) -> bool {
    thread.get("threadId").is_some_and(Value::is_string)
        && thread.get("parentThreadId").is_some_and(Value::is_string)
        && thread.get("creationSource") == Some(&json!("provider"))
}

pub fn with_read_only(thread: Value) -> Value {
    match thread {
        Value::Object(mut thread) if is_read_only(&thread) => {
            thread.insert("readOnly".into(), json!(true));
            Value::Object(thread)
        }
        other => other,
    }
}

fn provider_subagent_parent(value: &Value, target: &str) -> Option<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .find_map(|item| provider_subagent_parent(item, target)),
        Value::Object(map) => {
            if map.get("threadId").and_then(Value::as_str) == Some(target) && is_read_only(map) {
                return map
                    .get("parentThreadId")
                    .map(|parent| value_text(Some(parent)));
            }
            map.values()
                .find_map(|item| provider_subagent_parent(item, target))
        }
        _ => None,
    }
}

fn case_threads(sample: &Sample<'_>) -> Value {
    let mocks: Map<String, Value> = sample
        .case
        .setup
        .mocks
        .iter()
        .map(|(name, mock)| (name.clone(), mock.value()))
        .collect();
    let prior: Vec<Value> = sample
        .case
        .prior_calls()
        .map(|call| json!({ "input": call.input, "result": call.result }))
        .collect();
    json!([mocks, prior])
}

fn steers(input: &Value) -> bool {
    matches!(
        input.get("mode").and_then(Value::as_str),
        None | Some("auto" | "steer")
    ) && input.get("freshContext") != Some(&json!(true))
        && input.get("outputSchema").is_none()
}

pub fn refusal(sample: &Sample<'_>, name: &str, input: &Value) -> Option<String> {
    let target = thread_id(input);
    if matches!(name, "s1_thread_send" | "s1_thread_send_attachments")
        && let Some(parent) = provider_subagent_parent(&case_threads(sample), &target)
    {
        let parent = ThreadId::from_raw(parent);
        return Some(failure(&read_only_subagent_send(
            &ThreadId::from_raw(CALLER),
            &ThreadId::from_raw(target),
            Some(&parent),
        )));
    }
    let pending = pending_question(sample, &target);
    if name == "s1_thread_send"
        && let Some(question) = pending
        && steers(input)
    {
        return Some(failure(&question_blocks_send(
            &ThreadId::from_raw(target),
            &[RequestId::from_raw(question.request_id.clone())],
        )));
    }
    let action = input.get("action").and_then(Value::as_str);
    if name != "s1_pending_request" || action == Some("list") {
        return None;
    }
    let known = asking(sample, &target)?;
    if value_text(input.get("requestId")) != known.request_id {
        return Some(failure(&ToolError::invalid(
            "The pending user-input request was not found.",
        )));
    }
    let Some(question) = pending else {
        return Some(failure(&ToolError::invalid(
            "The user-input request was already answered.",
        )));
    };
    if action != Some("respond") {
        return None;
    }
    let Some(answers) = input.get("answers").and_then(Value::as_object) else {
        return Some(failure(&ToolError::invalid("This action needs `answers`.")));
    };
    let ids: BTreeSet<&str> = question.questions.iter().map(|q| q.id.as_str()).collect();
    let answers = normalize_answer_keys(answers.clone(), &ids);
    if let Some(unknown) = answers.keys().find(|key| !ids.contains(key.as_str())) {
        return Some(failure(&ToolError::refused(format!(
            "No question has the id \"{unknown}\". Key each answer by a question id."
        ))));
    }
    if answers.values().any(|value| answer_values(value).is_none()) {
        return Some(failure(&ToolError::refused(
            "The operation could not be completed.",
        )));
    }
    None
}

fn answer_values(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(text) => Some(vec![text.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Value::Object(map) => map.get("answers").and_then(answer_values),
        Value::Null | Value::Bool(_) | Value::Number(_) => None,
    }
}

pub fn read(sample: &Sample<'_>, input: &Value) -> Option<Value> {
    let id = thread_id(input);
    let asked = asking(sample, &id)?;
    let pending = pending_question(sample, &id).is_some();
    let mut thread = json!({
        "threadId": id,
        "title": asked.title,
        "status": "running",
        "pendingRequestCount": usize::from(pending),
    });
    if pending {
        thread["pendingQuestionRequestIds"] = json!([asked.request_id]);
    }
    let mut items = vec![json!({
        "position": 1,
        "createdBy": "agent",
        "creationSource": "mcp",
        "text": asked.brief,
    })];
    if input.get("view").and_then(Value::as_str) == Some("activity") {
        items.push(json!({
            "position": 2,
            "type": "user_input_request",
            "status": if pending { "waiting" } else { "completed" },
            "title": asked.questions.first().and_then(|q| q.header.clone()),
            "text": serde_json::to_string(&asked.questions).unwrap_or_default(),
        }));
    }
    Some(json!({
        "thread": thread,
        "nextPosition": items.len() + 1,
        "items": items,
        "hasMore": false,
    }))
}

pub fn send(sample: &Sample<'_>, input: &Value) -> Option<Value> {
    asking(sample, &thread_id(input))?;
    let queued = input.get("mode").and_then(Value::as_str) == Some("queue")
        || input.get("freshContext") == Some(&json!(true))
        || input.get("outputSchema").is_some();
    let delivery = match (queued, input.get("mode").and_then(Value::as_str)) {
        (true, _) => "queued",
        (false, Some("restart")) => "restarted",
        (false, _) => "steered",
    };
    let mut result = json!({
        "threadId": input.get("threadId"),
        "messageId": "message-1",
        "runId": if queued { "run-2" } else { "run-1" },
        "status": if queued { "queued" } else { "running" },
        "delivery": delivery,
    });
    if delivery == "steered" {
        result["read"] = json!(false);
    }
    Some(result)
}

pub fn pending_request(sample: &mut Sample<'_>, input: &Value) -> Value {
    let id = thread_id(input);
    let question = pending_question(sample, &id);
    match input.get("action").and_then(Value::as_str) {
        Some("list") => {
            json!({ "requestIds": question.map(|q| vec![q.request_id.clone()]).unwrap_or_default() })
        }
        Some("read") => json!({
            "requestId": input.get("requestId"),
            "questions": question.map(|q| json!(q.questions)).unwrap_or(Value::Null),
        }),
        _ => {
            if let Some(request) = question.map(|q| q.request_id.clone()) {
                sample.answered.insert(request);
            }
            json!({ "sequence": 1 })
        }
    }
}
