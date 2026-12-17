use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use s1_protocol::rpc::{EventFrame, ServerMessage, StreamId};
use s1_transport::pace::{Echo, Pace, Piece, Turn};
use s1_transport::{ConnectionWriter, Packed, TransportError};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::{JoinError, JoinSet};
use tokio::time::Instant;

use crate::engine::Engine;
use crate::sync::LockExt;

const IN_ONE_GO: usize = 16 * 1024;
const WORTH_A_THREAD: usize = 256 * 1024;
const OUTBOUND_BYTES: usize = 16 * 1024 * 1024;
const LONG_REPLIES: usize = 16;

pub(super) enum AfterWrite {
    Update(String),
    Desktop(s1_protocol::update::DesktopUpdateId),
    Stop,
}

enum Mark {
    Echo(Echo),
    Part(Piece),
}

enum Encoding {
    Ready(Packed),
    Compress(Vec<u8>),
}

#[derive(Default)]
struct Course {
    pace: Pace,
    marks: VecDeque<(u64, Mark)>,
    last: u64,
}

pub(super) struct Flow {
    start: Instant,
    splits: AtomicBool,
    course: Mutex<Course>,
    moved: Notify,
}

impl Flow {
    pub(super) fn new() -> Self {
        Self {
            start: Instant::now(),
            splits: AtomicBool::default(),
            course: Mutex::default(),
            moved: Notify::new(),
        }
    }

    pub(super) fn split_messages(&self) {
        self.splits.store(true, Ordering::Release);
    }

    pub(super) fn answered(&self, mark: u64) {
        let now = self.now();
        let mut course = self.course.locked();
        while let Some((_, due)) = course.marks.pop_front_if(|(number, _)| *number <= mark) {
            match due {
                Mark::Echo(echo) => course.pace.heard(echo, now),
                Mark::Part(piece) => course.pace.delivered(&piece, now),
            }
        }
        drop(course);
        self.moved.notify_one();
    }

    pub(super) fn splits(&self) -> bool {
        self.splits.load(Ordering::Acquire)
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn expect(&self, piece: Piece) -> Range<u64> {
        let mut course = self.course.locked();
        let marks = course.last + 1..course.last + 2;
        course.last = marks.end;
        course
            .marks
            .push_back((marks.start, Mark::Echo(piece.echo())));
        course.marks.push_back((marks.end, Mark::Part(piece)));
        marks
    }

    async fn turn(&self, wanted: usize) -> Piece {
        loop {
            let turn = self.course.locked().pace.take(self.now(), wanted as u64);
            match turn {
                Turn::Send(piece) => return piece,
                Turn::At(at) => {
                    let at = self.start + std::time::Duration::from_secs_f64(at / 1000.0);
                    tokio::select! {
                        () = tokio::time::sleep_until(at) => (),
                        () = self.moved.notified() => (),
                    }
                }
                Turn::Full => self.moved.notified().await,
            }
        }
    }

    fn encode(&self, message: &ServerMessage) -> Result<Encoding, TransportError> {
        let encoded = serde_json::to_vec(message)?;
        if !self.splits() {
            return Ok(Encoding::Ready(Packed::plain(encoded)));
        }
        if encoded.len() < WORTH_A_THREAD {
            return Ok(Encoding::Ready(Packed::smallest(encoded)));
        }
        Ok(Encoding::Compress(encoded))
    }

    async fn pack(&self, message: &ServerMessage) -> Result<Packed, TransportError> {
        match self.encode(message)? {
            Encoding::Ready(packed) => Ok(packed),
            Encoding::Compress(encoded) => {
                tokio::task::spawn_blocking(move || Packed::smallest(encoded))
                    .await
                    .map_err(|error| std::io::Error::other(error).into())
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Control,
    Stream,
    History,
    Terminal,
    Background,
}

pub(super) struct Parcel {
    priority: Priority,
    message: Packed,
    budget: OwnedSemaphorePermit,
}

pub(super) struct Bulk {
    sender: mpsc::Sender<Parcel>,
    budget: Arc<Semaphore>,
    history: Arc<Semaphore>,
    flow: Arc<Flow>,
}

impl Bulk {
    pub(super) fn new(sender: mpsc::Sender<Parcel>, flow: Arc<Flow>) -> Self {
        Self {
            sender,
            budget: Arc::new(Semaphore::new(OUTBOUND_BYTES)),
            history: Arc::new(Semaphore::new(OUTBOUND_BYTES)),
            flow,
        }
    }

    pub(super) async fn picture(&self, frame: EventFrame, budget: OwnedSemaphorePermit) -> bool {
        let message = ServerMessage::Event(frame);
        match self.flow.pack(&message).await {
            Ok(message) => self
                .sender
                .send(Parcel {
                    message,
                    budget,
                    priority: Priority::Background,
                })
                .await
                .is_ok(),
            Err(error) => {
                tracing::error!(%error,"encoding browser frame failed");
                false
            }
        }
    }

    pub(super) async fn send(&self, message: ServerMessage, history: bool) {
        let message = match self.flow.pack(&message).await {
            Ok(message) => message,
            Err(error) => {
                tracing::error!(%error, "encoding read response failed");
                return;
            }
        };
        let amount = message.size().min(OUTBOUND_BYTES) as u32;
        let (limit, priority) = if history {
            (&self.history, Priority::History)
        } else {
            (&self.budget, Priority::Background)
        };
        if let Ok(budget) = limit.clone().acquire_many_owned(amount).await {
            let _ = self
                .sender
                .send(Parcel {
                    message,
                    budget,
                    priority,
                })
                .await;
        }
    }
}

#[derive(Debug)]
pub enum StreamPacket {
    Opening(StreamId, ServerMessage),
    Event(EventFrame),
}

impl StreamPacket {
    fn stream(&self) -> &StreamId {
        match self {
            Self::Opening(stream, _) => stream,
            Self::Event(event) => &event.stream,
        }
    }
}

struct Long {
    id: u64,
    message: Packed,
    sent: usize,
    priority: Priority,
    stream: Option<StreamId>,
    budget: Option<OwnedSemaphorePermit>,
}

impl Long {
    fn left(&self) -> usize {
        self.message.size() - self.sent
    }
}

pub(super) struct Lines {
    pub(super) control: mpsc::Receiver<ServerMessage>,
    pub(super) handoffs: mpsc::Receiver<(ServerMessage, AfterWrite)>,
    pub(super) out: mpsc::Receiver<StreamPacket>,
    pub(super) bulk: mpsc::Receiver<Parcel>,
}

type Compression = (Option<StreamId>, Packed);

enum Step {
    Reply(ServerMessage),
    HandOff(ServerMessage, AfterWrite),
    Ordered(StreamPacket),
    Compressed(Result<Compression, JoinError>),
    Bulk(Parcel),
    Part(Piece),
}

pub(super) struct Outbox {
    writer: ConnectionWriter,
    flow: Arc<Flow>,
    long: Vec<Long>,
    compressing: HashSet<StreamId>,
    waiting: VecDeque<StreamPacket>,
    last: u64,
}

impl Outbox {
    pub(super) fn new(writer: ConnectionWriter, flow: Arc<Flow>) -> Self {
        Self {
            writer,
            flow,
            long: Vec::new(),
            compressing: HashSet::new(),
            waiting: VecDeque::new(),
            last: 0,
        }
    }

    pub(super) async fn run(mut self, engine: Arc<Engine>, mut lines: Lines) {
        let mut jobs = JoinSet::new();
        while let Some(step) = self.next(&mut lines, &mut jobs).await {
            let sent = match step {
                Step::Reply(message) => self.send(&message, None, &mut jobs).await,
                Step::HandOff(message, action) => {
                    let sent = self.writer.send_json(&message).await;
                    handed_off(&engine, action, sent.is_ok()).await;
                    sent
                }
                Step::Ordered(packet) => {
                    if self.blocked(packet.stream()) {
                        self.waiting.push_back(packet);
                        continue;
                    }
                    let (stream, message) = match packet {
                        StreamPacket::Opening(stream, reply) => (stream, reply),
                        StreamPacket::Event(event) => {
                            (event.stream.clone(), ServerMessage::Event(event))
                        }
                    };
                    self.send(&message, Some(stream), &mut jobs).await
                }
                Step::Compressed(Ok((stream, message))) => {
                    if let Some(id) = &stream {
                        self.compressing.remove(id);
                    }
                    self.ready(message, stream).await
                }
                Step::Compressed(Err(error)) => Err(std::io::Error::other(error).into()),
                Step::Bulk(Parcel {
                    message,
                    budget,
                    priority,
                }) => self.post(message, priority, None, Some(budget)).await,
                Step::Part(piece) => self.send_part(piece).await,
            };
            if sent.is_err() {
                break;
            }
        }
    }

    fn blocked(&self, stream: &StreamId) -> bool {
        self.compressing.contains(stream)
            || self
                .long
                .iter()
                .any(|long| long.stream.as_ref() == Some(stream))
    }

    async fn next(&mut self, lines: &mut Lines, jobs: &mut JoinSet<Compression>) -> Option<Step> {
        let Lines {
            control,
            handoffs,
            out,
            bulk,
        } = lines;
        let stream_room = self.compressing.len()
            + self
                .long
                .iter()
                .filter(|long| long.stream.is_some())
                .count()
            < LONG_REPLIES / 2;
        let room = jobs.len()
            + self
                .long
                .iter()
                .filter(|long| long.budget.is_none())
                .count()
            < LONG_REPLIES;
        let in_turn = async {
            if stream_room
                && let Some(at) = self
                    .waiting
                    .iter()
                    .position(|queued| !self.blocked(queued.stream()))
            {
                return self.waiting.remove(at).map(Step::Ordered);
            }
            tokio::select! {
                Some(result) = jobs.join_next(), if !jobs.is_empty() => Some(Step::Compressed(result)),
                Some(message) = out.recv(), if stream_room && self.waiting.len() < out.max_capacity() => Some(Step::Ordered(message)),
                Some(parcel) = bulk.recv() => Some(Step::Bulk(parcel)),
                piece = self.turn(), if !self.long.is_empty() => Some(Step::Part(piece)),
                else => None,
            }
        };
        tokio::select! {
            biased;
            Some(message) = control.recv(), if room => Some(Step::Reply(message)),
            Some((message, action)) = handoffs.recv() => Some(Step::HandOff(message, action)),
            Some(step) = in_turn => Some(step),
            else => None,
        }
    }

    async fn send(
        &mut self,
        message: &ServerMessage,
        stream: Option<StreamId>,
        jobs: &mut JoinSet<Compression>,
    ) -> Result<(), TransportError> {
        match self.flow.encode(message)? {
            Encoding::Ready(message) => self.ready(message, stream).await,
            Encoding::Compress(bytes) => {
                if let Some(id) = &stream {
                    self.compressing.insert(id.clone());
                }
                jobs.spawn_blocking(move || (stream, Packed::smallest(bytes)));
                Ok(())
            }
        }
    }

    async fn ready(
        &mut self,
        message: Packed,
        stream: Option<StreamId>,
    ) -> Result<(), TransportError> {
        let priority = match &stream {
            None => Priority::Control,
            Some(StreamId::Env | StreamId::Thread(_)) => Priority::Stream,
            Some(StreamId::Terminal(_)) => Priority::Terminal,
            Some(StreamId::Browser(_) | StreamId::BrowserTabs(_)) => Priority::Background,
        };
        self.post(message, priority, stream, None).await
    }

    async fn post(
        &mut self,
        message: Packed,
        priority: Priority,
        stream: Option<StreamId>,
        budget: Option<OwnedSemaphorePermit>,
    ) -> Result<(), TransportError> {
        self.last += 1;
        let id = self.last;
        if !self.flow.splits() || message.size() <= IN_ONE_GO {
            return self.writer.send_packed(id, message).await;
        }
        self.long.push(Long {
            id,
            message,
            sent: 0,
            stream,
            priority,
            budget,
        });
        Ok(())
    }

    fn first(&self) -> Option<usize> {
        (0..self.long.len()).min_by_key(|at| (self.long[*at].priority, self.long[*at].left()))
    }

    async fn turn(&self) -> Piece {
        match self.first() {
            Some(at) => self.flow.turn(self.long[at].left()).await,
            None => std::future::pending().await,
        }
    }

    async fn send_part(&mut self, piece: Piece) -> Result<(), TransportError> {
        let Some(at) = self.first() else {
            return Ok(());
        };
        let long = &mut self.long[at];
        let range = long.sent..long.sent + piece.bytes as usize;
        long.sent = range.end;
        let marks = self.flow.expect(piece);
        self.writer
            .send_part(long.id, &long.message, range, marks)
            .await?;
        if long.left() == 0 {
            self.long.swap_remove(at);
        }
        Ok(())
    }
}

async fn handed_off(engine: &Arc<Engine>, action: AfterWrite, sent: bool) {
    match action {
        AfterWrite::Update(id) => engine.update_response_written(id).await,
        AfterWrite::Desktop(id) => {
            if sent {
                engine.commit_desktop_update(id);
            }
        }
        AfterWrite::Stop => {
            if sent && let Err(error) = engine.request_stop() {
                tracing::error!(%error, "daemon stop failed after acknowledgement");
            }
        }
    }
}

#[cfg(test)]
mod tests;
