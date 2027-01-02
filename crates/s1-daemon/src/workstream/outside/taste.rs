use s1_protocol::model::Timestamp;
use s1_protocol::workstream::card::Topic;
use s1_protocol::workstream::feed::Vote;
use s1_protocol::workstream::watch::OUTSIDE_POSTS_A_DAY;

use super::{DAY, clock};
use crate::store::Outside;

const REMEMBERED: Timestamp = 60 * DAY;
const WEEK: Timestamp = 7 * DAY;
const FOR_NEW_SOURCES: u32 = 1;

struct Share {
    a_week: f64,
    halves_every: f64,
    least: f64,
    most: f64,
}

const TOPIC: Share = Share {
    a_week: 10.0,
    halves_every: 5.0,
    least: 1.0,
    most: 35.0,
};
const SITE: Share = Share {
    a_week: 3.0,
    halves_every: 3.0,
    least: 0.0,
    most: 7.0,
};

impl Share {
    fn of(&self, points: f64) -> f64 {
        (self.a_week * 2_f64.powf(points / self.halves_every))
            .floor()
            .clamp(self.least, self.most)
    }
}

pub(super) struct Taste {
    posts: Vec<Outside>,
    now: Timestamp,
}

fn points(post: &Outside, now: Timestamp) -> f64 {
    let vote = match post.vote {
        Some(Vote::Up) => 3.0,
        Some(Vote::Down) => -3.0,
        None => 0.0,
    };
    let used = [
        (post.started, 3.0),
        (post.discussed, 2.0),
        (post.opened, 1.0),
    ]
    .iter()
    .filter_map(|(done, points)| done.then_some(points))
    .sum::<f64>();
    if vote == 0.0 && used == 0.0 {
        let passed_over = post.seen && now - post.at > DAY;
        return if passed_over { -0.5 } else { 0.0 };
    }
    vote + used
}

impl Taste {
    pub(super) fn new(posts: Vec<Outside>, now: Timestamp) -> Self {
        Self { posts, now }
    }

    fn sum(&self, fits: impl Fn(&Outside) -> bool) -> f64 {
        self.posts
            .iter()
            .filter(|post| self.now - post.at < REMEMBERED && fits(post))
            .map(|post| points(post, self.now))
            .sum()
    }

    fn lately(&self, fits: impl Fn(&Outside) -> bool) -> f64 {
        let count = self
            .posts
            .iter()
            .filter(|post| self.now - post.at < WEEK && fits(post))
            .count();
        u32::try_from(count).map_or(f64::MAX, f64::from)
    }

    fn today(&self) -> impl Iterator<Item = &Outside> {
        let today = clock::day_of(self.now);
        self.posts.iter().filter(move |post| post.day == today)
    }

    pub(super) fn of(&self, topic: &Topic, site: &str) -> f64 {
        self.sum(|post| post.topic.as_ref() == Some(topic)) / TOPIC.halves_every
            + self.sum(|post| post.site.as_deref() == Some(site)) / SITE.halves_every
    }

    pub(super) fn wants(&self, topic: &Topic, site: &str) -> bool {
        let of_topic = |post: &Outside| post.topic.as_ref() == Some(topic);
        let of_site = |post: &Outside| post.site.as_deref() == Some(site);
        self.lately(of_topic) < TOPIC.of(self.sum(of_topic))
            && self.lately(of_site) < SITE.of(self.sum(of_site))
    }

    pub(super) fn unseen_since(&self) -> Option<Timestamp> {
        let unseen = self.posts.iter().filter(|post| !post.seen);
        unseen.map(|post| post.at).min()
    }

    pub(super) fn told_today(&self, site: &str) -> bool {
        self.today().any(|post| post.site.as_deref() == Some(site))
    }

    fn is_new(&self, site: &str) -> bool {
        !self
            .posts
            .iter()
            .any(|post| post.site.as_deref() == Some(site))
    }

    pub(super) fn is_full(&self) -> bool {
        self.today().count() >= OUTSIDE_POSTS_A_DAY as usize
    }

    pub(super) fn has_room(&self, site: &str) -> bool {
        let open = if self.is_new(site) {
            OUTSIDE_POSTS_A_DAY
        } else {
            OUTSIDE_POSTS_A_DAY - FOR_NEW_SOURCES
        };
        self.today().count() < open as usize
    }

    pub(super) fn recent_titles(&self) -> Vec<&str> {
        self.posts
            .iter()
            .filter(|post| self.now - post.at < 2 * WEEK)
            .map(|post| post.title.as_str())
            .collect()
    }

    pub(super) fn recent_sites(&self) -> Vec<&str> {
        self.posts
            .iter()
            .filter(|post| self.now - post.at < WEEK)
            .filter_map(|post| post.site.as_deref())
            .collect()
    }

    pub(super) fn add(&mut self, topic: &Topic, site: &str) {
        self.posts.push(Outside {
            title: String::new(),
            day: clock::day_of(self.now),
            at: self.now,
            topic: Some(topic.clone()),
            site: Some(site.to_owned()),
            vote: None,
            opened: false,
            discussed: false,
            started: false,
            seen: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Timestamp = 1_798_790_400_000;

    fn post(topic: &str, site: &str, days_ago: i64) -> Outside {
        let at = NOW - days_ago * DAY;
        Outside {
            title: format!("{site} {days_ago}"),
            day: clock::day_of(at),
            at,
            topic: Topic::parse(topic),
            site: Some(site.into()),
            vote: None,
            opened: false,
            discussed: false,
            started: false,
            seen: true,
        }
    }

    fn topic(name: &str) -> Topic {
        Topic::parse(name).unwrap()
    }

    #[test]
    fn what_the_user_does_with_a_post_counts_for_its_source_and_its_topic() {
        let score = |edit: &dyn Fn(&mut Outside)| {
            let mut seen = post("tools", "a", 3);
            edit(&mut seen);
            points(&seen, NOW)
        };
        assert!(score(&|post| post.opened = true) > 0.0);
        assert!(score(&|post| post.discussed = true) > score(&|post| post.opened = true));
        assert!(score(&|post| post.started = true) > score(&|post| post.discussed = true));
        assert!(score(&|_| ()) < 0.0, "passed over");
        assert!(
            score(&|post| post.seen = false).abs() < f64::EPSILON,
            "not seen yet"
        );
        assert!(score(&|post| post.vote = Some(Vote::Down)) < score(&|_| ()));
    }

    #[test]
    fn the_last_place_of_a_day_is_kept_for_a_source_never_shown() {
        let posts = (0..4)
            .map(|n| post("tools", &format!("site{n}"), 0))
            .collect();
        let mut taste = Taste::new(posts, NOW);
        assert!(!taste.has_room("site1"));
        assert!(taste.has_room("new") && !taste.is_full());
        taste.add(&topic("tools"), "new");
        assert!(!taste.has_room("newer") && taste.is_full());
    }

    #[test]
    fn a_source_disliked_twice_rests_and_a_topic_never_falls_silent() {
        let down = |site: &str, days| Outside {
            vote: Some(Vote::Down),
            ..post("tools", site, days)
        };
        let twice = Taste::new(vec![down("a", 9), down("a", 10)], NOW);
        assert!(!twice.wants(&topic("tools"), "a"));
        assert!(twice.wants(&topic("tools"), "b"));
        let often = Taste::new((9..30).map(|days| down("a", days)).collect(), NOW);
        assert!(often.wants(&topic("tools"), "b"));
    }
}
