use serde::{Deserialize, Serialize};

pub const FORWARD_CHUNK: usize = 96 * 1024;
pub const FORWARD_LIMIT: usize = 64;
pub const FORWARD_WINDOW: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ForwardPort {
    pub port: u16,
    pub stream: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ForwardStream {
    pub stream: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ForwardData {
    pub stream: u64,
    pub data: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreviewNotice {
    Show { url: String },
    Unavailable { reason: super::BrowserIssue },
}
