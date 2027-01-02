use serde::{Deserialize, Serialize};

use super::task::TaskTrouble;
use crate::ids::ProjectTaskId;
use crate::pull_request::{PullRequestChecksState, PullRequestState, ThreadPullRequestSnapshot};
use crate::string_enum;

string_enum! {
    pub enum PullPhase {
        Draft => "draft",
        Open => "open",
        Failing => "failing",
        Merged => "merged",
        Closed => "closed",
    }
}

impl PullPhase {
    pub fn of(snapshot: &ThreadPullRequestSnapshot) -> Self {
        let failing = snapshot.checks_state == Some(PullRequestChecksState::Failing);
        match snapshot.state {
            PullRequestState::Merged => Self::Merged,
            PullRequestState::Closed => Self::Closed,
            PullRequestState::Open if failing => Self::Failing,
            PullRequestState::Open if snapshot.is_draft => Self::Draft,
            PullRequestState::Open => Self::Open,
        }
    }

    pub fn has_ended(self) -> bool {
        match self {
            Self::Merged | Self::Closed => true,
            Self::Draft | Self::Open | Self::Failing => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Pull {
        number: u32,
        phase: PullPhase,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        named: bool,
    },
    Checks {
        workflow: String,
        branch: String,
    },
    Stuck {
        task_id: ProjectTaskId,
        title: String,
        trouble: TaskTrouble,
    },
    Fixed {
        repository: String,
        number: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
    },
    Packages {
        name: String,
        version: String,
        more: u32,
    },
}

impl Event {
    pub fn told(&self, subject: &str) -> String {
        match self {
            Self::Pull { number, phase, .. } => {
                let what = match phase {
                    PullPhase::Draft => "is a draft",
                    PullPhase::Open => "is open",
                    PullPhase::Failing => "fails its checks",
                    PullPhase::Merged => "was merged",
                    PullPhase::Closed => "was closed",
                };
                format!("Pull request #{number} {what}: {subject}")
            }
            Self::Checks { workflow, branch } => format!("{workflow} fails on {branch}"),
            Self::Stuck { title, .. } => format!("Stuck: {title}"),
            Self::Fixed {
                repository,
                number,
                version: Some(version),
            } => format!("{repository}#{number} is fixed in {version}: {subject}"),
            Self::Fixed {
                repository,
                number,
                version: None,
            } => format!("{repository}#{number} is fixed: {subject}"),
            Self::Packages {
                name,
                version,
                more: 0,
            } => format!("{name} {version} is out"),
            Self::Packages {
                name,
                version,
                more,
            } => format!("{name} {version} is out, and {more} more dependencies"),
        }
    }
}
