use s1_protocol::model::{ThreadStatus, ThreadSummary};
use s1_protocol::task::{BackgroundKind, BackgroundWork};

pub fn pending(thread: &ThreadSummary, status: ThreadStatus) -> Vec<BackgroundWork> {
    thread.pending_background(status.is_busy())
}

pub fn waiting(work: &[BackgroundWork]) -> bool {
    work.iter().any(BackgroundWork::holds)
}

pub fn waits_on_user(work: &[BackgroundWork]) -> bool {
    work.iter().any(|task| task.needs_user_action)
}

pub fn running_subagents(thread: &ThreadSummary) -> u32 {
    let count = thread
        .background
        .iter()
        .filter(|work| work.kind == BackgroundKind::Subagent)
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}
