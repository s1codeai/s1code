use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use s1_protocol::attachment::{
    Attachment, AttachmentRejection, UploadGrant, UploadReceipt, check_upload,
};
use s1_protocol::ops::{
    AttachmentDiscard, AttachmentDiscardParams, AttachmentPrepare, AttachmentPrepareParams,
    AttachmentStore, AttachmentStoreParams, AttachmentUpload, AttachmentUploadParams, RemoteEcho,
};

use s1_transport::pace::{Echo, Pace, Piece, SMALLEST_PIECE, Turn};

use super::super::clock::Clock;
use super::super::session::{Asked, SessionHandle};
use super::*;
use crate::attachment::{check_single_message, upload_params};
use crate::source::{Source, write_piece};
use crate::upload::{Fault, Partial};

const LANES: usize = 3;
const COPY_PIECE: u64 = 8 * 1024 * 1024;
const PIECE_LIMIT: Duration = Duration::from_secs(30);
const AWAY_LIMIT: Duration = Duration::from_secs(5);
const STRIKES: u32 = 4;
const FIRST_PAUSE_MS: f64 = 500.0;
const RENEWALS: u32 = 3;
const RESTARTS: u32 = 5;

const LOST: Fault = Fault::Failed(ErrorCode::Disconnected);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Road {
    id: u64,
    online: bool,
    capable: bool,
    handoff: bool,
    origin: Option<ActiveAddress>,
}

#[derive(Debug)]
struct Place {
    id: u64,
    urgent: Arc<AtomicBool>,
    wanting: bool,
}

#[derive(Debug, Default)]
struct Yard {
    road: u64,
    pace: Pace,
    places: Vec<Place>,
    serial: u64,
}

impl Yard {
    fn want(&mut self, id: u64, wanting: bool) -> bool {
        self.places
            .iter_mut()
            .find(|place| place.id == id)
            .is_some_and(|place| std::mem::replace(&mut place.wanting, wanting) != wanting)
    }

    fn first_in_line(&self, id: u64) -> bool {
        let rank = |place: &Place| !place.urgent.load(Ordering::Relaxed);
        let Some(mine) = self.places.iter().find(|place| place.id == id) else {
            return false;
        };
        !self.places.iter().any(|other| {
            other.wanting && other.id != id && (rank(other), other.id) < (rank(mine), id)
        })
    }
}

#[derive(Debug)]
pub(in crate::net) struct Uplink {
    clock: Clock,
    road: watch::Sender<Road>,
    yard: Mutex<Yard>,
    freed: watch::Sender<u64>,
}

impl Default for Uplink {
    fn default() -> Self {
        Self {
            clock: Clock::start(),
            road: watch::Sender::default(),
            yard: Mutex::default(),
            freed: watch::Sender::default(),
        }
    }
}

impl Uplink {
    fn yard(&self) -> MutexGuard<'_, Yard> {
        self.yard.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn enter(&self, road: Road) {
        let mut yard = self.yard();
        yard.road += 1;
        yard.pace = Pace::default();
        self.road.send_replace(Road {
            id: yard.road,
            ..road
        });
    }

    pub(in crate::net) fn open(&self, status: Option<&Status>, handoff: bool) {
        let offered = status
            .and_then(|status| status.hello.as_ref())
            .map(|hello| &hello.capabilities);
        let capable = offered.is_some_and(|offered| offered.attachment_transfer);
        let origin = status
            .filter(|_| capable)
            .and_then(|status| status.active_address.clone());
        self.enter(Road {
            online: true,
            capable,
            handoff,
            origin,
            ..Road::default()
        });
    }

    pub(in crate::net) fn close(&self) {
        self.enter(Road::default());
    }

    fn avoid(&self, road: &Road) {
        self.road
            .send_if_modified(|current| current.id == road.id && current.origin.take().is_some());
    }

    fn freed(&self) {
        self.freed.send_modify(|turns| *turns += 1);
    }

    fn join(&self, urgent: Arc<AtomicBool>) -> Seat<'_> {
        let mut yard = self.yard();
        yard.serial += 1;
        let id = yard.serial;
        yard.places.push(Place {
            id,
            urgent,
            wanting: false,
        });
        Seat { uplink: self, id }
    }

    fn land(&self, road: u64, land: impl FnOnce(&mut Pace, f64)) {
        let mut yard = self.yard();
        if yard.road == road {
            land(&mut yard.pace, self.clock.now());
        }
        drop(yard);
        self.freed();
    }

    fn hear(&self, road: u64, echo: Echo) {
        let mut yard = self.yard();
        if yard.road == road {
            yard.pace.heard(echo, self.clock.now());
        }
    }
}

enum Next<'a> {
    Send(Flight<'a>, Echo),
    At(f64),
    Full,
}

struct Seat<'a> {
    uplink: &'a Uplink,
    id: u64,
}

impl<'a> Seat<'a> {
    fn take(&self, road: u64, wanted: u64) -> Next<'a> {
        let mut yard = self.uplink.yard();
        if yard.road != road {
            return Next::Full;
        }
        yard.want(self.id, true);
        if !yard.first_in_line(self.id) {
            return Next::Full;
        }
        let turn = yard.pace.take(self.uplink.clock.now(), wanted);
        match turn {
            Turn::Send(piece) => {
                let echo = piece.echo();
                let flight = Flight {
                    uplink: self.uplink,
                    road,
                    bytes: piece.bytes,
                    piece: Some(piece),
                };
                Next::Send(flight, echo)
            }
            Turn::At(at) => Next::At(at),
            Turn::Full => Next::Full,
        }
    }

    fn rest(&self) {
        if self.uplink.yard().want(self.id, false) {
            self.uplink.freed();
        }
    }
}

impl Drop for Seat<'_> {
    fn drop(&mut self) {
        self.uplink
            .yard()
            .places
            .retain(|place| place.id != self.id);
        self.uplink.freed();
    }
}

struct Flight<'a> {
    uplink: &'a Uplink,
    road: u64,
    bytes: u64,
    piece: Option<Piece>,
}

impl Flight<'_> {
    fn delivered(mut self) {
        if let Some(piece) = self.piece.take() {
            self.uplink
                .land(self.road, |pace, now| pace.delivered(&piece, now));
        }
    }

    fn lost(mut self) {
        if let Some(piece) = self.piece.take() {
            self.uplink.land(self.road, |pace, _| pace.lost(&piece));
        }
    }
}

impl Drop for Flight<'_> {
    fn drop(&mut self) {
        if let Some(piece) = self.piece.take() {
            self.uplink.land(self.road, |pace, _| pace.dropped(&piece));
        }
    }
}

struct Parcel {
    url: String,
    token: String,
    start: u64,
    body: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
async fn apart<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AttachmentRejection> + Send + 'static,
) -> Result<T, AttachmentRejection> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or(Err(AttachmentRejection::Unreadable))
}

#[cfg(target_arch = "wasm32")]
async fn apart<T>(
    work: impl FnOnce() -> Result<T, AttachmentRejection>,
) -> Result<T, AttachmentRejection> {
    work()
}

async fn read(source: &Source, range: Range<u64>) -> Result<Vec<u8>, AttachmentRejection> {
    match source {
        Source::Memory(_) => source.read(range),
        Source::Disk(_) => {
            let source = source.clone();
            apart(move || source.read(range)).await
        }
    }
}

trait Host {
    async fn prepare(&self, params: &AttachmentPrepareParams) -> Result<UploadGrant, RpcError>;
    async fn store(&self, params: &AttachmentUploadParams) -> Result<Attachment, RpcError>;
    async fn keep(&self, params: &AttachmentStoreParams) -> Result<Attachment, RpcError>;
    async fn answers(&self) -> bool;
    fn echo(&self) -> impl Future<Output = bool>;
    async fn post(&self, parcel: Parcel) -> Result<(u16, Vec<u8>), Failure>;
    fn discard(&self, id: &str);
    fn suspect(&self);
}

impl Host for SessionHandle {
    async fn prepare(&self, params: &AttachmentPrepareParams) -> Result<UploadGrant, RpcError> {
        self.request::<AttachmentPrepare>(params).await
    }

    async fn store(&self, params: &AttachmentUploadParams) -> Result<Attachment, RpcError> {
        self.request::<AttachmentUpload>(params).await
    }

    async fn keep(&self, params: &AttachmentStoreParams) -> Result<Attachment, RpcError> {
        self.request::<AttachmentStore>(params).await
    }

    async fn answers(&self) -> bool {
        self.request::<EnvironmentDescribe>(&Empty {}).await.is_ok()
    }

    fn echo(&self) -> impl Future<Output = bool> {
        let asked = self.ask::<RemoteEcho>(&Empty {});
        async move {
            match asked {
                Ok(Asked { reply, .. }) => matches!(reply.await, Ok(Ok(_))),
                Err(_) => false,
            }
        }
    }

    async fn post(&self, parcel: Parcel) -> Result<(u16, Vec<u8>), Failure> {
        let headers = vec![
            (
                "authorization".to_owned(),
                format!("Bearer {}", parcel.token),
            ),
            (remote::UPLOAD_OFFSET.to_owned(), parcel.start.to_string()),
            (
                "content-type".to_owned(),
                "application/octet-stream".to_owned(),
            ),
        ];
        fetch(
            &http()?,
            "POST",
            parcel.url,
            headers,
            parcel.body,
            PIECE_LIMIT,
        )
        .await
    }

    fn discard(&self, id: &str) {
        self.discard_uploads(&[id.to_owned()]);
    }

    fn suspect(&self) {
        SessionHandle::suspect(self);
    }
}

enum Answer {
    Received(u64),
    Again,
    Renew,
    Refused(AttachmentRejection),
    Unusable,
}

impl Answer {
    fn of(reply: Result<(u16, Vec<u8>), Failure>) -> Self {
        let Ok((status, body)) = reply else {
            return Self::Again;
        };
        match status {
            200 => serde_json::from_slice::<UploadReceipt>(&body)
                .map_or(Self::Unusable, |receipt| Self::Received(receipt.received)),
            401 => Self::Renew,
            408 | 425 | 429 => Self::Again,
            500..=599 => serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|value| AttachmentRejection::parse(value["code"].as_str()?))
                .map_or(Self::Again, Self::Refused),
            _status => Self::Unusable,
        }
    }
}

enum End {
    Stored,
    Renew,
    Refused(AttachmentRejection),
    Stuck,
    Unusable,
}

struct Landed<'a> {
    flight: Flight<'a>,
    range: Range<u64>,
    known: u64,
    era: u32,
    answer: Answer,
}

#[derive(Default)]
struct Strikes {
    era: u32,
    count: u32,
    until: f64,
}

impl Strikes {
    fn count(&mut self, era: u32, now: f64) -> bool {
        if era == self.era {
            self.era += 1;
            self.until = now + FIRST_PAUSE_MS * f64::from(1u32 << self.count.min(4));
            self.count += 1;
        }
        self.count >= STRIKES
    }
}

pub struct Sending {
    pub file: Attachment,
    pub source: Source,
    pub partial: Option<Partial>,
    pub urgent: Arc<AtomicBool>,
}

struct Transfer<'a, H, R> {
    host: &'a H,
    uplink: &'a Uplink,
    seat: Seat<'a>,
    file: &'a Attachment,
    source: &'a Source,
    partial: Option<Partial>,
    report: R,
}

impl<H: Host, R: FnMut(&Partial)> Transfer<'_, H, R> {
    async fn run(mut self) -> Result<Attachment, Fault> {
        let size = self.source.size();
        check_upload(&self.file.mime_type, size).map_err(Fault::Rejected)?;
        let mut roads = self.uplink.road.subscribe();
        let (mut renewals, mut stuck) = (0, false);
        loop {
            let road = roads.borrow_and_update().clone();
            if !road.online {
                tokio::select! {
                    changed = roads.changed() => changed.map_err(|_| LOST)?,
                    () = delay(AWAY_LIMIT) => return Err(LOST),
                }
                continue;
            }
            if road.handoff {
                return tokio::select! {
                    stored = self.hand_over(size) => stored,
                    _changed = roads.changed() => Err(LOST),
                };
            }
            let Some(origin) = road.origin.clone() else {
                return self.whole().await;
            };
            if size <= SMALLEST_PIECE && self.partial.is_none() {
                return self.whole().await;
            }
            let partial = match self.partial.take() {
                Some(partial) => partial,
                None => self.prepare(size).await?,
            };
            let before = partial.covered.received();
            let partial = self.partial.insert(partial);
            let end = tokio::select! {
                end = pieces(self.host, &self.seat, self.source, partial, &mut self.report, road.id, &origin) => end,
                _changed = roads.changed() => continue,
            };
            match end {
                End::Stored => return Ok(partial.grant.attachment.clone()),
                End::Refused(reason) => return Err(Fault::Rejected(reason)),
                End::Renew => {
                    self.partial = None;
                    renewals += 1;
                    if renewals > RENEWALS {
                        self.uplink.avoid(&road);
                    }
                }
                End::Unusable => self.uplink.avoid(&road),
                End::Stuck => {
                    let moved = partial.covered.received() > before;
                    if !self.host.answers().await {
                        return Err(LOST);
                    }
                    if std::mem::replace(&mut stuck, true) && !moved {
                        self.uplink.avoid(&road);
                    }
                }
            }
        }
    }

    async fn prepare(&mut self, size: u64) -> Result<Partial, Fault> {
        let params = AttachmentPrepareParams {
            name: self.file.name.clone(),
            mime_type: self.file.mime_type.clone(),
            size_bytes: size,
        };
        let partial = Partial {
            grant: self.host.prepare(&params).await?,
            covered: Default::default(),
        };
        (self.report)(&partial);
        Ok(partial)
    }

    async fn hand_over(&mut self, size: u64) -> Result<Attachment, Fault> {
        let mut partial = match self.partial.take() {
            Some(partial) if partial.grant.path.is_some() => partial,
            Some(_) | None => self.prepare(size).await?,
        };
        let path = partial.grant.path.clone().map(PathBuf::from);
        let path = path.ok_or(Fault::Failed(ErrorCode::InvalidParams))?;
        partial.covered = Default::default();
        let (source, target) = (self.source.clone(), path.clone());
        let cloned = apart(move || {
            let _ = std::fs::remove_file(&target);
            Ok(source.clone_to(&target))
        });
        if !cloned.await.map_err(Fault::Rejected)? {
            let mut start = 0;
            while start < size {
                let range = start..size.min(start + COPY_PIECE);
                let (source, target) = (self.source.clone(), path.clone());
                let piece = range.clone();
                apart(move || {
                    let bytes = source.read(piece)?;
                    write_piece(&target, start, &bytes)
                })
                .await
                .map_err(Fault::Rejected)?;
                start = range.end;
                partial.covered.add(range);
                (self.report)(&partial);
            }
        }
        let attachment = partial.grant.attachment;
        Ok(self
            .host
            .keep(&AttachmentStoreParams { attachment })
            .await?)
    }

    async fn whole(self) -> Result<Attachment, Fault> {
        let size = self.source.size();
        check_single_message(size).map_err(Fault::Rejected)?;
        let bytes = read(self.source, 0..size).await.map_err(Fault::Rejected)?;
        let (_, params) = upload_params(&self.file.name, &self.file.mime_type, &bytes)
            .map_err(Fault::Rejected)?;
        let stored = self.host.store(&params).await?;
        if let Some(partial) = &self.partial {
            self.host.discard(&partial.grant.attachment.id);
        }
        Ok(stored)
    }
}

async fn carry<H: Host>(
    host: &H,
    source: &Source,
    origin: &ActiveAddress,
    parcel: Parcel,
    range: Range<u64>,
) -> Answer {
    match read(source, range).await {
        Ok(_) if !origin.live() => Answer::Unusable,
        Ok(body) => Answer::of(host.post(Parcel { body, ..parcel }).await),
        Err(reason) => Answer::Refused(reason),
    }
}

async fn pieces<H: Host>(
    host: &H,
    seat: &Seat<'_>,
    source: &Source,
    partial: &mut Partial,
    report: &mut impl FnMut(&Partial),
    road: u64,
    origin: &ActiveAddress,
) -> End {
    let size = source.size();
    let clock = seat.uplink.clock;
    let mut freed = seat.uplink.freed.subscribe();
    let mut flying: Vec<Range<u64>> = Vec::new();
    let mut running = FuturesUnordered::new();
    let mut echoes = FuturesUnordered::new();
    let mut strikes = Strikes::default();
    let mut restarts = 0;
    loop {
        if partial.covered.gap(size).is_none() {
            restarts += 1;
            partial.covered = Default::default();
            report(partial);
        }
        if restarts > RESTARTS {
            return End::Unusable;
        }
        freed.mark_unchanged();
        let wait = loop {
            let (flight, echo, range) =
                match next_step(seat, road, partial, &flying, &strikes, size) {
                    Step::Send(flight, echo, range) => (flight, echo, range),
                    Step::Wait(at) => break Some(at),
                    Step::Idle => break None,
                };
            let parcel = Parcel {
                url: format!("{}{}", origin.origin, remote::UPLOAD),
                token: partial.grant.token.clone(),
                start: range.start,
                body: Vec::new(),
            };
            let (known, era) = (partial.covered.received(), strikes.era);
            let reply = host.echo();
            echoes.push(async move { reply.await.then_some(echo) });
            flying.push(range.clone());
            running.push(async move {
                Landed {
                    answer: carry(host, source, origin, parcel, range.clone()).await,
                    flight,
                    range,
                    known,
                    era,
                }
            });
        };
        let landed = tokio::select! {
            Some(landed) = running.next() => landed,
            Some(echo) = echoes.next() => {
                if let Some(echo) = echo {
                    seat.uplink.hear(road, echo);
                }
                continue;
            }
            _turn = freed.changed() => continue,
            () = clock.until(wait.unwrap_or_default()), if wait.is_some() => continue,
        };
        let Landed {
            flight,
            range,
            known,
            era,
            answer,
        } = landed;
        flying.retain(|held| *held != range);
        match answer {
            Answer::Received(received) => {
                flight.delivered();
                strikes = Strikes {
                    era: strikes.era,
                    ..Strikes::default()
                };
                if received >= size {
                    return End::Stored;
                }
                if received < known + (range.end - range.start) {
                    restarts += 1;
                    running.clear();
                    flying.clear();
                    partial.covered = Default::default();
                }
                partial.covered.add(range);
                report(partial);
            }
            Answer::Again => {
                flight.lost();
                host.suspect();
                if strikes.count(era, clock.now()) {
                    return End::Stuck;
                }
            }
            Answer::Renew => return End::Renew,
            Answer::Refused(reason) => return End::Refused(reason),
            Answer::Unusable => return End::Unusable,
        }
    }
}

enum Step<'a> {
    Send(Flight<'a>, Echo, Range<u64>),
    Wait(f64),
    Idle,
}

fn next_step<'a>(
    seat: &Seat<'a>,
    road: u64,
    partial: &Partial,
    flying: &[Range<u64>],
    strikes: &Strikes,
    size: u64,
) -> Step<'a> {
    let Some(gap) = unsent(partial, flying, size) else {
        seat.rest();
        return Step::Idle;
    };
    if strikes.until > seat.uplink.clock.now() {
        seat.rest();
        return Step::Wait(strikes.until);
    }
    match seat.take(road, gap.end - gap.start) {
        Next::Send(flight, echo) => {
            let range = gap.start..gap.start + flight.bytes;
            Step::Send(flight, echo, range)
        }
        Next::At(at) => Step::Wait(at),
        Next::Full => Step::Idle,
    }
}

fn unsent(partial: &Partial, flying: &[Range<u64>], size: u64) -> Option<Range<u64>> {
    let mut taken = partial.covered.clone();
    for range in flying {
        taken.add(range.clone());
    }
    taken.gap(size)
}

impl SessionHandle {
    pub fn upload_lanes(&self) -> usize {
        if self.uplink().road.borrow().origin.is_some() {
            LANES
        } else {
            1
        }
    }

    pub async fn upload(
        &self,
        sending: Sending,
        report: impl FnMut(&Partial),
    ) -> Result<Attachment, Fault> {
        let uplink = self.uplink();
        let clock = Clock::start();
        let result = Transfer {
            host: self,
            uplink,
            seat: uplink.join(sending.urgent),
            file: &sending.file,
            source: &sending.source,
            partial: sending.partial,
            report,
        }
        .run()
        .await;
        let outcome = match &result {
            Ok(_) => "stored",
            Err(Fault::Rejected(reason)) => reason.as_str(),
            Err(Fault::Failed(code)) => code.as_str(),
        };
        self.note(format_args!(
            "upload bytes={} took_ms={:.0} outcome={outcome}",
            sending.source.size(),
            clock.now()
        ));
        result
    }

    pub fn discard_uploads(&self, ids: &[String]) -> bool {
        let road = self.uplink().road.borrow().clone();
        if !road.capable && !road.handoff {
            return road.online;
        }
        let params = AttachmentDiscardParams {
            attachment_ids: ids.to_vec(),
        };
        self.ask::<AttachmentDiscard>(&params).is_ok()
    }
}

#[cfg(test)]
mod tests;
