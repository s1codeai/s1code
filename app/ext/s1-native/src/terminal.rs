use std::cell::RefCell;
use std::collections::HashMap;

use nsh_core::prelude::*;
use s1_protocol::ErrorCode;
use s1_protocol::ids::{TerminalId, ThreadId};
use s1_protocol::ops::{
    TerminalAttach, TerminalClose, TerminalDetach, TerminalList, TerminalOpen, TerminalResize,
    TerminalWrite,
};
use s1_protocol::rpc::EventFrame;
use s1_protocol::terminal::{
    CONPTY_CURSOR_QUERY, TerminalAttachParams, TerminalAttachment, TerminalEvent,
    TerminalOpenParams, TerminalRef, TerminalResizeParams, TerminalSummary, TerminalWriteParams,
};

use crate::actions::done_without_detail;
use crate::bridge::{ActionResult, Bridge, view_from};
use crate::codes::{FailureCode, TerminalChunkKind};
use crate::live;
use crate::rpc::{self, fallible, thread_ref};

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TerminalView {
    pub terminal_id: String,
    pub thread_id: String,
    pub cwd: String,
    pub process: Option<String>,
    pub exited: Option<f64>,
    pub error: Option<FailureCode>,
}

view_from!(TerminalSummary => TerminalView {
    terminal_id,
    thread_id,
    cwd,
    process,
    exited,
    ..Default::default()
});

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TerminalListView {
    pub terminals: Vec<TerminalView>,
    pub error: Option<FailureCode>,
}

fallible!(TerminalListView);

impl rpc::Fallible for TerminalView {
    fn failed(failure: rpc::Failure) -> Self {
        let code = if failure.code == FailureCode::Internal {
            FailureCode::TerminalStartFailed
        } else {
            failure.code
        };
        Self {
            error: Some(code),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TerminalChunk {
    pub kind: TerminalChunkKind,
    pub data: String,
    pub code: Option<f64>,
}

struct Listener {
    id: u64,
    callback: Callback<TerminalChunk>,
    cursor: Option<u64>,
    exited: bool,
}

#[derive(Default)]
struct Entry {
    listeners: Vec<Listener>,
    serial: u64,
    attaching: bool,
    early: Vec<(u64, TerminalEvent)>,
}

#[derive(Default)]
struct Terminals {
    next: u64,
    entries: HashMap<(String, String), Entry>,
}

thread_local! {
    static TERMINALS: RefCell<Terminals> = RefCell::new(Terminals::default());
}

fn chunk(kind: TerminalChunkKind, data: String, code: Option<i32>) -> TerminalChunk {
    TerminalChunk {
        kind,
        data,
        code: code.map(f64::from),
    }
}

fn cells(value: f64) -> u16 {
    if value.is_finite() {
        value.clamp(1.0, f64::from(u16::MAX)) as u16
    } else {
        1
    }
}

impl Listener {
    fn send(&self, kind: TerminalChunkKind, data: String, code: Option<i32>) {
        self.callback.post(chunk(kind, data, code));
    }

    fn replay(&mut self, attachment: &TerminalAttachment) {
        match tail(self.cursor, attachment) {
            Some(at) => {
                if at < attachment.data.len() {
                    self.send(
                        TerminalChunkKind::Output,
                        replay_text(attachment, at).to_owned(),
                        None,
                    );
                }
            }
            None => self.send(
                TerminalChunkKind::Reset,
                replay_text(attachment, 0).to_owned(),
                None,
            ),
        }
        self.cursor = Some(attachment.end());
    }

    fn apply(&mut self, seq: u64, event: &TerminalEvent) {
        if self.exited {
            return;
        }
        match event {
            TerminalEvent::Output { data } => {
                if self.cursor.is_some_and(|cursor| seq > cursor) {
                    self.cursor = Some(seq);
                    self.send(TerminalChunkKind::Output, data.clone(), None);
                }
            }
            TerminalEvent::Exited { code } => self.exit(Some(*code)),
        }
    }

    fn exit(&mut self, code: Option<i32>) {
        if !self.exited {
            self.exited = true;
            self.send(TerminalChunkKind::Exit, String::new(), code);
        }
    }
}

fn replay_text(attachment: &TerminalAttachment, offset: usize) -> &str {
    let rest = &attachment.data[offset..];
    if attachment.start != 0 || offset != 0 {
        return rest;
    }
    let windows = matches!(attachment.terminal.cwd.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\' | b'/', ..] | [b'\\', b'\\', ..]);
    if windows {
        rest.strip_prefix(CONPTY_CURSOR_QUERY).unwrap_or(rest)
    } else {
        rest
    }
}

fn tail(cursor: Option<u64>, attachment: &TerminalAttachment) -> Option<usize> {
    let start = attachment.start;
    cursor
        .filter(|cursor| !attachment.reset && (start..=attachment.end()).contains(cursor))
        .map(|cursor| (cursor - start) as usize)
        .filter(|at| attachment.data.is_char_boundary(*at))
}

pub fn subscribe(env_id: &str, terminal_id: String, callback: Callback<TerminalChunk>) -> u64 {
    TERMINALS.with_borrow_mut(|t| {
        t.next += 1;
        let id = t.next;
        t.entries
            .entry((env_id.into(), terminal_id.clone()))
            .or_default()
            .listeners
            .push(Listener {
                id,
                callback,
                cursor: None,
                exited: false,
            });
        id
    })
}

pub fn unsubscribe(env_id: &str, terminal_id: &str, id: u64) {
    TERMINALS.with_borrow_mut(|t| {
        if let Some(entry) = t.entries.get_mut(&(env_id.into(), terminal_id.into())) {
            entry.listeners.retain(|l| l.id != id);
            if entry.listeners.is_empty() {
                t.entries.remove(&(env_id.into(), terminal_id.into()));
            }
        }
    });
}

pub async fn detach(env_id: &str, terminal_id: String) -> ActionResult {
    if let Err(failure) = rpc::environment(env_id) {
        return ActionResult::failed(failure.code);
    }
    if TERMINALS.with_borrow(|t| {
        t.entries
            .contains_key(&(env_id.into(), terminal_id.clone()))
    }) {
        return ActionResult::ok();
    }
    let Some(session) = live::session(env_id) else {
        return ActionResult::ok();
    };
    let params = TerminalRef {
        terminal_id: TerminalId::from_raw(terminal_id),
    };
    done_without_detail(session.request::<TerminalDetach>(&params).await)
}

pub async fn attach(env_id: &str, terminal_id: String) -> ActionResult {
    let session = match rpc::session(env_id) {
        Ok(session) => session,
        Err(failure) => return ActionResult::failed(failure.code),
    };
    let Some((serial, after)) = TERMINALS.with_borrow_mut(|t| {
        let entry = t.entries.get_mut(&(env_id.into(), terminal_id.clone()))?;
        t.next += 1;
        entry.serial = t.next;
        entry.attaching = true;
        entry.early.clear();
        let after = entry
            .listeners
            .iter()
            .map(|l| l.cursor)
            .collect::<Option<Vec<_>>>()
            .and_then(|cursors| cursors.into_iter().min());
        Some((entry.serial, after))
    }) else {
        return ActionResult::ok();
    };
    let params = TerminalAttachParams {
        terminal_id: TerminalId::from_raw(terminal_id.clone()),
        after,
    };
    let result = session.request::<TerminalAttach>(&params).await;
    let code = result.as_ref().err().map(|error| error.code);
    TERMINALS.with_borrow_mut(|t| {
        let Some(entry) = t.entries.get_mut(&(env_id.into(), terminal_id.clone())) else {
            return;
        };
        if entry.serial != serial {
            return;
        }
        entry.attaching = false;
        let early = std::mem::take(&mut entry.early);
        match result {
            Ok(attachment) => {
                for listener in &mut entry.listeners {
                    if listener.exited {
                        continue;
                    }
                    listener.replay(&attachment);
                    for (seq, event) in &early {
                        listener.apply(*seq, event);
                    }
                    if let Some(code) = attachment.terminal.exited {
                        listener.exit(Some(code));
                    }
                }
            }
            Err(error) if error.code == ErrorCode::NotFound => {
                for listener in &mut entry.listeners {
                    listener.exit(None);
                }
            }
            Err(_) => {}
        }
    });
    match code {
        None | Some(ErrorCode::NotFound) => ActionResult::ok(),
        Some(code) => ActionResult::failed(code),
    }
}

pub fn on_frame(env_id: &str, frame: &EventFrame) {
    let Some((terminal_id, event)) = frame.terminal_event() else {
        return;
    };
    TERMINALS.with_borrow_mut(|t| {
        let Some(entry) = t.entries.get_mut(&(env_id.into(), terminal_id.to_string())) else {
            return;
        };
        if entry.attaching {
            entry.early.push((frame.seq, event));
            return;
        }
        for listener in &mut entry.listeners {
            listener.apply(frame.seq, &event);
        }
    });
}

pub async fn open(env_id: &str, thread_id: String, cols: f64, rows: f64) -> TerminalView {
    let params = TerminalOpenParams {
        thread_id: ThreadId::from_raw(thread_id),
        cols: cells(cols),
        rows: cells(rows),
    };
    rpc::read::<TerminalOpen, _>(env_id, &params, TerminalView::from).await
}

pub async fn list(env_id: &str, thread_id: String) -> TerminalListView {
    rpc::read::<TerminalList, _>(env_id, &thread_ref(thread_id), |list| TerminalListView {
        terminals: list.bridge(),
        error: None,
    })
    .await
}

pub async fn write(env_id: &str, terminal_id: String, data: String) -> ActionResult {
    let params = TerminalWriteParams {
        terminal_id: TerminalId::from_raw(terminal_id),
        data,
    };
    done_without_detail(rpc::call::<TerminalWrite>(env_id, &params).await)
}

pub async fn resize(env_id: &str, terminal_id: String, cols: f64, rows: f64) -> ActionResult {
    let params = TerminalResizeParams {
        terminal_id: TerminalId::from_raw(terminal_id),
        cols: cells(cols),
        rows: cells(rows),
    };
    done_without_detail(rpc::call::<TerminalResize>(env_id, &params).await)
}

pub async fn close(env_id: &str, terminal_id: String) -> ActionResult {
    let params = TerminalRef {
        terminal_id: TerminalId::from_raw(terminal_id),
    };
    done_without_detail(rpc::call::<TerminalClose>(env_id, &params).await)
}

pub fn reattach(env_id: &str) {
    let ids = TERMINALS.with_borrow(|t| {
        t.entries
            .keys()
            .filter(|(env, _)| env == env_id)
            .cloned()
            .collect::<Vec<_>>()
    });
    for (env, id) in ids {
        spawn(async move {
            attach(&env, id).await;
        });
    }
}

pub fn forget(env_id: &str) {
    TERMINALS.with_borrow_mut(|t| t.entries.retain(|(env, _), _| env != env_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_start_errors_identify_the_failed_action_without_hiding_access_denials() {
        use crate::rpc::Fallible;
        let failed = |code: FailureCode| TerminalView::failed(code.into()).error;
        assert_eq!(
            failed(FailureCode::Internal),
            Some(FailureCode::TerminalStartFailed)
        );
        assert_eq!(
            failed(FailureCode::InsufficientScope),
            Some(FailureCode::InsufficientScope)
        );
        assert_eq!(
            failed(FailureCode::Disconnected),
            Some(FailureCode::Disconnected)
        );
    }

    fn attachment(start: u64, data: &str, reset: bool) -> TerminalAttachment {
        TerminalAttachment {
            terminal: TerminalSummary {
                terminal_id: TerminalId::from_raw("term_1"),
                thread_id: ThreadId::from_raw("thr_1"),
                cwd: "/tmp".into(),
                process: None,
                exited: None,
            },
            start,
            data: data.into(),
            reset,
        }
    }

    #[test]
    fn replay_from_an_older_windows_daemon_skips_only_the_handled_startup_query() {
        let mut old = attachment(0, "\x1b[6nready\x1b[6n", false);
        assert_eq!(replay_text(&old, 0), old.data);
        for cwd in [r"C:\work", r"\\server\share", "D:/project"] {
            old.terminal.cwd = cwd.into();
            assert_eq!(replay_text(&old, 0), "ready\x1b[6n");
            assert_eq!(old.end(), 13);
            assert_eq!(replay_text(&old, 9), "\x1b[6n");
        }
        old.start = 100;
        assert_eq!(replay_text(&old, 0), old.data);
    }

    #[test]
    fn replay_resumes_from_the_listener_cursor() {
        let replay = attachment(4, "abé", false);
        assert_eq!(tail(Some(5), &replay), Some(1));
        assert_eq!(tail(Some(8), &replay), Some(4));
        assert_eq!(tail(None, &replay), None);
        assert_eq!(tail(Some(7), &replay), None);
        assert_eq!(tail(Some(3), &replay), None);
        assert_eq!(tail(Some(9), &replay), None);
        assert_eq!(tail(Some(5), &attachment(4, "abé", true)), None);
    }
}
