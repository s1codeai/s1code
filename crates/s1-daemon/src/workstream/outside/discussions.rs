use reqwest::Url;
use s1_protocol::model::Timestamp;
use s1_protocol::workstream::card::PostCard;
use serde::Deserialize;

use super::github::News;
use crate::internet::{Internet, Missing, Most, plain};

const SEARCH: &str = "https://hn.algolia.com/api/v1/search_by_date";
const ANSWER: Most = Most::Whole(1024 * 1024);
const LEAST_POINTS: u32 = 30;
const SHOWN: &str = "20";

#[derive(Deserialize)]
struct Found {
    hits: Vec<Story>,
}

#[derive(Deserialize)]
struct Story {
    #[serde(rename = "objectID")]
    id: String,
    title: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    story_text: Option<String>,
    #[serde(default)]
    points: Option<u32>,
    #[serde(default)]
    num_comments: Option<u32>,
    created_at_i: i64,
}

pub(super) fn address(words: &str, since: Timestamp) -> String {
    let since = since / 1_000;
    let filters = format!("created_at_i>{since},points>{LEAST_POINTS}");
    let query = [
        ("query", words),
        ("tags", "story"),
        ("numericFilters", &filters),
        ("hitsPerPage", SHOWN),
    ];
    Url::parse_with_params(SEARCH, query)
        .expect("the address is a constant")
        .into()
}

#[derive(Debug)]
pub(super) struct Discussion {
    pub news: News,
    pub card: PostCard,
    pub original: Option<String>,
}

fn story(found: Story) -> Discussion {
    let url = format!("https://news.ycombinator.com/item?id={}", found.id);
    let news = News {
        title: found.title.clone(),
        url: url.clone(),
        text: plain(&found.story_text.unwrap_or_default()),
        version: None,
        at: found.created_at_i * 1_000,
    };
    let card = PostCard::Discussion {
        url,
        title: found.title,
        rows: Vec::new(),
        votes: found.points,
        comments: found.num_comments,
    };
    Discussion {
        news,
        card,
        original: found.url,
    }
}

pub(super) async fn search(
    web: &Internet,
    words: &[String],
    since: Timestamp,
) -> Result<Vec<Discussion>, Missing> {
    let mut found: Vec<Discussion> = Vec::new();
    for words in words {
        let page = web.read(&address(words, since), ANSWER).await?;
        let answer: Found = serde_json::from_slice(&page.body).map_err(|_| Missing::Gone)?;
        for story in answer.hits.into_iter().map(story) {
            if !found.iter().any(|known| known.news.url == story.news.url) {
                found.push(story);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_story_found_under_two_words_is_read_once() {
        let words = ["coding agent".to_owned(), "native ui".to_owned()];
        let story =
            br#"{"hits":[{"objectID":"7","title":"Agents & windows","url":"https://example.com/a",
            "points":120,"num_comments":44,"created_at_i":1798790400}]}"#;
        let pages: Vec<(String, &[u8])> = words
            .iter()
            .map(|words| (address(words, 5_000), &story[..]))
            .collect();
        let pages: Vec<(&str, &[u8])> = pages
            .iter()
            .map(|(url, body)| (url.as_str(), *body))
            .collect();
        let web = Internet::shelf(&pages);
        let found = search(&web, &words, 5_000).await.unwrap();
        let [story] = &found[..] else {
            panic!("one story, got {found:?}");
        };
        assert_eq!(story.news.url, "https://news.ycombinator.com/item?id=7");
        assert_eq!(story.original.as_deref(), Some("https://example.com/a"));
        assert!(matches!(
            story.card,
            PostCard::Discussion {
                votes: Some(120),
                comments: Some(44),
                ..
            }
        ));
    }
}
