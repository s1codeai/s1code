use std::fmt::Write;

use s1_protocol::asset::embedded;
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::pull_request::PullRequestState;
use s1_protocol::workstream::task::{
    CheckState, TaskCheck, TaskNewsKind, TaskStuck, TaskTrouble, conditions,
};

use super::merges_here;
use crate::store::{TaskRow, TaskRun};

const FILES: usize = 20;
const NOTES: usize = 8;

pub(super) fn page(row: &TaskRow) -> String {
    let mut text = format!("# {}", row.title);
    if !row.said.is_empty() {
        text.push_str("\n\nThe user's words:");
        for said in &row.said {
            let _ = write!(text, "\n> {}", said.replace('\n', "\n> "));
        }
    }
    if !row.body.is_empty() {
        let _ = write!(text, "\n\n{}", row.body);
    }
    text
}

pub(super) fn work(row: &TaskRow) -> String {
    let none = conditions(&row.body).is_empty();
    let note = if none {
        "\n\n[s1code: this page has no condition yet. Hand in with an empty `checks` and say in `summary` what is different now.]"
    } else {
        ""
    };
    format!("{}{note}", page(row))
}

pub(super) fn review(row: &TaskRow, pulls: &[String], result: Option<&str>) -> String {
    let mut text = page(row);
    if row.reads {
        let result = result.unwrap_or("The author left no message.");
        let _ = write!(
            text,
            "\n\n[s1code: this task changes no files. What the author handed in:]\n\n{result}"
        );
    } else {
        text.push_str("\n\n[s1code: the change is on the branch that is checked out here. Compare it with the branch it started from.");
        if !pulls.is_empty() {
            let _ = write!(text, " Pull request: {}.", pulls.join(", "));
        }
        text.push(']');
    }
    text.push_str(&noted(row));
    text
}

fn noted(row: &TaskRow) -> String {
    if row.found.is_empty() {
        return String::new();
    }
    let notes: Vec<String> = row
        .found
        .iter()
        .map(|found| format!("- {}", found.text))
        .collect();
    format!(
        "\n\n[s1code: already noted, do not hand it in as `found` again:]\n{}",
        notes.join("\n")
    )
}

pub(super) const SAY_IT: &str = "\n\n[s1code: the user hears this from you, in this turn. One message for all of it, never `NO_REPLY`.]";

pub(super) fn pulls(worker: Option<&ThreadSummary>) -> Vec<String> {
    worker
        .iter()
        .flat_map(|worker| &worker.pull_requests)
        .map(|link| link.identity.url.clone())
        .collect()
}

pub(super) fn pulls_in(worker: Option<&ThreadSummary>, state: PullRequestState) -> Vec<String> {
    worker
        .iter()
        .flat_map(|worker| &worker.pull_requests)
        .filter(|link| {
            link.snapshot
                .as_ref()
                .is_none_or(|snapshot| snapshot.state == state)
        })
        .map(|link| link.identity.url.clone())
        .collect()
}

pub(super) fn done(
    row: &TaskRow,
    worker: Option<&ThreadSummary>,
    checked: bool,
    news: Option<TaskNewsKind>,
    pictures: &[String],
) -> String {
    let who = if checked {
        "Another model checked it."
    } else {
        "Nobody else checked it."
    };
    let merges = worker.is_some_and(|worker| {
        merges_here(row, worker) || !pulls_in(Some(worker), PullRequestState::Open).is_empty()
    });
    let waits = match (news, merges) {
        (Some(TaskNewsKind::Yours), false) => " The user still has to look at it and accept it.",
        (Some(TaskNewsKind::Yours), true) => " Its change waits for the user to merge it.",
        (Some(TaskNewsKind::Merged), _) => " Its change is merged.",
        (Some(TaskNewsKind::Stuck) | None, _) => "",
    };
    let mut text = format!(
        "[s1code: task {} “{}” is done. {who}{waits}]",
        row.id, row.title
    );
    if let Some(worker) = worker.filter(|_| !row.reads) {
        let places: Vec<String> = worker
            .branch
            .iter()
            .cloned()
            .chain(pulls(Some(worker)))
            .collect();
        if !places.is_empty() {
            let _ = write!(text, "\nThe change: {}", places.join(", "));
        }
    }
    if !pictures.is_empty() {
        let pictures: Vec<String> = pictures.iter().map(|path| embedded(path)).collect();
        let _ = write!(
            text,
            "\nFor the user to look at, copy it into your message: {}",
            pictures.join(" ")
        );
    }
    text.push_str("\n\n");
    text
}

pub(super) fn stuck(row: &TaskRow, stuck: &TaskStuck) -> (String, String, String) {
    let why = match (&stuck.text, stuck.trouble) {
        (Some(text), _) => text.clone(),
        (None, TaskTrouble::Closed) => "Its pull request was closed without a merge.".into(),
        (
            None,
            TaskTrouble::Needs
            | TaskTrouble::Silent
            | TaskTrouble::Failed
            | TaskTrouble::SentBack
            | TaskTrouble::NotStarted,
        ) => stuck.trouble.to_string(),
    };
    (
        format!("Task {} “{}” is stuck ({}):\n", row.id, row.title, stuck.trouble),
        why,
        "\n\nChange its page, split it or drop it with `project_tasks`, then `start` it again. Leave it when only the user can help. Tell them the reason and the next step either way.".into(),
    )
}

pub(super) fn merged(row: &TaskRow, worker: Option<&ThreadSummary>) -> (String, String, String) {
    (
        format!(
            "[s1code: the change of task {} “{}” is merged.]\n{}\n\n",
            row.id,
            row.title,
            pulls_in(worker, PullRequestState::Merged).join(", ")
        ),
        row.summary.clone().unwrap_or_default(),
        String::new(),
    )
}

pub(super) fn found(row: &TaskRow, heard_until: Option<Timestamp>) -> String {
    let new: Vec<&str> = row
        .found
        .iter()
        .filter(|found| heard_until.is_none_or(|until| found.at > until))
        .map(|found| found.text.as_str())
        .collect();
    if new.is_empty() {
        return String::new();
    }
    let mut text = "\n\nSeen beside it, not part of the change:".to_owned();
    for found in new.iter().take(NOTES) {
        let _ = write!(text, "\n- {}", found.replace('\n', "\n  "));
    }
    if new.len() > NOTES {
        let _ = write!(text, "\n- and {} more on the page", new.len() - NOTES);
    }
    text
}

pub(super) fn handed_in(row: &TaskRow, checks: &[TaskCheck]) -> String {
    let mut text = format!(
        "What it handed in:\n\n{}",
        row.summary.as_deref().unwrap_or("No summary.")
    );
    for check in checks {
        let proof = check.proof.as_deref().unwrap_or_default();
        let _ = match (check.yours, check.state) {
            (true, CheckState::Open | CheckState::Claimed | CheckState::Unmet) => {
                write!(text, "\n- for the user: {}\n  {proof}", check.text)
            }
            (true, CheckState::Met)
            | (
                false,
                CheckState::Open | CheckState::Claimed | CheckState::Met | CheckState::Unmet,
            ) => {
                write!(text, "\n- [x] {}\n  {proof}", check.text)
            }
        };
    }
    text
}

pub(super) fn review_again(row: &TaskRow) -> String {
    format!(
        "The author changed it. Check every condition again and hand in once.\n\n{}{}",
        page(row),
        noted(row)
    )
}

fn unmet(run: &TaskRun) -> impl Iterator<Item = String> {
    let report = &run.report;
    let checks = report.checks.iter().filter(|checked| !checked.met);
    let checks = checks.map(|checked| {
        format!(
            "- {}\n  {}",
            checked.text,
            checked.proof.replace('\n', "\n  ")
        )
    });
    let caused = report.caused.iter();
    checks.chain(caused.map(|text| {
        let text = text.replace('\n', "\n  ");
        format!("- Your change caused this: {text}")
    }))
}

pub(super) fn sent_back(run: &TaskRun) -> String {
    let lines: Vec<String> = unmet(run).collect();
    format!(
        "Another model checked your work. Not right yet:\n{}\n\nCorrect it, check it yourself and hand in again, at the end with `outcome`.",
        lines.join("\n")
    )
}

pub(super) fn reasons(run: &TaskRun) -> String {
    let lines: Vec<String> = run
        .report
        .checks
        .iter()
        .filter(|checked| !checked.met)
        .map(|checked| checked.proof.clone())
        .chain(run.report.caused.iter().cloned())
        .collect();
    lines.join("\n")
}

pub(super) fn carry_on(row: &TaskRow) -> String {
    format!(
        "The page changed. Do what is new or not met, leave the rest, and hand in again. It now reads:\n\n{}",
        page(row)
    )
}

pub(super) fn go_on(row: &TaskRow) -> String {
    format!(
        "Your work on this stopped before it was handed in. Look at what is already there, finish what is missing and hand in, at the end with `outcome`. The page:\n\n{}",
        page(row)
    )
}

pub(super) fn conflicts(branch: &str, files: &[String]) -> String {
    format!(
        "The user merged this, and it conflicts with `{branch}` in:\n{}\n\nMerge `{branch}` into your branch so that both changes keep working, commit, check every condition again and hand in, at the end with `outcome`.",
        listed(files)
    )
}

pub(super) fn uncommitted(files: &[String]) -> String {
    format!(
        "The user wants to merge this, and your worktree holds changes that are not committed:\n{}\n\nCommit what belongs to the task, remove what does not, and hand in again, at the end with `outcome`.",
        listed(files)
    )
}

fn listed(files: &[String]) -> String {
    let lines: Vec<String> = files
        .iter()
        .take(FILES)
        .map(|file| format!("- {file}"))
        .collect();
    lines.join("\n")
}

pub(super) const NUDGE_WORK: &str = "Your turn ended without a complete hand-in. When every condition is checked, call `project_report` with `outcome` and one entry for every condition. When something is missing, go on with it, or hand in `stuck` with `needs`.";
pub(super) const NUDGE_REVIEW: &str = "Your turn ended without a result. Call `project_report` once with `outcome` and one entry for every condition.";

pub(super) fn fill(rows: &[&TaskRow], whole: bool) -> String {
    let pages: Vec<String> = rows
        .iter()
        .map(|row| format!("{}\n\n{}", row.id, page(row)))
        .collect();
    let whole = if whole {
        " They want it as one task, do not split it."
    } else {
        ""
    };
    format!(
        "The user wrote this on the list. Complete it with `project_tasks`.{whole} Then reply `NO_REPLY`.\n\n{}",
        pages.join("\n\n---\n\n")
    )
}
