use s1_protocol::ErrorCode;
use s1_protocol::browser::{Inspection, Rect, web_url};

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
