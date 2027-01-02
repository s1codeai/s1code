use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use s1_protocol::model::{Capabilities, Timestamp};
use s1_protocol::workstream::card::Topic;
use s1_protocol::workstream::feed::{PostEdit, Vote, WorkstreamPost};
use s1_protocol::workstream::watch::WatchEdit;
use s1_provider::fake::FakeProvider;
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, Searched, SessionConfig,
    StartError, TextError, TextRequest,
};

use super::outside_fixture::Outside;
use super::*;
use crate::workstream::{clock, digest, findings};

const MINUTE: Timestamp = 60 * 1_000;
const DAY: Timestamp = 24 * 60 * MINUTE;
const TOPICS: [&str; 5] = ["peers", "tools", "community", "agents", "interface"];

#[derive(Clone)]
struct Counted {
    fake: Arc<FakeProvider>,
    asked: Arc<AtomicUsize>,
    online: Arc<AtomicUsize>,
    fails: Arc<AtomicBool>,
    prompts: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Counted {
    fn new() -> Self {
        Self {
            fake: Arc::new(FakeProvider::new(Duration::ZERO)),
            asked: Arc::default(),
            online: Arc::default(),
            fails: Arc::default(),
            prompts: Arc::default(),
        }
    }

    fn taken(&self) -> (usize, usize) {
        (
            self.asked.swap(0, Ordering::SeqCst),
            self.online.swap(0, Ordering::SeqCst),
        )
    }
}

impl Provider for Counted {
    fn capabilities(&self) -> Capabilities {
        self.fake.capabilities()
    }
    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        self.fake.start(config)
    }
    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        self.fake.probe(command)
    }
    fn text_model(&self) -> Option<&'static str> {
        self.fake.text_model()
    }
    fn generate(&self, request: TextRequest) -> BoxFuture<Result<Value, TextError>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.fake.generate(request)
    }
    fn goes_online(&self) -> bool {
        true
    }
    fn look_online(&self, request: TextRequest) -> BoxFuture<Result<Searched, TextError>> {
        self.online.fetch_add(1, Ordering::SeqCst);
        self.prompts.lock().unwrap().push(request.prompt.clone());
        if self.fails.load(Ordering::SeqCst) {
            return Box::pin(async { Err(TextError::new("no network")) });
        }
        self.fake.look_online(request)
    }
}

struct Site {
    topic: &'static str,
    host: String,
}

struct Days {
    o: Outside,
    model: Counted,
    sites: Vec<Site>,
}

fn rss(host: &str, entries: impl Iterator<Item = Timestamp>) -> String {
    let items: String = entries
        .map(|at| {
            let date = jiff::Timestamp::from_millisecond(at).unwrap();
            format!(
                "<entry><title>Useful news {at} of {host}</title><link href=\"https://{host}/{at}\"/><updated>{date}</updated><summary>{}</summary></entry>",
                "It is faster now. ".repeat(30)
            )
        })
        .collect();
    format!("<feed xmlns=\"http://www.w3.org/2005/Atom\">{items}</feed>")
}

impl Days {
    async fn new(sites: usize) -> Self {
        let mut all = Vec::new();
        let mut readme = "An editor.\n".to_owned();
        for topic in ["agents", "interface"] {
            let hosts: Vec<String> = (0..sites).map(|n| format!("{topic}{n}.example")).collect();
            let feeds: Vec<String> = hosts
                .iter()
                .map(|host| format!("https://{host}/feed"))
                .collect();
            readme.push_str(&format!(
                "\nFollow: {topic} | About {topic} | {topic} news | {}\n",
                feeds.join(",")
            ));
            all.extend(hosts.into_iter().map(|host| Site { topic, host }));
        }
        let model = Counted::new();
        let days = Self {
            o: Outside::with(Arc::new(model.clone()), &readme).await,
            model,
            sites: all,
        };
        for n in 0..9 {
            days.o
                .remember(&format!("Fact number {n} about the project"));
        }
        days
    }

    fn start(&self) -> Timestamp {
        self.o.now - DAY * 60 - 12 * 60 * MINUTE
    }

    fn publish(&self, day: i64) {
        let noon = self.start() + day * DAY;
        let mut pages: Vec<(String, String)> = Vec::new();
        for (n, site) in (0_i64..).zip(&self.sites) {
            let turn = (n * 5 + day) % i64::try_from(self.sites.len()).unwrap();
            let entries = (0..3).map(|back| noon - back * DAY - turn * MINUTE);
            let text = rss(&site.host, entries);
            pages.push((format!("https://{}/feed", site.host), text));
        }
        for topic in TOPICS {
            let page = format!("<title>Useful online {topic} {day}</title><p>New.</p>");
            pages.push((
                format!("https://{topic}.example/{}", clock::day_of(noon)),
                page,
            ));
        }
        let pages: Vec<(&str, &[u8])> = pages
            .iter()
            .map(|(url, body)| (url.as_str(), body.as_bytes()))
            .collect();
        self.o.engine.internet.serve(&pages);
    }

    fn read_feed(&self, day: i64) {
        let midnight = self.start() + day * DAY;
        let engine = &self.o.engine;
        engine
            .see_workstream_feed(&self.o.project, midnight)
            .unwrap();
    }

    async fn day(&self, day: i64) {
        self.publish(day);
        self.quiet_day(day).await;
    }

    async fn quiet_day(&self, day: i64) {
        let midnight = self.start() + day * DAY;
        for step in 0..24 {
            let now = midnight + step * 60 * MINUTE;
            self.o.look(now).await;
            findings::think(&self.o.engine, now).await.unwrap();
            if clock::hour_of(now) >= 3 {
                digest::nightly(&self.o.engine, &clock::day_of(now))
                    .await
                    .unwrap();
            }
            digest::sum_up(&self.o.engine, now).await.unwrap();
        }
    }

    async fn switch(&self, topic: &str, enabled: bool) {
        let edit = WatchEdit::Topic {
            topic: Topic::parse(topic).unwrap(),
            enabled,
        };
        self.o.edit(edit).await.unwrap();
    }

    fn told(&self, from: i64, days: i64) -> Vec<WorkstreamPost> {
        let start = self.start() + from * DAY;
        let mut posts = self.o.feed().posts;
        posts.retain(|post| {
            post.context.topic.is_some() && (start..start + days * DAY).contains(&post.at)
        });
        posts
    }

    fn asked_for(&self) -> Vec<String> {
        let shelf = self.o.engine.internet.shelf.lock().unwrap();
        shelf.as_ref().unwrap().asked.clone()
    }
}

fn of_topic(posts: &[WorkstreamPost], topic: &str) -> usize {
    let wanted = Topic::parse(topic);
    posts
        .iter()
        .filter(|post| post.context.topic == wanted)
        .count()
}

fn of_site(posts: &[WorkstreamPost], host: &str) -> usize {
    let wanted = Some(format!("https://{host}"));
    posts
        .iter()
        .filter(|post| post.context.site() == wanted)
        .count()
}

#[tokio::test]
async fn a_day_without_news_and_with_every_topic_off_asks_no_model() {
    let d = Days::new(2).await;
    for day in 0..2 {
        d.day(day).await;
        let (asked, online) = d.model.taken();
        assert!(asked > 0, "the model is used while topics are on");
        assert_eq!(online, 1, "day {day}");
    }
    for topic in TOPICS {
        d.switch(topic, false).await;
    }
    d.quiet_day(2).await;
    d.model.taken();
    for day in 3..5 {
        d.publish(day);
        d.quiet_day(day).await;
        assert_eq!(d.model.taken(), (0, 0), "day {day}");
        assert_eq!(d.asked_for(), Vec::<String>::new(), "day {day}");
    }
}

#[tokio::test]
async fn the_web_is_searched_once_a_day_even_when_it_fails_and_less_when_nobody_reads() {
    let d = Days::new(1).await;
    d.model.fails.store(true, Ordering::SeqCst);
    d.day(0).await;
    assert_eq!(d.model.taken().1, 1, "a failed look is not repeated");
    d.model.fails.store(false, Ordering::SeqCst);
    let mut online = Vec::new();
    for day in 1..9 {
        if day < 3 {
            d.read_feed(day);
        }
        d.day(day).await;
        online.push(d.model.taken().1);
    }
    assert_eq!(online, [1, 1, 1, 1, 1, 0, 1, 0]);
    let prompts = d.model.prompts.lock().unwrap();
    for prompt in prompts.iter() {
        for secret in [
            "s1-test",
            "demo",
            "Fact number",
            "Speed up launch",
            "list.rs",
            "An editor.",
        ] {
            assert!(!prompt.contains(secret), "{secret:?} left the machine");
        }
        assert!(prompt.contains("acme/peer") && prompt.contains("agents news"));
    }
}

#[tokio::test]
async fn five_thumbs_down_make_a_topic_rare_and_a_thumb_up_brings_more_of_a_source() {
    let d = Days::new(4).await;
    d.day(0).await;
    for topic in ["peers", "tools", "community"] {
        d.switch(topic, false).await;
    }
    for day in 1..14 {
        d.day(day).await;
    }
    let before = d.told(7, 7);
    let (topic, site) = ("interface", "agents1.example");
    let disliked: Vec<_> = before
        .iter()
        .filter(|post| of_topic(std::slice::from_ref(post), topic) == 1)
        .take(5)
        .collect();
    assert_eq!(disliked.len(), 5);
    for post in disliked {
        d.o.edit_post(
            post,
            PostEdit::Vote {
                vote: Some(Vote::Down),
            },
        )
        .await;
    }
    let liked: Vec<_> = before
        .iter()
        .filter(|post| of_site(std::slice::from_ref(post), site) == 1)
        .collect();
    assert!(!liked.is_empty());
    for post in &liked {
        d.o.edit_post(
            post,
            PostEdit::Vote {
                vote: Some(Vote::Up),
            },
        )
        .await;
    }
    for day in 14..28 {
        d.day(day).await;
    }
    let after = d.told(21, 7);
    let counts = |posts: &[WorkstreamPost]| (of_topic(posts, topic), of_site(posts, site));
    let (before_week, after_week) = (counts(&before), counts(&after));
    println!(
        "a week before: {topic} {}, {site} {}",
        before_week.0, before_week.1
    );
    println!(
        "a week after: {topic} {}, {site} {}",
        after_week.0, after_week.1
    );
    assert!(
        after_week.0 * 3 <= before_week.0,
        "{before_week:?} {after_week:?}"
    );
    assert!(
        after_week.1 > before_week.1,
        "{before_week:?} {after_week:?}"
    );

    let mut a_day: BTreeMap<(String, String), usize> = BTreeMap::new();
    for post in d.told(0, 28) {
        let key = (clock::day_of(post.at), post.context.site().unwrap());
        *a_day.entry(key).or_default() += 1;
    }
    assert!(a_day.len() > 50);
    assert!(a_day.values().all(|count| *count == 1), "{a_day:?}");
}

#[tokio::test]
async fn a_topic_that_is_off_is_neither_read_nor_shown_and_comes_back() {
    let d = Days::new(2).await;
    let mut day = 0;
    for topic in TOPICS {
        for other in TOPICS {
            d.switch(other, other == topic).await;
        }
        d.read_feed(day);
        d.day(day).await;
        let shown = d.told(day, 1);
        assert!(of_topic(&shown, topic) > 0, "{topic} is on");
        assert_eq!(of_topic(&shown, topic), shown.len(), "only {topic} is on");

        d.switch(topic, false).await;
        assert_eq!(
            d.told(0, day + 1).len(),
            0,
            "{topic} leaves the stream at once"
        );
        d.day(day + 1).await;
        assert_eq!(d.told(day + 1, 1).len(), 0, "{topic} is off");
        let hosts = d.sites.iter().filter(|site| site.topic == topic);
        for site in hosts {
            assert!(!d.asked_for().iter().any(|url| url.contains(&site.host)));
        }

        d.switch(topic, true).await;
        d.read_feed(day + 2);
        assert!(
            of_topic(&d.told(day, 1), topic) > 0,
            "{topic} shows its old posts again"
        );
        d.day(day + 2).await;
        assert!(of_topic(&d.told(day + 2, 1), topic) > 0, "{topic} is back");
        day += 3;
    }
}
