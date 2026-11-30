use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_core::time::Instant;

use crate::listeners::Listeners;

static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StreamEvent {
    pub kind: String,
    pub text: String,
    pub done: bool,
    pub running: bool,
    pub batches: u32,
    pub mode: String,
    pub sent_ms: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StreamStats {
    pub rate: f64,
    pub latency_avg_ms: f64,
    pub latency_max_ms: f64,
    pub applied: u32,
    pub engine_thread: String,
    pub producer_thread: String,
    pub listeners: u32,
}

#[derive(Default)]
struct State {
    text: String,
    batches: u32,
    mode: String,
    full: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static EVENTS: RefCell<Listeners<StreamEvent>> = RefCell::new(Listeners::default());
    static STATS: RefCell<Listeners<StreamStats>> = RefCell::new(Listeners::default());
}

#[module]
pub struct Stream;

struct Batch {
    chunk: String,
    done: bool,
    sent: Instant,
    sent_ms: f64,
}

struct Meter {
    window_start: Instant,
    in_window: u32,
    latency_sum: Duration,
    latency_max: Duration,
    applied: u32,
    producer: String,
}

impl Meter {
    fn new(producer: String) -> Self {
        Meter {
            window_start: nsh_core::time::now(),
            in_window: 0,
            latency_sum: Duration::ZERO,
            latency_max: Duration::ZERO,
            applied: 0,
            producer,
        }
    }

    fn record(&mut self, latency: Duration) {
        self.in_window += 1;
        self.applied += 1;
        self.latency_sum += latency;
        self.latency_max = self.latency_max.max(latency);
        let elapsed = nsh_core::time::now().duration_since(self.window_start);
        if elapsed >= Duration::from_secs(1) {
            let stats = StreamStats {
                rate: self.in_window as f64 / elapsed.as_secs_f64(),
                latency_avg_ms: self.latency_sum.as_secs_f64() * 1000.0 / self.in_window as f64,
                latency_max_ms: self.latency_max.as_secs_f64() * 1000.0,
                applied: self.applied,
                engine_thread: thread_name(),
                producer_thread: self.producer.clone(),
                listeners: EVENTS.with(|l| l.borrow().len() as u32),
            };
            STATS.with(|l| l.borrow().post(&stats));
            self.window_start = nsh_core::time::now();
            self.in_window = 0;
            self.latency_sum = Duration::ZERO;
            self.latency_max = Duration::ZERO;
        }
    }
}

fn thread_name() -> String {
    let current = std::thread::current();
    match current.name() {
        Some(name) => name.to_string(),
        None => format!("{:?}", current.id()),
    }
}

fn source(cycles: u32) -> String {
    demo_core::reply_markdown().repeat(cycles.max(1) as usize)
}

fn apply(generation: u64, batch: Batch, meter: &mut Meter) -> bool {
    if GENERATION.load(Ordering::SeqCst) != generation {
        return false;
    }
    let latency = nsh_core::time::now().duration_since(batch.sent);
    let event = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.text.push_str(&batch.chunk);
        s.batches += 1;
        StreamEvent {
            kind: if s.full { "replace".into() } else { "append".into() },
            text: if s.full { s.text.clone() } else { batch.chunk },
            done: batch.done,
            running: !batch.done,
            batches: s.batches,
            mode: s.mode.clone(),
            sent_ms: batch.sent_ms,
        }
    });
    EVENTS.with(|l| l.borrow().post(&event));
    meter.record(latency);
    !batch.done
}

fn resolve_mode(mode: &str) -> String {
    if mode == "thread" && cfg!(not(target_arch = "wasm32")) {
        "thread".into()
    } else {
        "task".into()
    }
}

#[module]
impl Stream {
    pub fn on_event(#[args(event)] listener: Callback<StreamEvent>) -> Stop {
        let id = EVENTS.with(|l| l.borrow_mut().add(listener));
        Stop::new(move || EVENTS.with(|l| l.borrow_mut().remove(id)))
    }

    pub fn on_stats(#[args(stats)] listener: Callback<StreamStats>) -> Stop {
        let id = STATS.with(|l| l.borrow_mut().add(listener));
        Stop::new(move || STATS.with(|l| l.borrow_mut().remove(id)))
    }

    pub fn text() -> String {
        STATE.with(|s| s.borrow().text.clone())
    }

    pub fn start(mode: String, rate: u32, cycles: u32, payload: String, _cx: &mut ModuleCx) -> String {
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let rate = rate.clamp(1, 240);
        let resolved = resolve_mode(&mode);
        let full = payload == "full";
        STATE.with(|s| {
            *s.borrow_mut() = State { text: String::new(), batches: 0, mode: resolved.clone(), full };
        });
        let reset = StreamEvent {
            kind: "reset".into(),
            running: true,
            mode: resolved.clone(),
            ..StreamEvent::default()
        };
        EVENTS.with(|l| l.borrow().post(&reset));
        match resolved.as_str() {
            "thread" => start_thread(generation, rate, cycles),
            _ => start_task(generation, rate, cycles),
        }
        resolved
    }

    pub fn stop() {
        GENERATION.fetch_add(1, Ordering::SeqCst);
        let event = STATE.with(|s| {
            let s = s.borrow();
            StreamEvent {
                kind: "stop".into(),
                batches: s.batches,
                mode: s.mode.clone(),
                ..StreamEvent::default()
            }
        });
        EVENTS.with(|l| l.borrow().post(&event));
    }
}

fn start_task(generation: u64, rate: u32, cycles: u32) {
    let period = Duration::from_secs_f64(1.0 / rate as f64);
    spawn(async move {
        let mut chunker = demo_core::Chunker::new(source(cycles), generation);
        let mut meter = Meter::new(thread_name());
        let mut next = nsh_core::time::now();
        loop {
            next += period;
            timer_until(next).await;
            let chunk = chunker.next().unwrap_or_default();
            let batch = Batch {
                chunk,
                done: chunker.remaining() == 0,
                sent: nsh_core::time::now(),
                sent_ms: nsh_core::time::unix_ms(),
            };
            if !apply(generation, batch, &mut meter) {
                break;
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn start_thread(generation: u64, rate: u32, cycles: u32) {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<Batch>();
    let period = Duration::from_secs_f64(1.0 / rate as f64);
    let name = format!("spike-producer-{generation}");
    let spawned = std::thread::Builder::new().name(name.clone()).spawn(move || {
        let mut chunker = demo_core::Chunker::new(source(cycles), generation);
        let mut next = std::time::Instant::now();
        while GENERATION.load(Ordering::SeqCst) == generation {
            let Some(chunk) = chunker.next() else { break };
            let done = chunker.remaining() == 0;
            let batch = Batch {
                chunk,
                done,
                sent: std::time::Instant::now(),
                sent_ms: nsh_core::time::unix_ms(),
            };
            if sender.send(batch).is_err() || done {
                break;
            }
            next += period;
            let now = std::time::Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            }
        }
    });
    let producer = if spawned.is_ok() { name } else { "spawn-failed".into() };
    spawn(async move {
        let mut meter = Meter::new(producer);
        while let Some(batch) = receiver.recv().await {
            if !apply(generation, batch, &mut meter) {
                break;
            }
        }
    });
}

#[cfg(target_arch = "wasm32")]
fn start_thread(generation: u64, rate: u32, cycles: u32) {
    start_task(generation, rate, cycles);
}
