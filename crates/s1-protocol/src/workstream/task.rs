use serde::{Deserialize, Serialize};

use super::feed::PostOption;
use super::weight::Weight;
use crate::ids::{PostId, ProjectTaskId, ThreadId};
use crate::model::{Actor, Timestamp};
use crate::string_enum;

pub const TASKS_OPEN: usize = 500;
pub const TASKS_DONE_SHOWN: usize = 50;
pub const TASKS_AT_ONCE: usize = 30;
pub const TASK_TITLE_CHARS: usize = 80;
pub const TASK_BODY_CHARS: usize = 16_000;
pub const TASK_SAY_CHARS: usize = 4_000;
pub const TASK_CONDITIONS: usize = 20;
pub const YOURS: &str = "@you";

string_enum! {
    pub enum TaskStage {
        Idea => "idea",
        Queue => "queue",
        Work => "work",
        Review => "review",
        Ready => "ready",
        Done => "done",
    }
}

string_enum! {
    pub enum TaskGroup {
        You => "you",
        Working => "working",
        Queued => "queued",
        Idea => "idea",
        Done => "done",
    }
}

string_enum! {
    pub enum CheckState {
        Open => "open",
        Claimed => "claimed",
        Met => "met",
        Unmet => "unmet",
    }
}

string_enum! {
    pub enum TaskEventKind {
        Said => "said",
        Noted => "noted",
        Found => "found",
        Edited => "edited",
        Joined => "joined",
        Started => "started",
        Shelved => "shelved",
        Working => "working",
        Reviewing => "reviewing",
        SentBack => "sent_back",
        Passed => "passed",
        Answered => "answered",
        Stuck => "stuck",
        Merged => "merged",
        Accepted => "accepted",
        Finished => "finished",
    }
}

string_enum! {
    pub enum TaskTrouble {
        Needs => "needs",
        Silent => "silent",
        Failed => "failed",
        SentBack => "sent_back",
        Closed => "closed",
        NotStarted => "not_started",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition<'a> {
    pub text: &'a str,
    pub yours: bool,
}

pub fn condition(line: &str) -> Option<Condition<'_>> {
    let line = line.trim_start();
    let rest = line
        .strip_prefix(['-', '*', '+'])?
        .trim_start()
        .strip_prefix("[ ]")?;
    let text = rest.trim();
    if text.is_empty() || !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let yours = text
        .strip_prefix(YOURS)
        .filter(|rest| rest.starts_with([' ', ':', '：', ',', '，']));
    Some(match yours {
        Some(rest) => Condition {
            text: rest.trim_start_matches([' ', ':', '：', ',', '，']),
            yours: true,
        },
        None => Condition { text, yours: false },
    })
    .filter(|condition| !condition.text.is_empty())
}

pub fn conditions(body: &str) -> Vec<Condition<'_>> {
    body.lines().filter_map(condition).collect()
}

pub fn prose(body: &str) -> String {
    let kept: Vec<&str> = body
        .lines()
        .filter(|line| condition(line).is_none())
        .collect();
    kept.join("\n").trim().to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskCheck {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yours: bool,
    pub state: CheckState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskQuestion {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<PostOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_id: Option<PostId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStuck {
    pub trouble: TaskTrouble,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskEvent {
    pub at: Timestamp,
    pub by: Actor,
    pub kind: TaskEventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTask {
    pub task_id: ProjectTaskId,
    pub title: String,
    pub stage: TaskStage,
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<TaskCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<TaskQuestion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<TaskStuck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub filling: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits_for_checks: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goes_on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<ProjectTaskId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<ProjectTaskId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<Weight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<TaskEvent>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ProjectTask {
    pub fn group(&self) -> TaskGroup {
        match self.stage {
            TaskStage::Done => TaskGroup::Done,
            TaskStage::Idea => TaskGroup::Idea,
            TaskStage::Queue | TaskStage::Work | TaskStage::Review | TaskStage::Ready
                if self.question.is_some() || self.stuck.is_some() || self.asks =>
            {
                TaskGroup::You
            }
            TaskStage::Queue => TaskGroup::Queued,
            TaskStage::Work | TaskStage::Review => TaskGroup::Working,
            TaskStage::Ready if self.waits_for_checks || self.goes_on => TaskGroup::Working,
            TaskStage::Ready => TaskGroup::You,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTasks {
    pub revision: u64,
    pub tasks: Vec<ProjectTask>,
    pub done: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TaskEdit {
    Create {
        task_id: ProjectTaskId,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        start: bool,
    },
    Write {
        task_id: ProjectTaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<BodyEdit>,
    },
    Start {
        task_ids: Vec<ProjectTaskId>,
    },
    Shelve {
        task_id: ProjectTaskId,
    },
    First {
        task_id: ProjectTaskId,
    },
    Drop {
        task_id: ProjectTaskId,
    },
    Answer {
        task_id: ProjectTaskId,
        text: String,
    },
    Join {
        note: ProjectTaskId,
    },
    Accept {
        task_id: ProjectTaskId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyEdit {
    pub before: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskEditParams {
    pub thread_id: ThreadId,
    pub edit: TaskEdit,
}

pub fn first_title(text: &str) -> String {
    let line = text
        .lines()
        .map(|line| line.trim().trim_start_matches(['#', '-', '*', '>', ' ']))
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let end = line
        .char_indices()
        .find(|(at, c)| *at > 0 && ['。', '！', '？', '；', '\n'].contains(c))
        .map_or(line.len(), |(at, _)| at);
    let sentence = &line[..end];
    match sentence.char_indices().nth(TASK_TITLE_CHARS - 1) {
        Some((at, _)) => format!("{}…", sentence[..at].trim_end()),
        None => sentence.trim_end().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_to_do_line_is_a_condition_and_some_belong_to_the_user() {
        let body = "Why it is slow.\n\n- [ ] Opens in 100 ms\n  * [ ] @you: looks calm\n- [x] done\n- [ ]\n- [ ]nospace\n- plain\n- [ ] @youtube links still open";
        let found = conditions(body);
        let texts: Vec<_> = found.iter().map(|c| (c.text, c.yours)).collect();
        assert_eq!(
            texts,
            [
                ("Opens in 100 ms", false),
                ("looks calm", true),
                ("@youtube links still open", false)
            ]
        );
        assert_eq!(
            prose(body),
            "Why it is slow.\n\n- [x] done\n- [ ]\n- [ ]nospace\n- plain"
        );
    }

    #[test]
    fn an_id_from_a_client_holds_nothing_but_a_name() {
        let made = ProjectTaskId::made_by(&"cm_tab-1a_2".into());
        assert_eq!(made.as_str(), "ptk_tab-1a_2");
        assert!(made.is_valid());
        for odd in [
            "ptk_",
            "tsk_1",
            "ptk_a b",
            "ptk_a\nb",
            &format!("ptk_{}", "a".repeat(80)),
        ] {
            assert!(!ProjectTaskId::from_raw(odd).is_valid(), "{odd}");
        }
    }

    #[test]
    fn a_title_is_the_first_sentence() {
        assert_eq!(first_title("\n- 点通知没反应。应该跳过去"), "点通知没反应");
        assert_eq!(first_title("Fix v1.2 links"), "Fix v1.2 links");
        assert_eq!(
            first_title(&"长".repeat(200)).chars().count(),
            TASK_TITLE_CHARS
        );
        assert_eq!(first_title(" \n "), "");
    }

    fn task(stage: TaskStage) -> ProjectTask {
        serde_json::from_value(serde_json::json!({
            "task_id": "ptk_1", "title": "t", "stage": stage, "body": "",
            "created_at": 1, "updated_at": 1
        }))
        .unwrap()
    }

    #[test]
    fn what_stands_still_is_the_users_except_an_idea() {
        for (stage, calm, asking) in [
            (TaskStage::Idea, TaskGroup::Idea, TaskGroup::Idea),
            (TaskStage::Queue, TaskGroup::Queued, TaskGroup::You),
            (TaskStage::Work, TaskGroup::Working, TaskGroup::You),
            (TaskStage::Review, TaskGroup::Working, TaskGroup::You),
            (TaskStage::Ready, TaskGroup::You, TaskGroup::You),
            (TaskStage::Done, TaskGroup::Done, TaskGroup::Done),
        ] {
            let mut task = task(stage);
            assert_eq!(task.group(), calm, "{stage}");
            task.asks = true;
            assert_eq!(task.group(), asking, "{stage}");
        }
        let mut waits = task(TaskStage::Ready);
        waits.waits_for_checks = true;
        assert_eq!(waits.group(), TaskGroup::Working);
        let mut goes_on = task(TaskStage::Ready);
        goes_on.goes_on = true;
        assert_eq!(goes_on.group(), TaskGroup::Working);
    }
}
