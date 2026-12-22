use s1_protocol::pull_request::panel::PullRequestPanel;
use s1_protocol::pull_request::{
    PullRequestCheck, PullRequestCheckStatus as Check, PullRequestMergeStop as Stop,
    PullRequestMergeWait, PullRequestMergeability as Mergeability,
    PullRequestReviewDecision as Review, PullRequestState as State,
};

use super::can_merge;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeWaitStep {
    Keep,
    Merge,
    Stop(Stop),
    Finish,
}

pub fn merge_wait_step(panel: &PullRequestPanel, wait: &PullRequestMergeWait) -> MergeWaitStep {
    use MergeWaitStep as Step;
    if panel.snapshot.state != State::Open || panel.in_merge_queue == Some(true) {
        return Step::Finish;
    }
    let Some(head) = panel.head_sha.as_deref() else {
        return Step::Keep;
    };
    if head != wait.head_sha {
        return Step::Stop(Stop::HeadChanged);
    }
    let gate = gate(&panel.checks);
    let any = |statuses: &[Check]| gate.iter().any(|check| statuses.contains(&check.status));
    let review = panel.snapshot.review_decision;
    let stop = if panel.snapshot.is_draft {
        Some(Stop::Draft)
    } else if panel.snapshot.mergeability == Some(Mergeability::Conflicting) {
        Some(Stop::Conflicts)
    } else if review == Some(Review::ChangesRequested) {
        Some(Stop::ChangesRequested)
    } else if any(&[Check::Failure, Check::Cancelled]) {
        Some(Stop::ChecksFailed)
    } else if panel.update_required == Some(true) {
        Some(Stop::Behind)
    } else {
        None
    };
    if let Some(stop) = stop {
        return Step::Stop(stop);
    }
    let settled =
        panel.checks_complete == Some(true) && !any(&[Check::Pending, Check::ActionRequired]);
    if settled && review != Some(Review::ReviewRequired) && can_merge(panel) {
        Step::Merge
    } else {
        Step::Keep
    }
}

fn gate(checks: &[PullRequestCheck]) -> Vec<&PullRequestCheck> {
    let reported = || {
        checks
            .iter()
            .filter(|check| check.placeholder != Some(true))
    };
    let required: Vec<_> = reported()
        .filter(|check| check.required == Some(true))
        .collect();
    if required.is_empty() {
        reported().collect()
    } else {
        required
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MergeWaitStep as Step;
    use s1_protocol::pull_request::PullRequestMergeMethod;
    use serde_json::json;

    fn panel() -> PullRequestPanel {
        serde_json::from_value(json!({
            "snapshot": {
                "state": "open", "title": "test", "head_branch": "feature", "base_branch": "main",
                "is_draft": false, "synced_at": "2026-12-22", "checks_state": "passing",
                "mergeability": "mergeable"
            },
            "head_sha": "abc", "merge_methods": ["squash"], "can_mark_ready": false,
            "checks": [{"name": "build", "status": "success", "required": true}],
            "checks_complete": true, "platform_allows_merge": true, "version": "v1",
            "commits": [], "reviews": []
        }))
        .unwrap()
    }

    fn wait() -> PullRequestMergeWait {
        PullRequestMergeWait {
            method: PullRequestMergeMethod::Squash,
            head_sha: "abc".into(),
            requested_at: "2026-12-22".into(),
            delete_branch: false,
            stopped: None,
        }
    }

    type Change = fn(&mut PullRequestPanel);

    fn step(change: impl FnOnce(&mut PullRequestPanel)) -> Step {
        let mut panel = panel();
        change(&mut panel);
        merge_wait_step(&panel, &wait())
    }

    #[test]
    fn merges_only_the_agreed_head_after_every_gate_settles() {
        assert_eq!(step(|_| {}), Step::Merge);
        for unsettled in [
            (|p: &mut PullRequestPanel| p.head_sha = None) as Change,
            |p| p.checks[0].status = Check::Pending,
            |p| p.checks[0].status = Check::ActionRequired,
            |p| p.checks_complete = Some(false),
            |p| p.snapshot.review_decision = Some(Review::ReviewRequired),
            |p| p.platform_allows_merge = Some(false),
            |p| p.platform_allows_merge = None,
        ] {
            assert_eq!(step(unsettled), Step::Keep);
        }
    }

    #[test]
    fn stops_when_waiting_can_no_longer_end_in_this_merge() {
        let cases: [(Change, Stop); 7] = [
            (|p| p.head_sha = Some("def".into()), Stop::HeadChanged),
            (|p| p.snapshot.is_draft = true, Stop::Draft),
            (
                |p| p.snapshot.mergeability = Some(Mergeability::Conflicting),
                Stop::Conflicts,
            ),
            (
                |p| p.snapshot.review_decision = Some(Review::ChangesRequested),
                Stop::ChangesRequested,
            ),
            (|p| p.checks[0].status = Check::Failure, Stop::ChecksFailed),
            (
                |p| p.checks[0].status = Check::Cancelled,
                Stop::ChecksFailed,
            ),
            (|p| p.update_required = Some(true), Stop::Behind),
        ];
        for (change, stop) in cases {
            assert_eq!(step(change), Step::Stop(stop));
        }
        assert_eq!(step(|p| p.snapshot.state = State::Merged), Step::Finish);
        assert_eq!(step(|p| p.snapshot.state = State::Closed), Step::Finish);
        assert_eq!(step(|p| p.in_merge_queue = Some(true)), Step::Finish);
    }

    #[test]
    fn optional_checks_gate_only_repositories_without_required_ones() {
        let optional = |status| {
            move |panel: &mut PullRequestPanel| {
                panel.checks.push(PullRequestCheck {
                    status,
                    required: Some(false),
                    ..panel.checks[0].clone()
                });
            }
        };
        assert_eq!(step(optional(Check::Failure)), Step::Merge);
        assert_eq!(step(optional(Check::Pending)), Step::Merge);
        let unprotected = |status| {
            move |panel: &mut PullRequestPanel| {
                panel.checks[0].required = Some(false);
                panel.checks[0].status = status;
            }
        };
        assert_eq!(step(unprotected(Check::Pending)), Step::Keep);
        assert_eq!(
            step(unprotected(Check::Failure)),
            Step::Stop(Stop::ChecksFailed)
        );
        assert_eq!(step(unprotected(Check::Success)), Step::Merge);
    }
}
