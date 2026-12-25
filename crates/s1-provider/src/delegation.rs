use s1_protocol::ids::{TaskId, ThreadId};
use s1_protocol::item::{DelegationStatus, ItemBody};
use serde_json::Value;

const SERVERS: [&str; 2] = ["s1code", "s1code-direct"];
const TOOL: &str = "delegate_task";

fn structured(result: &Value) -> Option<Value> {
    if result.get("taskId").is_some() {
        return Some(result.clone());
    }
    if let Some(inner) = result
        .get("structuredContent")
        .filter(|inner| inner.is_object())
    {
        return Some(inner.clone());
    }
    let blocks = result
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| result.as_array().cloned())?;
    blocks.iter().find_map(|block| {
        let text = block.get("text").and_then(Value::as_str)?;
        serde_json::from_str::<Value>(text)
            .ok()
            .filter(|value| value.get("taskId").is_some())
    })
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

pub fn delegation_body(
    server: &str,
    tool: &str,
    input: &Value,
    result: Option<&Value>,
) -> Option<ItemBody> {
    if !SERVERS.contains(&server) || tool != TOOL {
        return None;
    }
    let parsed = result.and_then(structured);
    let target = input.get("target");
    let agent = parsed
        .as_ref()
        .and_then(|value| text_of(value, "providerInstanceId"))
        .or_else(|| target.and_then(|target| text_of(target, "providerInstanceId")))
        .unwrap_or_default();
    Some(ItemBody::Delegation {
        task_id: TaskId::from_raw(
            parsed
                .as_ref()
                .and_then(|value| text_of(value, "taskId"))
                .unwrap_or_default(),
        ),
        child_environment_id: parsed
            .as_ref()
            .and_then(|v| v.get("remoteChild"))
            .and_then(|remote| text_of(remote, "environmentId"))
            .map(str::to_owned),
        child_thread_id: parsed
            .as_ref()
            .and_then(|value| text_of(value, "childThreadId"))
            .map(ThreadId::from_raw),
        agent_id: agent.to_owned(),
        task: text_of(input, "title")
            .or_else(|| text_of(input, "task"))
            .unwrap_or_default()
            .to_owned(),
        task_status: parsed
            .as_ref()
            .and_then(|value| text_of(value, "status"))
            .and_then(DelegationStatus::parse)
            .unwrap_or(DelegationStatus::Starting),
        conclusion: parsed
            .as_ref()
            .and_then(|value| text_of(value, "summary"))
            .map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn linked_children_keep_the_environment_that_owns_the_thread() {
        let result = json!({"taskId":"task","childThreadId":"child","remoteChild":{"environmentId":"remote","threadId":"child"},"status":"running"});
        let Some(ItemBody::Delegation {
            child_environment_id,
            child_thread_id,
            ..
        }) = delegation_body("s1code", "delegate_task", &Value::Null, Some(&result))
        else {
            panic!("missing delegated tool")
        };
        assert_eq!(child_environment_id.as_deref(), Some("remote"));
        assert_eq!(child_thread_id.unwrap().as_str(), "child");
    }

    #[test]
    fn delegate_task_calls_become_delegation_items() {
        let input = json!({ "task": "Review auth", "target": { "providerInstanceId": "codex" } });
        let result = json!({ "content": [{ "type": "text", "text": "{\"taskId\":\"tsk_1\",\"childThreadId\":\"thr_c\",\"status\":\"running\",\"providerInstanceId\":\"codex\"}" }] });
        let Some(ItemBody::Delegation {
            task_id,
            child_environment_id,
            child_thread_id,
            agent_id,
            task,
            task_status,
            conclusion,
        }) = delegation_body("s1code-direct", "delegate_task", &input, Some(&result))
        else {
            panic!("expected a delegation");
        };
        assert_eq!(child_environment_id, None);
        assert_eq!(task_id.as_str(), "tsk_1");
        assert_eq!(child_thread_id.unwrap().as_str(), "thr_c");
        assert_eq!(agent_id, "codex");
        assert_eq!(task, "Review auth");
        assert_eq!(task_status, DelegationStatus::Running);
        assert_eq!(conclusion, None);
        assert!(delegation_body("github", "delegate_task", &input, None).is_none());
        assert!(matches!(
            delegation_body("s1code", "delegate_task", &input, None),
            Some(ItemBody::Delegation {
                task_status: DelegationStatus::Starting,
                ..
            })
        ));
    }
}
