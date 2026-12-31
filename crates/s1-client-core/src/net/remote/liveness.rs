use std::sync::Arc;

use futures::{future::Fuse, stream::FuturesOrdered};
use tokio::sync::{Notify, oneshot};

use super::super::session::{Asked, Pulse, SessionHandle, Signs};
use super::*;

const PROBE_INTERVAL: Duration = Duration::from_secs(20);
const SLOW_LIMIT: Duration = Duration::from_secs(20);
const IDLE_LIMIT: Duration = Duration::from_secs(30);
const SPARE_LIMIT: Duration = Duration::from_secs(5);
const WAKE_LIMIT: Duration = Duration::from_secs(15);
const RESUME_LIMIT: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_secs(1);
const HOUSEKEEPING: Duration = Duration::from_secs(20);
const SLOWEST_DRAIN: u64 = 32 * 1024;
const LONGEST_DRAIN: Duration = Duration::from_secs(45);
const STUCK_LIMIT: Duration = Duration::from_secs(60);
const UNHEEDED_LIMIT: Duration = Duration::from_secs(180);
const ROUTE_RECHECK: Duration = Duration::from_secs(30);
const ROUTE_CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const ROUTE_FAILURES: u32 = 2;
const BETTER_ROUTE_TIMEOUT: Duration = Duration::from_millis(2500);
const BETTER_SSH_TIMEOUT: Duration = Duration::from_secs(20);
const BETTER_ROUTE_INTERVAL_MS: i64 = 60_000;
const BETTER_ROUTE_COOLDOWN_MS: i64 = 300_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Alive,
    Waiting,
    CheckRoute,
    Dead,
}

#[derive(Clone, Copy, Debug, Default)]
struct Reading {
    signs: Signs,
    end: Option<u64>,
}

impl Reading {
    fn written(&self) -> bool {
        self.end.is_some_and(|end| self.signs.sent >= end)
    }

    fn heeded_since(&self, before: &Self) -> bool {
        if self.written() {
            !before.written() || self.signs.confirmed != before.signs.confirmed
        } else {
            self.signs.sent != before.signs.sent
        }
    }

    fn credit(&self) -> Duration {
        if self.written() {
            UNHEEDED_LIMIT
        } else {
            STUCK_LIMIT
        }
    }

    fn drain(&self) -> Duration {
        let ahead = self
            .end
            .map_or(0, |end| end.saturating_sub(self.signs.confirmed));
        Duration::from_millis(ahead.saturating_mul(1000) / SLOWEST_DRAIN).min(LONGEST_DRAIN)
    }
}

struct Vigil {
    limit: Duration,
    last: Reading,
    unheeded: Duration,
    stalled: Duration,
    quiet: Duration,
    waited: Duration,
    checked: Option<Duration>,
    route_failures: u32,
}

impl Vigil {
    fn new(limit: Duration, signs: Signs) -> Self {
        Self {
            limit,
            last: Reading { signs, end: None },
            unheeded: Duration::ZERO,
            stalled: Duration::ZERO,
            quiet: Duration::ZERO,
            waited: Duration::ZERO,
            checked: None,
            route_failures: 0,
        }
    }

    fn tighten(&mut self, limit: Duration) {
        self.limit = self.limit.min(self.stalled.max(self.quiet) + limit);
    }

    fn observe(&mut self, passed: Duration, now: Reading) -> Verdict {
        let before = std::mem::replace(&mut self.last, now);
        self.unheeded = if now.heeded_since(&before) {
            Duration::ZERO
        } else {
            self.unheeded + passed
        };
        if self.unheeded >= now.credit() {
            return Verdict::Dead;
        }
        if now.signs.heard != before.signs.heard {
            self.stalled = Duration::ZERO;
            self.quiet = Duration::ZERO;
            self.waited = Duration::ZERO;
            self.route_failures = 0;
            return Verdict::Alive;
        }
        self.waited += passed;
        self.checked = self.checked.map(|since| since + passed);
        if !now.written() {
            self.stalled = if now.signs.sent == before.signs.sent {
                self.stalled + passed
            } else {
                Duration::ZERO
            };
            if self.stalled >= self.limit {
                return Verdict::Dead;
            }
            return self.check_after(ROUTE_RECHECK);
        }
        if before.written() {
            self.quiet += passed;
        } else {
            self.waited = Duration::ZERO;
            self.checked = None;
        }
        if self.quiet >= self.limit + now.drain() {
            return Verdict::Dead;
        }
        self.check_after(self.limit)
    }

    fn check_after(&mut self, patience: Duration) -> Verdict {
        if self.waited < patience || self.checked.is_some_and(|since| since < ROUTE_RECHECK) {
            return Verdict::Waiting;
        }
        self.checked = Some(Duration::ZERO);
        Verdict::CheckRoute
    }

    fn route_answered(&mut self, reachable: Result<(), Failure>) -> Verdict {
        match reachable {
            Ok(()) => self.route_failures = 0,
            Err(Failure::Timeout) => (),
            Err(_) => self.route_failures += 1,
        }
        if self.route_failures >= ROUTE_FAILURES || (self.route_failures > 0 && self.last.written())
        {
            Verdict::Dead
        } else {
            Verdict::Waiting
        }
    }
}

struct Probe {
    reply: oneshot::Receiver<Result<serde_json::Value, RpcError>>,
    framed: Option<oneshot::Receiver<u64>>,
    end: Option<u64>,
    vigil: Vigil,
}

impl Probe {
    fn ask(handle: &SessionHandle, limit: Duration, signs: Signs) -> Option<Self> {
        let Asked { reply, framed } = handle.ask::<EnvironmentDescribe>(&Empty {}).ok()?;
        Some(Self {
            reply,
            framed: Some(framed),
            end: None,
            vigil: Vigil::new(limit, signs),
        })
    }

    async fn framed(slot: &mut Option<oneshot::Receiver<u64>>) -> Option<u64> {
        match slot {
            Some(framed) => {
                let end = framed.await.ok();
                *slot = None;
                end
            }
            None => std::future::pending().await,
        }
    }
}

enum Settled {
    Described(Box<Descriptor>),
    Answered,
    Outstanding,
    Dead,
    Closed,
}

enum Upgrade {
    Unneeded,
    Unreachable,
    Refused,
    Overtaken,
    Ready(Box<Lease>),
}

struct Search {
    due: i64,
    ssh: bool,
}

impl Search {
    fn begin(at_once: bool) -> Self {
        let pause = if at_once { 0 } else { BETTER_ROUTE_INTERVAL_MS };
        Self {
            due: now() + pause,
            ssh: at_once,
        }
    }

    fn rest(&mut self, pause: i64) {
        *self = Self {
            due: now() + pause,
            ssh: false,
        };
    }
}

pub(super) async fn describe_route(route: Route) -> Result<Descriptor, Failure> {
    route.check_forward()?;
    bounded(descriptor(&http()?, route.address()), ROUTE_CHECK_TIMEOUT).await
}

pub(super) struct Monitor<'a> {
    pub(super) base: &'a Base,
    pub(super) handle: SessionHandle,
    pub(super) descriptor_changed: Arc<Notify>,
    pub(super) pulse: Pulse,
    pub(super) wake: &'a mut watch::Receiver<Wake>,
    pub(super) catalog: &'a mut u64,
    pub(super) entry: &'a mut Saved,
    pub(super) persisted: &'a mut Saved,
    pub(super) route: &'a Route,
    pub(super) outrun: bool,
    pub(super) status: &'a mut Status,
    pub(super) updates: &'a mpsc::Sender<Update>,
}

impl Monitor<'_> {
    pub(super) async fn run<C: Future<Output = Result<Descriptor, Failure>>>(
        mut self,
        describe: impl Fn(Route) -> C,
    ) -> Result<Option<Lease>, Failure> {
        let mut search = Search::begin(self.outrun);
        let (mut restarts, mut surveyed) = {
            let wake = self.wake.borrow();
            (wake.restart, wake.survey)
        };
        let mut outstanding: Option<Probe> = None;
        loop {
            let ahead = self.ahead();
            let Some(wait) = self.persist().await? else {
                return Ok(None);
            };
            if self.ahead() != ahead {
                search = Search::begin(true);
            }
            if now() >= search.due {
                match self.upgrade(search.ssh).await? {
                    Upgrade::Ready(lease) => return Ok(Some(*lease)),
                    Upgrade::Overtaken => (),
                    Upgrade::Refused => search.rest(BETTER_ROUTE_COOLDOWN_MS),
                    Upgrade::Unneeded | Upgrade::Unreachable => {
                        search.rest(BETTER_ROUTE_INTERVAL_MS);
                    }
                }
            }
            let mut probe = match outstanding.take() {
                Some(probe) => probe,
                None => {
                    let Some(limit) = self.trigger(wait, &mut restarts).await else {
                        return Ok(None);
                    };
                    if matches!(limit, WAKE_LIMIT | RESUME_LIMIT) {
                        search.due = now();
                    }
                    let limit = self.patience(limit);
                    let Some(probe) = Probe::ask(&self.handle, limit, self.pulse.signs()) else {
                        continue;
                    };
                    probe
                }
            };
            self.check_owner().await?;
            match self.settle(&mut probe, &mut restarts, &describe).await? {
                Settled::Described(desc) => {
                    let ahead = self.ahead();
                    if !self.learn(*desc).await? {
                        return Ok(None);
                    }
                    if self.ahead() != ahead {
                        search.due = now();
                    }
                }
                Settled::Answered => (),
                Settled::Outstanding => outstanding = Some(probe),
                Settled::Dead => {
                    drop_idle_connections();
                    return Err(Failure::Timeout);
                }
                Settled::Closed => return Ok(None),
            }
            let survey = self.wake.borrow().survey;
            if std::mem::replace(&mut surveyed, survey) != survey {
                self.survey(&describe).await?;
            }
            if let Err(failure) = renew(&http()?, self.entry, self.route).await {
                journal::note(
                    &self.entry.id,
                    format_args!("renewal failed failure={failure}"),
                );
            }
        }
    }

    async fn survey<C: Future<Output = Result<Descriptor, Failure>>>(
        &mut self,
        describe: &impl Fn(Route) -> C,
    ) -> Result<(), Failure> {
        let spare = self
            .entry
            .routes
            .iter()
            .filter(|route| route.id != self.route.id && route.network != RouteNetwork::Ssh);
        let checks = spare.map(|route| async {
            let failure = self.same_host(describe(route.clone()).await).err();
            (route.id.clone(), failure)
        });
        let checked = futures::future::join_all(checks).await;
        if self.wake.borrow().catalog != *self.catalog {
            return Ok(());
        }
        for (id, failure) in checked {
            let known = self.status.outcomes.get(&id).and_then(|seen| seen.failure);
            if known != Some(Failure::Authentication) {
                let hop = Hop::Discovery;
                self.status
                    .outcomes
                    .insert(id, RouteOutcome { hop, failure });
            }
        }
        let update = Update::Remote(self.status.clone());
        self.updates
            .send(update)
            .await
            .map_err(|_| Failure::EndpointUnavailable)
    }

    fn ahead(&self) -> Vec<String> {
        let better = self.entry.routes.iter();
        better
            .take_while(|better| better.id != self.route.id)
            .filter(|better| !self.entry.preferences.stops(&self.entry.routes, better))
            .map(|better| better.id.clone())
            .collect()
    }

    async fn upgrade(&mut self, ssh: bool) -> Result<Upgrade, Failure> {
        let client = http()?;
        let mut wake = self.wake.clone();
        let (catalog, restart) = (*self.catalog, wake.borrow().restart);
        let overtaken = wake
            .wait_for(|next| next.catalog != catalog || next.restart != restart || !next.online);
        let found = tokio::select! {
            found = self.climb(&client, ssh) => found,
            _ = overtaken => Upgrade::Overtaken,
        };
        if self.status.switching.is_some() && !matches!(found, Upgrade::Ready(_)) {
            self.show_switching(None).await;
        }
        Ok(found)
    }

    async fn climb(&mut self, client: &Http, ssh: bool) -> Upgrade {
        let saved = self.entry.clone();
        let better: Vec<_> = saved
            .routes
            .iter()
            .take_while(|better| better.id != self.route.id)
            .filter(|better| ssh || better.network != RouteNetwork::Ssh)
            .filter(|better| saved.open_for(better))
            .collect();
        let mut checks: FuturesOrdered<_> = better
            .iter()
            .map(|better| {
                let limit = if better.network == RouteNetwork::Ssh {
                    BETTER_SSH_TIMEOUT
                } else {
                    BETTER_ROUTE_TIMEOUT
                };
                bounded(reach_route(client, &saved, better, true, false), limit)
            })
            .collect();
        let catchup = Catchup {
            base: self.base,
            threads: Vec::new(),
        };
        let mut found = Upgrade::Unneeded;
        for route in better {
            if route.network == RouteNetwork::Ssh {
                self.show_switching(Some(&route.id)).await;
            }
            let Some(reached) = checks.next().await else {
                break;
            };
            let mut hop = Hop::Discovery;
            let opened = match reached {
                Ok(reached) if reached.descriptor.environment_id == saved.id => {
                    self.show_switching(Some(&route.id)).await;
                    open_route(client, self.entry, &mut hop, reached, &catchup).await
                }
                Ok(_) => Err(Failure::IdentityMismatch),
                Err(failure) => Err(failure),
            };
            let failure = match opened {
                Ok(lease) => return Upgrade::Ready(Box::new(lease)),
                Err(failure) => failure,
            };
            if hop != Hop::Discovery {
                found = Upgrade::Refused;
            } else if matches!(found, Upgrade::Unneeded) {
                found = Upgrade::Unreachable;
            }
            let failure = Some(failure);
            let outcome = RouteOutcome { hop, failure };
            self.status.outcomes.insert(route.id.clone(), outcome);
        }
        found
    }

    async fn show_switching(&mut self, route: Option<&str>) {
        self.status.switching = route.map(str::to_owned);
        let update = Update::Remote(self.status.clone());
        if self.updates.send(update).await.is_err() {
            journal::note(
                &self.entry.id,
                format_args!("nobody follows the change of route"),
            );
        }
    }

    async fn persist(&mut self) -> Result<Option<Duration>, Failure> {
        let catalog = self.wake.borrow().catalog;
        let (entry, persisted) = (&mut *self.entry, &mut *self.persisted);
        if catalog != *self.catalog {
            let current = reread(entry, persisted).await?;
            *self.catalog = catalog;
            self.status.follow(entry);
            return Ok(current.then_some(Duration::ZERO));
        }
        let dirty = entry.routes != persisted.routes
            || entry.label != persisted.label
            || entry.ssh_targets != persisted.ssh_targets
            || entry.server_version != persisted.server_version
            || entry.revision != persisted.revision;
        if !dirty {
            return Ok(Some(PROBE_INTERVAL));
        }
        let mut candidate = entry.clone();
        match catalog::persist(Some(persisted), &mut candidate).await {
            Ok(true) => {
                *persisted = candidate.clone();
                *entry = candidate;
                self.status.follow(entry);
                let update = Update::Remote(self.status.clone());
                if self.updates.send(update).await.is_err() {
                    return Ok(None);
                }
            }
            Ok(false) => {
                if !reread(entry, persisted).await? {
                    return Ok(None);
                }
                self.status.follow(entry);
            }
            Err(_) => return Ok(Some(Duration::from_secs(1))),
        }
        Ok(Some(PROBE_INTERVAL))
    }

    async fn trigger(&mut self, wait: Duration, restarts: &mut u64) -> Option<Duration> {
        tokio::select! {
            () = self.descriptor_changed.notified() => Some(IDLE_LIMIT),
            () = self.handle.slow_request() => {
                journal::note(
                    &self.entry.id,
                    format_args!("checking inactive connection during interactive request"),
                );
                Some(SLOW_LIMIT)
            }
            () = delay(wait) => Some(IDLE_LIMIT),
            woken = self.wake.changed() => {
                woken.ok()?;
                Some(self.woken(restarts))
            }
        }
    }

    fn patience(&self, limit: Duration) -> Duration {
        if self.entry.routes.len() > 1 {
            limit.min(SPARE_LIMIT)
        } else {
            limit
        }
    }

    fn woken(&self, restarts: &mut u64) -> Duration {
        let seen = self.wake.borrow().restart;
        if std::mem::replace(restarts, seen) == seen {
            WAKE_LIMIT
        } else {
            RESUME_LIMIT
        }
    }

    async fn check_owner(&self) -> Result<(), Failure> {
        let credential = self.entry.credential_for(self.route);
        if let Some(transport) = credential.and_then(|c| c.connect.as_ref()) {
            connect::owner(transport).await?;
        }
        Ok(())
    }

    async fn learn(&mut self, desc: Descriptor) -> Result<bool, Failure> {
        if desc.environment_id != self.entry.id {
            return Err(Failure::IdentityMismatch);
        }
        learn(self.entry, &desc, self.route);
        connected(self.status, self.entry, self.route);
        let update = Update::Remote(self.status.clone());
        Ok(self.updates.send(update).await.is_ok())
    }

    async fn settle<C: Future<Output = Result<Descriptor, Failure>>>(
        &mut self,
        probe: &mut Probe,
        restarts: &mut u64,
        describe: &impl Fn(Route) -> C,
    ) -> Result<Settled, Failure> {
        let checking = Fuse::terminated();
        let tick = delay(TICK);
        let housekeeping = delay(HOUSEKEEPING);
        tokio::pin!(checking, tick, housekeeping);
        loop {
            let verdict = tokio::select! {
                biased;
                answer = &mut probe.reply => return self.answered(answer, describe).await,
                end = Probe::framed(&mut probe.framed) => {
                    probe.end = end;
                    continue;
                }
                woken = self.wake.changed() => {
                    if woken.is_err() {
                        return Ok(Settled::Closed);
                    }
                    let limit = self.woken(restarts);
                    probe.vigil.tighten(self.patience(limit));
                    continue;
                }
                () = self.handle.slow_request() => {
                    probe.vigil.tighten(self.patience(SLOW_LIMIT));
                    continue;
                }
                checked = &mut checking => probe.vigil.route_answered(self.same_host(checked)),
                () = &mut tick => {
                    tick.set(delay(TICK));
                    let reading = Reading { signs: self.pulse.signs(), end: probe.end };
                    probe.vigil.observe(TICK, reading)
                }
                () = &mut housekeeping => return Ok(Settled::Outstanding),
            };
            match verdict {
                Verdict::Alive | Verdict::Waiting => (),
                Verdict::CheckRoute => {
                    let Reading { signs, end } = probe.vigil.last;
                    journal::note(
                        &self.entry.id,
                        format_args!(
                            "checking route of a congested connection sent={} confirmed={} probe={end:?}",
                            signs.sent, signs.confirmed
                        ),
                    );
                    checking.set(describe(self.route.clone()).fuse());
                }
                Verdict::Dead => return Ok(Settled::Dead),
            }
        }
    }

    fn same_host(&self, checked: Result<Descriptor, Failure>) -> Result<(), Failure> {
        if checked?.environment_id == self.entry.id {
            Ok(())
        } else {
            Err(Failure::IdentityMismatch)
        }
    }

    async fn answered<C: Future<Output = Result<Descriptor, Failure>>>(
        &self,
        answer: Result<Result<serde_json::Value, RpcError>, oneshot::error::RecvError>,
        describe: &impl Fn(Route) -> C,
    ) -> Result<Settled, Failure> {
        let described = match answer {
            Ok(Ok(value)) => serde_json::from_value(value).map_err(|_| Failure::InvalidResponse),
            Ok(Err(error)) if error.code == ErrorCode::UnknownOp => {
                describe(self.route.clone()).await
            }
            Ok(Err(_)) | Err(_) => return Ok(Settled::Answered),
        };
        match described {
            Ok(desc) => Ok(Settled::Described(Box::new(desc))),
            Err(Failure::IdentityMismatch) => Err(Failure::IdentityMismatch),
            Err(_) => Ok(Settled::Answered),
        }
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::attachment::{Attachment, AttachmentKind};
    use s1_protocol::ids::ThreadId;
    use s1_protocol::ops::{
        AttachmentUpload, AttachmentUploadParams, ThreadUpdate, ThreadUpdateParams,
    };
    use s1_protocol::rpc::{EventFrame, Op, Response, ServerMessage, StreamId};
    use s1_transport::testing::{Link, Passage};
    use tokio::io::{duplex, split};
    use tokio::time::{Instant, sleep_until};

    use super::super::super::session::{Wire, remote_channel};
    use super::*;

    const ENVIRONMENT: &str = "fae55131-29bc-4927-b737-fff6dd256c77";
    const SEND_BUFFER: usize = 256 * 1024;
    const MIB: usize = 1024 * 1024;
    const MBIT: u64 = 125_000;

    #[derive(Clone, Copy, Debug)]
    enum Fault {
        Frozen,
        Muted,
        Swallowing,
        Deaf,
    }

    #[derive(Clone)]
    struct Passages {
        up: watch::Sender<Passage>,
        down: watch::Sender<Passage>,
    }

    impl Passages {
        fn strike(&self, fault: Fault) {
            self.up.send_replace(match fault {
                Fault::Frozen | Fault::Deaf => Passage::Stopped,
                Fault::Muted => Passage::Open,
                Fault::Swallowing => Passage::Dropping,
            });
            self.down.send_replace(match fault {
                Fault::Deaf => Passage::Open,
                Fault::Frozen | Fault::Muted | Fault::Swallowing => Passage::Dropping,
            });
        }
    }

    struct Rig {
        wire: Wire,
        inbox: SessionInbox,
        handle: SessionHandle,
        passages: Passages,
        events: mpsc::UnboundedSender<ServerMessage>,
        wake: watch::Sender<Wake>,
        status: watch::Sender<Status>,
        reachable: Result<(), Failure>,
        checks: Option<mpsc::UnboundedSender<oneshot::Sender<Result<(), Failure>>>>,
        spare: bool,
    }

    fn described() -> Descriptor {
        serde_json::from_value(serde_json::json!({
            "environmentId": ENVIRONMENT, "label": "Host",
            "protocolVersion": PROTOCOL_VERSION, "directEndpoints": []
        }))
        .unwrap()
    }

    fn answer(request: &Request) -> serde_json::Value {
        match request.op.as_str() {
            EnvironmentDescribe::NAME => serde_json::to_value(described()).unwrap(),
            AttachmentUpload::NAME => serde_json::to_value(Attachment {
                kind: AttachmentKind::File,
                id: "att_stored".into(),
                name: "notes.txt".into(),
                mime_type: "text/plain".into(),
                size_bytes: 1,
                source: None,
            })
            .unwrap(),
            ThreadUpdate::NAME => serde_json::json!({
                "thread_id": request.params["thread_id"], "project_id": "prj_1", "title": "Chat",
                "agent_id": "fake", "permission_mode": "full-access", "status": "idle",
                "last_seq": 0, "created_at": 0, "updated_at": 0
            }),
            other => panic!("unexpected request {other}"),
        }
    }

    fn rig(bytes_per_second: u64) -> Rig {
        let (near, modem) = duplex(SEND_BUFFER);
        let (port, far) = duplex(SEND_BUFFER);
        let (from_client, to_client) = split(modem);
        let (from_host, to_host) = split(port);
        let passages = Passages {
            up: watch::Sender::new(Passage::Open),
            down: watch::Sender::new(Passage::Open),
        };
        let link = |passage: &watch::Sender<Passage>| Link {
            passage: passage.subscribe(),
            ..Link::open(bytes_per_second, Duration::ZERO)
        };
        tokio::spawn(link(&passages.up).carry(from_client, to_host));
        tokio::spawn(link(&passages.down).carry(from_host, to_client));
        let (mut writer, mut reader) = Connection::new(far).split();
        let (events, mut outgoing) = mpsc::unbounded_channel::<ServerMessage>();
        let replies = events.clone();
        tokio::spawn(async move {
            while let Ok(Some(request)) = reader.recv_json::<Request>().await {
                let result = answer(&request);
                let reply = serde_json::from_value::<Response>(
                    serde_json::json!({ "id": request.id, "ok": true, "result": result }),
                );
                replies
                    .send(ServerMessage::Response(reply.unwrap()))
                    .unwrap();
            }
        });
        tokio::spawn(async move {
            while let Some(message) = outgoing.recv().await {
                if writer.send_json(&message).await.is_err() {
                    return;
                }
            }
        });
        let (handle, inbox) = remote_channel();
        let mut wire = Wire::new(Connection::new(near));
        wire.initial = Initial::Snapshot(
            Box::new(
                serde_json::from_value(serde_json::json!({
                    "env_seq": 0, "projects": [], "threads": [], "permissions": [], "agents": []
                }))
                .unwrap(),
            ),
            None,
        );
        inbox.attach(&mut wire);
        Rig {
            wire,
            inbox,
            handle,
            passages,
            events,
            wake: watch::channel(Wake::default()).0,
            status: watch::channel(paired().status()).0,
            reachable: Ok(()),
            checks: None,
            spare: false,
        }
    }

    impl Rig {
        fn stir(&self) {
            let frame = EventFrame {
                stream: StreamId::Env,
                seq: 1,
                event: serde_json::json!({ "type": "agent_changed" }),
            };
            self.events.send(ServerMessage::Event(frame)).unwrap();
        }

        async fn until<T>(&mut self, work: impl Future<Output = T>) -> Result<T, Failure> {
            let home = tempfile::tempdir().unwrap();
            let mut entry = paired();
            if self.spare {
                let mut spare = entry.routes[0].clone();
                spare.id = "https://spare.invalid".into();
                spare.origin.clone_from(&spare.id);
                entry.routes.push(spare);
            }
            let mut persisted = entry.clone();
            let mut status = entry.status();
            let route = entry.routes[0].clone();
            let (updates, mut seen) = mpsc::channel(64);
            let mut wake = self.wake.subscribe();
            let mut watched = Watched::new();
            let (reachable, checks) = (self.reachable, self.checks.clone());
            let monitor = Monitor {
                base: &Base::default(),
                handle: self.inbox.probe_handle().unwrap(),
                descriptor_changed: self.wire.descriptor_changed.clone(),
                pulse: self.wire.pulse.clone(),
                wake: &mut wake,
                catalog: &mut 0,
                entry: &mut entry,
                persisted: &mut persisted,
                route: &route,
                outrun: false,
                status: &mut status,
                updates: &updates,
            };
            let running = async {
                tokio::select! {
                    biased;
                    _ = self.wire.serve(&mut self.inbox, &updates, &mut watched) => {
                        panic!("the connection closed by itself")
                    }
                    () = async {
                        while let Some(update) = seen.recv().await {
                            if let Update::Remote(status) = update {
                                self.status.send_replace(status);
                            }
                        }
                    } => unreachable!(),
                    lost = monitor.run(|_| {
                        let asked = checks.as_ref().map(|checks| {
                            let (answer, answered) = oneshot::channel();
                            checks.send(answer).unwrap();
                            answered
                        });
                        async move {
                            let reached = match asked {
                                Some(answered) => answered.await.unwrap(),
                                None => reachable,
                            };
                            reached.map(|()| described())
                        }
                    }) => {
                        Err(lost.err().expect("the monitor only ends on a failure"))
                    }
                    done = work => Ok(done),
                }
            };
            super::super::super::with_application_home(home.path().to_owned(), running).await
        }
    }

    fn paired() -> Saved {
        serde_json::from_value(serde_json::json!({
            "id": ENVIRONMENT, "label": "Host", "paired_origin": "https://host.invalid",
            "token": "unit",
            "routes": [{ "id": "https://host.invalid", "origin": "https://host.invalid", "network": "public" }]
        }))
        .unwrap()
    }

    async fn online(handle: &SessionHandle) {
        while handle.ask::<EnvironmentDescribe>(&Empty {}).is_err() {
            tokio::task::yield_now().await;
        }
    }

    fn file(bytes: usize) -> AttachmentUploadParams {
        AttachmentUploadParams {
            name: "notes.txt".into(),
            mime_type: "text/plain".into(),
            data_base64: "A".repeat(bytes.div_ceil(3) * 4),
        }
    }

    fn pin() -> ThreadUpdateParams {
        ThreadUpdateParams {
            pinned: Some(true),
            ..ThreadUpdateParams::new(ThreadId::from_raw("thr_1"))
        }
    }

    #[derive(Clone, Copy)]
    struct Transfer {
        name: &'static str,
        size: usize,
        rate: u64,
        pinned: bool,
        stirred: &'static [u64],
        woken: bool,
    }

    const QUIET: Transfer = Transfer {
        name: "",
        size: 10 * MIB,
        rate: 2 * MBIT,
        pinned: true,
        stirred: &[],
        woken: false,
    };

    #[tokio::test(start_paused = true)]
    async fn a_live_connection_learns_a_route_saved_by_someone_else_and_checks_it_on_request() {
        let mut rig = rig(MBIT);
        let (asked, mut checks) = mpsc::unbounded_channel();
        rig.checks = Some(asked);
        let (handle, wake) = (rig.handle.clone(), rig.wake.clone());
        let mut status = rig.status.subscribe();
        let relay = "https://relay.invalid";
        rig.until(async move {
            online(&handle).await;
            let mut saved = paired();
            saved.routes.push(Route {
                connect: true,
                credential_origin: Some(relay.into()),
                id: relay.into(),
                origin: relay.into(),
                ..saved.routes[0].clone()
            });
            let credential = saved.credential.clone();
            saved.alternates.insert(relay.into(), credential);
            assert!(catalog::save(None, &mut saved, Some(0)).await.unwrap());
            wake.send_modify(Wake::reread);
            let learned = status
                .wait_for(|seen| seen.routes.len() == 2)
                .await
                .unwrap();
            assert_eq!(learned.routes[1].id, relay);
            drop(learned);
            wake.send_modify(Wake::survey);
            let answer = checks.recv().await.unwrap();
            answer.send(Err(Failure::Refused)).unwrap();
            let checked = status.wait_for(|seen| seen.outcomes.contains_key(relay));
            let outcomes = checked.await.unwrap().outcomes.clone();
            assert_eq!(outcomes.len(), 1);
            assert_eq!(outcomes[relay].failure, Some(Failure::Refused));

            wake.send_modify(Wake::survey);
            let answer = checks.recv().await.unwrap();
            saved.routes.pop();
            let before = Some(saved.revision);
            assert!(catalog::save(before, &mut saved, Some(0)).await.unwrap());
            wake.send_modify(Wake::reread);
            answer.send(Ok(())).unwrap();
            while status.borrow_and_update().routes.len() == 2 {
                assert_eq!(status.borrow().outcomes, outcomes);
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_moving_upload_is_never_taken_for_a_dead_connection() {
        for case in [
            Transfer {
                name: "small after a turn",
                size: 3 * MIB,
                rate: MBIT,
                stirred: &[1, 2, 3],
                ..QUIET
            },
            Transfer {
                name: "small and quiet",
                size: 3 * MIB,
                rate: MBIT,
                ..QUIET
            },
            Transfer {
                name: "large and quiet",
                ..QUIET
            },
            Transfer {
                name: "large without another request",
                pinned: false,
                ..QUIET
            },
            Transfer {
                name: "large after a turn",
                stirred: &[1, 2, 3],
                ..QUIET
            },
            Transfer {
                name: "large with updates",
                stirred: &[6, 25, 45],
                ..QUIET
            },
            Transfer {
                name: "large across a wake",
                woken: true,
                ..QUIET
            },
            Transfer {
                name: "longer than the reply limit",
                rate: MBIT,
                ..QUIET
            },
            Transfer {
                name: "barely moving",
                size: 3 * MIB,
                rate: MBIT / 4,
                woken: true,
                ..QUIET
            },
        ] {
            let mut rig = rig(case.rate);
            let handle = rig.handle.clone();
            let events = rig.events.clone();
            let wake = rig.wake.clone();
            let started = Instant::now();
            let work = async {
                online(&handle).await;
                let file = file(case.size);
                let upload = handle.request::<AttachmentUpload>(&file);
                let touch = async {
                    sleep_until(started + Duration::from_millis(240)).await;
                    if case.woken {
                        wake.send_modify(Wake::restart);
                    }
                    if case.pinned {
                        handle.request::<ThreadUpdate>(&pin()).await.map(drop)
                    } else {
                        Ok(())
                    }
                };
                let stir = async {
                    for second in case.stirred {
                        sleep_until(started + Duration::from_secs(*second)).await;
                        let frame = EventFrame {
                            stream: StreamId::Env,
                            seq: *second,
                            event: serde_json::json!({ "type": "agent_changed" }),
                        };
                        events.send(ServerMessage::Event(frame)).unwrap();
                    }
                };
                let (upload, touch, ()) = tokio::join!(upload, touch, stir);
                (upload.map(drop), touch)
            };
            let outcome = rig.until(work).await;
            let (upload, touch) = outcome.unwrap_or_else(|failure| {
                panic!(
                    "{}: cut off after {:?}: {failure}",
                    case.name,
                    started.elapsed()
                )
            });
            upload.unwrap_or_else(|error| panic!("{}: upload {error:?}", case.name));
            touch.unwrap_or_else(|error| panic!("{}: pin {error:?}", case.name));
            let expected = case.size as f64 * 4.0 / 3.0 / case.rate as f64;
            let took = started.elapsed().as_secs_f64();
            assert!(took < expected + 3.0, "{}: {took} > {expected}", case.name);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_connection_is_found_within_a_fixed_limit() {
        let idle = PROBE_INTERVAL + IDLE_LIMIT;
        let drained = idle + LONGEST_DRAIN;
        for (name, size, fault, limit) in [
            ("idle and frozen", 0, Fault::Frozen, idle),
            ("idle and one-way", 0, Fault::Muted, idle),
            ("idle and swallowing", 0, Fault::Swallowing, idle),
            ("uploading and frozen", 10 * MIB, Fault::Frozen, idle),
            (
                "uploading and swallowing",
                10 * MIB,
                Fault::Swallowing,
                drained,
            ),
        ] {
            let mut rig = rig(2 * MBIT);
            let handle = rig.handle.clone();
            let passages = rig.passages.clone();
            let failed = std::cell::Cell::new(None);
            let work = async {
                online(&handle).await;
                let upload = async {
                    if size > 0 {
                        let _lost = handle.request::<AttachmentUpload>(&file(size)).await;
                    }
                    std::future::pending::<()>().await
                };
                let breaking = async {
                    sleep_until(Instant::now() + Duration::from_secs(5)).await;
                    passages.strike(fault);
                    failed.set(Some(Instant::now()));
                    std::future::pending::<()>().await
                };
                tokio::join!(upload, breaking)
            };
            let outcome = rig.until(work).await;
            assert_eq!(outcome.err(), Some(Failure::Timeout), "{name}");
            let took = failed.get().unwrap().elapsed();
            assert!(took <= limit + Duration::from_secs(5), "{name}: {took:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_that_talks_but_no_longer_listens_is_given_up_within_a_fixed_limit() {
        for (name, size, limit) in [
            ("idle", 0, PROBE_INTERVAL + UNHEEDED_LIMIT),
            ("uploading", 10 * MIB, PROBE_INTERVAL + STUCK_LIMIT),
        ] {
            let mut rig = rig(2 * MBIT);
            let handle = rig.handle.clone();
            let passages = rig.passages.clone();
            let events = rig.events.clone();
            let failed = std::cell::Cell::new(None);
            let work = async {
                online(&handle).await;
                let upload = async {
                    if size > 0 {
                        let _lost = handle.request::<AttachmentUpload>(&file(size)).await;
                    }
                    std::future::pending::<()>().await
                };
                let talking = async {
                    for seq in 1..=u64::MAX {
                        delay(Duration::from_secs(2)).await;
                        if seq == 3 {
                            passages.strike(Fault::Deaf);
                            failed.set(Some(Instant::now()));
                        }
                        let frame = EventFrame {
                            stream: StreamId::Env,
                            seq,
                            event: serde_json::json!({ "type": "agent_changed" }),
                        };
                        events.send(ServerMessage::Event(frame)).unwrap();
                    }
                };
                tokio::join!(upload, talking)
            };
            let bounded = tokio::time::timeout(Duration::from_secs(3600), rig.until(work)).await;
            let outcome = bounded.unwrap_or_else(|_| panic!("{name}: never given up"));
            assert_eq!(outcome.err(), Some(Failure::Timeout), "{name}");
            let took = failed.get().unwrap().elapsed();
            assert!(took <= limit + Duration::from_secs(5), "{name}: {took:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_one_way_upload_ends_once_everything_sent_stays_unanswered() {
        let mut rig = rig(2 * MBIT);
        let handle = rig.handle.clone();
        rig.passages.strike(Fault::Muted);
        let started = Instant::now();
        let work = async {
            online(&handle).await;
            handle
                .request::<AttachmentUpload>(&file(3 * MIB))
                .await
                .map(drop)
        };
        assert_eq!(rig.until(work).await.err(), Some(Failure::Timeout));
        let sending = Duration::from_secs(17);
        assert!(started.elapsed() > sending);
        assert!(started.elapsed() < sending + PROBE_INTERVAL + IDLE_LIMIT + LONGEST_DRAIN);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_in_one_long_frame_counts_as_life_for_a_limited_time() {
        let longest = Duration::from_secs(180);
        for (name, rate, outcome) in [
            ("slow", MBIT, Ok(())),
            ("endless", MBIT / 8, Err(Failure::Timeout)),
        ] {
            let mut rig = rig(rate);
            let handle = rig.handle.clone();
            let events = rig.events.clone();
            let started = Instant::now();
            let work = async {
                online(&handle).await;
                let frame = EventFrame {
                    stream: StreamId::Env,
                    seq: 1,
                    event: serde_json::json!({ "text": "A".repeat(10 * MIB) }),
                };
                events.send(ServerMessage::Event(frame)).unwrap();
                let behind = handle.ask::<EnvironmentDescribe>(&Empty {}).unwrap();
                behind.reply.await.unwrap().unwrap();
            };
            assert_eq!(rig.until(work).await, outcome, "{name}");
            let took = started.elapsed();
            let sending = Duration::from_secs_f64((10 * MIB) as f64 / rate as f64);
            if outcome.is_ok() {
                assert!(took > sending && took < longest, "{name}: {took:?}");
            } else {
                let found = longest + PROBE_INTERVAL + IDLE_LIMIT + SLOW_LIMIT;
                assert!(took > longest && took < found, "{name}: {took:?}");
                assert!(found < sending);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_wake_or_a_waiting_request_shortens_the_wait_on_a_dead_connection() {
        let noticed = Duration::from_secs(6);
        for (name, limit, woken, spare) in [
            ("resume", RESUME_LIMIT, true, false),
            ("waiting request", SLOW_LIMIT + noticed, false, false),
            ("with another route", SPARE_LIMIT + noticed, false, true),
        ] {
            let mut rig = rig(2 * MBIT);
            rig.spare = spare;
            let handle = rig.handle.clone();
            rig.passages.strike(Fault::Frozen);
            let wake = rig.wake.clone();
            let started = Instant::now();
            let work = async {
                online(&handle).await;
                if woken {
                    wake.send_modify(Wake::restart);
                    std::future::pending().await
                } else {
                    handle.request::<ThreadUpdate>(&pin()).await.map(drop)
                }
            };
            assert_eq!(
                rig.until(work).await.err(),
                Some(Failure::Timeout),
                "{name}"
            );
            let took = started.elapsed();
            assert!(took <= limit + Duration::from_secs(2), "{name}: {took:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_one_probe_waits_behind_a_backlog() {
        let mut rig = rig(MBIT);
        rig.stir();
        let handle = rig.handle.clone();
        let pulse = rig.wire.pulse.clone();
        let work = async {
            online(&handle).await;
            let before = pulse.signs().sent;
            handle
                .request::<AttachmentUpload>(&file(10 * MIB))
                .await
                .unwrap();
            pulse.signs().sent - before - (10 * MIB as u64).div_ceil(3) * 4
        };
        let extra = rig.until(work).await.unwrap();
        assert!(extra < 600, "{extra} bytes of probes and framing");
    }

    fn reading(heard: u64, sent: u64, confirmed: u64, end: Option<u64>) -> Reading {
        Reading {
            signs: Signs {
                heard,
                sent,
                confirmed,
            },
            end,
        }
    }

    #[test]
    fn a_route_check_decides_only_when_the_connection_gives_no_sign() {
        let mut moving = Vigil::new(IDLE_LIMIT, Signs::default());
        let mut sent = 0;
        let mut checks = 0;
        for _ in 0..65 {
            sent += 1000;
            match moving.observe(TICK, reading(0, sent, 0, None)) {
                Verdict::CheckRoute => checks += 1,
                Verdict::Waiting => (),
                verdict @ (Verdict::Alive | Verdict::Dead) => panic!("{verdict:?}"),
            }
        }
        assert_eq!(checks, 2);
        assert_eq!(
            moving.route_answered(Err(Failure::Timeout)),
            Verdict::Waiting
        );
        assert_eq!(moving.route_answered(Err(Failure::Dns)), Verdict::Waiting);
        assert_eq!(moving.route_answered(Ok(())), Verdict::Waiting);
        assert_eq!(moving.route_answered(Err(Failure::Dns)), Verdict::Waiting);
        assert_eq!(moving.route_answered(Err(Failure::Refused)), Verdict::Dead);

        let mut silent = Vigil::new(IDLE_LIMIT, Signs::default());
        let written = reading(0, 4 * MIB as u64, 0, Some(4 * MIB as u64));
        let mut seconds = 0;
        while silent.observe(TICK, written) != Verdict::CheckRoute {
            seconds += 1;
        }
        assert_eq!(seconds, IDLE_LIMIT.as_secs());
        assert_eq!(
            silent.route_answered(Err(Failure::Timeout)),
            Verdict::Waiting
        );
        assert_eq!(silent.route_answered(Err(Failure::Refused)), Verdict::Dead);
    }

    #[test]
    fn being_heard_is_believed_only_while_requests_get_through() {
        fn patience(reading: impl Fn(u64) -> Reading) -> u64 {
            let mut vigil = Vigil::new(IDLE_LIMIT, Signs::default());
            (0..3600)
                .find(|second| vigil.observe(TICK, reading(*second + 1)) == Verdict::Dead)
                .unwrap_or(u64::MAX)
        }
        let (stuck, unheeded) = (STUCK_LIMIT.as_secs(), UNHEEDED_LIMIT.as_secs());
        let end = Some(100);
        assert_eq!(patience(|at| reading(at, 50, 0, end)), stuck);
        assert_eq!(
            patience(|at| reading(at, 50 + at / 40, 0, Some(MIB as u64))),
            u64::MAX
        );
        assert_eq!(patience(|at| reading(at, 100, 0, end)), unheeded);
        assert_eq!(patience(|at| reading(at, 100 + at, 0, end)), unheeded);
        assert_eq!(patience(|at| reading(at, 100, at / 170, end)), u64::MAX);
    }

    #[test]
    fn anything_heard_starts_the_wait_again() {
        let mut vigil = Vigil::new(IDLE_LIMIT, Signs::default());
        let end = Some(100);
        for _ in 0..IDLE_LIMIT.as_secs() {
            assert_eq!(
                vigil.observe(TICK, reading(0, 100, 100, end)),
                Verdict::Waiting
            );
        }
        assert_eq!(
            vigil.observe(TICK, reading(1, 100, 100, end)),
            Verdict::Alive
        );
        for _ in 1..IDLE_LIMIT.as_secs() {
            assert_eq!(
                vigil.observe(TICK, reading(1, 100, 100, end)),
                Verdict::Waiting
            );
        }
        assert_eq!(
            vigil.observe(TICK, reading(1, 100, 100, end)),
            Verdict::Dead
        );
    }
}
