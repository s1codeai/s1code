use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::string_enum;

string_enum! {
    pub enum Isolation {
        Shared => "shared",
        Worktree => "worktree",
        Cloud => "cloud",
    }
}

string_enum! {
    pub enum DelegationMode {
        Async => "async",
        Wait => "wait",
    }
}

string_enum! {
    #[derive(PartialOrd, Ord, Default)]
    pub enum InteractionMode {
        Plan => "plan",
        #[default]
        Default => "default",
    }
}

string_enum! {
    pub enum CompletionWake {
        Always => "always",
        SettledOnly => "settled_only",
    }
}

string_enum! {
    pub enum CompletionDelivery {
        Pending => "pending",
        Claimed => "claimed",
        Acknowledged => "acknowledged",
        Delivered => "delivered",
        Disposed => "disposed",
    }
}

string_enum! {
    pub enum WorkState {
        Working => "working",
        WaitingForChildren => "waiting_for_children",
        ResultAvailable => "result_available",
    }
}

string_enum! {
    pub enum BackgroundKind {
        Subagent => "subagent",
        Command => "command",
        Monitor => "monitor",
        BackgroundTask => "background_task",
    }
}

impl BackgroundKind {
    pub fn always_holds(self) -> bool {
        matches!(self, Self::Subagent | Self::BackgroundTask)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundWork {
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<crate::ids::ItemId>,
    pub kind: BackgroundKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_thread_id: Option<crate::ids::ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<crate::model::Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<crate::model::Timestamp>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaited: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_user_action: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delegated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queued: bool,
}

impl BackgroundWork {
    pub fn subagent(
        task_id: String,
        child: Option<crate::ids::ThreadId>,
        title: String,
        started_at: crate::model::Timestamp,
    ) -> Self {
        Self {
            task_id,
            item_id: None,
            kind: BackgroundKind::Subagent,
            label: (!title.trim().is_empty()).then_some(title),
            command: None,
            progress: None,
            child_thread_id: child,
            pull_request_number: None,
            started_at: Some(started_at),
            scheduled_at: None,
            awaited: false,
            needs_user_action: false,
            delegated: false,
            queued: false,
        }
    }

    pub fn runs_agent(&self) -> bool {
        self.kind == BackgroundKind::Subagent && !self.queued
    }

    pub fn holds(&self) -> bool {
        self.awaited || self.kind.always_holds()
    }

    pub fn blocks_done(&self) -> bool {
        self.pull_request_number.is_none() && self.holds()
    }
}

impl crate::model::ThreadSummary {
    pub fn pending_background(&self, active: bool) -> Vec<BackgroundWork> {
        if active {
            return Vec::new();
        }
        let mut work = self.background.clone();
        for watch in self
            .pull_requests
            .iter()
            .filter_map(crate::pull_request::ThreadPullRequestLink::watch_task)
        {
            if let Some(task) = work.iter_mut().find(|task| task.task_id == watch.task_id) {
                *task = watch;
            } else {
                work.push(watch);
            }
        }
        work
    }
}

string_enum! {
    pub enum TransferKind {
        Fork => "fork",
        ProviderHandoff => "provider_handoff",
        MergeBack => "merge_back",
        SubagentSpawn => "subagent_spawn",
        SubagentResult => "subagent_result",
        SideChat => "side_chat",
    }
}

string_enum! {
    pub enum TransferStatus {
        Pending => "pending",
        ResolvedNative => "resolved_native",
        ResolvedPortable => "resolved_portable",
        Failed => "failed",
        Consumed => "consumed",
        Superseded => "superseded",
    }
}

impl DelegationMode {
    pub fn completion_wake(self) -> CompletionWake {
        match self {
            Self::Async => CompletionWake::Always,
            Self::Wait => CompletionWake::SettledOnly,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderOption {
    pub id: String,
    pub value: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trips<T>(all: &[T], as_str: fn(T) -> &'static str, parse: fn(&str) -> Option<T>)
    where
        T: Copy + PartialEq + std::fmt::Debug + Serialize,
    {
        for value in all.iter().copied() {
            assert_eq!(serde_json::to_value(value).unwrap(), as_str(value));
            assert_eq!(parse(as_str(value)), Some(value));
        }
    }

    #[test]
    fn wire_names_round_trip() {
        round_trips(Isolation::ALL, Isolation::as_str, Isolation::parse);
        round_trips(
            DelegationMode::ALL,
            DelegationMode::as_str,
            DelegationMode::parse,
        );
        round_trips(
            InteractionMode::ALL,
            InteractionMode::as_str,
            InteractionMode::parse,
        );
        round_trips(
            CompletionWake::ALL,
            CompletionWake::as_str,
            CompletionWake::parse,
        );
        round_trips(
            CompletionDelivery::ALL,
            CompletionDelivery::as_str,
            CompletionDelivery::parse,
        );
        round_trips(WorkState::ALL, WorkState::as_str, WorkState::parse);
        assert_eq!(CompletionWake::SettledOnly.as_str(), "settled_only");
        assert_eq!(
            WorkState::WaitingForChildren.as_str(),
            "waiting_for_children"
        );
    }
}
