pub mod ask;
pub mod card;
pub mod event;
pub mod feed;
pub mod folder;
pub mod routine;
pub mod task;
pub mod watch;
pub mod weight;

use serde::{Deserialize, Serialize};

use crate::ids::{ClientMsgId, ThreadId};
use crate::model::{Actor, Timestamp};
use crate::model_selection::ModelSelection;
use crate::ops::ThreadCreateParams;
use crate::permission::PermissionMode;
use crate::string_enum;
use weight::{WorkModelChange, WorkModels, WorkPick};

pub const DEFAULT_CHILD_LIMIT: u32 = 3;
pub const MAX_CHILD_LIMIT: u32 = 12;
pub const MAX_ICON_LEN: usize = 48;
pub const GOAL_CHARS: usize = 300;

string_enum! {
    pub enum InterfaceLanguage {
        English => "en",
        Chinese => "zh-CN",
    }
}

string_enum! {
    pub enum WorkstreamColor {
        Red => "red",
        Orange => "orange",
        Yellow => "yellow",
        Green => "green",
        Cyan => "cyan",
        Blue => "blue",
        Purple => "purple",
        Pink => "pink",
    }
}

string_enum! {
    pub enum WorkstreamRefusal {
        BriefTooLong => "brief_too_long",
        FileExists => "file_exists",
        FileMissing => "file_missing",
        FileName => "file_name",
        FileTooLarge => "file_too_large",
        FolderBranch => "folder_branch",
        FolderChanges => "folder_changes",
        GoalTooLong => "goal_too_long",
        MemoryText => "memory_text",
        MemoryTooLong => "memory_too_long",
        MemoryTopic => "memory_topic",
        MemoryFull => "memory_full",
        MemoryMissing => "memory_missing",
        MemoryAmbiguous => "memory_ambiguous",
        MemoryChanged => "memory_changed",
        NotAFile => "not_a_file",
        PostBody => "post_body",
        PostFiles => "post_files",
        PostOptions => "post_options",
        PostOwner => "post_owner",
        PostTitle => "post_title",
        RoutineName => "routine_name",
        RoutinePrompt => "routine_prompt",
        RoutineSchedule => "routine_schedule",
        RoutinesFull => "routines_full",
        TaskBody => "task_body",
        TaskChanged => "task_changed",
        TaskMissing => "task_missing",
        TaskStage => "task_stage",
        TaskTitle => "task_title",
        TasksFull => "tasks_full",
        WatchKnown => "watch_known",
        WatchMissing => "watch_missing",
        WatchName => "watch_name",
        WatchesFull => "watches_full",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectChat {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<crate::ids::ThreadId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<WorkPick>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamLook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<WorkstreamColor>,
}

impl WorkstreamLook {
    pub fn is_valid(&self) -> bool {
        self.icon.as_deref().is_none_or(|icon| {
            !icon.is_empty()
                && icon.len() <= MAX_ICON_LEN
                && icon
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    }
}

pub fn goal(text: &str) -> Result<Option<String>, WorkstreamRefusal> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > GOAL_CHARS {
        return Err(WorkstreamRefusal::GoalTooLong);
    }
    Ok((!text.is_empty()).then_some(text))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workstream {
    #[serde(flatten)]
    pub look: WorkstreamLook,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_model: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_model: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "WorkModels::is_empty")]
    pub work_models: WorkModels,
    pub child_permission: PermissionMode,
    pub child_limit: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    pub auto_memory: bool,
    #[serde(default)]
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asking: Vec<ThreadId>,
    #[serde(default)]
    pub unread: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posted_at: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamSource {
    pub author: Actor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl WorkstreamChange {
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Look(look) => look.is_valid(),
            Self::ChildLimit(limit) => (1..=MAX_CHILD_LIMIT).contains(limit),
            Self::Goal(text) => goal(text).is_ok(),
            Self::ChildModel(_)
            | Self::FallbackModel(_)
            | Self::WorkModel(_)
            | Self::ChildPermission(_)
            | Self::Paused(_)
            | Self::AutoMemory(_) => true,
        }
    }

    pub fn model(&self) -> Option<&ModelSelection> {
        match self {
            Self::ChildModel(model) | Self::FallbackModel(model) => model.as_ref(),
            Self::WorkModel(change) => change.model.as_ref(),
            Self::Look(_)
            | Self::Goal(_)
            | Self::ChildPermission(_)
            | Self::ChildLimit(_)
            | Self::Paused(_)
            | Self::AutoMemory(_) => None,
        }
    }
}

impl Workstream {
    pub fn new(look: WorkstreamLook, child_permission: PermissionMode) -> Self {
        Self {
            look,
            goal: None,
            child_model: None,
            fallback_model: None,
            work_models: WorkModels::default(),
            child_permission,
            child_limit: DEFAULT_CHILD_LIMIT,
            paused: false,
            auto_memory: true,
            revision: 0,
            asking: Vec::new(),
            unread: 0,
            posted_at: None,
        }
    }

    pub fn apply(&mut self, change: &WorkstreamChange) {
        match change {
            WorkstreamChange::Look(look) => self.look = look.clone(),
            WorkstreamChange::Goal(text) => {
                if let Ok(goal) = goal(text) {
                    self.goal = goal;
                }
            }
            WorkstreamChange::ChildModel(model) => self.child_model.clone_from(model),
            WorkstreamChange::FallbackModel(model) => self.fallback_model.clone_from(model),
            WorkstreamChange::WorkModel(change) => self.work_models.apply(change.clone()),
            WorkstreamChange::ChildPermission(mode) => self.child_permission = *mode,
            WorkstreamChange::ChildLimit(limit) => self.child_limit = *limit,
            WorkstreamChange::Paused(paused) => self.paused = *paused,
            WorkstreamChange::AutoMemory(on) => self.auto_memory = *on,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "field", content = "value", rename_all = "snake_case")]
pub enum WorkstreamChange {
    Look(WorkstreamLook),
    Goal(String),
    ChildModel(Option<ModelSelection>),
    FallbackModel(Option<ModelSelection>),
    WorkModel(WorkModelChange),
    ChildPermission(PermissionMode),
    ChildLimit(u32),
    Paused(bool),
    AutoMemory(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamCreateParams {
    pub command_id: ClientMsgId,
    pub create: ThreadCreateParams,
    #[serde(default)]
    pub look: WorkstreamLook,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_model: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<InterfaceLanguage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamUpdateParams {
    pub thread_id: ThreadId,
    pub change: WorkstreamChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamChatParams {
    pub command_id: ClientMsgId,
    pub thread_id: ThreadId,
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream() -> Workstream {
        Workstream::new(WorkstreamLook::default(), PermissionMode::Auto)
    }

    #[test]
    fn each_change_touches_only_its_own_field() {
        let look = WorkstreamLook {
            icon: Some("bolt".into()),
            color: Some(WorkstreamColor::Blue),
        };
        let model = ModelSelection {
            agent_id: "codex".into(),
            ..Default::default()
        };
        let cases = [
            (
                WorkstreamChange::Look(look.clone()),
                Workstream { look, ..stream() },
            ),
            (
                WorkstreamChange::Goal(" Start in\none second ".into()),
                Workstream {
                    goal: Some("Start in one second".into()),
                    ..stream()
                },
            ),
            (
                WorkstreamChange::ChildModel(Some(model.clone())),
                Workstream {
                    child_model: Some(model.clone()),
                    ..stream()
                },
            ),
            (
                WorkstreamChange::FallbackModel(Some(model.clone())),
                Workstream {
                    fallback_model: Some(model.clone()),
                    ..stream()
                },
            ),
            (
                WorkstreamChange::WorkModel(WorkModelChange {
                    row: weight::WorkRow::Review,
                    model: Some(model.clone()),
                }),
                Workstream {
                    work_models: WorkModels {
                        review: Some(model),
                        ..WorkModels::default()
                    },
                    ..stream()
                },
            ),
            (
                WorkstreamChange::ChildPermission(PermissionMode::FullAccess),
                Workstream {
                    child_permission: PermissionMode::FullAccess,
                    ..stream()
                },
            ),
            (
                WorkstreamChange::ChildLimit(5),
                Workstream {
                    child_limit: 5,
                    ..stream()
                },
            ),
            (
                WorkstreamChange::Paused(true),
                Workstream {
                    paused: true,
                    ..stream()
                },
            ),
            (
                WorkstreamChange::AutoMemory(false),
                Workstream {
                    auto_memory: false,
                    ..stream()
                },
            ),
        ];
        for (change, expected) in cases {
            let wire = serde_json::to_value(&change).unwrap();
            let decoded: WorkstreamChange = serde_json::from_value(wire).unwrap();
            let mut changed = stream();
            changed.apply(&decoded);
            assert_eq!(changed, expected);
        }
    }

    #[test]
    fn a_null_child_model_clears_it() {
        let clear: WorkstreamChange =
            serde_json::from_value(serde_json::json!({"field":"child_model","value":null}))
                .unwrap();
        assert_eq!(clear, WorkstreamChange::ChildModel(None));
    }

    #[test]
    fn a_goal_is_one_line_of_limited_length_and_can_be_cleared() {
        let most = "快".repeat(GOAL_CHARS);
        assert_eq!(goal(&format!(" {most}\n")), Ok(Some(most.clone())));
        assert_eq!(
            goal(&format!("{most}快")),
            Err(WorkstreamRefusal::GoalTooLong)
        );
        let mut changed = stream();
        changed.apply(&WorkstreamChange::Goal("Fast".into()));
        changed.apply(&WorkstreamChange::Goal(format!("{most}快")));
        assert_eq!(changed.goal.as_deref(), Some("Fast"));
        changed.apply(&WorkstreamChange::Goal(" \n ".into()));
        assert_eq!(changed.goal, None);
        let older = serde_json::json!({
            "child_permission": "auto", "child_limit": 3, "auto_memory": true
        });
        assert_eq!(
            serde_json::from_value::<Workstream>(older).unwrap(),
            stream()
        );
    }

    #[test]
    fn icons_are_names_and_limits_stay_in_range() {
        let look = |icon: &str| WorkstreamLook {
            icon: Some(icon.into()),
            color: None,
        };
        assert!(look("git-branch-2").is_valid());
        for bad in ["", "../x", "Bolt", "a b"] {
            assert!(!look(bad).is_valid(), "{bad}");
        }
        assert!(!look(&"a".repeat(MAX_ICON_LEN + 1)).is_valid());
        for (limit, valid) in [(0, false), (1, true), (12, true), (13, false)] {
            assert_eq!(
                WorkstreamChange::ChildLimit(limit).is_valid(),
                valid,
                "{limit}"
            );
        }
    }
}
