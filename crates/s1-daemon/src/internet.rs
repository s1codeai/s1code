use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode, Url};
use s1_protocol::workstream::card::publisher;

pub(crate) const PAGE_HEAD: Most = Most::Start(512 * 1024);
const USER_AGENT: &str = if cfg!(test) { "feed-reader" } else { "s1code" };
const TIMEOUT: Duration = Duration::from_secs(12);
const REDIRECTS: usize = 5;

static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?is)<(link|meta)\b([^>]*)>"));
static ATTRIBUTE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?s)([a-zA-Z:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#));
static UNSEEN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?is)<!--.*?-->|<script\b.*?</script>|<style\b.*?</style>|<noscript\b.*?</noscript>|<svg\b.*?</svg>|<nav\b.*?</nav>|<header\b.*?</header>|<footer\b.*?</footer>|<head\b.*?</head>",
    )
});
static MARKUP: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)<[^>]*>"));
static TITLE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?is)<title\b[^>]*>(.*?)</title>"));
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});"));

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is a constant")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    Gone,
    Refused,
    Unreachable,
}

pub(crate) struct Page {
    pub url: Url,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy)]
pub(crate) enum Most {
    Whole(usize),
    Start(usize),
}

pub(crate) type Attributes = Vec<(String, String)>;

pub(crate) fn attribute<'a>(tag: &'a Attributes, name: &str) -> &'a str {
    tag.iter()
        .find(|(key, _)| key == name)
        .map_or("", |(_, value)| value.as_str())
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        _ => return None,
    })
}

pub(crate) fn plain(html: &str) -> String {
    let bare = MARKUP.replace_all(html, " ");
    let read = ENTITY.replace_all(&bare, |found: &regex::Captures<'_>| {
        entity(&found[1]).map_or_else(|| found[0].to_owned(), String::from)
    });
    read.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Page {
    pub(crate) fn tags(&self, wanted: &str) -> Vec<Attributes> {
        let text = String::from_utf8_lossy(&self.body);
        TAG.captures_iter(&text)
            .filter(|tag| tag[1].eq_ignore_ascii_case(wanted))
            .map(|tag| {
                ATTRIBUTE
                    .captures_iter(&tag[2])
                    .map(|found| {
                        let value = found.get(2).or(found.get(3)).or(found.get(4));
                        let value = value.map_or("", |value| value.as_str());
                        (found[1].to_ascii_lowercase(), value.replace("&amp;", "&"))
                    })
                    .collect()
            })
            .collect()
    }

    pub(crate) fn title(&self) -> Option<String> {
        let text = String::from_utf8_lossy(&self.body);
        let title = plain(&TITLE.captures(&text)?[1]);
        (!title.is_empty()).then_some(title)
    }

    pub(crate) fn words(&self) -> String {
        let text = String::from_utf8_lossy(&self.body);
        plain(&UNSEEN.replace_all(&text, " "))
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast()
                || ip.octets()[0] == 0
                || shared)
        }
        IpAddr::V6(ip) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local())
        }
    }
}

struct PublicHosts;

impl Resolve for PublicHosts {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let name = name.as_str().to_owned();
            let proxy = !name.contains('.');
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name, 0))
                .await?
                .filter(|address| proxy || is_public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err("the host is not on the public internet".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

pub(crate) struct Internet {
    client: Client,
    #[cfg(test)]
    pub(crate) shelf: std::sync::Mutex<Option<Shelf>>,
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct Shelf {
    pub pages: std::collections::HashMap<String, Vec<u8>>,
    pub asked: Vec<String>,
}

impl Default for Internet {
    fn default() -> Self {
        let followed = Policy::custom(|attempt| {
            if attempt.previous().len() > REDIRECTS || publisher(attempt.url().as_str()).is_none() {
                attempt.stop()
            } else {
                attempt.follow()
            }
        });
        let client = crate::http::https()
            .redirect(followed)
            .dns_resolver(Arc::new(PublicHosts))
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .expect("HTTPS client");
        Self {
            client,
            #[cfg(test)]
            shelf: std::sync::Mutex::default(),
        }
    }
}

impl Internet {
    #[cfg(test)]
    pub(crate) fn shelf(pages: &[(&str, &[u8])]) -> Self {
        let internet = Self::default();
        internet.serve(pages);
        internet
    }

    #[cfg(test)]
    pub(crate) fn serve(&self, pages: &[(&str, &[u8])]) {
        let pages = pages
            .iter()
            .map(|(url, body)| ((*url).to_owned(), body.to_vec()))
            .collect();
        *self.shelf.lock().unwrap() = Some(Shelf {
            pages,
            asked: Vec::new(),
        });
    }

    #[cfg(test)]
    fn shelved(&self, url: &Url, most: Most) -> Option<Result<Page, Missing>> {
        let mut shelf = self.shelf.lock().unwrap();
        let shelf = shelf.as_mut()?;
        shelf.asked.push(url.to_string());
        let Some(mut body) = shelf.pages.get(url.as_str()).cloned() else {
            return Some(Err(Missing::Gone));
        };
        if body.is_empty() {
            return Some(Err(Missing::Unreachable));
        }
        match most {
            Most::Whole(most) => assert!(body.len() <= most),
            Most::Start(most) => body.truncate(most),
        }
        Some(Ok(Page {
            url: url.clone(),
            body,
        }))
    }

    pub(crate) async fn get(&self, url: &Url, most: Most) -> Result<Page, Missing> {
        if publisher(url.as_str()).is_none() {
            return Err(Missing::Gone);
        }
        #[cfg(test)]
        if let Some(found) = self.shelved(url, most) {
            return found;
        }
        let mut reply = crate::http::send(self.client.get(url.clone()))
            .await
            .map_err(|_| Missing::Unreachable)?;
        let status = reply.status();
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Missing::Unreachable);
        }
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            return Err(Missing::Refused);
        }
        if !status.is_success() {
            return Err(Missing::Gone);
        }
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| Missing::Unreachable)? {
            body.extend_from_slice(&chunk);
            match most {
                Most::Whole(most) if body.len() > most => return Err(Missing::Gone),
                Most::Start(most) if body.len() >= most => break,
                Most::Whole(_) | Most::Start(_) => (),
            }
        }
        Ok(Page {
            url: reply.url().clone(),
            body,
        })
    }

    pub(crate) async fn read(&self, url: &str, most: Most) -> Result<Page, Missing> {
        let url = Url::parse(url).map_err(|_| Missing::Gone)?;
        self.get(&url, most).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_as_its_visible_words() {
        let page = Page {
            url: Url::parse("https://example.com").unwrap(),
            body: b"<head><title>Fast &amp; small</title><style>p{}</style></head><nav>Home</nav>
                <p>It&#39;s <b>38%</b> faster&nbsp;now.</p><script>track()</script>"
                .to_vec(),
        };
        assert_eq!(page.title().as_deref(), Some("Fast & small"));
        assert_eq!(page.words(), "It's 38% faster now.");
    }

    #[test]
    fn only_public_addresses_are_reached() {
        for (ip, public) in [
            ("203.0.113.8", true),
            ("198.18.0.4", true),
            ("2606:4700::1", true),
            ("127.0.0.1", false),
            ("10.1.2.3", false),
            ("192.168.1.1", false),
            ("169.254.169.254", false),
            ("100.64.0.1", false),
            ("0.0.0.0", false),
            ("::1", false),
            ("::ffff:127.0.0.1", false),
            ("fd00::1", false),
            ("fe80::1", false),
        ] {
            assert_eq!(is_public(ip.parse().unwrap()), public, "{ip}");
        }
    }
}
