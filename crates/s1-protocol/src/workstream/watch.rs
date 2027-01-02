use serde::{Deserialize, Serialize};

use crate::ids::{ThreadId, WatchId};
use crate::model::Timestamp;
use crate::string_enum;

use super::card::{Subject, Topic};

pub const WATCHES: usize = 40;
pub const OUTSIDE_POSTS_A_DAY: u32 = 5;
pub const OUTSIDE_POSTS_A_LOOK: u32 = 2;
pub const LOOKS: [(i8, i8); 3] = [(9, 0), (13, 0), (18, 0)];
pub const DAILY_SUMMARY: (i8, i8) = (18, 30);
pub const DAILY_SUMMARY_POSTS: u32 = 3;

string_enum! {
    pub enum WatchKind {
        Findings => "findings",
        Daily => "daily",
        Repository => "repository",
        Upstream => "upstream",
        Peer => "peer",
        Packages => "packages",
        Newcomers => "newcomers",
        Discussions => "discussions",
        Feed => "feed",
        Online => "online",
    }
}

impl WatchKind {
    pub fn topic(self) -> Option<Topic> {
        match self {
            Self::Peer | Self::Newcomers => Some(Topic::peers()),
            Self::Upstream | Self::Packages => Some(Topic::tools()),
            Self::Discussions => Some(Topic::community()),
            Self::Findings | Self::Daily | Self::Repository | Self::Feed | Self::Online => None,
        }
    }
}

string_enum! {
    pub enum WatchOrigin {
        Project => "project",
        Named => "named",
        Found => "found",
        Added => "added",
    }
}

string_enum! {
    pub enum WatchBlock {
        NoModel => "no_model",
        SignIn => "sign_in",
        Unavailable => "unavailable",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamWait {
    pub repository: String,
    pub number: u64,
    pub place: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamWatch {
    pub watch_id: WatchId,
    pub kind: WatchKind,
    pub origin: WatchOrigin,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<Topic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<UpstreamWait>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posted_at: Option<Timestamp>,
    #[serde(default)]
    pub posts: u32,
    #[serde(default)]
    pub held_back: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<WatchBlock>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looking: bool,
}

impl WorkstreamWatch {
    pub fn subject(&self) -> Option<Topic> {
        self.topic.clone().or_else(|| self.kind.topic())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamWatches {
    pub revision: u64,
    pub watches: Vec<WorkstreamWatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subjects: Vec<Subject>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub muted: Vec<Topic>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum WatchEdit {
    Switch { watch_id: WatchId, enabled: bool },
    Add { repository: String },
    Look { watch_id: WatchId },
    Remove { watch_id: WatchId },
    Topic { topic: Topic, enabled: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchEditParams {
    pub thread_id: ThreadId,
    pub edit: WatchEdit,
}

pub fn repository_name(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches('/');
    let path = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let path = match path.split_once("github.com") {
        Some(("" | "www." | "git@", rest)) => rest.trim_start_matches(['/', ':']),
        Some(_) => return None,
        None if path.len() < text.len() => return None,
        None => path,
    };
    let mut parts = path.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.trim_end_matches(".git");
    let named = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    (named(owner) && named(name)).then(|| format!("{owner}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_named_by_its_path_or_its_address() {
        for (text, name) in [
            ("zed-industries/zed", Some("zed-industries/zed")),
            (" https://github.com/acme/widgets/ ", Some("acme/widgets")),
            ("https://github.com/a/b/issues/7", Some("a/b")),
            ("git@github.com:a/b.git", Some("a/b")),
            ("github.com/a/b", Some("a/b")),
            ("https://example.com/a/b", None),
            ("zed", None),
            ("a b/c", None),
            ("../x", None),
        ] {
            assert_eq!(repository_name(text).as_deref(), name, "{text}");
        }
    }
}
