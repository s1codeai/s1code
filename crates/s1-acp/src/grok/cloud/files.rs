use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_provider::DriverEvent;
use s1_provider::json::str_of;
use serde_json::Value;

pub(in crate::grok) fn returned(update: &Value) -> Vec<DriverEvent> {
    if update["status"] != "completed" {
        return Vec::new();
    }
    let content = update["content"].as_array().map_or(&[][..], Vec::as_slice);
    let written = content.iter().filter_map(|part| {
        let text = str_of(part, "newText").filter(|_| part["type"] == "diff")?;
        Some((str_of(part, "path")?, text.as_bytes().to_vec()))
    });
    let seen = content.iter().filter_map(|part| {
        let image = &part["content"];
        let data = str_of(image, "data").filter(|_| image["type"] == "image")?;
        let path = str_of(&update["rawInput"], "target_file")?;
        Some((path, STANDARD.decode(data).ok()?))
    });
    written
        .chain(seen)
        .chain(read_whole(&update["rawOutput"]["FileContent"]))
        .map(|(path, bytes)| DriverEvent::CloudFile {
            path: path.to_owned(),
            bytes,
        })
        .collect()
}

fn read_whole(read: &Value) -> Option<(&str, Vec<u8>)> {
    let text = str_of(read, "raw_output")?;
    let from_start = read["offset"].as_u64().unwrap_or_default() <= 1;
    let whole = read["total_lines"].as_u64()? <= text.lines().count() as u64;
    (from_start && whole)
        .then(|| str_of(read, "absolute_path"))
        .flatten()
        .map(|path| (path, text.as_bytes().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn files(update: &Value) -> Vec<(String, Vec<u8>)> {
        returned(update)
            .into_iter()
            .map(|event| match event {
                DriverEvent::CloudFile { path, bytes } => (path, bytes),
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    fn read(offset: Option<u64>, total: u64, text: &str) -> Value {
        json!({
            "status": "completed",
            "rawInput": {"target_file": "/tmp/notes.md"},
            "content": [{"type": "content", "content": {"type": "text", "text": "1→…"}}],
            "rawOutput": {"type": "ReadFile", "FileContent": {
                "absolute_path": "/tmp/notes.md", "offset": offset,
                "raw_output": text, "total_lines": total,
            }},
        })
    }

    #[test]
    fn a_written_file_comes_back_whole() {
        let edit = json!({
            "status": "completed",
            "rawInput": {"path": "/opt/cursor/artifacts/report.md"},
            "content": [{"type": "diff", "path": "/opt/cursor/artifacts/report.md", "oldText": "# A\n", "newText": "# B\n"}],
        });
        assert_eq!(
            files(&edit),
            [("/opt/cursor/artifacts/report.md".into(), b"# B\n".to_vec())]
        );
    }

    #[test]
    fn a_screenshot_comes_back_only_while_its_pixels_are_sent() {
        let look = |content: Value| {
            json!({
                "status": "completed",
                "rawInput": {"target_file": "/opt/cursor/artifacts/desktop.png"},
                "content": content,
                "rawOutput": {"type": "ReadFile", "ImageContent": {"data": "", "mime_type": ""}},
            })
        };
        let live = look(
            json!([{"type": "content", "content": {"type": "image", "mimeType": "image/webp", "data": "UklGRg=="}}]),
        );
        assert_eq!(
            files(&live),
            [("/opt/cursor/artifacts/desktop.png".into(), b"RIFF".to_vec())]
        );
        assert_eq!(files(&look(json!([]))), []);
    }

    #[test]
    fn a_partial_read_is_not_taken_for_the_file() {
        let whole = [("/tmp/notes.md".to_owned(), b"a\nb\n".to_vec())];
        assert_eq!(files(&read(None, 2, "a\nb\n")), whole);
        assert_eq!(files(&read(Some(1), 2, "a\nb\n")), whole);
        assert_eq!(files(&read(Some(2), 2, "b\n")), []);
        assert_eq!(files(&read(None, 9, "a\nb\n")), []);
    }

    #[test]
    fn an_unfinished_or_failed_step_returns_nothing() {
        for status in [json!(null), json!("in_progress"), json!("failed")] {
            let mut step = read(None, 2, "a\nb\n");
            step["status"] = status;
            assert_eq!(files(&step), []);
        }
    }
}
