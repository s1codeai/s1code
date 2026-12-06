use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Draft,
    Adopted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Added,
    Dropped,
    Moved,
    Rescoped,
}

impl ChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            ChangeKind::Added => "新增",
            ChangeKind::Dropped => "移除",
            ChangeKind::Moved => "移动",
            ChangeKind::Rescoped => "调整范围",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Effort {
    S,
    M,
    L,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub revision: u32,
    pub title: String,
    pub date: String,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<String>,
    pub summary: String,
    pub window_start: String,
    pub window_weeks: u32,
    #[serde(default)]
    pub next: Vec<String>,
    #[serde(default)]
    pub changes: Vec<Change>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub gates: Vec<Gate>,
    pub milestones: Vec<Milestone>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub kind: ChangeKind,
    pub target: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: String,
    pub name: String,
    pub goal: String,
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub id: String,
    pub name: String,
    pub week: u32,
    pub criteria: String,
    pub milestones: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Milestone {
    pub id: String,
    pub name: String,
    pub track: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weeks: Option<[u32; 2]>,
    #[serde(default)]
    pub depends: Vec<String>,
    pub goal: String,
    pub result: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub effort: Effort,
    #[serde(default)]
    pub layers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Todo,
    Doing,
    Done,
    Blocked,
    Dropped,
}

impl Status {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "todo" => Some(Status::Todo),
            "doing" => Some(Status::Doing),
            "done" => Some(Status::Done),
            "blocked" => Some(Status::Blocked),
            "dropped" => Some(Status::Dropped),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Status::Todo => "⬜ 未开始",
            Status::Doing => "🔄 进行中",
            Status::Done => "✅ 已完成",
            Status::Blocked => "⛔ 受阻",
            Status::Dropped => "✂️ 已砍",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatusFile {
    #[serde(default)]
    pub items: BTreeMap<String, Entry>,
}

impl StatusFile {
    pub fn of(&self, id: &str) -> Status {
        self.items
            .get(id)
            .map(|entry| entry.status)
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
    pub doing: usize,
    pub blocked: usize,
}

impl Progress {
    pub fn of<'a>(items: impl IntoIterator<Item = &'a Item>, status: &StatusFile) -> Self {
        let mut progress = Progress::default();
        for item in items {
            match status.of(&item.id) {
                Status::Dropped => continue,
                Status::Done => progress.done += 1,
                Status::Doing => progress.doing += 1,
                Status::Blocked => progress.blocked += 1,
                Status::Todo => {}
            }
            progress.total += 1;
        }
        progress
    }

    pub fn status(self) -> Status {
        if self.total > 0 && self.done == self.total {
            Status::Done
        } else if self.blocked > 0 {
            Status::Blocked
        } else if self.doing > 0 || self.done > 0 {
            Status::Doing
        } else {
            Status::Todo
        }
    }
}

impl Revision {
    pub fn items(&self) -> impl Iterator<Item = (&Milestone, &Item)> {
        self.milestones
            .iter()
            .flat_map(|milestone| milestone.items.iter().map(move |item| (milestone, item)))
    }

    pub fn item(&self, id: &str) -> Option<(&Milestone, &Item)> {
        self.items().find(|(_, item)| item.id == id)
    }

    pub fn track_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.tracks
            .iter()
            .find(|track| track.id == id)
            .map_or(id, |track| track.name.as_str())
    }
}
