use nsh_core::prelude::*;
use s1_protocol::ids::{ProjectId, TerminalId, ThreadId, TurnId};

use crate::codes::FailureCode;

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ActionResult {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub id: Option<String>,
    pub detail: Option<String>,
}

impl ActionResult {
    pub fn ok() -> Self {
        Self {
            ok: true,
            ..Self::default()
        }
    }

    pub fn with_id(id: String) -> Self {
        Self {
            ok: true,
            id: Some(id),
            ..Self::default()
        }
    }

    pub fn failed(code: impl Into<FailureCode>) -> Self {
        Self {
            code: Some(code.into()),
            ..Self::default()
        }
    }
}

pub trait Bridge<T> {
    fn bridge(self) -> T;
}

macro_rules! bridge_with {
    ($($from:ty => $to:ty: $convert:path),+ $(,)?) => {
        $(impl Bridge<$to> for $from {
            fn bridge(self) -> $to {
                $convert(self)
            }
        })+
    };
}

fn count(value: u64) -> f64 {
    value as f64
}

fn timestamp(value: i64) -> f64 {
    value as f64
}

bridge_with! {
    String => String: std::convert::identity,
    bool => bool: std::convert::identity,
    u32 => u32: std::convert::identity,
    u8 => f64: f64::from,
    i32 => f64: f64::from,
    u64 => f64: count,
    i64 => f64: timestamp,
    ProjectId => String: ProjectId::into_string,
    s1_protocol::ids::BrowserId => String: s1_protocol::ids::BrowserId::into_string,
    u16 => f64: f64::from,
    f64 => f64: std::convert::identity,
    TerminalId => String: TerminalId::into_string,
    ThreadId => String: ThreadId::into_string,
    TurnId => String: TurnId::into_string,
}

impl<T: Bridge<U>, U> Bridge<Option<U>> for Option<T> {
    fn bridge(self) -> Option<U> {
        self.map(Bridge::bridge)
    }
}

impl<T: Bridge<U>, U> Bridge<Vec<U>> for Vec<T> {
    fn bridge(self) -> Vec<U> {
        self.into_iter().map(Bridge::bridge).collect()
    }
}

macro_rules! view_from {
    ($source:path => $view:ident { $($field:ident),+ $(, ..$rest:expr)? $(,)? }) => {
        impl From<$source> for $view {
            fn from(source: $source) -> Self {
                Self {
                    $($field: $crate::bridge::Bridge::bridge(source.$field),)+
                    $(..$rest)?
                }
            }
        }

        impl $crate::bridge::Bridge<$view> for $source {
            fn bridge(self) -> $view {
                self.into()
            }
        }
    };
}

pub(crate) use view_from;
