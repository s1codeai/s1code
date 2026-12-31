use s1_protocol::event::StopReason;
use s1_protocol::model::ThreadStatus;

use crate::store::RunRow;

s1_protocol::string_enum! {
    pub enum Status {
        Idle => "idle",
        Preparing => "preparing",
        Queued => "queued",
        Starting => "starting",
        Running => "running",
        Waiting => "waiting",
        Completed => "completed",
        Interrupted => "interrupted",
        Failed => "failed",
        Cancelled => "cancelled",
        RolledBack => "rolled_back",
    }
}

impl From<ThreadStatus> for Status {
    fn from(status: ThreadStatus) -> Self {
        match status {
            ThreadStatus::Idle => Self::Idle,
            ThreadStatus::Running => Self::Running,
            ThreadStatus::WaitingApproval => Self::Waiting,
            ThreadStatus::Completed => Self::Completed,
            ThreadStatus::Failed => Self::Failed,
            ThreadStatus::Cancelled => Self::Cancelled,
            ThreadStatus::Interrupted => Self::Interrupted,
        }
    }
}

impl Status {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Interrupted | Self::Failed | Self::Cancelled | Self::RolledBack
        )
    }

    pub fn of_run(run: &RunRow) -> Self {
        match (run.ended_at, run.stop_reason) {
            (None, _) => Self::Running,
            (Some(_), Some(StopReason::Cancelled)) => Self::Cancelled,
            (Some(_), Some(StopReason::Failed)) => Self::Failed,
            (Some(_), _) => Self::Completed,
        }
    }
}
