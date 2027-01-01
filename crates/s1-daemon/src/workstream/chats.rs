use std::collections::BTreeSet;

use s1_protocol::ids::{PostId, ThreadId};
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::pull_request::{
    PullRequestChecksState, PullRequestState, ThreadPullRequestSnapshot,
};
use s1_protocol::workstream::weight::WorkRow;

use super::clock;
use crate::store::{DelegatedTask, Store, StoreResult, StoredPost};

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
                ", #{} ({}) {}{checks}",
                link.identity.key.number, link.identity.url, snapshot.state
            ))
        })
        .collect();
    let after: Vec<_> = chat
        .project_chat
        .iter()
        .flat_map(|chat| &chat.after)
        .map(ThreadId::as_str)
        .collect();
    let standing = if standing == Standing::Queued && !after.is_empty() {
        format!("waits for {}", after.join(", "))
    } else {
        standing.text().to_owned()
    };
    let work = chat.project_chat.as_ref().and_then(|chat| chat.work);
    let weight = match work.map(|work| work.row) {
        Some(row @ (WorkRow::Light | WorkRow::Heavy | WorkRow::Review)) => format!(", {row}"),
        Some(WorkRow::Stronger) => format!(", {}", WorkRow::Heavy),
        Some(WorkRow::Standard) | None => String::new(),
    };
    format!(
        "- “{}” {}: {standing}{weight}{pulls}",
        chat.title, chat.thread_id
    )
}

fn questions(
    store: &Store,
    project: &ThreadId,
    asked: &[StoredPost],
    now: Timestamp,
) -> StoreResult<Vec<String>> {
    asked
        .iter()
        .take(NAMED)
        .map(|StoredPost { post, .. }| {
            let by = if post.thread_id == *project {
                "you".to_owned()
            } else {
                format!("“{}”", store.thread(&post.thread_id)?.title)
            };
            Ok(format!(
                "- “{}” asked by {by} {}",
                post.title,
                clock::ago(post.created_at, now)
            ))
        })
        .collect()
}

fn lines(store: &Store, project: &ThreadId) -> StoreResult<Vec<String>> {
    let mut seen = BTreeSet::new();
    let mut chats = Vec::new();
    for task in store.tasks_for_parent(project)?.iter().rev() {
        let Some(id) = &task.child_thread_id else {
            continue;
        };
        if !seen.insert(id.clone()) || !store.has_thread(id)? || store.run_of_chat(id)?.is_some() {
            continue;
        }
        let chat = store.thread(id)?;
        if !chat.archived && !chat.organization.is_done() {
            chats.push((Standing::of(&chat, task), chat));
        }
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
    Ok(lines)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Told {
    asked: Vec<PostId>,
    tasks: Vec<String>,
    chats: Vec<String>,
}

pub(crate) struct Standings {
    pub told: Told,
    pub text: String,
}

pub(crate) fn standings(
    store: &Store,
    project: &ThreadId,
    now: Timestamp,
) -> StoreResult<Standings> {
    let asked = store.open_asks(project)?;
    let chats = lines(store, project)?;
    let tasks = super::tasks::overview(store, project)?;
    let text = [
        (
            "Waiting for the user",
            questions(store, project, &asked, now)?,
        ),
        ("The list", tasks.clone()),
        ("Other chats", chats.clone()),
    ]
    .into_iter()
    .map(|(name, lines)| match lines.as_slice() {
        [] => format!("{name}: none"),
        lines => format!("{name}:\n{}", lines.join("\n")),
    })
    .collect::<Vec<_>>()
    .join("\n");
    Ok(Standings {
        told: Told {
            asked: asked.into_iter().map(|asked| asked.post.post_id).collect(),
            tasks,
            chats,
        },
        text,
    })
}

pub(crate) fn now_line(now: Timestamp, last_wrote: Option<Timestamp>) -> String {
    let now_is = format!("Now: {}.", clock::stamp(now));
    match last_wrote {
        Some(at) => format!("{now_is} The user last wrote {}.", clock::ago(at, now)),
        None => now_is,
    }
}
