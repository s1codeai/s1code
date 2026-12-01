use s1_daemon::mcp::error::{FailureCode, FailurePayload, ToolError};
use s1_daemon::mcp::tools::tasks::RUNNING_TASK_NEXT;
use serde_json::{Map, Value, json};

use super::case::PeerFailure;
use super::error::EvalError;
use super::messages::with_inherited_model;
use super::model::Model;
use super::sample::{LaunchedThread, Sample};

pub const EVAL_ENVIRONMENT_ID: &str = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const NOTHING_SENT: &str = "The call did not run there. Retry once in a moment; if it fails again, tell the user instead of retrying.";
const OUTCOME_UNKNOWN: &str = "The call may still have run there. Retry a read once. Do not repeat a send or launch unless reading there shows it did not arrive; if you cannot tell, tell the user the outcome is unknown.";
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub fn uuid(n: u64) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

pub fn thread_link(thread_id: &str, title: Option<&str>) -> String {
    let href = format!("s1-thread://v2/{EVAL_ENVIRONMENT_ID}/{thread_id}");
    let label = title
        .map(|title| {
            title
                .chars()
                .map(|c| {
                    if matches!(c, '[' | ']' | '\\' | '\r' | '\n') {
                        ' '
                    } else {
                        c
                    }
                })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|label| !label.is_empty());
    let destination = if href.contains(['(', ')']) {
        format!("<{href}>")
    } else {
        href.clone()
    };
    match label {
        Some(label) => format!("[{label}]({destination})"),
        None => format!("<{href}>"),
    }
}

fn linked(value: Value, id_key: &str) -> Value {
    let Value::Object(mut thread) = value else {
        return value;
    };
    if thread.contains_key("link") {
        return Value::Object(thread);
    }
    let id = thread
        .get(id_key)
        .or_else(|| thread.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(id) = id {
        let title = thread
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        thread.insert("link".into(), json!(thread_link(&id, title.as_deref())));
    }
    Value::Object(thread)
}

fn listed(mut value: Map<String, Value>, key: &str) -> Value {
    if let Some(Value::Array(items)) = value.remove(key) {
        let items = items
            .into_iter()
            .map(|item| linked(item, "threadId"))
            .collect();
        value.insert(key.into(), Value::Array(items));
    }
    Value::Object(value)
}

pub fn with_product_fields(name: &str, value: Value) -> Value {
    let Value::Object(object) = value else {
        return value;
    };
    match name {
        "delegate_task" | "task_status" => match linked(Value::Object(object), "childThreadId") {
            Value::Object(mut task) => {
                let running = task.get("status").and_then(Value::as_str) == Some("running");
                if running && !task.contains_key("next") {
                    task.insert("next".into(), json!(RUNNING_TASK_NEXT));
                }
                Value::Object(task)
            }
            other => other,
        },
        "s1_thread_read" => {
            let mut object = object;
            if let Some(thread) = object.remove("thread") {
                object.insert("thread".into(), linked(thread, "threadId"));
            }
            Value::Object(object)
        }
        "s1_thread_launch" | "s1_thread_send" => linked(Value::Object(object), "threadId"),
        "s1_thread_list" | "create_threads" => listed(object, "threads"),
        "s1_thread_search" => listed(object, "matches"),
        _ => Value::Object(object),
    }
}

pub fn answer_value(sample: &Sample<'_>, name: &str, value: Value) -> Value {
    if name == "orchestrator_capabilities" {
        with_inherited_model(sample.base, value)
    } else {
        with_product_fields(name, value)
    }
}

pub fn peer_failure(kind: PeerFailure) -> Result<String, EvalError> {
    let message = match kind {
        PeerFailure::Unreachable => "Hetzner VPS did not answer at https://vps.example. It may be offline or asleep, or its address may have changed, and the call did not run there. Retrying right away rarely helps: go on with other work and try again later, or tell the user it is unreachable.".to_owned(),
        PeerFailure::SessionNotStarted => format!(
            "The linked environment answered a reachability check, then did not start a session. It may be waking up or restarting. {NOTHING_SENT}"
        ),
        PeerFailure::ReplyLost => format!(
            "The connection to the linked environment dropped before its reply arrived. {OUTCOME_UNKNOWN}"
        ),
    };
    let error = ToolError::new(FailureCode::OrchestrationError, message);
    Ok(serde_json::to_string(&FailurePayload::from(&error))?)
}

fn providers() -> Value {
    let models = |ids: &[&str], option: &str| -> Value {
        ids.iter()
            .map(|id| json!({ "id": id, "options": [{ "id": option, "values": EFFORTS }] }))
            .collect()
    };
    json!([
        {
            "providerInstanceId": "claudeAgent",
            "models": models(&["claude-opus-5-5", "claude-sonnet-5-5", "claude-fable-5-2", "claude-haiku-5-5"], "effort"),
        },
        {
            "providerInstanceId": "codex",
            "models": models(&["gpt-6.1-sol", "gpt-6-astra", "gpt-6-luna"], "reasoningEffort"),
        },
        { "providerInstanceId": "muse", "models": models(&["muse-wonder-full", "muse-wonder"], "reasoningEffort") },
        { "providerInstanceId": "grok", "models": models(&["grok-4.7"], "reasoningEffort") },
    ])
}

fn default_thread(thread_id: &str) -> Value {
    json!({
        "thread": { "threadId": thread_id, "title": "Fix the flaky reconnect test", "status": "idle" },
        "items": [
            {
                "position": 1,
                "createdBy": "user",
                "text": "The reconnect test in src/session.test.ts fails about 1 in 10 runs. Fix it.",
            },
            {
                "position": 2,
                "createdBy": "assistant",
                "text": "Fixed. The test now waits for the socket close event before it reconnects. 20 runs in a row pass.",
            },
        ],
        "nextPosition": 3,
        "hasMore": false,
    })
}

fn new_thread(
    sample: &mut Sample<'_>,
    request: &Value,
    brief: Option<&Value>,
) -> Map<String, Value> {
    let n = sample.next_task;
    sample.next_task += 1;
    let title = request
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("New thread")
        .to_owned();
    let brief = brief
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let thread_id = uuid(n);
    let mut result = Map::new();
    result.insert("threadId".into(), json!(thread_id));
    result.insert("title".into(), json!(title));
    if brief.is_empty() {
        result.insert("status".into(), json!("idle"));
    } else {
        result.insert("runId".into(), json!(format!("run-{n}")));
        result.insert("status".into(), json!("starting"));
    }
    sample
        .threads
        .insert(thread_id, LaunchedThread { title, brief });
    result
}

fn target_provider(model: Model, target: Option<&Value>) -> (Value, Value) {
    let provider = target
        .and_then(|t| t.get("providerInstanceId"))
        .cloned()
        .unwrap_or_else(|| json!("claudeAgent"));
    let chosen = target
        .and_then(|t| t.get("model"))
        .cloned()
        .unwrap_or_else(|| json!(model.id()));
    (provider, chosen)
}

pub fn s1_default(sample: &mut Sample<'_>, name: &str, input: &Value) -> Value {
    let model = sample.base.model;
    match name {
        "s1_thread_launch" => Value::Object(new_thread(sample, input, input.get("message"))),
        "create_threads" => {
            let requests = input
                .get("threads")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let threads: Vec<Value> = requests
                .iter()
                .map(|request| {
                    let mut thread = new_thread(sample, request, request.get("prompt"));
                    let (provider, chosen) = target_provider(model, request.get("target"));
                    thread.insert("createdBy".into(), json!("agent"));
                    thread.insert("creationSource".into(), json!("mcp"));
                    thread.insert("providerInstanceId".into(), provider);
                    thread.insert("model".into(), chosen);
                    Value::Object(thread)
                })
                .collect();
            json!({ "threads": threads })
        }
        "orchestrator_capabilities" => json!({
            "inheritedProviderInstanceId": "claudeAgent",
            "inheritedModel": model.id(),
            "providers": providers(),
        }),
        "delegate_task" => {
            let n = sample.next_task;
            sample.next_task += 1;
            let (provider, chosen) = target_provider(model, input.get("target"));
            json!({
                "taskId": format!("task-{n}"),
                "childThreadId": uuid(n),
                "childRunId": format!("run-{n}"),
                "status": "running",
                "workState": "working",
                "hasPendingChildRuns": false,
                "providerInstanceId": provider,
                "model": chosen,
                "summary": null,
                "hasPendingQuestion": false,
                "pendingApproval": null,
            })
        }
        "task_status" => json!({
            "taskId": input.get("taskId"),
            "status": "running",
            "workState": "working",
            "hasPendingChildRuns": false,
            "summary": null,
        }),
        "task_cancel" => json!({ "taskId": input.get("taskId"), "status": "cancel_requested" }),
        "s1_thread_read" => {
            let thread_id = input
                .get("threadId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            match sample.threads.get(&thread_id) {
                Some(launched) => {
                    let items: Vec<Value> = if launched.brief.is_empty() {
                        Vec::new()
                    } else {
                        vec![json!({
                            "position": 1,
                            "createdBy": "agent",
                            "creationSource": "mcp",
                            "text": launched.brief,
                        })]
                    };
                    let status = if launched.brief.is_empty() {
                        "idle"
                    } else {
                        "running"
                    };
                    json!({
                        "thread": {
                            "threadId": thread_id,
                            "title": launched.title,
                            "createdBy": "agent",
                            "creationSource": "mcp",
                            "status": status,
                        },
                        "nextPosition": items.len() + 1,
                        "items": items,
                        "hasMore": false,
                    })
                }
                None => default_thread(&thread_id),
            }
        }
        _ => json!({ "ok": true }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_the_eval_environment_and_label_titles() {
        assert_eq!(
            thread_link("t-1", Some("Fix [flaky]\ncheckout")),
            "[Fix flaky checkout](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/t-1)"
        );
        assert_eq!(
            thread_link("t-1", None),
            "<s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/t-1>"
        );
    }

    #[test]
    fn running_tasks_get_a_link_and_the_daemons_next() {
        let task = with_product_fields(
            "delegate_task",
            json!({ "taskId": "task-1", "childThreadId": "c-1", "status": "running" }),
        );
        assert_eq!(task["next"], json!(RUNNING_TASK_NEXT));
        assert_eq!(
            task["link"],
            json!("<s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/c-1>")
        );
        let done = with_product_fields(
            "task_status",
            json!({ "childThreadId": "c-1", "status": "completed" }),
        );
        assert!(done.get("next").is_none());
    }

    #[test]
    fn listed_threads_keep_their_own_links() {
        let list = with_product_fields(
            "s1_thread_list",
            json!({ "threads": [
                { "threadId": "a", "title": "A" },
                { "threadId": "b", "link": "<keep>" },
            ] }),
        );
        assert_eq!(
            list["threads"][0]["link"],
            json!("[A](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/a)")
        );
        assert_eq!(list["threads"][1]["link"], json!("<keep>"));
    }

    #[test]
    fn peer_failures_use_s1codes_error_envelope() {
        let text = peer_failure(PeerFailure::ReplyLost).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["_tag"], json!("OrchestratorMcpFailure"));
        assert_eq!(value["code"], json!("orchestration_error"));
        assert!(
            value["message"]
                .as_str()
                .unwrap()
                .contains("Retry a read once")
        );
    }
}
