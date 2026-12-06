use serde::{Deserialize, Serialize};

use crate::ids::{TerminalId, ThreadId};
use crate::ops::{Empty, ThreadRef, op};
use crate::rpc::Op;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSummary {
    pub terminal_id: TerminalId,
    pub thread_id: ThreadId,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exited: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalOpenParams {
    pub thread_id: ThreadId,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalRef {
    pub terminal_id: TerminalId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalWriteParams {
    pub terminal_id: TerminalId,
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalResizeParams {
    pub terminal_id: TerminalId,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalAttachParams {
    pub terminal_id: TerminalId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalAttachment {
    pub terminal: TerminalSummary,
    pub start: u64,
    pub data: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset: bool,
}

impl TerminalAttachment {
    pub fn end(&self) -> u64 {
        self.start + self.data.len() as u64
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalEvent {
    Output { data: String },
    Exited { code: i32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderLoginParams {
    pub instance_id: String,
    pub cols: u16,
    pub rows: u16,
}

op!(
    ProviderLogin,
    "provider.login",
    ProviderLoginParams,
    TerminalSummary
);

op!(
    TerminalOpen,
    "terminal.open",
    TerminalOpenParams,
    TerminalSummary
);
op!(
    TerminalList,
    "terminal.list",
    ThreadRef,
    Vec<TerminalSummary>
);
op!(TerminalWrite, "terminal.write", TerminalWriteParams, Empty);
op!(
    TerminalResize,
    "terminal.resize",
    TerminalResizeParams,
    Empty
);
op!(TerminalClose, "terminal.close", TerminalRef, Empty);
op!(
    TerminalAttach,
    "terminal.attach",
    TerminalAttachParams,
    TerminalAttachment
);
op!(TerminalDetach, "terminal.detach", TerminalRef, Empty);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::EventFrame;

    #[test]
    fn terminal_events_ride_their_own_stream() {
        let id = TerminalId::from_raw("term_1");
        let frame = EventFrame::terminal(
            id.clone(),
            5,
            &TerminalEvent::Output {
                data: "hi\r\n".into(),
            },
        );
        let value = serde_json::to_value(&frame).unwrap();
        assert_eq!(value["stream"], "terminal:term_1");
        assert_eq!(value["event"]["type"], "output");
        let back: EventFrame = serde_json::from_value(value).unwrap();
        assert!(back.thread_event().is_none());
        assert!(back.env_event().is_none());
        let (got, event) = back.terminal_event().unwrap();
        assert_eq!(got, id);
        assert_eq!(
            event,
            TerminalEvent::Output {
                data: "hi\r\n".into()
            }
        );
    }

    #[test]
    fn attachment_end_counts_bytes() {
        let attachment = TerminalAttachment {
            terminal: TerminalSummary {
                terminal_id: TerminalId::from_raw("term_1"),
                thread_id: ThreadId::from_raw("thr_1"),
                cwd: "/tmp".into(),
                process: None,
                exited: None,
            },
            start: 10,
            data: "é".into(),
            reset: false,
        };
        assert_eq!(attachment.end(), 12);
    }
}
