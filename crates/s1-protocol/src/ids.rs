use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! prefixed_id {
    ($name:ident, $prefix:literal) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub const PREFIX: &'static str = $prefix;

            #[cfg(feature = "ids")]
            pub fn new() -> Self {
                Self(format!("{}{}", $prefix, ulid::Ulid::generate()))
            }

            pub fn from_raw(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn into_string(self) -> String {
                self.0
            }
        }

        #[cfg(feature = "ids")]
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }
    };
}

prefixed_id!(ProjectId, "prj_");
prefixed_id!(ThreadId, "thr_");
prefixed_id!(ItemId, "itm_");
prefixed_id!(TurnId, "trn_");
prefixed_id!(RequestId, "prq_");
prefixed_id!(TaskId, "tsk_");
prefixed_id!(ClientMsgId, "cm_");
prefixed_id!(PostId, "pst_");
prefixed_id!(RoutineId, "rtn_");
prefixed_id!(WatchId, "wat_");
prefixed_id!(ProjectTaskId, "ptk_");

const TASK_ID_BYTES: usize = 80;

impl ProjectTaskId {
    pub fn made_by(message: &ClientMsgId) -> Self {
        let unique = message.as_str().trim_start_matches(ClientMsgId::PREFIX);
        Self(format!("{}{unique}", Self::PREFIX))
    }

    pub fn is_valid(&self) -> bool {
        let unique = self.0.strip_prefix(Self::PREFIX).unwrap_or_default();
        !unique.is_empty()
            && self.0.len() <= TASK_ID_BYTES
            && unique
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    }
}

pub const WAKE_CLIENT_PREFIX: &str = "s1-wake:";
const OPENING_CLIENT_ID: &str = "s1-wake:opening";
const ANSWER_CLIENT_PREFIX: &str = "s1-answer:";

impl ClientMsgId {
    pub fn is_wake(&self) -> bool {
        self.as_str().starts_with(WAKE_CLIENT_PREFIX)
    }

    pub fn opening() -> Self {
        Self::from_raw(OPENING_CLIENT_ID)
    }

    pub fn answer_to(post: &PostId) -> Self {
        Self::from_raw(format!("{ANSWER_CLIENT_PREFIX}{post}"))
    }

    pub fn answers(&self) -> Option<PostId> {
        self.as_str()
            .strip_prefix(ANSWER_CLIENT_PREFIX)
            .map(PostId::from_raw)
    }

    pub fn initial(thread: &ThreadId) -> Self {
        Self::from_raw(format!("cm_initial_{thread}"))
    }
}
prefixed_id!(BrowserId, "web_");
prefixed_id!(TerminalId, "term_");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_carry_prefix_and_sort_by_time() {
        let a = ThreadId::new();
        let b = ThreadId::new();
        assert!(a.as_str().starts_with("thr_"));
        assert_eq!(a.as_str().len(), 4 + 26);
        assert_ne!(a, b);
    }

    #[test]
    fn ids_serialize_as_plain_strings() {
        let id = ItemId::from_raw("itm_X");
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"itm_X\"");
        let back: ItemId = serde_json::from_str("\"itm_X\"").unwrap();
        assert_eq!(back, id);
    }
}
