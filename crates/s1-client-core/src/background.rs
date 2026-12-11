use s1_protocol::model::{ThreadStatus, ThreadSummary};
use s1_protocol::task::BackgroundWork;

pub fn pending(thread: &ThreadSummary, status: ThreadStatus) -> Vec<BackgroundWork> {
    thread.pending_background(status.is_busy())
}

pub fn waiting(work: &[BackgroundWork]) -> bool {
    work.iter().any(BackgroundWork::holds)
}
