use std::fmt::Write;

use s1_protocol::model::ThreadSummary;
use s1_protocol::workstream::task::{CheckState, TaskCheck, TaskStage, conditions};

use crate::store::{TaskRow, TaskRun};

const FILES: usize = 20;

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
    text
}

pub(super) fn done(row: &TaskRow, worker: Option<&ThreadSummary>, checked: bool) -> String {
    let who = if checked {
        "Another model checked it."
    } else {
        "Nobody else checked it."
    };
    let waits = match (row.stage, row.reads) {
        (TaskStage::Ready, true) => " The user still has to judge what only they can.",
        (TaskStage::Ready, false) => " Its change waits for the user to merge it.",
        (
            TaskStage::Idea
            | TaskStage::Queue
            | TaskStage::Work
            | TaskStage::Review
            | TaskStage::Done,
            _,
        ) => "",
    };
    let mut text = format!(
        "[s1code: task {} “{}” is done. {who}{waits}]",
        row.id, row.title
    );
    if let Some(worker) = worker.filter(|_| !row.reads) {
        let pulls = worker
            .pull_requests
            .iter()
            .map(|link| link.identity.url.as_str());
        let places: Vec<&str> = worker.branch.as_deref().into_iter().chain(pulls).collect();
        if !places.is_empty() {
            let _ = write!(text, "\nThe change: {}", places.join(", "));
        }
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

pub(super) const REVIEW_AGAIN: &str =
    "The author changed it. Check every condition again and hand in once.";

fn unmet(run: &TaskRun) -> impl Iterator<Item = String> {
    run.report
        .checks
        .iter()
        .filter(|checked| !checked.met)
        .map(|checked| {
            format!(
                "- {}\n  {}",
                checked.text,
                checked.proof.replace('\n', "\n  ")
            )
        })
}

pub(super) fn sent_back(run: &TaskRun) -> String {
    let lines: Vec<String> = unmet(run).collect();
    format!(
        "Another model checked your work. Not met yet:\n{}\n\nCorrect it, check it yourself and hand in again, at the end with `outcome`.",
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
