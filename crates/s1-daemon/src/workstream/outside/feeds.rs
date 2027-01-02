use roxmltree::{Document, Node, ParsingOptions};
use s1_protocol::model::Timestamp;
use s1_protocol::workstream::watch::repository_name;

use super::github::News;
use crate::internet::{Internet, Missing, Most, PAGE_HEAD, Page, attribute, plain};

const FEED: Most = Most::Whole(4 * 1024 * 1024);
const ENTRIES: usize = 40;

fn child<'a>(node: Node<'a, 'a>, names: &[&str]) -> Option<Node<'a, 'a>> {
    names.iter().find_map(|name| {
        node.children()
            .find(|child| child.is_element() && child.tag_name().name() == *name)
    })
}

fn said(node: Node<'_, '_>, names: &[&str]) -> String {
    let text = child(node, names).map(|found| {
        found
            .descendants()
            .filter(Node::is_text)
            .filter_map(|text| text.text())
            .collect::<String>()
    });
    plain(&text.unwrap_or_default())
}

fn link(node: Node<'_, '_>) -> Option<String> {
    let links = || {
        node.children()
            .filter(|child| child.tag_name().name() == "link")
    };
    let page = links().find(|link| {
        link.attribute("href").is_some()
            && matches!(link.attribute("rel"), None | Some("alternate"))
    });
    let address = match page.and_then(|link| link.attribute("href")) {
        Some(address) => address.to_owned(),
        None => links().find_map(|link| link.text())?.to_owned(),
    };
    let address = address.trim();
    address.starts_with("https://").then(|| address.to_owned())
}

fn time(text: &str) -> Option<Timestamp> {
    let text = text.trim();
    let at = text
        .parse::<jiff::Timestamp>()
        .or_else(|_| jiff::fmt::rfc2822::parse(text).map(|at| at.timestamp()));
    Some(at.ok()?.as_millisecond())
}

pub(super) fn entries(body: &[u8]) -> Option<Vec<News>> {
    let text = String::from_utf8_lossy(body);
    let options = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let document = Document::parse_with_options(text, options).ok()?;
    let root = document.root_element();
    if !matches!(root.tag_name().name(), "rss" | "feed" | "RDF") {
        return None;
    }
    let found = root
        .descendants()
        .filter(|node| matches!(node.tag_name().name(), "item" | "entry"))
        .take(ENTRIES)
        .filter_map(|node| {
            let title = said(node, &["title"]);
            Some(News {
                at: time(&said(node, &["published", "pubDate", "date", "updated"]))?,
                url: link(node)?,
                text: said(node, &["encoded", "content", "summary", "description"]),
                version: None,
                title: Some(title).filter(|title| !title.is_empty())?,
            })
        })
        .collect::<Vec<_>>();
    (!found.is_empty()).then_some(found)
}

pub(super) async fn read(web: &Internet, address: &str) -> Result<Vec<News>, Missing> {
    let page = web.read(address, FEED).await?;
    entries(&page.body).ok_or(Missing::Gone)
}

fn named_feed(page: &Page) -> Option<String> {
    let links = page.tags("link");
    let feed = links.iter().find(|link| {
        attribute(link, "rel").eq_ignore_ascii_case("alternate")
            && ["application/rss+xml", "application/atom+xml"].contains(&attribute(link, "type"))
    })?;
    Some(page.url.join(attribute(feed, "href")).ok()?.into())
}

pub(super) async fn find(web: &Internet, address: &str) -> Option<String> {
    if let Some(repository) =
        repository_name(address).filter(|_| address.starts_with("https://github.com/"))
        && !address.ends_with(".atom")
    {
        let releases = format!("https://github.com/{repository}/releases.atom");
        return read(web, &releases).await.ok().map(|_| releases);
    }
    if read(web, address).await.is_ok() {
        return Some(address.to_owned());
    }
    let feed = named_feed(&web.read(address, PAGE_HEAD).await.ok()?)?;
    read(web, &feed).await.ok().map(|_| feed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &[u8] = br#"<?xml version="1.0"?><rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel>
        <title>Blog</title><link>https://example.com</link>
        <item><title>Fast &amp; small</title><link>https://example.com/a</link>
          <pubDate>Fri, 01 Jan 2027 08:00:00 GMT</pubDate><description>Short</description>
          <content:encoded><![CDATA[<p>Long <b>text</b></p>]]></content:encoded></item>
        <item><title>No date</title><link>https://example.com/b</link></item>
        <item><title>Plain</title><link>http://example.com/c</link><pubDate>Fri, 01 Jan 2027 08:00:00 GMT</pubDate></item>
        </channel></rss>"#;
    const ATOM: &[u8] = br#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Releases</title>
        <entry><title>v2</title><link rel="edit" href="https://example.org/edit"/>
          <link rel="alternate" href="https://example.org/v2"/><updated>2027-01-01T08:00:00Z</updated>
          <content type="html">&lt;p&gt;Two&lt;/p&gt;</content></entry></feed>"#;

    #[test]
    fn both_kinds_of_feed_give_titles_addresses_and_dates() {
        let rss = entries(RSS).unwrap();
        let [post] = &rss[..] else {
            panic!("one complete entry, got {rss:?}");
        };
        assert_eq!(post.title, "Fast & small");
        assert_eq!(
            (post.url.as_str(), post.text.as_str()),
            ("https://example.com/a", "Long text")
        );
        assert_eq!(post.at, 1_798_790_400_000);
        let atom = entries(ATOM).unwrap();
        assert_eq!(atom[0].url, "https://example.org/v2");
        assert_eq!((atom[0].text.as_str(), atom[0].at), ("Two", post.at));
        assert_eq!(entries(b"<html><body>Hello</body></html>"), None);
        assert_eq!(entries(b"not a feed"), None);
    }

    #[tokio::test]
    async fn a_feed_is_found_from_the_page_or_the_repository_that_has_it() {
        let web = Internet::shelf(&[
            (
                "https://example.com/",
                br#"<link rel="alternate" type="application/rss+xml" href="/feed.xml">"#,
            ),
            ("https://example.com/feed.xml", RSS),
            ("https://github.com/acme/app/releases.atom", ATOM),
            ("https://example.net/", b"<p>No feed</p>"),
        ]);
        for (address, feed) in [
            ("https://example.com/", Some("https://example.com/feed.xml")),
            (
                "https://example.com/feed.xml",
                Some("https://example.com/feed.xml"),
            ),
            (
                "https://github.com/acme/app",
                Some("https://github.com/acme/app/releases.atom"),
            ),
            (
                "https://github.com/acme/app/releases.atom",
                Some("https://github.com/acme/app/releases.atom"),
            ),
            ("https://example.net/", None),
            ("https://example.org/", None),
        ] {
            assert_eq!(find(&web, address).await.as_deref(), feed, "{address}");
        }
    }
}
