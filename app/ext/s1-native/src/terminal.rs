use std::cell::RefCell;
use std::collections::HashMap;

use nsh_core::prelude::*;
use s1_protocol::ErrorCode;
use s1_protocol::ids::{TerminalId, ThreadId};
use s1_protocol::ops::ThreadRef;
use s1_protocol::ops::{
    TerminalAttach, TerminalClose, TerminalDetach, TerminalList, TerminalOpen, TerminalResize,
    TerminalWrite,
};
use s1_protocol::rpc::EventFrame;
use s1_protocol::terminal::{
    TerminalAttachParams, TerminalAttachment, TerminalEvent, TerminalOpenParams, TerminalRef,
    TerminalResizeParams, TerminalSummary, TerminalWriteParams,
};

use crate::codes::TerminalChunkKind;
use crate::failure::{ActionResult, FailureCode};
use crate::session;
use crate::views::{TerminalChunk, TerminalListView, TerminalView};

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
    entries: HashMap<String, Entry>,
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

fn view(summary: TerminalSummary) -> TerminalView {
    TerminalView {
        terminal_id: summary.terminal_id.into_string(),
        thread_id: summary.thread_id.into_string(),
        cwd: summary.cwd,
        process: summary.process,
        exited: summary.exited.map(f64::from),
        error: None,
    }
}

pub fn failed_view(code: FailureCode) -> TerminalView {
    TerminalView {
        error: Some(code),
        ..TerminalView::default()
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
                        attachment.data[at..].to_owned(),
                        None,
                    );
                }
            }
            None => self.send(TerminalChunkKind::Reset, attachment.data.clone(), None),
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

fn tail(cursor: Option<u64>, attachment: &TerminalAttachment) -> Option<usize> {
    let start = attachment.start;
    cursor
        .filter(|cursor| !attachment.reset && (start..=attachment.end()).contains(cursor))
        .map(|cursor| (cursor - start) as usize)
        .filter(|at| attachment.data.is_char_boundary(*at))
}

pub fn subscribe(terminal_id: String, callback: Callback<TerminalChunk>) -> u64 {
    TERMINALS.with(|t| {
        let mut t = t.borrow_mut();
        t.next += 1;
        let id = t.next;
        t.entries
            .entry(terminal_id.clone())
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

pub fn unsubscribe(terminal_id: &str, id: u64) {
    TERMINALS.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(entry) = t.entries.get_mut(terminal_id) {
            entry.listeners.retain(|l| l.id != id);
            if entry.listeners.is_empty() {
                t.entries.remove(terminal_id);
            }
        }
    });
}

pub async fn detach(terminal_id: String) -> ActionResult {
    if TERMINALS.with(|t| t.borrow().entries.contains_key(&terminal_id)) {
        return ActionResult::ok();
    }
    let Some(session) = session::current() else {
        return ActionResult::ok();
    };
    let params = TerminalRef {
        terminal_id: TerminalId::from_raw(terminal_id),
    };
    done(session.request::<TerminalDetach>(&params).await)
}

pub async fn attach(terminal_id: String) -> ActionResult {
    let Some(session) = session::current() else {
        return ActionResult::failed(FailureCode::Disconnected);
    };
    let Some(serial) = TERMINALS.with(|t| {
        let mut t = t.borrow_mut();
        let entry = t.entries.get_mut(&terminal_id)?;
        entry.serial += 1;
        entry.attaching = true;
        entry.early.clear();
        Some(entry.serial)
    }) else {
        return ActionResult::ok();
    };
    let params = TerminalAttachParams {
        terminal_id: TerminalId::from_raw(terminal_id.clone()),
        after: None,
    };
    let result = session.request::<TerminalAttach>(&params).await;
    let code = result.as_ref().err().map(|error| error.code);
    TERMINALS.with(|t| {
        let mut t = t.borrow_mut();
        let Some(entry) = t.entries.get_mut(&terminal_id) else {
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

pub fn on_frame(frame: &EventFrame) {
    let Some((terminal_id, event)) = frame.terminal_event() else {
        return;
    };
    TERMINALS.with(|t| {
        let mut t = t.borrow_mut();
        let Some(entry) = t.entries.get_mut(terminal_id.as_str()) else {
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

pub async fn provider_login(instance_id: String) -> TerminalView {
    use s1_protocol::ops::ProviderLogin;
    use s1_protocol::terminal::ProviderLoginParams;
    let Some(session) = session::current() else {
        return failed_view(FailureCode::Disconnected);
    };
    let params = ProviderLoginParams {
        instance_id,
        cols: 80,
        rows: 20,
    };
    match session.request::<ProviderLogin>(&params).await {
        Ok(summary) => view(summary),
        Err(error) => failed_view(error.code.into()),
    }
}

pub async fn open(thread_id: String, cols: f64, rows: f64) -> TerminalView {
    let Some(session) = session::current() else {
        return failed_view(FailureCode::Disconnected);
    };
    let params = TerminalOpenParams {
        thread_id: ThreadId::from_raw(thread_id),
        cols: cells(cols),
        rows: cells(rows),
    };
    match session.request::<TerminalOpen>(&params).await {
        Ok(summary) => view(summary),
        Err(error) => failed_view(error.code.into()),
    }
}

pub async fn list(thread_id: String) -> TerminalListView {
    let Some(session) = session::current() else {
        return TerminalListView {
            terminals: Vec::new(),
            error: Some(FailureCode::Disconnected),
        };
    };
    let params = ThreadRef {
        thread_id: ThreadId::from_raw(thread_id),
    };
    match session.request::<TerminalList>(&params).await {
        Ok(list) => TerminalListView {
            terminals: list.into_iter().map(view).collect(),
            error: None,
        },
        Err(error) => TerminalListView {
            terminals: Vec::new(),
            error: Some(error.code.into()),
        },
    }
}

fn done<T>(result: Result<T, s1_protocol::RpcError>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(error) => ActionResult::failed(error.code),
    }
}

pub async fn write(terminal_id: String, data: String) -> ActionResult {
    let Some(session) = session::current() else {
        return ActionResult::failed(FailureCode::Disconnected);
    };
    let params = TerminalWriteParams {
        terminal_id: TerminalId::from_raw(terminal_id),
        data,
    };
    done(session.request::<TerminalWrite>(&params).await)
}

pub async fn resize(terminal_id: String, cols: f64, rows: f64) -> ActionResult {
    let Some(session) = session::current() else {
        return ActionResult::failed(FailureCode::Disconnected);
    };
    let params = TerminalResizeParams {
        terminal_id: TerminalId::from_raw(terminal_id),
        cols: cells(cols),
        rows: cells(rows),
    };
    done(session.request::<TerminalResize>(&params).await)
}

pub async fn close(terminal_id: String) -> ActionResult {
    let Some(session) = session::current() else {
        return ActionResult::failed(FailureCode::Disconnected);
    };
    let params = TerminalRef {
        terminal_id: TerminalId::from_raw(terminal_id),
    };
    done(session.request::<TerminalClose>(&params).await)
}

#[cfg(test)]
mod tests {
    use super::*;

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
