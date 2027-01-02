use serde::{Deserialize, Serialize};

use super::feed::bounded;
use crate::model::Timestamp;

pub const CARD_ROWS: usize = 5;
pub const URL_CHARS: usize = 500;
const NAME_CHARS: usize = 120;
const TEXT_CHARS: usize = 240;
const WORD_CHARS: usize = 40;
const GITHUB: &str = "github.com";

pub const TOPIC_CHARS: usize = 24;
pub const TOPICS: usize = 6;
pub const TOPIC_WORDS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Topic(#[serde(deserialize_with = "topic_id")] String);

impl Topic {
    pub fn parse(text: &str) -> Option<Self> {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        ((2..=TOPIC_CHARS).contains(&text.len())
            && text.bytes().all(plain)
            && text.starts_with(|c: char| c.is_ascii_lowercase()))
        .then(|| Self(text.to_owned()))
    }

    pub fn peers() -> Self {
        Self("peers".into())
    }

    pub fn tools() -> Self {
        Self("tools".into())
    }

    pub fn community() -> Self {
        Self("community".into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn topic_id<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let text = String::deserialize(from)?;
    Topic::parse(&text)
        .map(|topic| topic.0)
        .ok_or_else(|| serde::de::Error::custom("a topic is a short lower case word"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    pub topic: Topic,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
}

impl Subject {
    pub fn always() -> Vec<Self> {
        [Topic::peers(), Topic::tools(), Topic::community()]
            .map(|topic| Self {
                topic,
                name: None,
                words: Vec::new(),
            })
            .to_vec()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    pub label: String,
    pub amount: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Happened {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PostCard {
    Page {
        url: String,
        title: String,
    },
    Release {
        url: String,
        name: String,
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Timestamp>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        packages: Vec<Package>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<String>,
    },
    Repository {
        url: String,
        name: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stars: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        license: Option<String>,
    },
    Discussion {
        url: String,
        title: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<Measure>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        votes: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comments: Option<u32>,
    },
    Failure {
        title: String,
        steps: Vec<Happened>,
    },
    Number {
        value: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<Measure>,
    },
    Idea {
        points: Vec<String>,
    },
    Day {
        done: u32,
        waiting: u32,
        working: u32,
    },
}

fn address(url: &str) -> Option<String> {
    let url = bounded(url, URL_CHARS)?;
    publisher(&url)?;
    (!url.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(url)
}

fn word(text: Option<String>) -> Option<Option<String>> {
    match text {
        Some(text) => bounded(&text, WORD_CHARS).map(Some),
        None => Some(None),
    }
}

fn lines(points: &[String]) -> Option<Vec<String>> {
    few(points)?
        .iter()
        .map(|point| bounded(point, NAME_CHARS))
        .collect()
}

fn few<T>(rows: &[T]) -> Option<&[T]> {
    (rows.len() <= CARD_ROWS).then_some(rows)
}

fn measures(rows: Vec<Measure>) -> Option<Vec<Measure>> {
    few(&rows)?;
    rows.into_iter()
        .map(|row| {
            (row.amount.is_finite() && row.amount >= 0.0).then_some(())?;
            Some(Measure {
                label: bounded(&row.label, WORD_CHARS)?,
                amount: row.amount,
                shown: word(row.shown)?,
            })
        })
        .collect()
}

impl PostCard {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Page { url, .. }
            | Self::Release { url, .. }
            | Self::Repository { url, .. }
            | Self::Discussion { url, .. } => Some(url),
            Self::Failure { .. } | Self::Number { .. } | Self::Idea { .. } | Self::Day { .. } => {
                None
            }
        }
    }

    pub fn checked(self) -> Option<Self> {
        let name = |text: &str| bounded(text, NAME_CHARS);
        Some(match self {
            Self::Page { url, title } => Self::Page {
                url: address(&url)?,
                title: name(&title)?,
            },
            Self::Release {
                url,
                name: of,
                version,
                at,
                packages,
                points,
            } => Self::Release {
                url: address(&url)?,
                name: name(&of)?,
                version: bounded(&version, WORD_CHARS)?,
                at,
                packages: few(&packages)?
                    .iter()
                    .map(|package| {
                        Some(Package {
                            name: name(&package.name)?,
                            version: bounded(&package.version, WORD_CHARS)?,
                        })
                    })
                    .collect::<Option<_>>()?,
                points: lines(&points)?,
            },
            Self::Repository {
                url,
                name: of,
                text,
                language,
                stars,
                license,
            } => Self::Repository {
                url: address(&url)?,
                name: name(&of)?,
                text: bounded(&text, TEXT_CHARS)?,
                language: word(language)?,
                stars,
                license: word(license)?,
            },
            Self::Discussion {
                url,
                title,
                rows,
                votes,
                comments,
            } => Self::Discussion {
                url: address(&url)?,
                title: name(&title)?,
                rows: measures(rows)?,
                votes,
                comments,
            },
            Self::Failure { title, steps } => Self::Failure {
                title: name(&title)?,
                steps: few(&steps)?
                    .iter()
                    .map(|step| {
                        Some(Happened {
                            at: word(step.at.clone())?,
                            text: name(&step.text)?,
                            fixed: step.fixed,
                        })
                    })
                    .collect::<Option<_>>()?,
            },
            Self::Number { value, text, rows } => Self::Number {
                value: bounded(&value, WORD_CHARS)?,
                text: name(&text)?,
                rows: measures(rows)?,
            },
            Self::Idea { points } => Self::Idea {
                points: lines(&points).filter(|points| !points.is_empty())?,
            },
            Self::Day { .. } => self,
        })
    }

    pub fn of_link(url: &str, title: &str) -> Self {
        let released = url
            .strip_prefix("https://github.com/")
            .and_then(|path| path.split_once("/releases/tag/"))
            .filter(|(_, tag)| !tag.is_empty() && !tag.contains('%'));
        match released {
            Some((name, tag)) => Self::Release {
                url: url.to_owned(),
                name: name.to_owned(),
                version: tag.to_owned(),
                at: None,
                packages: Vec::new(),
                points: Vec::new(),
            },
            None => Self::Page {
                url: url.to_owned(),
                title: title.to_owned(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publisher {
    pub name: String,
    pub url: String,
}

pub fn publisher(url: &str) -> Option<Publisher> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find(['/', '?', '#']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    };
    let named = host
        .rsplit_once('.')
        .is_some_and(|(_, last)| last.bytes().any(|b| b.is_ascii_alphabetic()));
    if !plain(host) || !named {
        return None;
    }
    let owner = path
        .strip_prefix('/')
        .and_then(|path| path.split(['/', '?', '#']).next())
        .filter(|owner| host == GITHUB && plain(owner));
    let name = owner.unwrap_or(host).to_owned();
    let url = match owner {
        Some(owner) => format!("https://{GITHUB}/{}", owner.to_ascii_lowercase()),
        None => format!("https://{host}"),
    };
    Some(Publisher { name, url })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_is_one_short_word_and_anything_else_is_an_error() {
        for (text, known) in [
            ("agents", true),
            ("user-interface", true),
            ("x", false),
            ("Agents", false),
            ("-agents", false),
            ("a topic", false),
            ("a-topic-that-goes-on-and-on", false),
        ] {
            assert_eq!(Topic::parse(text).is_some(), known, "{text}");
            let read = serde_json::from_value::<Topic>(serde_json::json!(text));
            assert_eq!(read.is_ok(), known, "{text}");
        }
    }

    #[test]
    fn a_publisher_is_the_owner_on_github_and_the_site_elsewhere() {
        for (url, name, site) in [
            (
                "https://github.com/Acme/peer/releases/tag/v1",
                "Acme",
                "https://github.com/acme",
            ),
            (
                "https://www.Example.com/blog?a=1",
                "example.com",
                "https://example.com",
            ),
            (
                "https://news.example.org",
                "news.example.org",
                "https://news.example.org",
            ),
            ("https://github.com", "github.com", "https://github.com"),
        ] {
            let found = publisher(url).unwrap();
            assert_eq!((found.name.as_str(), found.url.as_str()), (name, site));
            assert_eq!(publisher(&found.url).unwrap().url, site);
        }
        for url in [
            "http://example.com",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://[::1]/a",
            "https://me@example.com/a",
            "https://example.com:8443/a",
            "https:///a",
        ] {
            assert_eq!(publisher(url), None, "{url}");
        }
    }

    #[test]
    fn a_card_is_bounded_and_trimmed_before_it_is_kept() {
        let page = |url: &str, title: &str| PostCard::Page {
            url: url.into(),
            title: title.into(),
        };
        assert_eq!(
            page("https://example.com/a", " A page ").checked(),
            Some(page("https://example.com/a", "A page"))
        );
        assert_eq!(page("http://example.com", "A page").checked(), None);
        assert_eq!(page("https://example.com/a b", "A page").checked(), None);
        assert_eq!(page("https://example.com", " ").checked(), None);
        let idea = |count| PostCard::Idea {
            points: vec!["One thing".into(); count],
        };
        assert!(idea(CARD_ROWS).checked().is_some());
        assert_eq!(idea(CARD_ROWS + 1).checked(), None);
        assert_eq!(idea(0).checked(), None);
        let number = |amount| PostCard::Number {
            value: "-38%".into(),
            text: "Time to switch".into(),
            rows: vec![Measure {
                label: "Before".into(),
                amount,
                shown: None,
            }],
        };
        assert!(number(210.0).checked().is_some());
        assert_eq!(number(-1.0).checked(), None);
        assert_eq!(number(f64::NAN).checked(), None);
    }

    #[test]
    fn an_older_link_becomes_a_release_or_a_page() {
        let release = PostCard::of_link("https://github.com/a/b/releases/tag/v2.0", "Two");
        assert!(
            matches!(&release, PostCard::Release { name, version, .. } if name == "a/b" && version == "v2.0")
        );
        for url in [
            "https://github.com/a/b/pull/3",
            "https://github.com/a/b/releases/tag/p%402",
        ] {
            assert!(matches!(
                PostCard::of_link(url, "Three"),
                PostCard::Page { .. }
            ));
        }
    }
}
