use base64::{Engine, engine::general_purpose::STANDARD};
use s1_protocol::browser::{Event, Inspection, Page, Point, Rect, web_url};
use s1_protocol::{ErrorCode, RpcError};

#[derive(Default)]
pub struct Surface {
    page: Option<Page>,
    pending: Option<Picture>,
    painted: (u64, u64),
}

#[derive(Debug, PartialEq)]
pub struct Picture {
    pub document: u64,
    pub scroll: Option<Point>,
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
                frame_id,
                scroll,
                document,
                width,
                height,
            } => {
                let order = (document, frame_id.unwrap_or(seq));
                if self.painted >= order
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
                    scroll,
                    width,
                    height,
                    bytes,
                };
                self.painted = order;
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

pub struct NoteTarget {
    pub offset: u32,
    pub label: String,
    pub context: String,
}

pub fn append_note(
    draft: &mut crate::draft::Draft,
    tab_id: &str,
    text: &str,
    selections: impl IntoIterator<Item = NoteTarget>,
) -> Result<(), ErrorCode> {
    use s1_protocol::context::{ContextRecord, truncate_utf16};

    if text.trim().is_empty() {
        return Err(ErrorCode::InvalidParams);
    }
    let mut tail = text;
    let mut previous = 0;
    let mut message = String::new();
    let mut output = draft.text().to_owned();
    for selection in selections {
        let units = selection
            .offset
            .checked_sub(previous)
            .ok_or(ErrorCode::InvalidParams)?;
        let before = truncate_utf16(tail, units as usize);
        if before.encode_utf16().count() != units as usize {
            return Err(ErrorCode::InvalidParams);
        }
        tail = &tail[before.len()..];
        previous = selection.offset;
        let link = draft
            .add_context(ContextRecord::Browser {
                version: 1,
                context_id: String::new(),
                tab_id: tab_id.to_owned(),
                label: selection.label,
                text: selection.context,
            })
            .ok_or(ErrorCode::InvalidParams)?;
        message.push_str(before);
        if !message.is_empty() && !message.ends_with(char::is_whitespace) {
            message.push(' ');
        }
        message.push_str(&link);
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            message.push(' ');
        }
    }
    if message.is_empty() {
        return Err(ErrorCode::InvalidParams);
    }
    message.push_str(tail);
    if !output.is_empty() {
        output.push('\n');
    }
    output.push_str(message.trim());
    draft.set_text(output);
    Ok(())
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
            frame_id: None,
            jpeg: STANDARD.encode([byte]),
            scroll: Some(Point { x: 0., y: 24. }),
            document,
            width: 640,
            height: 480,
        };
        assert!(feed.apply(2, picture(4, 8)).unwrap().is_none());
        let first = feed
            .apply(1, Event::Page { page: state(4) })
            .unwrap()
            .unwrap();
        let initial = first.picture.unwrap();
        assert_eq!(initial.bytes, [8]);
        assert_eq!(initial.scroll.unwrap().y, 24.);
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
    fn a_late_frame_from_the_old_subscription_cannot_block_the_resized_page() {
        let mut feed = Surface::default();
        let paint = |document, byte: u8| Event::Paint {
            frame_id: Some(u64::from(byte)),
            jpeg: STANDARD.encode([byte]),
            scroll: None,
            document,
            width: 640,
            height: 480,
        };
        feed.apply(12, paint(4, 8)).unwrap();
        feed.apply(1, Event::Page { page: state(4) }).unwrap();
        assert!(feed.apply(2, paint(4, 8)).unwrap().is_none());
        let fresh = feed.apply(3, paint(4, 9)).unwrap();
        assert_eq!(fresh.unwrap().picture.unwrap().bytes, [9]);
        assert!(feed.apply(13, paint(4, 8)).unwrap().is_none());
        feed.apply(4, Event::Page { page: state(5) }).unwrap();
        let current = feed.apply(5, paint(5, 10)).unwrap();
        assert_eq!(current.unwrap().picture.unwrap().bytes, [10]);
    }

    #[test]
    fn note_text_preserves_inline_targets_and_never_appends_an_empty_line() {
        let mut draft = crate::draft::Draft::default();
        let mark = |offset, label: &str| NoteTarget {
            offset,
            label: label.into(),
            context: format!("Context {label}"),
        };
        append_note(&mut draft, "web_1", "test  ", [mark(0, "1 · div")]).unwrap();
        let first = draft.context_for(draft.text()).unwrap().records[0].reference();
        assert_eq!(draft.text(), format!("{first} test"));
        append_note(
            &mut draft,
            "web_1",
            "🎨同色\n小一点",
            [
                mark(2, "2.1 · div"),
                mark(2, "2.2 · h1"),
                mark(4, "2.3 · area"),
            ],
        )
        .unwrap();
        let context = draft.context_for(draft.text()).unwrap();
        let [a, b, c, d] = &context.records[..] else {
            panic!("missing annotation context")
        };
        assert_eq!(
            draft.text(),
            format!(
                "{} test\n🎨 {} {} 同色 {}\n小一点",
                a.reference(),
                b.reference(),
                c.reference(),
                d.reference()
            )
        );
        let invalid = append_note(&mut draft, "web_1", "🎨", [mark(1, "3 · div")]);
        assert_eq!(invalid, Err(ErrorCode::InvalidParams));
        assert!(append_note(&mut draft, "web_1", "x", []).is_err());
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
            fixed: false,
            ancestor: 0,
            png: None,
        };
        let evidence = context("https://example.org/docs?q=token#secret", 640, 480, &hit);
        assert!(evidence.contains("https://example.org/docs"));
        assert!(!evidence.contains("token") && !evidence.contains("secret"));
    }
}
