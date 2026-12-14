use s1_protocol::pull_request::PullRequestCheckStatus as Status;
use s1_protocol::review::ReviewCheckRun;
use std::collections::{HashMap, HashSet};

pub struct CheckEvent {
    pub id: String,
    pub name: String,
    pub head_sha: Option<String>,
    pub suite_id: String,
    pub status: Status,
    pub at: String,
    pub url: Option<String>,
    pub recovered: bool,
}

pub fn check_events(mut runs: Vec<ReviewCheckRun>) -> Vec<CheckEvent> {
    runs.sort_by(|a, b| a.completed_at.cmp(&b.completed_at));
    let mut previous = HashMap::new();
    let mut events = Vec::new();
    let mut seen = HashSet::new();
    let unique: Vec<_> = runs
        .iter()
        .rev()
        .filter(|run| seen.insert((&run.head_sha, &run.id)))
        .collect();
    for run in unique.into_iter().rev() {
        let event = |at: &str, status, recovered| CheckEvent {
            id: run.id.clone(),
            name: run.name.clone(),
            head_sha: run.head_sha.clone(),
            suite_id: run.suite_id.clone(),
            status,
            at: at.to_owned(),
            url: run.url.clone(),
            recovered,
        };
        if let Some(start) = &run.started_at
            && run.completed_at.as_ref() != Some(start)
        {
            events.push(event(start, Status::Pending, false));
        }
        if let Some(end) = &run.completed_at
            && run.status != Status::Pending
        {
            let last = previous.insert(
                (
                    run.head_sha.as_deref(),
                    run.suite_id.as_str(),
                    run.name.as_str(),
                ),
                (run.status, end.as_str()),
            );
            let recovered = run.status == Status::Success
                && last.is_some_and(|(status, at)| {
                    status == Status::Failure
                        && run.started_at.as_deref().is_some_and(|start| at <= start)
                });
            events.push(event(end, run.status, recovered));
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use s1_protocol::pull_request::PullRequestCheckStatus as Status;
    use serde_json::json;

    #[test]
    fn a_new_head_is_not_a_rerun_and_repeated_run_ids_are_folded() {
        let runs = serde_json::from_value(json!([
            {"id":"a","suite_id":"one","head_sha":"old","name":"lint","status":"failure","completed_at":"1"},
            {"id":"b","suite_id":"one","head_sha":"new","name":"lint","status":"success","started_at":"2","completed_at":"3"},
            {"id":"b","suite_id":"one","head_sha":"new","name":"lint","status":"success","started_at":"2","completed_at":"3"}
        ])).unwrap();
        let events = super::check_events(runs);
        assert!(events.iter().all(|event| !event.recovered));
        assert_eq!(
            events
                .iter()
                .filter(|event| event.id == "b" && event.status == Status::Success)
                .count(),
            1
        );
    }

    #[test]
    fn check_events_keep_timestamps_and_only_recognize_reruns_in_the_same_suite() {
        let runs = serde_json::from_value(json!([
            {"id":"rerun","suite_id":"one","name":"lint","status":"success",
             "started_at":"2026-01-01T00:02:00Z","completed_at":"2026-01-01T00:03:00Z"},
            {"id":"failed","suite_id":"one","name":"lint","status":"failure",
             "started_at":"2026-01-01T00:00:00Z","completed_at":"2026-01-01T00:01:00Z"},
            {"id":"different","suite_id":"two","name":"lint","status":"success",
             "completed_at":"2026-01-01T00:02:00Z"},
            {"id":"queued","suite_id":"one","name":"test","status":"pending"}
        ]))
        .unwrap();
        let events = super::check_events(runs);
        let event = |id, status| {
            events
                .iter()
                .find(|event| event.id == id && event.status == status)
                .unwrap()
        };
        assert_eq!(event("failed", Status::Pending).at, "2026-01-01T00:00:00Z");
        assert_eq!(event("failed", Status::Failure).at, "2026-01-01T00:01:00Z");
        assert!(event("rerun", Status::Success).recovered);
        assert!(!event("different", Status::Success).recovered);
        assert!(!events.iter().any(|event| event.id == "queued"));
    }
}
