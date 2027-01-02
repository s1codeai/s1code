use serde::{Deserialize, Serialize};

use crate::ids::{PostId, ThreadId, WatchId};
use crate::item::{Item, SystemCode};
use crate::model::Timestamp;
use crate::string_enum;

use super::card::{PostCard, Topic, publisher};
use super::event::Event;

pub const TITLE_CHARS: usize = 120;
pub const BODY_CHARS: usize = 600;
pub const POST_FILES: usize = 4;
pub const POST_OPTIONS: usize = 4;
pub const OPTION_CHARS: usize = 60;
pub const DETAIL_CHARS: usize = 120;
pub const REPLY_CHARS: usize = 4_000;
pub const FEED_PAGE: u32 = 60;
pub const FEED_MOST: u32 = 1_200;
pub const LESSON_CHARS: usize = 160;

string_enum! {
    pub enum PostKind {
        Update => "update",
        Ask => "ask",
        Idea => "idea",
    }
}

string_enum! {
    pub enum Vote {
        Up => "up",
        Down => "down",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lesson {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
    pub posts: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Basis {
    Chat { thread_id: ThreadId },
    Memory { text: String },
    Brief { text: String },
    Place { text: String },
    Repository,
    LookAround,
    Day,
    Topic { topic: Topic },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostSource {
    pub watch_id: WatchId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostLink {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PostStep {
    Tell { thread_id: ThreadId },
    Open,
    Follow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surroundings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<String>,
    #[serde(default)]
    pub waits: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PostContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<Basis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PostSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<PostLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<PostStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around: Option<Surroundings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<Topic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<PostCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<Event>,
}

impl PostContext {
    pub fn shown_card(&self) -> Option<PostCard> {
        let linked = || {
            Some(PostCard::of_link(
                &self.link.as_ref()?.url,
                &self.link.as_ref()?.title,
            ))
        };
        self.card.clone().or_else(linked)
    }

    pub fn address(&self) -> Option<&str> {
        let linked = || self.link.as_ref().map(|link| link.url.as_str());
        self.card.as_ref().and_then(PostCard::url).or_else(linked)
    }

    pub fn site(&self) -> Option<String> {
        publisher(self.address()?).map(|found| found.url)
    }

    pub fn is_outside(&self) -> bool {
        self.topic.is_some() || (self.source.is_none() && self.address().is_some())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostFile {
    pub path: String,
    pub mime_type: String,
    pub file: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkstreamPost {
    pub post_id: PostId,
    pub thread_id: ThreadId,
    pub kind: PostKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PostFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<PostOption>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vote: Option<Vote>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub learning: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lesson: Option<Lesson>,
    #[serde(flatten)]
    pub context: PostContext,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stepped: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opened: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_thread: Option<ThreadId>,
    pub created_at: Timestamp,
    pub at: Timestamp,
}

impl WorkstreamPost {
    pub fn waits(&self) -> bool {
        self.kind == PostKind::Ask && !self.answered
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NeedKind {
    Question {
        item: Box<Item>,
    },
    Stopped {
        code: SystemCode,
        text: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedNeed {
    pub thread_id: ThreadId,
    pub at: Timestamp,
    pub need: NeedKind,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkstreamFeed {
    pub revision: u64,
    pub seen_at: Timestamp,
    pub started_at: Timestamp,
    pub needs: Vec<FeedNeed>,
    pub asks: Vec<WorkstreamPost>,
    pub posts: Vec<WorkstreamPost>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedParams {
    pub thread_id: ThreadId,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PostEdit {
    Reply { text: String },
    Pick { option: u32 },
    Vote { vote: Option<Vote> },
    Step { text: String },
    Opened,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostEditParams {
    pub thread_id: ThreadId,
    pub post_id: PostId,
    pub edit: PostEdit,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSeenParams {
    pub thread_id: ThreadId,
    pub at: Timestamp,
}

pub fn bounded(text: &str, chars: usize) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= chars).then(|| text.to_owned())
}

pub fn headline(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    bounded(line.trim_end_matches(['.', '。']), TITLE_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_headline_is_one_line_without_a_final_stop() {
        assert_eq!(
            headline(" The installer\nis 4 MB smaller. ").as_deref(),
            Some("The installer is 4 MB smaller")
        );
        assert_eq!(headline("要不要删？").as_deref(), Some("要不要删？"));
        assert_eq!(headline(" 。 "), None);
        assert_eq!(headline(&"字".repeat(TITLE_CHARS + 1)), None);
    }

    #[test]
    fn edits_name_their_action() {
        for (edit, wire) in [
            (
                PostEdit::Pick { option: 1 },
                serde_json::json!({"action":"pick","option":1}),
            ),
            (
                PostEdit::Vote {
                    vote: Some(Vote::Up),
                },
                serde_json::json!({"action":"vote","vote":"up"}),
            ),
            (
                PostEdit::Vote { vote: None },
                serde_json::json!({"action":"vote","vote":null}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&edit).unwrap(), wire);
            assert_eq!(serde_json::from_value::<PostEdit>(wire).unwrap(), edit);
        }
    }
}
