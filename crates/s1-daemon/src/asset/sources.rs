use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use reqwest::{StatusCode, Url};
use s1_protocol::asset::{AssetLocation, AssetPurpose, PreviewKind};
use s1_protocol::ids::ThreadId;
use s1_protocol::remote::token_digest;
use s1_protocol::workstream::card::publisher;
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::attachment::image_mime_from_bytes;

use super::pictures::NotMade;
use super::{Grant, Granted, TTL_MS, open};
use crate::engine::{Engine, configured_home};

pub(super) const LIMIT_BYTES: u64 = 32 * 1024 * 1024;
const PAGE_HEAD: Most = Most::Start(512 * 1024);
const LOGO: Most = Most::Whole(512 * 1024);
const COVER: Most = Most::Whole(3 * 1024 * 1024);
const TIMEOUT: Duration = Duration::from_secs(12);
const REDIRECTS: usize = 5;
const ICONS_TRIED: usize = 4;
const SVG: &str = "image/svg+xml";

static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(link|meta)\b([^>]*)>").expect("a valid pattern"));
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)([a-zA-Z:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#)
        .expect("a valid pattern")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missing {
    Gone,
    Unreachable,
}

struct Page {
    url: Url,
    body: Vec<u8>,
}

#[derive(Clone, Copy)]
enum Most {
    Whole(usize),
    Start(usize),
}

trait Web {
    async fn get(&self, url: &Url, most: Most) -> Result<Page, Missing>;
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

pub(super) struct Internet(reqwest::Client);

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
            .user_agent("s1code")
            .build()
            .expect("HTTPS client");
        Self(client)
    }
}

impl Web for Internet {
    async fn get(&self, url: &Url, most: Most) -> Result<Page, Missing> {
        if publisher(url.as_str()).is_none() {
            return Err(Missing::Gone);
        }
        let mut reply = crate::http::send(self.0.get(url.clone()))
            .await
            .map_err(|_| Missing::Unreachable)?;
        let status = reply.status();
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Missing::Unreachable);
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
}

type Attributes = Vec<(String, String)>;

fn tags(page: &Page, wanted: &str) -> Vec<Attributes> {
    let text = String::from_utf8_lossy(&page.body);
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

fn attribute<'a>(tag: &'a Attributes, name: &str) -> &'a str {
    tag.iter()
        .find(|(key, _)| key == name)
        .map_or("", |(_, value)| value.as_str())
}

fn icon_rank(tag: &Attributes) -> Option<u32> {
    let rel = attribute(tag, "rel").to_ascii_lowercase();
    let side = attribute(tag, "sizes")
        .split(['x', 'X', ' '])
        .next()
        .and_then(|side| side.parse::<u32>().ok())
        .unwrap_or_default()
        .min(512);
    let names: Vec<&str> = rel.split_ascii_whitespace().collect();
    if names
        .iter()
        .any(|name| name.starts_with("apple-touch-icon"))
    {
        return Some(2_000 + side);
    }
    let path = attribute(tag, "href").split(['?', '#']).next()?;
    let ends = |end: &str| path.to_ascii_lowercase().ends_with(end);
    names.contains(&"icon").then(|| match () {
        () if ends(".svg") || attribute(tag, "type") == SVG => 1_000,
        () if ends(".ico") => side,
        () if attribute(tag, "media").contains("dark") => 599 + side,
        () => 600 + side,
    })
}

fn icons(page: &Page) -> Vec<Url> {
    let mut found: Vec<(u32, Url)> = tags(page, "link")
        .iter()
        .filter_map(|tag| Some((icon_rank(tag)?, page.url.join(attribute(tag, "href")).ok()?)))
        .collect();
    found.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    found.truncate(ICONS_TRIED);
    let usual = ["/apple-touch-icon.png", "/favicon.ico"];
    found
        .into_iter()
        .map(|(_, url)| url)
        .chain(usual.iter().filter_map(|path| page.url.join(path).ok()))
        .collect()
}

fn title_picture(page: &Page) -> Option<Url> {
    let metas = tags(page, "meta");
    ["og:image", "og:image:url", "twitter:image"]
        .into_iter()
        .find_map(|name| {
            let named = |tag: &&Attributes| {
                attribute(tag, "property") == name || attribute(tag, "name") == name
            };
            let address = attribute(metas.iter().find(named)?, "content").trim();
            (!address.is_empty()).then(|| page.url.join(address).ok())?
        })
}

fn is_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg"))
}

fn inside_ico(bytes: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if (number(0)?, number(2)?) != (0, 1) {
        return None;
    }
    (0..usize::from(number(4)?))
        .filter_map(|entry| {
            let at = 6 + entry * 16;
            let size = usize::try_from(long(at + 8)?).ok()?;
            let start = usize::try_from(long(at + 12)?).ok()?;
            bytes.get(start..start.checked_add(size)?)
        })
        .filter(|picture| image_mime_from_bytes(picture).is_some())
        .max_by_key(|picture| picture.len())
        .map(<[u8]>::to_vec)
}

fn logo_bytes(body: Vec<u8>) -> Option<Vec<u8>> {
    if image_mime_from_bytes(&body).is_some() || is_svg(&body) {
        return Some(body);
    }
    inside_ico(&body)
}

async fn logo(web: &impl Web, site: &Url) -> Result<Vec<u8>, Missing> {
    let owner = site.path().trim_matches('/');
    if !owner.is_empty() {
        let avatar = site
            .join(&format!("/{owner}.png?size=96"))
            .map_err(|_| Missing::Gone)?;
        let body = web.get(&avatar, LOGO).await?.body;
        return logo_bytes(body).ok_or(Missing::Gone);
    }
    let page = match web.get(site, PAGE_HEAD).await {
        Ok(page) => page,
        Err(Missing::Gone) => Page {
            url: site.clone(),
            body: Vec::new(),
        },
        Err(Missing::Unreachable) => return Err(Missing::Unreachable),
    };
    let mut missing = Missing::Gone;
    for icon in icons(&page) {
        match web.get(&icon, LOGO).await {
            Ok(found) => {
                if let Some(logo) = logo_bytes(found.body) {
                    return Ok(logo);
                }
            }
            Err(Missing::Unreachable) => missing = Missing::Unreachable,
            Err(Missing::Gone) => (),
        }
    }
    Err(missing)
}

async fn cover(web: &impl Web, address: &Url) -> Result<Vec<u8>, Missing> {
    let page = web.get(address, PAGE_HEAD).await?;
    let picture = title_picture(&page).ok_or(Missing::Gone)?;
    let body = web.get(&picture, COVER).await?.body;
    image_mime_from_bytes(&body).ok_or(Missing::Gone)?;
    Ok(body)
}

impl Engine {
    fn source_url(
        &self,
        thread: &ThreadId,
        url: &str,
        purpose: AssetPurpose,
    ) -> Result<Url, RpcError> {
        let links = self.store().links(thread)?;
        let site = |link: &str| publisher(link).map(|publisher| publisher.url);
        let posted = match purpose {
            AssetPurpose::Logo => links.iter().any(|link| site(link).as_deref() == Some(url)),
            AssetPurpose::Cover | AssetPurpose::DarkCover => links.iter().any(|link| link == url),
            AssetPurpose::View | AssetPurpose::Download => {
                return Err(ErrorCode::InvalidParams.into());
            }
        };
        if !posted {
            return Err(ErrorCode::NotFound.into());
        }
        Url::parse(url).map_err(|_| ErrorCode::InvalidParams.into())
    }

    pub(super) async fn source_picture(
        self: &Arc<Self>,
        thread: &ThreadId,
        url: &str,
        purpose: AssetPurpose,
    ) -> Result<AssetLocation, RpcError> {
        let address = self.source_url(thread, url, purpose)?;
        let part = match purpose {
            AssetPurpose::Logo => "logo",
            AssetPurpose::Cover
            | AssetPurpose::DarkCover
            | AssetPurpose::View
            | AssetPurpose::Download => "cover",
        };
        let name = token_digest(format!("{part}\n{url}"));
        let home = self.home();
        let home = configured_home(&home).ok_or(ErrorCode::NotFound)?;
        let web = &self.assets.internet;
        let fetch = async {
            let found = if purpose == AssetPurpose::Logo {
                logo(web, &address).await
            } else {
                cover(web, &address).await
            };
            found.map_err(|missing| {
                tracing::info!(%address, part, ?missing, "no picture for this source");
                match missing {
                    Missing::Gone => NotMade::Never(ErrorCode::NotFound.into()),
                    Missing::Unreachable => NotMade::Now(ErrorCode::NotFound.into()),
                }
            })
        };
        let path = self.assets.sources.kept(home, &name, fetch).await?;
        let mut file = open(&path).map_err(RpcError::internal)?;
        let mime = file.image_mime().unwrap_or(SVG);
        self.asset_location(Granted {
            size_bytes: file.metadata.len(),
            revision: name.clone(),
            grant: Grant {
                path,
                identity: file.identity,
                expires_at: self.clock().now_ms() + TTL_MS,
                name,
                mime: mime.into(),
                download: false,
                dependencies: false,
            },
            kind: PreviewKind::Image,
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0];
    const DRAWING: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";

    struct Shelf(HashMap<&'static str, Vec<u8>>);

    impl Web for Shelf {
        async fn get(&self, url: &Url, most: Most) -> Result<Page, Missing> {
            let mut body = self.0.get(url.as_str()).ok_or(Missing::Gone)?.clone();
            if body.is_empty() {
                return Err(Missing::Unreachable);
            }
            match most {
                Most::Whole(most) => assert!(body.len() <= most),
                Most::Start(most) => body.truncate(most),
            }
            Ok(Page {
                url: url.clone(),
                body,
            })
        }
    }

    fn shelf(pages: &[(&'static str, &[u8])]) -> Shelf {
        Shelf(
            pages
                .iter()
                .map(|(url, body)| (*url, body.to_vec()))
                .collect(),
        )
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[tokio::test]
    async fn an_owner_on_github_has_an_avatar_and_a_site_its_best_icon() {
        let html = br#"<link rel="mask-icon" href="/mask.svg"><link rel=icon href="/small.png" sizes="32x32">
            <LINK href='/touch.png?a=1&amp;b=2' rel='apple-touch-icon' sizes='180x180'>"#;
        let web = shelf(&[
            ("https://github.com/acme.png?size=96", PNG),
            ("https://example.com/", html),
            ("https://example.com/small.png", JPEG),
            ("https://example.com/touch.png?a=1&b=2", PNG),
        ]);
        let logo = async |site: &str| logo(&web, &url(site)).await;
        assert_eq!(logo("https://github.com/acme").await.unwrap(), PNG);
        assert_eq!(logo("https://example.com").await.unwrap(), PNG);
        assert_eq!(logo("https://github.com/gone").await, Err(Missing::Gone));
    }

    #[tokio::test]
    async fn a_site_without_named_icons_still_has_its_favicon() {
        let mut ico = vec![0, 0, 1, 0, 1, 0];
        ico.extend([32, 32, 0, 0, 1, 0, 32, 0]);
        ico.extend(u32::try_from(PNG.len()).unwrap().to_le_bytes());
        ico.extend(22_u32.to_le_bytes());
        ico.extend(PNG);
        let plain = shelf(&[
            ("https://example.com/", b"<p>Hello</p>"),
            ("https://example.com/favicon.ico", &ico),
        ]);
        assert_eq!(
            logo(&plain, &url("https://example.com")).await.unwrap(),
            PNG
        );
        let drawn = shelf(&[
            (
                "https://example.org/",
                b"<link rel=\"icon\" href=\"y.svg\">",
            ),
            ("https://example.org/y.svg", DRAWING),
        ]);
        assert_eq!(
            logo(&drawn, &url("https://example.org")).await.unwrap(),
            DRAWING
        );
        let closed = shelf(&[("https://example.net/favicon.ico", b"<html></html>")]);
        assert_eq!(
            logo(&closed, &url("https://example.net")).await,
            Err(Missing::Gone)
        );
        let down = shelf(&[("https://example.net/", b"")]);
        assert_eq!(
            logo(&down, &url("https://example.net")).await,
            Err(Missing::Unreachable)
        );
    }

    #[tokio::test]
    async fn a_very_long_home_page_still_names_its_icon() {
        let mut long =
            b"<link rel=\"icon\" href=\"night.png\" media=\"(prefers-color-scheme: dark)\">\
            <link rel=\"icon\" href=\"day.png\" media=\"(prefers-color-scheme: light)\">"
                .to_vec();
        long.resize(3 * 1024 * 1024, b' ');
        let web = shelf(&[
            ("https://example.com/", &long),
            ("https://example.com/day.png", PNG),
            ("https://example.com/night.png", JPEG),
        ]);
        assert_eq!(logo(&web, &url("https://example.com")).await.unwrap(), PNG);
    }

    #[tokio::test]
    async fn a_page_is_shown_with_the_picture_it_names() {
        let web = shelf(&[
            (
                "https://example.com/news",
                br#"<meta property="og:title" content="x > y"><meta content="/big.jpg" property="og:image">"#,
            ),
            ("https://example.com/big.jpg", JPEG),
            ("https://example.com/bare", b"<p>No picture</p>"),
            (
                "https://example.com/odd",
                br#"<meta name="twitter:image" content="https://example.com/bare">"#,
            ),
        ]);
        let cover = async |page: &str| cover(&web, &url(page)).await;
        assert_eq!(cover("https://example.com/news").await.unwrap(), JPEG);
        for page in ["https://example.com/bare", "https://example.com/odd"] {
            assert_eq!(cover(page).await, Err(Missing::Gone), "{page}");
        }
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
