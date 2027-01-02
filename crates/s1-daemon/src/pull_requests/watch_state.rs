use s1_protocol::model::Timestamp;
use s1_protocol::pull_request::{
    PullRequestCheck, PullRequestCheckStatus, PullRequestMergeability, PullRequestWatchBaseline,
    ThreadPullRequestWatch,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::forge::pull_requests::{WatchObservation, WatchRemark, timestamp};

const REMARK_WAKE_LIMIT: u32 = 10;
const NO_CHECKS_MS: Timestamp = 15 * 60 * 1000;
const NO_CHECKS_OF_A_TASK_MS: Timestamp = 60 * 1000;

#[derive(Default)]
pub(super) struct Changes {
    pub lines: Vec<String>,
    pub end_watch: bool,
    pub broken: Vec<String>,
    pub still_failing: Vec<String>,
    pub remarks: Vec<String>,
}

pub(super) fn millis(value: &str) -> Option<Timestamp> {
    let parsed = OffsetDateTime::parse(value, &Rfc3339).ok()?;
    i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000).ok()
}

pub(super) fn initial(
    now: Timestamp,
    observation: Option<&WatchObservation>,
) -> ThreadPullRequestWatch {
    let at = timestamp(now);
    let mut watch = ThreadPullRequestWatch {
        started_at: at.clone(),
        head_sha: None,
        failed_checks: Vec::new(),
        passed: false,
        passed_checks: Vec::new(),
        owed_checks: None,
        awaiting_approval: None,
        approval_announced: None,
        remarks_through: at,
        remark_ids: Vec::new(),
        conflicting: false,
        rebase_required: None,
        merge_queue_removal_id: None,
        wakes: 0,
        repairs: None,
        awaiting_baseline: Some(PullRequestWatchBaseline::All),
        checks_awaited_since: None,
        checks_pending: None,
        until: None,
    };
    if let Some(observation) = observation {
        evaluate(&mut watch, observation, now);
        watch.wakes = 0;
    }
    watch
}

pub(super) fn evaluate(
    watch: &mut ThreadPullRequestWatch,
    read: &WatchObservation,
    now: Timestamp,
) -> Changes {
    let moved = read
        .head
        .as_ref()
        .is_some_and(|new| watch.head_sha.as_ref().is_some_and(|old| old != new));
    if moved {
        watch.failed_checks.clear();
        watch.passed_checks.clear();
        watch.owed_checks = None;
        watch.passed = false;
        watch.conflicting = false;
        watch.approval_announced = None;
        watch.awaiting_baseline = None;
        watch.checks_awaited_since = None;
    }
    if read.head.is_some() {
        watch.head_sha.clone_from(&read.head);
    }
    let baseline = watch.awaiting_baseline;
    let Changes {
        mut lines,
        mut broken,
        still_failing,
        ..
    } = check_changes(watch, read, now);
    if read.snapshot.mergeability == Some(PullRequestMergeability::Conflicting)
        && !watch.conflicting
    {
        if baseline != Some(PullRequestWatchBaseline::All) {
            let line = format!(
                "- The branch now conflicts with {}.",
                read.snapshot.base_branch
            );
            broken.push(line.clone());
            lines.push(line);
        }
        watch.conflicting = true;
    } else if read.snapshot.mergeability == Some(PullRequestMergeability::Mergeable) {
        watch.conflicting = false;
    }
    let (remark_count, remarks) = advance_remarks(watch, read);
    let remarks_only = lines.is_empty() && remark_count > 0;
    let mut said = Vec::new();
    if remark_count > 0 {
        said.push(format!("- {remark_count} new comments or reviews:"));
        said.extend(remarks);
        lines.extend_from_slice(&said);
    }
    if !read.incomplete_checks && (read.head.is_some() || !read.checks.is_empty()) {
        watch.awaiting_baseline = None;
    }
    if moved || (!lines.is_empty() && !remarks_only) {
        watch.wakes = 0;
    }
    if remarks_only {
        watch.wakes = watch.wakes.saturating_add(1);
    }
    let end_watch = remarks_only && watch.wakes >= REMARK_WAKE_LIMIT;
    if end_watch {
        lines.push("- s1code stopped watching after repeated comment-only updates.".into());
    }
    Changes {
        lines,
        end_watch,
        broken,
        still_failing,
        remarks: if watch.wakes <= REMARK_WAKE_LIMIT {
            said
        } else {
            Vec::new()
        },
    }
}

fn check_changes(
    watch: &mut ThreadPullRequestWatch,
    read: &WatchObservation,
    now: Timestamp,
) -> Changes {
    let checks: Vec<_> = read
        .checks
        .iter()
        .filter(|check| check.placeholder != Some(true))
        .collect();
    let baseline = watch.awaiting_baseline.is_some();
    let mut lines = Vec::new();
    let failed: Vec<_> = checks
        .iter()
        .copied()
        .filter(|check| failure(check))
        .collect();
    let pending = checks
        .iter()
        .any(|check| check.status == PullRequestCheckStatus::Pending);
    let waiting: Vec<_> = checks
        .iter()
        .copied()
        .filter(|check| check.status == PullRequestCheckStatus::ActionRequired)
        .collect();
    let previous_failures = watch.failed_checks.clone();
    let awaiting = pending || !waiting.is_empty();
    let newly_failed: Vec<_> = failed
        .iter()
        .copied()
        .filter(|check| !watch.failed_checks.contains(&check.name))
        .collect();
    let told_failed = !newly_failed.is_empty() && (!baseline || watch.checks_pending == Some(true));
    if told_failed {
        lines.push("- Checks failed:".into());
        append_checks(&mut lines, &newly_failed);
    }
    let broken = lines.clone();
    let mut still_failing = Vec::new();
    if !waiting.is_empty() && watch.approval_announced != Some(true) && !baseline {
        lines.push("- Checks are waiting for approval or action from a maintainer:".into());
        append_checks(&mut lines, &waiting);
    }
    if !read.incomplete_checks {
        watch.failed_checks = names(failed.iter().copied());
        watch.approval_announced = Some(!waiting.is_empty());
        watch.awaiting_approval = Some(names(waiting.iter().copied()));
    } else {
        watch
            .failed_checks
            .extend(names(newly_failed.iter().copied()));
    }
    if !checks.is_empty() && !read.incomplete_checks {
        still_failing = update_gate(
            watch,
            &checks,
            &failed,
            &previous_failures,
            told_failed,
            &mut lines,
        );
        watch.checks_awaited_since = None;
        watch.checks_pending = Some(awaiting);
    } else if checks.is_empty() && read.head.is_some() && !read.incomplete_checks {
        let awaited = watch
            .checks_awaited_since
            .get_or_insert_with(|| Some(timestamp(now)));
        let patience = match watch.repairs {
            Some(_) => NO_CHECKS_OF_A_TASK_MS,
            None => NO_CHECKS_MS,
        };
        if let Some(since) = awaited.as_deref().and_then(millis)
            && now.saturating_sub(since) >= patience
        {
            lines.push("- No checks have reported after 15 minutes.".into());
            *awaited = None;
        }
        watch.checks_pending = Some(awaited.is_some());
    } else if awaiting {
        watch.checks_pending = Some(true);
    }
    Changes {
        lines,
        broken,
        still_failing,
        end_watch: false,
        remarks: Vec::new(),
    }
}

fn update_gate(
    watch: &mut ThreadPullRequestWatch,
    checks: &[&PullRequestCheck],
    failed: &[&PullRequestCheck],
    previous_failures: &[String],
    told_failed: bool,
    lines: &mut Vec<String>,
) -> Vec<String> {
    let mut still_failing = Vec::new();
    let required: Vec<_> = checks
        .iter()
        .copied()
        .filter(|check| check.required == Some(true))
        .collect();
    let gate = if required.is_empty() {
        checks
    } else {
        &required
    };
    let gate_failed = gate.iter().any(|check| failure(check));
    let pass = gate.iter().all(|check| passed(check))
        && watch.awaiting_approval.as_ref().is_none_or(Vec::is_empty);
    let delay = checks.iter().any(|check| {
        matches!(
            check.status,
            PullRequestCheckStatus::Pending | PullRequestCheckStatus::ActionRequired
        )
    });
    let settled = !delay && failed.is_empty();
    let names_now = names(gate.iter().copied());
    let mut told = std::mem::take(&mut watch.passed_checks);
    if watch.passed && told.is_empty() {
        told.clone_from(&names_now);
    }
    let grew = names_now.iter().any(|name| !told.contains(name));
    let owed = watch.owed_checks.take().unwrap_or_default();
    if pass && (told.is_empty() || grew) {
        if watch.awaiting_baseline.is_none() || (watch.checks_pending == Some(true) && settled) {
            let label = if required.is_empty() { "" } else { "required " };
            lines.push(format!("- All {} {label}checks passed.", gate.len()));
        }
        if !required.is_empty() {
            watch.owed_checks = Some(names(checks.iter().copied().filter(|check| {
                check.required != Some(true) && check.status == PullRequestCheckStatus::Pending
            })));
        }
    } else if settled && !owed.is_empty() {
        lines.push(format!("- All {} checks passed.", checks.len()));
    } else if gate_failed {
        let rerun = previous_failures
            .iter()
            .any(|name| !watch.failed_checks.contains(name));
        if delay && (!owed.is_empty() || rerun || told_failed) {
            watch.owed_checks = Some(watch.failed_checks.clone());
        } else if !delay
            && (!owed.is_empty() || rerun || (told_failed && failed.len() < checks.len()))
        {
            let passed = checks.iter().filter(|check| passed(check)).count();
            still_failing.push(format!(
                "- Every check has finished: {passed} passed, {} still failing:",
                failed.len()
            ));
            append_checks(&mut still_failing, failed);
            lines.extend_from_slice(&still_failing);
        }
    } else if !owed.is_empty() {
        watch.owed_checks = Some(owed);
    }
    watch.passed = pass;
    watch.passed_checks = if gate_failed {
        Vec::new()
    } else if !pass {
        told
    } else if required.is_empty() {
        told.extend(names_now);
        told.sort_unstable();
        told.dedup();
        told
    } else {
        names_now
    };
    still_failing
}

fn failure(check: &PullRequestCheck) -> bool {
    matches!(
        check.status,
        PullRequestCheckStatus::Failure | PullRequestCheckStatus::Cancelled
    )
}

fn passed(check: &PullRequestCheck) -> bool {
    matches!(
        check.status,
        PullRequestCheckStatus::Success
            | PullRequestCheckStatus::Skipped
            | PullRequestCheckStatus::Neutral
    )
}

fn names<'a>(checks: impl Iterator<Item = &'a PullRequestCheck>) -> Vec<String> {
    let mut names: Vec<_> = checks.map(|check| check.name.clone()).collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn append_checks(lines: &mut Vec<String>, checks: &[&PullRequestCheck]) {
    lines.extend(
        checks
            .iter()
            .take(20)
            .map(|check| format!("  - {}", one_line(&check.name))),
    );
}

fn advance_remarks(
    watch: &mut ThreadPullRequestWatch,
    read: &WatchObservation,
) -> (usize, Vec<String>) {
    let Some(remarks) = read.remarks.as_ref() else {
        return (0, Vec::new());
    };
    let Some(through) = millis(&watch.remarks_through) else {
        return (0, Vec::new());
    };
    let mut fresh: Vec<_> = remarks
        .iter()
        .filter_map(|remark| {
            let at = millis(&remark.active_at)?;
            (at > through || (at == through && !watch.remark_ids.contains(&remark.id)))
                .then_some((at, remark))
        })
        .collect();
    fresh.sort_unstable_by(|(a, left), (b, right)| a.cmp(b).then_with(|| left.id.cmp(&right.id)));
    fresh.dedup_by(|(a, left), (b, right)| a == b && left.id == right.id);
    if let Some((latest, _)) = fresh.last() {
        if *latest > through {
            watch.remarks_through = timestamp(*latest);
            watch.remark_ids.clear();
        }
        watch.remark_ids.extend(
            fresh
                .iter()
                .filter(|(at, _)| *at == *latest)
                .map(|(_, remark)| remark.id.clone()),
        );
        watch.remark_ids.sort_unstable();
        watch.remark_ids.dedup();
    }
    fresh.retain(|(_, remark)| actionable(remark, read.viewer.as_deref()));
    (
        fresh.len(),
        fresh
            .into_iter()
            .take(20)
            .map(|(_, remark)| format_remark(remark))
            .collect(),
    )
}

fn actionable(remark: &WatchRemark, viewer: Option<&str>) -> bool {
    let own = viewer.is_some_and(|viewer| {
        remark
            .author
            .as_ref()
            .is_some_and(|author| author.eq_ignore_ascii_case(viewer))
    });
    let acknowledgement = remark.author.as_deref().is_some_and(|author| {
        let login = author.strip_suffix("[bot]").unwrap_or(author);
        login.eq_ignore_ascii_case("coderabbitai")
    }) && remark
        .body
        .contains("<!-- This is an auto-generated reply by CodeRabbit -->")
        && remark.body.contains("Review triggered.");
    !own && !acknowledgement
}

fn format_remark(remark: &WatchRemark) -> String {
    let author = remark.author.as_deref().unwrap_or("someone");
    let location = remark
        .path
        .as_ref()
        .map_or_else(String::new, |path| format!(" on {}", one_line(path)));
    let content = if remark.body.trim().is_empty() {
        match remark.state.as_deref() {
            Some("APPROVED") => "approved",
            Some("CHANGES_REQUESTED") => "requested changes",
            Some("DISMISSED") => "dismissed a review",
            Some(_) | None => "reviewed",
        }
    } else {
        &remark.body
    };
    format!(
        "  - {}{location}: {:?}",
        one_line(author),
        one_line(content)
    )
}

fn one_line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(500)
        .collect()
}
