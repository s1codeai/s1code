use super::*;
use s1_protocol::ops::UsageSources;

fn bucket(turns: u64, start: i64, cost: Option<u64>) -> UsageBucket {
    UsageBucket {
        agent_id: "codex".into(),
        start: Some(start),
        turns,
        input_tokens: turns * 10,
        cost_nanos: cost,
        priced_turns: u64::from(cost.is_some()) * turns,
        ..UsageBucket::default()
    }
}

fn log(id: &str, path: &str, status: UsageSourceStatus, buckets: Vec<UsageBucket>) -> UsageSource {
    UsageSource {
        id: id.into(),
        path: path.into(),
        agent_id: "codex".into(),
        status,
        session_ids: vec![id.into()],
        buckets,
        history: vec![UsageDay {
            turns: 1,
            tokens: 20,
            ..UsageDay::default()
        }],
    }
}

#[test]
fn a_session_spanning_two_directories_counts_once_on_the_same_host() {
    let active = log(
        "active",
        "/sessions",
        UsageSourceStatus::Ok,
        vec![bucket(1, 1, None)],
    );
    let archive = UsageSource {
        session_ids: active.session_ids.clone(),
        ..log(
            "archive",
            "/archived_sessions",
            UsageSourceStatus::Ok,
            vec![bucket(1, 2, None)],
        )
    };
    let machine = report(1, vec![active, archive]);
    let merged = merge_usage([("local", &machine)], false);
    assert_eq!(merged.summary.sessions["codex"], 1);
    assert_eq!(merged.summary.buckets.len(), 2);
}

fn report(at: i64, logs: Vec<UsageSource>) -> UsageSummary {
    UsageSummary {
        sources: Some(UsageSources { read_at: at, logs }),
        ..UsageSummary::default()
    }
}

#[test]
fn shared_logs_count_once_and_independent_logs_add_to_the_same_cell() {
    let local = report(
        1,
        vec![log(
            "disk-a",
            "/logs",
            UsageSourceStatus::Ok,
            vec![bucket(2, 1, Some(4))],
        )],
    );
    let linked = report(
        2,
        vec![log(
            "disk-a",
            "/alias",
            UsageSourceStatus::Ok,
            vec![bucket(2, 1, Some(6))],
        )],
    );
    let remote = report(
        3,
        vec![log(
            "disk-b",
            "/logs",
            UsageSourceStatus::Ok,
            vec![bucket(1, 1, None)],
        )],
    );
    let merged = merge_usage(
        [("local", &local), ("linked", &linked), ("remote", &remote)],
        false,
    );
    assert_eq!(merged.duplicate_sources, [("local".into(), "/logs".into())]);
    assert_eq!(
        merged.summary.buckets,
        [UsageBucket {
            priced_turns: 2,
            ..bucket(3, 1, Some(6))
        }]
    );
    assert_eq!(merged.summary.sessions["codex"], 2);
    assert_eq!(merged.summary.history[0].tokens, 40);
}

#[test]
fn a_newer_partial_scan_can_fill_missing_cells_only() {
    let complete = report(
        1,
        vec![log(
            "disk",
            "/logs",
            UsageSourceStatus::Ok,
            vec![bucket(2, 1, Some(4))],
        )],
    );
    let partial = report(
        2,
        vec![UsageSource {
            session_ids: vec!["one".into(), "two".into(), "three".into()],
            ..log(
                "disk",
                "/logs",
                UsageSourceStatus::Partial,
                vec![bucket(1, 1, Some(2)), bucket(1, 2, None)],
            )
        }],
    );
    let failed = report(
        3,
        vec![log("disk", "/logs", UsageSourceStatus::Failed, vec![])],
    );
    let merged = merge_usage(
        [
            ("partial", &partial),
            ("failed", &failed),
            ("complete", &complete),
        ],
        false,
    );
    assert_eq!(
        merged.summary.buckets,
        [bucket(2, 1, Some(4)), bucket(1, 2, None)]
    );
    assert_eq!(merged.summary.sessions["codex"], 3);
    assert_eq!(merged.summary.history[0].tokens, 20);
}

#[test]
fn a_legacy_scan_is_available_when_viewing_one_machine() {
    let legacy = UsageSummary {
        buckets: vec![bucket(2, 1, None)],
        ..UsageSummary::default()
    };
    let current = report(1, Vec::new());
    let single = merge_usage([("legacy", &legacy)], true);
    assert_eq!(single.summary, legacy);
    let combined = merge_usage([("legacy", &legacy), ("current", &current)], false);
    assert_eq!(combined.incompatible, ["legacy"]);
    assert!(combined.summary.buckets.is_empty());
}
