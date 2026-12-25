use super::*;
use std::time::Duration;

const FOCUS_WINDOW_MS: i64 = 30_000;

#[derive(Default)]
struct Checks {
    active: bool,
    requested: bool,
    focused: bool,
    timer: bool,
    until: i64,
}

#[derive(Clone, Copy)]
enum Event {
    Refresh,
    Focus,
    Timer,
    Done,
}

#[derive(PartialEq, Eq, Debug)]
enum Next {
    Run,
    Wait(Duration),
    Idle,
}

impl Checks {
    fn next(&mut self, event: Event, now: i64) -> Next {
        match event {
            Event::Refresh => self.requested = true,
            Event::Focus => self.focused = true,
            Event::Timer => self.timer = false,
            Event::Done => {
                self.active = false;
                self.until = now.saturating_add(FOCUS_WINDOW_MS);
            }
        }
        if self.active || !(self.requested || self.focused) {
            return Next::Idle;
        }
        let pause = self.until.saturating_sub(now).clamp(0, FOCUS_WINDOW_MS);
        if !self.requested && pause > 0 {
            if self.timer {
                return Next::Idle;
            }
            self.timer = true;
            self.until = now.saturating_add(pause);
            return Next::Wait(Duration::from_millis(pause as u64));
        }
        self.requested = false;
        self.focused = false;
        self.active = true;
        Next::Run
    }
}

#[derive(Default)]
struct Departures {
    listings: u64,
    leaving: std::collections::HashMap<String, Option<u64>>,
}

impl Departures {
    fn listing(&mut self) -> u64 {
        self.listings += 1;
        self.listings
    }

    fn begin(&mut self, id: &str) {
        self.leaving.insert(id.into(), None);
    }

    fn end(&mut self, id: &str, left: bool) {
        if left {
            self.leaving.insert(id.into(), Some(self.listings));
        } else {
            self.leaving.remove(id);
        }
    }

    fn stays(&self, id: &str, listing: u64) -> bool {
        self.leaving
            .get(id)
            .is_none_or(|left| left.is_some_and(|last| listing > last))
    }
}

thread_local! {
    static CHECKS: RefCell<Checks> = RefCell::default();
    static DEPARTURES: RefCell<Departures> = RefCell::default();
}

pub(super) fn leaving(id: &str) {
    DEPARTURES.with_borrow_mut(|departures| departures.begin(id));
}

pub(super) fn left(id: &str, done: bool) {
    DEPARTURES.with_borrow_mut(|departures| departures.end(id, done));
}

pub(crate) fn refresh() {
    schedule(Event::Refresh);
}

pub(crate) fn focus() {
    schedule(Event::Focus);
}

fn schedule(event: Event) {
    if !crate::state::STATE.with_borrow(|s| s.discovery_ready) {
        return;
    }
    let now = nsh_core::time::unix_ms() as i64;
    match CHECKS.with_borrow_mut(|checks| checks.next(event, now)) {
        Next::Idle => (),
        Next::Run => {
            crate::background::run(async {
                if remote::network_available() {
                    let result = list(true).await;
                    if let Some(error) = result.error
                        && error != FailureCode::ConnectSignedOut
                    {
                        eprintln!("Connect discovery failed: {error:?}");
                    }
                }
                schedule(Event::Done);
            });
        }
        Next::Wait(delay) => {
            crate::background::run(async move {
                nsh_core::element::timer(delay).await;
                schedule(Event::Timer);
            });
        }
    }
}

async fn reconcile() {
    if let Some(error) = remote::reconcile(true).await.code {
        eprintln!("Connect reconcile failed: {error:?}");
    }
}

async fn adopt(mut listing: Discovery, primary: Option<String>) {
    use s1_client_core::net::remote::DiscoveryUpdate;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let probe = perform(async move {
        listing
            .adopt_when_ready(primary.as_deref(), |update| {
                let _ = tx.send(update);
            })
            .await
    });
    let apply = async {
        while let Some(update) = rx.recv().await {
            match update {
                DiscoveryUpdate::Saved => reconcile().await,
                DiscoveryUpdate::Online {
                    environment_id,
                    revision,
                } => remote::discovered_online(&environment_id, revision),
            }
        }
    };
    let (result, ()) = futures::future::join(probe, apply).await;
    if let Err(error) = result
        && error != Failure::Authentication
    {
        eprintln!("Connect adoption failed: {error:?}");
    }
    reconcile().await;
}

pub(super) async fn list(background: bool) -> ConnectListView {
    let primary = match crate::state::primary_id() {
        Ok(primary) => primary,
        Err(code) => return ConnectListView::failed(code.into()),
    };
    let pending_primary = crate::state::STATE
        .with_borrow(|s| !s.discovery_ready || (s.primary_expected && primary.is_none()));
    let request = DEPARTURES.with_borrow_mut(Departures::listing);
    let result = perform(async { Storage::local()?.active().await?.listing().await }).await;
    let mut listing = match result {
        Ok(listing) => listing,
        Err(error) => return ConnectListView::failed(account_code(error).into()),
    };
    DEPARTURES.with_borrow(|departures| {
        listing
            .environments
            .retain(|env| departures.stays(&env.environment_id, request));
    });
    let view = discovery_view(&listing, primary.as_deref());
    let update = async move {
        if pending_primary && primary.is_none() {
            reconcile().await;
        } else {
            adopt(listing, primary).await;
        }
    };
    if background {
        update.await;
    } else {
        crate::background::run(update);
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returning_to_the_window_coalesces_and_a_network_wake_runs_immediately() {
        let mut checks = Checks::default();
        assert_eq!(checks.next(Event::Refresh, 1), Next::Run);
        assert_eq!(checks.next(Event::Focus, 2), Next::Idle);
        assert_eq!(
            checks.next(Event::Done, 10),
            Next::Wait(Duration::from_secs(30))
        );
        assert_eq!(checks.next(Event::Focus, 13), Next::Idle);
        assert_eq!(checks.next(Event::Refresh, 14), Next::Run);
        assert_eq!(checks.next(Event::Refresh, 15), Next::Idle);
        assert_eq!(checks.next(Event::Refresh, 16), Next::Idle);
        assert_eq!(checks.next(Event::Done, 20), Next::Run);
        assert_eq!(checks.next(Event::Done, 30), Next::Idle);
        assert_eq!(checks.next(Event::Timer, 30010), Next::Idle);
        assert_eq!(
            checks.next(Event::Focus, 30011),
            Next::Wait(Duration::from_millis(19))
        );
        assert_eq!(checks.next(Event::Focus, 30029), Next::Idle);
        assert_eq!(checks.next(Event::Timer, 30030), Next::Run);
        assert_eq!(checks.next(Event::Done, 30031), Next::Idle);
    }

    #[test]
    fn a_listing_asked_for_before_a_machine_left_does_not_bring_it_back() {
        let mut departures = Departures::default();
        let before = departures.listing();
        assert!(departures.stays("server", before));
        departures.begin("server");
        let during = departures.listing();
        assert!(!departures.stays("server", before));
        assert!(!departures.stays("server", during));
        assert!(departures.stays("other", during));
        departures.end("server", true);
        assert!(!departures.stays("server", during));
        let after = departures.listing();
        assert!(departures.stays("server", after));

        departures.begin("server");
        departures.end("server", false);
        assert!(departures.stays("server", during));
    }

    #[test]
    fn a_clock_change_does_not_block_focus_checks_past_the_cooldown() {
        let mut checks = Checks::default();
        assert_eq!(checks.next(Event::Focus, 100000), Next::Run);
        assert_eq!(checks.next(Event::Done, 100500), Next::Idle);
        assert_eq!(
            checks.next(Event::Focus, 1),
            Next::Wait(Duration::from_secs(30))
        );
        assert_eq!(checks.next(Event::Timer, 30001), Next::Run);
    }
}
