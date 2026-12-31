use serde_json::Value;

use crate::ids::{TaskId, ThreadId};
use crate::item::DelegationStatus;

const START: &str = "Delegated task ";
const PLACES: [&str; 3] = [" in child thread ", " in thread ", "threadId "];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome<'a> {
    pub thread_id: &'a str,
    pub title: &'a str,
    pub status: Option<DelegationStatus>,
    pub text: &'a str,
}

pub fn heading(task: &TaskId, title: &str, place: &str, status: DelegationStatus) -> String {
    format!("{START}{task} ({title}){place} [{status}]")
}

pub fn child_place(child: &ThreadId) -> String {
    format!("{}{child}", PLACES[0])
}

pub fn remote_place(child: &ThreadId, environment: &str) -> String {
    format!("{}{child} on environment {environment}", PLACES[1])
}

fn outcome(part: &str) -> Option<Outcome<'_>> {
    let (head, rest) = part.split_once('\n').unwrap_or((part, ""));
    let (title, thread_id) = PLACES.iter().find_map(|place| {
        let (before, after) = head.split_once(&format!("{place}{}", ThreadId::PREFIX))?;
        let length = after
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .unwrap_or(after.len());
        let start = head.len() - after.len() - ThreadId::PREFIX.len();
        let title = before
            .split_once(" (")
            .and_then(|(_, title)| title.strip_suffix(')'))
            .unwrap_or_default();
        Some((title, &head[start..start + ThreadId::PREFIX.len() + length]))
    })?;
    let status = head
        .rsplit_once('[')
        .and_then(|(_, tail)| DelegationStatus::parse(tail.split(']').next()?));
    Some(Outcome {
        thread_id,
        title,
        status,
        text: rest.trim(),
    })
}

pub fn outcomes(text: &str) -> impl Iterator<Item = Outcome<'_>> {
    let mut starts: Vec<usize> = text
        .match_indices(START)
        .map(|(at, _)| at)
        .filter(|at| *at == 0 || text[..*at].ends_with("\n\n"))
        .collect();
    starts.push(text.len());
    let parts: Vec<_> = starts
        .windows(2)
        .filter_map(|range| outcome(&text[range[0]..range[1]]))
        .collect();
    parts.into_iter()
}

pub fn sent_to(result: &Value) -> Option<(String, Option<String>)> {
    let found = structured(result, "threadId")?;
    let text = |key: &str| found[key].as_str().map(str::to_owned);
    Some((text("threadId")?, text("taskId")))
}

pub fn structured(result: &Value, key: &str) -> Option<Value> {
    if result.get(key).is_some() {
        return Some(result.clone());
    }
    if let Some(inner) = result
        .get("structuredContent")
        .filter(|inner| inner.is_object())
    {
        return Some(inner.clone());
    }
    result
        .get("content")
        .and_then(Value::as_array)
        .or_else(|| result.as_array())?
        .iter()
        .find_map(|block| {
            serde_json::from_str::<Value>(block.get("text")?.as_str()?)
                .ok()
                .filter(|value| value.get(key).is_some())
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_wake_names_the_chats_that_caused_it_and_what_they_said() {
        let task = TaskId::from_raw("tsk_1");
        let first = heading(
            &task,
            "Merge the [icon] cache",
            &child_place(&ThreadId::from_raw("thr_a1")),
            DelegationStatus::Completed,
        );
        let second = heading(
            &task,
            "Shrink it",
            &child_place(&ThreadId::from_raw("thr_b2")),
            DelegationStatus::Failed,
        );
        let text = format!(
            "{first}:\nStart is 380 ms faster.\n\nDetails.\n\n{second}. Use task_status with taskId tsk_1 to read the result."
        );
        assert_eq!(
            outcomes(&text).collect::<Vec<_>>(),
            [
                Outcome {
                    thread_id: "thr_a1",
                    title: "Merge the [icon] cache",
                    status: Some(DelegationStatus::Completed),
                    text: "Start is 380 ms faster.\n\nDetails.",
                },
                Outcome {
                    thread_id: "thr_b2",
                    title: "Shrink it",
                    status: Some(DelegationStatus::Failed),
                    text: "",
                },
            ]
        );
        let question = "Delegated task tsk_1 is blocked on a question and cannot continue until it is answered. Read it with s1_pending_request action read, threadId thr_c3, and requestId req_1.";
        let asked = outcomes(question).next().unwrap();
        assert_eq!((asked.thread_id, asked.title), ("thr_c3", ""));
        assert_eq!(outcomes("The routine “Measure” is due.").count(), 0);
    }

    #[test]
    fn a_sent_message_names_its_chat_in_every_result_shape() {
        let body = json!({"threadId": "thr_a", "taskId": "tsk_2", "delivery": "started"});
        let text = json!([{"type": "text", "text": body.to_string()}]);
        for result in [
            body.clone(),
            json!({"structuredContent": body}),
            json!({"content": text}),
            text,
        ] {
            let found = sent_to(&result).unwrap();
            assert_eq!(found, ("thr_a".to_owned(), Some("tsk_2".to_owned())));
        }
        assert!(sent_to(&json!({"error": "gone"})).is_none());
    }
}
