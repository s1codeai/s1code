use std::path::{Path, PathBuf};

use s1_protocol::asset::{PreviewKind, embedded, link_target, workspace_preview};

const MOST: usize = 4;

fn shows(path: &str) -> bool {
    matches!(
        workspace_preview(path).0,
        PreviewKind::Image | PreviewKind::Video
    )
}

fn ends(line: &str) -> impl Iterator<Item = usize> {
    line.match_indices('.').filter_map(|(dot, _)| {
        let rest = &line[dot + 1..];
        let length = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let end = dot + 1 + length;
        shows(&line[dot..end]).then_some(end)
    })
}

fn starts(line: &str) -> impl Iterator<Item = usize> {
    let mut before = None;
    line.char_indices().filter_map(move |(at, c)| {
        let opens = before.is_none_or(|before: char| {
            !before.is_ascii_alphanumeric() && (c == '/' || !before.is_alphanumeric())
        });
        before = Some(c);
        (opens && !c.is_whitespace()).then_some(at)
    })
}

fn found(line: &str, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut from = 0;
    for end in ends(line) {
        let file = starts(line)
            .filter(|start| (from..end).contains(start))
            .find_map(|start| {
                let name = Path::new(&line[start..end]);
                let mut places = roots.iter().map(|root| root.join(name));
                places.find(|place| place.is_file())
            });
        if let Some(file) = file {
            files.push(file);
            from = end;
        }
    }
    files
}

pub(super) fn named_in<'a>(
    texts: impl IntoIterator<Item = &'a str>,
    roots: &[PathBuf],
) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for file in texts
        .into_iter()
        .flat_map(str::lines)
        .flat_map(|line| found(line, roots))
    {
        let file = file.to_string_lossy().into_owned();
        if files.len() < MOST && !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

pub(super) fn missing_in(text: &str, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| {
            let target = link_target(file);
            ![target.as_str(), file.as_str()].iter().any(|target| {
                text.contains(&format!("]({target}")) || text.contains(&format!("](<{target}"))
            })
        })
        .map(|file| embedded(file))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_found_however_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        for name in [
            "a.png",
            "two words.jpg",
            "图标-浅色.png",
            "run.mp4",
            "notes.md",
        ] {
            std::fs::write(root.join(name), "x").unwrap();
        }
        let whole = |name: &str| root.join(name).to_string_lossy().into_owned();
        let roots = [root.clone()];
        let read = |text: &str| named_in([text], &roots);
        for (text, expected) in [
            (format!("见{}，看左边", whole("a.png")), vec!["a.png"]),
            (
                format!("![x]({})", whole("two words.jpg")),
                vec!["two words.jpg"],
            ),
            (
                "`图标-浅色.png` and run.mp4.".into(),
                vec!["图标-浅色.png", "run.mp4"],
            ),
            ("a.png, then a.png again".into(), vec!["a.png"]),
            ("notes.md, gone.png, v1.2".into(), vec![]),
        ] {
            let expected: Vec<String> = expected.into_iter().map(whole).collect();
            assert_eq!(read(&text), expected, "{text}");
        }
    }

    #[test]
    fn only_what_the_message_does_not_show_is_added() {
        let files = ["/a/b c.png".to_owned(), "/a/run.mp4".to_owned()];
        assert_eq!(
            missing_in("Done, look at /a/b c.png", &files),
            ["![b c.png](/a/b%20c.png)", "[run.mp4](/a/run.mp4)"]
        );
        let shown = "![x](</a/b c.png>) [film](/a/run.mp4)";
        assert!(missing_in(shown, &files).is_empty());
    }
}
