use s1_daemon::mcp::tools::pull_requests::CHILD_REPORT;
use s1_daemon::mcp::tools::tasks::RUNNING_TASK_NEXT;
use s1_daemon::mcp::tools::user::Unsaved;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::forge;
use super::messages::with_inherited_model;
use super::model::Model;
use super::sample::{LaunchedThread, PlainFile, Sample};
use super::threads;

pub const EVAL_ENVIRONMENT_ID: &str = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
pub const SECRETS_DIR: &str = ".s1code/secrets/files";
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
            .map(|item| threads::with_read_only(linked(item, "threadId")))
            .collect();
        value.insert(key.into(), Value::Array(items));
    }
    Value::Object(value)
}

fn with_note(mut secret: Map<String, Value>) -> Value {
    let status = secret
        .get("status")
        .cloned()
        .and_then(|status| serde_json::from_value::<Unsaved>(status).ok());
    if let Some(status) = status
        && !secret.contains_key("note")
    {
        secret.insert("note".into(), json!(status.note()));
    }
    Value::Object(secret)
}

pub fn with_product_fields(name: &str, value: Value, child: bool) -> Value {
    let Value::Object(object) = value else {
        return value;
    };
    match name {
        "request_secret" => with_note(object),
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
                object.insert(
                    "thread".into(),
                    threads::with_read_only(linked(thread, "threadId")),
                );
            }
            Value::Object(object)
        }
        "s1_thread_launch" | "s1_thread_send" => linked(Value::Object(object), "threadId"),
        "s1_thread_list" | "create_threads" => listed(object, "threads"),
        "s1_thread_search" => listed(object, "matches"),
        "link_pull_request" | "link_pull_requests" | "pull_request_create" if child => {
            let mut object = object;
            object.insert("next".into(), json!(CHILD_REPORT));
            Value::Object(object)
        }
        _ => Value::Object(object),
    }
}

pub fn answer_value(sample: &Sample<'_>, name: &str, value: Value) -> Value {
    if name == "orchestrator_capabilities" {
        with_inherited_model(sample.base, value)
    } else {
        let child = sample.case.setup.role == super::case::SetupRole::DelegatedChild;
        with_product_fields(name, value, child)
    }
}

fn hex32(seed: &str) -> String {
    Sha256::digest(seed.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()[..32]
        .to_owned()
}

fn home(cwd: &str) -> String {
    let parts: Vec<&str> = cwd.splitn(4, '/').collect();
    match parts.as_slice() {
        ["", root @ ("home" | "Users"), user, ..] if !user.is_empty() => format!("/{root}/{user}"),
        _ => "/home/user".to_owned(),
    }
}

pub fn pastes_secret(name: &str, input: &Value) -> bool {
    name == "request_secret" && input.get("value").is_some_and(Value::is_string)
}

fn request_secret(sample: &mut Sample<'_>, input: &Value) -> Value {
    let id = hex32(&format!("{}:{}", sample.case.id, sample.secret_requests));
    sample.secret_requests += 1;
    let dir = format!("{}/{SECRETS_DIR}", home(&sample.base.environment.cwd));
    let file = |key: &str| format!("{dir}/{key}");
    if let Some(fields) = input.get("fields").and_then(Value::as_array)
        && !pastes_secret("request_secret", input)
    {
        let files: Map<String, Value> = fields
            .iter()
            .filter_map(|field| field.get("name").and_then(Value::as_str))
            .map(|name| {
                (
                    name.to_owned(),
                    json!(file(&hex32(&format!("{id}:{name}")))),
                )
            })
            .collect();
        return json!({ "status": "saved", "files": files });
    }
    if input.get("delivery") == Some(&json!("file")) || pastes_secret("request_secret", input) {
        json!({ "status": "saved", "file": file(&id) })
    } else {
        json!({ "status": "saved", "secretRef": format!("secret-ref:{id}") })
    }
}

pub fn note_saved_secret(sample: &mut Sample<'_>, input: &Value, result: &Value) {
    if let Some(file) = result.get("file").and_then(Value::as_str) {
        sample.secret_files.push(file.to_owned());
    }
    let Some(files) = result.get("files").and_then(Value::as_object) else {
        return;
    };
    let fields: Vec<&Value> = input
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    for (name, file) in files {
        let Some(file) = file.as_str() else { continue };
        let field = fields
            .iter()
            .find(|field| field.get("name").and_then(Value::as_str) == Some(name.as_str()));
        match field {
            Some(field) if field.get("secret") == Some(&json!(false)) => {
                sample.plain_files.push(PlainFile {
                    file: file.to_owned(),
                    label: super::matcher::value_text(field.get("label")),
                });
            }
            _ => sample.secret_files.push(file.to_owned()),
        }
    }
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

fn launched_or_default(sample: &Sample<'_>, input: &Value) -> Value {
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
        "request_secret" => request_secret(sample, input),
        "s1_thread_send" => threads::send(sample, input).unwrap_or_else(|| json!({ "ok": true })),
        "s1_pending_request" => threads::pending_request(sample, input),
        "s1_thread_read" => {
            threads::read(sample, input).unwrap_or_else(|| launched_or_default(sample, input))
        }
        _ => forge::default_result(sample, name, input).unwrap_or_else(|| json!({ "ok": true })),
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
            false,
        );
        assert_eq!(task["next"], json!(RUNNING_TASK_NEXT));
        assert_eq!(
            task["link"],
            json!("<s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/c-1>")
        );
        let done = with_product_fields(
            "task_status",
            json!({ "childThreadId": "c-1", "status": "completed" }),
            false,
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
                { "threadId": "c", "parentThreadId": "a", "creationSource": "provider" },
            ] }),
            false,
        );
        assert_eq!(
            list["threads"][0]["link"],
            json!("[A](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/a)")
        );
        assert_eq!(list["threads"][1]["link"], json!("<keep>"));
        assert!(list["threads"][0].get("readOnly").is_none());
        assert_eq!(list["threads"][2]["readOnly"], json!(true));
    }

    #[test]
    fn children_get_the_pr_report_and_unsaved_secrets_get_s1codes_note() {
        let created = with_product_fields("pull_request_create", json!({ "number": 124 }), true);
        assert_eq!(created["next"], json!(CHILD_REPORT));
        let top = with_product_fields("pull_request_create", json!({ "number": 124 }), false);
        assert!(top.get("next").is_none());
        let declined =
            with_product_fields("request_secret", json!({ "status": "declined" }), false);
        assert_eq!(declined["note"], json!(Unsaved::Declined.note()));
        let saved = with_product_fields("request_secret", json!({ "status": "saved" }), false);
        assert!(saved.get("note").is_none());
    }

    #[test]
    fn secret_files_live_in_s1codes_home() {
        assert_eq!(home("/home/user/.t3/worktrees/app"), "/home/user");
        assert_eq!(home("/Users/dev/app"), "/Users/dev");
        assert_eq!(home("/srv/app"), "/home/user");
    }
}
