use s1_protocol::model::{ThreadStatus, ThreadSummary};
use s1_protocol::task::BackgroundWork;

pub fn pending(thread: &ThreadSummary, status: ThreadStatus) -> Vec<BackgroundWork> {
    if status.is_busy() {
        return Vec::new();
    }
    thread.background.clone()
}

pub fn waiting(work: &[BackgroundWork]) -> bool {
    work.iter().any(BackgroundWork::holds)
}
