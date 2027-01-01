use s1_protocol::ids::ThreadId;
use s1_protocol::model::{ThreadStatus, ThreadSummary, Timestamp};
use s1_protocol::task::BackgroundWork;

pub fn pending(thread: &ThreadSummary, status: ThreadStatus) -> Vec<BackgroundWork> {
    thread.pending_background(status.is_busy())
}

pub fn waiting(work: &[BackgroundWork]) -> bool {
    work.iter().any(BackgroundWork::holds)
}

pub fn runs_agent(work: &[BackgroundWork]) -> bool {
    work.iter().any(BackgroundWork::runs_agent)
}

pub fn waits_on_user(work: &[BackgroundWork]) -> bool {
    work.iter().any(|task| task.needs_user_action)
}

pub fn news_at(thread: &ThreadSummary) -> Timestamp {
    let posted = thread
        .workstream
        .as_ref()
        .filter(|stream| stream.unread > 0)
        .and_then(|stream| stream.posted_at);
    thread.replied_at.max(posted).unwrap_or(thread.updated_at)
}

pub fn relayed_children(thread: &ThreadSummary) -> Vec<ThreadId> {
    thread
        .background
        .iter()
        .filter(|work| !work.delegated)
        .filter_map(|work| work.child_thread_id.clone())
        .collect()
}

pub fn running_subagents(thread: &ThreadSummary) -> u32 {
    let count = thread
        .background
        .iter()
        .filter(|work| work.runs_agent())
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}
