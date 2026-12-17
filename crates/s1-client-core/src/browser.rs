use base64::{Engine, engine::general_purpose::STANDARD};
use s1_protocol::browser::{Event, Inspection, Page, Point, Rect, web_url};
use s1_protocol::{ErrorCode, RpcError};

#[derive(Default)]
pub struct Surface {
    page: Option<Page>,
    pending: Option<Picture>,
    painted: u64,
}

#[derive(Debug, PartialEq)]
pub struct Picture {
    pub document: u64,
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Change {
    pub page: Option<Page>,
    pub picture: Option<Picture>,
    pub pointer: Option<Point>,
}

impl Surface {
    pub fn page(&self) -> Option<&Page> {
        self.page.as_ref()
    }

    pub fn apply(&mut self, seq: u64, event: Event) -> Result<Option<Change>, RpcError> {
        let mut change = Change::default();
        match event {
            Event::Page { page } => {
                if self.page.as_ref().is_some_and(|p| {
                    p == &page
                        || p.closed
                        || p.generation > page.generation
                        || p.document > page.document
                }) {
                    return Ok(None);
                }
                if let Some(pic) = self.pending.take()
                    && !page.closed
                {
                    if pic.document == page.document {
                        change.picture = Some(pic);
                    } else if pic.document > page.document {
                        self.pending = Some(pic);
                    }
                }
                self.page = Some(page.clone());
                change.page = Some(page);
            }
            Event::Paint {
                jpeg,
                document,
                width,
                height,
            } => {
                if self.painted >= seq
                    || self
                        .page
                        .as_ref()
                        .is_some_and(|p| p.closed || p.document > document)
                {
                    return Ok(None);
                }
                let bytes = STANDARD
                    .decode(jpeg)
                    .map_err(|_| ErrorCode::BrowserFailed)?;
                let pic = Picture {
                    document,
                    width,
                    height,
                    bytes,
                };
                self.painted = seq;
                if !self.page.as_ref().is_some_and(|p| p.document == document) {
                    self.pending = Some(pic);
                    return Ok(None);
                }
                change.picture = Some(pic);
            }
            Event::Pointer { point } => change.pointer = Some(point),
        }
        Ok(Some(change))
    }
}

pub fn inspection_bytes(png: Option<String>) -> Result<Option<Vec<u8>>, RpcError> {
    png.map(|data| STANDARD.decode(data).map_err(RpcError::internal))
        .transpose()
}

pub fn context(url: &str, width: u32, height: u32, hit: &Inspection) -> String {
    let mut address = web_url(url);
    if let Some(address) = &mut address {
        address.set_query(None);
        address.set_fragment(None);
    }
    let Rect {
        x,
        y,
        width: w,
        height: h,
    } = hit.rect;
    let evidence = serde_json::json!({
        "url":address.as_ref().map(url::Url::as_str),
        "viewport":[width,height],
        "bounds":[x.round(),y.round(),w.round(),h.round()],
        "scroll":[hit.scroll_x,hit.scroll_y],
        "tag":hit.tag,"selector":hit.selector,"name":hit.name,"styles":hit.styles,
    });
    evidence.to_string()
}

pub fn note_preview(text: &str) -> (String, String) {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(text) else {
        return (String::new(), text.to_owned());
    };
    let url = data["url"].as_str().unwrap_or_default();
    let mut lines = Vec::new();
    if let (Some(width), Some(height)) = (data["bounds"][2].as_f64(), data["bounds"][3].as_f64()) {
        lines.push(format!("{width} × {height}"));
    }
    for k in ["selector", "styles"] {
        if let Some(line) = data[k].as_str().filter(|v| !v.is_empty()) {
            lines.push(line.replace("; ", "\n"));
        }
    }
    (url.to_owned(), lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(document: u64) -> Page {
        use s1_protocol::browser::{Appearance, Owner, Viewport};
        Page {
            tab_id: "a".into(),
            thread_id: "b".into(),
            profile: "default".into(),
            url: String::new(),
            title: String::new(),
            loading: false,
            failure: None,
            can_go_back: false,
            can_go_forward: false,
            width: 640,
            height: 480,
            viewport: Viewport::Fill,
            zoom: 100,
            pixel_ratio: 1,
            appearance: Appearance::System,
            owner: Owner::Available,
            generation: 1,
            document,
            recording: false,
            dialog: None,
            prompt: None,
            closed: false,
        }
    }

    #[test]
    fn a_delayed_picture_cannot_replace_a_new_document() {
        let mut feed = Surface::default();
        let picture = |document, byte: u8| Event::Paint {
            jpeg: STANDARD.encode([byte]),
            document,
            width: 640,
            height: 480,
        };
        assert!(feed.apply(2, picture(4, 8)).unwrap().is_none());
        let first = feed
            .apply(1, Event::Page { page: state(4) })
            .unwrap()
            .unwrap();
        assert_eq!(first.picture.unwrap().bytes, [8]);
        feed.apply(3, Event::Page { page: state(5) }).unwrap();
        assert!(feed.apply(4, picture(4, 7)).unwrap().is_none());
        assert_eq!(
            feed.apply(6, picture(5, 9))
                .unwrap()
                .unwrap()
                .picture
                .unwrap()
                .bytes,
            [9]
        );
        assert!(feed.apply(5, picture(5, 6)).unwrap().is_none());
    }

    #[test]
    fn annotations_do_not_carry_url_tokens() {
        let hit = Inspection {
            rect: Rect {
                x: 1.,
                y: 2.,
                width: 3.,
                height: 4.,
            },
            name: "Title".into(),
            tag: "h1".into(),
            selector: "#t".into(),
            styles: String::new(),
            scroll_x: 0.,
            scroll_y: 45.,
            png: None,
        };
        let evidence = context("https://example.org/docs?q=token#secret", 640, 480, &hit);
        assert!(evidence.contains("https://example.org/docs"));
        assert!(!evidence.contains("token") && !evidence.contains("secret"));
    }
}
