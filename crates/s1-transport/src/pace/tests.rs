use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::*;

const PACKET: f64 = 1448.0;
const HEADERS: f64 = 450.0;
const REQUEST: f64 = 100.0;
const FIRST_FLIGHT: f64 = 10.0 * PACKET;
const ASKED_EVERY: f64 = 40.0;

#[derive(Clone, Copy)]
struct Link {
    mbit: f64,
    round_trip: f64,
    jitter: f64,
    fair: bool,
    change: Option<(f64, f64, f64)>,
}

impl Link {
    fn new(mbit: f64, round_trip: f64) -> Self {
        Self {
            mbit,
            round_trip,
            jitter: 0.05,
            fair: false,
            change: None,
        }
    }
}

enum What {
    Served,
    Opened(usize),
    Arrived(usize, f64),
    Echoed(Echo),
    Answered(f64),
    Ask,
    Turn,
}

struct Event {
    at: f64,
    serial: u64,
    what: What,
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial
    }
}

impl Eq for Event {}

impl PartialOrd for Event {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Event {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .at
            .total_cmp(&self.at)
            .then(other.serial.cmp(&self.serial))
    }
}

enum Packet {
    Part(usize, f64),
    Echo(Echo),
    Request(f64),
}

impl Packet {
    fn size(&self) -> f64 {
        match self {
            Self::Part(_, bytes) => *bytes,
            Self::Echo(_) | Self::Request(_) => REQUEST,
        }
    }
}

#[derive(Default)]
struct Connection {
    open: bool,
    allowed: f64,
    flying: f64,
    unsent: f64,
    left: f64,
    served: u64,
    piece: Option<Piece>,
}

struct Network {
    link: Link,
    clock: f64,
    serial: u64,
    events: BinaryHeap<Event>,
    queue: VecDeque<Packet>,
    serving: Option<Packet>,
    connections: Vec<Connection>,
    waits: Vec<f64>,
    seed: u64,
}

impl Network {
    fn after(&mut self, wait: f64, what: What) {
        self.serial += 1;
        let (at, serial) = (self.clock + wait, self.serial);
        self.events.push(Event { at, serial, what });
    }

    fn back(&mut self, what: What) {
        self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005) + 1;
        let noise = ((self.seed >> 33) % 1000) as f64 / 1000.0;
        let wait = self.link.round_trip * (1.0 + self.link.jitter * noise);
        self.after(wait, what);
    }

    fn enqueue(&mut self, packet: Packet) {
        self.queue.push_back(packet);
        self.serve();
    }

    fn serve(&mut self) {
        if self.serving.is_some() {
            return;
        }
        let turn = |packet: &Packet| match packet {
            Packet::Part(line, _) if self.link.fair => self.connections[*line].served,
            Packet::Part(..) | Packet::Echo(_) | Packet::Request(_) => 0,
        };
        let first = (0..self.queue.len()).min_by_key(|at| turn(&self.queue[*at]));
        let Some(packet) = first.and_then(|at| self.queue.remove(at)) else {
            return;
        };
        if let Packet::Part(line, _) = &packet {
            self.connections[*line].served += 1;
        }
        let takes = packet.size() / (self.link.mbit * 125.0);
        self.serving = Some(packet);
        self.after(takes, What::Served);
    }

    fn post(&mut self, piece: Piece) {
        let idle = self
            .connections
            .iter()
            .position(|line| line.piece.is_none());
        let line = idle.unwrap_or_else(|| {
            self.connections.push(Connection {
                allowed: FIRST_FLIGHT,
                served: self.connections.iter().map(|c| c.served).max().unwrap_or(0),
                ..Connection::default()
            });
            let line = self.connections.len() - 1;
            self.after(2.0 * self.link.round_trip, What::Opened(line));
            line
        });
        let connection = &mut self.connections[line];
        connection.unsent = piece.bytes as f64 + HEADERS;
        connection.left = connection.unsent;
        connection.piece = Some(piece);
        self.pump(line);
    }

    fn pump(&mut self, line: usize) {
        loop {
            let connection = &mut self.connections[line];
            let bytes = connection.unsent.min(PACKET);
            if !connection.open || bytes <= 0.0 || connection.flying + bytes > connection.allowed {
                return;
            }
            connection.unsent -= bytes;
            connection.flying += bytes;
            self.enqueue(Packet::Part(line, bytes));
        }
    }

    fn arrived(&mut self, line: usize, bytes: f64) -> Option<Piece> {
        let connection = &mut self.connections[line];
        connection.flying -= bytes;
        connection.left -= bytes;
        connection.allowed += bytes;
        if connection.left <= 0.5 {
            return connection.piece.take();
        }
        self.pump(line);
        None
    }
}

struct Outcome {
    finished: f64,
    waits: Vec<f64>,
}

impl Outcome {
    fn wait(&self, from: f64) -> f64 {
        let mut waits = self.waits[(from / ASKED_EVERY) as usize..].to_vec();
        waits.sort_by(f64::total_cmp);
        waits[(waits.len() - 1) * 95 / 100]
    }
}

fn send(link: Link, size: u64) -> Outcome {
    run(link, size, |pace, now, left| pace.take(now, left))
}

fn send_whole(link: Link, size: u64) -> Outcome {
    run(link, size, |pace, now, left| {
        pace.window = u64::MAX;
        let flying = pace.flying + left;
        pace.pieces += 1;
        pace.flying = flying;
        Turn::Send(Piece {
            bytes: left,
            flying,
            sent: now,
        })
    })
}

fn run(link: Link, size: u64, take: impl Fn(&mut Pace, f64, u64) -> Turn) -> Outcome {
    let mut net = Network {
        link,
        clock: 0.0,
        serial: 0,
        events: BinaryHeap::new(),
        queue: VecDeque::new(),
        serving: None,
        connections: Vec::new(),
        waits: Vec::new(),
        seed: 11,
    };
    let mut pace = Pace::default();
    let (mut left, mut arrived) = (size, 0);
    net.after(0.0, What::Ask);
    while arrived < size {
        while left > 0 {
            match take(&mut pace, net.clock, left) {
                Turn::Send(piece) => {
                    left -= piece.bytes;
                    net.enqueue(Packet::Echo(piece.echo()));
                    net.post(piece);
                }
                Turn::At(next) => {
                    net.after(next - net.clock, What::Turn);
                    break;
                }
                Turn::Full => break,
            }
        }
        let event = net.events.pop().expect("the upload must go on");
        net.clock = event.at;
        if let Some((from, mbit, round_trip)) = link.change
            && net.clock >= from
        {
            (net.link.mbit, net.link.round_trip) = (mbit, round_trip);
        }
        match event.what {
            What::Served => {
                match net.serving.take().expect("a packet was on its way") {
                    Packet::Part(line, bytes) => net.back(What::Arrived(line, bytes)),
                    Packet::Echo(echo) => net.back(What::Echoed(echo)),
                    Packet::Request(sent) => net.back(What::Answered(sent)),
                }
                net.serve();
            }
            What::Opened(line) => {
                net.connections[line].open = true;
                net.pump(line);
            }
            What::Arrived(line, bytes) => {
                if let Some(piece) = net.arrived(line, bytes) {
                    arrived += piece.bytes;
                    pace.delivered(&piece, net.clock);
                }
            }
            What::Echoed(echo) => pace.heard(echo, net.clock),
            What::Answered(sent) => net.waits.push(net.clock - sent - net.link.round_trip),
            What::Ask => {
                net.enqueue(Packet::Request(net.clock));
                net.after(ASKED_EVERY, What::Ask);
            }
            What::Turn => (),
        }
    }
    Outcome {
        finished: net.clock,
        waits: net.waits,
    }
}

const MIB: u64 = 1024 * 1024;

#[test]
fn an_upload_fills_a_slow_link_without_holding_up_the_connection_beside_it() {
    for mbit in [1.0, 2.0, 5.0] {
        for round_trip in [20.0, 150.0, 300.0] {
            for fair in [false, true] {
                let link = Link {
                    fair,
                    ..Link::new(mbit, round_trip)
                };
                let (sent, whole) = (send(link, 4 * MIB), send_whole(link, 4 * MIB));
                let name = format!("{mbit} Mbit/s, {round_trip} ms, fair {fair}");
                let share = whole.finished / sent.finished;
                assert!(share > 0.85, "{name}: {:.0}%", share * 100.0);
                assert!(sent.wait(0.0) < 300.0, "{name}: {:.0} ms", sent.wait(0.0));
            }
        }
    }
}

#[test]
fn a_fast_link_is_as_quick_as_one_request_for_the_whole_file() {
    for mbit in [20.0, 100.0, 400.0] {
        for round_trip in [2.0, 20.0, 150.0, 300.0] {
            for size in [300 * 1024, 10 * MIB] {
                let link = Link::new(mbit, round_trip);
                let (sent, whole) = (send(link, size), send_whole(link, size));
                let name = format!("{mbit} Mbit/s, {round_trip} ms, {size} bytes");
                let more = sent.finished - whole.finished;
                assert!(
                    more < (whole.finished * 0.15).max(25.0),
                    "{name}: {:.0} ms after {:.0} ms",
                    more,
                    whole.finished
                );
            }
        }
    }
}

#[test]
fn an_unsteady_link_keeps_moving() {
    for mbit in [1.0, 5.0] {
        for round_trip in [20.0, 150.0, 300.0] {
            let link = Link {
                jitter: 0.4,
                ..Link::new(mbit, round_trip)
            };
            let (sent, whole) = (send(link, 4 * MIB), send_whole(link, 4 * MIB));
            let name = format!("{mbit} Mbit/s, {round_trip} ms");
            let share = whole.finished / sent.finished;
            assert!(share > 0.6, "{name}: {:.0}%", share * 100.0);
            assert!(sent.wait(0.0) < 650.0, "{name}: {:.0} ms", sent.wait(0.0));
        }
    }
}

#[test]
fn the_window_follows_a_link_that_turns_slower_or_longer() {
    let slower = Link {
        change: Some((4000.0, 1.0, 150.0)),
        ..Link::new(5.0, 150.0)
    };
    let sent = send(slower, 4 * MIB);
    assert!(sent.wait(7000.0) < 300.0, "{:.0} ms", sent.wait(7000.0));
    let longer = Link {
        change: Some((4000.0, 5.0, 600.0)),
        ..Link::new(5.0, 20.0)
    };
    let (sent, whole) = (send(longer, 8 * MIB), send_whole(longer, 8 * MIB));
    let share = whole.finished / sent.finished;
    assert!(share > 0.6, "{:.0}%", share * 100.0);
}

fn one(pace: &mut Pace, now: f64) -> Piece {
    let Turn::Send(piece) = pace.take(now, u64::MAX) else {
        panic!("a piece must be free to go");
    };
    piece
}

fn round(pace: &mut Pace, now: f64) {
    let piece = one(pace, now);
    pace.heard(piece.echo(), now + 100.0);
    pace.delivered(&piece, now + 120.0);
}

#[test]
fn pieces_are_spread_over_a_round_trip_instead_of_leaving_together() {
    let mut pace = Pace::default();
    for turn in 0..4 {
        round(&mut pace, f64::from(turn) * 200.0);
    }
    let first = one(&mut pace, 1000.0);
    let Turn::At(next) = pace.take(1000.0, u64::MAX) else {
        panic!("the next piece must wait its turn");
    };
    let share = first.bytes as f64 / pace.window as f64;
    assert!((next - 1000.0 - 100.0 * share / SPREAD).abs() < 0.001);
    one(&mut pace, next);
}

#[test]
fn an_answer_that_is_overdue_stops_the_growth_before_it_arrives() {
    let mut pace = Pace::default();
    round(&mut pace, 0.0);
    let first = one(&mut pace, 200.0);
    pace.heard(first.echo(), 300.0);
    let second = one(&mut pace, 300.0);
    let window = pace.window;
    pace.delivered(&first, 431.0);
    assert_eq!(pace.window, window);
    pace.heard(second.echo(), 440.0);
    pace.delivered(&second, 440.0);
    assert_eq!(pace.window, window);
    round(&mut pace, 500.0);
    assert!(pace.window > window);
}

#[test]
fn an_answer_that_never_came_is_forgotten_with_the_next_one() {
    let mut pace = Pace::default();
    round(&mut pace, 0.0);
    let cancelled = one(&mut pace, 200.0);
    pace.dropped(&cancelled);
    round(&mut pace, 400.0);
    assert!(pace.asked.is_empty());
    let before = pace.window;
    round(&mut pace, 600.0);
    assert!(pace.window > before);
}

#[test]
fn a_lost_piece_halves_the_window_and_one_piece_may_always_fly() {
    let mut pace = Pace::default();
    for turn in 0..8 {
        round(&mut pace, f64::from(turn) * 200.0);
    }
    let before = pace.window;
    let piece = one(&mut pace, 1600.0);
    pace.lost(&piece);
    assert_eq!(pace.window, before / 2);
    for _ in 0..10 {
        let piece = one(&mut pace, 1700.0);
        pace.lost(&piece);
    }
    assert_eq!(pace.window, pace.smallest_window());
    let only = one(&mut pace, 1700.0);
    assert!(matches!(pace.take(5000.0, u64::MAX), Turn::Full));
    pace.dropped(&only);
    assert_eq!((pace.flying, pace.pieces), (0, 0));
}

#[test]
fn answers_to_what_left_before_a_cut_do_not_teach_a_longer_link() {
    let mut pace = Pace::default();
    let answer = |pace: &mut Pace, held: u64, took: f64| {
        let echo = Echo { sent: 0.0, held };
        pace.heard(echo, took);
    };
    answer(&mut pace, 0, 300.0);
    pace.resize(90_000.0);
    for took in [560.0, 620.0, 680.0] {
        answer(&mut pace, 80_000, took);
    }
    let smallest = pace.smallest_window();
    pace.resize(smallest as f64);
    for took in [700.0, 720.0, 740.0] {
        answer(&mut pace, 80_000, took);
    }
    assert_eq!((pace.fastest, pace.window), (300.0, smallest));
    for took in [700.0, 720.0, 740.0] {
        answer(&mut pace, smallest, took);
    }
    assert_eq!(pace.fastest, 700.0);
}
