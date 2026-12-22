use s1_protocol::pull_request::panel::PullRequestPanel;
use s1_protocol::pull_request::{
    PullRequestCheck, PullRequestCheckStatus as Check, PullRequestChecksState as Summary,
    PullRequestMergeability as Mergeability, PullRequestReviewDecision as Review,
    PullRequestState as State, ThreadPullRequestSnapshot,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRequestFocus {
    Merged,
    Closed,
    Queued,
    Conflicts,
    ActionRequired,
    Failing,
    Cancelled,
    ChangesRequested,
    Draft,
    Pending,
    Incomplete,
    ReviewRequired,
    Behind,
    NoChecks,
    UnverifiedChecks,
    NoReview,
    VerifyMerge,
    NoMethod,
    Ready,
}

pub fn snapshot_focus(snapshot: &ThreadPullRequestSnapshot) -> Option<PullRequestFocus> {
    reasons(snapshot, None).first().copied()
}

pub fn can_merge(panel: &PullRequestPanel) -> bool {
    panel.platform_allows_merge == Some(true)
        && panel.snapshot.state == State::Open
        && !panel.snapshot.is_draft
        && panel.in_merge_queue != Some(true)
        && panel.head_sha.as_ref().is_some_and(|head| !head.is_empty())
        && !panel.merge_methods.is_empty()
}

pub fn panel_reasons(panel: &PullRequestPanel) -> Vec<PullRequestFocus> {
    reasons(&panel.snapshot, Some(panel))
}

fn reasons(
    snapshot: &ThreadPullRequestSnapshot,
    panel: Option<&PullRequestPanel>,
) -> Vec<PullRequestFocus> {
    use PullRequestFocus as Focus;
    match snapshot.state {
        State::Merged => return vec![Focus::Merged],
        State::Closed => return vec![Focus::Closed],
        State::Open => {}
    }
    let mut result = Vec::new();
    let mut include = |focus, when| {
        if when {
            result.push(focus);
        }
    };
    let has = |status| match panel {
        Some(detail) => detail
            .checks
            .iter()
            .any(|check| check.status == status && blocks(check, detail)),
        None => snapshot
            .check_statuses
            .as_ref()
            .is_some_and(|states| states.contains(&status)),
    };
    let summary = panel.is_none().then_some(snapshot.checks_state).flatten();
    include(
        Focus::Queued,
        panel.is_some_and(|detail| detail.in_merge_queue == Some(true)),
    );
    include(
        Focus::Conflicts,
        snapshot.mergeability == Some(Mergeability::Conflicting),
    );
    include(Focus::ActionRequired, has(Check::ActionRequired));
    include(
        Focus::Failing,
        has(Check::Failure)
            || (snapshot.check_statuses.is_none() && summary == Some(Summary::Failing)),
    );
    include(Focus::Cancelled, has(Check::Cancelled));
    include(
        Focus::ChangesRequested,
        snapshot.review_decision == Some(Review::ChangesRequested),
    );
    include(Focus::Draft, snapshot.is_draft);
    include(
        Focus::Pending,
        has(Check::Pending) || summary == Some(Summary::Pending),
    );
    include(Focus::Incomplete, panel.is_some_and(incomplete_checks));
    include(
        Focus::ReviewRequired,
        snapshot.review_decision == Some(Review::ReviewRequired),
    );
    let Some(panel) = panel else { return result };
    let behind = panel.update_required == Some(true);
    include(Focus::Behind, behind);
    let missing = panel.checks.is_empty();
    include(
        Focus::NoChecks,
        missing && panel.checks_complete == Some(true),
    );
    include(
        Focus::UnverifiedChecks,
        !missing
            && (has(Check::Neutral)
                || has(Check::Skipped)
                || (!panel
                    .checks
                    .iter()
                    .any(|check| check.status == Check::Success)
                    && !panel.checks.iter().any(|check| blocks(check, panel)))),
    );
    include(Focus::NoReview, snapshot.review_decision.is_none());
    include(
        Focus::VerifyMerge,
        (panel.platform_allows_merge != Some(true) && !behind)
            || snapshot
                .mergeability
                .is_none_or(|value| value == Mergeability::Unknown)
            || snapshot.rebase_required == Some(true)
            || snapshot.base_branch.is_empty()
            || panel.head_sha.as_ref().is_none_or(String::is_empty)
            || panel.version.as_ref().is_none_or(String::is_empty),
    );
    include(Focus::NoMethod, panel.merge_methods.is_empty());
    if result.is_empty() {
        result.push(Focus::Ready);
    }
    result
}

fn incomplete_checks(panel: &PullRequestPanel) -> bool {
    if panel.checks_complete != Some(true)
        || panel
            .checks
            .iter()
            .any(|check| check.placeholder == Some(true))
    {
        return true;
    }
    let any = |statuses: &[Check]| {
        panel
            .checks
            .iter()
            .any(|check| statuses.contains(&check.status))
    };
    match panel.snapshot.checks_state {
        Some(Summary::Failing) => !any(&[Check::Failure, Check::Cancelled]),
        Some(Summary::Pending) => !any(&[Check::Pending, Check::ActionRequired]),
        Some(Summary::Passing) => false,
        None => !panel.checks.is_empty(),
    }
}

fn blocks(check: &PullRequestCheck, panel: &PullRequestPanel) -> bool {
    check.required != Some(false) || panel.platform_allows_merge != Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PullRequestFocus as Focus;
    use serde_json::json;

    fn eligible() -> PullRequestPanel {
        serde_json::from_value(json!({
            "snapshot": {
                "state": "open", "title": "test", "head_branch": "feature", "base_branch": "main",
                "is_draft": false, "synced_at": "2026-12-13", "checks_state": "passing",
                "mergeability": "mergeable", "review_decision": "approved"
            },
            "head_sha": "abc", "merge_methods": ["squash"], "can_mark_ready": false,
            "checks": [{"name": "build", "status": "success", "required": true}],
            "checks_complete": true, "platform_allows_merge": true, "version": "v1",
            "commits": [], "reviews": []
        }))
        .unwrap()
    }

    #[test]
    fn platform_clearance_permits_merge_with_advisories() {
        let mut panel = eligible();
        panel.checks.clear();
        panel.snapshot.checks_state = None;
        panel.snapshot.review_decision = None;
        assert!(can_merge(&panel));
        panel.platform_allows_merge = Some(false);
        assert!(!can_merge(&panel));
        panel.platform_allows_merge = Some(true);
        panel.in_merge_queue = Some(true);
        assert!(!can_merge(&panel));
    }

    #[test]
    fn merge_needs_an_authoritative_fresh_reviewed_result() {
        let panel = eligible();
        assert_eq!(panel_reasons(&panel), [Focus::Ready]);
        for mutate in [
            (|p: &mut PullRequestPanel| p.head_sha = None) as fn(&mut PullRequestPanel),
            |p| p.version = None,
            |p| p.in_merge_queue = Some(true),
            |p| p.snapshot.checks_state = Some(Summary::Pending),
            |p| p.snapshot.checks_state = Some(Summary::Failing),
            |p| p.snapshot.checks_state = None,
            |p| p.platform_allows_merge = Some(false),
            |p| p.platform_allows_merge = None,
            |p| p.checks_complete = Some(false),
            |p| p.checks_complete = None,
            |p| p.checks.clear(),
            |p| p.checks[0].placeholder = Some(true),
            |p| p.checks[0].status = Check::Pending,
            |p| p.checks[0].status = Check::Neutral,
            |p| p.checks[0].status = Check::Skipped,
            |p| p.snapshot.review_decision = None,
            |p| p.snapshot.review_decision = Some(Review::ReviewRequired),
            |p| p.snapshot.review_decision = Some(Review::ChangesRequested),
            |p| p.snapshot.mergeability = Some(Mergeability::Unknown),
            |p| p.merge_methods.clear(),
        ] {
            let mut changed = panel.clone();
            mutate(&mut changed);
            assert!(
                !panel_reasons(&changed).contains(&Focus::Ready),
                "{changed:?}"
            );
        }
    }

    #[test]
    fn old_panels_remain_readable_and_queueing_requires_a_new_confirmation() {
        let mut panel = eligible();
        panel.in_merge_queue = Some(true);
        assert_eq!(panel_reasons(&panel), [Focus::Queued]);
        panel.in_merge_queue = Some(false);
        assert_eq!(panel_reasons(&panel), [Focus::Ready]);
        let mut legacy = serde_json::to_value(panel).unwrap();
        for key in [
            "version",
            "platform_allows_merge",
            "checks_complete",
            "in_merge_queue",
        ] {
            legacy.as_object_mut().unwrap().remove(key);
        }
        let decoded: PullRequestPanel = serde_json::from_value(legacy).unwrap();
        assert_eq!(
            panel_reasons(&decoded),
            [Focus::Incomplete, Focus::VerifyMerge]
        );
    }

    #[test]
    fn preserves_concurrent_reasons_but_retires_them_at_terminal_state() {
        let mut panel = eligible();
        panel.snapshot.is_draft = true;
        panel.snapshot.mergeability = Some(Mergeability::Conflicting);
        panel.snapshot.review_decision = Some(Review::ChangesRequested);
        panel.checks = [
            Check::Cancelled,
            Check::Failure,
            Check::ActionRequired,
            Check::Pending,
        ]
        .map(|status| PullRequestCheck {
            status,
            ..panel.checks[0].clone()
        })
        .to_vec();
        assert_eq!(
            panel_reasons(&panel),
            [
                Focus::Conflicts,
                Focus::ActionRequired,
                Focus::Failing,
                Focus::Cancelled,
                Focus::ChangesRequested,
                Focus::Draft,
                Focus::Pending
            ]
        );
        panel.snapshot.state = State::Merged;
        assert_eq!(panel_reasons(&panel), [Focus::Merged]);
        panel.snapshot.state = State::Closed;
        assert_eq!(panel_reasons(&panel), [Focus::Closed]);
    }

    #[test]
    fn snapshots_distinguish_manual_and_cancelled_runs_without_authorizing_merges() {
        let mut snapshot = eligible().snapshot;
        assert_eq!(snapshot_focus(&snapshot), None);
        snapshot.checks_state = Some(Summary::Failing);
        assert_eq!(snapshot_focus(&snapshot), Some(Focus::Failing));
        snapshot.check_statuses = Some(vec![Check::Cancelled]);
        assert_eq!(snapshot_focus(&snapshot), Some(Focus::Cancelled));
        snapshot.check_statuses = Some(vec![Check::Failure, Check::ActionRequired]);
        assert_eq!(snapshot_focus(&snapshot), Some(Focus::ActionRequired));
    }

    #[test]
    fn a_required_update_names_itself_instead_of_an_unknown_rule() {
        let mut panel = eligible();
        panel.platform_allows_merge = Some(false);
        panel.update_required = Some(true);
        assert_eq!(panel_reasons(&panel), [Focus::Behind]);
        assert!(!can_merge(&panel));
    }

    #[test]
    fn optional_failures_require_platform_clearance_and_a_real_pass() {
        let mut panel = eligible();
        panel.checks.push(PullRequestCheck {
            status: Check::Failure,
            required: Some(false),
            ..panel.checks[0].clone()
        });
        assert_eq!(panel_reasons(&panel), [Focus::Ready]);
        panel.platform_allows_merge = Some(false);
        assert_eq!(panel_reasons(&panel), [Focus::Failing, Focus::VerifyMerge]);
        panel.platform_allows_merge = Some(true);
        panel.checks.remove(0);
        assert_eq!(panel_reasons(&panel), [Focus::UnverifiedChecks]);
    }
}
