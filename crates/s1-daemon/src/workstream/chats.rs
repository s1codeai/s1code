use std::collections::BTreeSet;

use s1_protocol::ids::ThreadId;
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::{
    PullRequestChecksState, PullRequestState, ThreadPullRequestSnapshot,
};

use crate::store::{DelegatedTask, Store, StoreResult};

const NAMED: usize = 8;
const NOTE_BYTES: usize = 1_500;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    Asking,
    Quiet,
    Working,
    Queued,
    Failed,
    Stopped,
    Finished,
}

impl Standing {
    fn of(chat: &ThreadSummary, task: &DelegatedTask) -> Self {
        if chat.pending_request.is_some() {
            return Self::Asking;
        }
        if task.is_queued() {
            return Self::Queued;
        }
        if chat.status.is_busy() {
            let quiet = chat.project_chat.as_ref().is_some_and(|chat| chat.quiet);
            return if quiet { Self::Quiet } else { Self::Working };
        }
        match task.status {
            DelegationStatus::Queued
            | DelegationStatus::Starting
            | DelegationStatus::Running
            | DelegationStatus::Waiting => Self::Working,
            DelegationStatus::Failed => Self::Failed,
            DelegationStatus::Cancelled | DelegationStatus::Interrupted => Self::Stopped,
            DelegationStatus::Completed => Self::Finished,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Asking => "asks something",
            Self::Quiet => "no output for 20 minutes",
            Self::Working => "working",
            Self::Queued => "queued",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Finished => "finished",
        }
    }
}

fn checks(snapshot: &ThreadPullRequestSnapshot) -> &'static str {
    match snapshot.checks_state {
        Some(PullRequestChecksState::Failing) => " with failed checks",
        Some(PullRequestChecksState::Pending) => " with running checks",
        Some(PullRequestChecksState::Passing) => " with passed checks",
        None => "",
    }
}

fn line(chat: &ThreadSummary, standing: Standing) -> String {
    let pulls: String = chat
        .pull_requests
        .iter()
        .filter_map(|link| {
            let snapshot = link.snapshot.as_ref()?;
            let checks = match snapshot.state {
                PullRequestState::Open => checks(snapshot),
                PullRequestState::Closed | PullRequestState::Merged => "",
            };
            Some(format!(
                ", {} {}{checks}",
                link.identity.url, snapshot.state
            ))
        })
        .collect();
    let after: Vec<_> = chat
        .project_chat
        .iter()
        .flat_map(|chat| &chat.after)
        .map(ThreadId::as_str)
        .collect();
    let after = if after.is_empty() {
        String::new()
    } else {
        format!(" after {}", after.join(", "))
    };
    format!(
        "- “{}” {}: {}{after}{pulls}",
        chat.title,
        chat.thread_id,
        standing.text()
    )
}

fn open_questions(store: &Store, project: &ThreadId) -> StoreResult<Option<String>> {
    let asked = store.open_asks(project)?;
    if asked.is_empty() {
        return Ok(None);
    }
    let lines: Vec<_> = asked
        .iter()
        .take(NAMED)
        .map(|asked| format!("- {}", asked.post.title))
        .collect();
    Ok(Some(format!(
        "Questions the user has not answered yet:\n{}",
        lines.join("\n")
    )))
}

pub(crate) fn note(store: &Store, project: &ThreadId) -> StoreResult<Option<String>> {
    let mut seen = BTreeSet::new();
    let mut chats = Vec::new();
    for task in store.tasks_for_parent(project)?.iter().rev() {
        let Some(id) = &task.child_thread_id else {
            continue;
        };
        if !seen.insert(id.clone()) || !store.has_thread(id)? {
            continue;
        }
        let chat = store.thread(id)?;
        if !chat.archived && !chat.organization.is_done() {
            chats.push((Standing::of(&chat, task), chat));
        }
    }
    let questions = open_questions(store, project)?;
    if chats.is_empty() {
        return Ok(questions.map(|questions| format!("Note: {questions}")));
    }
    chats.sort_by_key(|(standing, _)| *standing);
    let mut lines = Vec::new();
    let mut room = NOTE_BYTES;
    for (standing, chat) in chats.iter().take(NAMED) {
        let line = line(chat, *standing);
        if line.len() >= room {
            break;
        }
        room -= line.len() + 1;
        lines.push(line);
    }
    if chats.len() > lines.len() {
        lines.push(format!("- and {} more", chats.len() - lines.len()));
    }
    let questions = questions.map_or_else(String::new, |text| format!("\n\n{text}"));
    Ok(Some(format!(
        "Note: the chats you sent out, as they stand now:\n{}{questions}",
        lines.join("\n")
    )))
}
