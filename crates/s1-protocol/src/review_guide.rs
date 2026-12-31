use crate::forge_list::ForgeListTarget;
use crate::model::Timestamp;
use crate::pull_request::tools::ReviewLineSide;
use serde::{Deserialize, Serialize};

crate::string_enum! { pub enum GuideStatus { Running => "running", Ready => "ready", Failed => "failed" } }
crate::string_enum! { pub enum GuideFailure {
    ReadChange => "read_change", HeadChanged => "head_changed", Generation => "generation",
    InvalidGuide => "invalid_guide", Save => "save"
} }
crate::string_enum! { pub enum GuideAttentionKind {
    Tradeoff => "tradeoff", Contract => "contract", Product => "product",
    Risk => "risk", Accessibility => "accessibility"
} }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideRun {
    pub target: ForgeListTarget,
    pub head_sha: String,
    pub started_at: Timestamp,
    pub status: GuideStatus,
    pub failure: Option<GuideFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Timestamp>,
}

impl GuideRun {
    pub fn matches(&self, target: &ForgeListTarget) -> bool {
        self.target.number == target.number
            && self.target.host.eq_ignore_ascii_case(&target.host)
            && self
                .target
                .repository
                .eq_ignore_ascii_case(&target.repository)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideAttention {
    pub kind: GuideAttentionKind,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideExcerpt {
    pub path: String,
    pub side: ReviewLineSide,
    pub start: u32,
    pub end: u32,
    pub caption: String,
    #[serde(default)]
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideFile {
    pub path: String,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideNote {
    pub path: String,
    pub line: u32,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideStop {
    pub title: String,
    pub summary: String,
    pub attention: Option<GuideAttention>,
    pub excerpts: Vec<GuideExcerpt>,
    pub files: Vec<GuideFile>,
    pub notes: Vec<GuideNote>,
    pub questions: Vec<String>,
    #[serde(default)]
    pub other_files: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewGuide {
    pub head_sha: String,
    pub generated_at: Timestamp,
    pub agent_id: String,
    pub model_id: String,
    pub stops: Vec<GuideStop>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewGuideResult {
    pub guide: Option<ReviewGuide>,
    pub run: Option<GuideRun>,
    pub current_head_sha: Option<String>,
    pub can_generate: bool,
}
